//! A surface with a knob that moves both ways at once: the saturation and the lightness of a colour, a
//! balance between two effects, a point in a picture.

use alloc::format;
use alloc::rc::Rc;
use alloc::vec;

use super::{IntoProp, Prop, View};
use crate::access::{Role, Semantics};
use crate::event::{Button, Event, Key, Modifiers};
use crate::geometry::{Constraints, Point, Rect, Size};
use crate::reactive::Signal;
use crate::scene::{Color, Command, Painter, Stroke};
use crate::tree::{EventCx, LayoutCx, Widget};

/// Presses closer than this in time are one double press.
const DOUBLE_PRESS: f64 = 0.4;
/// And in place, in points.
const DOUBLE_REACH: f32 = 4.0;
/// How much of what the pointer moves the knob moves with Ctrl or Cmd held.
const FINE: f32 = 0.1;
/// How much of the way an arrow key moves the knob, and how many times more with Shift.
const STEP: f32 = 0.01;
const STRIDE: f32 = 10.0;

/// The look of a [`Pad`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PadStyle {
    /// From the middle of the knob to its edge.
    pub knob: f32,
    /// Inside the knob.
    pub fill: Color,
    /// Around the knob, and what sets that off from the surface.
    pub ring: Color,
    pub shade: Color,
    /// The corners of the surface, which the mark of the keyboard follows.
    pub radius: f32,
    /// Around the surface while it has the keyboard.
    pub focus: Color,
}

/// A surface with a knob on it, set up before it is made into a [`View`].
///
/// Its value is how far to the right and how far down the knob is, each from 0 to 1. It is as large as it
/// can be, is pressed or dragged, a tenth as fast with Ctrl or Cmd, and the arrow keys move it.
///
/// ```
/// # use nodui_kit_core::{geometry::Point, reactive::Signal, view::{self, Pad, PadStyle}};
/// let tone = Signal::new(Point::new(1.0, 0.0));
/// let view = Pad::new("Saturation and lightness", tone)
///     .view(PadStyle { knob: 8.0, ..Default::default() }, view::empty());
/// ```
pub struct Pad {
    label: Rc<str>,
    value: Signal<Point>,
    reset: Option<Point>,
    round: bool,
    held: Option<Signal<bool>>,
}

impl Pad {
    pub fn new(label: &str, value: Signal<Point>) -> Self {
        Self {
            label: label.into(),
            value,
            reset: None,
            round: false,
            held: None,
        }
    }

    /// The value a double press goes back to.
    pub fn reset(mut self, value: Point) -> Self {
        self.reset = Some(value).filter(|v| v.x.is_finite() && v.y.is_finite());
        self
    }

    /// The knob stays in the circle that fits in the surface, as in a wheel.
    pub fn round(mut self) -> Self {
        self.round = true;
        self
    }

    /// Is true from a press to its release, or until the press is taken away and the value is again the one
    /// from before it, for an app that takes a whole drag as one change.
    pub fn held(mut self, held: Signal<bool>) -> Self {
        self.held = Some(held);
        self
    }

    /// With `ground` under the knob, as large as the surface.
    pub fn view<M>(self, style: impl IntoProp<PadStyle, M>, ground: View) -> View {
        let focused = Signal::new(false);
        let knob = Knob {
            value: self.value.clone(),
            round: self.round,
            style: style.into_prop(),
            focused: focused.clone(),
        };
        let surface = Surface {
            pad: self,
            hold: None,
            focused,
            pressed: None,
        };
        View::new(surface, vec![ground, View::new(knob, vec![])])
    }

    fn set(&self, value: Point) {
        let value = within(value, self.round);
        if value != self.value.get() {
            self.value.set(value);
        }
    }

    fn key(&self, key: &Key, modifiers: Modifiers) -> bool {
        let step = STEP * if modifiers.shift { STRIDE } else { 1.0 };
        let (x, y) = match key {
            Key::Left => (-step, 0.0),
            Key::Right => (step, 0.0),
            Key::Up => (0.0, -step),
            Key::Down => (0.0, step),
            _ => return false,
        };
        let now = within(self.value.get(), self.round);
        self.set(Point::new(now.x + x, now.y + y));
        true
    }
}

/// `value` where the knob can be.
fn within(value: Point, round: bool) -> Point {
    let finite = |v: f32| if v.is_finite() { v } else { 0.5 };
    let (x, y) = (finite(value.x), finite(value.y));
    if !round {
        return Point::new(x.clamp(0.0, 1.0), y.clamp(0.0, 1.0));
    }
    let (across, down) = (x - 0.5, y - 0.5);
    let away = across.hypot(down);
    let share = if away > 0.5 { 0.5 / away } else { 1.0 };
    Point::new(0.5 + across * share, 0.5 + down * share)
}

/// A press that has not ended.
struct Hold {
    /// The value before it.
    before: Point,
    /// Where the pointer last was, and how far the knob is behind it.
    at: Point,
    lag: Point,
    /// It moves the knob. The second of a double press does not, or it would undo the reset.
    moves: bool,
}

