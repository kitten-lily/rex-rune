//! Test-only: the folder a test's forward sockets go in (#413).
//!
//! A forward's local end is `<folder>/ssh-<pid>/<16 hex digits>.sock`, and the path of a Unix
//! socket has to fit `sun_path`: 104 bytes on macOS and the BSDs, 108 on Linux, the last of
//! them its closing NUL. In a `tunnels` folder inside a test's ordinary `tempfile` folder
//! that path is about 53 bytes longer than `TMPDIR`, which a 60-byte `TMPDIR` has no room
//! for on Linux: the fake `ssh` makes its link, nothing can connect to a path that long,
//! and the test waits until `Tunnel::open_with` or its own patience gives up.
//!
//! A [`TunnelDir`] is a folder with a five-byte name directly under `TMPDIR`, so a forward's
//! path is at most 40 bytes longer than `TMPDIR`. When even that does not fit it says so at
//! once, with the lengths, instead of timing out. It never goes to `/tmp` instead: see
//! `docs/test-fixtures.md`.
//!
//! What counts is the path the socket really gets. `tempfile` makes a relative folder
//! absolute from the working directory, so a relative `TMPDIR` (`.`, say) is resolved the
//! same way here before anything is measured or made: [`resolved`].

use std::path::{Component, Path, PathBuf};

/// The folder's name: this prefix and [`RANDOM`] characters.
const PREFIX: &str = "t";
const RANDOM: usize = 4;

/// A private folder of one test's own for [`super::Tunnel::open_with`]'s `tunnel_dir`,
/// removed with everything in it when it drops.
pub(crate) struct TunnelDir(tempfile::TempDir);

impl TunnelDir {
    /// A folder under the run's `TMPDIR`. Panics with the lengths when a forward's socket
    /// in it would not fit `sun_path`.
    pub(crate) fn new() -> Self {
        Self::new_in(&std::env::temp_dir()).unwrap_or_else(|error| panic!("{error}"))
    }

    /// A folder under `base`, or why a forward's socket in it would not fit. A relative
    /// `base` is measured, and the folder made, at the absolute path it names from the
    /// working directory. Nothing is made for a `base` that is too long.
    pub(crate) fn new_in(base: &Path) -> Result<Self, String> {
        let base = resolved(base)?;
        check(&base)?;
        tempfile::Builder::new()
            .prefix(PREFIX)
            .rand_bytes(RANDOM)
            .tempdir_in(&base)
            .map(Self)
            .map_err(|error| format!("no tunnel folder in {}: {error}", base.display()))
    }

    pub(crate) fn path(&self) -> &Path {
        self.0.path()
    }
}

/// How many bytes the path of a Unix socket may have here: `sun_path` less its closing NUL.
pub(crate) fn socket_path_limit() -> usize {
    std::mem::size_of::<libc::sockaddr_un>() - std::mem::offset_of!(libc::sockaddr_un, sun_path) - 1
}

/// `base` as the absolute path a folder made in it gets: itself when it is absolute, and
/// otherwise under the working directory, as `tempfile` resolves it, without its `.`
/// components. Nothing on disk is read, so links stay as they are written.
fn resolved(base: &Path) -> Result<PathBuf, String> {
    if base.is_absolute() {
        return Ok(base.to_path_buf());
    }
    let mut path = std::env::current_dir().map_err(|error| {
        format!(
            "no working directory to resolve the relative {} from: {error}",
            base.display()
        )
    })?;
    path.extend(
        base.components()
            .filter(|component| *component != Component::CurDir),
    );
    Ok(path)
}

/// The run's `TMPDIR` as an absolute path: what a test compares a fixture's folder with,
/// and what stands in for a temporary directory of a given length when `TMPDIR` is that long.
pub(crate) fn temp_base() -> PathBuf {
    resolved(&std::env::temp_dir()).unwrap_or_else(|error| panic!("{error}"))
}

/// A folder under the run's `TMPDIR` whose absolute path is exactly `bytes` long, for a test
/// that needs a temporary directory of a known length without changing `TMPDIR`. `None` when
/// `TMPDIR` is already too long for a folder with a name of its own to come out at `bytes`.
pub(crate) fn folder_of_length(bytes: usize) -> Option<tempfile::TempDir> {
    let base = temp_base();
    // What `base` and the separator after it take up.
    let taken = base.join("x").as_os_str().len() - 1;
    let random = bytes.checked_sub(taken + PREFIX.len())?;
    if random < RANDOM {
        return None;
    }
    let folder = tempfile::Builder::new()
        .prefix(PREFIX)
        .rand_bytes(random)
        .tempdir_in(&base)
        .unwrap();
    assert_eq!(folder.path().as_os_str().len(), bytes);
    Some(folder)
}

/// The path a forward's socket would have in a [`TunnelDir`] under the absolute `base`.
fn socket_under(base: &Path) -> PathBuf {
    let folder = base.join(format!("{PREFIX}{}", "0".repeat(RANDOM)));
    super::Target::parse("ssh://tunnel-fixture")
        .expect("a valid endpoint")
        .expect("an ssh endpoint")
        .local_socket_in(&folder)
}

/// The longest `base`, in bytes, that still leaves room for a forward's socket.
fn longest_base() -> usize {
    let base = Path::new("/x");
    socket_path_limit() + base.as_os_str().len() - socket_under(base).as_os_str().len()
}

