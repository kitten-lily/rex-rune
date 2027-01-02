# Contributor and agent guide

Rex Rune is a native Linux client for Rex terminal servers, in Rust on Rune. See [README.md](README.md), [PRODUCT.md](PRODUCT.md) (product principles) and [DESIGN.md](DESIGN.md) (design system).

## Build and test

```sh
cargo build --locked --release --bin rex-rune          # the app
cargo test --locked --all-features                      # unit and headless UI tests
cargo fmt --all -- --check
cargo clippy --locked --all-targets --all-features -- -D warnings

# Protocol-only binaries (no UI libraries needed):
cargo run --locked --no-default-features --bin rex-probe
cargo run --locked --no-default-features --bin rex-workspace-probe

# Vendored SDK tests:
cargo test --manifest-path vendor/rexrs/Cargo.toml --all-features
cargo test --locked --manifest-path vendor/rune-accesskit-atspi-common/Cargo.toml
```

CI: Rust 1.99.1 via `mise.toml` (no `rust-toolchain.toml`; source builds use Rust 1.99+); Clippy clean on stable. Requirements (README): Rust 1.99+, Zig 0.17.x for `ghostty-vt`, Linux graphics/input, macOS Xcode CLT, Windows MSVC + VS C++ Build Tools. Commit `Cargo.lock`; keep `--locked`. `.github/workflows/ci.yml`: PRs outside `**/*.md`/`docs/**` (`paths-ignore`, `labeled` included) run Linux checks, `Release packaging`, `Private SSH install fixture`; `changes` starts heavy `Nix` (both arch), `macOS`, `Windows` only if paths changed or PR has `merge-candidate` (fail-open all on incomplete list). Adding `merge-candidate`, or pushing to a labeled PR, runs all three. `master` runs `Linux`, `Nix + Cachix`, `macOS`, `Windows`, pushes `./result` to `rex-rune` Cachix (`release.yml` pins `v*` from isolated `cachix`; `cachix-pin.yml` backfills/recovers push+pin); `workflow_dispatch` runs all but `Nix + Cachix`. macOS builds/tests. Windows builds MSVC, unit/headless UI suite, no-UI VT/keymap tests, Clippy, `--version`, `--help`; native Windows UI/real server untested.

