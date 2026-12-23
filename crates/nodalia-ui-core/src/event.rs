//! What the person does: pointers, wheels and keys.

use crate::geometry::{Point, Rect};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PointerKind {
    #[default]
    Mouse,
    Touch,
    Pen,
}

/// What moves a scroll. A mouse wheel stops at the end; the others give way a little and come back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WheelSource {
    /// A mouse wheel, or something that does not say what it is.
    #[default]
    Wheel,
    /// Fingers that are on a trackpad.
    Trackpad,
    /// The system, after the fingers left the trackpad.
    Momentum,
    /// A finger on the screen, once it has moved enough not to be a press.
    Touch,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Button {
    #[default]
    Primary,
    Secondary,
    Middle,
}

/// Where a pointer is and how it is held.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pointer {
    /// In the window for the host, in the element for an element.
    pub position: Point,
    pub kind: PointerKind,
    /// From 0 to 1; 1 for a pointer that does not measure it.
    pub pressure: f32,
    /// How far a pen leans from upright towards +x and +y, in degrees.
    pub tilt: Point,
    /// The turn of a pen around its own axis, in degrees.
    pub twist: f32,
}

impl Pointer {
    pub fn mouse(x: f32, y: f32) -> Self {
        Self {
            position: Point::new(x, y),
            kind: PointerKind::Mouse,
            pressure: 1.0,
            tilt: Point::ZERO,
            twist: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub shift: bool,
    pub alt: bool,
    /// Ctrl, or Cmd on a Mac.
    pub command: bool,
}

/// The shape of the pointer over an element.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Cursor {
    #[default]
    Default,
    Hand,
    Text,
    Crosshair,
    Grab,
    Grabbing,
    ResizeHorizontal,
    ResizeVertical,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Key {
    Tab,
    Enter,
    Space,
    Escape,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    Backspace,
    Delete,
    Character(char),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    PointerDown {
        pointer: Pointer,
        button: Button,
    },
    PointerMove(Pointer),
    PointerUp {
        pointer: Pointer,
        button: Button,
    },
    /// The pointer came over the element or one of its descendants. Only elements get it.
    PointerEnter,
    /// The pointer left the element, or the window.
    PointerLeave,
    /// The host took the pointer away, or it began to scroll: a press must end without a click.
    PointerCancel,
    /// Positive `y` moves the content up.
    Wheel {
        position: Point,
        delta: Point,
        source: WheelSource,
    },
    /// Nothing under the pointer could use a wheel event that is not from a mouse: what it is over may give way.
    /// Only elements get it.
    Overscroll {
        delta: Point,
        source: WheelSource,
    },
    /// A finger was put on the screen: what was still moving stops, and then the finger presses nothing. Only
    /// elements get it.
    Catch,
    /// The finger that was scrolling the element left at this speed, in pixels per second. Only elements get it.
    Fling(Point),
    /// The frame that the element asked for, and the seconds since it did. Only elements get it.
    Frame(f64),
    Key {
        key: Key,
        modifiers: Modifiers,
    },
    /// The element has the keyboard now, or no longer. Only elements get it.
    Focus(bool),
    /// Escape, or a press outside a menu: the overlay should close. Only overlays get it.
    Dismiss,
    /// The keyboard went to something inside the element, at this place of it. An element that scrolls
    /// brings it into view.
    Reveal(Rect),
}
