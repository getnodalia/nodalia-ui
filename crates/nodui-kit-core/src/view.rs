//! Building blocks: functions that describe elements.
//!
//! A property takes a value, a signal, a memo or a function. With anything but a value, the element
//! follows it on its own.
//!
//! None of these has a look of its own. [`button`] and [`toggle`] know how a button and a check box
//! behave, and a function given to them draws every state, so a theme never repeats the behaviour.

use alloc::format;
use alloc::rc::Rc;
use core::cell::{Cell, RefCell};

use crate::access::{Role, Semantics, TreeAction};
use crate::event::{Button, Cursor, Event, Key, WheelSource};
use crate::geometry::{Constraints, Point, Rect, Size};
use crate::motion::{self, Fade, Give, Moving};
use crate::overlay::{Overlay, OverlayKind, Placement};
use crate::reactive::{Memo, Signal, Tracker};
pub use crate::rows::RowHeights;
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

    /// Take a share of the free space in a [`row`] or [`column()`], in proportion to `share`.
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
            // A line is drawn half to each side of its rectangle: pulled in, the border stays inside.
            let half = if style.stroke.color.a > 0 {
                style.stroke.width.max(0.0) / 2.0
            } else {
                0.0
            };
            painter.push(Command::Rect {
                rect: Rect::from_size(Point::ZERO, size).expand(-half),
                radius: (style.radius - half).max(0.0),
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

struct Stack {
    align: Align,
}

impl Widget for Stack {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        let stretch = self.align == Align::Stretch;
        let inner = Constraints {
            min: Size::ZERO,
            max: constraints.max,
        };
        let limits = if stretch { constraints } else { inner };
        let sizes: Vec<Size> = (0..cx.child_count())
            .map(|i| cx.layout_child(i, limits))
            .collect();
        let size = sizes.iter().fold(constraints.min, |a, b| {
            Size::new(a.width.max(b.width), a.height.max(b.height))
        });
        for (i, child) in sizes.iter().enumerate() {
            let side = match self.align {
                Align::Start | Align::Stretch => 0.0,
                Align::Center => (size.width - child.width) / 2.0,
                Align::End => size.width - child.width,
            };
            cx.place_child(i, Point::new(side, 0.0));
        }
        size
    }
}

/// Children one over the other from the top, each after the first in front of the one before, and
/// aligned across the widest: a scroll bar over a list, a badge over a picture.
pub fn stack(align: Align, children: impl IntoIterator<Item = View>) -> View {
    View::new(Stack { align }, children.into_iter().collect())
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

/// How far something is scrolled, and how far it can be. A list or [`scroll`] keeps the sizes up to
/// date, and [`scroll_bar`] shows them. Clones are the same scroll.
#[derive(Clone)]
pub struct Scroll {
    /// From the start, in pixels.
    pub offset: Signal<f64>,
    /// The size of what is scrolled, and of the part in view.
    pub content: Signal<f64>,
    pub view: Signal<f64>,
    /// How far past its end it is held or on its way back, and negative before its start. The offset stays
    /// inside the limits meanwhile.
    pub stretch: Signal<f64>,
    /// Whether the pointer is over what is scrolled.
    pub hovered: Signal<bool>,
    drive: Rc<Cell<Drive>>,
}

/// What moves a [`Scroll`] when nobody does.
#[derive(Clone, Copy, Default)]
struct Drive {
    speed: f64,
    /// A finger on the screen has it.
    held: bool,
    /// The momentum of the system took it to an end, and the rest of it does not count.
    bounced: bool,
    give: Option<Give>,
}

impl Default for Scroll {
    fn default() -> Self {
        Signal::new(0.0).into()
    }
}

impl From<Signal<f64>> for Scroll {
    fn from(offset: Signal<f64>) -> Self {
        Self {
            offset,
            content: Signal::new(0.0),
            view: Signal::new(0.0),
            stretch: Signal::new(0.0),
            hovered: Signal::new(false),
            drive: Rc::default(),
        }
    }
}

impl Scroll {
    fn end(&self) -> f64 {
        (self.content.get() - self.view.get()).max(0.0)
    }

    /// Where it is shown: the offset, inside the limits.
    fn at(&self) -> f64 {
        let offset = self.offset.get();
        if offset.is_nan() {
            0.0
        } else {
            offset.clamp(0.0, self.end())
        }
    }

    /// Where its content is, past the ends too.
    pub fn shown(&self) -> f64 {
        let stretch = self.stretch.get();
        self.at() + if stretch.is_finite() { stretch } else { 0.0 }
    }

    /// Go to `offset` or as near as it can, and stay there. Returns whether it moved.
    pub fn scroll_to(&self, offset: f64) -> bool {
        self.drive.take();
        self.stretch.set(0.0);
        self.go(offset)
    }

    fn go(&self, offset: f64) -> bool {
        let before = self.offset.get();
        let to = if offset.is_nan() { before } else { offset };
        if to.is_nan() {
            return false;
        }
        self.offset.set(to.clamp(0.0, self.end()));
        self.offset.get() != before
    }

    /// Move as little as it takes to show from `top` to `bottom`, measured in the part in view.
    fn reveal(&self, top: f32, bottom: f32) -> bool {
        let at = self.at();
        let (top, bottom) = (f64::from(top), f64::from(bottom));
        let below = bottom - self.view.get();
        if top < 0.0 {
            self.scroll_to(at + top)
        } else if below > 0.0 {
            // Of something taller than the view, the start is what matters.
            self.scroll_to(at + below.min(top))
        } else {
            false
        }
    }

    /// Fingers, on the screen or on a trackpad, and the momentum they leave.
    fn pull(&self, cx: &mut EventCx, delta: f64, source: WheelSource, over: bool) -> bool {
        let mut drive = self.drive.get();
        let momentum = source == WheelSource::Momentum;
        if momentum && drive.bounced {
            return true;
        }
        if delta == 0.0 || !delta.is_finite() {
            return false;
        }
        let (at, end, view) = (self.at(), self.end(), self.view.get());
        let give = if source == WheelSource::Touch {
            motion::FINGER
        } else {
            motion::TRACKPAD
        };
        let stretch = self.stretch.get();
        let moves = stretch != 0.0 || (at + delta).clamp(0.0, end) != at;
        // Where all is in view there is nothing to give way.
        if !(moves || over && cx.bounces() && end > 0.0) {
            return false;
        }
        drive = Drive {
            held: source == WheelSource::Touch,
            give: Some(give),
            ..Drive::default()
        };
        let back = stretch * delta < 0.0;
        let mut rest = delta;
        if stretch == 0.0 || back && stretch.abs() <= delta.abs() {
            let to = at + stretch + delta;
            let there = to.clamp(0.0, end);
            self.go(there);
            self.stretch.set(0.0);
            rest = to - there;
        } else if back {
            self.stretch.set(stretch + delta);
            rest = 0.0;
        }
        if rest != 0.0 && cx.bounces() {
            if momentum {
                let speed = delta / cx.frame_time();
                drive.speed = give.bounce(self.stretch.get(), speed, view);
                drive.bounced = true;
            } else {
                self.stretch
                    .set(give.pull(self.stretch.get(), rest, view).0);
            }
        }
        self.drive.set(drive);
        if drive.speed != 0.0 || self.stretch.get() != 0.0 {
            cx.request_frame();
        }
        true
    }

    /// Let `time` pass.
    fn step(&self, cx: &mut EventCx, time: f64) {
        let mut drive = self.drive.get();
        let mut moving = Moving {
            at: self.at(),
            stretch: self.stretch.get(),
            speed: drive.speed,
        };
        if drive.held || moving.is_still() {
            return;
        }
        if !(cx.has_fingers() && moving.stretch != 0.0) {
            let give = drive.give.filter(|_| cx.bounces());
            moving.step(time, self.end(), self.view.get(), give);
            self.go(moving.at);
            self.stretch.set(moving.stretch);
            drive.speed = moving.speed;
            self.drive.set(drive);
        }
        if !moving.is_still() {
            cx.request_frame();
        }
    }

    fn step_item(&self, sizes: &RowHeights, forward: bool) -> bool {
        let offset = self.at();
        let index = sizes.row_at(offset);
        let target = if forward {
            sizes.top(index.saturating_add(1))
        } else if sizes.top(index) < offset {
            sizes.top(index)
        } else {
            sizes.top(index.saturating_sub(1))
        };
        self.scroll_to(target)
    }

    /// The wheel, the fingers and the keys, for an element that scrolls something of its own and keeps
    /// [`Self::content`] and [`Self::view`]. `line` is what an arrow moves. Returns whether it was used.
    pub fn event(&self, cx: &mut EventCx, event: &Event, line: f64) -> bool {
        self.axis_event(cx, event, line, false)
    }

    /// The same for one that goes from side to side. The keys are for the one that goes up and down.
    pub fn event_across(&self, cx: &mut EventCx, event: &Event) -> bool {
        !matches!(event, Event::Key { .. }) && self.axis_event(cx, event, 0.0, true)
    }

    fn axis_event(&self, cx: &mut EventCx, event: &Event, line: f64, horizontal: bool) -> bool {
        let (at, page) = (self.at(), self.view.get());
        let along = |point: Point| if horizontal { point.x } else { point.y };
        match event {
            Event::Wheel { delta, source, .. } => match source {
                // Its end is only the end for a wheel, and what is beyond may scroll.
                WheelSource::Wheel => self.scroll_to(at + f64::from(along(*delta))),
                source => self.pull(cx, f64::from(along(*delta)), *source, false),
            },
            Event::Overscroll { delta, source } => {
                self.pull(cx, f64::from(along(*delta)), *source, true)
            }
            Event::Catch => {
                let mut drive = self.drive.get();
                let moving = drive.speed != 0.0 || self.stretch.get() != 0.0;
                if moving {
                    (drive.speed, drive.held) = (0.0, true);
                    self.drive.set(drive);
                }
                moving
            }
            Event::Fling(speed) => {
                let mut drive = self.drive.get();
                drive.held = false;
                // From past an end it only comes back.
                if self.stretch.get() == 0.0 && along(*speed).is_finite() && cx.frame_time() > 0.0 {
                    drive.speed = f64::from(along(*speed));
                }
                self.drive.set(drive);
                cx.request_frame();
                true
            }
            Event::Frame(time) => {
                self.step(cx, *time);
                true
            }
            // Those outside are told as well.
            Event::PointerEnter => {
                self.hovered.set(true);
                false
            }
            Event::PointerLeave => {
                self.hovered.set(false);
                false
            }
            Event::Reveal(place) => self.reveal(along(place.min), along(place.max)),
            Event::Key { key, .. } => match key {
                Key::Up => self.scroll_to(at - line),
                Key::Down => self.scroll_to(at + line),
                Key::PageUp => self.scroll_to(at - page),
                Key::PageDown => self.scroll_to(at + page),
                Key::Home => self.scroll_to(0.0),
                Key::End => self.scroll_to(f64::MAX),
                _ => false,
            },
            _ => false,
        }
    }
}

mod grid;
pub use grid::{CellRange, Grid, GridSelection, MAX_FROZEN, grid, grid_with_headers};

mod measure;
pub use measure::measured_list;

mod image;
pub use image::image;

mod item;
pub use item::{ItemAction, ItemState, item};

mod outline;
pub use outline::{Outline, OutlineRow};

mod tiles;
pub use tiles::{Tiles, proportion, tiles};

mod slider;
pub use slider::{Slider, SliderStyle, slider};

mod number;
pub use number::{NumberField, Writing, number_field};

mod pad;
pub use pad::{Pad, PadStyle};

mod split;
pub use split::{SplitStyle, split};

enum Rows {
    Outline(Box<outline::Input>),
    Fixed {
        count: Prop<usize>,
        height: f32,
        gap: f32,
    },
    Measured(RowHeights, Measurement),
}

enum Measurement {
    Explicit,
    Natural { width: Option<f32> },
}

struct List {
    rows: Rows,
    row: Box<dyn Fn(usize) -> View>,
    scroll: Scroll,
}

impl Rows {
    fn count(&self) -> usize {
        match self {
            Self::Outline(input) => input.model.visible_count(),
            Self::Fixed { count, .. } => count.get(),
            Self::Measured(rows, _) => rows.len(),
        }
    }

    fn pitch(&self) -> f64 {
        match self {
            Self::Outline(input) => f64::from(input.height()),
            Self::Fixed { height, gap, .. } => f64::from(*height) + f64::from(*gap),
            Self::Measured(rows, _) => f64::from(rows.estimate()),
        }
    }

    fn content(&self, count: usize) -> f64 {
        match self {
            Self::Outline(_) => count as f64 * self.pitch(),
            Self::Fixed { gap, .. } => (count as f64 * self.pitch() - f64::from(*gap)).max(0.0),
            Self::Measured(rows, _) => rows.total(),
        }
    }
}

/// Rows kept beyond each edge, so that a small scroll builds none.
const OVERSCAN: usize = 4;

/// No screen shows more rows than this. A height that is not one of a screen would build them all.
const MOST_ROWS: usize = 1_000;

impl Widget for List {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        let count = self.rows.count();
        let pitch = self.rows.pitch();
        // Without a limit of its own, a list would build every row; it shows a screenful instead.
        let limit = if constraints.max.height.is_finite() {
            constraints.max.height
        } else {
            constraints.min.height.max(pitch as f32 * 32.0)
        };
        let width = if constraints.max.width.is_finite() {
            constraints.max.width
        } else {
            constraints.min.width
        };
        if let Rows::Measured(rows, Measurement::Natural { width: previous }) = &mut self.rows {
            let size = Size::new(width, limit);
            measure::layout(cx, size, rows, previous, &self.scroll, &*self.row);
            return size;
        }
        self.scroll.view.set(f64::from(limit));
        self.scroll.content.set(self.rows.content(count));
        // Fewer rows than before may leave the list scrolled past its end.
        let (offset, shown) = (self.scroll.at(), self.scroll.shown());
        let end = offset + f64::from(limit);
        let (start, stop) = match &self.rows {
            Rows::Fixed { .. } | Rows::Outline(_) => {
                ((offset / pitch) as usize, (end / pitch).ceil() as usize)
            }
            Rows::Measured(rows, _) => {
                let stop = rows.row_at(end);
                (
                    rows.row_at(offset),
                    stop.saturating_add(usize::from(rows.top(stop) < end)),
                )
            }
        };
        let first = start.saturating_sub(OVERSCAN);
        let last = stop
            .saturating_add(OVERSCAN)
            .min(first.saturating_add(MOST_ROWS))
            .min(count);
        let keys: Vec<u64> = match &self.rows {
            Rows::Outline(input) => input.keys(first..last),
            _ => (first..last).map(|i| i as u64).collect(),
        };
        cx.set_children(&keys, |key| (self.row)(key as usize));
        for (child, key) in keys.iter().enumerate() {
            let (top, height) = match &self.rows {
                Rows::Outline(input) => ((first + child) as f64 * pitch, input.height()),
                Rows::Fixed { height, .. } => (*key as f64 * pitch, *height),
                Rows::Measured(rows, _) => rows.geometry(*key as usize),
            };
            cx.layout_child(child, Constraints::tight(Size::new(width, height)));
            // Keep the subtraction in f64 even when the row is millions of pixels down.
            cx.place_child(child, Point::new(0.0, (top - shown) as f32));
        }
        Size::new(width, limit)
    }

    fn event(&mut self, cx: &mut EventCx, event: &Event) -> bool {
        if let Rows::Outline(input) = &mut self.rows {
            let used = input.event(cx, event);
            if used || matches!(event, Event::Key { .. }) {
                return used;
            }
        }
        // The count may be another since the last layout.
        self.scroll
            .content
            .set(self.rows.content(self.rows.count()));
        if let (
            Rows::Measured(rows, _),
            Event::Key {
                key: Key::Up | Key::Down,
                ..
            },
        ) = (&self.rows, event)
        {
            return self
                .scroll
                .step_item(rows, matches!(event, Event::Key { key: Key::Down, .. }));
        }
        self.scroll.event(cx, event, self.rows.pitch())
    }

    fn semantics(&self) -> Option<Semantics> {
        if let Rows::Outline(input) = &self.rows {
            return Some(input.semantics());
        }
        let mut semantics = Semantics::new(Role::List);
        semantics.position = Some((0, self.rows.count()));
        Some(semantics)
    }

    fn tree_item(&self, key: u64) -> Option<Semantics> {
        let Rows::Outline(input) = &self.rows else {
            return None;
        };
        input.item(usize::try_from(key).ok()?)
    }

    fn tree_action(&self, key: u64, action: TreeAction) -> bool {
        let Rows::Outline(input) = &self.rows else {
            return false;
        };
        usize::try_from(key).is_ok_and(|index| input.act(index, action))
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
/// `scroll` is a [`Scroll`], or a signal with how far it is scrolled, in pixels; keep a clone to move it. A
/// row is built once while it
/// stays in view, so what changes in it belongs in signals or functions.
pub fn list<M>(
    count: impl IntoProp<usize, M>,
    row_height: f32,
    scroll: impl Into<Scroll>,
    row: impl Fn(usize) -> View + 'static,
) -> View {
    list_with(0.0, count, row_height, scroll, row)
}

/// A [`list`] with `gap` between its rows.
pub fn list_with<M>(
    gap: f32,
    count: impl IntoProp<usize, M>,
    row_height: f32,
    scroll: impl Into<Scroll>,
    row: impl Fn(usize) -> View + 'static,
) -> View {
    let usable = |length: f32, least: f32| {
        if length.is_finite() {
            length.max(least)
        } else {
            least
        }
    };
    let widget = List {
        rows: Rows::Fixed {
            count: count.into_prop(),
            height: usable(row_height, 1.0),
            gap: usable(gap, 0.0),
        },
        row: Box::new(row),
        scroll: scroll.into(),
    };
    View::new(widget, Vec::new())
}

/// A virtual list with explicit, independently adjustable [`RowHeights`].
///
/// Only the visible range and a small margin have elements. Keep a clone of
/// `heights` and call [`RowHeights::set`] as measurements become available.
pub fn variable_list(
    heights: RowHeights,
    scroll: impl Into<Scroll>,
    row: impl Fn(usize) -> View + 'static,
) -> View {
    View::new(
        List {
            rows: Rows::Measured(heights, Measurement::Explicit),
            row: Box::new(row),
            scroll: scroll.into(),
        },
        Vec::new(),
    )
}

// -------------------------------------------------------------------- scrolling

struct ScrollArea {
    scroll: Scroll,
}

/// What an arrow key moves where there are no rows.
const LINE: f64 = 40.0;

impl Widget for ScrollArea {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        let inner = Constraints {
            min: Size::new(constraints.min.width, 0.0),
            max: Size::new(constraints.max.width, f32::INFINITY),
        };
        let content = cx.layout_child(0, inner);
        let size = constraints.constrain(content);
        self.scroll.view.set(f64::from(size.height));
        self.scroll.content.set(f64::from(content.height));
        cx.place_child(0, Point::new(0.0, -self.scroll.shown() as f32));
        size
    }

    fn event(&mut self, cx: &mut EventCx, event: &Event) -> bool {
        self.scroll.event(cx, event, LINE)
    }

    fn clips(&self) -> bool {
        true
    }
}

/// `child` at its own height in the height there is, scrolled with the wheel, and with the keys while
/// something in it has the keyboard. For many rows alike, [`list`] costs less.
pub fn scroll(scroll: impl Into<Scroll>, child: View) -> View {
    let widget = ScrollArea {
        scroll: scroll.into(),
    };
    View::new(widget, vec![child])
}

/// The look of a [`scroll_bar`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollBarStyle {
    /// While the pointer is over it or drags it. It always answers in all of it.
    pub width: f32,
    /// The rest of the time.
    pub resting: f32,
    /// Between the bar and the edge it is at, in addition to its width.
    pub margin: f32,
    pub track: Color,
    /// The rest of the time.
    pub thumb: Color,
    /// While the pointer is over what it scrolls.
    pub near: Color,
    /// While the pointer is over it or drags it.
    pub active: Color,
    pub radius: f32,
    /// However long the content is, the thumb is no shorter than this.
    pub shortest: f32,
    /// How long its width and its colour take to change, in seconds.
    pub time: f32,
}

struct ScrollBar {
    scroll: Scroll,
    /// It goes from side to side, at the bottom.
    across: bool,
    style: Prop<ScrollBarStyle>,
    /// While it is dragged, how far from the start of the thumb it was taken.
    grabbed: Option<f32>,
    /// The wheel was over it, and what that started comes here.
    pulled: bool,
    active: Signal<bool>,
    /// On their way to what `active` and the hovered of the scroll say.
    open: Fade,
    near: Fade,
}

impl ScrollBar {
    /// How long a bar of `size` is, and how thick, or the other way round.
    fn along(&self, size: Size) -> Size {
        if self.across {
            Size::new(size.height, size.width)
        } else {
            size
        }
    }

    /// The same for a part of it.
    fn part(&self, left: f32, top: f32, right: f32, bottom: f32) -> Rect {
        if self.across {
            Rect::new(top, left, bottom, right)
        } else {
            Rect::new(left, top, right, bottom)
        }
    }

    /// The start and the length of the thumb on a bar this long, when there is something to scroll.
    fn thumb(&self, long: f32) -> Option<(f32, f32)> {
        let (content, end) = (self.scroll.content.get(), self.scroll.end());
        if end <= 0.0 || long <= 0.0 {
            return None;
        }
        let share = (self.scroll.view.get() / content) as f32;
        let shortest = self.style.get().shortest;
        let length = (long * share).max(shortest).min(long);
        let start = (self.scroll.at() / end) as f32 * (long - length);
        Some((start, length))
    }
}

impl Widget for ScrollBar {
    fn layout(&mut self, _cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        let (least, most) = (self.along(constraints.min), self.along(constraints.max));
        let long = if most.height.is_finite() {
            most.height
        } else {
            least.height
        };
        let style = self.style.get();
        self.along(Size::new(style.width + style.margin, long))
    }

    fn paint(&self, painter: &mut Painter, size: Size) {
        let size = self.along(size);
        if let Some((start, length)) = self.thumb(size.height) {
            let style = self.style.get();
            let (active, hovered) = (self.active.get(), self.scroll.hovered.get());
            let (mut open, mut near) = (self.open, self.near);
            let there = open.is_at(active) && near.is_at(hovered);
            if !there && !painter.request_frame() {
                open.finish(active);
                near.finish(hovered);
            }
            let (open, near) = (open.shown(), near.shown());
            let width = style.resting + (style.width - style.resting) * open;
            let color = style.thumb.mix(style.near, near).mix(style.active, open);
            let right = size.width - style.margin;
            let left = right - width;
            let track = self.part(left, 0.0, right, size.height);
            painter.fill(track, style.radius, style.track);
            let thumb = self.part(left, start, right, start + length);
            painter.fill(thumb, style.radius, color);
        }
    }

    fn event(&mut self, cx: &mut EventCx, event: &Event) -> bool {
        if let Event::Frame(time) = event {
            let (time, whole) = (*time as f32, self.style.get().time);
            self.open.step(self.active.get(), time, whole);
            self.near.step(self.scroll.hovered.get(), time, whole);
            if self.pulled {
                self.scroll.step(cx, f64::from(time));
            }
            cx.request_paint();
            return true;
        }
        let long = self.along(cx.size()).height;
        let Some((start, length)) = self.thumb(long) else {
            self.grabbed = None;
            return false;
        };
        // It is beside what it scrolls, or over it.
        self.pulled = matches!(
            event,
            Event::Wheel { .. } | Event::Overscroll { .. } | Event::Catch | Event::Fling(_)
        );
        if self.pulled {
            return self.scroll.axis_event(cx, event, LINE, self.across);
        }
        let across = self.across;
        let along = |point: Point| if across { point.x } else { point.y };
        match event {
            Event::PointerDown {
                pointer,
                button: Button::Primary,
            } => {
                let y = along(pointer.position);
                let page = self.scroll.view.get();
                if y < start {
                    self.scroll.scroll_to(self.scroll.at() - page);
                } else if y > start + length {
                    self.scroll.scroll_to(self.scroll.at() + page);
                } else {
                    self.grabbed = Some(y - start);
                    cx.capture_pointer();
                    self.active.set(true);
                }
                true
            }
            Event::PointerMove(pointer) => {
                if let Some(grabbed) = self.grabbed {
                    let room = f64::from(long - length);
                    if room > 0.0 {
                        let to = f64::from(along(pointer.position) - grabbed) / room;
                        self.scroll.scroll_to(to * self.scroll.end());
                    }
                }
                self.grabbed.is_some()
            }
            Event::PointerUp { .. } | Event::PointerCancel => self.grabbed.take().is_some(),
            Event::PointerEnter => {
                self.active.set(true);
                true
            }
            Event::PointerLeave => {
                self.active.set(self.grabbed.is_some());
                true
            }
            _ => false,
        }
    }
}

/// A vertical scroll bar for what follows `scroll`, as high as it can be. It is dragged, and a press beside the
/// thumb moves a page. When everything is in view it is there and shows nothing.
///
/// Screen readers do not see it: what is scrolled has the keys.
pub fn scroll_bar<M>(scroll: Scroll, style: impl IntoProp<ScrollBarStyle, M>) -> View {
    bar_of(scroll, style.into_prop(), false)
}

/// The same for what goes from side to side: as wide as it can be, and for the bottom.
pub fn scroll_bar_across<M>(scroll: Scroll, style: impl IntoProp<ScrollBarStyle, M>) -> View {
    bar_of(scroll, style.into_prop(), true)
}

fn bar_of(scroll: Scroll, style: Prop<ScrollBarStyle>, across: bool) -> View {
    let widget = ScrollBar {
        scroll,
        across,
        style,
        grabbed: None,
        pulled: false,
        active: Signal::new(false),
        open: Fade::default(),
        near: Fade::default(),
    };
    View::new(widget, Vec::new())
}

// -------------------------------------------------------------------- overlays

struct Popup {
    open: Signal<bool>,
    overlay: Overlay,
    label: Rc<str>,
    content: Rc<dyn Fn() -> View>,
    /// It was opened from an entry of a menu, and closes as [`submenu`] says.
    branch: bool,
}

impl Widget for Popup {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        // The anchor came with the view, and has the key every view has at first.
        let keys: &[u64] = if self.open.get() { &[0, 1] } else { &[0] };
        cx.set_children(keys, |_| {
            let layer = Layer {
                open: self.open.clone(),
                overlay: self.overlay,
                label: Rc::clone(&self.label),
                branch: self.branch,
            };
            View::new(layer, vec![(self.content)()])
        });
        let size = cx.layout_child(0, constraints);
        cx.place_child(0, Point::ZERO);
        cx.layout_child(1, constraints);
        cx.place_child(1, Point::ZERO);
        size
    }
}

