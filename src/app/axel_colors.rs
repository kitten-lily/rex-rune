//! Axel agents' colours for Settings → Activity's nested subtask rows. Axel's status records
//! name an agent (`title=adora`) but carry no colour, and OSC 7501 has no field for one, so
//! the colours come from this machine's Axel: `axel agent ls --json`, read off the UI thread
//! once a minute while nested rows are shown. Agents on other machines' Axels keep the
//! ordinary name colour.
use super::{theme::palette, workspace::Workspace};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

const REFRESH: Duration = Duration::from_secs(60);

/// Axel's agent colours (`AgentColor` in its store), as the host dots' hues.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AgentHue {
    Blue,
    Yellow,
    Red,
    Purple,
    Green,
    Orange,
    Gray,
}

impl AgentHue {
    fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "blue" => Self::Blue,
            "yellow" => Self::Yellow,
            "red" => Self::Red,
            "purple" => Self::Purple,
            "green" => Self::Green,
            "orange" => Self::Orange,
            "gray" | "grey" => Self::Gray,
            _ => return None,
        })
    }

    /// Its index among `rex_rune::color`'s eight host-dot hues, which the palette has made
    /// readable on each surface. Gray has none: it is the ordinary muted name.
    fn host_hue(self) -> Option<usize> {
        match self {
            Self::Blue => Some(0),
            Self::Yellow => Some(2),
            Self::Red => Some(3),
            Self::Purple => Some(4),
            Self::Green => Some(6),
            Self::Orange => Some(7),
            Self::Gray => None,
        }
    }
}

#[derive(Default)]
pub(super) struct AxelColors {
    pub(super) by_name: HashMap<String, AgentHue>,
    next: Option<Instant>,
    running: bool,
}

/// Agent names and colours from `axel agent ls --json`; archived agents and unknown colours
/// are left out.
pub(super) fn parse_agents(json: &str) -> Option<HashMap<String, AgentHue>> {
    let agents: Vec<serde_json::Value> = serde_json::from_str(json).ok()?;
    Some(
        agents
            .iter()
            .filter(|a| a["archived_at"].is_null())
            .filter_map(|a| {
                Some((
                    a["name"].as_str()?.to_owned(),
                    AgentHue::parse(a["color"].as_str()?)?,
                ))
            })
            .collect(),
    )
}

fn read_agents() -> Option<HashMap<String, AgentHue>> {
    let output = std::process::Command::new(rex_rune::platform::tools::program("axel"))
        .args(["agent", "ls", "--json"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| parse_agents(&String::from_utf8_lossy(&output.stdout)))
        .flatten()
}

impl Workspace {
    /// Read Axel's agents again when a minute has passed and nested subtask rows are shown;
    /// the delay until the next read, if any.
    pub(super) fn poll_axel_colors(&mut self, now: Instant) -> Option<Duration> {
        use rex_rune::settings::interface::ActivitySubtasks;
        if !matches!(
            self.settings.interface.activity_subtasks,
            ActivitySubtasks::Nested | ActivitySubtasks::NestedTrouble
        ) || cfg!(test)
        {
            return None;
        }
        let colors = &mut self.axel_colors;
        if !colors.running && colors.next.is_none_or(|next| now >= next) {
            colors.running = true;
            colors.next = Some(now + REFRESH);
            let handle = self.handle.clone();
            let _ = std::thread::Builder::new()
                .name("axel-agents".into())
                .spawn(move || {
                    let agents = read_agents();
                    handle.update(move |s, _| {
                        s.axel_colors.running = false;
                        if let Some(agents) = agents {
                            s.axel_colors.by_name = agents;
                        }
                    });
                });
        }
        colors.next.map(|next| next.saturating_duration_since(now))
    }

    /// An Axel agent's colour on the sidebar, readable there; None for an agent this machine's
    /// Axel doesn't know, or a gray one.
    pub(super) fn agent_color(&self, name: &str) -> Option<u32> {
        let hue = self.axel_colors.by_name.get(name)?.host_hue()?;
        let p = palette();
        p.host_colors_on(p.surface_rail).map(|colors| colors[hue])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agents_and_their_colours_come_from_axels_list() {
        let agents = parse_agents(
            r#"[{"name":"catra","color":"red","archived_at":null},
                {"name":"adora","color":"blue"},
                {"name":"old","color":"green","archived_at":1797758481},
                {"name":"plain","color":"gray"},
                {"name":"future","color":"teal"}]"#,
        )
        .unwrap();
        assert_eq!(agents.get("catra"), Some(&AgentHue::Red));
        assert_eq!(agents.get("adora"), Some(&AgentHue::Blue));
        assert_eq!(agents.get("plain"), Some(&AgentHue::Gray));
        assert!(!agents.contains_key("old") && !agents.contains_key("future"));
        assert_eq!(AgentHue::Gray.host_hue(), None);
        assert!(parse_agents("not json").is_none());
    }
}
