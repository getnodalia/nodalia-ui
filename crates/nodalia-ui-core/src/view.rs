//! Building blocks: functions that describe elements.
//!
//! A property takes a value, a signal, a memo or a function. With anything but a value, the element
//! follows it on its own.
//!
//! None of these has a look of its own. [`button`] and [`toggle`] know how a button and a check box
//! behave, and a function given to them draws every state, so a theme never repeats the behaviour.

use alloc::rc::Rc;
use core::cell::{Cell, RefCell};

use crate::access::{Role, Semantics};
use crate::event::{Button, Event, Key};
use crate::geometry::{Constraints, Point, Rect, Size};
use crate::reactive::{Memo, Signal, Tracker};
use crate::scene::{Color, Command, Painter, Stroke, TextStyle};
use crate::tree::{EventCx, LayoutCx, Widget};

/// A description of an element and what is in it.
pub struct View {
    pub(crate) widget: Box<dyn Widget>,
    pub(crate) children: Vec<Self>,
    pub(crate) key: u64,
    pub(crate) flex: f32,
}

impl View {
    pub fn new(widget: impl Widget, children: Vec<Self>) -> Self {
        Self {
            widget: Box::new(widget),
            children,
            key: 0,
            flex: 0.0,
        }
    }

    /// Take a share of the free space in a [`row`] or [`column`], in proportion to `share`.
    pub fn flex(mut self, share: f32) -> Self {
        self.flex = if share.is_finite() {
            share.max(0.0)
        } else {
            0.0
        };
        self
    }

    pub(crate) fn key(mut self, key: u64) -> Self {
        self.key = key;
        self
    }
}

/// A property: fixed, or worked out each time it is needed.
pub enum Prop<T> {
    Fixed(T),
    Live(Box<dyn Fn() -> T>),
}

impl<T: Clone> Prop<T> {
    pub fn get(&self) -> T {
        match self {
            Self::Fixed(value) => value.clone(),
            Self::Live(f) => f(),
        }
    }
}

/// Everything a property can be given as. `M` only tells the kinds apart; it is always inferred.
pub trait IntoProp<T, M> {
    fn into_prop(self) -> Prop<T>;
}

#[doc(hidden)]
pub mod kind {
    pub struct Fixed;
    pub struct Function;
    pub struct Reactive;
}

impl<T, U: Into<T>> IntoProp<T, kind::Fixed> for U {
    fn into_prop(self) -> Prop<T> {
        Prop::Fixed(self.into())
    }
}

impl<T, U: Into<T>, F: Fn() -> U + 'static> IntoProp<T, kind::Function> for F {
    fn into_prop(self) -> Prop<T> {
        Prop::Live(Box::new(move || self().into()))
    }
}

impl<T, U: Into<T> + Clone + 'static> IntoProp<T, kind::Reactive> for Signal<U> {
    fn into_prop(self) -> Prop<T> {
        Prop::Live(Box::new(move || self.get().into()))
    }
}

impl<T, U: Into<T> + Clone + PartialEq + 'static> IntoProp<T, kind::Reactive> for Memo<U> {
    fn into_prop(self) -> Prop<T> {
        Prop::Live(Box::new(move || self.get().into()))
    }
}

// -------------------------------------------------------------------- text

struct Text {
    text: Prop<Rc<str>>,
    style: TextStyle,
    color: Prop<Color>,
}

impl Widget for Text {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        cx.measure_text(&self.text.get(), self.style, constraints.max.width)
    }

    fn paint(&self, painter: &mut Painter, size: Size) {
        let rect = Rect::from_size(Point::ZERO, size);
        painter.text(rect, self.text.get(), self.style, self.color.get());
    }

    fn semantics(&self) -> Option<Semantics> {
        Some(Semantics::new(Role::Label).label(&*self.text.get()))
    }
}

/// Text in black at the usual size.
pub fn text<M>(text: impl IntoProp<Rc<str>, M>) -> View {
    styled_text(text, TextStyle::default(), Color::BLACK)
}

