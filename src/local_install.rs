//! Setting up Rex on this computer, when the person asks for it.
//!
//! Everything is done by Rex's own installer and `rex server` commands, as this user and
//! without root. In Flatpak it runs on the host: the sandbox has no Rex and no systemd.
use crate::{
    platform::flatpak,
    ssh::install::{Event, Run},
};
use anyhow::{Context, Result, bail};
use std::process::{Command, Stdio};

/// Whether this platform has an installer to run.
pub const SUPPORTED: bool = cfg!(target_os = "linux");

/// Rex's documented command for the whole machine, which needs root. Only ever shown.
pub const SYSTEM_COMMAND: &str = "curl -fsSL https://pkgs.superlogical.com/rex/install.sh | sh";

/// What this computer needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plan {
    /// No Rex: install it for this account.
    Install,
    /// Rex is here but nothing starts its server: set up the systemd user socket.
    Service,
    /// As [`Plan::Service`], on a system without systemd: start the server once.
    Start,
}

impl Plan {
    /// The command as a person would type it.
    pub fn command(self) -> &'static str {
        match self {
            Self::Install => {
                "curl -fsSL https://pkgs.superlogical.com/rex/install.sh | sh -s -- --user"
            }
            Self::Service => "rex server install",
            Self::Start => "rex server start",
        }
    }

    /// The same, as it is run. The installer is downloaded whole first: a pipe from a
    /// download that failed would run an empty script and report success.
    fn script(self) -> String {
        let run = match self {
            Self::Install => {
                "url=https://pkgs.superlogical.com/rex/install.sh
echo \"Downloading $url\"
if command -v curl >/dev/null; then script=$(curl -fsSL \"$url\")
elif command -v wget >/dev/null; then script=$(wget -qO- \"$url\")
else echo 'This needs curl or wget.'; exit 1
fi || { echo 'The installer could not be downloaded. Nothing was changed.'; exit 1; }
[ -n \"$script\" ] || { echo 'The installer came back empty. Nothing was changed.'; exit 1; }
printf '%s\\n' \"$script\" | sh -s -- --user || exit $?
# With systemd the installer has set the server up; without it, nothing has started one.
[ -d /run/systemd/system ] || rex server start"
            }
            Self::Service | Self::Start => self.command(),
        };
        format!("{PATH}\nexport TERM=dumb NO_COLOR=1\n{run}")
    }
}

/// Where a Rex can be that a desktop launch leaves off `PATH`.
const PATH: &str = "PATH=\"$HOME/.local/bin:/usr/local/bin:$PATH\"";

/// Prints the system, the user id, `rex` or `none`, and `systemd` or `none`. Debian and
/// Fedora have another program called rex, so only one that reports an API revision counts.
const PROBE: &str = r#"rex=none; systemd=none
if rex version --json 2>/dev/null | grep -q api_revision; then rex=rex; fi
if [ -d /run/systemd/system ] && command -v systemctl >/dev/null; then systemd=systemd; fi
echo "$(uname -s) $(id -u) $rex $systemd""#;

fn host_shell(script: &str) -> Command {
    let mut command = if flatpak::instance().is_some() {
        let mut command = Command::new("flatpak-spawn");
        command.args(["--host", "--watch-bus"]);
        // The sandbox's own folder may not exist on the host.
        command.arg(format!(
            "--directory={}",
            crate::platform::dirs::home().display()
        ));
        command.arg("sh");
        command
    } else {
        Command::new("sh")
    };
    command.args(["-c", script]);
    command
}

/// Looks at this computer, changing nothing, and says what setting up Rex would take.
pub fn probe() -> Result<Plan> {
    let output = host_shell(&format!("{PATH}\n{PROBE}"))
        .stdin(Stdio::null())
        .output()
        .context("Couldn't look for Rex on this computer")?;
    plan(&String::from_utf8_lossy(&output.stdout))
}

fn plan(facts: &str) -> Result<Plan> {
    let facts: Vec<&str> = facts.split_whitespace().collect();
    Ok(match facts[..] {
        [os, ..] if os != "Linux" => bail!("Rex Rune can set up Rex on Linux only."),
        ["Linux", "0", ..] => {
            bail!("This sets up Rex for one account, and you are signed in as root.")
        }
        ["Linux", _, "none", _] => Plan::Install,
        ["Linux", _, "rex", "systemd"] => Plan::Service,
        ["Linux", _, "rex", "none"] => Plan::Start,
        _ => bail!("Couldn't look for Rex on this computer."),
    })
}

/// Carries out `plan`. Dropping the run ends it.
pub fn start(plan: Plan, events: impl Fn(Event) + Send + 'static) -> Result<Run> {
    Run::spawn_command(&mut host_shell(&plan.script()), events)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_facts_choose_the_smallest_step() {
        for (facts, expected) in [
            ("Linux 1000 none systemd\n", Some(Plan::Install)),
            ("Linux 1000 none none\n", Some(Plan::Install)),
            ("Linux 1000 rex systemd\n", Some(Plan::Service)),
            ("Linux 1000 rex none\n", Some(Plan::Start)),
            ("Linux 0 none systemd\n", None),
            ("FreeBSD 1000 none none\n", None),
            ("", None),
        ] {
            assert_eq!(plan(facts).ok(), expected, "{facts:?}");
        }
    }

    /// Runs the real script with a stand-in downloader, in a home of its own.
    #[cfg(target_os = "linux")]
    fn install(curl: &str) -> (Option<i32>, String) {
        let home = tempfile::tempdir().unwrap();
        let bin = home.path().join(".local/bin");
        std::fs::create_dir_all(&bin).unwrap();
        crate::ssh::fake_tool::write(&bin.join("curl"), curl);
        let output = host_shell(&Plan::Install.script())
            .env("HOME", home.path())
            .output()
            .unwrap();
        (
            output.status.code(),
            String::from_utf8_lossy(&output.stdout).into_owned(),
        )
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_failed_download_is_a_failure_and_runs_nothing() {
        let (code, out) = install("#!/bin/sh\necho 'echo partial script ran'\nexit 22\n");
        assert_eq!(code, Some(1), "{out}");
        assert!(out.contains("could not be downloaded"), "{out}");
        assert!(!out.contains("partial script ran"), "{out}");
        assert_eq!(install("#!/bin/sh\nexit 0\n").0, Some(1), "empty");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_installer_runs_for_this_user_and_its_status_is_kept() {
        let (code, out) = install("#!/bin/sh\nprintf '%s\\n' 'echo \"installer $*\"' 'exit 3'\n");
        assert_eq!(code, Some(3), "{out}");
        assert!(out.contains("installer --user"), "{out}");
    }
}
