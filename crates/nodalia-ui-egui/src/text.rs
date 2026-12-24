//! Text to edit, laid out by egui.

use alloc::sync::Arc;
use core::any::Any;
use core::cell::OnceCell;
use core::ops::Range;

use egui::epaint::text::cursor::LayoutCursor;
use egui::epaint::text::grapheme;
use egui::text::{CCursor, CCursorRange, CharIndex};
use egui::text_selection::accesskit_text::update_accesskit_for_text_widget;
use egui::text_selection::text_cursor_state::{ccursor_next_word, ccursor_previous_word};
use egui::{Context, Galley, Rangef};
use nodalia_ui_core::geometry::{Point, Rect, Size};
use nodalia_ui_core::text::{Caret, Motion, Selection, TextLayout};

/// A galley, answering in bytes what egui answers in characters.
pub struct Shaped {
    pub galley: Arc<Galley>,
    /// How high a row is that has no characters.
    row_height: f32,
    /// How many characters start before each block of bytes, and in the whole text.
    before: OnceCell<Vec<usize>>,
}

/// Counting is a hundred times faster than keeping where each character starts, and in a long text it is
/// done after every key.
const BLOCK: usize = 256;

/// How many characters start in these bytes.
fn count(bytes: &[u8]) -> usize {
    bytes.iter().filter(|b| **b & 0xC0 != 0x80).count()
}

impl Shaped {
    pub fn new(galley: Arc<Galley>, row_height: f32) -> Self {
        Self {
            galley,
            row_height,
            before: OnceCell::new(),
        }
    }

    fn text(&self) -> &str {
        self.galley.text()
    }

    fn before(&self) -> &[usize] {
        self.before.get_or_init(|| {
            let blocks = self.text().as_bytes().chunks(BLOCK).map(count);
            let sums = blocks.scan(0, |sum, n| {
                *sum += n;
                Some(*sum)
            });
            core::iter::once(0).chain(sums).collect()
        })
    }

    fn to_char(&self, byte: usize) -> CharIndex {
        let bytes = self.text().as_bytes();
        let byte = byte.min(bytes.len());
        let block = byte / BLOCK;
        let before = self.before().get(block).copied().unwrap_or_default();
        CharIndex(before + bytes.get(block * BLOCK..byte).map_or(0, count))
    }

    fn to_byte(&self, index: CharIndex) -> usize {
        let text = self.text();
        let block = self.before().partition_point(|n| *n <= index.0);
        let block = block.saturating_sub(1);
        let before = self.before().get(block).copied().unwrap_or_default();
        let bytes = text.as_bytes().iter().enumerate().skip(block * BLOCK);
        let mut starts = bytes.filter(|(_, b)| **b & 0xC0 != 0x80);
        starts.nth(index.0 - before).map_or(text.len(), |(i, _)| i)
    }

    pub fn cursor(&self, caret: Caret) -> CCursor {
        CCursor {
            index: self.to_char(caret.index),
            prefer_next_row: caret.after,
        }
    }

    pub fn caret(&self, cursor: CCursor) -> Caret {
        Caret {
            index: self.to_byte(cursor.index),
            after: cursor.prefer_next_row,
        }
    }

    fn line(&self, index: usize) -> Range<usize> {
        let text = self.text();
        let index = index.min(text.len());
        let end = |c: char| matches!(c, '\n' | '\r');
        let before = text.get(..index).and_then(|t| t.rfind(end));
        let after = text.get(index..).and_then(|t| t.find(end));
        before.map_or(0, |i| i + 1)..after.map_or(text.len(), |i| index + i)
    }
}

impl TextLayout for Shaped {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn size(&self) -> Size {
        let size = self.galley.size();
        Size::new(size.x, size.y.max(self.row_height))
    }

    fn caret_rect(&self, caret: Caret) -> Rect {
        let at = self.galley.pos_from_cursor(self.cursor(caret));
        let at = at.translate(-self.galley.rect.min.to_vec2());
        let bottom = at.max.y.max(at.min.y + self.row_height);
        Rect::new(at.min.x, at.min.y, at.min.x, bottom)
    }

