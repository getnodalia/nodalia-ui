use crate::{Context, Id, Pos2, Vec2};

use super::PointerButton;

/// Which end of a pen is near the tablet.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Deserialize, serde::Serialize))]
pub enum PenTool {
    /// The drawing tip.
    #[default]
    Tip,

    /// The eraser end, or the tip with the eraser button held.
    ///
    /// It presses [`PointerButton::Primary`] like the tip does.
    Eraser,
}

/// The state of a pen: the stylus of a drawing tablet or of a pen display.
///
/// See [`crate::Event::Pen`], [`crate::InputState::pen`] and [`crate::InputState::pointer_path`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Deserialize, serde::Serialize))]
pub struct Pen {
    /// Which end of the pen is near the tablet.
    pub tool: PenTool,

    /// The pen touches the tablet; otherwise it hovers over it.
    pub in_contact: bool,

    /// How hard the pen presses, from 0 to 1. `None` for a pen without pressure.
    pub pressure: Option<f32>,

    /// How far the pen leans from the vertical along x and y, in degrees from -90 to 90.
    /// Positive to the right and toward the bottom of the screen.
    ///
    /// `None` for a pen that doesn't report it.
    pub tilt: Option<Vec2>,

    /// The rotation of the pen around its own axis, in degrees clockwise from 0 to 360.
    ///
    /// `None` for a pen that doesn't report it.
    pub rotation: Option<f32>,

    /// A barrel button is held. The button also acts as a [`PointerButton`],
    /// usually [`PointerButton::Secondary`].
    ///
    /// Not reported on macOS and X11, where the tablet's driver turns it into a mouse button.
    pub barrel: bool,
}

impl Pen {
    /// The tilt as two angles, in degrees: the altitude, from 90 for an upright pen to 0 for one
    /// that lies on the tablet, and the azimuth, the direction it leans toward, clockwise from the
    /// right, from 0 to 360. These are the `altitudeAngle` and `azimuthAngle` of W3C's Pointer
    /// Events.
    pub fn altitude_azimuth(&self) -> Option<(f32, f32)> {
        let tilt = self.tilt.filter(|tilt| tilt.is_finite())?;
        let slope = |degrees: f32| degrees.clamp(-89.9, 89.9).to_radians().tan();
        let (x, y) = (slope(tilt.x), slope(tilt.y));
        let altitude = 90.0 - x.hypot(y).atan().to_degrees();
        let azimuth = if x == 0.0 && y == 0.0 {
            0.0
        } else {
            y.atan2(x).to_degrees().rem_euclid(360.0)
        };
        Some((altitude, azimuth))
    }
}

/// What happened at a [`PointerPathPoint`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PointerPathKind {
    /// The pointer moved there, or the pen's pressure or tilt changed there.
    Moved,

    /// A button was pressed there.
    Pressed(PointerButton),

    /// A button was released there.
    Released(PointerButton),
}

/// One report of the pointer, with the state the pen had at that moment.
///
/// See [`crate::InputState::pointer_path`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointerPathPoint {
    /// Where, in points.
    pub pos: Pos2,

    /// What.
    pub kind: PointerPathKind,

    /// The pen, or `None` for a mouse or a finger.
    pub pen: Option<Pen>,

    /// How hard a finger presses, on the few touch screens that tell, and for the pens a
    /// platform reports as touches (iOS and Android).
    pub touch_force: Option<f32>,
}

impl PointerPathPoint {
    /// The pressure from 0 to 1, or `None` if the pointer has none.
    ///
    /// A mouse has none: draw its strokes with full pressure.
    pub fn pressure(&self) -> Option<f32> {
        self.pen
            .map_or(self.touch_force, |pen| pen.pressure)
            .filter(|pressure| pressure.is_finite())
            .map(|pressure| pressure.clamp(0.0, 1.0))
    }

    /// The point was drawn with the eraser end of a pen.
    pub fn is_eraser(&self) -> bool {
        self.pen.is_some_and(|pen| pen.tool == PenTool::Eraser)
    }
}

fn wintab_id() -> Id {
    Id::unique("nodalia_wintab_pens")
}

/// Ask the integration to read pens through `WinTab` 1.4.
///
/// For a tablet whose driver has Windows Ink turned off. Pens then arrive as [`crate::Event::Pen`]
/// as with Windows Ink, and the driver moves the mouse. Off by default; only Windows acts on it.
///
/// An app usually sets this from a preference.
pub fn set_wintab_pens(ctx: &Context, enabled: bool) {
    ctx.data_mut(|data| data.insert_temp(wintab_id(), enabled));
}

/// What [`set_wintab_pens`] last asked for.
pub fn wintab_pens(ctx: &Context) -> bool {
    ctx.data(|data| data.get_temp(wintab_id()).unwrap_or(false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wintab_pens_are_off_until_asked_for() {
        let ctx = Context::default();
        assert!(!wintab_pens(&ctx));
        set_wintab_pens(&ctx, true);
        assert!(wintab_pens(&ctx));
        set_wintab_pens(&ctx, false);
        assert!(!wintab_pens(&ctx));
    }
}
