//! Text that was laid out: where its characters are, and how a caret moves in it.
//!
//! The host lays text out, because it has the fonts and knows the scripts. What it returns answers
//! every question an editor has, so that the editor itself knows nothing of either.

mod offsets;
mod selection;
pub use offsets::TextOffsets;
pub use selection::{SelectionRows, logical_line, paragraph_range};

use alloc::vec;
use core::any::Any;
use core::cell::OnceCell;
use core::ops::Range;

use crate::geometry::{Point, Rect, Size};
use crate::scene::{TextStyle, Wrap};

/// A place between two characters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Caret {
    /// In bytes from the start of the text, never inside a character.
    pub index: usize,
    /// Whether it belongs to the character after it. It tells apart the end of a row from the start of the
    /// next, and the two sides of a place where the writing changes direction.
    pub after: bool,
}

impl Caret {
    pub const fn new(index: usize) -> Self {
        Self {
            index,
            after: false,
        }
    }
}

/// What is selected, from where it began to where the caret is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    pub anchor: Caret,
    /// The end that moves.
    pub head: Caret,
}

impl Selection {
    pub const fn new(anchor: usize, head: usize) -> Self {
        Self {
            anchor: Caret::new(anchor),
            head: Caret::new(head),
        }
    }

    /// Nothing, with the caret at `index`.
    pub const fn at(index: usize) -> Self {
        Self::new(index, index)
    }

    pub const fn caret(caret: Caret) -> Self {
        Self {
            anchor: caret,
            head: caret,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.anchor.index == self.head.index
    }

    /// The bytes that are selected.
    pub fn range(&self) -> Range<usize> {
        let (a, b) = (self.anchor.index, self.head.index);
        a.min(b)..a.max(b)
    }

    /// The same, as far as `text` has it.
    pub(crate) fn within(self, text: &str) -> Self {
        let fit = |caret: Caret| Caret {
            index: floor(text, caret.index),
            ..caret
        };
        Self {
            anchor: fit(self.anchor),
            head: fit(self.head),
        }
    }
}

/// The closest place at or before `index` that is not inside a character.
pub(crate) fn floor(text: &str, index: usize) -> usize {
    let mut index = index.min(text.len());
    while !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

/// Ways to go from one place of a text to another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    /// One character, on the screen.
    Left,
    Right,
    /// One word, on the screen.
    WordLeft,
    WordRight,
    /// To that side of the row, on the screen.
    RowLeft,
    RowRight,
    /// To where the row is read from, and to where it ends.
    RowStart,
    RowEnd,
    Up,
    Down,
    ParagraphStart,
    ParagraphEnd,
    Start,
    End,
    /// One character in the order of the text.
    Back,
    Forward,
    WordBack,
    WordForward,
    /// To the start of what Backspace erases, which can be less than a character on the screen: only the
    /// accent that was typed last, for instance.
    Erase,
}

/// Text laid out by a [`TextMeasurer`](crate::scene::TextMeasurer), from (0, 0). Indices are bytes of the
/// text it was made from. One past its end counts as its end.
pub trait TextLayout: 'static {
    /// For the host to find its own type again when it draws it.
    fn as_any(&self) -> &dyn Any;

    fn size(&self) -> Size;

    /// What it covers, from its origin. Lines that are aligned at their middle or end lie before it.
    fn bounds(&self) -> Rect {
        Rect::from_size(Point::ZERO, self.size())
    }

    /// The top of the first line and the bottom of the last, from the origin, by the face that was asked
    /// for: a line with characters of a taller one is measured by the same baseline.
    fn lines(&self) -> (f32, f32) {
        let bounds = self.bounds();
        (bounds.min.y, bounds.max.y)
    }

    /// How far down each row reaches, from the origin.
    fn row_bottoms(&self) -> Vec<f32> {
        vec![self.lines().1]
    }

    /// A line without width, as high as its row.
    fn caret_rect(&self, caret: Caret) -> Rect;

    /// The place closest to a point, also to one outside.
    fn caret_at(&self, point: Point) -> Caret;

    /// Where a motion leads. `x` is where on the screen a run of [`Motion::Up`] and [`Motion::Down`] began,
    /// and is returned to give it to the next one.
    fn go(&self, from: Caret, motion: Motion, x: Option<f32>) -> (Caret, Option<f32>);

