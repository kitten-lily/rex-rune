//! Sessions folded in the sidebar: while it lists tabs, a collapsed session shows only its
//! row, with the summary a row shows when its tabs are out of sight. Local to this client
//! and saved by host endpoint and session ID.
use super::workspace::Workspace;
use rex_rune::settings::CollapsedSession;

impl Workspace {
    pub fn session_collapsed(&self, host: usize, session: &str) -> bool {
        let endpoint = &self.settings.hosts[host].endpoint;
        self.settings
            .collapsed_sessions
            .iter()
            .any(|c| c.session == session && c.endpoint == *endpoint)
    }

    pub fn toggle_session_collapsed(&mut self, host: usize, session: &str) {
        let endpoint = self.settings.hosts[host].endpoint.clone();
        if self.session_collapsed(host, session) {
            self.settings
                .collapsed_sessions
                .retain(|c| !(c.session == session && c.endpoint == endpoint));
        } else {
            self.settings.collapsed_sessions.push(CollapsedSession {
                endpoint,
                session: session.to_owned(),
            });
        }
        self.sync_prefetch();
        self.save();
    }

    /// After host `index` changed: forget collapsed sessions that ended (the host is
    /// connected and no longer lists them) or whose host was removed.
    pub(super) fn sync_collapsed_sessions(&mut self, index: usize) {
        if self.settings.collapsed_sessions.is_empty() {
            return;
        }
        let hosts = &self.settings.hosts;
        let endpoint = &hosts[index].endpoint;
        let model = &self.hosts[index].model;
        let before = self.settings.collapsed_sessions.len();
        self.settings.collapsed_sessions.retain(|c| {
            let ended = c.endpoint == *endpoint
                && model.connected
                && !model.sessions.iter().any(|s| s.session_id == c.session);
            !ended && hosts.iter().any(|h| h.endpoint == c.endpoint)
        });
        if self.settings.collapsed_sessions.len() != before {
            self.save();
        }
    }
}
