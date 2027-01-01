//! What elements draw: a list of commands, independent of who turns them into pixels.

use alloc::boxed::Box;
use alloc::rc::Rc;

use crate::geometry::{Point, Rect, Size};
use crate::text::{Caret, FixedLayout, TextLayout};

/// An sRGB colour with separate (not premultiplied) opacity.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const TRANSPARENT: Self = Self::rgba(0, 0, 0, 0);
    pub const BLACK: Self = Self::rgb(0, 0, 0);
    pub const WHITE: Self = Self::rgb(255, 255, 255);

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self::rgba(r, g, b, 255)
    }

    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// From this colour at 0 to `other` at 1.
    pub fn mix(self, other: Self, share: f32) -> Self {
        let share = if share.is_nan() {
            0.0
        } else {
            share.clamp(0.0, 1.0)
        };
        let (from, to) = (
            f32::from(self.a) * (1.0 - share),
            f32::from(other.a) * share,
        );
        let a = from + to;
        // Something transparent has no say in the colour.
        let part = |x: u8, y: u8| {
            if a > 0.0 {
                ((f32::from(x) * from + f32::from(y) * to) / a).round() as u8
            } else {
                x
            }
        };
        Self::rgba(
            part(self.r, other.r),
            part(self.g, other.g),
            part(self.b, other.b),
            a.round() as u8,
        )
    }
}

/// How a line is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stroke {
    pub width: f32,
    pub color: Color,
}

/// The face of a text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Family {
    /// The face of the interface.
    #[default]
    Body,
    Monospace,
    /// A face the host knows by this name. One that does not is free to use another.
    Named(&'static str),
}

/// What happens to a text wider than its place.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Wrap {
    /// It goes on in the next line, between words.
    #[default]
    Words,
    /// It is always one line, and what does not fit is replaced by an ellipsis.
    Line,
}

/// How a run of text is set.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStyle {
    pub size: f32,
    pub family: Family,
    pub wrap: Wrap,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self::new(14.0)
    }
}

impl TextStyle {
    pub const fn new(size: f32) -> Self {
        Self {
            size,
            family: Family::Body,
            wrap: Wrap::Words,
        }
    }

    pub const fn family(mut self, family: Family) -> Self {
        self.family = family;
        self
    }

    pub const fn one_line(mut self) -> Self {
        self.wrap = Wrap::Line;
        self
    }
}

/// Where the lines of a paragraph sit against its origin.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Align {
    /// To the right of it.
    #[default]
    Start,
    /// Around it.
    Center,
    /// To the left of it.
    End,
}

/// Which way a text is written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Direction {
    /// As its first strong character says.
    #[default]
    Auto,
    LeftToRight,
    RightToLeft,
}

/// Text to lay out in a face that is only known while the program runs, such as a document's.
#[derive(Clone, Copy, Debug)]
pub struct Paragraph<'a> {
    pub text: &'a str,
    pub size: f32,
    /// The host's name for the face. One it does not have is replaced by another.
    pub face: &'a str,
    /// Infinite for one line for each line of the text.
    pub wrap_width: f32,
    pub align: Align,
    pub direction: Direction,
}

/// Part of a [`Paragraph`] in several faces and colours.
#[derive(Clone, Copy, Debug)]
pub struct Span<'a> {
    pub text: &'a str,
    pub size: f32,
    /// The host's name for the face, as in [`Paragraph::face`].
    pub face: &'a str,
    pub color: Color,
    pub underline: bool,
    pub strike: bool,
}

/// The pixels of a picture: rows from the top, four bytes each, sRGB with separate opacity.
///
/// Two bitmaps are the same picture only when they are the same object.
#[derive(Debug)]
pub struct Bitmap {
    pub width: u32,
    pub height: u32,
    pub pixels: alloc::vec::Vec<u8>,
}

/// By identity: see [`Bitmap`].
impl PartialEq for Bitmap {
    fn eq(&self, other: &Self) -> bool {
        core::ptr::eq(self, other)
    }
}