struct Surface {
    pad: Pad,
    hold: Option<Hold>,
    focused: Signal<bool>,
    /// When and where the last press was, unless it was the second of two.
    pressed: Option<(f64, Point)>,
}

fn apart(a: Point, b: Point) -> f32 {
    (a.x - b.x).hypot(a.y - b.y)
}

impl Surface {
    fn hold(&mut self, hold: Option<Hold>) {
        if let Some(signal) = &self.pad.held {
            signal.set(hold.is_some());
        }
        self.hold = hold;
    }

    fn pressed_twice(&mut self, cx: &EventCx, at: Point) -> bool {
        let Some(now) = cx.now() else {
            return false;
        };
        let twice = self.pressed.is_some_and(|(then, was)| {
            now - then <= DOUBLE_PRESS && apart(at, was) <= DOUBLE_REACH
        });
        self.pressed = (!twice).then_some((now, at));
        twice
    }

    fn put(&self, at: Point, size: Size) {
        let share = |at: f32, room: f32| if room > 0.0 { at / room } else { 0.0 };
        self.pad.set(Point::new(
            share(at.x, size.width),
            share(at.y, size.height),
        ));
    }
}

impl Widget for Surface {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        let largest = |least: f32, most: f32| if most.is_finite() { most } else { least };
        let (least, most) = (constraints.min, constraints.max);
        let size = Size::new(
            largest(least.width, most.width),
            largest(least.height, most.height),
        );
        for child in 0..2 {
            cx.layout_child(child, Constraints::tight(size));
            cx.place_child(child, Point::ZERO);
        }
        size
    }

    fn event(&mut self, cx: &mut EventCx, event: &Event) -> bool {
        match event {
            Event::PointerDown {
                pointer,
                button: Button::Primary,
            } => {
                cx.capture_pointer();
                let at = pointer.position;
                let reset = self
                    .pressed_twice(cx, at)
                    .then_some(self.pad.reset)
                    .flatten();
                self.hold(Some(Hold {
                    before: self.pad.value.get(),
                    at,
                    lag: Point::ZERO,
                    moves: reset.is_none(),
                }));
                match reset {
                    Some(value) => self.pad.set(value),
                    None => self.put(at, cx.size()),
                }
                true
            }
            Event::PointerMove(pointer) => {
                let at = pointer.position;
                let Some(hold) = self.hold.as_mut().filter(|hold| hold.moves) else {
                    return false;
                };
                if pointer.modifiers.command {
                    hold.lag.x += (at.x - hold.at.x) * (1.0 - FINE);
                    hold.lag.y += (at.y - hold.at.y) * (1.0 - FINE);
                }
                hold.at = at;
                let knob = Point::new(at.x - hold.lag.x, at.y - hold.lag.y);
                if self
                    .pressed
                    .is_some_and(|(_, was)| apart(at, was) > DOUBLE_REACH)
                {
                    // A drag is not the first half of a double press.
                    self.pressed = None;
                }
                self.put(knob, cx.size());
                true
            }
            Event::PointerUp {
                button: Button::Primary,
                ..
            } => {
                self.hold(None);
                true
            }
            Event::PointerCancel => {
                if let Some(hold) = &self.hold {
                    self.pad.value.set(hold.before);
                }
                self.hold(None);
                true
            }
            Event::Focus(focused) => {
                self.focused.set(*focused);
                true
            }
            Event::Key { key, modifiers, .. } => self.pad.key(key, *modifiers),
            _ => false,
        }
    }

    fn focusable(&self) -> bool {
        true
    }

    fn semantics(&self) -> Option<Semantics> {
        let mut semantics = Semantics::new(Role::Slider).label(&*self.pad.label);
        let value = within(self.pad.value.get(), self.pad.round);
        semantics.value = Some(format!(
            "{:.0} %, {:.0} %",
            value.x * 100.0,
            value.y * 100.0
        ));
        Some(semantics)
    }
}

/// The knob and the mark of the keyboard, over the ground.
struct Knob {
    value: Signal<Point>,
    round: bool,
    style: Prop<PadStyle>,
    focused: Signal<bool>,
}

impl Widget for Knob {
    fn layout(&mut self, _cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        constraints.max
    }

    fn paint(&self, painter: &mut Painter, size: Size) {
        let style = self.style.get();
        let value = within(self.value.get(), self.round);
        let at = Point::new(value.x * size.width, value.y * size.height);
        painter.circle(at, style.knob + 1.0, style.shade);
        painter.circle(at, style.knob, style.ring);
        painter.circle(at, (style.knob - 2.0).max(0.0), style.fill);
        if self.focused.get() {
            painter.push(Command::Rect {
                rect: Rect::from_size(Point::ZERO, size),
                radius: style.radius,
                fill: Color::default(),
                stroke: Stroke {
                    width: 2.0,
                    color: style.focus,
                },
            });
        }
    }
}
