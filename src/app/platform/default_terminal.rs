//! Making Rex Rune the terminal `xdg-terminal-exec` opens: its desktop entry's id as the first
//! entry of this account's `xdg-terminals.list`. Written only when the person changes the
//! setting; the other lines are kept.
//!
//! Flatpak drops the `X-TerminalArg*` keys from the launcher it exports, so there the id is
//! that of a second, hidden launcher written beside the list, which has them.
use rex_rune::platform::{dirs, flatpak};
use std::{
    ffi::OsStr,
    fs,
    io::{self, Write},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

const TOOL: &str = "xdg-terminal-exec";
const LIST: &str = "xdg-terminals.list";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Status {
    /// This account's lists name Rex Rune first, and its launcher is there.
    pub on: bool,
    /// `xdg-terminal-exec` is installed.
    pub tool: bool,
}

/// The files the setting reads and writes. Tests use a temporary directory.
#[derive(Clone, Debug)]
pub struct Place {
    /// This account's lists, in the order `xdg-terminal-exec` reads them: one for each
    /// current desktop, then the general one.
    lists: Vec<PathBuf>,
    id: String,
    /// The launcher to write, and its text. `None` when an installed one serves.
    launcher: Option<(PathBuf, String)>,
    tool: bool,
}

impl Place {
    /// `None` when no launcher of Rex Rune's can be named, as when a bare binary is run.
    #[cfg_attr(test, allow(dead_code))]
    pub fn here() -> Option<Self> {
        let set = |name: &str| {
            std::env::var_os(name)
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
        };
        let desktops = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
        let config = set("XDG_CONFIG_HOME").unwrap_or_else(|| dirs::home().join(".config"));
        let lists = lists(&config, &desktops);
        if let Some(app) = flatpak::app_id() {
            let program = flatpak::exported_program()?;
            let id = format!("{app}.terminal.desktop");
            // `XDG_DATA_HOME` is the sandbox's own; the host's is passed under another name.
            let data =
                set("HOST_XDG_DATA_HOME").unwrap_or_else(|| dirs::home().join(".local/share"));
            return Some(Self {
                lists,
                launcher: Some((
                    data.join("applications").join(&id),
                    launcher(app, &program)?,
                )),
                id,
                tool: Path::new("/run/host/usr/bin").join(TOOL).is_file()
                    || Path::new("/run/host/usr/local/bin").join(TOOL).is_file()
                    || dirs::home().join(".local/bin").join(TOOL).is_file(),
            });
        }
        let id = format!("{}.desktop", crate::app::APP_ID);
        let data = std::env::var_os("XDG_DATA_DIRS")
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
        std::iter::once(dirs::xdg_data_dir())
            .chain(std::env::split_paths(&data))
            .any(|dir| dir.join("applications").join(&id).is_file())
            .then(|| Self {
                lists,
                id,
                launcher: None,
                tool: on_path(std::env::var_os("PATH").as_deref()),
            })
    }

    pub fn status(&self) -> Status {
        let first = self
            .lists
            .iter()
            .filter_map(|path| fs::read_to_string(path).ok())
            .find_map(|text| entries(&text).next().map(|(_, id)| id.to_owned()));
        let launcher = self
            .launcher
            .as_ref()
            .is_none_or(|(path, text)| fs::read_to_string(path).is_ok_and(|now| now == *text));
        Status {
            on: first.as_deref() == Some(&self.id) && launcher,
            tool: self.tool,
        }
    }

    /// Put Rex Rune first, or take it out so the next terminal listed is used again.
    pub fn set(&self, on: bool) -> Result<(), String> {
        let failed =
            |path: &Path, error: io::Error| format!("Couldn't change {}: {error}", path.display());
        if on {
            if let Some((path, text)) = &self.launcher {
                write(path, text).map_err(|e| failed(path, e))?;
            }
            // A list that names no terminal leaves the choice to the next one.
            let mut target = self.lists.last().expect("the general list");
            for path in &self.lists {
                if read(path)
                    .map_err(|e| failed(path, e))?
                    .is_some_and(|text| entries(&text).next().is_some())
                {
                    target = path;
                    break;
                }
            }
            let text = read(target)
                .map_err(|e| failed(target, e))?
                .unwrap_or_default();
            return write(target, &first(&text, &self.id)).map_err(|e| failed(target, e));
        }
        for path in &self.lists {
            let Some(text) = read(path).map_err(|e| failed(path, e))? else {
                continue;
            };
            let next = without(&text, &self.id);
            if next == text {
                continue;
            }
            if next.trim().is_empty() {
                fs::remove_file(path)
            } else {
                write(path, &next)
            }
            .map_err(|e| failed(path, e))?;
        }
        if let Some((path, _)) = &self.launcher {
            match fs::remove_file(path) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => {
                    return Err(failed(path, error));
                }
                _ => {}
            }
        }
        Ok(())
    }
}