/// Text in a given style. A colour that changes paints the text again without measuring it.
pub fn styled_text<M, N>(
    text: impl IntoProp<Rc<str>, M>,
    style: TextStyle,
    color: impl IntoProp<Color, N>,
) -> View {
    let widget = Text {
        text: text.into_prop(),
        style,
        color: color.into_prop(),
    };
    View::new(widget, Vec::new())
}

// -------------------------------------------------------------------- boxes

/// The look of a [`frame`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FrameStyle {
    pub fill: Color,
    pub stroke: Stroke,
    pub radius: f32,
}

struct Frame {
    padding: Point,
    style: Prop<FrameStyle>,
}

impl Widget for Frame {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        let inner = constraints.shrink(self.padding.x, self.padding.y);
        let mut size = Size::ZERO;
        for i in 0..cx.child_count() {
            let child = cx.layout_child(i, inner);
            cx.place_child(i, self.padding);
            size = Size::new(size.width.max(child.width), size.height.max(child.height));
        }
        Size::new(
            size.width + 2.0 * self.padding.x,
            size.height + 2.0 * self.padding.y,
        )
    }

    fn paint(&self, painter: &mut Painter, size: Size) {
        let style = self.style.get();
        if style.fill.a > 0 || (style.stroke.width > 0.0 && style.stroke.color.a > 0) {
            painter.push(Command::Rect {
                rect: Rect::from_size(Point::ZERO, size),
                radius: style.radius,
                fill: style.fill,
                stroke: style.stroke,
            });
        }
    }
}

/// `child` with space around it (`padding` on each side, on each axis) on a background.
pub fn frame<M>(padding: Point, style: impl IntoProp<FrameStyle, M>, child: View) -> View {
    let widget = Frame {
        padding: Point::new(padding.x.max(0.0), padding.y.max(0.0)),
        style: style.into_prop(),
    };
    View::new(widget, vec![child])
}

struct Sized {
    width: Option<f32>,
    height: Option<f32>,
}

impl Widget for Sized {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        let mut inner = constraints;
        let fit = constraints.constrain(Size::new(
            self.width.unwrap_or(0.0),
            self.height.unwrap_or(0.0),
        ));
        if self.width.is_some() {
            (inner.min.width, inner.max.width) = (fit.width, fit.width);
        }
        if self.height.is_some() {
            (inner.min.height, inner.max.height) = (fit.height, fit.height);
        }
        let size = cx.layout_child(0, inner);
        cx.place_child(0, Point::ZERO);
        inner.constrain(size)
    }
}

/// `child` at a fixed width, height or both, as far as the parent allows.
pub fn sized(width: Option<f32>, height: Option<f32>, child: View) -> View {
    View::new(Sized { width, height }, vec![child])
}

// -------------------------------------------------------------------- rows and columns

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Start,
    Center,
    End,
    /// As wide as the column may be, or as high as the row may be. Where the parent sets no limit, as a
    /// row does with the width of what is in it, there is nothing to fill and it is as [`Self::Start`]:
    /// use [`sized`] or [`View::flex`]. Going by the widest child would mean laying out twice, and twice
    /// again at every level.
    Stretch,
}

struct Linear {
    vertical: bool,
    gap: f32,
    align: Align,
}

impl Linear {
    /// (along, across) of a size.
    fn split(&self, s: Size) -> (f32, f32) {
        if self.vertical {
            (s.height, s.width)
        } else {
            (s.width, s.height)
        }
    }

    fn join(&self, along: f32, across: f32) -> Size {
        if self.vertical {
            Size::new(across, along)
        } else {
            Size::new(along, across)
        }
    }
}

