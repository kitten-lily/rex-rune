//! Smooth cursor movement (`cursor_glide.rs`): off by default, one glide on the injected
//! clock from the old cell to the new one, no frames asked for at rest, and no glide for a
//! cursor that something other than its program moved.
use super::pane_verb_tests::{framed_terminal, rect};
use super::*;
use rex_rune::settings::terminal::LocalEcho;
use rex_rune::terminal::Renderer;
use std::sync::Arc;
use std::time::{Duration, Instant};

const CURSOR: &str = "gblock:a/cursor";
const FRAME: f64 = 1. / 60.;

struct Rig {
    rt: Runtime<Workspace>,
    host: flume::Receiver<HostCommand>,
    pty: flume::Receiver<HostCommand>,
    terminal: ghostty_vt::Terminal,
}

/// A one-pane tab at a prompt, polled as the app is, at rest.
fn gliding(on: bool) -> Rig {
    let (mut ws, host) = tabbed_workspace("single");
    ws.settings.terminal.cursor_glide = on;
    let (sender, pty) = flume::unbounded();
    let terminal = framed_terminal(&mut ws, "block:a", &sender, b"$ ");
    let mut rt = polled_runtime(ws);
    // The fixture's first layout schedules a window-size save on the real clock.
    rt.update(|s, _| s.resized = None);
    rt.frame(2.);
    rt.frame(FRAME);
    host.drain();
    pty.drain();
    let mut rig = Rig {
        rt,
        host,
        pty,
        terminal,
    };
    rig.show();
    rig.rt.frame(FRAME);
    rig
}

impl Rig {
    /// The program writes `output`, and its frame reaches the pane as a host wake brings it.
    fn output(&mut self, output: &[u8]) {
        self.terminal.vt_write(output);
        self.show();
    }

    /// The terminal's frame as the data worker publishes it.
    fn show(&mut self) {
        let mut frame = Renderer::new().unwrap().frame(&self.terminal).unwrap();
        frame.viewport_active = self.terminal.is_viewport_active().unwrap();
        let frame = Arc::new(frame);
        self.rt.update(move |s, _| {
            let key = s.term_key("block:a");
            let next = s.terminals[&key]
                .frame
                .as_ref()
                .map_or(1, |frame| frame.output_position + 1);
            let mut frame = frame;
            Arc::make_mut(&mut frame).output_position = next;
            s.terminals[&key].connection.model.lock().unwrap().frame = Some(frame);
            s.refresh_terminal(&key);
        });
    }

    /// A key reaches the terminal, as the window's keyboard sends it.
    fn type_key(&mut self, ch: char) {
        self.rt.key(KeyEvent {
            key: Key::Text(ch.to_string()),
            mods: Mods::default(),
        });
    }

    /// Where the cursor is drawn, in cells from the pane's top left corner.
    fn at(&self) -> (f32, f32) {
        let (grid, cursor) = (rect(&self.rt, "grid:block:a"), rect(&self.rt, CURSOR));
        let cell = self.rt.state.metrics().cell;
        (
            (cursor[0] - grid[0]) / cell.0,
            (cursor[1] - grid[1]) / cell.1,
        )
    }

    fn is_at(&self, x: f32, y: f32) -> bool {
        let at = self.at();
        (at.0 - x).abs() < 0.01 && (at.1 - y).abs() < 0.01
    }

    fn moving(&self) -> bool {
        self.rt.state.cursor_glide.moving()
    }

    /// Draws until the cursor is at rest; how long that took.
    fn land(&mut self) -> f64 {
        let began = self.rt.clock();
        while self.moving() {
            assert!(self.rt.clock() - began < 1., "a glide ends");
            self.rt.frame(FRAME);
        }
        self.rt.clock() - began
    }
}

#[test]
fn off_draws_the_cursor_on_its_new_cell_at_once_and_asks_for_no_frame() {
    let mut rig = gliding(false);
    assert!(rig.is_at(2., 0.));
    rig.output(b"\x1b[4;12H");
    rig.rt.frame(FRAME);
    assert!(rig.is_at(11., 3.) && !rig.moving());
    assert_eq!(rig.rt.wake_deadline(), None);
}

