//! A capsule slider.

use alloc::format;
use alloc::rc::Rc;
use alloc::vec::Vec;

use super::{IntoProp, Prop, View};
use crate::access::{Role, Semantics};
use crate::event::{Button, Event, Key};
use crate::geometry::{Constraints, Point, Rect, Size};
use crate::reactive::Signal;
use crate::scene::{Color, Command, Painter, Stroke};
use crate::tree::{EventCx, LayoutCx, Widget};

/// How much wider the knob is while it is held, in points; half of it when it is only pointed at.
const GROWTH: f32 = 2.0;
/// Seconds the knob takes to grow that much.
const GROWING: f32 = 0.12;
/// Presses closer than this in time are one double press.
const DOUBLE_PRESS: f64 = 0.4;
/// And in place, in points.
const DOUBLE_REACH: f32 = 4.0;
/// How much of what the pointer moves a slider moves with Ctrl or Cmd held.
const FINE: f32 = 0.1;
/// How far the pointer goes from one end of a dial to the other, in points.
const TURN: f32 = 200.0;
/// How far a dial turns from upright to either end, in degrees.
const REACH: f32 = 135.0;
/// The straight lines a dial's ring is drawn with, in one turn.
const LINES: f32 = 48.0;

/// The look of a [`Slider`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SliderStyle {
    /// From side to side of the capsule: the width of one that stands upright, and how wide a dial is.
    pub height: f32,
    /// Between the capsule's edge and the bar and the knob inside it. How thick the ring of a dial is.
    pub inset: f32,
    pub track: Color,
    pub fill: Color,
    pub knob: Color,
    /// The disc under the knob that sets it off from the bar.
    pub shade: Color,
    /// Around the slider while it has the keyboard.
    pub focus: Color,
}

/// How a [`Slider`] is laid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Form {
    Across,
    Upright,
    Dial,
}

/// A capsule slider for a value, set up before it is made into a [`View`].
///
/// It is as long as it can be. It is pressed or dragged, a tenth as fast with Ctrl or Cmd, and the arrow
/// keys, Home and End move it.
///
/// ```
/// # use nodui_kit_core::{reactive::Signal, view::{Slider, SliderStyle}};
/// let exposure = Signal::new(0.0);
/// let view = Slider::new("Exposure", exposure, (-5.0, 5.0))
///     .from(0.0)
///     .reset(0.0)
///     .view(SliderStyle { height: 20.0, ..Default::default() });
/// ```
pub struct Slider {
    label: Rc<str>,
    value: Signal<f32>,
    min: f32,
    max: f32,
    step: f32,
    from: Option<f32>,
    reset: Option<f32>,
    ramp: Rc<[Color]>,
    form: Form,
    relative: bool,
    scale: Option<Scale>,
    held: Option<Signal<bool>>,
    keyboard_on_press: bool,
    keyboard: bool,
}

/// From a value to how far along it is, from 0 to 1, and back.
type Scale = (fn(f32) -> f32, fn(f32) -> f32);

impl Slider {
    /// From `range.0` to `range.1`. A range that is empty or not finite shows the start and takes nothing.
    pub fn new(label: &str, value: Signal<f32>, range: (f32, f32)) -> Self {
        let (min, max) = if range.0.is_finite() && range.1.is_finite() && range.0 <= range.1 {
            range
        } else {
            (0.0, 0.0)
        };
        Self {
            label: label.into(),
            value,
            min,
            max,
            step: 0.0,
            from: None,
            reset: None,
            ramp: Rc::default(),
            form: Form::Across,
            relative: false,
            scale: None,
            held: None,
            keyboard_on_press: true,
            keyboard: true,
        }
    }

    /// The values are this far apart, counted from the start; 0 for any value.
    pub fn step(mut self, step: f32) -> Self {
        self.step = if step.is_finite() { step } else { 0.0 };
        self
    }

    /// The value the bar starts from, when that is not the start: 0 for one that goes both ways.
    pub fn from(mut self, value: f32) -> Self {
        self.from = Some(value).filter(|v| v.is_finite());
        self
    }

    /// The value a double press goes back to.
    pub fn reset(mut self, value: f32) -> Self {
        self.reset = Some(value).filter(|v| v.is_finite());
        self
    }

    /// It stands, with its start at the bottom. It has no [`ramp`](Self::ramp) then.
    pub fn upright(mut self) -> Self {
        self.form = Form::Upright;
        self
    }