    fn caret_at(&self, point: Point) -> Caret {
        let at = egui::vec2(point.x, point.y) + self.galley.rect.min.to_vec2();
        self.caret(self.galley.cursor_from_pos(at))
    }

    fn go(&self, from: Caret, motion: Motion, x: Option<f32>) -> (Caret, Option<f32>) {
        let (galley, text) = (&self.galley, self.text());
        let from = galley.clamp_cursor(&self.cursor(from));
        let to = match motion {
            Motion::Up | Motion::Down => {
                let (to, x) = if motion == Motion::Up {
                    galley.cursor_up_one_row(&from, x)
                } else {
                    galley.cursor_down_one_row(&from, x)
                };
                return (self.caret(to), x);
            }
            Motion::Left => galley.cursor_left_visually(&from),
            Motion::Right => galley.cursor_right_visually(&from),
            Motion::WordLeft => galley.cursor_word_left_visually(&from),
            Motion::WordRight => galley.cursor_word_right_visually(&from),
            Motion::RowLeft => galley.cursor_left_end_of_row(&from),
            Motion::RowRight => galley.cursor_right_end_of_row(&from),
            Motion::RowStart => galley.cursor_begin_of_row(&from),
            Motion::RowEnd => galley.cursor_end_of_row(&from),
            Motion::ParagraphStart => galley.cursor_begin_of_paragraph(&from),
            Motion::ParagraphEnd => galley.cursor_end_of_paragraph(&from),
            Motion::Start => galley.begin(),
            Motion::End => galley.end(),
            Motion::Back => galley.cursor_left_one_character(&from),
            Motion::Forward => galley.cursor_right_one_character(&from),
            Motion::WordBack => ccursor_previous_word(text, from),
            Motion::WordForward => ccursor_next_word(text, from),
            Motion::Erase => CCursor::new(grapheme::backspace_start(text, from.index)),
        };
        (self.caret(to), None)
    }

    fn word(&self, index: usize) -> Range<usize> {
        // Never past the line, or the end of a line would count as a word.
        let line = self.line(index);
        let text = self.text().get(line.clone()).unwrap_or_default();
        let first = self.to_char(line.start);
        let at = CCursor::new(CharIndex(self.to_char(index).0.saturating_sub(first.0)));
        let byte = |cursor: CCursor| self.to_byte(first + cursor.index.0);
        byte(ccursor_previous_word(text, at))..byte(ccursor_next_word(text, at))
    }

    fn paragraph(&self, index: usize) -> Range<usize> {
        let line = self.line(index);
        let rest = self.text().get(line.end..).unwrap_or_default();
        let end = ["\r\n", "\n", "\r"]
            .into_iter()
            .find(|end| rest.starts_with(end));
        line.start..line.end + end.map_or(0, str::len)
    }

    fn rects(&self, range: Range<usize>) -> Vec<Rect> {
        let galley = &self.galley;
        let corner = galley.rect.min;
        let (from, to) = (self.to_char(range.start).0, self.to_char(range.end).0);
        let mut rects = Vec::new();
        let mut first = 0;
        for (index, placed) in galley.rows.iter().enumerate() {
            let count = placed.char_count_excluding_newline().0;
            let next = first + placed.char_count_including_newline().0;
            let has = from.max(first)..to.min(next);
            if first >= to && index > 0 {
                break;
            }
            if has.start < has.end {
                let start = has.start - first;
                let end = (has.end - first).min(count);
                let mut spans = if start < end {
                    placed.x_ranges(CharIndex(start)..CharIndex(end)).to_vec()
                } else {
                    Vec::new()
                };
                // The end of a line is something that can be selected too. It is where the line stops being
                // read, so to the left of one that is read from the right.
                if placed.ends_with_newline && has.end == next {
                    let width = placed.height() * 0.5;
                    let empty = galley.pos_from_layout_cursor(&LayoutCursor {
                        row: index,
                        column: CharIndex(0),
                    });
                    let empty = empty.min.x - placed.pos.x;
                    let glyphs = placed.glyphs.iter();
                    let end = if placed.rtl_paragraph {
                        let left = glyphs.map(|g| g.pos.x).reduce(f32::min).unwrap_or(empty);
                        Rangef::new(left - width, left)
                    } else {
                        let right = glyphs.map(|g| g.max_x()).reduce(f32::max).unwrap_or(empty);
                        Rangef::new(right, right + width)
                    };
                    let joined = spans
                        .iter_mut()
                        .find(|s| s.max >= end.min && s.min <= end.max);
                    match joined {
                        Some(span) => {
                            *span = Rangef::new(span.min.min(end.min), span.max.max(end.max));
                        }
                        None => spans.push(end),
                    }
                }
                let at = placed.pos - corner;
                let row = spans.into_iter().map(|span| {
                    let (left, right) = (at.x + span.min, at.x + span.max);
                    Rect::new(left, at.y, right, at.y + placed.height())
                });
                rects.extend(row);
            }
            first = next;
        }
        rects
    }