#[test]
fn the_cursor_glides_to_its_new_cell_without_overshoot_and_then_rests() {
    let mut rig = gliding(true);
    assert!(rig.is_at(2., 0.) && !rig.moving());
    assert_eq!(
        rig.rt.wake_deadline(),
        None,
        "a cursor at rest costs nothing"
    );

    rig.output(b"\x1b[4;12H");
    rig.rt.frame(FRAME);
    assert!(rig.moving());
    let mut last = rig.at();
    let mut between = 0;
    while rig.moving() {
        assert!(
            rig.rt.wake_deadline().is_some(),
            "the next frame is asked for"
        );
        // Typing goes to the new cell from the first frame.
        let (grid, ime) = (rect(&rig.rt, "grid:block:a"), rect(&rig.rt, "gblock:a/ime"));
        let cell = rig.rt.state.metrics().cell;
        assert!((ime[0] - grid[0] - 11. * cell.0).abs() < 0.5);
        rig.rt.frame(FRAME);
        let at = rig.at();
        assert!(at.0 >= last.0 - 0.01 && at.1 >= last.1 - 0.01, "never back");
        assert!(at.0 <= 11.01 && at.1 <= 3.01, "never past its cell");
        between += usize::from(at.0 > 2.5 && at.0 < 10.5);
        last = at;
        assert!(between < 60);
    }
    assert!(between >= 3, "drawn on the way: {between}");
    assert!(rig.is_at(11., 3.));
    rig.rt.frame(FRAME);
    assert_eq!(rig.rt.wake_deadline(), None);
    assert!(rig.host.is_empty() && rig.pty.is_empty(), "nothing is sent");
}

#[test]
fn a_glide_is_short_follows_a_new_target_and_does_not_depend_on_the_frame_rate() {
    let mut rig = gliding(true);
    rig.output(b"\x1b[4;12H");
    rig.rt.frame(FRAME);
    let took = rig.land();
    assert!((0.05..0.3).contains(&took), "{took}");

    // The program moves it again on the way.
    rig.output(b"\x1b[1;1H");
    rig.rt.frame(FRAME);
    rig.rt.frame(FRAME);
    assert!(rig.moving());
    rig.output(b"\x1b[4;30H");
    rig.rt.frame(FRAME);
    rig.land();
    assert!(rig.is_at(29., 3.));

    // One long step or many short ones reach the same place.
    let after = |steps: u32| {
        let mut rig = gliding(true);
        rig.output(b"\x1b[4;40H");
        rig.rt.frame(FRAME);
        for _ in 0..steps {
            rig.rt.frame(0.05 / f64::from(steps));
        }
        assert!(rig.moving());
        rig.at()
    };
    let (one, many) = (after(1), after(12));
    assert!((one.0 - many.0).abs() < 0.05, "{one:?} {many:?}");
}

#[test]
fn a_cursor_its_program_did_not_move_across_the_screen_lands_at_once() {
    // Another screen.
    let mut rig = gliding(true);
    rig.output(b"\x1b[?1049h\x1b[3;20H");
    rig.rt.frame(FRAME);
    assert!(rig.is_at(19., 2.) && !rig.moving());

    // Hidden, moved and shown again.
    rig.output(b"\x1b[?25l");
    rig.rt.frame(FRAME);
    assert!(!has(&rig.rt, CURSOR));
    rig.output(b"\x1b[2;3H\x1b[?25h");
    rig.rt.frame(FRAME);
    assert!(rig.is_at(2., 1.) && !rig.moving());

    // Scrolled back and down again by the person.
    rig.output(b"\x1b[?1049l\x1b[H1\r\n2\r\n3\r\n4\r\n5\r\n6\x1b[1;3H");
    rig.rt.frame(FRAME);
    rig.land();
    for rows in [-1, 1] {
        rig.terminal
            .scroll_viewport(ghostty_vt::terminal::ScrollViewport::Delta(rows));
        rig.show();
        for _ in 0..2 {
            rig.rt.frame(FRAME);
            assert!(!rig.moving(), "{rows}");
        }
        assert!(rig.is_at(2., if rows < 0 { 1. } else { 0. }), "{rows}");
    }
    rig.output(b"\x1b[?1049h\x1b[2;3H");
    rig.rt.frame(FRAME);

    // A font of another size, with the program's cursor where it was.
    rig.rt.update(|s, _| s.settings.font_size += 4.);
    for _ in 0..4 {
        rig.rt.frame(FRAME);
        assert!(!rig.moving());
    }
    assert!(rig.is_at(2., 1.));
}