impl Widget for Linear {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        let (max_along, max_across) = self.split(constraints.max);
        let (_, min_across) = self.split(constraints.min);
        let stretch = self.align == Align::Stretch && max_across.is_finite();
        let across_min = if stretch { max_across } else { 0.0 };
        let count = cx.child_count();
        let mut sizes = vec![(0.0_f32, 0.0_f32); count];
        let mut used = self.gap * count.saturating_sub(1) as f32;
        let mut shares = 0.0;
        for (i, size) in sizes.iter_mut().enumerate() {
            let flex = cx.child_flex(i);
            if flex > 0.0 && max_along.is_finite() {
                shares += flex;
                continue;
            }
            let limits = Constraints {
                min: self.join(0.0, across_min),
                max: self.join(f32::INFINITY, max_across),
            };
            *size = self.split(cx.layout_child(i, limits));
            used += size.0;
        }
        if shares > 0.0 {
            let free = (max_along - used).max(0.0);
            for (i, size) in sizes.iter_mut().enumerate() {
                let flex = cx.child_flex(i);
                if flex > 0.0 {
                    let along = free * flex / shares;
                    let limits = Constraints {
                        min: self.join(along, across_min),
                        max: self.join(along, max_across),
                    };
                    *size = self.split(cx.layout_child(i, limits));
                    used += size.0;
                }
            }
        }
        let across = sizes.iter().fold(min_across, |m, s| m.max(s.1));
        let mut at = 0.0;
        for (i, size) in sizes.iter().enumerate() {
            let side = match self.align {
                Align::Start | Align::Stretch => 0.0,
                Align::Center => (across - size.1) / 2.0,
                Align::End => across - size.1,
            };
            let place = self.join(at, side);
            cx.place_child(i, Point::new(place.width, place.height));
            at += size.0 + self.gap;
        }
        self.join(used, across)
    }
}

/// Children one under the other.
pub fn column(children: impl IntoIterator<Item = View>) -> View {
    column_with(0.0, Align::Start, children)
}

/// Children one under the other, `gap` apart.
pub fn column_with(gap: f32, align: Align, children: impl IntoIterator<Item = View>) -> View {
    let widget = Linear {
        vertical: true,
        gap: gap.max(0.0),
        align,
    };
    View::new(widget, children.into_iter().collect())
}

/// Children side by side.
pub fn row(children: impl IntoIterator<Item = View>) -> View {
    row_with(0.0, Align::Start, children)
}

/// Children side by side, `gap` apart.
pub fn row_with(gap: f32, align: Align, children: impl IntoIterator<Item = View>) -> View {
    let widget = Linear {
        vertical: false,
        gap: gap.max(0.0),
        align,
    };
    View::new(widget, children.into_iter().collect())
}

// -------------------------------------------------------------------- structure that changes

struct Dynamic {
    build: Box<dyn Fn() -> View>,
    /// Goes stale with what `build` read, unlike the element's own, which also follows its size.
    reads: Tracker,
    stale: Signal<u64>,
    built: Option<u64>,
}

impl Widget for Dynamic {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        let round = self.stale.get();
        if self.built != Some(round) && (self.built.is_none() || self.reads.changed()) {
            let view = RefCell::new(Some(self.reads.observe(|| (self.build)())));
            // Another key: the old element goes away even if the new one looks like it.
            cx.set_children(&[round], |_| view.take().unwrap_or_else(empty));
        }
        self.built = Some(round);
        let size = cx.layout_child(0, constraints);
        cx.place_child(0, Point::ZERO);
        size
    }
}

/// A part of the interface that is built again, from nothing, when what `build` reads changes.
///
/// It is for a page that is chosen or a panel that is there or not. For text or a colour that changes, give the property a
/// function instead.
pub fn dynamic(build: impl Fn() -> View + 'static) -> View {
    let stale = Signal::new(0);
    let reads = Tracker::new({
        let stale = stale.clone();
        move || stale.update(|n| *n += 1)
    });
    let widget = Dynamic {
        build: Box::new(build),
        reads,
        stale,
        built: None,
    };
    View::new(widget, Vec::new())
}

/// Takes no space and shows nothing.
pub fn empty() -> View {
    column([])
}

// -------------------------------------------------------------------- lists

struct List {
    count: Prop<usize>,
    row_height: f32,
    row: Box<dyn Fn(usize) -> View>,
    offset: Signal<f64>,
    view_height: Rc<Cell<f32>>,
}

/// Rows kept beyond each edge, so that a small scroll builds none.
const OVERSCAN: usize = 4;

impl List {
    fn scroll_to(&self, offset: f64) -> bool {
        let content = self.count.get() as f64 * f64::from(self.row_height);
        let end = (content - f64::from(self.view_height.get())).max(0.0);
        let before = self.offset.get();
        let to = if offset.is_finite() { offset } else { before };
        self.offset.set(to.clamp(0.0, end));
        self.offset.get() != before
    }
}

