//! A number that is dragged, stepped or written.

use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec;

use super::{PressState, View, dynamic, empty};
use crate::access::{Role, Semantics};
use crate::event::{Button, Cursor, Event, Key};
use crate::field::{FieldColors, TextField};
use crate::geometry::{Constraints, Point, Size};
use crate::reactive::{Signal, untracked};
use crate::scene::{Color, Command, Painter, TextStyle};
use crate::text::{Selection, TextLayout};
use crate::tree::{EventCx, LayoutCx, Widget};

/// How far a press moves before it is a drag and not a click.
const DRAG_REACH: f32 = 4.0;

/// What both the number and the field that writes it need.
struct Number {
    value: Signal<f64>,
    min: f64,
    max: f64,
    decimals: usize,
    separator: char,
    /// The text being written, while it is.
    written: Signal<String>,
    selection: Signal<Selection>,
    editing: Signal<bool>,
}

impl Number {
    fn format(&self, value: f64) -> String {
        let mut text = format!("{value:.*}", self.decimals);
        if text.contains('.') {
            text.truncate(text.trim_end_matches('0').trim_end_matches('.').len());
        }
        if text == "-0" {
            text.remove(0);
        }
        if self.separator != '.' {
            text = text.replace('.', self.separator.encode_utf8(&mut [0; 4]));
        }
        text
    }

    fn parse(&self, text: &str) -> Option<f64> {
        let text: String = text
            .chars()
            .filter(|c| !c.is_whitespace())
            .map(|c| if c == self.separator { '.' } else { c })
            .collect();
        text.parse().ok().filter(|v: &f64| v.is_finite())
    }

    fn set(&self, value: f64) {
        if value.is_finite() {
            let value = value.max(self.min).min(self.max);
            if untracked(|| self.value.get()) != value {
                self.value.set(value);
            }
        }
    }

    /// `value` rounded to the decimals that are shown.
    fn round(&self, value: f64) -> f64 {
        format!("{value:.*}", self.decimals)
            .parse()
            .unwrap_or(value)
    }

    fn step(&self, by: f64) {
        self.set(self.round(untracked(|| self.value.get()) + by));
        if untracked(|| self.editing.get()) {
            self.written
                .set(self.format(untracked(|| self.value.get())));
        }
    }

    fn start(&self, text: Option<String>) {
        let typed = text.is_some();
        let text = text.unwrap_or_else(|| self.format(untracked(|| self.value.get())));
        let chosen = if typed {
            Selection::at(text.len())
        } else {
            Selection::new(0, text.len())
        };
        if typed && let Some(value) = self.parse(&text) {
            self.set(value);
        }
        self.written.set(text);
        self.selection.set(chosen);
        self.editing.set(true);
    }
}

struct Drag {
    from: Point,
    last: Point,
    /// The value before rounding, once it is a drag.
    raw: Option<f64>,
}

/// The number, over the look, with the field that writes it while one does.
struct NumberBox {
    number: Rc<Number>,
    label: Rc<str>,
    speed: f64,
    style: TextStyle,
    size: Size,
    state: PressState,
    /// The ring of the look: with the keyboard, or while it is written.
    lit: Signal<bool>,
    drag: Option<Drag>,
}

/// The number while nothing is written. It is a child, drawn after the look: drawn by its parent it
/// would be under it.
struct Face {
    number: Rc<Number>,
    style: TextStyle,
    color: Color,
    shown: Option<Rc<dyn TextLayout>>,
}

impl Widget for Face {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        let text = self.number.format(self.number.value.get());
        self.shown = Some(cx.shape_text(&text, self.style, f32::INFINITY));
        constraints.max
    }

    fn paint(&self, painter: &mut Painter, _size: Size) {
        if let Some(layout) = &self.shown {
            painter.push(Command::Shaped {
                at: Point::ZERO,
                layout: Rc::clone(layout),
                color: self.color,
            });
        }
    }
}