#[test]
fn reduced_motion_an_unfocused_window_and_a_panel_end_a_glide_at_once() {
    for case in ["reduced", "unfocused", "panel", "off"] {
        let mut rig = gliding(true);
        rig.output(b"\x1b[4;40H");
        rig.rt.frame(FRAME);
        rig.rt.frame(FRAME);
        assert!(rig.moving() && !rig.is_at(39., 3.), "{case}");
        match case {
            "reduced" => {
                rig.rt.set_system_reduced_motion(true);
                rig.rt.frame(FRAME);
                assert!(
                    rig.is_at(39., 3.),
                    "reduced motion draws the target on the first frame"
                );
            }
            "unfocused" => {
                rig.rt.update(|s, _| s.window_focus(false));
                rig.rt.frame(FRAME);
            }
            "panel" => {
                rig.rt.update(|s, tx| s.perform(Intent::Switcher, tx));
                rig.rt.frame(FRAME);
            }
            _ => {
                rig.rt
                    .update(|s, _| s.settings.terminal.cursor_glide = false);
                rig.rt.frame(FRAME);
            }
        }
        assert!(rig.is_at(39., 3.), "{case} first frame");
        rig.rt.frame(FRAME);
        assert!(rig.is_at(39., 3.) && !rig.moving(), "{case}");
        if case == "reduced" {
            rig.output(b"\x1b[1;1H");
            rig.rt.frame(FRAME);
            assert!(rig.is_at(0., 0.) && !rig.moving(), "nor does it start one");
        }
    }
}

#[test]
fn animation_style_is_for_chrome_and_does_not_stop_the_cursor() {
    let mut rig = gliding(true);
    rig.rt.update(|s, _| {
        s.settings.interface.animation = rex_rune::settings::interface::AnimationStyle::Off
    });
    rig.rt.frame(FRAME);
    rig.output(b"\x1b[4;40H");
    rig.rt.frame(FRAME);
    rig.rt.frame(FRAME);
    assert!(rig.moving() && !rig.is_at(39., 3.));
}

#[test]
fn a_pane_that_takes_the_keyboard_draws_its_cursor_in_place() {
    let (mut ws, _host) = tabbed_workspace("split");
    ws.settings.terminal.cursor_glide = true;
    let (sender, _pty) = flume::unbounded();
    framed_terminal(&mut ws, "block:b", &sender, b"$ ");
    framed_terminal(&mut ws, "block:c", &sender, b"\r\nagent> ");
    for term in ws.terminals.values_mut() {
        let mut model = term.connection.model.lock().unwrap();
        Arc::make_mut(model.frame.as_mut().unwrap()).viewport_active = true;
        drop(model);
        term.refresh();
    }
    let mut rt = polled_runtime(ws);
    rt.frame(1.);
    assert!(rt.state.cursor_glide.tracks(&rt.state.term_key("block:b")));
    assert!(
        rt.state
            .cursor_glide
            .at(&rt.state.term_key("block:b"))
            .is_none()
    );
    let before = rect(&rt, "gblock:c/cursor");
    rt.update(|s, _| {
        let view = s.hosts[0].model.views.get_mut("s").unwrap();
        view.windows[1].focused_block_id = Some("block:c".into());
    });
    for _ in 0..3 {
        rt.frame(FRAME);
        assert!(!rt.state.cursor_glide.moving());
    }
    let focused = rt.state.focused_block();
    assert_eq!(focused.as_deref(), Some("block:c"));
    assert_eq!(rect(&rt, "gblock:c/cursor"), before);
    assert!(rt.state.cursor_glide.tracks(&rt.state.term_key("block:c")));
}

#[test]
fn a_retarget_on_the_way_never_passes_its_new_cell() {
    let mut rig = gliding(true);
    rig.output(b"\x1b[1;40H");
    rig.rt.frame(FRAME);
    rig.rt.frame(FRAME);
    let first = rig.at().0;
    assert!(
        first > 2. && first < 9.,
        "the counterexample is still short of the new cell: {first}"
    );
    rig.output(b"\x1b[1;10H");
    rig.rt.frame(FRAME);
    for _ in 0..120 {
        let x = rig.at().0;
        assert!(x <= 9.01, "never passes the new cell: {x}");
        if !rig.moving() {
            break;
        }
        rig.rt.frame(FRAME);
    }
    assert!(rig.is_at(9., 0.) && !rig.moving());
}