impl Bitmap {
    /// Whether it has a size and exactly the pixels that the size says.
    pub fn is_whole(&self) -> bool {
        let bytes = (self.width as usize)
            .checked_mul(self.height as usize)
            .and_then(|pixels| pixels.checked_mul(4));
        self.width > 0 && self.height > 0 && bytes == Some(self.pixels.len())
    }
}

/// One thing to draw, in the coordinates of the element that draws it.
#[derive(Clone)]
pub enum Command {
    Rect {
        rect: Rect,
        radius: f32,
        fill: Color,
        stroke: Stroke,
    },
    /// A picture that covers `rect`, cut at its edges to keep the proportions.
    Image {
        rect: Rect,
        bitmap: Rc<Bitmap>,
        radius: f32,
    },
    /// A picture that the host keeps, known by a number of its choosing. The part of it between `from`
    /// A soft shadow under a rounded rectangle: moved by `offset`, grown by `spread`, and fading over
    /// `blur` points at its edge.
    Shadow {
        rect: Rect,
        radius: f32,
        offset: Point,
        blur: f32,
        spread: f32,
        color: Color,
    },
    /// (each side from 0 to 1) fills `rect`, stretched to it.
    Picture {
        rect: Rect,
        picture: u64,
        from: Rect,
    },
    /// Text that is laid out already, its origin at `at`, with every letter in `color` whatever it was laid in.
    Recoloured {
        at: Point,
        layout: Rc<dyn TextLayout>,
        color: Color,
    },
    /// Straight lines through the points.
    Line { points: Rc<[Point]>, stroke: Stroke },
    /// Text laid out from the top left corner of `rect`, wrapped or cut at its width.
    Text {
        rect: Rect,
        text: Rc<str>,
        style: TextStyle,
        color: Color,
    },
    /// Text that is laid out already, from `at`.
    Shaped {
        at: Point,
        layout: Rc<dyn TextLayout>,
        color: Color,
    },
    /// The outline of a circle, centred on its edge.
    Ring {
        center: Point,
        radius: f32,
        stroke: Stroke,
    },
    /// The outline of a rectangle, all of it inside.
    Border {
        rect: Rect,
        radius: f32,
        stroke: Stroke,
    },
    Circle {
        center: Point,
        radius: f32,
        fill: Color,
    },
    /// A convex shape with straight sides, filled.
    Polygon { points: Rc<[Point]>, fill: Color },
    /// Text that is laid out already, its origin at `at` and turned about it by `angle` radians, clockwise.
    Laid {
        at: Point,
        angle: f32,
        layout: Rc<dyn TextLayout>,
        color: Color,
    },
    /// Lines through the points exactly where they are, joined, and filled where they close a convex shape.
    /// Unlike a [`Command::Line`] it is not moved onto whole pixels.
    Path {
        points: Rc<[Point]>,
        closed: bool,
        fill: Color,
        stroke: Stroke,
    },
    /// Triangles of one colour, each three places in `points`, for a shape that is not convex.
    Triangles {
        points: Rc<[Point]>,
        corners: Rc<[[u32; 3]]>,
        fill: Color,
    },
    /// A rectangle filled from `left` at one side to `right` at the other.
    Gradient {
        rect: Rect,
        left: Color,
        right: Color,
    },
    /// A rectangle with corners of `radius`, filled through `colors` from one side to the other, all as far
    /// apart. One colour fills it whole, and none draws nothing.
    Ramp {
        rect: Rect,
        radius: f32,
        colors: Rc<[Color]>,
    },
    /// One line of text in `rect`, then turned by `angle` radians, clockwise, about `rect.min`.
    Turned {
        rect: Rect,
        angle: f32,
        text: Rc<str>,
        style: TextStyle,
        color: Color,
    },
    /// Only what of the command is inside `to`. See [`Painter::clipped`].
    Clipped { to: Rect, command: Box<Self> },
}

