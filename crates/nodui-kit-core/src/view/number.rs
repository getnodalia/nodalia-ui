//! A number that is dragged, stepped or written.

use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec;
use core::cell::{Cell, RefCell};

use super::{Align, PressState, View, dynamic, empty};
use crate::access::{Role, Semantics};
use crate::event::{Button, Cursor, Event, Key, Modifiers};
use crate::field::{FieldColors, TextField};
use crate::geometry::{Constraints, Point, Size};
use crate::reactive::{Signal, untracked};
use crate::scene::{Color, Command, Painter, TextStyle};
use crate::text::{Selection, TextLayout};
use crate::tree::{EventCx, LayoutCx, Widget};

/// How far a press moves before it is a drag and not a click.
const DRAG_REACH: f32 = 4.0;

/// What someone is writing in a number, for whoever has to know it or change it.
#[derive(Clone)]
pub struct Writing {
    /// Whether someone is.
    pub on: Signal<bool>,
    pub text: Signal<String>,
    pub selection: Signal<Selection>,
}

impl Default for Writing {
    fn default() -> Self {
        Self {
            on: Signal::new(false),
            text: Signal::new(String::new()),
            selection: Signal::new(Selection::default()),
        }
    }
}

type Format = Rc<dyn Fn(f64) -> String>;
type Parse = Rc<dyn Fn(&str, f64) -> Option<f64>>;

/// What both the number and the field that writes it need.
struct Number {
    value: Signal<f64>,
    min: f64,
    max: f64,
    /// The least and the most that are shown.
    decimals: (usize, usize),
    separator: char,
    format: Option<Format>,
    parse: Option<Parse>,
    /// What goes around it while nobody writes.
    around: (Rc<str>, Rc<str>),
    writing: Writing,
    /// Whether what is written counts only when it is done.
    at_the_end: bool,
    /// The value when someone began to write, and how it was written then.
    from: Cell<f64>,
    from_text: RefCell<String>,
}

impl Number {
    fn format(&self, value: f64) -> String {
        if let Some(format) = &self.format {
            return format(value);
        }
        let (least, most) = self.decimals;
        let mut text = format!("{value:.most$}");
        if let Some(point) = text.find('.') {
            let kept = text.trim_end_matches('0').len();
            // The point stays only before a decimal.
            let kept = kept.max(point + 1 + least);
            text.truncate(if kept == point + 1 { point } else { kept });
        }
        if text == "-0" {
            text.remove(0);
        }
        if self.separator != '.' {
            text = text.replace('.', self.separator.encode_utf8(&mut [0; 4]));
        }
        text
    }

    /// With what goes around it.
    fn shown(&self) -> String {
        let (before, after) = &self.around;
        format!("{before}{}{after}", self.format(self.value.get()))
    }

    fn parse(&self, text: &str) -> Option<f64> {
        if let Some(parse) = &self.parse {
            return parse(text, self.from.get()).filter(|v| v.is_finite());
        }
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

    /// `value` rounded to the decimals that adding `by` changes, if they are shown.
    fn round(&self, value: f64, by: f64) -> f64 {
        let digits = (0..self.decimals.1)
            .find(|digits| by.abs() * 10_f64.powi(*digits as i32) > 0.999)
            .unwrap_or(self.decimals.1);
        format!("{value:.digits$}").parse().unwrap_or(value)
    }

    fn step(&self, by: f64) {
        let value = untracked(|| self.value.get()) + by;
        self.set(
            format!("{value:.*}", self.decimals.1)
                .parse()
                .unwrap_or(value),
        );
        if untracked(|| self.writing.on.get()) {
            self.writing
                .text
                .set(self.format(untracked(|| self.value.get())));
        }
    }

    /// What is written counts now, if it means anything.
    fn take(&self, text: &str) {
        if let Some(value) = self.parse(text) {
            self.set(value);
        }
    }

    fn end(&self) {
        if !untracked(|| self.writing.on.get()) {
            return;
        }
        self.writing.on.set(false);
        let text = untracked(|| self.writing.text.get());
        // What was not touched is as exact as it was, whatever it shows.
        if self.at_the_end && *self.from_text.borrow() != text {
            self.take(&text);
        }
    }

    /// Stops writing it. What does not count until the end is forgotten.
    fn give_up(&self) {
        if self.at_the_end {
            self.writing.text.set(self.from_text.borrow().clone());
        }
        self.writing.on.set(false);
    }

    fn start(&self, text: Option<String>) {
        let typed = text.is_some();
        self.from.set(untracked(|| self.value.get()));
        let was = self.format(untracked(|| self.value.get()));
        let text = text.unwrap_or_else(|| was.clone());
        self.from_text.replace(was);
        let chosen = if typed {
            Selection::at(text.len())
        } else {
            Selection::new(0, text.len())
        };
        if typed && !self.at_the_end {
            self.take(&text);
        }
        self.writing.text.set(text);
        self.writing.selection.set(chosen);
        self.writing.on.set(true);
    }
}

/// How a drag changes it.
#[derive(Clone, Copy)]
struct Drags {
    /// Whether up is more as well as right.
    upwards: bool,
    /// How many times faster it goes with Shift and with Control, or Command in macOS.
    paces: (f64, f64),
}

impl Drags {
    fn pace(&self, modifiers: Modifiers) -> f64 {
        if modifiers.shift {
            self.paces.0
        } else if modifiers.control || modifiers.command {
            self.paces.1
        } else {
            1.0
        }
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
    drags: Drags,
    align: Align,
    padding: f32,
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
    /// The color with the pointer on it or in a drag.
    lit: Option<Color>,
    state: PressState,
    shown: Option<Rc<dyn TextLayout>>,
}

impl Widget for Face {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        let text = self.number.shown();
        self.shown = Some(cx.shape_text(&text, self.style, f32::INFINITY));
        constraints.max
    }

