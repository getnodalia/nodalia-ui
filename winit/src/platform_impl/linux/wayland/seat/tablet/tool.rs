//! What a tool of a drawing tablet does between two frames (plain Rust: `tests/pen_patches.rs`
//! includes this file and runs its tests on every platform).

use crate::event::{MouseButton, Pen, PenTool};

/// The range of `zwp_tablet_tool_v2.pressure`.
const MAX_PRESSURE: f64 = 65535.0;

// These values are coming from <linux/input-event-codes.h>.
const BTN_STYLUS3: u32 = 0x149;
const BTN_STYLUS: u32 = 0x14b;
const BTN_STYLUS2: u32 = 0x14c;

/// What the tool is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum ToolKind {
    /// A pen, a brush, a pencil or an airbrush.
    #[default]
    Tip,
    /// The eraser end of a pen.
    Eraser,
    /// A finger, a mouse or a lens cursor: a pointer that is not a pen.
    Pointer,
}

/// A press or a release, in the order they came.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Click {
    pub button: MouseButton,
    pub pressed: bool,
    pub serial: u32,
}

/// The state of a tool. The compositor sends only what changed, so the rest is kept.
#[derive(Debug, Clone, Default)]
pub(crate) struct Tool {
    pub kind: ToolKind,
    /// Where the tool is, in the surface's coordinates.
    pub position: (f64, f64),
    /// The tool moved since the last frame.
    pub moved: bool,
    /// The clicks since the last frame.
    pub clicks: Vec<Click>,
    contact: Option<u32>,
    pressure: Option<f64>,
    tilt: Option<(f64, f64)>,
    rotation: Option<f64>,
    barrel: Vec<u32>,
}

impl Tool {
    pub(crate) fn motion(&mut self, x: f64, y: f64) {
        self.position = (x, y);
        self.moved = true;
    }

    pub(crate) fn pressure(&mut self, pressure: u32) {
        self.pressure = Some((f64::from(pressure) / MAX_PRESSURE).min(1.0));
    }

    pub(crate) fn tilt(&mut self, x: f64, y: f64) {
        self.tilt = Some((x.clamp(-90.0, 90.0), y.clamp(-90.0, 90.0)));
    }

    pub(crate) fn rotation(&mut self, degrees: f64) {
        self.rotation = Some(degrees.rem_euclid(360.0));
    }

    /// The tip touched the tablet.
    pub(crate) fn down(&mut self, serial: u32) {
        if self.contact.replace(serial).is_none() {
            self.clicks.push(Click { button: MouseButton::Left, pressed: true, serial });
        }
    }

    /// The tip left the tablet.
    pub(crate) fn up(&mut self) {
        if let Some(serial) = self.contact.take() {
            self.clicks.push(Click { button: MouseButton::Left, pressed: false, serial });
        }
        // The last pressure before the pen lifts would otherwise stay while it hovers.
        self.pressure = self.pressure.map(|_| 0.0);
    }

    /// A button of the tool.
    pub(crate) fn button(&mut self, code: u32, pressed: bool, serial: u32) {
        let button = match code {
            BTN_STYLUS | BTN_STYLUS2 => MouseButton::Right,
            BTN_STYLUS3 => MouseButton::Middle,
            0x110 => MouseButton::Left,
            0x111 => MouseButton::Right,
            0x112 => MouseButton::Middle,
            0x113 | 0x116 => MouseButton::Back,
            0x114 | 0x115 => MouseButton::Forward,
            code => MouseButton::Other(code as u16),
        };
        self.barrel.retain(|held| *held != code);
        if pressed {
            self.barrel.push(code);
        }
        self.clicks.push(Click { button, pressed, serial });
    }

    /// The tool left the surface: whatever is still held is released.
    pub(crate) fn leave(&mut self) {
        self.up();
        for code in std::mem::take(&mut self.barrel) {
            self.button(code, false, 0);
        }
        self.moved = false;
    }

    /// The state of the pen, or `None` if the tool is not one.
    pub(crate) fn pen(&self) -> Option<Pen> {
        let tool = match self.kind {
            ToolKind::Tip => PenTool::Tip,
            ToolKind::Eraser => PenTool::Eraser,
            ToolKind::Pointer => return None,
        };
        Some(Pen {
            tool,
            in_contact: self.contact.is_some(),
            pressure: self.pressure,
            tilt: self.tilt,
            rotation: self.rotation,
            barrel: !self.barrel.is_empty(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_keeps_what_it_does_not_mention() {
        let mut tool = Tool::default();
        tool.motion(10.0, 20.0);
        tool.pressure(65535);
        tool.tilt(30.0, -15.0);
        tool.down(7);
        let down = tool.pen().unwrap();
        assert!(down.in_contact);
        assert_eq!((down.pressure, down.tilt), (Some(1.0), Some((30.0, -15.0))));
        tool.clicks.clear();
        tool.motion(11.0, 20.0);
        assert_eq!(tool.pen(), Some(down));
        assert!(tool.clicks.is_empty());
    }

    #[test]
    fn lifting_the_tip_ends_the_pressure() {
        let mut tool = Tool::default();
        tool.down(1);
        tool.pressure(30000);
        tool.up();
        let pen = tool.pen().unwrap();
        assert_eq!((pen.pressure, pen.in_contact), (Some(0.0), false));
        assert_eq!(tool.clicks.len(), 2);
        // A tool without pressure never gets one.
        let mut plain = Tool::default();
        plain.down(1);
        plain.up();
        assert_eq!(plain.pen().unwrap().pressure, None);
    }

    #[test]
    fn barrel_buttons_are_the_secondary_and_middle_buttons() {
        let mut tool = Tool::default();
        for code in [BTN_STYLUS, BTN_STYLUS2, BTN_STYLUS3] {
            tool.button(code, true, 1);
            assert!(tool.pen().unwrap().barrel);
            tool.button(code, false, 2);
        }
        let pressed: Vec<_> =
            tool.clicks.iter().filter(|click| click.pressed).map(|click| click.button).collect();
        assert_eq!(pressed, [MouseButton::Right, MouseButton::Right, MouseButton::Middle]);
        assert!(!tool.pen().unwrap().barrel);
    }

    #[test]
    fn leaving_releases_what_is_held() {
        let mut tool = Tool::default();
        tool.down(1);
        tool.button(BTN_STYLUS, true, 2);
        tool.clicks.clear();
        tool.leave();
        assert_eq!(tool.clicks.len(), 2);
        assert!(tool.clicks.iter().all(|click| !click.pressed));
        tool.clicks.clear();
        tool.leave();
        assert!(tool.clicks.is_empty());
    }

    #[test]
    fn a_tablet_mouse_is_not_a_pen() {
        let tool = Tool { kind: ToolKind::Pointer, ..Tool::default() };
        assert_eq!(tool.pen(), None);
        let eraser = Tool { kind: ToolKind::Eraser, ..Tool::default() };
        assert_eq!(eraser.pen().unwrap().tool, PenTool::Eraser);
    }

    #[test]
    fn rotation_is_a_full_turn() {
        let mut tool = Tool::default();
        tool.rotation(-90.0);
        assert_eq!(tool.pen().unwrap().rotation, Some(270.0));
        tool.rotation(360.0);
        assert_eq!(tool.pen().unwrap().rotation, Some(0.0));
    }
}