#[test]
fn local_echo_expiry_lands_the_cursor_on_the_programs_cell() {
    let mut rig = gliding(true);
    rig.rt.update(|s, _| {
        s.settings.terminal.local_echo = LocalEcho::Always;
        let key = s.term_key("block:a");
        let term = s.terminals.get_mut(&key).unwrap();
        term.set_local_echo(LocalEcho::Always);
        term.echo_test_latency = Some(90);
        term.echo_test_clock = Some(Instant::now());
    });
    rig.show();
    rig.rt.frame(FRAME);
    rig.type_key('a');
    rig.rt.frame(FRAME);
    rig.terminal.vt_write(b"a");
    rig.show();
    rig.rt.frame(FRAME);
    rig.land();
    assert!(rig.is_at(3., 0.) && !rig.moving(), "the echoed key");
    rig.type_key('b');
    rig.rt.frame(FRAME);
    assert!(rig.moving() && rig.is_at(3., 0.), "typing glides");
    rig.rt.frame(FRAME);
    let mid = rig.at().0;
    assert!(mid > 3. && mid < 4.);
    rig.terminal.vt_write(b"b");
    rig.show();
    rig.rt.frame(FRAME);
    assert!(
        rig.moving() && rig.at().0 > mid && !rig.is_at(4., 0.),
        "confirmation continues the glide: {:?}",
        rig.at()
    );
    rig.land();
    assert!(rig.is_at(4., 0.) && !rig.moving());

    // A matching server delete confirms a Backspace prediction and returns to column 3.
    rig.rt.key(KeyEvent {
        key: Key::Backspace,
        mods: Mods::default(),
    });
    rig.rt.frame(FRAME);
    rig.rt.frame(FRAME);
    assert!(rig.moving() && !rig.is_at(3., 0.));
    rig.terminal.vt_write(b"\x08\x1b[P");
    rig.show();
    rig.rt.frame(FRAME);
    rig.land();
    assert!(rig.is_at(3., 0.) && !rig.moving());

    // Prediction expiry snaps back to the program's cell.
    rig.type_key('b');
    rig.rt.frame(FRAME);
    rig.rt.frame(FRAME);
    assert!(rig.moving() && !rig.is_at(4., 0.));
    rig.rt.update(|s, _| {
        let key = s.term_key("block:a");
        let term = s.terminals.get_mut(&key).unwrap();
        let _ = term.poll_local_echo(Instant::now() + Duration::from_secs(5));
    });
    rig.rt.frame(FRAME);
    assert!(rig.is_at(3., 0.) && !rig.moving(), "expiry snaps");
}

#[test]
fn a_pane_resize_lands_the_cursor_at_once() {
    // `shown`: the window viewport changes the pane's grid rect.
    let mut rig = gliding(true);
    rig.output(b"\x1b[4;30H");
    rig.rt.frame(FRAME);
    rig.rt.frame(FRAME);
    assert!(rig.moving() && !rig.is_at(29., 3.));
    let key = rig.rt.state.term_key("block:a");
    let before = rig.rt.state.terminals[&key].rect;
    rig.rt.set_viewport((640., 480.), 1.);
    for _ in 0..90 {
        rig.rt.frame(FRAME);
        if rig.rt.state.terminals[&key].rect != before {
            break;
        }
    }
    rig.rt.frame(FRAME);
    assert!(
        rig.is_at(29., 3.) && !rig.moving(),
        "shown: at {:?} moving {} rect {:?}",
        rig.at(),
        rig.moving(),
        rig.rt.state.terminals[&key].rect
    );

    // `screen`: the program's frame changes size at the same cursor cell.
    let mut rig = gliding(true);
    rig.output(b"\x1b[4;30H");
    rig.rt.frame(FRAME);
    rig.rt.frame(FRAME);
    assert!(rig.moving() && !rig.is_at(29., 3.));
    rig.terminal.resize(50, 8, 8, 16).unwrap();
    rig.show();
    rig.rt.frame(FRAME);
    assert!(rig.is_at(29., 3.) && !rig.moving(), "screen");
}