    fn paint(&self, painter: &mut Painter, _size: Size) {
        // Another text as wide as this one leaves the layout as it was, and has to be drawn: this
        // reads all that the text comes from.
        self.number.shown();
        if let Some(layout) = &self.shown {
            let pointed = || self.state.hovered.get() || self.state.pressed.get();
            let color = self.lit.filter(|_| pointed()).unwrap_or(self.color);
            painter.push(Command::Shaped {
                at: Point::ZERO,
                layout: Rc::clone(layout),
                color,
            });
        }
    }
}

impl Widget for NumberBox {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        let size = constraints.constrain(self.size);
        cx.layout_child(0, Constraints::tight(size));
        cx.place_child(0, Point::ZERO);
        let editing = self.number.writing.on.get();
        let lit = editing || self.state.focused.get();
        if untracked(|| self.lit.get()) != lit {
            self.lit.set(lit);
        }
        let text = if editing {
            self.number.writing.text.get()
        } else {
            self.number.shown()
        };
        let shown = cx.shape_text(&text, self.style, f32::INFINITY);
        let width = shown.size().width;
        let height = shown.size().height;
        let inside = (size.width - 2.0 * self.padding).max(0.0);
        let free = (inside - width).max(0.0);
        let at = Point::new(
            self.padding
                + match self.align {
                    Align::Start => 0.0,
                    Align::End => free,
                    _ => free / 2.0,
                },
            ((size.height - height) / 2.0).max(0.0),
        );
        // Room for the caret after the last character.
        let room = Size::new((width + 2.0).min(size.width - at.x), height);
        cx.layout_child(1, Constraints::tight(room));
        cx.place_child(1, at);
        size
    }

    fn event(&mut self, cx: &mut EventCx, event: &Event) -> bool {
        let number = &self.number;
        let editing = untracked(|| number.writing.on.get());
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
                    let up = if self.drags.upwards {
                        moved.y.abs()
                    } else {
                        0.0
                    };
                    if drag.raw.is_none() && moved.x.abs().max(up) > DRAG_REACH {
                        drag.raw = Some(untracked(|| number.value.get()));
                    }
                    if let Some(raw) = &mut drag.raw {
                        // Right and up are more.
                        let by = pointer.position - drag.last;
                        let by = if self.drags.upwards {
                            by.x - by.y
                        } else {
                            by.x
                        };
                        let pace = self.drags.pace(pointer.modifiers);
                        *raw = (*raw + f64::from(by) * self.speed * pace)
                            .max(number.min)
                            .min(number.max);
                        number.set(number.round(*raw, self.speed * pace));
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
                let sums = number.parse.is_some();
                let number_like = text.chars().all(|c| {
                    c.is_ascii_digit()
                        || "-.".contains(c)
                        || c == number.separator
                        || sums && "+*/(".contains(c)
                });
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
                    number.give_up();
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
        !untracked(|| self.number.writing.on.get())
    }

    fn cursor(&self) -> Option<Cursor> {
        Some(Cursor::ResizeHorizontal)
    }

    fn semantics(&self) -> Option<Semantics> {
        if self.number.writing.on.get() {
            return None;
        }
        let mut semantics = Semantics::new(Role::SpinButton).label(&*self.label);
        semantics.value = Some(self.number.shown());
        Some(semantics)
    }

    fn is_its_content(&self) -> bool {
        self.number.writing.on.get()
    }
}

/// A number that is dragged, stepped with the arrows or written after a click. See [`number_field`].
pub struct NumberField {
    value: Signal<f64>,
    label: Rc<str>,
    speed: f64,
    range: (f64, f64),
    decimals: (usize, usize),
    separator: char,
    format: Option<Format>,
    parse: Option<Parse>,
    around: (Rc<str>, Rc<str>),
    writing: Writing,
    style: TextStyle,
    colors: FieldColors,
    size: Size,
    align: Align,
    padding: f32,
    lit: Option<Color>,
    drags: Drags,
    at_the_end: bool,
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
        decimals: (0, 2),
        separator: '.',
        format: None,
        parse: None,
        around: ("".into(), "".into()),
        writing: Writing::default(),
        style: TextStyle::new(14.0),
        colors: FieldColors::default(),
        size: Size::new(56.0, 20.0),
        align: Align::Center,
        padding: 0.0,
        lit: None,
        drags: Drags {
            upwards: true,
            paces: (0.1, 1.0),
        },
        at_the_end: false,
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
        let most = decimals.min(15);
        self.decimals = (self.decimals.0.min(most), most);
        self
    }