    /// The word a double click at `index` selects.
    fn word(&self, index: usize) -> Range<usize>;

    /// The paragraph a triple click at `index` selects, with the end of its line.
    fn paragraph(&self, index: usize) -> Range<usize>;

    /// What a range covers: one rectangle or more in each row, from the top.
    fn rects(&self, range: Range<usize>) -> Vec<Rect>;

    /// The ends of a selection from left to right as they are on the screen.
    fn sides(&self, selection: Selection) -> [Caret; 2];
}

/// Text from left to right in which every character is as wide as every other.
/// See [`FixedMeasurer`](crate::scene::FixedMeasurer).
pub(crate) struct FixedLayout {
    text: String,
    offsets: OnceCell<TextOffsets>,
    widest: usize,
    /// Without what ends a line.
    rows: Vec<Range<usize>>,
    advance: f32,
    height: f32,
}

impl FixedLayout {
    pub fn new(text: &str, style: TextStyle, max_width: f32) -> Self {
        let advance = style.size * 0.5;
        let fits = advance > 0.0 && max_width.is_finite() && style.wrap == Wrap::Words;
        let per_row = if fits {
            ((max_width / advance).floor() as usize).max(1)
        } else {
            usize::MAX
        };
        let mut rows = Vec::new();
        let mut widest = 0;
        let mut start = 0;
        let mut count = 0;
        for (i, c) in text.char_indices() {
            if c == '\n' && style.wrap == Wrap::Words {
                widest = widest.max(count);
                rows.push(start..i);
                (start, count) = (i + 1, 0);
            } else {
                if count == per_row {
                    widest = widest.max(count);
                    rows.push(start..i);
                    (start, count) = (i, 0);
                }
                count += 1;
            }
        }
        rows.push(start..text.len());
        Self {
            text: text.to_owned(),
            offsets: OnceCell::new(),
            widest: widest.max(count),
            rows,
            advance,
            height: style.size * 1.25,
        }
    }

    fn slice(&self, range: Range<usize>) -> &str {
        self.text.get(range).unwrap_or_default()
    }

    fn row(&self, caret: Caret) -> usize {
        let index = caret.index.min(self.text.len());
        let after = self.rows.partition_point(|r| r.start <= index);
        let row = after.saturating_sub(1);
        // The end of a row that goes on in the next is also the start of that one.
        let wrapped = row > 0 && !caret.after;
        let before = row.saturating_sub(1);
        if wrapped && self.rows.get(before).is_some_and(|r| r.end == index) {
            before
        } else {
            row
        }
    }

    fn offsets(&self) -> &TextOffsets {
        self.offsets.get_or_init(|| TextOffsets::new(&self.text))
    }

    fn x(&self, row: usize, index: usize) -> f32 {
        let start = self.rows.get(row).map_or(0, |r| r.start);
        let end = floor(&self.text, index);
        let count = if end.saturating_sub(start) <= 256 {
            self.slice(start..end).chars().count()
        } else {
            let map = self.offsets();
            map.scalar(&self.text, end) - map.scalar(&self.text, start)
        };
        count as f32 * self.advance
    }