struct Layer {
    open: Signal<bool>,
    overlay: Overlay,
    label: Rc<str>,
    branch: bool,
}

impl Widget for Layer {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        let size = cx.layout_child(0, constraints);
        cx.place_child(0, Point::ZERO);
        size
    }

    fn event(&mut self, _cx: &mut EventCx, event: &Event) -> bool {
        let back = self.branch && matches!(event, Event::Key { key: Key::Left, .. });
        if back || *event == Event::Dismiss {
            self.open.set(false);
            return true;
        }
        false
    }

    fn leaves_with_pointer(&self) -> bool {
        self.branch
    }

    fn semantics(&self) -> Option<Semantics> {
        let role = match self.overlay.kind {
            OverlayKind::Hint => Role::Group,
            OverlayKind::Menu => Role::Menu,
            OverlayKind::Modal => Role::Dialog,
        };
        Some(Semantics::new(role).label(&*self.label))
    }

    fn overlay(&self) -> Option<Overlay> {
        Some(self.overlay)
    }
}

/// `anchor`, and what `content` builds on top of everything while `open` is true.
///
/// A menu or a dialog takes the keyboard when it opens and gives it back when it closes. Escape closes it,
/// and so does a press outside a menu, by setting `open` to false. `label` names it for those who cannot
/// see it. It is built each time it opens.
pub fn popup(
    label: &str,
    open: Signal<bool>,
    kind: OverlayKind,
    placement: Placement,
    anchor: View,
    content: impl Fn() -> View + 'static,
) -> View {
    let widget = Popup {
        open,
        overlay: Overlay { placement, kind },
        label: label.into(),
        content: Rc::new(content),
        branch: false,
    };
    View::new(widget, vec![anchor.key(0)])
}