    /// How many decimals it shows even when they are zeros, at most 15.
    pub fn min_decimals(mut self, decimals: usize) -> Self {
        let least = decimals.min(15);
        self.decimals = (least, self.decimals.1.max(least));
        self
    }

    /// What is shown before and after it while nobody writes, such as a unit.
    pub fn around(mut self, before: &str, after: &str) -> Self {
        self.around = (before.into(), after.into());
        self
    }

    /// How it is shown and written, instead of as a decimal number.
    pub fn format(mut self, format: impl Fn(f64) -> String + 'static) -> Self {
        self.format = Some(Rc::new(format));
        self
    }

    /// What a text means, given the value there was before someone began to write it.
    pub fn parse(mut self, parse: impl Fn(&str, f64) -> Option<f64> + 'static) -> Self {
        self.parse = Some(Rc::new(parse));
        self
    }

    /// Where to keep what is being written.
    pub fn writing(mut self, writing: Writing) -> Self {
        self.writing = writing;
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

    /// Where the text goes in a field wider than it.
    pub fn align(mut self, align: Align) -> Self {
        self.align = align;
        self
    }

    /// The room left at each side of the text.
    pub fn padding(mut self, padding: f32) -> Self {
        self.padding = padding.max(0.0);
        self
    }

    /// The color of the number with the pointer on it and in a drag.
    pub fn lit(mut self, color: Color) -> Self {
        self.lit = Some(color);
        self
    }

    /// Only a drag to the sides changes it, not one up or down.
    pub fn sideways(mut self) -> Self {
        self.drags.upwards = false;
        self
    }

    /// How many times faster a drag goes with Shift, and with Control or, in macOS, Command.
    pub fn paces(mut self, shift: f64, command: f64) -> Self {
        let usable = |pace: f64| pace.is_finite() && pace > 0.0;
        if usable(shift) && usable(command) {
            self.drags.paces = (shift, command);
        }
        self
    }

    /// What is written counts when it is done, with Enter or by going elsewhere, and not as it is
    /// typed. Escape forgets it, and what nobody touched changes nothing.
    pub fn at_the_end(mut self) -> Self {
        self.at_the_end = true;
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
            format: self.format,
            parse: self.parse,
            around: self.around,
            writing: self.writing,
            at_the_end: self.at_the_end,
            from: Cell::new(0.0),
            from_text: RefCell::default(),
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
        let (style, colors, text_lit) = (self.style, self.colors, self.lit);
        let shown_in = state.clone();
        let editor = dynamic(move || {
            if !written.writing.on.get() {
                let face = Face {
                    number: Rc::clone(&written),
                    style,
                    color: colors.text,
                    lit: text_lit,
                    state: shown_in.clone(),
                    shown: None,
                };
                return View::new(face, Vec::new());
            }
            let (changed, left, submit) = (
                Rc::clone(&written),
                Rc::clone(&written),
                Rc::clone(&written),
            );
            let field = TextField::new(written.writing.text.clone())
                .label(Rc::clone(&label))
                .selection(written.writing.selection.clone())
                .style(style)
                .colors(colors)
                .padding(Point::ZERO)
                .on_change(move |text| {
                    if !changed.at_the_end {
                        changed.take(text);
                    }
                })
                .on_blur(move || left.end())
                .on_submit(move || submit.end())
                .autofocus();
            let chosen = untracked(|| written.writing.selection.get());
            let view = field.view();
            // Taking the keyboard chooses everything; a typed start goes on where it is.
            written.writing.selection.set(chosen);
            view
        });
        let widget = NumberBox {
            number,
            label: self.label,
            speed: self.speed,
            drags: self.drags,
            align: self.align,
            padding: self.padding,
            style: self.style,
            size: self.size,
            state,
            lit,
            drag: None,
        };
        View::new(widget, vec![behind, editor])
    }
}
