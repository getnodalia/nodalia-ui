//! Scalar positions for immutable UTF-8 layouts.

const BLOCK: usize = 256;

/// Maps UTF-8 offsets to Unicode scalar indices for one immutable text layout.
///
/// Pass the same text to every lookup. Rebuild when its contents change.
/// The index does not own the string and does not determine grapheme boundaries.
pub struct TextOffsets {
    /// Cumulative scalar count at each block end, rounded up to a UTF-8 boundary.
    /// Empty for ASCII, where scalar indices already are byte indices.
    ends: Vec<usize>,
}

impl TextOffsets {
    pub fn new(text: &str) -> Self {
        if text.is_ascii() {
            return Self { ends: Vec::new() };
        }
        let mut ends = Vec::with_capacity(text.len().div_ceil(BLOCK));
        let mut start = 0;
        let mut total = 0;
        for block in (0..text.len()).step_by(BLOCK) {
            let end = text.ceil_char_boundary(block + BLOCK);
            total += text.get(start..end).unwrap_or_default().chars().count();
            ends.push(total);
            start = end;
        }
        Self { ends }
    }

    fn start(&self, block: usize) -> usize {
        block
            .checked_sub(1)
            .and_then(|i| self.ends.get(i))
            .copied()
            .unwrap_or(0)
    }

    /// Scalars starting before this byte. Inside a scalar, count it as started.
    pub fn scalar(&self, text: &str, byte: usize) -> usize {
        let byte = byte.min(text.len());
        if self.ends.is_empty() {
            return byte;
        }
        let block = byte / BLOCK;
        let start = text.ceil_char_boundary(block * BLOCK);
        let end = text.ceil_char_boundary(byte);
        self.start(block) + text.get(start..end).unwrap_or_default().chars().count()
    }

    /// Start of a scalar, or the end of the string for out-of-range indices.
    pub fn byte(&self, text: &str, scalar: usize) -> usize {
        if self.ends.is_empty() {
            return scalar.min(text.len());
        }
        let block = self.ends.partition_point(|&n| n <= scalar);
        let Some(&limit) = self.ends.get(block) else {
            return text.len();
        };
        let start = text.ceil_char_boundary(block * BLOCK);
        let end = text.ceil_char_boundary((block + 1) * BLOCK);
        let offset = scalar - self.start(block);
        let part = text.get(start..end).unwrap_or_default();
        if limit - self.start(block) == part.len() {
            return start + offset;
        }
        part.char_indices()
            .nth(offset)
            .map_or(end, |(i, _)| start + i)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets_match_utf8_even_when_a_scalar_straddles_a_block() {
        for prefix in [0, 1, 252, 253, 254, 255, 256, 511] {
            for piece in ["", "a", "ñ", "水", "🛰", "e\u{301}", "👩‍🔬\r\nאב"] {
                let text = ["a".repeat(prefix), piece.repeat(51), "z".repeat(512)].concat();
                let map = TextOffsets::new(&text);
                assert_eq!(map.ends.is_empty(), text.is_ascii());
                for (n, (byte, ch)) in text.char_indices().enumerate() {
                    assert_eq!(map.byte(&text, n), byte);
                    assert_eq!(map.scalar(&text, byte), n);
                    for i in 1..ch.len_utf8() {
                        assert_eq!(map.scalar(&text, byte + i), n + 1);
                    }
                }
                let count = text.chars().count();
                assert_eq!(map.byte(&text, count), text.len());
                assert_eq!(map.scalar(&text, text.len()), count);
                assert_eq!(map.byte(&text, usize::MAX), text.len());
                assert_eq!(map.scalar(&text, usize::MAX), count);
            }
        }
        let empty = TextOffsets::new("");
        assert_eq!((empty.scalar("", 1), empty.byte("", 1)), (0, 0));
    }
}

#[test]
fn long_rows_keep_caret_and_selection_local_to_their_line() {
    use crate::text::{Caret, FixedLayout, Point, Size, TextLayout as _, TextStyle};
    let line = "xé日🛰".repeat(300);
    let text = format!("é\n{line}\nab\n");
    let layout = FixedLayout::new(&text, TextStyle::new(8.0), f32::INFINITY);
    assert_eq!(layout.size(), Size::new(4800.0, 40.0));
    assert!(layout.offsets.get().is_none());
    for (i, (byte, _)) in line.char_indices().enumerate() {
        let at = Point::new(i as f32 * 4.0, 10.0);
        let caret = layout.caret_at(at);
        assert_eq!(caret.index, 3 + byte);
        assert_eq!(layout.caret_rect(Caret::new(3 + byte)).min, at);
    }
    assert!(layout.offsets.get().is_some());
    assert_eq!(
        layout.caret_at(Point::new(f32::INFINITY, 10.0)),
        Caret::new(line.len() + 3)
    );
    let end = line.len() + 3;
    assert_eq!(
        layout.rects(end - 4..end + 2),
        [
            crate::geometry::Rect::new(4796.0, 10.0, 4804.0, 20.0),
            crate::geometry::Rect::new(0.0, 20.0, 4.0, 30.0)
        ]
    );
}