Captures run individually under `REX_TEST_SNAP_DIR` in a fresh dir. A single-colour frame fails before PNG writing and reports actual adapter (NVIDIA GL under private Xvfb can hit this, #339). Linux Rune tries Vulkan unless `RUNE_GPU_BACKEND=gl`/`gles`; if GL is fallback, unset it and point `VK_DRIVER_FILES` at a working Vulkan ICD manifest ([NVIDIA Xvfb example](docs/ARCHITECTURE.md#nvidia-vulkan-snapshot-example)). `RUNE_PRESENT_MODE` affects only native window surfaces, not offscreen frames. Only deliberately solid-frame tests may use `CaptureContent::UniformAllowed`.

Some probes create sessions on the configured Rex server. `x11-smoke.py`, `rune-acceptance-x11.py`, `wayland-seat-smoke.py` require `REX_SERVER` naming disposable server (exit otherwise); other `scripts/` start their own; client scripts honour `REX_BIN`. Run only on a disposable server/socket you control; check docstrings. `floating-layers-private.py`/`floating-drag-private.py` prove floating-layer lifecycle and header drag-move, 8-way resize, Escape cancel (no PTY leak), raise-on-grab, two-client geometry convergence on server/Xvfb/two clients, redacted receipts outside removed run root. `rex-download-probe <unix endpoint> <work dir>` creates a session and downloads real files; refuses default per-user socket. Pointer-selection scripts pin `pane_padding`/`pane_header` (hidden; lone-pane header doesn't move grid) in private `workspace.json`, using `grid_origin` (`rune-acceptance-x11.py`). Real-input UI scripts need built binary/tools.

## CI runners

`shuv1337/rex-rune` is public: all jobs use free GitHub-hosted runners `ubuntu-24.04` (Linux x64 CI/release), `ubuntu-24.04-arm`, `macos-15`, `windows-2025`. Never use Jog runners (`jog-*` labels). Keep existing job names.

## Code layout

- `src/lib.rs`: UI-free protocol/model library (connection, transport, terminal/copy mode, settings, sessions, OS-neutral `platform/`, `bin/` probes). `src/main.rs` + `src/app/`: Rune UI (workspace, panes, tabs, settings UI, input, views; OS pieces in `src/app/platform/`).
- `vendor/`: patched Rune, rexrs, ghostty-vt, fontique, rune-accesskit-atspi-common (`[patch]` in `Cargo.toml`; see [Vendored patches](#vendored-patches)). `scripts/`, `examples/`, `resources/`, `docs/`: checks/probes, packaging/installer, assets/fonts/pacman helper, API/parity/plans/subsystem docs.

For the full file-by-file module encyclopedia, subsystem invariants, test matrices and API history, read [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) on demand.

## Conventions

- Match surrounding style; `cargo fmt` and clippy clean with `-D warnings`.
- Feature questions default to parity with official Rex clients ([PRODUCT.md](PRODUCT.md)); [docs/parity-rules.md](docs/parity-rules.md) marks firm rules, defaults and unbuilt features. Its four "Agreed in principle only" changes (opening `file:` links, Open on downloads, more remote-control verbs, client port forwarding) each needs its own PR and security review; until then do not touch that code.
- Terminal content (colours incl.) and split geometry are server-owned. Only client-declared `terminal.set_theme` changes them: applied when this client owns the block or none does, else deferred until ownership (like resize). Never invent layout; nothing local changes what server/other clients see. Drawing changes only via local display options (opt-in settings, default-background substitution in [DESIGN.md](DESIGN.md)); otherwise never recolour output.
- Ordinary attachment never requests server start/stop/reconfiguration or creates/destroys sessions. A server may start via socket activation if user configured it; creation is always an explicit user action.
- Failed input is never replayed automatically; transport failure pauses affected panes.
- Defaults come in two sets from one table (`keymap::defaults_on`): Control on Linux/Windows, Command on macOS; add defaults there, Mac spelling only where habit differs.
- Effective workspace shortcuts consume their keys; every binding is removable/replaceable. Ordinary keys flow through `client.key`, releases only when press was sent. Only explicit `pane.send_key` uses `block.event` to bypass Lua bindings.
- Remote availability is decided exhaustively in `Spec::remote()`, default deny. Consent belongs to saved host, not requester; replies stay on their connection epoch. Keep allowed-set test pinned.
- Two clocks, never one (#314): `Workspace::last_keypress` (any main-view/terminal-search key, shortcuts included) is read only by the `rex.ui` prompt idle rule; `Workspace::last_terminal_input` (last input accepted by a live terminal) only by the 1.5 s remote-navigation pause (`remote::TYPING`). Terminal-typing sites (`client.key` presses/repeats, `pane.send_key` press, composed text, clipboard/primary pastes, Insert path, Go to directory) call `Workspace::typed_into_terminal` once accepted; releases, lock keys, pointer input, uploads do not (`remote_typing_tests.rs`).
- Terminal cells never tween: state shows on arrival; terminals take final size immediately (no intermediate resizes) while visible pane cards move as a unit under **Animation style** (`theme::chrome_motion`, `chrome_pair`, `pop_motion`, `fade_in`; `Off`/reduced motion set `cx.reduced_motion(true)`). Cursor blink (`cursor_blink.rs`) and glide (`cursor_glide.rs`) are opt-ins stopped by reduced motion: on/off or moved in one frame, no fade. Smooth scrolling/copy flash (neither built) must not ease cell text/colour/position. Terminal elements (`term::grid`, `row_pass`, `image_el`, `term/preview.rs`) use `.instant_changes()` + `.motion(theme::STILL)` (`Spring::NONE`); entrance/exit springs stay on `Transition`; spring/fade rules: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md#terminal-cell-animation-rules) (#242).
- UI changes follow [DESIGN.md](DESIGN.md); verify in a rendered build (`-- --snap out.png`), not just code.
- Add tests for protocol/state-machine changes; headless UI tests in `src/app/tests.rs` cover focus/dialog behavior. `runtime`/`runtime_at` build a headless window; `polled_runtime`/`polled_runtime_at` also run app poll hook every frame (selection reveal, notice expiry, timers), so tests never call `app::poll`. Snapshot tests use `pane_verb_tests::studio` (`app_fonts`, `Camera` on); `Camera::snap` sizes from viewport.
- Tests own their files: fixtures create an exclusive folder under `TMPDIR` (`app::scratch::Folder`, `download::tests::Temp`), removed on drop even on failure. No fixed/shared paths, hand-written cleanup, or anything the test did not create; see [docs/test-fixtures.md](docs/test-fixtures.md). Unix sockets fit `sun_path` (107 B Linux, 103 macOS) with `TMPDIR`; fake `ssh` forward tests pass `ssh::tunnel_fixture::TunnelDir`, not a `tempfile` folder (#413), failing at once with lengths if `TMPDIR` too long.
- OS `cfg` goes in `src/platform` (library) or `src/app/platform` (app), not call sites. Unsupported platform capabilities say so there, so features are omitted, not failed quietly. Linux-only tests (`/proc`, installer) stay behind that boundary; keep macOS CI green.
- Keep README claims honest: don't document unimplemented/unchecked features.
- Client was `rex-linux` through 0.7.x; keep that name in four places for updates: signed release metadata product id, bridge tarballs, `rex-linux` command, `[rex-linux]` package repo. [docs/releases.md](docs/releases.md#the-rex-linux-bridge) covers dependencies/retirement.
- Outside PRs are rejected. Never ask or invite contributors to open PRs in issue replies; welcome issues (including fork commits/branches), harvest fork changes per [`docs/fork-harvest-2026-11.md`](docs/fork-harvest-2026-11.md), credit authors with `Co-authored-by:`, mention them in [CHANGELOG.md](CHANGELOG.md).

## Vendored patches

`vendor/rune`, `vendor/rexrs`, `vendor/ghostty-vt`, `vendor/fontique` and `vendor/rune-accesskit-atspi-common` are upstream snapshots plus small documented patches, wired through `[patch]` in `Cargo.toml`. Rules:

- Keep patches minimal; describe in vendor [README](vendor/rune/README.md) or `REX-RUNE.md`. From Rune only `rune` and `rune-accesskit-atspi-common` are vendored; other crates/registry patches use its pinned git revision.
- [Fontique](vendor/fontique/REX-RUNE.md) is pinned crates.io release; its Linux catalog keeps installed families visible when fontconfig ranks another first. Remove path patch once Rune's registry release passes `installed_family_survives_prepend_first`.
- [rune-accesskit-atspi-common](vendor/rune-accesskit-atspi-common/REX-RUNE.md) is Rune's internal AT-SPI crate at pinned revision; it re-filters clipping node children on move/resize so scrolled-in rows reach AT-SPI (#271). On Rune bump first run its five #271 tests on new upstream adapter without behavior patch; drop git-source override once they pass, else re-make from Rune's `vendor/accesskit_atspi_common` and re-apply change/tests (`cargo test --locked --manifest-path vendor/rune-accesskit-atspi-common/Cargo.toml`).
- Do not mix unrelated edits into vendored code; changes that could go upstream should.
- Preserve upstream licenses/attribution. Bumping a pin updates `Cargo.toml`, vendored copy/README together, then re-runs tests above. Rex disables Rune default features and names those used; compare upstream defaults, since a new default (`x11` was) must be added in `Cargo.toml`.
- Nix (`nix/package.nix`) sets `DT_RUNPATH` in `postFixup` via `patchelf --add-rpath` after stdenv's `--shrink-rpath`, so `xdg-open`/children inherit env; `installCheckPhase` asserts ELF binary, every runtime library path, `env -i ... --version`; sources pinned by hash. Rune bump updates `rune-kit` hash in `cargoLock.outputHashes` and checks `rune-paint` ships WGSL shaders for flat vendor tree (Rune #6989); `ghostty-vt` bump updates Ghostty archive/Zig dep hash. CI/release prefetch Ghostty archive/Zig with retries via `scripts/prefetch-ghostty.py` (checked by `scripts/test-prefetch-ghostty.py`) from `GHOSTTY.lock`; CI caches Zig packages, `release.yml` never restores (`--fresh-cache`). Update `docs/building.md` Windows URL/hash.
- Remove a patch once upstream provides an equivalent.
- Regenerate rexrs types with `python3 codegen/generate.py` (from `vendor/rexrs`), never edit generated files by hand.
