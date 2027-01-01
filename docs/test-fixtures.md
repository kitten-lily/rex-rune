# Test fixtures: who owns a test's files

A test that writes files owns them, and nothing else's.

## The rule

- A fixture creates a folder of its **own**, under the temporary directory the run was given
  (`TMPDIR`, through `std::env::temp_dir()`), with a name nothing else holds. Creation is
  exclusive (`create_dir`, which fails on an existing path), so a folder already on disk is
  never adopted, emptied or removed: a name that looks like a process id or a counter is not
  proof that this run made it.
- The folder is removed when its owner drops: on success, on a failed assertion and while the
  test unwinds. No test removes its files by hand for cleanup.
- A window relaunched on the same settings path **borrows by test-helper convention**, not
  a Rust lifetime: keep its owning window alive through use. If it must outlive that window,
  use `relaunch_owning` to transfer the guard.
- Never change `TMPDIR` (or any environment variable) inside a test: tests run in parallel in
  one process. Set it in the environment of the run, which every process and child inherits.
- Nothing falls back to a shared `/tmp`: if the run's temporary directory is unusable, the
  fixture says so instead of writing somewhere else.

## Where it lives

- `src/app/scratch.rs`: `Folder` for the app's headless tests, and `claim`, the exclusive
  creation it uses. `Workspace::test_folder` holds the folder a test window's settings file is
  in (`#[cfg(test)]`, `None` for a relaunch and for production).