fn check(base: &Path) -> Result<(), String> {
    let socket = socket_under(base);
    let (length, limit) = (socket.as_os_str().len(), socket_path_limit());
    if length <= limit {
        return Ok(());
    }
    Err(format!(
        "TMPDIR is too long for a test's SSH forward: its socket would be {} ({length} bytes), \
         and the path of a Unix socket (sun_path) holds at most {limit} bytes on this system. \
         Run the tests with a TMPDIR of at most {} bytes; {} is {}.",
        socket.display(),
        longest_base(),
        base.display(),
        base.as_os_str().len(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::{SocketAddr, UnixListener, UnixStream};

    /// An absolute path of exactly `bytes` bytes that names nothing.
    fn path_of(bytes: usize) -> PathBuf {
        PathBuf::from(format!("/{}", "x".repeat(bytes - 1)))
    }

    #[test]
    fn the_limit_is_the_longest_path_the_system_takes_for_a_socket() {
        let limit = socket_path_limit();
        assert!(SocketAddr::from_pathname(path_of(limit)).is_ok(), "{limit}");
        assert!(SocketAddr::from_pathname(path_of(limit + 1)).is_err());
        // Linux has 108 bytes; macOS and the BSDs have 104.
        assert!([103, 107].contains(&limit), "{limit}");
    }

    #[test]
    fn a_sixty_byte_temporary_directory_leaves_room_for_a_forward() {
        let base = path_of(60);
        assert_eq!(check(&base), Ok(()));
    }

    #[test]
    fn a_base_that_is_too_long_is_refused_at_once_with_the_lengths() {
        let longest = longest_base();
        assert_eq!(check(&path_of(longest)), Ok(()));
        let base = path_of(longest + 1);
        let error = check(&base).unwrap_err();
        let limit = socket_path_limit();
        for part in [
            "TMPDIR is too long".to_owned(),
            "sun_path".to_owned(),
            format!("({} bytes)", limit + 1),
            format!("at most {limit} bytes on this system"),
            format!("a TMPDIR of at most {longest} bytes"),
            format!("{} is {}.", base.display(), longest + 1),
        ] {
            assert!(error.contains(&part), "{part:?} is not in {error:?}");
        }
        // The same refusal before anything is made on disk.
        let own = tempfile::tempdir().unwrap();
        let deep = own.path().join("y".repeat(longest));
        std::fs::create_dir(&deep).unwrap();
        let refused = TunnelDir::new_in(&deep).err().expect("too long");
        assert!(refused.contains("sun_path"), "{refused}");
        assert_eq!(std::fs::read_dir(&deep).unwrap().count(), 0);
    }

    #[test]
    fn a_relative_base_is_measured_at_the_absolute_path_it_names() {
        let here = std::env::current_dir().unwrap();
        let absolute = path_of(60);
        assert_eq!(resolved(&absolute), Ok(absolute.clone()));
        for (relative, expected) in [
            ("", here.clone()),
            (".", here.clone()),
            ("./", here.clone()),
            ("scratch", here.join("scratch")),
            ("./scratch/./tmp", here.join("scratch/tmp")),
            ("../scratch", here.join("../scratch")),
        ] {
            let path = resolved(Path::new(relative)).unwrap();
            assert!(path.is_absolute(), "{relative:?}");
            assert_eq!(path.as_os_str(), expected.as_os_str(), "{relative:?}");
        }
        assert!(temp_base().is_absolute());

        // A short relative name that is too long from the working directory is refused as
        // too long, not looked for: measured as written it would have passed the check.
        let longest = longest_base();
        let taken = here.join("x").as_os_str().len() - 1;
        let name = "y".repeat((longest + 1).saturating_sub(taken).max(1));
        let relative = Path::new(&name);
        assert!(relative.as_os_str().len() <= longest);
        assert_eq!(check(relative), Ok(()), "what the unresolved path measures");
        let error = TunnelDir::new_in(relative).err().expect("too long");
        let base = here.join(relative);
        for part in [
            "TMPDIR is too long".to_owned(),
            "sun_path".to_owned(),
            format!("{} is {}.", base.display(), base.as_os_str().len()),
        ] {
            assert!(error.contains(&part), "{part:?} is not in {error:?}");
        }
        assert!(!relative.exists() && !base.exists(), "nothing was made");
    }

    #[test]
    fn a_folder_is_the_tests_own_holds_a_working_socket_and_goes_when_dropped() {
        let base = temp_base();
        let (first, second) = (TunnelDir::new(), TunnelDir::new());
        assert_eq!(first.path().parent(), Some(base.as_path()));
        assert_ne!(first.path(), second.path());
        assert_eq!(
            first.path().file_name().unwrap().len(),
            PREFIX.len() + RANDOM
        );

        let target = super::super::Target::parse("ssh://me@box")
            .unwrap()
            .unwrap();
        let socket = target.local_socket_in(first.path());
        assert_eq!(
            socket.as_os_str().len(),
            socket_under(&base).as_os_str().len(),
            "the check measures the path a forward really gets"
        );
        std::fs::create_dir(socket.parent().unwrap()).unwrap();
        let _listener = UnixListener::bind(&socket).unwrap();
        UnixStream::connect(&socket).unwrap();

        let (gone, kept) = (first.path().to_path_buf(), second.path().to_path_buf());
        drop(first);
        assert!(!gone.exists());
        assert!(kept.is_dir(), "a sibling's folder stays");
    }

    #[test]
    fn a_folder_of_a_given_length_is_that_long_and_under_the_temporary_directory() {
        let base = temp_base();
        let bytes = base.join("x").as_os_str().len() - 1 + PREFIX.len() + RANDOM + 7;
        let folder = folder_of_length(bytes).expect("room for a name");
        assert_eq!(folder.path().as_os_str().len(), bytes);
        assert_eq!(folder.path().parent(), Some(base.as_path()));
        assert!(folder_of_length(bytes - 8).is_none(), "no room for a name");
        assert!(folder_of_length(0).is_none());
    }
}
