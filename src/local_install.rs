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
    Install(Account),
    /// Rex is here but nothing starts its server: set up the systemd user socket.
    Service(Account),
    /// As [`Plan::Service`], on a system without systemd: start the server once.
    Start,
}

/// Whether the account's home folder is there before it signs in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Account {
    Ordinary,
    /// A systemd-homed account. Until its home is unlocked, its home folder is reported as
    /// `/`. Lingering starts its service manager at boot, before that, and the manager then
    /// never looks in the real home folder for services.
    Homed,
}

/// The exit status when everything ran, and then the server didn't answer.
pub const NO_ANSWER: i32 = 69;

impl Plan {
    /// The command as a person would type it.
    pub fn command(self) -> &'static str {
        match self {
            Self::Install(_) => {
                "curl -fsSL https://pkgs.superlogical.com/rex/install.sh | sh -s -- --user"
            }
            Self::Service(Account::Ordinary) => "rex server install",
            // Leaves lingering as it is.
            Self::Service(Account::Homed) => "rex server install --user",
            Self::Start => "rex server start",
        }
    }

    /// The same, as it is run. The installer is downloaded whole first: a pipe from a
    /// download that failed would run an empty script and report success.
    fn script(self) -> String {
        let run = match self {
            Self::Install(_) => {
                "url=https://pkgs.superlogical.com/rex/install.sh
echo \"Downloading $url\"
if command -v curl >/dev/null; then script=$(curl -fsSL \"$url\")
elif command -v wget >/dev/null; then script=$(wget -qO- \"$url\")
else echo 'This needs curl or wget.'; exit 1
fi || { echo 'The installer could not be downloaded. Nothing was changed.'; exit 1; }
[ -n \"$script\" ] || { echo 'The installer came back empty. Nothing was changed.'; exit 1; }
linger=$(loginctl show-user \"$(id -u)\" -p Linger --value 2>/dev/null)
printf '%s\\n' \"$script\" | sh -s -- --user || exit $?
# With systemd the installer has set the server up; without it, nothing has started one.
[ -d /run/systemd/system ] || rex server start"
            }
            Self::Service(_) | Self::Start => self.command(),
        };
        let unlinger = match self {
            Self::Install(Account::Homed) => UNLINGER,
            _ => "",
        };
        format!("{PATH}\nexport TERM=dumb NO_COLOR=1\n{run} || exit $?\n{unlinger}{CHECK}")
    }
}

/// Where a Rex can be that a desktop launch leaves off `PATH`.
const PATH: &str = "PATH=\"$HOME/.local/bin:/usr/local/bin:$PATH\"";

/// Rex's installer turns lingering on. Puts it back off, if it was.
const UNLINGER: &str = r#"if [ "$linger" != yes ] && command -v loginctl >/dev/null; then
  echo "+ loginctl disable-linger"
  loginctl disable-linger "$(id -u)"
fi
"#;

/// Connects, which is what starts a server behind a systemd socket, and shows what is wrong
/// if nothing answers. Rex must not start a server of its own here: that would hide a
/// service that doesn't work.
const CHECK: &str = r#"echo "Checking that the server answers"
if answer=$(rex server status --autostart=false 2>&1); then exit 0; fi
printf '%s\n' "$answer"
if [ -d /run/systemd/system ]; then
  systemctl --user status rex.socket rex.service --no-pager --lines=0
  journalctl --user -u rex.socket -u rex.service --no-pager -n 15 -o cat
fi
exit 69"#;

/// Prints the system, the user id, `rex` or `none`, `systemd` or `none`, `homed` or
/// `ordinary`, and `found` or `elsewhere` for whether the user's systemd looks for services
/// where Rex writes them. Debian and Fedora have another program called rex, so only one
/// that reports an API revision counts.
const PROBE: &str = r#"rex=none; systemd=none; account=ordinary; units=found
if rex version --json 2>/dev/null | grep -q api_revision; then rex=rex; fi
if [ -d /run/systemd/system ] && command -v systemctl >/dev/null; then systemd=systemd; fi
if homectl inspect "$(id -un)" >/dev/null 2>&1; then account=homed; fi
config=${XDG_CONFIG_HOME:-$HOME/.config}
paths=$(systemctl --user show -p UnitPath --value 2>/dev/null)
# A folder with a space in its name can't be told apart in the list.
case $config in *" "*) paths=;; esac
if [ -n "$paths" ]; then
  units=elsewhere
  for path in $paths; do
    case $path in */systemd/user) ;; *) continue;; esac
    path=${path%/systemd/user}
    if [ "$path" = "$config" ] || [ "$path" -ef "$config" ]; then units=found; fi
  done
fi
echo "$(uname -s) $(id -u) $rex $systemd $account $units""#;