fn lists(config: &Path, desktops: &str) -> Vec<PathBuf> {
    desktops
        .split(':')
        .filter(|name| !name.is_empty() && !name.contains('/'))
        .map(|name| config.join(format!("{}-{LIST}", name.to_ascii_lowercase())))
        .chain([config.join(LIST)])
        .collect()
}

#[cfg_attr(test, allow(dead_code))]
fn on_path(path: Option<&OsStr>) -> bool {
    path.is_some_and(|path| std::env::split_paths(path).any(|dir| dir.join(TOOL).is_file()))
}

/// The hidden launcher for a Flatpak whose exported command is `program`.
fn launcher(app: &str, program: &Path) -> Option<String> {
    let program = program.to_str()?;
    // Characters a desktop entry would need escaped. No Flatpak installation has them.
    if program.contains(['"', '`', '$', '\\', '%']) || program.chars().any(char::is_control) {
        return None;
    }
    Some(format!(
        "[Desktop Entry]\n\
         # Written by Rex Rune: Settings > Interface > Default terminal, which also removes it.\n\
         Type=Application\n\
         Name=Rex Rune (default terminal)\n\
         NoDisplay=true\n\
         TryExec={program}\n\
         Exec=\"{program}\"\n\
         Icon={app}\n\
         Terminal=false\n\
         Categories=System;TerminalEmulator;\n\
         StartupWMClass={app}\n\
         X-TerminalArgExec=-e\n\
         X-TerminalArgAppId=--app-id=\n\
         X-TerminalArgTitle=--title=\n\
         X-TerminalArgDir=--dir=\n\
         X-TerminalArgHold=--hold\n"
    ))
}