impl PartialEq for Command {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Rect {
                    rect,
                    radius,
                    fill,
                    stroke,
                },
                Self::Rect {
                    rect: r,
                    radius: a,
                    fill: f,
                    stroke: s,
                },
            ) => (rect, radius, fill, stroke) == (r, a, f, s),
            (
                Self::Image {
                    rect,
                    bitmap,
                    radius,
                },
                Self::Image {
                    rect: r,
                    bitmap: b,
                    radius: a,
                },
            ) => (rect, radius) == (r, a) && Rc::ptr_eq(bitmap, b),
            (
                Self::Line { points, stroke },
                Self::Line {
                    points: p,
                    stroke: s,
                },
            ) => (points, stroke) == (p, s),
            (
                Self::Text {
                    rect,
                    text,
                    style,
                    color,
                },
                Self::Text {
                    rect: r,
                    text: t,
                    style: s,
                    color: c,
                },
            ) => (rect, text, style, color) == (r, t, s, c),
            (
                Self::Shaped { at, layout, color },
                Self::Shaped {
                    at: a,
                    layout: l,
                    color: c,
                },
            )
            | (
                Self::Recoloured { at, layout, color },
                Self::Recoloured {
                    at: a,
                    layout: l,
                    color: c,
                },
            ) => (at, color) == (a, c) && Rc::ptr_eq(layout, l),
            (
                Self::Laid {
                    at,
                    angle,
                    layout,
                    color,
                },
                Self::Laid {
                    at: a,
                    angle: n,
                    layout: l,
                    color: c,
                },
            ) => (at, angle, color) == (a, n, c) && Rc::ptr_eq(layout, l),
            (
                Self::Picture {
                    rect,
                    picture,
                    from,
                },
                Self::Picture {
                    rect: r,
                    picture: p,
                    from: s,
                },
            ) => (rect, picture, from) == (r, p, s),
            (
                Self::Shadow {
                    rect,
                    radius,
                    offset,
                    blur,
                    spread,
                    color,
                },
                Self::Shadow {
                    rect: r,
                    radius: a,
                    offset: o,
                    blur: b,
                    spread: s,
                    color: c,
                },
            ) => (rect, radius, offset, blur, spread, color) == (r, a, o, b, s, c),
            (
                Self::Path {
                    points,
                    closed,
                    fill,
                    stroke,
                },
                Self::Path {
                    points: p,
                    closed: c,
                    fill: f,
                    stroke: s,
                },
            ) => (points, closed, fill, stroke) == (p, c, f, s),
            (
                Self::Triangles {
                    points,
                    corners,
                    fill,
                },
                Self::Triangles {
                    points: p,
                    corners: c,
                    fill: f,
                },
            ) => (points, corners, fill) == (p, c, f),
            (Self::Clipped { to, command }, Self::Clipped { to: t, command: c }) => {
                (to, command) == (t, c)
            }
            (
                Self::Circle {
                    center,
                    radius,
                    fill,
                },
                Self::Circle {
                    center: c,
                    radius: r,
                    fill: f,
                },
            ) => (center, radius, fill) == (c, r, f),
            (
                Self::Ring {
                    center,
                    radius,
                    stroke,
                },
                Self::Ring {
                    center: c,
                    radius: r,
                    stroke: k,
                },
            ) => (center, radius, stroke) == (c, r, k),
            (
                Self::Border {
                    rect,
                    radius,
                    stroke,
                },
                Self::Border {
                    rect: c,
                    radius: r,
                    stroke: k,
                },
            ) => (rect, radius, stroke) == (c, r, k),
            (Self::Polygon { points, fill }, Self::Polygon { points: p, fill: f }) => {
                (points, fill) == (p, f)
            }
            (
                Self::Gradient { rect, left, right },
                Self::Gradient {
                    rect: r,
                    left: l,
                    right: g,
                },
            ) => (rect, left, right) == (r, l, g),
            (
                Self::Ramp {
                    rect,
                    radius,
                    colors,
                },
                Self::Ramp {
                    rect: r,
                    radius: a,
                    colors: c,
                },
            ) => (rect, radius, colors) == (r, a, c),
            (
                Self::Turned {
                    rect,
                    angle,
                    text,
                    style,
                    color,
                },
                Self::Turned {
                    rect: r,
                    angle: a,
                    text: t,
                    style: s,
                    color: c,
                },
            ) => (rect, angle, text, style, color) == (r, a, t, s, c),
            _ => false,
        }
    }
}