// -------------------------------------------------------------------- submenus

struct Branch {
    open: Signal<bool>,
}

impl Widget for Branch {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        let size = cx.layout_child(0, constraints);
        cx.place_child(0, Point::ZERO);
        size
    }

    fn event(&mut self, cx: &mut EventCx, event: &Event) -> bool {
        match event {
            Event::PointerEnter
            | Event::Key {
                key: Key::Right, ..
            } => {
                self.open.set(true);
                cx.request_layout();
                true
            }
            _ => false,
        }
    }
}

/// An entry of a menu that opens another beside it, under the pointer, when pressed or with the right
/// arrow.
///
/// It closes with the left arrow, with Escape, with a press outside, and when the pointer goes to another
/// entry of the menu it came from. `look` draws the entry and `content` builds what is in the other menu.
/// `label` names both for those who cannot see them.
pub fn submenu(
    label: &str,
    look: impl FnOnce(PressState) -> View,
    content: impl Fn() -> View + 'static,
) -> View {
    let open = Signal::new(false);
    let show = open.clone();
    let entry = menu_item(label, move || show.set(true), look);
    let widget = Popup {
        open: open.clone(),
        overlay: Overlay {
            placement: Placement::Right,
            kind: OverlayKind::Menu,
        },
        label: label.into(),
        content: Rc::new(content),
        branch: true,
    };
    let menu = View::new(widget, vec![entry.key(0)]);
    View::new(Branch { open }, vec![menu.key(0)])
}