/// The terminals a list names, with the line each is on. Comments, directives (`/…`) and the
/// `+` and `-` marks for its fallback choice are not among them.
fn entries(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.lines().enumerate().filter_map(|(n, line)| {
        let id = line.trim().split(':').next()?;
        (id.ends_with(".desktop")
            && id.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_'))
        .then_some((n, id))
    })
}

fn without(text: &str, id: &str) -> String {
    let ours: Vec<usize> = entries(text)
        .filter(|(_, other)| *other == id)
        .map(|(n, _)| n)
        .collect();
    text.split_inclusive('\n')
        .enumerate()
        .filter(|(n, _)| !ours.contains(n))
        .map(|(_, line)| line)
        .collect()
}

/// `text` with `id` ahead of the other terminals, below whatever comes before them.
fn first(text: &str, id: &str) -> String {
    let rest = without(text, id);
    let at = entries(&rest)
        .next()
        .map_or(rest.lines().count(), |(n, _)| n);
    let mut lines: Vec<&str> = rest.lines().collect();
    lines.insert(at, id);
    lines.join("\n") + "\n"
}

fn read(path: &Path) -> io::Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Replace `path` whole. A link, as a dotfiles manager makes, stays one.
fn write(path: &Path, text: &str) -> io::Result<()> {
    let path = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let directory = path.parent().expect("a file in a folder");
    fs::create_dir_all(directory)?;
    let mode = fs::metadata(&path).map_or(0o644, |meta| meta.permissions().mode());
    let mut file = tempfile::NamedTempFile::new_in(directory)?;
    file.write_all(text.as_bytes())?;
    file.as_file()
        .set_permissions(fs::Permissions::from_mode(mode))?;
    file.persist(&path)?;
    Ok(())
}

#[cfg(test)]
pub fn place_in(root: &Path, desktops: &str) -> Place {
    let id = "io.example.App.terminal.desktop".to_owned();
    Place {
        lists: lists(&root.join("config"), desktops),
        launcher: Some((
            root.join("data/applications").join(&id),
            launcher("io.example.App", Path::new("/opt/bin/app")).unwrap(),
        )),
        id,
        tool: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn on_and_off_keep_the_other_lines() {
        let root = tempfile::tempdir().unwrap();
        let place = place_in(root.path(), "");
        let list = root.path().join("config/xdg-terminals.list");
        fs::create_dir_all(list.parent().unwrap()).unwrap();
        let before = "# mine\n/disable_cache\n-bad.desktop\nfoot.desktop\nkitty.desktop:new\n";
        fs::write(&list, before).unwrap();
        assert!(!place.status().on);

        place.set(true).unwrap();
        assert!(place.status().on);
        assert_eq!(
            fs::read_to_string(&list).unwrap(),
            "# mine\n/disable_cache\n-bad.desktop\nio.example.App.terminal.desktop\nfoot.desktop\nkitty.desktop:new\n"
        );
        place.set(true).unwrap();
        place.set(false).unwrap();
        assert_eq!(fs::read_to_string(&list).unwrap(), before);
        assert!(!place.status().on);
        assert!(!place.launcher.as_ref().unwrap().0.exists());
    }

    #[test]
    fn a_list_it_made_goes_with_it() {
        let root = tempfile::tempdir().unwrap();
        let place = place_in(root.path(), "");
        place.set(false).unwrap();
        place.set(true).unwrap();
        let (launcher, _) = place.launcher.as_ref().unwrap();
        assert!(place.status().on && launcher.exists());
        fs::write(launcher, "another app's path").unwrap();
        assert!(!place.status().on, "a launcher that no longer starts this");
        place.set(true).unwrap();
        place.set(false).unwrap();
        assert!(!root.path().join("config/xdg-terminals.list").exists());
    }

    #[test]
    fn a_list_for_the_current_desktop_comes_first() {
        let root = tempfile::tempdir().unwrap();
        let place = place_in(root.path(), "Umbriel:GNOME");
        let config = root.path().join("config");
        fs::create_dir_all(&config).unwrap();
        fs::write(config.join("umbriel-xdg-terminals.list"), "# none\n").unwrap();
        fs::write(config.join("gnome-xdg-terminals.list"), "foot.desktop\n").unwrap();
        fs::write(config.join("xdg-terminals.list"), format!("{}\n", place.id)).unwrap();
        assert!(!place.status().on, "GNOME's list is read before it");
        place.set(true).unwrap();
        assert!(place.status().on);
        assert_eq!(
            fs::read_to_string(config.join("gnome-xdg-terminals.list")).unwrap(),
            format!("{}\nfoot.desktop\n", place.id)
        );
        place.set(false).unwrap();
        assert!(!config.join("xdg-terminals.list").exists(), "both are out");
    }

    #[test]
    fn a_linked_list_stays_a_link() {
        let root = tempfile::tempdir().unwrap();
        let place = place_in(root.path(), "");
        let config = root.path().join("config");
        fs::create_dir_all(&config).unwrap();
        let real = root.path().join("dotfiles-list");
        fs::write(&real, "foot.desktop\n").unwrap();
        let link = config.join("xdg-terminals.list");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        place.set(true).unwrap();
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        assert!(fs::read_to_string(&real).unwrap().starts_with(&place.id));
    }
}