impl Widget for NumberBox {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        let size = constraints.constrain(self.size);
        cx.layout_child(0, Constraints::tight(size));
        cx.place_child(0, Point::ZERO);
        let editing = self.number.editing.get();
        let lit = editing || self.state.focused.get();
        if untracked(|| self.lit.get()) != lit {
            self.lit.set(lit);
        }
        let text = if editing {
            self.number.written.get()
        } else {
            self.number.format(self.number.value.get())
        };
        let shown = cx.shape_text(&text, self.style, f32::INFINITY);
        let width = shown.size().width;
        let height = shown.size().height;
        let at = Point::new(
            ((size.width - width) / 2.0).max(0.0),
            ((size.height - height) / 2.0).max(0.0),
        );
        // Room for the caret after the last character.
        let room = Size::new((width + 2.0).min(size.width), height);
        cx.layout_child(1, Constraints::tight(room));
        cx.place_child(1, at);
        size
    }

    fn event(&mut self, cx: &mut EventCx, event: &Event) -> bool {
        let number = &self.number;
        let editing = untracked(|| number.editing.get());
        match event {
            Event::PointerDown {
                pointer,
                button: Button::Primary,
            } if !editing => {
                self.drag = Some(Drag {
                    from: pointer.position,
                    last: pointer.position,
                    raw: None,
                });
                self.state.pressed.set(true);
                cx.capture_pointer();
                true
            }
            Event::PointerMove(pointer) if self.drag.is_some() => {
                if let Some(drag) = &mut self.drag {
                    let moved = pointer.position - drag.from;
                    if drag.raw.is_none() && moved.x.abs().max(moved.y.abs()) > DRAG_REACH {
                        drag.raw = Some(untracked(|| number.value.get()));
                    }
                    if let Some(raw) = &mut drag.raw {
                        // Right and up are more.
                        let by = pointer.position - drag.last;
                        let slow = if pointer.modifiers.shift { 0.1 } else { 1.0 };
                        *raw = (*raw + f64::from(by.x - by.y) * self.speed * slow)
                            .max(number.min)
                            .min(number.max);
                        number.set(number.round(*raw));
                        drag.last = pointer.position;
                    }
                }
                true
            }
            Event::PointerUp { .. } if self.drag.is_some() => {
                let clicked = self.drag.take().is_some_and(|drag| drag.raw.is_none());
                self.state.pressed.set(false);
                if clicked {
                    number.start(None);
                }
                true
            }
            Event::PointerCancel => {
                self.drag = None;
                self.state.pressed.set(false);
                true
            }
            Event::PointerEnter | Event::PointerLeave => {
                self.state.hovered.set(*event == Event::PointerEnter);
                true
            }
            Event::Focus(focused) => {
                self.state.focused.set(*focused);
                true
            }
            Event::Text(text) if !editing => {
                let number_like = text
                    .chars()
                    .all(|c| c.is_ascii_digit() || c == '-' || c == '.' || c == number.separator);
                if number_like && !text.is_empty() {
                    number.start(Some(text.clone()));
                }
                true
            }
            Event::SetText(text) => {
                if let Some(value) = number.parse(text) {
                    number.set(value);
                }
                true
            }
            Event::Key { key, modifiers } => match key {
                Key::Up => {
                    number.step(self.speed);
                    true
                }
                Key::Down => {
                    number.step(-self.speed);
                    true
                }
                Key::Enter if !editing => {
                    number.start(None);
                    true
                }
                Key::Escape if editing => {
                    number.editing.set(false);
                    false
                }
                // What it writes comes as a text.
                Key::Space | Key::Character(_) => !modifiers.command && !modifiers.control,
                _ => false,
            },
            _ => false,
        }
    }

    fn focusable(&self) -> bool {
        // While it is written the field has the keyboard.
        !untracked(|| self.number.editing.get())
    }

    fn cursor(&self) -> Option<Cursor> {
        Some(Cursor::ResizeHorizontal)
    }

    fn semantics(&self) -> Option<Semantics> {
        if self.number.editing.get() {
            return None;
        }
        let mut semantics = Semantics::new(Role::SpinButton).label(&*self.label);
        semantics.value = Some(self.number.format(self.number.value.get()));
        Some(semantics)
    }
}

/// A number that is dragged, stepped with the arrows or written after a click. See [`number_field`].
pub struct NumberField {
    value: Signal<f64>,
    label: Rc<str>,
    speed: f64,
    range: (f64, f64),
    decimals: usize,
    separator: char,
    style: TextStyle,
    colors: FieldColors,
    size: Size,
    autofocus: bool,
}

