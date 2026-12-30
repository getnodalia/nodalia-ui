//! A capsule slider.

use alloc::format;
use alloc::rc::Rc;

use super::{IntoProp, Prop, View};
use crate::access::{Role, Semantics};
use crate::event::{Button, Event, Key};
use crate::geometry::{Constraints, Point, Rect, Size};
use crate::reactive::Signal;
use crate::scene::{Color, Command, Painter, Stroke};
use crate::tree::{EventCx, LayoutCx, Widget};

/// The look of a [`slider`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SliderStyle {
    pub height: f32,
    pub track: Color,
    pub fill: Color,
    pub knob: Color,
    /// Around the slider while it has the keyboard.
    pub focus: Color,
}

struct Slider {
    label: Rc<str>,
    value: Signal<f32>,
    min: f32,
    max: f32,
    step: f32,
    style: Prop<SliderStyle>,
    dragging: bool,
    focused: Signal<bool>,
}

impl Slider {
    /// How far along the track the value is, from 0 to 1.
    fn share(&self) -> f32 {
        let span = self.max - self.min;
        let share = (self.value.get() - self.min) / span;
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

impl Widget for Slider {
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
        let radius = size.height / 2.0;
        let whole = Rect::from_size(Point::ZERO, size);
        painter.fill(whole, radius, style.track);
        let centre = radius + self.share() * (size.width - size.height).max(0.0);
        painter.fill(
            Rect::new(0.0, 0.0, centre + radius, size.height),
            radius,
            style.fill,
        );
        let knob = (radius - 3.0).max(1.0);
        painter.fill(
            Rect::new(centre - knob, radius - knob, centre + knob, radius + knob),
            knob,
            style.knob,
        );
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
                self.dragging = true;
                cx.capture_pointer();
                self.set(self.point(pointer.position.x, cx.size()));
                true
            }
            Event::PointerMove(pointer) if self.dragging => {
                self.set(self.point(pointer.position.x, cx.size()));
                true
            }
            Event::PointerUp { .. } | Event::PointerCancel if self.dragging => {
                self.dragging = false;
                true
            }
            Event::Focus(focused) => {
                self.focused.set(*focused);
                true
            }
            Event::Key { key, .. } => {
                let step = if self.step > 0.0 {
                    self.step
                } else {
                    (self.max - self.min) / 100.0
                };
                match key {
                    Key::Left | Key::Down => self.set(self.value.get() - step),
                    Key::Right | Key::Up => self.set(self.value.get() + step),
                    Key::Home => self.set(self.min),
                    Key::End => self.set(self.max),
                    _ => return false,
                }
                true
            }
            _ => false,
        }
    }

    fn focusable(&self) -> bool {
        true
    }

    fn semantics(&self) -> Option<Semantics> {
        let mut semantics = Semantics::new(Role::Slider).label(&*self.label);
        semantics.value = Some(format!("{}", self.value.get()));
        Some(semantics)
    }
}

/// A capsule slider for `value`, between `range.0` and `range.1`, in steps of `step` (0 for any value).
///
/// It is as wide as it can be. It is pressed or dragged, and the arrow keys, Home and End move it.
/// A range that is empty or not finite shows the start and takes nothing.
pub fn slider<M>(
    label: &str,
    value: Signal<f32>,
    range: (f32, f32),
    step: f32,
    style: impl IntoProp<SliderStyle, M>,
) -> View {
    let (min, max) = if range.0.is_finite() && range.1.is_finite() && range.0 <= range.1 {
        range
    } else {
        (0.0, 0.0)
    };
    let widget = Slider {
        label: label.into(),
        value,
        min,
        max,
        step: if step.is_finite() { step } else { 0.0 },
        style: style.into_prop(),
        dragging: false,
        focused: Signal::new(false),
    };
    View::new(widget, alloc::vec::Vec::new())
}