    fn at_x(&self, row: usize, x: f32) -> Caret {
        let Some(range) = self.rows.get(row) else {
            return Caret::new(self.text.len());
        };
        let count = if self.advance > 0.0 {
            (x / self.advance).round().max(0.0) as usize
        } else {
            0
        };
        if count > 256 && range.len() > 256 {
            let map = self.offsets();
            let at = map.scalar(&self.text, range.start).saturating_add(count);
            let index = map.byte(&self.text, at).min(range.end);
            return Caret {
                index,
                after: index < range.end,
            };
        }
        let line = self.slice(range.clone());
        let along = line.char_indices().nth(count).map(|(i, _)| i);
        Caret {
            index: range.start + along.unwrap_or(line.len()),
            after: along.is_some(),
        }
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

impl TextLayout for FixedLayout {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn size(&self) -> Size {
        Size::new(
            self.widest as f32 * self.advance,
            self.rows.len() as f32 * self.height,
        )
    }

    fn caret_rect(&self, caret: Caret) -> Rect {
        let row = self.row(caret);
        let corner = Point::new(self.x(row, caret.index), row as f32 * self.height);
        Rect::from_size(corner, Size::new(0.0, self.height))
    }

    fn caret_at(&self, point: Point) -> Caret {
        if point.y < 0.0 {
            return Caret::new(0);
        }
        let row = (point.y / self.height.max(f32::MIN_POSITIVE)) as usize;
        if row >= self.rows.len() {
            return Caret::new(self.text.len());
        }
        self.at_x(row, point.x)
    }

    fn go(&self, from: Caret, motion: Motion, x: Option<f32>) -> (Caret, Option<f32>) {
        let index = from.index.min(self.text.len());
        let (before, after) = (self.slice(0..index), self.slice(index..self.text.len()));
        let row = self.row(from);
        let range = self.rows.get(row).cloned().unwrap_or_default();
        let at = match motion {
            Motion::Up | Motion::Down => {
                let x = x.unwrap_or_else(|| self.x(row, index));
                let to = if motion == Motion::Up {
                    row.checked_sub(1)
                } else {
                    Some(row + 1).filter(|r| *r < self.rows.len())
                };
                return match to {
                    Some(to) => (self.at_x(to, x), Some(x)),
                    None if motion == Motion::Up => (Caret::new(0), None),
                    None => (Caret::new(self.text.len()), None),
                };
            }
            Motion::Left | Motion::Back | Motion::Erase => {
                before.char_indices().next_back().map_or(0, |(i, _)| i)
            }
            Motion::Right | Motion::Forward => {
                index + after.chars().next().map_or(0, char::len_utf8)
            }
            Motion::WordLeft | Motion::WordBack => {
                let word = before.trim_end_matches(|c| !is_word(c));
                word.trim_end_matches(is_word).len()
            }
            Motion::WordRight | Motion::WordForward => {
                let word = after.trim_start_matches(|c| !is_word(c));
                self.text.len() - word.trim_start_matches(is_word).len()
            }
            Motion::RowStart | Motion::RowLeft => {
                return (
                    Caret {
                        index: range.start,
                        after: true,
                    },
                    None,
                );
            }
            Motion::RowEnd | Motion::RowRight => range.end,
            Motion::ParagraphStart => before.rfind('\n').map_or(0, |i| i + 1),
            Motion::ParagraphEnd => after.find('\n').map_or(self.text.len(), |i| index + i),
            Motion::Start => 0,
            Motion::End => self.text.len(),
        };
        (Caret::new(at), None)
    }

    fn word(&self, index: usize) -> Range<usize> {
        let index = index.min(self.text.len());
        let (before, after) = (self.slice(0..index), self.slice(index..self.text.len()));
        before.trim_end_matches(is_word).len()
            ..self.text.len() - after.trim_start_matches(is_word).len()
    }

    fn paragraph(&self, index: usize) -> Range<usize> {
        paragraph_range(&self.text, index)
    }

    fn rects(&self, range: Range<usize>) -> Vec<Rect> {
        let first = self.rows.partition_point(|r| r.end < range.start);
        self.rows
            .get(first..)
            .unwrap_or_default()
            .iter()
            .take_while(|r| r.start < range.end)
            .enumerate()
            .map(|(i, r)| (i + first, r))
            .map(|(row, r)| {
                let (from, to) = (range.start.max(r.start), range.end.min(r.end));
                // The end of a line is something that can be selected too.
                let newline =
                    range.end > r.end && self.slice(r.end..self.text.len()).starts_with('\n');
                let end = self.x(row, to) + if newline { self.advance } else { 0.0 };
                let top = row as f32 * self.height;
                Rect::new(self.x(row, from), top, end, top + self.height)
            })
            .filter(|r| r.width() > 0.0)
            .collect()
    }

    fn sides(&self, selection: Selection) -> [Caret; 2] {
        let range = selection.range();
        [Caret::new(range.start), Caret::new(range.end)]
    }
}

#[test]
fn triple_click_uses_logical_lines_including_the_whole_separator() {
    let source = "ñ\r\n日\ré\n\n";
    let layout = FixedLayout::new(source, TextStyle::new(8.0), f32::INFINITY);
    for (index, expected) in [
        (0, 0..4),
        (1, 0..4),
        (2, 0..4),
        (3, 0..4),
        (4, 4..8),
        (6, 4..8),
        (7, 4..8),
        (8, 8..11),
        (11, 11..12),
        (usize::MAX, 12..12),
    ] {
        assert_eq!(layout.paragraph(index), expected, "index {index}");
    }
}
