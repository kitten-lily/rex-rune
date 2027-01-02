//! Running inside Flatpak, where every window is its own sandbox.
//!
//! Each launch gets its own process ids and its own `$XDG_RUNTIME_DIR`, so neither can be
//! used to tell one window from another or to find the others. The one folder all windows of
//! the app share is `$XDG_RUNTIME_DIR/app/<app id>`, and the instance id in `/.flatpak-info`
//! names the sandbox. Outside Flatpak everything here falls back to what it replaces.
use std::{path::PathBuf, sync::OnceLock};

#[derive(Debug, PartialEq, Eq)]
struct Sandbox {
    app: String,
    instance: u32,
    /// Where the app is installed on the host.
    path: Option<PathBuf>,
}

fn sandbox() -> Option<&'static Sandbox> {
    static SANDBOX: OnceLock<Option<Sandbox>> = OnceLock::new();
    SANDBOX
        .get_or_init(|| {
            if !cfg!(target_os = "linux") {
                return None;
            }
            parse(&std::fs::read_to_string("/.flatpak-info").ok()?)
        })
        .as_ref()
}

/// Flatpak writes this file itself, and the app can't change it.
fn parse(info: &str) -> Option<Sandbox> {
    let (mut group, mut app, mut instance, mut path) = ("", None, None, None);
    for line in info.lines() {
        if line.starts_with('[') {
            group = line;
        } else if let Some((key, value)) = line.split_once('=') {
            match (group, key) {
                ("[Application]", "name") => app = Some(value.to_owned()),
                ("[Instance]", "instance-id") => instance = value.parse().ok(),
                ("[Instance]", "app-path") => path = Some(PathBuf::from(value)),
                _ => {}
            }
        }
    }
    Some(Sandbox {
        app: app?,
        instance: instance?,
        path,
    })
}

/// The Flatpak app id this runs under, which is also its launcher's name.
pub fn app_id() -> Option<&'static str> {
    sandbox().map(|s| s.app.as_str())
}

/// The command on the host that starts this app. Flatpak makes it, and it goes when the app is
/// uninstalled.
pub fn exported_program() -> Option<PathBuf> {
    let sandbox = sandbox()?;
    exported(sandbox.path.as_ref()?, &sandbox.app)
}

/// `program` as a desktop entry can hold it: `None` with characters that would need escaping.
/// No Flatpak installation has them.
pub fn entry_program(program: &std::path::Path) -> Option<&str> {
    program
        .to_str()
        .filter(|p| !p.contains(['"', '`', '$', '\\', '%']) && !p.chars().any(char::is_control))
}

/// `app-path` is `<installation>/app/<id>/<arch>/<branch>/<commit>/files`.
fn exported(path: &std::path::Path, app: &str) -> Option<PathBuf> {
    let root = path
        .ancestors()
        .find(|folder| folder.ends_with(std::path::Path::new("app").join(app)))?
        .parent()?
        .parent()?;
    Some(root.join("exports/bin").join(app))
}

/// The sandbox this process runs in. Process ids mean something only within one.
pub fn instance() -> Option<u32> {
    sandbox().map(|s| s.instance)
}

/// A number for this process that no other running window has: its process id, which
/// in Flatpak is the same small number in every window, so the sandbox's id is added.
pub fn window_process() -> u32 {
    std::process::id().wrapping_add(instance().unwrap_or(0))
}

/// The folder windows find each other in. SSH tunnels stay in [`super::dirs::runtime`],
/// which Flatpak keeps private to each window.
pub fn shared_runtime() -> PathBuf {
    match (app_id(), super::dirs::xdg_runtime()) {
        (Some(app), Some(runtime)) => runtime.join("app").join(app).join(super::dirs::APP),
        _ => super::dirs::runtime(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flatpak_info_names_the_app_and_its_sandbox() {
        let info = "[Application]\nname=org.example.App\nruntime=runtime/x\n\n[Instance]\ninstance-id=3912345678\nname=no\napp-path=/home/a/flatpak/app/org.example.App/x86_64/stable/c0/files\n";
        assert_eq!(
            parse(info),
            Some(Sandbox {
                app: "org.example.App".into(),
                instance: 3912345678,
                path: Some("/home/a/flatpak/app/org.example.App/x86_64/stable/c0/files".into()),
            })
        );
        assert_eq!(
            exported(&parse(info).unwrap().path.unwrap(), "org.example.App"),
            Some("/home/a/flatpak/exports/bin/org.example.App".into())
        );
        // A runtime run on its own has no application, and keeps the ordinary ids.
        assert_eq!(
            parse("[Runtime]\nname=x\n[Instance]\ninstance-id=1\n"),
            None
        );
    }
}