impl Widget for List {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        let count = self.count.get();
        let height = f64::from(self.row_height);
        let content = count as f64 * height;
        // Without a limit of its own, a list would build every row; it shows a screenful instead.
        let limit = if constraints.max.height.is_finite() {
            constraints.max.height
        } else {
            constraints.min.height.max(self.row_height * 32.0)
        };
        let width = if constraints.max.width.is_finite() {
            constraints.max.width
        } else {
            constraints.min.width
        };
        self.view_height.set(limit);
        // Fewer rows than before may leave the list scrolled past its end.
        let offset = self
            .offset
            .get()
            .clamp(0.0, (content - f64::from(limit)).max(0.0));
        let first = ((offset / height) as usize).saturating_sub(OVERSCAN);
        let last = (((offset + f64::from(limit)) / height).ceil() as usize)
            .saturating_add(OVERSCAN)
            .min(count);
        let keys: Vec<u64> = (first..last).map(|i| i as u64).collect();
        cx.set_children(&keys, |key| (self.row)(key as usize));
        let row = Constraints::tight(Size::new(width, self.row_height));
        for (child, key) in keys.iter().enumerate() {
            cx.layout_child(child, row);
            // In f64 until the last step: in f32, row a million would be some pixels off.
            let y = (*key as f64 * height - offset) as f32;
            cx.place_child(child, Point::new(0.0, y));
        }
        Size::new(width, limit)
    }

    fn event(&mut self, _cx: &mut EventCx, event: &Event) -> bool {
        let page = f64::from(self.view_height.get());
        let row = f64::from(self.row_height);
        let at = self.offset.get();
        match event {
            Event::Wheel { delta, .. } => self.scroll_to(at + f64::from(delta.y)),
            Event::Key { key, .. } => match key {
                Key::Up => self.scroll_to(at - row),
                Key::Down => self.scroll_to(at + row),
                Key::PageUp => self.scroll_to(at - page),
                Key::PageDown => self.scroll_to(at + page),
                Key::Home => self.scroll_to(0.0),
                Key::End => self.scroll_to(f64::MAX),
                _ => false,
            },
            _ => false,
        }
    }

    fn semantics(&self) -> Option<Semantics> {
        let mut semantics = Semantics::new(Role::List);
        semantics.position = Some((0, self.count.get()));
        Some(semantics)
    }

    fn clips(&self) -> bool {
        true
    }

    fn focusable(&self) -> bool {
        true
    }
}

/// A scrolling list of `count` rows, all `row_height` high, of which only the ones in view exist.
///
/// `offset` is how far it is scrolled, in pixels; keep a clone to move it. A row is built once while it
/// stays in view, so what changes in it belongs in signals or functions.
pub fn list<M>(
    count: impl IntoProp<usize, M>,
    row_height: f32,
    offset: Signal<f64>,
    row: impl Fn(usize) -> View + 'static,
) -> View {
    let widget = List {
        count: count.into_prop(),
        row_height: if row_height.is_finite() {
            row_height.max(1.0)
        } else {
            1.0
        },
        row: Box::new(row),
        offset,
        view_height: Rc::default(),
    };
    View::new(widget, Vec::new())
}

// -------------------------------------------------------------------- drawing by hand

struct Canvas {
    size: Size,
    draw: Box<dyn Fn(&mut Painter, Size)>,
    label: Rc<str>,
}

impl Widget for Canvas {
    fn layout(&mut self, _cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        // As much as there is, or as much as it asks for where there is no limit.
        let pick = |max: f32, own: f32| if max.is_finite() { max } else { own };
        Size::new(
            pick(constraints.max.width, self.size.width),
            pick(constraints.max.height, self.size.height),
        )
    }

    fn paint(&self, painter: &mut Painter, size: Size) {
        (self.draw)(painter, size);
    }

    fn semantics(&self) -> Option<Semantics> {
        Some(Semantics::new(Role::Canvas).label(&*self.label))
    }

    fn clips(&self) -> bool {
        true
    }
}

