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

/// The pixels of a picture: rows from the top, four bytes each, sRGB with separate opacity.
///
/// Two bitmaps are the same picture only when they are the same object.
#[derive(Debug)]
pub struct Bitmap {
    pub width: u32,
    pub height: u32,
    pub pixels: alloc::vec::Vec<u8>,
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
            ) => (at, color) == (a, c) && Rc::ptr_eq(layout, l),
            (Self::Clipped { to, command }, Self::Clipped { to: t, command: c }) => {
                (to, command) == (t, c)
            }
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
            Self::Clipped { to, command } => write!(f, "Clipped({to:?}, {command:?})"),
        }
    }
}

impl Command {
    /// A rectangle that holds everything the command draws.
    pub fn bounds(&self) -> Rect {
        match self {
            Self::Image { rect, .. } => *rect,
            Self::Rect { rect, stroke, .. } => rect.expand(stroke.width.max(0.0) / 2.0),
            Self::Line { points, stroke } => {
                let mut points = points.iter();
                let Some(first) = points.next() else {
                    return Rect::EMPTY;
                };
                let hull = points.fold(Rect::from_size(*first, Size::ZERO), |r, p| {
                    Rect::new(
                        r.min.x.min(p.x),
                        r.min.y.min(p.y),
                        r.max.x.max(p.x),
                        r.max.y.max(p.y),
                    )
                });
                // Joins of a thin angle reach further than half the width.
                hull.expand(stroke.width.max(1.0) * 2.0)
            }
            Self::Text { rect, style, .. } => {
                // Accents and slanted letters reach outside their line box.
                rect.expand(style.size.max(0.0) * 0.25)
            }
            Self::Shaped { at, layout, .. } => {
                let row = layout.caret_rect(Caret::default()).height();
                Rect::from_size(*at, layout.size()).expand(row * 0.25)
            }
            Self::Clipped { to, command } => command.bounds().intersect(to),
        }
    }
}

/// Collects the commands of one element.
#[derive(Default)]
pub struct Painter {
    pub(crate) commands: Vec<Command>,
    /// Whether the host says what time it is.
    pub(crate) clock: bool,
    pub(crate) frame: bool,
}

impl Painter {
    /// Give the element an [`Event::Frame`](crate::event::Event::Frame) before the next frame, for something
    /// that is on its way. Returns whether it will come: without a clock it does not, and what is painted now
    /// has to be the end of the way.
    pub fn request_frame(&mut self) -> bool {
        self.frame = self.clock;
        self.clock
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

    pub fn text(&mut self, rect: Rect, text: impl Into<Rc<str>>, style: TextStyle, color: Color) {
        self.push(Command::Text {
            rect,
            text: text.into(),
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