impl core::fmt::Debug for Command {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Rect { rect, fill, .. } => write!(f, "Rect({rect:?}, {fill:?})"),
            Self::Image { rect, bitmap, .. } => {
                write!(f, "Image({rect:?}, {}x{})", bitmap.width, bitmap.height)
            }
            Self::Line { points, stroke } => write!(f, "Line({points:?}, {stroke:?})"),
            Self::Text { rect, text, .. } => write!(f, "Text({rect:?}, {text:?})"),
            Self::Shaped { at, layout, .. } => write!(f, "Shaped({at:?}, {:?})", layout.size()),
            Self::Path { points, closed, .. } => write!(f, "Path({points:?}, {closed})"),
            Self::Triangles { points, .. } => write!(f, "Triangles({points:?})"),
            Self::Laid { at, angle, .. } => write!(f, "Laid({at:?}, {angle})"),
            Self::Picture { rect, picture, .. } => write!(f, "Picture({rect:?}, {picture})"),
            Self::Shadow { rect, blur, .. } => write!(f, "Shadow({rect:?}, {blur})"),
            Self::Recoloured { at, color, .. } => write!(f, "Recoloured({at:?}, {color:?})"),
            Self::Circle {
                center,
                radius,
                fill,
            } => write!(f, "Circle({center:?}, {radius}, {fill:?})"),
            Self::Ring {
                center,
                radius,
                stroke,
            } => write!(f, "Ring({center:?}, {radius}, {stroke:?})"),
            Self::Border {
                rect,
                radius,
                stroke,
            } => write!(f, "Border({rect:?}, {radius}, {stroke:?})"),
            Self::Polygon { points, fill } => write!(f, "Polygon({points:?}, {fill:?})"),
            Self::Gradient { rect, left, right } => {
                write!(f, "Gradient({rect:?}, {left:?}, {right:?})")
            }
            Self::Ramp { rect, colors, .. } => write!(f, "Ramp({rect:?}, {colors:?})"),
            Self::Turned {
                rect, angle, text, ..
            } => write!(f, "Turned({rect:?}, {angle}, {text:?})"),
            Self::Clipped { to, command } => write!(f, "Clipped({to:?}, {command:?})"),
        }
    }
}

impl Command {
    /// A rectangle that holds everything the command draws.
    pub fn bounds(&self) -> Rect {
        match self {
            Self::Shadow {
                rect,
                offset,
                blur,
                spread,
                ..
            } => rect.translate(*offset).expand(spread + blur),
            Self::Image { rect, .. }
            | Self::Picture { rect, .. }
            | Self::Gradient { rect, .. }
            | Self::Ramp { rect, .. }
            | Self::Border { rect, .. } => *rect,
            Self::Recoloured { at, layout, .. } => {
                let b = layout.bounds();
                let (top, bottom) = layout.lines();
                Rect::new(
                    at.x + b.min.x,
                    at.y + b.min.y,
                    at.x + b.max.x,
                    at.y + b.max.y,
                )
                .expand((bottom - top).max(0.0) * 0.25)
            }
            Self::Circle { center, radius, .. } => hull(&[*center]).expand(radius.max(0.0)),
            Self::Ring {
                center,
                radius,
                stroke,
            } => hull(&[*center]).expand(radius.max(0.0) + stroke.width.max(0.0) / 2.0),
            Self::Polygon { points, .. } | Self::Triangles { points, .. } => hull(points),
            Self::Turned {
                rect, angle, style, ..
            } => {
                let (sin, cos) = angle.sin_cos();
                let size = Size::new(rect.max.x - rect.min.x, rect.max.y - rect.min.y);
                let turned = [
                    (0.0, 0.0),
                    (size.width, 0.0),
                    (0.0, size.height),
                    (size.width, size.height),
                ]
                .map(|(x, y)| {
                    Point::new(
                        rect.min.x + x * cos - y * sin,
                        rect.min.y + x * sin + y * cos,
                    )
                });
                hull(&turned).expand(style.size.max(0.0) * 0.25)
            }
            Self::Rect { rect, stroke, .. } => rect.expand(stroke.width.max(0.0) / 2.0),
            // Joins of a thin angle reach further than half the width.
            Self::Line { points, stroke } | Self::Path { points, stroke, .. } => {
                hull(points).expand(stroke.width.max(1.0) * 2.0)
            }
            Self::Text { rect, style, .. } => {
                // Accents and slanted letters reach outside their line box.
                rect.expand(style.size.max(0.0) * 0.25)
            }
            Self::Shaped { at, layout, .. } => {
                let row = layout.caret_rect(Caret::default()).height();
                Rect::from_size(*at, layout.size()).expand(row * 0.25)
            }
            Self::Laid {
                at, angle, layout, ..
            } => {
                let (sin, cos) = angle.sin_cos();
                let b = layout.bounds();
                let corners = [
                    (b.min.x, b.min.y),
                    (b.max.x, b.min.y),
                    (b.min.x, b.max.y),
                    (b.max.x, b.max.y),
                ]
                .map(|(x, y)| Point::new(at.x + x * cos - y * sin, at.y + x * sin + y * cos));
                let (top, bottom) = layout.lines();
                hull(&corners).expand((bottom - top).max(0.0) * 0.25)
            }
            Self::Clipped { to, command } => command.bounds().intersect(to),
        }
    }
}

