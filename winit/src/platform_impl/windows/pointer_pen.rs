//! A pen's pointer messages as pointer events (plain Rust: `tests/pen_patches.rs` includes this
//! file and runs its tests on every platform).
//!
//! A pen hovers, presses and has two ends and a barrel button, so it drives the pointer like a
//! mouse, with its pressure and pose beside each move. This module turns the pen fields of one
//! `WM_POINTER*` history entry into what to send; `event_loop.rs` reads the entries and sends it.

use crate::event::{MouseButton, Pen, PenTool};

/// `PEN_FLAG_*`, in `POINTER_PEN_INFO::penFlags`
/// (<https://learn.microsoft.com/en-us/windows/win32/inputmsg/pen-flags-constants>).
const PEN_FLAG_BARREL: u32 = 0x0001;
const PEN_FLAG_INVERTED: u32 = 0x0002;
const PEN_FLAG_ERASER: u32 = 0x0004;

/// `PEN_MASK_*`, in `POINTER_PEN_INFO::penMask`: what the pen reports
/// (<https://learn.microsoft.com/en-us/windows/win32/inputmsg/pen-mask-constants>).
const PEN_MASK_PRESSURE: u32 = 0x0001;
const PEN_MASK_ROTATION: u32 = 0x0002;
const PEN_MASK_TILT_X: u32 = 0x0004;
const PEN_MASK_TILT_Y: u32 = 0x0008;

/// The pen fields of one entry (`POINTER_PEN_INFO`), and whether the pen touches the screen
/// (`POINTER_FLAG_INCONTACT`).
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct RawPen {
    pub in_contact: bool,
    pub flags: u32,
    pub mask: u32,
    pub pressure: u32,
    pub rotation: u32,
    pub tilt_x: i32,
    pub tilt_y: i32,
}

impl RawPen {
    fn sample(&self) -> Pen {
        let reports = |mask| self.mask & mask != 0;
        let tilt = |mask, degrees: i32| {
            if reports(mask) {
                f64::from(degrees).clamp(-90.0, 90.0)
            } else {
                0.0
            }
        };
        Pen {
            tool: if self.flags & (PEN_FLAG_INVERTED | PEN_FLAG_ERASER) != 0 {
                PenTool::Eraser
            } else {
                PenTool::Tip
            },
            in_contact: self.in_contact,
            pressure: reports(PEN_MASK_PRESSURE)
                .then(|| f64::from(self.pressure.min(1024)) / 1024.0),
            tilt: (reports(PEN_MASK_TILT_X) || reports(PEN_MASK_TILT_Y))
                .then(|| (tilt(PEN_MASK_TILT_X, self.tilt_x), tilt(PEN_MASK_TILT_Y, self.tilt_y))),
            rotation: reports(PEN_MASK_ROTATION).then(|| f64::from(self.rotation % 360)),
            barrel: self.flags & PEN_FLAG_BARREL != 0,
        }
    }
}

/// What one entry changes: sent in the order of the fields, the position between `pen` and
/// `released`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct PenUpdate {
    /// The pen came into range over the window.
    pub entered: bool,
    pub pen: Pen,
    pub released: Option<MouseButton>,
    pub pressed: Option<MouseButton>,
}

/// The pen over a window, between its messages.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct PenState {
    last: Option<(u32, Pen, (f64, f64))>,
    held: Option<MouseButton>,
}

impl PenState {
    /// An entry of pointer `id` at `position`; `None` when nothing changed.
    pub(crate) fn update(
        &mut self,
        id: u32,
        raw: RawPen,
        position: (f64, f64),
    ) -> Option<PenUpdate> {
        let pen = raw.sample();
        if self.last == Some((id, pen, position)) {
            return None;
        }
        let entered = self.last.is_none();
        self.last = Some((id, pen, position));

        let (mut released, mut pressed) = (None, None);
        if pen.in_contact && self.held.is_none() {
            // The button is the one the contact starts with: letting the barrel button go
            // in the middle of a stroke doesn't change what the stroke does.
            let button = if pen.barrel { MouseButton::Right } else { MouseButton::Left };
            self.held = Some(button);
            pressed = Some(button);
        } else if !pen.in_contact {
            released = self.held.take();
        }
        Some(PenUpdate { entered, pen, released, pressed })
    }