// -------------------------------------------------------------------- dropdowns

/// A button that shows one of `options`, the one `chosen` says, and opens a menu of all of them to take
/// another.
///
/// `field` draws the button from its state, and `item` each entry from its text and state. `label` says what
/// is chosen here, for those who cannot see it. Choosing closes the menu.
pub fn dropdown(
    label: &str,
    options: Vec<Rc<str>>,
    chosen: Signal<usize>,
    field: impl FnOnce(PressState) -> View,
    item: impl Fn(Rc<str>, PressState) -> View + 'static,
) -> View {
    let open = Signal::new(false);
    let options: Rc<[Rc<str>]> = options.into();
    let name = {
        let (label, options, chosen) =
            (Rc::<str>::from(label), Rc::clone(&options), chosen.clone());
        move || -> Rc<str> {
            match options.get(chosen.get()) {
                Some(option) => format!("{label}: {option}").into(),
                None => Rc::clone(&label),
            }
        }
    };
    let show = open.clone();
    let anchor = button(name, move || show.set(!show.get()), field);
    let item = Rc::new(item);
    let close = open.clone();
    popup(
        label,
        open,
        OverlayKind::Menu,
        Placement::Below,
        anchor,
        move || {
            column((0..options.len()).filter_map(|index| {
                let option = Rc::clone(options.get(index)?);
                let (chosen, close, item) = (chosen.clone(), close.clone(), Rc::clone(&item));
                let text = Rc::clone(&option);
                Some(menu_item(
                    option,
                    move || {
                        chosen.set(index);
                        close.set(false);
                    },
                    move |state| item(text, state),
                ))
            }))
        },
    )
}