/// The smallest rectangle that holds all the points.
fn hull(points: &[Point]) -> Rect {
    let mut points = points.iter();
    let Some(first) = points.next() else {
        return Rect::EMPTY;
    };
    points.fold(Rect::from_size(*first, Size::ZERO), |r, p| {
        Rect::new(
            r.min.x.min(p.x),
            r.min.y.min(p.y),
            r.max.x.max(p.x),
            r.max.y.max(p.y),
        )
    })
}

/// The most dashes one line is cut into.
const MOST_DASHES: u16 = 10_000;

/// Collects the commands of one element.
#[derive(Default)]
pub struct Painter {
    pub(crate) commands: Vec<Command>,
    /// Whether the host says what time it is.
    pub(crate) clock: bool,
    pub(crate) frame: bool,
    pub(crate) measurer: Option<Rc<dyn TextMeasurer>>,
}

impl Painter {
    /// A painter that belongs to no element, for a host that lets a program draw over what it borrows.
    pub fn measured_by(measurer: Rc<dyn TextMeasurer>) -> Self {
        Self {
            measurer: Some(measurer),
            ..Self::default()
        }
    }

    /// What has been drawn, in order.
    pub fn into_commands(self) -> Vec<Command> {
        self.commands
    }

    /// Give the element an [`Event::Frame`](crate::event::Event::Frame) before the next frame, for something
    /// that is on its way. Returns whether it will come: without a clock it does not, and what is painted now
    /// has to be the end of the way.
    pub fn request_frame(&mut self) -> bool {
        self.frame = self.clock;
        self.clock
    }

    /// The size of `text` in at most `max_width`, for something drawn around it. Nothing where no element of
    /// an interface is being painted.
    pub fn measure(&self, text: &str, style: TextStyle, max_width: f32) -> Size {
        self.measurer
            .as_ref()
            .map_or(Size::ZERO, |m| m.measure(text, style, max_width))
    }

    /// Lay out `paragraph` with the host's fonts, to draw it with [`Painter::laid`].
    pub fn lay(&self, paragraph: &Paragraph<'_>) -> Rc<dyn TextLayout> {
        self.measurer
            .as_ref()
            .map_or_else(|| FixedMeasurer.lay(paragraph), |m| m.lay(paragraph))
    }