/// A surface drawn directly, as in an immediate-mode interface: for editors, plots and viewers. `draw`
/// runs again when a signal it reads changes. `label` says what it shows to those who cannot see it.
pub fn canvas(label: &str, size: Size, draw: impl Fn(&mut Painter, Size) + 'static) -> View {
    let widget = Canvas {
        size,
        draw: Box::new(draw),
        label: label.into(),
    };
    View::new(widget, Vec::new())
}

// -------------------------------------------------------------------- behaviour without a look

/// The state of something that can be pressed, for whoever draws it.
#[derive(Clone)]
pub struct PressState {
    pub hovered: Signal<bool>,
    pub pressed: Signal<bool>,
    pub focused: Signal<bool>,
}

struct Pressable {
    state: PressState,
    /// Down inside the element, and not taken away since.
    armed: bool,
    label: Prop<Rc<str>>,
    checked: Option<Signal<bool>>,
    on_press: Box<dyn Fn()>,
}

impl Widget for Pressable {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        let size = cx.layout_child(0, constraints);
        cx.place_child(0, Point::ZERO);
        size
    }

    fn event(&mut self, cx: &mut EventCx, event: &Event) -> bool {
        let inside = |p: Point| Rect::from_size(Point::ZERO, cx.size()).contains(p);
        match event {
            Event::PointerDown {
                button: Button::Primary,
                ..
            } => {
                self.armed = true;
                self.state.pressed.set(true);
                cx.capture_pointer();
                true
            }
            Event::PointerMove(pointer) if self.armed => {
                self.state.pressed.set(inside(pointer.position));
                true
            }
            Event::PointerUp {
                pointer,
                button: Button::Primary,
            } if self.armed => {
                self.armed = false;
                self.state.pressed.set(false);
                if inside(pointer.position) {
                    (self.on_press)();
                }
                true
            }
            Event::PointerCancel => {
                self.armed = false;
                self.state.pressed.set(false);
                true
            }
            Event::PointerEnter => {
                self.state.hovered.set(true);
                true
            }
            Event::PointerLeave => {
                self.state.hovered.set(false);
                true
            }
            Event::Focus(focused) => {
                self.state.focused.set(*focused);
                true
            }
            Event::Key {
                key: Key::Enter | Key::Space,
                ..
            } => {
                (self.on_press)();
                true
            }
            _ => false,
        }
    }

    fn semantics(&self) -> Option<Semantics> {
        let role = if self.checked.is_some() {
            Role::CheckBox
        } else {
            Role::Button
        };
        let mut semantics = Semantics::new(role).label(&*self.label.get());
        semantics.checked = self.checked.as_ref().map(Signal::get);
        Some(semantics)
    }

    fn focusable(&self) -> bool {
        true
    }
}

fn press<M>(
    label: impl IntoProp<Rc<str>, M>,
    checked: Option<Signal<bool>>,
    on_press: impl Fn() + 'static,
    look: impl FnOnce(PressState) -> View,
) -> View {
    let state = PressState {
        hovered: Signal::new(false),
        pressed: Signal::new(false),
        focused: Signal::new(false),
    };
    let child = look(state.clone());
    let widget = Pressable {
        state,
        armed: false,
        label: label.into_prop(),
        checked,
        on_press: Box::new(on_press),
    };
    View::new(widget, vec![child])
}

/// A button: pressed with a pointer, Enter or Space; released outside, it does nothing. `look` draws it
/// from its state. `label` is its name for those who cannot see it.
pub fn button<M>(
    label: impl IntoProp<Rc<str>, M>,
    on_press: impl Fn() + 'static,
    look: impl FnOnce(PressState) -> View,
) -> View {
    press(label, None, on_press, look)
}

/// A check box or a switch over `checked`, drawn by `look`.
pub fn toggle<M>(
    label: impl IntoProp<Rc<str>, M>,
    checked: Signal<bool>,
    look: impl FnOnce(PressState, Signal<bool>) -> View,
) -> View {
    let flip = {
        let checked = checked.clone();
        move || checked.set(!checked.get())
    };
    let shown = checked.clone();
    press(label, Some(checked), flip, |state| look(state, shown))
}