    /// Pointer `id` left the window or the detection range, or lost its capture. `None` when it
    /// isn't the pen over the window; otherwise the button to release first, if one is held.
    pub(crate) fn leave(&mut self, id: u32) -> Option<Option<MouseButton>> {
        self.last.filter(|(last, ..)| *last == id)?;
        self.last = None;
        Some(self.held.take())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: u32 = PEN_MASK_PRESSURE | PEN_MASK_ROTATION | PEN_MASK_TILT_X | PEN_MASK_TILT_Y;

    fn raw(in_contact: bool, flags: u32, pressure: u32) -> RawPen {
        RawPen { in_contact, flags, mask: PEN_MASK_PRESSURE, pressure, ..RawPen::default() }
    }

    #[test]
    fn a_stroke_presses_and_releases_the_left_button_once() {
        let mut state = PenState::default();
        let hover = state.update(7, raw(false, 0, 0), (1.0, 1.0)).unwrap();
        assert!(hover.entered);
        assert_eq!((hover.released, hover.pressed), (None, None));

        let down = state.update(7, raw(true, 0, 256), (2.0, 1.0)).unwrap();
        assert!(!down.entered);
        assert_eq!(down.pressed, Some(MouseButton::Left));
        assert_eq!(down.pen.pressure, Some(0.25));

        let drag = state.update(7, raw(true, 0, 1024), (3.0, 1.0)).unwrap();
        assert_eq!((drag.released, drag.pressed), (None, None));
        assert_eq!(drag.pen.pressure, Some(1.0));

        let up = state.update(7, raw(false, 0, 0), (3.0, 1.0)).unwrap();
        assert_eq!((up.released, up.pressed), (Some(MouseButton::Left), None));
        assert_eq!(state.leave(7), Some(None));
        assert_eq!(state.leave(7), None, "it already left");
    }

    #[test]
    fn the_barrel_button_counts_from_the_touch() {
        let mut state = PenState::default();
        let hover = state.update(1, raw(false, PEN_FLAG_BARREL, 0), (0.0, 0.0)).unwrap();
        assert!(hover.pen.barrel);
        assert_eq!(hover.pressed, None);
        let down = state.update(1, raw(true, PEN_FLAG_BARREL, 9), (0.0, 0.0)).unwrap();
        assert_eq!(down.pressed, Some(MouseButton::Right));
        let let_go = state.update(1, raw(true, 0, 9), (0.0, 0.0)).unwrap();
        assert_eq!((let_go.released, let_go.pressed), (None, None));
        let up = state.update(1, raw(false, 0, 0), (0.0, 0.0)).unwrap();
        assert_eq!(up.released, Some(MouseButton::Right));
    }

    #[test]
    fn a_pressure_change_without_a_move_is_sent_and_a_repeat_is_not() {
        let mut state = PenState::default();
        state.update(1, raw(true, 0, 100), (5.0, 5.0)).unwrap();
        assert_eq!(state.update(1, raw(true, 0, 100), (5.0, 5.0)), None);
        assert!(state.update(1, raw(true, 0, 200), (5.0, 5.0)).is_some());
    }

    #[test]
    fn leaving_with_the_pen_down_releases_the_button() {
        let mut state = PenState::default();
        state.update(3, raw(true, 0, 100), (5.0, 5.0)).unwrap();
        assert_eq!(state.leave(4), None, "a finger left, not the pen");
        assert_eq!(state.leave(3), Some(Some(MouseButton::Left)));
        assert!(state.update(3, raw(false, 0, 0), (5.0, 5.0)).unwrap().entered);
    }

    #[test]
    fn a_turned_pen_or_the_eraser_button_is_the_eraser() {
        let tool = |flags| raw(true, flags, 1).sample().tool;
        assert_eq!(tool(0), PenTool::Tip);
        assert_eq!(tool(PEN_FLAG_BARREL), PenTool::Tip);
        assert_eq!(tool(PEN_FLAG_INVERTED), PenTool::Eraser);
        assert_eq!(tool(PEN_FLAG_ERASER | PEN_FLAG_INVERTED), PenTool::Eraser);
    }

    #[test]
    fn only_what_the_pen_reports_is_given_within_its_range() {
        let pen = RawPen { pressure: 500, tilt_x: 30, rotation: 90, ..RawPen::default() }.sample();
        assert_eq!((pen.pressure, pen.tilt, pen.rotation), (None, None, None));

        let wild = RawPen {
            mask: ALL,
            pressure: u32::MAX,
            rotation: 725,
            tilt_x: i32::MIN,
            tilt_y: 400,
            ..RawPen::default()
        }
        .sample();
        assert_eq!(wild.pressure, Some(1.0));
        assert_eq!(wild.tilt, Some((-90.0, 90.0)));
        assert_eq!(wild.rotation, Some(5.0));

        let one_axis = RawPen { mask: PEN_MASK_TILT_Y, tilt_x: 8, tilt_y: 12, ..RawPen::default() };
        assert_eq!(one_axis.sample().tilt, Some((0.0, 12.0)));
    }
}
