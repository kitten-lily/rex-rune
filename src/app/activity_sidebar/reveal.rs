//! Clicking a nested subtask row (an Axel agent's) focuses its pane and shows that subtask's
//! latest message there: the pane's find bar opens on a few plain words of the message, at
//! their newest match, the way Find next brings back a closed bar. Axel's thread pane prints
//! finished messages as ordinary scrollback, so the find bar can reach them. The keyboard
//! stays with the program; nothing is found, and nothing moves, while a message is still
//! being written in the pane's live tail.
use super::{Target, Workspace};
use crate::app::workspace::HostId;
use rex_rune::connection::Command;
use rune::{TextEdit, Tx};
use std::time::{Duration, Instant};

/// How long a reveal waits for its pane's focus and terminal before giving up.
const WAIT: Duration = Duration::from_secs(10);
/// How often a waiting reveal looks again.
const RECHECK: Duration = Duration::from_millis(100);
/// The longest search: short enough to sit on the message's first printed line.
const NEEDLE_CHARS: usize = 36;

pub(in crate::app) struct Reveal {
    pub(in crate::app) key: (HostId, String),
    pub(in crate::app) needle: String,
    until: Instant,
}

/// Words to search for: the start of the message's first run of text without Markdown marks
/// (the thread pane draws `code` and **bold** without them), up to five words and
/// [`NEEDLE_CHARS`]. None when that leaves too little to find one message by.
pub(in crate::app) fn needle(message: &str) -> Option<String> {
    let segment = message
        .split(|c: char| "`*_[]()#>|~".contains(c))
        .map(str::trim)
        .find(|s| s.split_whitespace().count() >= 2 || s.chars().count() >= 8)?;
    let mut out = String::new();
    for word in segment.split_whitespace().take(5) {
        let len = out.chars().count() + usize::from(!out.is_empty()) + word.chars().count();
        if !out.is_empty() && len > NEEDLE_CHARS {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    (out.chars().count() >= 6).then_some(out)
}

impl Workspace {
    /// A nested subtask row's click: its pane, as the pane's own row would, then its message.
    pub(in crate::app) fn reveal_subtask(
        &mut self,
        target: Target,
        message: Option<&str>,
        tx: &mut Tx,
    ) {
        let key = (target.tab.host, target.block.clone());
        self.choose_activity_pane(target, tx);
        self.pending_reveal = message.and_then(needle).map(|needle| Reveal {
            key,
            needle,
            until: Instant::now() + WAIT,
        });
        self.poll_reveal(Instant::now());
    }

    /// Open the find bar once the pane has the focus and its terminal has a frame; the delay
    /// until the next look while it waits.
    pub(in crate::app) fn poll_reveal(&mut self, now: Instant) -> Option<Duration> {
        let reveal = self.pending_reveal.as_ref()?;
        if now >= reveal.until {
            self.pending_reveal = None;
            return None;
        }
        let focused = self.navigation.pane_focus.is_none()
            && self.navigation.pending.is_none()
            && self.focused_block().as_deref() == Some(reveal.key.1.as_str());
        let ready = self
            .terminals
            .get(&reveal.key)
            .is_some_and(|t| t.status().live && t.frame.is_some());
        if !(focused && ready) {
            return Some(RECHECK);
        }
        let Reveal { key, needle, .. } = self.pending_reveal.take()?;
        if let Some(term) = self.terminals.get_mut(&key) {
            term.search = Some(TextEdit::new(needle.as_str()));
            term.send(Command::Search(needle));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::needle;

    #[test]
    fn the_needle_is_the_messages_first_plain_words() {
        assert_eq!(
            needle("The verification pass found one regression in the sidebar").as_deref(),
            Some("The verification pass found one")
        );
        assert_eq!(
            needle("Thanks. The note in `specs/m3.md` is accurate, then.").as_deref(),
            Some("Thanks. The note in")
        );
        assert_eq!(
            needle("**Done:** rebased all thirteen branches").as_deref(),
            Some("rebased all thirteen branches")
        );
        assert_eq!(needle("Run Terminal").as_deref(), Some("Run Terminal"));
        assert_eq!(
            needle("Supercalifragilisticexpialidocious-and-more words here").as_deref(),
            Some("Supercalifragilisticexpialidocious-and-more")
        );
        assert_eq!(needle("ok"), None);
        assert_eq!(needle("`x`"), None);
        assert_eq!(needle(""), None);
    }
}