// -------------------------------------------------------------------- context menus

struct ContextArea {
    open: Signal<bool>,
    at: Signal<Point>,
}

impl Widget for ContextArea {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        let size = cx.layout_child(0, constraints);
        cx.place_child(0, Point::ZERO);
        cx.layout_child(1, Constraints::tight(Size::ZERO));
        cx.place_child(1, self.at.get());
        size
    }

    fn event(&mut self, cx: &mut EventCx, event: &Event) -> bool {
        match event {
            Event::PointerDown {
                pointer,
                button: Button::Secondary,
            } => {
                self.at.set(pointer.position);
                self.open.set(true);
                cx.request_layout();
                true
            }
            _ => false,
        }
    }
}

/// `child`, over which a secondary press opens a menu where the pointer is.
///
/// The menu is what `content` builds, and it is given what to set to false to close it, as an entry does.
/// Escape and a press outside close it too. `label` names it for those who cannot see it.
pub fn context_menu(
    label: &str,
    child: View,
    content: impl Fn(Signal<bool>) -> View + 'static,
) -> View {
    let open = Signal::new(false);
    let widget = ContextArea {
        open: open.clone(),
        at: Signal::new(Point::ZERO),
    };
    let close = open.clone();
    let menu = popup(
        label,
        open,
        OverlayKind::Menu,
        Placement::Below,
        empty(),
        move || content(close.clone()),
    );
    View::new(widget, vec![child.key(0), menu.key(1)])
}