    /// Lay out `spans` with the host's fonts, to draw them with [`Painter::laid`].
    pub fn lay_spans(
        &self,
        spans: &[Span<'_>],
        wrap_width: f32,
        align: Align,
        direction: Direction,
    ) -> Rc<dyn TextLayout> {
        self.measurer.as_ref().map_or_else(
            || FixedMeasurer.lay_spans(spans, wrap_width, align, direction),
            |m| m.lay_spans(spans, wrap_width, align, direction),
        )
    }

    /// Draw `layout` with every letter in `color`, such as for the shadow or outline of text.
    pub fn recoloured(&mut self, at: Point, layout: Rc<dyn TextLayout>, color: Color) {
        self.push(Command::Recoloured { at, layout, color });
    }

    /// Cast the shadow of the rounded rectangle `rect`: see [`Command::Shadow`].
    pub fn shadow(
        &mut self,
        rect: Rect,
        radius: f32,
        offset: Point,
        blur: f32,
        spread: f32,
        color: Color,
    ) {
        self.push(Command::Shadow {
            rect,
            radius,
            offset,
            blur,
            spread,
            color,
        });
    }

    /// Draw the part `from` of the host's picture `picture` over `rect`.
    pub fn picture(&mut self, rect: Rect, picture: u64, from: Rect) {
        self.push(Command::Picture {
            rect,
            picture,
            from,
        });
    }

    pub fn laid(&mut self, at: Point, angle: f32, layout: Rc<dyn TextLayout>, color: Color) {
        self.push(Command::Laid {
            at,
            angle,
            layout,
            color,
        });
    }

    pub fn push(&mut self, command: Command) {
        self.commands.push(command);
    }

    /// Draw with `draw`, keeping only what falls inside `to`. One inside another keeps what is inside both.
    pub fn clipped(&mut self, to: Rect, draw: impl FnOnce(&mut Self)) {
        let first = self.commands.len();
        draw(self);
        let drawn = self.commands.split_off(first);
        self.commands
            .extend(drawn.into_iter().map(|command| match command {
                Command::Clipped { to: inner, command } => Command::Clipped {
                    to: to.intersect(&inner),
                    command,
                },
                command => Command::Clipped {
                    to,
                    command: Box::new(command),
                },
            }));
    }

    pub fn fill(&mut self, rect: Rect, radius: f32, fill: Color) {
        self.push(Command::Rect {
            rect,
            radius,
            fill,
            stroke: Stroke::default(),
        });
    }

    pub fn line(&mut self, points: impl Into<Rc<[Point]>>, stroke: Stroke) {
        self.push(Command::Line {
            points: points.into(),
            stroke,
        });
    }

    /// A line from `from` to `to` drawn as dashes `dash` long with `gap` between them. Where the two do not
    /// make a pattern, the line is whole.
    pub fn dashed_line(&mut self, from: Point, to: Point, stroke: Stroke, dash: f32, gap: f32) {
        let (dx, dy) = (to.x - from.x, to.y - from.y);
        let length = dx.hypot(dy);
        let step = dash + gap;
        if !(length.is_finite() && dash > 0.0 && gap > 0.0 && step.is_finite()) {
            self.line([from, to], stroke);
            return;
        }
        let at = |along: f32| {
            let share = along / length;
            Point::new(from.x + dx * share, from.y + dy * share)
        };
        for i in 0..MOST_DASHES {
            let start = f32::from(i) * step;
            if start >= length {
                break;
            }
            self.line([at(start), at((start + dash).min(length))], stroke);
        }
    }

    /// Dashes along the straight lines through `points`, going on round each corner. The first starts
    /// `offset` from the first point, so that a growing offset makes them march. Where `dash` and `gap` do
    /// not make a pattern, the lines are whole.
    pub fn dashed_path(
        &mut self,
        points: &[Point],
        stroke: Stroke,
        dash: f32,
        gap: f32,
        offset: f32,
    ) {
        let pattern = dash > 0.0 && gap > 0.0 && (dash + gap).is_finite() && offset.is_finite();
        if !pattern {
            self.line(points.to_vec(), stroke);
            return;
        }
        // Where along the current line the next dash starts or ends.
        let mut next = offset;
        let mut inked = false;
        let mut left = MOST_DASHES;
        for pair in points.windows(2) {
            let &[from, to] = pair else { continue };
            let (dx, dy) = (to.x - from.x, to.y - from.y);
            let length = dx.hypot(dy);
            if !length.is_finite() {
                continue;
            }
            let mut start = from;
            while next < length && left > 0 {
                let at = Point::new(from.x + dx * (next / length), from.y + dy * (next / length));
                if inked {
                    self.line([start, at], stroke);
                    next += gap;
                    left -= 1;
                } else {
                    next += dash;
                }
                start = at;
                inked = !inked;
            }
            if inked {
                self.line([start, to], stroke);
            }
            next -= length;
        }
    }

    /// Fill the convex shape with corners at `points`.
    pub fn polygon(&mut self, points: impl Into<Rc<[Point]>>, fill: Color) {
        self.push(Command::Polygon {
            points: points.into(),
            fill,
        });
    }

    pub fn circle(&mut self, center: Point, radius: f32, fill: Color) {
        self.push(Command::Circle {
            center,
            radius,
            fill,
        });
    }

    pub fn ring(&mut self, center: Point, radius: f32, stroke: Stroke) {
        self.push(Command::Ring {
            center,
            radius,
            stroke,
        });
    }

    /// A line round `rect` that does not reach outside it.
    pub fn border(&mut self, rect: Rect, radius: f32, stroke: Stroke) {
        self.push(Command::Border {
            rect,
            radius,
            stroke,
        });
    }

    pub fn path(
        &mut self,
        points: impl Into<Rc<[Point]>>,
        closed: bool,
        fill: Color,
        stroke: Stroke,
    ) {
        self.push(Command::Path {
            points: points.into(),
            closed,
            fill,
            stroke,
        });
    }

    pub fn triangles(
        &mut self,
        points: impl Into<Rc<[Point]>>,
        corners: impl Into<Rc<[[u32; 3]]>>,
        fill: Color,
    ) {
        self.push(Command::Triangles {
            points: points.into(),
            corners: corners.into(),
            fill,
        });
    }

    pub fn gradient(&mut self, rect: Rect, left: Color, right: Color) {
        self.push(Command::Gradient { rect, left, right });
    }

    /// See [`Command::Ramp`].
    pub fn ramp(&mut self, rect: Rect, radius: f32, colors: impl Into<Rc<[Color]>>) {
        self.push(Command::Ramp {
            rect,
            radius,
            colors: colors.into(),
        });
    }

    pub fn turned_text(
        &mut self,
        rect: Rect,
        angle: f32,
        text: impl Into<Rc<str>>,
        style: TextStyle,
        color: Color,
    ) {
        self.push(Command::Turned {
            rect,
            angle,
            text: text.into(),
            style,
            color,
        });
    }

    pub fn text(&mut self, rect: Rect, text: impl Into<Rc<str>>, style: TextStyle, color: Color) {
        let text = text.into();
        if text.is_empty() {
            return;
        }
        self.push(Command::Text {
            rect,
            text,
            style,
            color,
        });
    }
}

/// Measures text. The host supplies it, because the host has the fonts.
pub trait TextMeasurer {
    /// The size of `text` in at most `max_width`, which may be infinite, wrapped or cut as `style` says.
    fn measure(&self, text: &str, style: TextStyle, max_width: f32) -> Size;

