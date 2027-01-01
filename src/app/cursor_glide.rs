//! Smooth cursor movement (Settings → Terminal → Smooth movement, off by default): the cursor
//! of the pane that has the keyboard glides to its new cell instead of appearing there. Only
//! the cursor moves. Cells, their colours and the input method's anchor are where the program
//! put them on the frame that brings them.
//!
//! The poll hook owns the motion, on Rune's clock, so it does not depend on Animation style,
//! which is for chrome. It asks for the next frame only while the cursor is on its way, so a
//! cursor at rest costs no timer and no frame. The cursor lands at once, without a glide, when
//! it changes for another reason than the program moving it: another pane takes the keyboard,
//! the pane or its font changes size, the program changes screen, or the person scrolls. It
//! never glides under the system's reduced-motion setting or in a window that is not focused
//! and on screen.
use super::workspace::{HostId, Workspace};
use rune::Tx;
use std::time::Duration;

/// How fast the glide closes in, per second: about nine tenths of the way in 90 ms.
const RATE: f64 = 45.;
/// A cursor this close to its cell, in cells, is there.
const NEAR: f64 = 0.02;

/// What a cursor's position is measured in. A cursor whose ground changed did not move.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ground {
    /// The size of a cell in points.
    pub cell: (f32, f32),
    /// The columns and rows the pane shows.
    pub shown: (usize, usize),
    /// The columns and rows of the program's screen.
    pub screen: (u16, u16),
    pub alt_screen: bool,
    /// The display row at the top of the pane (scrollback and crop origin).
    pub start: usize,
}

/// A pane, by its host and block.
type Pane = (HostId, String);

/// One axis of a critically damped spring: where it is and how fast it goes, in cells.
#[derive(Clone, Copy, Debug, Default)]
struct Axis {
    at: f64,
    speed: f64,
}

impl Axis {
    /// `dt` seconds nearer to `target`: the exact solution, so the path is the same at any
    /// frame rate, and a target that changes on the way bends it without a jump in speed.
    fn step(&mut self, target: f64, dt: f64) {
        let away = self.at - target;
        let drive = self.speed + RATE * away;
        let decay = (-RATE * dt).exp();
        self.at = target + (away + drive * dt) * decay;
        self.speed = (self.speed - RATE * drive * dt) * decay;
    }

    /// Keeps the speed from carrying the axis past a new target. A critically damped spring
    /// crosses its target only when `at - target` and `speed + RATE * (at - target)` have
    /// opposite signs, so clamping the speed to that boundary keeps a retarget on one side.
    fn aim(&mut self, target: f64) {
        let away = self.at - target;
        let limit = -RATE * away;
        if away > 0. {
            self.speed = self.speed.max(limit);
        } else if away < 0. {
            self.speed = self.speed.min(limit);
        } else {
            self.speed = 0.;
        }
    }

    fn near(self, target: f64) -> bool {
        (self.at - target).abs() < NEAR && self.speed.abs() < NEAR * RATE
    }
}

struct Glide {
    pane: Pane,
    ground: Ground,
    /// The cursor's cell: column and row from the pane's top.
    target: (u16, u16),
    predicted: bool,
    x: Axis,
    y: Axis,
    /// The clock at the last step while the cursor moves; none at rest.
    stepped: Option<f64>,
}

#[derive(Default)]
pub struct CursorGlide(Option<Glide>);

impl CursorGlide {
    /// Where `pane` draws its cursor, in cells from its top left corner; none draws it on its
    /// own cell, including a glide at rest and a pane this glide does not track.
    pub fn at(&self, pane: &Pane) -> Option<(f32, f32)> {
        self.0
            .as_ref()
            .filter(|glide| glide.stepped.is_some() && glide.pane == *pane)
            .map(|glide| (glide.x.at as f32, glide.y.at as f32))
    }

    #[cfg(test)]
    pub fn tracks(&self, pane: &Pane) -> bool {
        self.0.as_ref().is_some_and(|glide| glide.pane == *pane)
    }

    #[cfg(test)]
    pub fn moving(&self) -> bool {
        self.0.as_ref().is_some_and(|glide| glide.stepped.is_some())
    }
}

impl Workspace {
    /// The pane whose cursor may glide: its cell, ground and whether the cell is predicted.
    fn glide_target(&self, tx: &Tx) -> Option<(Pane, (u16, u16), Ground, bool)> {
        if !self.settings.terminal.cursor_glide
            || !self.window_focused
            || self.panel.is_some()
            || self.cursor_blink.reduced_motion.get()
            || !tx.window_visible()
        {
            return None;
        }
        let pane = self.focused_key()?;
        let (target, ground, predicted) = self
            .terminals
            .get(&pane)?
            .gliding_cursor(self.metrics().cell)?;
        Some((pane, target, ground, predicted))
    }

    /// Steps the glide to `clock` (seconds) and asks for the next frame while the cursor
    /// moves. True when it has to be drawn somewhere else, so the view runs again.
    pub(super) fn poll_cursor_glide(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let Some((pane, target, ground, predicted)) = self.glide_target(tx) else {
            // Gone in the middle of a glide, the cursor is on its cell in this frame.
            return self
                .cursor_glide
                .0
                .take()
                .is_some_and(|glide| glide.stepped.is_some());
        };
        let to = (f64::from(target.0), f64::from(target.1));
        let glide = match &mut self.cursor_glide.0 {
            Some(glide) if glide.pane == pane && glide.ground == ground => glide,
            other => {
                let moving = other.as_ref().is_some_and(|glide| glide.stepped.is_some());
                let at = |at| Axis { at, speed: 0. };
                *other = Some(Glide {
                    pane,
                    ground,
                    target,
                    predicted,
                    x: at(to.0),
                    y: at(to.1),
                    stepped: None,
                });
                return moving;
            }
        };
        if glide.predicted && !predicted && glide.target != target {
            let moving = glide.stepped.is_some();
            glide.target = target;
            glide.predicted = false;
            glide.x = Axis {
                at: to.0,
                speed: 0.,
            };
            glide.y = Axis {
                at: to.1,
                speed: 0.,
            };
            glide.stepped = None;
            return moving;
        }
        glide.predicted = predicted;
        if glide.target != target {
            glide.target = target;
            glide.x.aim(to.0);
            glide.y.aim(to.1);
            glide.stepped.get_or_insert(clock);
        }
        let Some(stepped) = glide.stepped else {
            return false;
        };
        let dt = (clock - stepped).max(0.);
        glide.x.step(to.0, dt);
        glide.y.step(to.1, dt);
        if glide.x.near(to.0) && glide.y.near(to.1) {
            (glide.x, glide.y) = (
                Axis {
                    at: to.0,
                    speed: 0.,
                },
                Axis {
                    at: to.1,
                    speed: 0.,
                },
            );
            glide.stepped = None;
        } else {
            glide.stepped = Some(clock);
            tx.wake_after(Duration::ZERO);
        }
        true
    }
}