// -------------------------------------------------------------------- hints

/// Seconds the pointer rests on something before its hint opens.
const HINT_DELAY: f64 = 0.5;

struct Hinted {
    open: Signal<bool>,
}

impl Widget for Hinted {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        let size = cx.layout_child(0, constraints);
        cx.place_child(0, Point::ZERO);
        size
    }

    fn event(&mut self, cx: &mut EventCx, event: &Event) -> bool {
        match event {
            Event::PointerEnter => cx.request_frame_in(HINT_DELAY),
            Event::PointerLeave | Event::Dismiss => {
                cx.forget_frame();
                self.open.set(false);
            }
            Event::Frame(_) => self.open.set(true),
            _ => return false,
        }
        true
    }

    fn dismisses_on_press(&self) -> bool {
        true
    }
}

/// `anchor`, with a hint above it once the pointer has rested on it.
///
/// The hint is what `content` builds. A
/// press or the pointer leaving hides it, and it takes neither the pointer nor the keyboard. `label` names it
/// for those who cannot see it. It needs a host that says what time it is ([`crate::tree::Ui::tick`]).
pub fn hint(label: &str, anchor: View, content: impl Fn() -> View + 'static) -> View {
    let open = Signal::new(false);
    let widget = Hinted { open: open.clone() };
    let child = popup(
        label,
        open,
        OverlayKind::Hint,
        Placement::Above,
        anchor,
        content,
    );
    View::new(widget, vec![child])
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

struct Enabled {
    when: Prop<bool>,
    now: bool,
}

impl Widget for Enabled {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        self.now = self.when.get();
        let size = cx.layout_child(0, constraints);
        cx.place_child(0, Point::ZERO);
        size
    }

    fn enabled(&self) -> bool {
        self.now
    }
}

