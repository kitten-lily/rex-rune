//! Keeping built-in Tailscale on across restarts of this machine's Rex server. Rex's own
//! answer for lasting server options is a drop-in for its systemd user unit, `rex.service`,
//! that sets `ExecStart` again (see the comments in `rex.service`). This writes and removes
//! one drop-in, `zz-tailscale.conf`, only when the person changes the setting. It never
//! restarts the server: the drop-in applies the next time the server starts.
#[cfg(test)]
use std::path::Path;
use std::{collections::BTreeMap, path::PathBuf};

pub const FILE: &str = "zz-tailscale.conf";
const UNIT: &str = "rex.service";

/// What the drop-in says now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UnitState {
    /// Not Linux, or no systemd user unit for Rex on this machine.
    Unavailable,
    /// No drop-in: the server starts with its unit's own flags.
    Off,
    /// The drop-in starts the server with built-in Tailscale as this tailnet device.
    /// `stale` when the unit or another drop-in now starts a different command, such as a
    /// moved `rex` binary, which this drop-in still hides.
    On { name: String, stale: bool },
    /// A file by this name that does not start built-in Tailscale, or that this can't read.
    /// Left alone.
    Foreign,
}

/// Where the unit and its drop-ins live, and whether to tell systemd about changes. Tests
/// use a temporary directory and never reach systemd.
#[derive(Clone, Debug)]
pub struct Place {
    /// systemd's user unit directories, highest priority first. The first is this
    /// account's own, where the drop-in is written.
    pub dirs: Vec<PathBuf>,
    pub reload: bool,
}

impl Place {
    /// This account's user unit directories, as systemd searches them. Tests never use it,
    /// so they never touch this account's units.
    #[cfg_attr(test, allow(dead_code))]
    pub fn here() -> Option<Self> {
        if !cfg!(target_os = "linux") {
            return None;
        }
        let home = std::env::var_os("HOME").map(PathBuf::from)?;
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .unwrap_or_else(|| home.join(".config"));
        let data = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .unwrap_or_else(|| home.join(".local/share"));
        Some(Self {
            dirs: vec![
                config.join("systemd/user"),
                "/etc/systemd/user".into(),
                data.join("systemd/user"),
                "/usr/local/lib/systemd/user".into(),
                "/usr/lib/systemd/user".into(),
            ],
            reload: true,
        })
    }

    pub fn dropin(&self) -> PathBuf {
        self.dirs[0].join(format!("{UNIT}.d")).join(FILE)
    }

    fn unit(&self) -> Option<PathBuf> {
        self.dirs
            .iter()
            .map(|dir| dir.join(UNIT))
            .find(|path| path.is_file())
    }

    pub fn read(&self) -> UnitState {
        if self.unit().is_none() {
            return UnitState::Unavailable;
        }
        match std::fs::read_to_string(self.dropin()) {
            Ok(text) => match parse(&text) {
                UnitState::On { name, .. } => {
                    let ours = exec_starts(&text)
                        .into_iter()
                        .rfind(|v| !v.is_empty())
                        .and_then(|v| without_tailscale(v).ok());
                    let theirs = self
                        .start_command()
                        .and_then(|v| without_tailscale(&v).ok());
                    UnitState::On {
                        name,
                        stale: ours != theirs,
                    }
                }
                other => other,
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => UnitState::Off,
            Err(_) => UnitState::Foreign,
        }
    }

    /// Start the server with built-in Tailscale as `name` from its next start. The command
    /// is the one the unit and its other drop-ins give, with any Tailscale flags replaced.
    pub fn keep_on(&self, name: &str) -> Result<(), String> {
        if !valid_name(name) {
            return Err(NAME_RULE.into());
        }
        if self.read() == UnitState::Foreign {
            return Err(format!(
                "{FILE} was not written by Rex Rune, so it was left alone."
            ));
        }
        let start = self
            .start_command()
            .ok_or_else(|| format!("Couldn't find the command {UNIT} starts."))?;
        let start = without_tailscale(&start)?;
        let path = self.dropin();
        let dir = path.parent().expect("drop-in directory");
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("Couldn't create {}: {e}", dir.display()))?;
        let temporary = dir.join(format!(".{FILE}.tmp"));
        std::fs::write(&temporary, render(&start, name))
            .and_then(|()| std::fs::rename(&temporary, &path))
            .map_err(|e| format!("Couldn't write {}: {e}", path.display()))?;
        self.daemon_reload()
    }

    /// Remove the drop-in, so the server starts with its unit's own flags again.
    pub fn stop_keeping(&self) -> Result<(), String> {
        match self.read() {
            UnitState::On { .. } => {}
            UnitState::Foreign => {
                return Err(format!(
                    "{FILE} was not written by Rex Rune, so it was left alone."
                ));
            }
            UnitState::Off | UnitState::Unavailable => return Ok(()),
        }
        let path = self.dropin();
        std::fs::remove_file(&path)
            .map_err(|e| format!("Couldn't remove {}: {e}", path.display()))?;
        self.daemon_reload()
    }