#[test]
fn entering_copy_mode_lands_the_cursor_before_the_worker_replies() {
    let mut rig = gliding(true);
    rig.output(b"\x1b[4;12H");
    rig.rt.frame(FRAME);
    rig.rt.frame(FRAME);
    assert!(rig.moving() && !rig.is_at(11., 3.));
    rig.rt.update(|s, tx| s.enter_copy_mode(tx));
    assert!(rig.rt.state.in_copy_mode());
    rig.rt.frame(FRAME);
    assert!(rig.is_at(11., 3.) && !rig.moving(), "copy entry snaps");
    let key = rig.rt.state.term_key("block:a");
    assert!(
        rig.rt.state.terminals[&key]
            .frame
            .as_ref()
            .unwrap()
            .copy
            .is_none(),
        "the worker's copy-mode frame is still withheld"
    );
}

#[test]
fn an_invisible_window_and_a_focused_find_field_land_the_cursor_at_once() {
    let mut rig = gliding(true);
    rig.output(b"\x1b[4;12H");
    rig.rt.frame(FRAME);
    rig.rt.frame(FRAME);
    assert!(rig.moving() && !rig.is_at(11., 3.));
    rig.rt.set_live_visible(false);
    rig.rt.frame(FRAME);
    assert!(!rig.moving(), "hidden");
    rig.rt.set_live_visible(true);
    rig.rt.frame(FRAME);
    assert!(rig.is_at(11., 3.) && !rig.moving(), "visible again");

    rig.output(b"\x1b[1;1H");
    rig.rt.frame(FRAME);
    rig.rt.frame(FRAME);
    assert!(rig.moving() && !rig.is_at(0., 0.));
    rig.rt.update(|s, _| s.open_search());
    rig.rt.frame(FRAME);
    assert!(rig.is_at(0., 0.) && !rig.moving(), "find field focused");
}

/// A block and a bar on their way across text, and the Cursor card (run alone with
/// `--ignored` and `REX_TEST_SNAP_DIR`).
#[test]
#[ignore = "real-font captures: run alone with --ignored and REX_TEST_SNAP_DIR"]
fn cursor_glide_draw() {
    use super::pane_verb_tests::Camera;
    let Some(mut camera) = Camera::new() else {
        return;
    };
    let fonts = crate::app::fonts::load("IBM Plex Mono", &[]);
    let _families = rune::text::with_families("Inter", "IBM Plex Mono");
    for (shape, asked) in [("block", b"\x1b[2 q"), ("bar", b"\x1b[6 q")] {
        let (mut ws, _host) = tabbed_workspace("single");
        ws.settings.terminal.cursor_glide = true;
        let (sender, pty) = flume::unbounded();
        let text = b"$ cargo test --locked\r\n3 passed, 0 failed\r\nFinished dev profile";
        let mut terminal = framed_terminal(&mut ws, "block:a", &sender, text);
        terminal.vt_write(asked);
        terminal.vt_write(b"\x1b[1;1H");
        let mut rt = Runtime::with_text(
            ws,
            view,
            (640., 480.),
            Env::new(true, 1.),
            rune::text::TextSystem::new(fonts.files, fonts.families),
        );
        rt.poll = Some(crate::app::poll);
        let (_, host) = flume::unbounded();
        let mut rig = Rig {
            rt,
            host,
            pty,
            terminal,
        };
        rig.show();
        for _ in 0..90 {
            rig.rt.frame(FRAME);
        }
        rig.output(b"\x1b[3;18H");
        for step in 0..8 {
            rig.rt.frame(FRAME);
            if step % 2 == 0 || step == 7 {
                camera.snap(&mut rig.rt, &format!("cursor-glide-{shape}-{step}"));
            }
        }
        if shape == "bar" {
            rig.rt.update(|s, tx| {
                s.perform(Intent::Settings, tx);
                s.open_section(crate::app::panel::SettingsSection::Terminal);
            });
            for _ in 0..90 {
                rig.rt.frame(FRAME);
            }
            let scroll = rect(&rig.rt, "settings-scroll:terminal");
            let (x, y) = (scroll[0] + scroll[2] / 2., scroll[1] + scroll[3] / 2.);
            let down = rect(&rig.rt, "cursor-glide")[1] - y;
            rig.rt.pointer_move(x, y);
            rig.rt.wheel(x, y, -down);
            for _ in 0..90 {
                rig.rt.frame(FRAME);
            }
            camera.snap(&mut rig.rt, "cursor-glide-settings");
        }
    }
}