    fn sides(&self, selection: Selection) -> [Caret; 2] {
        let galley = &self.galley;
        let head = galley.clamp_cursor(&self.cursor(selection.head));
        let anchor = galley.clamp_cursor(&self.cursor(selection.anchor));
        let order = |c: CCursor| (c.index, c.prefer_next_row);
        let (first, last) = if order(head) <= order(anchor) {
            (head, anchor)
        } else {
            (anchor, head)
        };
        let row = |cursor| galley.layout_from_cursor(cursor).row;
        let swap = if row(first) == row(last) {
            galley.pos_from_cursor(last).min.x < galley.pos_from_cursor(first).min.x
        } else {
            // Across rows, the way the one with the caret is read tells.
            galley.rows.get(row(head)).is_some_and(|r| r.rtl_paragraph)
        };
        let sides = if swap { [last, first] } else { [first, last] };
        sides.map(|c| self.caret(c))
    }
}

/// What a screen reader asked to select in the text of `id`.
pub fn asked(
    shaped: &Shaped,
    ctx: &Context,
    event: &egui::Event,
    id: egui::Id,
) -> Option<Selection> {
    let mut range = CCursorRange::default();
    let known = range.on_event(ctx.os(), event, &shaped.galley, id);
    known.then(|| Selection {
        anchor: shaped.caret(range.secondary),
        head: shaped.caret(range.primary),
    })
}

/// Give a screen reader the rows of the text of `id`, and what is selected in it.
pub fn describe(
    shaped: &Shaped,
    ctx: &Context,
    id: egui::Id,
    at: egui::Pos2,
    selection: Selection,
) {
    let range = CCursorRange {
        primary: shaped.cursor(selection.head),
        secondary: shaped.cursor(selection.anchor),
        h_pos: None,
    };
    let corner = at - shaped.galley.rect.min.to_vec2();
    update_accesskit_for_text_widget(
        ctx,
        id,
        Some(range),
        egui::emath::TSTransform::from_translation(corner.to_vec2()),
        &shaped.galley,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_and_characters_go_both_ways() {
        for piece in ["a", "é", "日本", "a👍b\n", "👨\u{200D}👩"] {
            for count in [0, 1, 100, 700] {
                let text = piece.repeat(count);
                let ctx = Context::default();
                let mut shaped = None;
                ctx.run_ui(egui::RawInput::default(), |ui| {
                    let font = egui::FontId::proportional(14.0);
                    let color = egui::Color32::BLACK;
                    let text = text.clone();
                    let galley = ui.fonts_mut(|f| f.layout_no_wrap(text, font, color));
                    shaped = Some(Shaped::new(galley, 14.0));
                })
                .textures_delta
                .clear();
                let shaped = shaped.expect("made");
                let starts = text.char_indices().map(|(i, _)| i).chain([text.len()]);
                for (n, start) in starts.enumerate() {
                    assert_eq!(shaped.to_char(start), CharIndex(n), "{piece:?} {start}");
                    assert_eq!(shaped.to_byte(CharIndex(n)), start, "{piece:?} {n}");
                }
                let past = CharIndex(text.len() + 9);
                assert_eq!(shaped.to_byte(past), text.len());
                assert_eq!(shaped.to_char(text.len() + 9).0, text.chars().count());
            }
        }
    }
}