/// A number over `value`, that can be dragged, stepped or written.
///
/// A drag to the right or up raises it by [`speed`](NumberField::speed) for each pixel, ten times
/// slower with Shift. A click, Enter or a digit writes it, and what is written counts as it is typed.
/// It takes nothing that is not a finite number.
///
/// ```
/// use nodui_kit_core::{reactive::Signal, view::number_field};
///
/// let height = Signal::new(15.0);
/// let view = number_field(height.clone()).label("Height").range(0.0, 409.0).view();
/// ```
pub fn number_field(value: Signal<f64>) -> NumberField {
    NumberField {
        value,
        label: "".into(),
        speed: 1.0,
        range: (f64::MIN, f64::MAX),
        decimals: 2,
        separator: '.',
        style: TextStyle::new(14.0),
        colors: FieldColors::default(),
        size: Size::new(56.0, 20.0),
        autofocus: false,
    }
}

impl NumberField {
    /// Its name for those who cannot see it.
    pub fn label(mut self, label: &str) -> Self {
        self.label = label.into();
        self
    }

    /// What a pixel of drag or a press of an arrow adds.
    pub fn speed(mut self, speed: f64) -> Self {
        if speed.is_finite() && speed > 0.0 {
            self.speed = speed;
        }
        self
    }

    /// The least and the most it can be set to here.
    pub fn range(mut self, min: f64, max: f64) -> Self {
        if min <= max {
            self.range = (min, max);
        }
        self
    }

    /// How many decimals it shows and keeps, at most 15.
    pub fn max_decimals(mut self, decimals: usize) -> Self {
        self.decimals = decimals.min(15);
        self
    }

    pub fn decimal_separator(mut self, separator: char) -> Self {
        self.separator = separator;
        self
    }

    pub fn style(mut self, style: TextStyle) -> Self {
        self.style = style;
        self
    }

    pub fn colors(mut self, colors: FieldColors) -> Self {
        self.colors = colors;
        self
    }

    pub fn size(mut self, size: Size) -> Self {
        self.size = size;
        self
    }

    /// Start being written, with all of it chosen.
    pub fn autofocus(mut self) -> Self {
        self.autofocus = true;
        self
    }

    pub fn view(self) -> View {
        self.view_with(|_| empty())
    }

    /// The field with `look` behind it, as large as the field, drawn from its state.
    pub fn view_with(self, look: impl FnOnce(PressState) -> View) -> View {
        let number = Rc::new(Number {
            value: self.value,
            min: self.range.0,
            max: self.range.1,
            decimals: self.decimals,
            separator: self.separator,
            written: Signal::new(String::new()),
            selection: Signal::new(Selection::default()),
            editing: Signal::new(false),
        });
        if self.autofocus {
            number.start(None);
        }
        let state = PressState {
            hovered: Signal::new(false),
            pressed: Signal::new(false),
            focused: Signal::new(false),
            marked: Signal::new(false),
        };
        // While it is written it looks as with the keyboard.
        let lit = Signal::new(false);
        let behind = look(PressState {
            hovered: state.hovered.clone(),
            pressed: state.pressed.clone(),
            focused: lit.clone(),
            marked: lit.clone(),
        });
        let written = Rc::clone(&number);
        let label = Rc::clone(&self.label);
        let (style, colors) = (self.style, self.colors);
        let editor = dynamic(move || {
            if !written.editing.get() {
                let face = Face {
                    number: Rc::clone(&written),
                    style,
                    color: colors.text,
                    shown: None,
                };
                return View::new(face, Vec::new());
            }
            let (changed, left, submit) = (
                Rc::clone(&written),
                Rc::clone(&written),
                Rc::clone(&written),
            );
            let field = TextField::new(written.written.clone())
                .label(Rc::clone(&label))
                .selection(written.selection.clone())
                .style(style)
                .colors(colors)
                .padding(Point::ZERO)
                .on_change(move |text| {
                    if let Some(value) = changed.parse(text) {
                        changed.set(value);
                    }
                })
                .on_blur(move || left.editing.set(false))
                .on_submit(move || submit.editing.set(false))
                .autofocus();
            let chosen = untracked(|| written.selection.get());
            let view = field.view();
            // Taking the keyboard chooses everything; a typed start goes on where it is.
            written.selection.set(chosen);
            view
        });
        let widget = NumberBox {
            number,
            label: self.label,
            speed: self.speed,
            style: self.style,
            size: self.size,
            state,
            lit,
            drag: None,
        };
        View::new(widget, vec![behind, editor])
    }
}
