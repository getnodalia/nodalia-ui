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

/// The look of a [`Slider`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SliderStyle {
    pub height: f32,
    /// Between the capsule's edge and the bar and the knob inside it.
    pub inset: f32,
    pub track: Color,
    pub fill: Color,
    pub knob: Color,
    /// The disc under the knob that sets it off from the bar.
    pub shade: Color,
    /// Around the slider while it has the keyboard.
    pub focus: Color,
}

/// A capsule slider for a value, set up before it is made into a [`View`].
///
/// It is as wide as it can be. It is pressed or dragged, and the arrow keys, Home and End move it.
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
    held: Option<Signal<bool>>,
    keyboard_on_press: bool,
}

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
            held: None,
            keyboard_on_press: true,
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

    pub fn view<M>(self, style: impl IntoProp<SliderStyle, M>) -> View {
        let widget = Capsule {
            slider: self,
            style: style.into_prop(),
            dragging: false,
            before: None,
            hovered: false,
            focused: Signal::new(false),
            growth: Signal::new(0.0),
            pressed: None,
        };
        View::new(widget, Vec::new())
    }

    /// How far along the track `value` is, from 0 to 1.
    fn share(&self, value: f32) -> f32 {
        let share = (value - self.min) / (self.max - self.min);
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

    /// The value under `x` on a slider of this size. The knob's centre travels between the round ends.
    fn point(&self, x: f32, size: Size) -> f32 {
        let room = size.width - size.height;
        let share = if room > 0.0 {
            ((x - size.height / 2.0) / room).clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.min + share * (self.max - self.min)
    }
}

struct Capsule {
    slider: Slider,
    style: Prop<SliderStyle>,
    dragging: bool,
    /// The value before the press that holds it.
    before: Option<f32>,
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

    /// Whether a press at `x` is the second of two.
    fn pressed_twice(&mut self, cx: &EventCx, x: f32) -> bool {
        let Some(now) = cx.now() else {
            return false;
        };
        let twice = self
            .pressed
            .is_some_and(|(then, at)| now - then <= DOUBLE_PRESS && (x - at).abs() <= DOUBLE_REACH);
        self.pressed = (!twice).then_some((now, x));
        twice
    }

    fn key(&self, key: &Key) -> bool {
        let slider = &self.slider;
        let step = if slider.step > 0.0 {
            slider.step
        } else {
            (slider.max - slider.min) / 100.0
        };
        match key {
            Key::Left | Key::Down => slider.set(slider.value.get() - step),
            Key::Right | Key::Up => slider.set(slider.value.get() + step),
            Key::Home => slider.set(slider.min),
            Key::End => slider.set(slider.max),
            _ => return false,
        }
        true
    }
}

impl Widget for Capsule {
    fn layout(&mut self, _cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        let width = if constraints.max.width.is_finite() {
            constraints.max.width
        } else {
            constraints.min.width
        };
        Size::new(width, self.style.get().height)
    }

    fn paint(&self, painter: &mut Painter, size: Size) {
        let style = self.style.get();
        let slider = &self.slider;
        let radius = size.height / 2.0;
        let whole = Rect::from_size(Point::ZERO, size);
        let along = |value| radius + slider.share(value) * (size.width - size.height).max(0.0);
        let centre = along(slider.value.get());
        let knob = (radius - style.inset).max(1.0);
        if slider.ramp.is_empty() {
            painter.fill(whole, radius, style.track);
            let from = slider.from.map_or(radius - knob, along);
            let bar = Rect::new(
                from.min(centre - knob),
                radius - knob,
                from.max(centre + knob),
                radius + knob,
            );
            painter.fill(bar, knob, style.fill);
        } else {
            painter.ramp(whole, radius, Rc::clone(&slider.ramp));
        }
        let knob = knob + self.growth.get();
        painter.circle(Point::new(centre, radius + 0.5), knob + 1.0, style.shade);
        painter.circle(Point::new(centre, radius), knob, style.knob);
        if self.focused.get() {
            painter.push(Command::Rect {
                rect: whole,
                radius,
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
                let x = pointer.position.x;
                let twice = self.pressed_twice(cx, x);
                match self.slider.reset.filter(|_| twice) {
                    Some(value) => {
                        // The rest of this press moves nothing, or it would undo the reset.
                        self.dragging = false;
                        self.slider.set(value);
                    }
                    None => self.slider.set(self.slider.point(x, cx.size())),
                }
                true
            }
            Event::PointerMove(pointer) if self.dragging => {
                let x = pointer.position.x;
                if self
                    .pressed
                    .is_some_and(|(_, at)| (x - at).abs() > DOUBLE_REACH)
                {
                    // A drag is not the first half of a double press.
                    self.pressed = None;
                }
                self.slider.set(self.slider.point(x, cx.size()));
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
        true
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