    /// Lay out `text` to edit it. With [`Wrap::Line`] all of it is in one row, whatever its width and whatever
    /// ends of line it has.
    fn shape(&self, text: &str, style: TextStyle, max_width: f32) -> Rc<dyn TextLayout>;

    /// Lay out spans as one paragraph, each keeping its colour. A right-to-left one starting at
    /// [`Align::Start`] sits against the right. A host without faces of its own lays the text in the
    /// size of the first span.
    fn lay_spans(
        &self,
        spans: &[Span<'_>],
        wrap_width: f32,
        align: Align,
        direction: Direction,
    ) -> Rc<dyn TextLayout> {
        let text: alloc::string::String = spans.iter().map(|span| span.text).collect();
        self.lay(&Paragraph {
            text: &text,
            size: spans
                .first()
                .map_or_else(|| TextStyle::default().size, |span| span.size),
            face: spans.first().map_or("", |span| span.face),
            wrap_width,
            align,
            direction,
        })
    }

    /// Lay out a paragraph. A host without faces or directions of its own gives it its one face.
    fn lay(&self, paragraph: &Paragraph<'_>) -> Rc<dyn TextLayout> {
        self.shape(
            paragraph.text,
            TextStyle::new(paragraph.size),
            paragraph.wrap_width,
        )
    }
}

/// Every character is half as wide as the text size, and a line is 1.25 times as high.
/// For tests and for hosts without fonts.
#[derive(Clone, Copy, Debug, Default)]
pub struct FixedMeasurer;

impl TextMeasurer for FixedMeasurer {
    fn measure(&self, text: &str, style: TextStyle, max_width: f32) -> Size {
        let advance = style.size * 0.5;
        let per_line = if advance > 0.0 && max_width.is_finite() {
            ((max_width / advance).floor() as usize).max(1)
        } else {
            usize::MAX
        };
        if style.wrap == Wrap::Line {
            let count = text.chars().count().min(per_line);
            return Size::new(count as f32 * advance, style.size * 1.25);
        }
        let (mut widest, mut lines) = (0, 0);
        for line in text.split('\n') {
            let count = line.chars().count();
            widest = widest.max(count.min(per_line));
            lines += count.div_ceil(per_line).max(1);
        }
        Size::new(widest as f32 * advance, lines as f32 * style.size * 1.25)
    }