    /// It is round, with its start at the lower left, and is [`relative`](Self::relative): a drag to the
    /// right or up turns it on. It has no [`ramp`](Self::ramp) then.
    pub fn dial(mut self) -> Self {
        self.form = Form::Dial;
        self.relative()
    }

    /// A press takes hold of the knob from wherever it is, and only a drag moves it, for what should not
    /// jump, like a level.
    pub fn relative(mut self) -> Self {
        self.relative = true;
        self
    }

    /// The values are not evenly spaced: `share` says how far along one is, from 0 to 1, and `value` which
    /// one is there. An arrow key moves it a hundredth of the way, unless it has a [`step`](Self::step).
    pub fn scale(mut self, share: fn(f32) -> f32, value: fn(f32) -> f32) -> Self {
        self.scale = Some((share, value));
        self
    }

    /// The capsule shows these colours, from one side to the other, and no bar.
    pub fn ramp(mut self, colors: impl Into<Rc<[Color]>>) -> Self {
        self.ramp = colors.into();
        self
    }

    /// Is true from a press to its release, or until the press is taken away and the value is again the one
    /// from before it, for an app that takes a whole drag as one change.
    pub fn held(mut self, held: Signal<bool>) -> Self {
        self.held = Some(held);
        self
    }

    /// Whether a press gives it the keyboard, as it does unless told. Without that only the Tab key does, and
    /// the shortcuts of the app go on working after a drag.
    pub fn keyboard_on_press(mut self, takes: bool) -> Self {
        self.keyboard_on_press = takes;
        self
    }

    /// Out of the way of Tab, when a field beside it is where the keyboard sets the same value.
    pub fn keyboard(mut self, reaches: bool) -> Self {
        self.keyboard = reaches;
        self
    }

    pub fn view<M>(self, style: impl IntoProp<SliderStyle, M>) -> View {
        let widget = Capsule {
            slider: self,
            style: style.into_prop(),
            dragging: false,
            before: None,
            at: 0.0,
            lag: 0.0,
            hovered: false,
            focused: Signal::new(false),
            growth: Signal::new(0.0),
            pressed: None,
        };
        View::new(widget, Vec::new())
    }