- `src/download/tests.rs`: `Temp` for the download core's tests, made the same way.
- `src/app/downloads_tests.rs`: each test's downloads folder is a `Folder`, not a bare path.
- `src/app/mock_rex_tests.rs`: `MockRex`, the thread and localhost port of a mock Rex server
  that a real host worker connects to. Dropping it stops the server wherever it waits and waits
  up to 5 seconds to join the thread, so a drop never hangs and a test that fails before the
  worker connects leaves no thread or open port behind (#404). A thread still running after
  that is left detached, with a line on stderr. The app's `HoldingRex` and home `Fake`
  servers use it. The connection tests' servers run as tasks on the test's own runtime and end
  with it.
- `src/ssh/tunnel_fixture.rs`: `TunnelDir`, the folder a test's SSH forward sockets go in,
  with a name short enough for them under a long `TMPDIR` (see
  [Unix sockets and `sun_path`](#unix-sockets-and-sun_path)). The SSH tunnel tests in
  `src/ssh.rs`, `src/connection/ssh_agent_tests.rs` and
  `src/connection/pause_retries_tests.rs` use it.

## Running the suite privately

The suite writes only where the run sends it. A private run keeps every file out of a shared
temporary directory and out of the real home:

```sh
mkdir -p "$HOME/.cache/agent-ws"
RUN=$(mktemp -d "$HOME/.cache/agent-ws/rex-tests.XXXXXXXX")
trap 'rm -rf -- "$RUN"' EXIT
mkdir "$RUN/tmp" "$RUN/home"
TMPDIR="$RUN/tmp" HOME="$RUN/home" cargo test --locked --all-features
```

`TMPDIR` and `HOME` are set for the whole run, not per test: the test process and every child
it starts inherit them, and the app's `~` display keeps its CI meaning (`TMPDIR` outside
`HOME`). After a clean run, `"$RUN/tmp"` is empty again; the shell's trap removes only the
run directory it exclusively created. Stop and report disk or inode exhaustion instead of
sweeping shared temporary directories or caches.

## Unix sockets and `sun_path`

The path of a Unix socket is kept in `sockaddr_un.sun_path`, which has a fixed size: 108
bytes on Linux and 104 bytes on macOS and the BSDs, the terminating NUL included. A path may
therefore be 107 bytes on Linux and 103 on macOS. The whole path counts as it is given to
`bind` or `connect`, the run's `TMPDIR` in front of it included, and a link to a socket has
to fit just as the socket does. A relative `TMPDIR` (`.`, say) counts as the absolute path it
names from the working directory, because that is where `tempfile` makes a fixture's folder;
`TunnelDir` resolves it the same way before it measures or makes anything. A longer path is refused before the system looks at it (Rust
says `path must be shorter than SUN_LEN`), so a client that waits for such a socket to
answer never sees it, however long it waits.

So what a fixture puts after `TMPDIR` comes out of a budget, and the longest path decides
how long `TMPDIR` may be:

| Socket | Bytes after `TMPDIR` | Longest `TMPDIR` |
| --- | --- | --- |
| An SSH forward in a `TunnelDir`: `/tAbCd/ssh-<pid>/<16 hex digits>.sock` | 33 and the digits of the process id: 40 on Linux (seven digits), 38 on macOS (five) | 67 bytes on Linux, 65 on macOS |
| The same forward where it was before #413: `/.tmpAbCdEf/tunnels/ssh-<pid>/<16 hex digits>.sock` | 46 and the digits: 53 on Linux, 51 on macOS | 54 bytes on Linux, 52 on macOS |
| The notification doorbell in `src/platform/notifications.rs`: `/.tmpAbCdEf/notifications-v1/w-<pid>-<n>.sock` | 37 and the digits of the process id and of a counter: 45 on Linux, 43 on macOS while the counter has one digit | 62 bytes on Linux, 60 on macOS |

The forward's own name (`ssh-<pid>/<16 hex digits>.sock`) is the client's and is the same in
a test as in a real run, so only the folder around it can be short. `TunnelDir`
(`src/ssh/tunnel_fixture.rs`) is that folder: its own, made exclusively with a five-byte name
directly under `TMPDIR` and removed when it drops, like every other fixture's. A test whose
fake `ssh` opens a forward passes its path as the tunnel directory, never a folder inside the
test's `tempfile` folder, whose name alone costs 13 bytes more.

When `TMPDIR` is too long even for that, `TunnelDir::new` fails at once and says what to do,
for example with a 68-byte `TMPDIR` on Linux:

```text
TMPDIR is too long for a test's SSH forward: its socket would be <TMPDIR>/t0000/ssh-2046021/8b1837bff4f4abaa.sock (108 bytes), and the path of a Unix socket (sun_path) holds at most 107 bytes on this system. Run the tests with a TMPDIR of at most 67 bytes; <TMPDIR> is 68.
```

It does not move the socket to `/tmp` instead: the rule above holds for sockets too. Before
#413 the same tests waited for a socket nothing could connect to and failed after 5 to 20
seconds with `did not open the forward in time` or a bare `Elapsed(())`, which is what a
`TMPDIR` of about 60 bytes (a workspace's temporary folder) ran into.

Other sockets in the library's tests are files in the test's own `tempfile` folder
(`<TMPDIR>/.tmpAbCdEf/server.sock` and the like) and fail at once when they do not fit, at
their `bind` with the `SUN_LEN` message or where the test unwraps its listener. With the
forwards out of the way the longest of them is the notification doorbell in the table, so
that test is what a long `TMPDIR` now runs into first. On Linux the whole library suite
(`cargo test --locked --all-features --lib`) passes with a `TMPDIR` of 61 bytes; with 67
bytes every tunnel test passes and only
`platform::notifications::tests::reset_restores_the_senders_socket_focus_and_generation_floor`
fails.

The private run under [Running the suite privately](#running-the-suite-privately) has a
`TMPDIR` of `$HOME/.cache/agent-ws/rex-tests.XXXXXXXX/tmp`, 39 bytes longer than `$HOME`: 49
bytes for a ten-byte `$HOME` such as `/home/name`. Some of the app's tests have less room than
the library's; [Remaining gaps](#remaining-gaps) lists them.

## Sockets in private scripts

A Unix socket's path has room for 107 bytes on Linux, which a deeply nested private `HOME` or
`TMPDIR` can use up. `scripts/private_sockets.py` gives a script the folder for its sockets
(its runtime directory, its D-Bus bus, its Wayland display and its Rex server's socket): the
script's own folder when every socket fits there, otherwise a short folder it makes under
`/tmp` with `tempfile.mkdtemp` and removes when it ends, failed or stopped by SIGTERM runs
included. `server-settings-x11.py`, `restart-after-update-wayland-private.py` and
`window-controls-private.py` use it. It is the only folder these three Linux scripts make under
`/tmp` instead of the run's `TMPDIR` (Xvfb keeps its own display lock and socket there), and
the folder is still their own exclusive one.

## What the tests prove

- A folder is under the run's `TMPDIR`, two fixtures get different folders, and dropping one
  removes its files while a sibling folder stays.
- A name that is already on disk is refused, and what it holds stays.
- A test that fails after making its folder still removes it.
- A mock Rex server dropped before any client connects stops at once: its thread ends and its
  port refuses connections.
- A `TunnelDir` is directly under the run's `TMPDIR` with a five-byte name, two of them
  differ, a socket at a forward's path in it can be bound and connected to, and dropping one
  removes it while its sibling stays. A 60-byte temporary directory leaves room for a
  forward, the longest one that does is accepted, and one byte more is refused before
  anything is made, in words that name `sun_path`, both lengths and the longest `TMPDIR`
  that works. A relative base is measured at the absolute path it names from the working
  directory, so a short relative name that is too long from there is refused as too long. `a_forward_opens_under_a_sixty_byte_temporary_directory` opens a real forward
  through a fake `ssh` with everything under a folder whose path is 60 bytes.
- A relaunched window leaves the first window's file alone, and the window that made the folder
  removes it when it drops.
- Path-display checks require an exact fitting path, meaningful retained text at both ends of
  a shortened path, and the dialog's exact full accessible folder identity. Known wrong paths
  and generic `…downloads` labels are rejected without using the display producer as oracle.
- The custom-settings import test explicitly supplies `custom-settings.json` inside its owned
  folder, so hardcoding the default `workspace.json` notice is detected.

## Remaining gaps

The settings, shortcuts, typography and recent-path fixtures in `src/settings*` use
`tempfile` folders of their own, and the app's font-override, theme-picker and OMP fixtures
use `Folder`s, so a full run leaves no `rex-*.json` file or `.json.lock` sidecar behind (#259).
These still write PID-named files directly under `std::env::temp_dir()` and clean up by hand,
so they honour `TMPDIR` (a private run keeps their files private) but a failing test can leave
one behind: the fixtures in `src/app/fonts.rs`, `src/connection/tests.rs`, `src/ssh.rs`,
`src/ssh/setup.rs`, `src/update.rs`, `src/upload.rs`, `src/terminal_theme.rs` and
`src/bin/update_probe.rs`, plus the screenshot fixtures in the capture tests. Moving one to a
`Folder`-style guard is a small change. `Cleanup::keep` in the production installer is not a
test fixture and is unchanged.

`short_dir` in `src/connection/tailnet_relay_tests.rs` still makes its socket folder under
`/tmp`, not under the run's `TMPDIR`: it is the test's own exclusive `tempfile` folder and is
removed when it drops, but a private run does not keep it private. A `TunnelDir`-style short
folder under `TMPDIR` would do there too.

Three other tests bind a socket with less room than a `TunnelDir` gives the forwards
(see [Unix sockets and `sun_path`](#unix-sockets-and-sun_path)). Each fails at once, not
after a wait, but none of them names the path's length, and each would get its room back
from a shorter folder of its own. On Linux with a seven-digit process id:

- `app::platform::session_link::tests::forwarding_leaves_untrusted_directories_and_socket_entries_alone`
  binds `rex-test-<pid>-<n>-link-trust/r/l/s/w<pid>-<m>.sock`, 52 to 56 bytes after `TMPDIR`
  with its two counters: room for a `TMPDIR` of 51 to 55 bytes.
- `app::platform::launcher::tests::icon_changed_signal_is_emitted_on_a_private_bus` gives
  `dbus-daemon` the socket `rex-test-<pid>-<n>-launcher-signal/bus`, 39 to 42 bytes after
  `TMPDIR`, and `dbus-daemon` refuses a path of more than 99 bytes (`Socket name too long`):
  room for a `TMPDIR` of 57 to 60 bytes.
- `platform::notifications::tests::reset_restores_the_senders_socket_focus_and_generation_floor`
  binds `notifications-v1/w-<pid>-<n>.sock` in an ordinary `tempfile` folder: room for a
  `TMPDIR` of about 62 bytes.

So with a 61-byte `TMPDIR` on Linux, `cargo test --locked --all-features` passes the whole
library suite and then stops at the first two in the app's tests; with the default `TMPDIR`
it passes in full.