    fn daemon_reload(&self) -> Result<(), String> {
        if !self.reload {
            return Ok(());
        }
        match std::process::Command::new("systemctl")
            .args(["--user", "daemon-reload"])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
        {
            Ok(status) if status.success() => Ok(()),
            Ok(status) => Err(format!("systemctl --user daemon-reload failed ({status}).")),
            Err(error) => Err(format!("Couldn't run systemctl: {error}")),
        }
    }

    /// The `ExecStart` the unit and its drop-ins other than this one give, read in systemd's
    /// order: the unit file, then each drop-in by file name, where a name in a higher-priority
    /// directory hides the same name below it. An empty `ExecStart=` clears the list.
    fn start_command(&self) -> Option<String> {
        let mut files = vec![std::fs::read_to_string(self.unit()?).ok()?];
        let mut dropins: BTreeMap<String, PathBuf> = BTreeMap::new();
        for dir in self.dirs.iter().rev() {
            let Ok(entries) = std::fs::read_dir(dir.join(format!("{UNIT}.d"))) else {
                continue;
            };
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.ends_with(".conf") {
                    dropins.insert(name, entry.path());
                }
            }
        }
        for (name, path) in dropins {
            if name != FILE {
                files.push(std::fs::read_to_string(path).ok()?);
            }
        }
        let mut start = None;
        for text in &files {
            for value in exec_starts(text) {
                start = (!value.is_empty()).then(|| value.to_owned());
            }
        }
        start
    }
}

pub const NAME_RULE: &str =
    "Use 1 to 63 lowercase letters, digits and hyphens, not starting or ending with a hyphen.";

/// A tailnet device name Tailscale takes as it is: one DNS label.
pub fn valid_name(name: &str) -> bool {
    (1..=63).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !name.starts_with('-')
        && !name.ends_with('-')
}

/// A device name for this machine: `rex-` and its host name, made into a valid label.
pub fn default_name(host: &str) -> String {
    let host: String = host
        .split('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let name = format!("rex-{}", host.trim_matches('-'));
    let name = name.trim_end_matches('-');
    let name: String = name.chars().take(63).collect();
    let name = name.trim_end_matches('-').to_owned();
    if valid_name(&name) {
        name
    } else {
        "rex".into()
    }
}

/// This machine's host name, for [`default_name`].
pub fn host_name() -> String {
    std::fs::read_to_string("/proc/sys/kernel/hostname")
        .or_else(|_| std::fs::read_to_string("/etc/hostname"))
        .map(|name| name.trim().to_owned())
        .unwrap_or_default()
}

/// The `ExecStart=` values in a unit or drop-in's `[Service]` section, in order.
fn exec_starts(text: &str) -> Vec<&str> {
    let mut service = false;
    let mut values = Vec::new();
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            service = line == "[Service]";
        } else if service && let Some(value) = line.strip_prefix("ExecStart=") {
            values.push(value.trim());
        }
    }
    values
}

/// What a drop-in by this name does.
fn parse(text: &str) -> UnitState {
    let Some(start) = exec_starts(text).into_iter().rfind(|v| !v.is_empty()) else {
        return UnitState::Foreign;
    };
    if start.ends_with('\\') {
        return UnitState::Foreign;
    }
    let words: Vec<&str> = start.split_whitespace().collect();
    if !words.contains(&"--tailscale") {
        return UnitState::Foreign;
    }
    let name = words
        .iter()
        .position(|w| *w == "--tailscale-hostname")
        .and_then(|i| words.get(i + 1).copied())
        .or_else(|| {
            words
                .iter()
                .find_map(|w| w.strip_prefix("--tailscale-hostname="))
        })
        .unwrap_or("rex");
    UnitState::On {
        name: name.to_owned(),
        stale: false,
    }
}

/// The start command without built-in Tailscale's flags, which the drop-in sets again.
/// Quoting and line continuations are refused rather than rewritten.
fn without_tailscale(start: &str) -> Result<String, String> {
    if start.contains(['"', '\'']) || start.ends_with('\\') {
        return Err(format!(
            "{UNIT} starts the server with a quoted or continued command, which Rex Rune doesn't rewrite."
        ));
    }
    let mut words = Vec::new();
    let mut iter = start.split_whitespace();
    while let Some(word) = iter.next() {
        match word {
            "--tailscale" => {}
            "--tailscale-hostname" => {
                iter.next();
            }
            _ if word.starts_with("--tailscale-hostname=") => {}
            _ => words.push(word),
        }
    }
    Ok(words.join(" "))
}

fn render(start: &str, name: &str) -> String {
    format!(
        "# Written by Rex Rune: Settings > Server > Keep on after restarts. Rex Rune rewrites\n\
         # or removes this file from there. It starts the server with built-in Tailscale as\n\
         # the tailnet device {name}. A change applies when the server restarts, which ends\n\
         # every session:\n\
         #\n\
         #   systemctl --user restart {UNIT}\n\
         [Service]\n\
         ExecStart=\n\
         ExecStart={start} --tailscale --tailscale-hostname {name}\n"
    )
}

#[cfg(test)]
pub fn place_in(root: &Path) -> Place {
    Place {
        dirs: vec![root.join("config"), root.join("lib")],
        reload: false,
    }
}

#[cfg(test)]
#[path = "server_unit_tests.rs"]
mod tests;