    fn shape(&self, text: &str, style: TextStyle, max_width: f32) -> Rc<dyn TextLayout> {
        Rc::new(FixedLayout::new(text, style, max_width))
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;
    use alloc::vec::Vec;

    use super::*;

    fn dashes(to: f32, dash: f32, gap: f32) -> Vec<(f32, f32)> {
        let mut painter = Painter::default();
        let stroke = Stroke {
            width: 1.0,
            color: Color::BLACK,
        };
        painter.dashed_line(Point::ZERO, Point::new(to, 0.0), stroke, dash, gap);
        painter
            .commands
            .iter()
            .filter_map(|command| match command {
                Command::Line { points, .. } => match points[..] {
                    [a, b] => Some((a.x, b.x)),
                    _ => None,
                },
                _ => None,
            })
            .collect()
    }

    #[test]
    fn dashes_along_a_path_go_on_round_its_corners_and_march_with_the_offset() {
        let drawn = |dash: f32, gap: f32, offset: f32| {
            let mut painter = Painter::default();
            let corner = [Point::ZERO, Point::new(5.0, 0.0), Point::new(5.0, 5.0)];
            let stroke = Stroke {
                width: 1.0,
                color: Color::BLACK,
            };
            painter.dashed_path(&corner, stroke, dash, gap, offset);
            painter
                .commands
                .iter()
                .filter_map(|command| match command {
                    Command::Line { points, .. } => {
                        Some(points.iter().map(|p| (p.x, p.y)).collect::<Vec<_>>())
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            drawn(4.0, 3.0, 0.0),
            [vec![(0.0, 0.0), (4.0, 0.0)], vec![(5.0, 2.0), (5.0, 5.0)]]
        );
        assert_eq!(
            drawn(4.0, 3.0, 2.0),
            [
                vec![(2.0, 0.0), (5.0, 0.0)],
                vec![(5.0, 0.0), (5.0, 1.0)],
                vec![(5.0, 4.0), (5.0, 5.0)]
            ]
        );
        assert_eq!(drawn(0.0, 3.0, 0.0).len(), 1);
    }

    #[test]
    fn a_dashed_line_is_cut_into_dashes_and_no_number_makes_too_many() {
        assert_eq!(dashes(10.0, 4.0, 2.0), [(0.0, 4.0), (6.0, 10.0)]);
        assert_eq!(dashes(5.0, 4.0, 2.0), [(0.0, 4.0)]);
        // Nothing to space them with: one whole line.
        assert_eq!(dashes(5.0, 0.0, 0.0), [(0.0, 5.0)]);
        assert_eq!(dashes(5.0, f32::NAN, 2.0), [(0.0, 5.0)]);
        assert!(dashes(1.0e9, 0.001, 0.001).len() <= 10_000);
        assert!(dashes(f32::INFINITY, 4.0, 2.0).len() <= 1);
    }
}