const ELSEWHERE: &str = "This computer's systemd isn't looking for your services in your home folder, so it wouldn't find Rex. Nothing was changed. Usually it started before your home folder was available.";
const ELSEWHERE_FIX: &str = "Restart the computer, sign in and try this again.";
const ELSEWHERE_FIX_HOMED: &str = "Your account uses systemd-homed, and lingering causes this. Run “loginctl disable-linger” in a terminal, restart the computer, sign in and try this again.";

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
        ["Linux", _, _, "systemd", account, "elsewhere"] => {
            let fix = match account {
                "homed" => ELSEWHERE_FIX_HOMED,
                _ => ELSEWHERE_FIX,
            };
            bail!("{ELSEWHERE} {fix}")
        }
        ["Linux", _, rex, systemd, account, _] => {
            let account = match account {
                "homed" => Account::Homed,
                _ => Account::Ordinary,
            };
            match (rex, systemd) {
                ("none", _) => Plan::Install(account),
                (_, "systemd") => Plan::Service(account),
                _ => Plan::Start,
            }
        }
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
        use Account::{Homed, Ordinary};
        for (facts, expected) in [
            (
                "Linux 1000 none systemd ordinary found\n",
                Some(Plan::Install(Ordinary)),
            ),
            (
                "Linux 1000 none none ordinary found\n",
                Some(Plan::Install(Ordinary)),
            ),
            (
                "Linux 1000 rex systemd ordinary found\n",
                Some(Plan::Service(Ordinary)),
            ),
            (
                "Linux 1000 rex systemd homed found\n",
                Some(Plan::Service(Homed)),
            ),
            ("Linux 1000 rex none ordinary found\n", Some(Plan::Start)),
            ("Linux 1000 none systemd ordinary elsewhere\n", None),
            ("Linux 0 none systemd ordinary found\n", None),
            ("FreeBSD 1000 none none ordinary found\n", None),
            ("", None),
        ] {
            assert_eq!(plan(facts).ok(), expected, "{facts:?}");
        }
        let homed = plan("Linux 1000 rex systemd homed elsewhere").unwrap_err();
        assert!(homed.to_string().contains("disable-linger"), "{homed}");
        let ordinary = plan("Linux 1000 rex systemd ordinary elsewhere").unwrap_err();
        assert!(!ordinary.to_string().contains("linger"), "{ordinary}");
    }

    /// Runs `script` with stand-ins for the named tools, in a home of its own.
    #[cfg(target_os = "linux")]
    fn run(script: &str, tools: &[(&str, &str)]) -> (Option<i32>, String) {
        let home = tempfile::tempdir().unwrap();
        let bin = home.path().join(".local/bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(home.path().join(".config")).unwrap();
        for (name, body) in tools {
            crate::ssh::fake_tool::write(&bin.join(name), &format!("#!/bin/sh\n{body}\n"));
        }
        let output = host_shell(script)
            .env("HOME", home.path())
            .env_remove("XDG_CONFIG_HOME")
            .output()
            .unwrap();
        (
            output.status.code(),
            String::from_utf8_lossy(&output.stdout).into_owned(),
        )
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_probe_sees_a_systemd_that_looks_outside_the_home_folder() {
        let probe = |paths: &str, homectl: &str| {
            let (_, out) = run(
                &format!("{PATH}\n{PROBE}"),
                &[("systemctl", paths), ("homectl", homectl)],
            );
            let words: Vec<String> = out.split_whitespace().map(str::to_owned).collect();
            words[4..].join(" ")
        };
        let right = "echo \"/run/x/systemd/user $HOME/.config/systemd/user /usr/lib/systemd/user\"";
        let wrong = "echo /run/x/systemd/user /.config/systemd/user /usr/lib/systemd/user";
        assert_eq!(probe(right, "exit 1"), "ordinary found");
        assert_eq!(probe(wrong, "exit 1"), "ordinary elsewhere");
        assert_eq!(probe(wrong, "exit 0"), "homed elsewhere");
        assert_eq!(probe("exit 1", "exit 1"), "ordinary found", "no answer");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn it_succeeds_only_when_the_server_answers() {
        let service = Plan::Service(Account::Ordinary).script();
        let quiet = ("systemctl", "echo unit status");
        let journal = ("journalctl", "echo journal line");
        let (code, _) = run(&service, &[("rex", "exit 0"), quiet, journal]);
        assert_eq!(code, Some(0));
        let deaf = "[ \"$2\" = install ] || { echo 'no answer'; exit 1; }";
        let (code, out) = run(&service, &[("rex", deaf), quiet, journal]);
        assert_eq!(code, Some(NO_ANSWER), "{out}");
        assert!(out.contains("no answer"), "{out}");
        let (code, _) = run(&service, &[("rex", "exit 4"), quiet, journal]);
        assert_eq!(code, Some(4), "a failed install keeps its status");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_homed_account_is_not_left_lingering_unless_it_was() {
        let disabled = |account, linger: &str| {
            let (code, out) = run(
                &Plan::Install(account).script(),
                &[
                    ("curl", "echo :"),
                    ("rex", "exit 0"),
                    (
                        "loginctl",
                        &format!("case $1 in show-user) echo {linger};; *) echo \"did $1\";; esac"),
                    ),
                ],
            );
            assert_eq!(code, Some(0), "{out}");
            out.contains("did disable-linger")
        };
        assert!(disabled(Account::Homed, "no"));
        assert!(!disabled(Account::Homed, "yes"));
        assert!(!disabled(Account::Ordinary, "no"));
        assert!(
            Plan::Service(Account::Homed)
                .command()
                .ends_with("install --user")
        );
    }

    /// Runs the real script with a stand-in downloader.
    #[cfg(target_os = "linux")]
    fn install(curl: &str) -> (Option<i32>, String) {
        run(
            &Plan::Install(Account::Ordinary).script(),
            &[("curl", curl)],
        )
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_failed_download_is_a_failure_and_runs_nothing() {
        let (code, out) = install("echo 'echo partial script ran'\nexit 22\n");
        assert_eq!(code, Some(1), "{out}");
        assert!(out.contains("could not be downloaded"), "{out}");
        assert!(!out.contains("partial script ran"), "{out}");
        assert_eq!(install("exit 0\n").0, Some(1), "empty");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_installer_runs_for_this_user_and_its_status_is_kept() {
        let (code, out) = install("printf '%s\\n' 'echo \"installer $*\"' 'exit 3'\n");
        assert_eq!(code, Some(3), "{out}");
        assert!(out.contains("installer --user"), "{out}");
    }
}