    /// How far along the track `value` is, from 0 to 1.
    fn share(&self, value: f32) -> f32 {
        let share = match self.scale {
            Some((share, _)) => share(value),
            None => (value - self.min) / (self.max - self.min),
        };
        if share.is_finite() {
            share.clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    fn set(&self, value: f32) {
        if !value.is_finite() {
            return;
        }
        let stepped = if self.step > 0.0 {
            self.min + ((value - self.min) / self.step).round() * self.step
        } else {
            value
        };
        self.value.set(stepped.max(self.min).min(self.max));
    }

    /// The value `share` of the way along, from 0 to 1.
    fn value_at(&self, share: f32) -> f32 {
        let share = share.clamp(0.0, 1.0);
        match self.scale {
            Some((_, value)) => value(share),
            None => self.min + share * (self.max - self.min),
        }
    }

    /// From where to where its knob travels, from its start.
    fn travel(&self, size: Size) -> (f32, f32) {
        let (length, width) = match self.form {
            Form::Across => (size.width, size.height),
            Form::Upright => (size.height, size.width),
            Form::Dial => return (0.0, TURN),
        };
        (width / 2.0, (length - width / 2.0).max(width / 2.0))
    }

    /// How far from its start a place on it is.
    fn along(&self, place: Point, size: Size) -> f32 {
        match self.form {
            Form::Across => place.x,
            Form::Upright => size.height - place.y,
            Form::Dial => place.x - place.y,
        }
    }

    /// How far from its start the knob is for `value`.
    fn knob(&self, value: f32, size: Size) -> f32 {
        let (start, end) = self.travel(size);
        start + self.share(value) * (end - start)
    }

    /// The value with the knob `along` from its start.
    fn point(&self, along: f32, size: Size) -> f32 {
        let (start, end) = self.travel(size);
        let room = end - start;
        self.value_at(if room > 0.0 {
            (along - start) / room
        } else {
            0.0
        })
    }
}

struct Capsule {
    slider: Slider,
    style: Prop<SliderStyle>,
    dragging: bool,
    /// The value before the press that holds it.
    before: Option<f32>,
    /// Where the pointer last was, from the start, and how far the knob is behind it.
    at: f32,
    lag: f32,
    hovered: bool,
    focused: Signal<bool>,
    growth: Signal<f32>,
    /// When and where the last press was, unless it was the second of two.
    pressed: Option<(f64, f32)>,
}

impl Capsule {
    fn grown(&self) -> f32 {
        if self.dragging {
            GROWTH
        } else if self.hovered || self.focused.get() {
            GROWTH / 2.0
        } else {
            0.0
        }
    }

    fn grow(&self, cx: &mut EventCx, seconds: f64) {
        let (now, wanted) = (self.growth.get(), self.grown());
        let step = GROWTH * seconds as f32 / GROWING;
        let next = now + (wanted - now).clamp(-step, step);
        if next != now {
            self.growth.set(next);
        }
        if next != wanted {
            cx.request_frame();
        }
    }

    fn hold(&mut self, cx: &mut EventCx, held: bool) {
        self.dragging = held;
        self.before = held.then(|| self.slider.value.get());
        if let Some(signal) = &self.slider.held {
            signal.set(held);
        }
        self.grow(cx, 0.0);
    }

    /// Whether a press `at` this far is the second of two.
    fn pressed_twice(&mut self, cx: &EventCx, at: f32) -> bool {
        let Some(now) = cx.now() else {
            return false;
        };
        let twice = self.pressed.is_some_and(|(then, was)| {
            now - then <= DOUBLE_PRESS && (at - was).abs() <= DOUBLE_REACH
        });
        self.pressed = (!twice).then_some((now, at));
        twice
    }

    fn key(&self, key: &Key) -> bool {
        let slider = &self.slider;
        let value = slider.value.get();
        let moved = |way: f32| {
            if slider.step > 0.0 {
                value + way * slider.step
            } else {
                slider.value_at(slider.share(value) + way / 100.0)
            }
        };
        match key {
            Key::Left | Key::Down => slider.set(moved(-1.0)),
            Key::Right | Key::Up => slider.set(moved(1.0)),
            Key::Home => slider.set(slider.min),
            Key::End => slider.set(slider.max),
            _ => return false,
        }
        true
    }
}

impl Capsule {
    fn paint_capsule(&self, painter: &mut Painter, size: Size, style: &SliderStyle) {
        let slider = &self.slider;
        let upright = slider.form == Form::Upright;
        let radius = if upright { size.width } else { size.height } / 2.0;
        let whole = Rect::from_size(Point::ZERO, size);
        let centre = slider.knob(slider.value.get(), size);
        let knob = (radius - style.inset).max(1.0);
        if slider.ramp.is_empty() || upright {
            painter.fill(whole, radius, style.track);
            let from = slider
                .from
                .map_or(radius - knob, |value| slider.knob(value, size));
            let (start, end) = (from.min(centre - knob), from.max(centre + knob));
            let bar = if upright {
                let (top, bottom) = (size.height - end, size.height - start);
                Rect::new(radius - knob, top, radius + knob, bottom)
            } else {
                Rect::new(start, radius - knob, end, radius + knob)
            };
            painter.fill(bar, knob, style.fill);
        } else {
            painter.ramp(whole, radius, Rc::clone(&slider.ramp));
        }
        let middle = if upright {
            Point::new(radius, size.height - centre)
        } else {
            Point::new(centre, radius)
        };
        self.paint_knob(painter, middle, knob, style);
    }

    fn paint_dial(&self, painter: &mut Painter, size: Size, style: &SliderStyle) {
        let slider = &self.slider;
        let centre = Point::new(size.width / 2.0, size.height / 2.0);
        // Room for the knob, which is wider than the ring.
        let thick = style.inset;
        let radius = (size.width / 2.0 - thick - GROWTH).max(1.0);
        let angle = |value: f32| (slider.share(value) * 2.0 - 1.0) * REACH.to_radians();
        let at = |angle: f32| {
            let (sin, cos) = angle.sin_cos();
            Point::new(centre.x + sin * radius, centre.y - cos * radius)
        };
        let mut ring = |from: f32, to: f32, color: Color| {
            let lines = ((to - from) / core::f32::consts::TAU * LINES)
                .ceil()
                .max(1.0) as u16;
            let turn = |i: u16| at(from + (to - from) * f32::from(i) / f32::from(lines));
            let points: Vec<Point> = (0..=lines).map(turn).collect();
            painter.line(
                points,
                Stroke {
                    width: thick,
                    color,
                },
            );
            painter.circle(at(from), thick / 2.0, color);
            painter.circle(at(to), thick / 2.0, color);
        };
        ring(-REACH.to_radians(), REACH.to_radians(), style.track);
        let from = angle(slider.from.unwrap_or(slider.min));
        let to = angle(slider.value.get());
        if from != to {
            ring(from.min(to), from.max(to), style.fill);
        }
        self.paint_knob(painter, at(to), thick, style);
    }

    fn paint_knob(&self, painter: &mut Painter, at: Point, radius: f32, style: &SliderStyle) {
        let radius = radius + self.growth.get();
        painter.circle(Point::new(at.x, at.y + 0.5), radius + 1.0, style.shade);
        painter.circle(at, radius, style.knob);
    }
}

impl Widget for Capsule {
    fn layout(&mut self, _cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        let longest = |least: f32, most: f32| if most.is_finite() { most } else { least };
        let (least, most, width) = (constraints.min, constraints.max, self.style.get().height);
        match self.slider.form {
            Form::Across => Size::new(longest(least.width, most.width), width),
            Form::Upright => Size::new(width, longest(least.height, most.height)),
            Form::Dial => Size::new(width, width),
        }
    }

    fn paint(&self, painter: &mut Painter, size: Size) {
        let style = self.style.get();
        if self.slider.form == Form::Dial {
            self.paint_dial(painter, size, &style);
        } else {
            self.paint_capsule(painter, size, &style);
        }
        if self.focused.get() {
            painter.push(Command::Rect {
                rect: Rect::from_size(Point::ZERO, size),
                radius: size.width.min(size.height) / 2.0,
                fill: Color::default(),
                stroke: Stroke {
                    width: 2.0,
                    color: style.focus,
                },
            });
        }
    }

    fn event(&mut self, cx: &mut EventCx, event: &Event) -> bool {
        match event {
            Event::PointerDown {
                pointer,
                button: Button::Primary,
            } => {
                cx.capture_pointer();
                self.hold(cx, true);
                let size = cx.size();
                let at = self.slider.along(pointer.position, size);
                let relative = self.slider.relative;
                let knob = self.slider.knob(self.slider.value.get(), size);
                (self.at, self.lag) = (at, if relative { at - knob } else { 0.0 });
                let twice = self.pressed_twice(cx, at);
                match self.slider.reset.filter(|_| twice) {
                    Some(value) => {
                        // The rest of this press moves nothing, or it would undo the reset.
                        self.dragging = false;
                        self.slider.set(value);
                    }
                    None if relative => {}
                    None => self.slider.set(self.slider.point(at, size)),
                }
                true
            }
            Event::PointerMove(pointer) if self.dragging => {
                let size = cx.size();
                let at = self.slider.along(pointer.position, size);
                if self
                    .pressed
                    .is_some_and(|(_, was)| (at - was).abs() > DOUBLE_REACH)
                {
                    // A drag is not the first half of a double press.
                    self.pressed = None;
                }
                if pointer.modifiers.command {
                    self.lag += (at - self.at) * (1.0 - FINE);
                }
                if self.slider.relative {
                    // Past an end it is taken hold of again, and turns back at once.
                    let (start, end) = self.slider.travel(size);
                    self.lag = at - (at - self.lag).clamp(start, end);
                }
                self.at = at;
                self.slider.set(self.slider.point(at - self.lag, size));
                true
            }
            Event::PointerUp {
                button: Button::Primary,
                ..
            } => {
                self.hold(cx, false);
                true
            }
            Event::PointerCancel => {
                if let Some(before) = self.before {
                    self.slider.value.set(before);
                }
                self.hold(cx, false);
                true
            }
            Event::PointerEnter | Event::PointerLeave => {
                self.hovered = *event == Event::PointerEnter;
                self.grow(cx, 0.0);
                false
            }
            Event::Frame(seconds) => {
                self.grow(cx, *seconds);
                true
            }
            Event::Focus(focused) => {
                self.focused.set(*focused);
                self.grow(cx, 0.0);
                true
            }
            Event::Key { key, .. } => self.key(key),
            _ => false,
        }
    }

    fn focusable(&self) -> bool {
        self.slider.keyboard
    }

    fn takes_keyboard_on_press(&self) -> bool {
        self.slider.keyboard_on_press
    }

    fn semantics(&self) -> Option<Semantics> {
        let mut semantics = Semantics::new(Role::Slider).label(&*self.slider.label);
        semantics.value = Some(format!("{}", self.slider.value.get()));
        Some(semantics)
    }
}

/// A [`Slider`] with nothing but its value, in steps of `step` (0 for any value).
pub fn slider<M>(
    label: &str,
    value: Signal<f32>,
    range: (f32, f32),
    step: f32,
    style: impl IntoProp<SliderStyle, M>,
) -> View {
    Slider::new(label, value, range).step(step).view(style)
}