/// `child`, which can only be used while `when` is true. Otherwise everything in it is shown faded, takes
/// no events and cannot have the keyboard, whatever it is made of.
pub fn enabled<M>(when: impl IntoProp<bool, M>, child: View) -> View {
    let widget = Enabled {
        when: when.into_prop(),
        now: true,
    };
    View::new(widget, vec![child])
}

struct Pointed {
    cursor: Prop<Cursor>,
}

impl Widget for Pointed {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        let size = cx.layout_child(0, constraints);
        cx.place_child(0, Point::ZERO);
        size
    }

    fn cursor(&self) -> Option<Cursor> {
        Some(self.cursor.get())
    }
}

struct KeyboardLeft;

impl Widget for KeyboardLeft {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        let size = cx.layout_child(0, constraints);
        cx.place_child(0, Point::ZERO);
        size
    }

    fn leaves_keyboard(&self) -> bool {
        true
    }
}

/// `child`, where a press does not take the keyboard from where it was, except on a text.
///
/// It is for an app whose own keys must go on working after a button is pressed. The Tab key still reaches
/// everything in it.
pub fn leave_keyboard(child: View) -> View {
    View::new(KeyboardLeft, vec![child])
}

/// `child`, over which the pointer has the shape `cursor` unless something in it says otherwise.
pub fn with_cursor<M>(cursor: impl IntoProp<Cursor, M>, child: View) -> View {
    let widget = Pointed {
        cursor: cursor.into_prop(),
    };
    View::new(widget, vec![child])
}

