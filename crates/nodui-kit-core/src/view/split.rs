//! Two panes side by side or one over the other, with a divider that is dragged.

use alloc::format;
use alloc::rc::Rc;
use core::cell::Cell;

use super::View;
use crate::access::{Role, Semantics};
use crate::event::{Button, Cursor, Event, Key};
use crate::geometry::{Constraints, Point, Rect, Size};
use crate::reactive::Signal;
use crate::scene::{Color, Painter};
use crate::tree::{EventCx, LayoutCx, Widget};

/// The pixels an arrow key moves the divider.
const KEY_STEP: f32 = 16.0;

/// The look and the limits of a [`split`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SplitStyle {
    /// Whether the panes are one over the other.
    pub vertical: bool,
    /// The gap between the panes, all of which is dragged.
    pub thickness: f32,
    /// Painted in the gap while the pointer is over it or drags it.
    pub line: Color,
    /// The least size of the first and of the second pane, along the split.
    pub least: (f32, f32),
}

/// Where the last layout put the divider, and between what it may go.
#[derive(Clone, Copy, Default)]
struct Span {
    at: f32,
    low: f32,
    high: f32,
}

struct Split {
    first: Signal<f32>,
    style: SplitStyle,
    span: Rc<Cell<Span>>,
}

impl Widget for Split {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        let SplitStyle {
            vertical,
            thickness,
            least,
            ..
        } = self.style;
        let max = constraints.max;
        let fit = |value: f32, min: f32| if value.is_finite() { value } else { min };
        let size = Size::new(
            fit(max.width, constraints.min.width),
            fit(max.height, constraints.min.height),
        );
        let along = if vertical { size.height } else { size.width };
        let room = (along - thickness).max(0.0);
        // When there is not room for both, the second pane gives way first.
        let high = (room - least.1).max(0.0);
        let low = least.0.min(high);
        let wanted = self.first.get();
        let at = if wanted.is_finite() { wanted } else { low };
        let at = at.max(low).min(high);
        self.span.set(Span { at, low, high });
        let pane = |length: f32| {
            let size = if vertical {
                Size::new(size.width, length)
            } else {
                Size::new(length, size.height)
            };
            Constraints {
                min: size,
                max: size,
            }
        };
        let offset = |along: f32| {
            if vertical {
                Point::new(0.0, along)
            } else {
                Point::new(along, 0.0)
            }
        };
        cx.layout_child(0, pane(at));
        cx.place_child(0, Point::ZERO);
        cx.layout_child(1, pane(thickness));
        cx.place_child(1, offset(at));
        cx.layout_child(2, pane((room - at).max(0.0)));
        cx.place_child(2, offset(at + thickness));
        size
    }
}

struct Divider {
    label: Rc<str>,
    first: Signal<f32>,
    style: SplitStyle,
    span: Rc<Cell<Span>>,
    /// Where on the divider it was taken.
    grabbed: Option<f32>,
    hovered: Signal<bool>,
}

impl Divider {
    fn move_to(&self, at: f32) {
        let span = self.span.get();
        if at.is_finite() {
            self.first.set(at.max(span.low).min(span.high));
        }
    }

    fn along(&self, point: Point) -> f32 {
        if self.style.vertical {
            point.y
        } else {
            point.x
        }
    }
}

impl Widget for Divider {
    fn layout(&mut self, _cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        constraints.max
    }

    fn paint(&self, painter: &mut Painter, size: Size) {
        if self.hovered.get() {
            let (line, half) = (self.style.line, 1.0);
            let rect = if self.style.vertical {
                let middle = size.height / 2.0;
                Rect::new(0.0, middle - half, size.width, middle + half)
            } else {
                let middle = size.width / 2.0;
                Rect::new(middle - half, 0.0, middle + half, size.height)
            };
            painter.fill(rect, half, line);
        }
    }

    fn event(&mut self, cx: &mut EventCx, event: &Event) -> bool {
        match event {
            Event::PointerDown {
                pointer,
                button: Button::Primary,
            } => {
                self.grabbed = Some(self.along(pointer.position));
                cx.capture_pointer();
                true
            }
            Event::PointerMove(pointer) => match self.grabbed {
                Some(grabbed) => {
                    let moved = self.along(pointer.position) - grabbed;
                    self.move_to(self.span.get().at + moved);
                    true
                }
                None => false,
            },
            Event::PointerUp { .. } | Event::PointerCancel => self.grabbed.take().is_some(),
            Event::PointerEnter => {
                self.hovered.set(true);
                true
            }
            Event::PointerLeave => {
                self.hovered.set(self.grabbed.is_some());
                true
            }
            Event::Key { key, .. } => {
                let (back, on) = if self.style.vertical {
                    (Key::Up, Key::Down)
                } else {
                    (Key::Left, Key::Right)
                };
                let at = self.span.get().at;
                if *key == back {
                    self.move_to(at - KEY_STEP);
                } else if *key == on {
                    self.move_to(at + KEY_STEP);
                } else {
                    return false;
                }
                true
            }
            _ => false,
        }
    }

    fn focusable(&self) -> bool {
        true
    }

    fn cursor(&self) -> Option<Cursor> {
        Some(if self.style.vertical {
            Cursor::ResizeVertical
        } else {
            Cursor::ResizeHorizontal
        })
    }

    fn semantics(&self) -> Option<Semantics> {
        let mut semantics = Semantics::new(Role::Slider).label(&*self.label);
        semantics.value = Some(format!("{}", self.first.get()));
        Some(semantics)
    }
}

/// `first` and `second` with a divider between them that is dragged, or moved with the arrow keys.
///
/// `size` is the width of the first pane, or its height when the split is vertical. It is kept as the person
/// left it: a window too small shows less without changing it.
pub fn split(label: &str, size: Signal<f32>, style: SplitStyle, first: View, second: View) -> View {
    let span = Rc::new(Cell::new(Span::default()));
    let divider = Divider {
        label: label.into(),
        first: size.clone(),
        style,
        span: Rc::clone(&span),
        grabbed: None,
        hovered: Signal::new(false),
    };
    let divider = View::new(divider, alloc::vec::Vec::new());
    let split = Split {
        first: size,
        style,
        span,
    };
    View::new(split, alloc::vec![first, divider, second])
}
