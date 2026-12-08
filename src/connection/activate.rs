//! Clicks on Activity entries that a program published (#11). A click is a `client.perform`
//! of [`ACTION`] sent to the client that published the entry. It is detached, so this
//! connection keeps answering requests and reading views while the publisher works: its
//! handler may itself ask this client something before it answers.
use super::{Client, Shared};
use anyhow::Result;
use serde_json::{Value, json};
use std::{future::Future, pin::Pin, task::Poll, time::Duration};
use tokio::{sync::oneshot, time::Sleep};

/// The action a publisher declares to receive clicks.
pub const ACTION: &str = "client.activity.activate";
/// How long the publisher may take, well inside Rex's 30-second limit.
pub const TIMEOUT: Duration = Duration::from_secs(10);
/// The most finished clicks the model holds before the UI drains them.
const CAP: usize = 32;

/// A click to send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub id: u64,
    pub epoch: u64,
    /// The publisher, by the client ID Rex gave its requests.
    pub client_id: String,
    pub provider: String,
    pub entry: String,
    /// The session this client shows on the host, so the publisher opens its view there.
    pub session: Option<String>,
}

/// What the publisher answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Show this tab of this session.
    Target {
        session: String,
        window: String,
        block: Option<String>,
    },
    /// Done, with nothing for this client to show.
    Acknowledged,
    Failed {
        /// The Rex error code, such as `not_found` or `client_unavailable`.
        code: Option<String>,
        message: String,
    },
}

impl Outcome {
    /// Read the publisher's result: `{"target": {"session_id", "window_id", "block_id"?}}`.
    pub fn from_result(result: &Value) -> Self {
        let target = &result["target"];
        let id = |key: &str| {
            target[key]
                .as_str()
                .filter(|v| !v.is_empty() && v.len() <= 128)
                .map(str::to_owned)
        };
        match (id("session_id"), id("window_id")) {
            (Some(session), Some(window)) => Self::Target {
                session,
                window,
                block: id("block_id"),
            },
            _ if target.is_null() => Self::Acknowledged,
            _ => Self::Failed {
                code: Some("bad_request".into()),
                message: "The program answered with a target this client can't read.".into(),
            },
        }
    }
}

pub fn payload(request: &Request) -> Value {
    let mut payload = json!({
        "client_id": request.client_id,
        "action": ACTION,
        "args": {"provider": request.provider, "id": request.entry},
        "origin": "click",
        "timeout_ms": TIMEOUT.as_millis() as u64,
    });
    if let Some(session) = &request.session {
        payload["session_id"] = json!(session);
    }
    payload
}

struct Pending {
    id: u64,
    response: oneshot::Receiver<String>,
    timer: Pin<Box<Sleep>>,
}

/// Clicks in flight on this connection. Never replayed after a reconnect.
#[derive(Default)]
pub(super) struct Waits(Vec<Pending>);

impl Waits {
    pub fn in_flight(&self) -> bool {
        !self.0.is_empty()
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub async fn start(
        &mut self,
        control: &mut Client,
        shared: &Shared,
        request: &Request,
    ) -> Result<()> {
        match control
            .transport()
            .detach("client.perform", payload(request))
            .await
        {
            Ok(response) => {
                // Rex answers by the publisher's deadline; this is only a backstop.
                let timer = Box::pin(tokio::time::sleep(TIMEOUT + Duration::from_secs(2)));
                self.0.push(Pending {
                    id: request.id,
                    response,
                    timer,
                });
                Ok(())
            }
            Err(error @ (rexrs::Error::Json(_) | rexrs::Error::RequestTooLarge { .. })) => {
                record(
                    shared,
                    request.id,
                    Outcome::Failed {
                        code: None,
                        message: error.to_string(),
                    },
                );
                Ok(())
            }
            Err(error) => Err(error.into()),
        }
    }

    /// Cancel-safe: resolves once one click has an answer or ran out of time.
    pub async fn finished(&mut self, shared: &Shared) {
        let (id, reply) = std::future::poll_fn(|cx| {
            for (index, pending) in self.0.iter_mut().enumerate() {
                if let Poll::Ready(reply) = Pin::new(&mut pending.response).poll(cx) {
                    let pending = self.0.remove(index);
                    return Poll::Ready((pending.id, reply.ok()));
                }
                if pending.timer.as_mut().poll(cx).is_ready() {
                    let pending = self.0.remove(index);
                    return Poll::Ready((pending.id, None));
                }
            }
            Poll::Pending
        })
        .await;
        let outcome = match reply {
            None => Outcome::Failed {
                code: Some("timeout".into()),
                message: "The program did not answer in time.".into(),
            },
            Some(text) => match crate::transport::detached_result::<Value>(&text) {
                Ok(reply) => Outcome::from_result(&reply["result"]),
                Err(rexrs::Error::Api(error)) => Outcome::Failed {
                    code: Some(error.code().to_owned()),
                    message: error.message().to_owned(),
                },
                Err(error) => Outcome::Failed {
                    code: None,
                    message: error.to_string(),
                },
            },
        };
        record(shared, id, outcome);
    }
}

pub(super) fn record(shared: &Shared, id: u64, outcome: Outcome) {
    shared.update(|m| {
        m.activations.push((id, outcome));
        if m.activations.len() > CAP {
            let extra = m.activations.len() - CAP;
            m.activations.drain(..extra);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_target_needs_a_session_and_a_tab_and_anything_else_is_refused() {
        assert_eq!(
            Outcome::from_result(&json!({"target": {"session_id": "s", "window_id": "w"}})),
            Outcome::Target {
                session: "s".into(),
                window: "w".into(),
                block: None
            }
        );
        assert_eq!(Outcome::from_result(&Value::Null), Outcome::Acknowledged);
        assert_eq!(Outcome::from_result(&json!({})), Outcome::Acknowledged);
        assert!(matches!(
            Outcome::from_result(&json!({"target": {"session_id": "s"}})),
            Outcome::Failed { .. }
        ));
        assert!(matches!(
            Outcome::from_result(
                &json!({"target": {"session_id": "s", "window_id": "x".repeat(200)}})
            ),
            Outcome::Failed { .. }
        ));
    }

    #[test]
    fn the_click_names_the_entry_and_this_clients_session() {
        let request = Request {
            id: 1,
            epoch: 2,
            client_id: "client:p".into(),
            provider: "axel".into(),
            entry: "thread:9".into(),
            session: Some("s".into()),
        };
        assert_eq!(
            payload(&request),
            json!({"client_id": "client:p", "action": ACTION,
                   "args": {"provider": "axel", "id": "thread:9"}, "origin": "click",
                   "timeout_ms": 10000, "session_id": "s"})
        );
    }
}