/// The state of something that can be pressed, for whoever draws it.
#[derive(Clone)]
pub struct PressState {
    pub hovered: Signal<bool>,
    pub pressed: Signal<bool>,
    pub focused: Signal<bool>,
    /// It has the keyboard and should show it: not when the pointer brought the keyboard, or was
    /// used on it since. For a look that leaves no mark behind a click.
    pub marked: Signal<bool>,
}

struct Pressable {
    state: PressState,
    /// Down inside the element, and not taken away since.
    armed: bool,
    label: Prop<Rc<str>>,
    role: Role,
    checked: Option<Box<dyn Fn() -> bool>>,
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
                self.state.marked.set(false);
                cx.capture_press();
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
                // While the pointer holds it, the keyboard is here because of the pointer.
                self.state.marked.set(*focused && !self.armed);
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
        let mut semantics = Semantics::new(self.role).label(&*self.label.get());
        semantics.checked = self.checked.as_ref().map(|checked| checked());
        Some(semantics)
    }

    fn focusable(&self) -> bool {
        true
    }

    fn cursor(&self) -> Option<Cursor> {
        Some(Cursor::Hand)
    }
}

fn press<M>(
    role: Role,
    label: impl IntoProp<Rc<str>, M>,
    checked: Option<Box<dyn Fn() -> bool>>,
    on_press: impl Fn() + 'static,
    look: impl FnOnce(PressState) -> View,
) -> View {
    let state = PressState {
        hovered: Signal::new(false),
        pressed: Signal::new(false),
        focused: Signal::new(false),
        marked: Signal::new(false),
    };
    let child = look(state.clone());
    let widget = Pressable {
        state,
        armed: false,
        label: label.into_prop(),
        role,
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
    press(Role::Button, label, None, on_press, look)
}

/// A [`button`] that shows as on or off, such as a choice of a format. Pressing it does not switch it:
/// `on_press` decides, and `on` says which it is.
pub fn toggle_button<M>(
    label: impl IntoProp<Rc<str>, M>,
    on: Signal<bool>,
    on_press: impl Fn() + 'static,
    look: impl FnOnce(PressState) -> View,
) -> View {
    let read = Box::new(move || on.get());
    press(Role::Button, label, Some(read), on_press, look)
}

/// A [`button`] in a menu. What it does decides whether the menu closes.
pub fn menu_item<M>(
    label: impl IntoProp<Rc<str>, M>,
    on_press: impl Fn() + 'static,
    look: impl FnOnce(PressState) -> View,
) -> View {
    press(Role::MenuItem, label, None, on_press, look)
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
    let read = Box::new(move || checked.get());
    press(Role::CheckBox, label, Some(read), flip, |state| {
        look(state, shown)
    })
}

/// One of several choices that exclude each other: pressing it makes `chosen` its `value`. `look` draws it
/// from its state and from whether it is the chosen one.
pub fn radio<M>(
    label: impl IntoProp<Rc<str>, M>,
    value: usize,
    chosen: Signal<usize>,
    look: impl FnOnce(PressState, Memo<bool>) -> View,
) -> View {
    choice(Role::RadioButton, label, value, chosen, look)
}

/// A [`radio`] that stands for a page or a sheet, in a strip of them.
pub fn tab<M>(
    label: impl IntoProp<Rc<str>, M>,
    value: usize,
    chosen: Signal<usize>,
    look: impl FnOnce(PressState, Memo<bool>) -> View,
) -> View {
    choice(Role::Tab, label, value, chosen, look)
}

fn choice<M>(
    role: Role,
    label: impl IntoProp<Rc<str>, M>,
    value: usize,
    chosen: Signal<usize>,
    look: impl FnOnce(PressState, Memo<bool>) -> View,
) -> View {
    let is = {
        let chosen = chosen.clone();
        Memo::new(move || chosen.get() == value)
    };
    let shown = is.clone();
    let read = Box::new(move || is.get());
    let take = move || chosen.set(value);
    press(role, label, Some(read), take, |state| look(state, shown))
}
