//! A drawing tablet's pen from `NSEvent`s (plain Rust: `tests/pen_patches.rs` includes this file
//! and runs its tests on every platform).
//!
//! AppKit reports a pen as a mouse whose events have the subtype `NSEventSubtypeTabletPoint`, and
//! says which end is near in proximity events, which come only when the pen enters and leaves.
//! `view.rs` and `app.rs` read the events; this module keeps what they mean.

use crate::event::{Pen, PenTool};

/// AppKit gives a tilt of −1..1 on each axis and does not say how many degrees the ends are.
/// Tablets that report tilt read about 60° at most.
const TILT_DEGREES: f64 = 60.0;

/// `NSEventButtonMaskPenTip`, `…PenLowerSide` and `…PenUpperSide`.
const TIP: usize = 1;
const SIDES: usize = 2 | 4;

/// `NSPointingDeviceTypeCursor` (a tablet's puck, which is a mouse) and `…Eraser`.
const CURSOR: usize = 2;
const ERASER: usize = 3;

/// The tablet fields of a tablet point event.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct RawPoint {
    pub pressure: f64,
    pub tilt: (f64, f64),
    /// Degrees; the Cocoa Event Handling Guide gives `rotation` as counterclockwise.
    pub rotation: f64,
    pub buttons: usize,
}

/// The pen, between events.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PenState {
    tool: PenTool,
    /// A device came near that is a mouse.
    puck: bool,
    /// The pen has reported a tilt or a rotation other than 0 since it came near. AppKit gives 0
    /// both for a pen that has none and for one held upright and unturned, so each reads as not
    /// reported until then.
    tilts: bool,
    turns: bool,
    /// The last sample sent was a pen's.
    active: bool,
}

impl PenState {
    pub(crate) const fn new() -> Self {
        Self { tool: PenTool::Tip, puck: false, tilts: false, turns: false, active: false }
    }

    /// A proximity event: the pen came near, or left.
    pub(crate) fn proximity(&mut self, entering: bool, device: usize) {
        *self = Self {
            tool: if entering && device == ERASER { PenTool::Eraser } else { PenTool::Tip },
            puck: entering && device == CURSOR,
            active: self.active,
            ..Self::new()
        };
    }

    /// A tablet point event. `None` when there is nothing to send.
    pub(crate) fn point(&mut self, raw: RawPoint) -> Option<Option<Pen>> {
        if self.puck {
            return self.mouse();
        }
        let finite = |v: f64| if v.is_finite() { v } else { 0.0 };
        let (x, y, rotation) = (finite(raw.tilt.0), finite(raw.tilt.1), finite(raw.rotation));
        self.tilts |= x != 0.0 || y != 0.0;
        self.turns |= rotation != 0.0;
        self.active = true;

        let pressure = finite(raw.pressure).clamp(0.0, 1.0);
        let degrees = |v: f64| v.clamp(-1.0, 1.0) * TILT_DEGREES;
        Some(Some(Pen {
            tool: self.tool,
            in_contact: raw.buttons & TIP != 0 || pressure > 0.0,
            pressure: Some(pressure),
            // AppKit's +y leans away from the person; `Pen::tilt` is positive toward the bottom.
            tilt: self.tilts.then(|| (degrees(x), degrees(0.0 - y))),
            // `0.0 - r`, not `-r`: 0 stays 0 and not −0.
            rotation: self.turns.then(|| (0.0 - rotation).rem_euclid(360.0)),
            barrel: raw.buttons & SIDES != 0,
        }))
    }

    /// A mouse's event, or the pen left: `Some(None)` once after a pen's.
    pub(crate) fn mouse(&mut self) -> Option<Option<Pen>> {
        std::mem::take(&mut self.active).then_some(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pen(state: &mut PenState, raw: RawPoint) -> Pen {
        state.point(raw).flatten().expect("a pen")
    }

    #[test]
    fn a_point_carries_the_pressure_and_the_contact() {
        let mut state = PenState::new();
        state.proximity(true, 1);
        let hover = pen(&mut state, RawPoint::default());
        assert_eq!((hover.tool, hover.in_contact), (PenTool::Tip, false));
        assert_eq!(hover.pressure, Some(0.0));
        let down =
            pen(&mut state, RawPoint { pressure: 0.5, buttons: TIP | 2, ..RawPoint::default() });
        assert_eq!((down.in_contact, down.barrel, down.pressure), (true, true, Some(0.5)));
    }

    #[test]
    fn the_eraser_end_lasts_until_the_pen_leaves() {
        let mut state = PenState::new();
        state.proximity(true, ERASER);
        assert_eq!(pen(&mut state, RawPoint::default()).tool, PenTool::Eraser);
        assert_eq!(pen(&mut state, RawPoint::default()).tool, PenTool::Eraser);
        state.proximity(false, ERASER);
        assert_eq!(state.mouse(), Some(None));
        state.proximity(true, 1);
        assert_eq!(pen(&mut state, RawPoint::default()).tool, PenTool::Tip);
    }

    #[test]
    fn a_mouse_after_a_pen_says_so_once() {
        let mut state = PenState::new();
        assert_eq!(state.mouse(), None, "there was no pen");
        pen(&mut state, RawPoint::default());
        assert_eq!(state.mouse(), Some(None));
        assert_eq!(state.mouse(), None);
    }

    #[test]
    fn a_puck_is_a_mouse() {
        let mut state = PenState::new();
        state.proximity(true, CURSOR);
        assert_eq!(state.point(RawPoint { pressure: 1.0, ..RawPoint::default() }), None);
    }

    #[test]
    fn tilt_and_rotation_read_once_the_pen_has_reported_them() {
        let mut state = PenState::new();
        let upright = pen(&mut state, RawPoint::default());
        assert_eq!((upright.tilt, upright.rotation), (None, None));
        let leaning =
            pen(&mut state, RawPoint { tilt: (0.5, -2.0), rotation: 90.0, ..RawPoint::default() });
        assert_eq!((leaning.tilt, leaning.rotation), (Some((30.0, 60.0)), Some(270.0)));
        let upright = pen(&mut state, RawPoint::default());
        assert_eq!((upright.tilt, upright.rotation), (Some((0.0, 0.0)), Some(0.0)));
        state.proximity(true, 1);
        assert_eq!(pen(&mut state, RawPoint::default()).tilt, None, "another pen");
    }

    #[test]
    fn values_that_are_not_numbers_read_as_zero() {
        let nan = f64::NAN;
        let raw = RawPoint { pressure: nan, tilt: (nan, f64::INFINITY), rotation: nan, buttons: 0 };
        let pen = pen(&mut PenState::new(), raw);
        assert_eq!((pen.pressure, pen.tilt, pen.rotation), (Some(0.0), None, None));
    }
}
