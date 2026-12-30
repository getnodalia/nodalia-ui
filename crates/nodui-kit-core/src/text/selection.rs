//! Selection bounds shared by text hosts, independent of fonts and visual order.
use core::ops::Range;

/// The logical line containing a byte position, excluding its line break.
/// The two bytes of a CRLF belong to the same line. Snap inside a scalar to its start.
pub fn logical_line(text: &str, index: usize) -> Range<usize> {
    let mut at = super::floor(text, index);
    if text.get(..at).is_some_and(|s| s.ends_with('\r'))
        && text.get(at..).is_some_and(|s| s.starts_with('\n'))
    {
        at -= 1;
    }
    let (left, right) = text.split_at(at);
    let first = left.rfind(['\r', '\n']).map_or(0, |i| i + 1);
    let end = right.find(['\r', '\n']).map_or(text.len(), |i| at + i);
    first..end
}

/// A triple click includes the line break, even if it is a CRLF pair.
pub fn paragraph_range(text: &str, index: usize) -> Range<usize> {
    let line = logical_line(text, index);
    let suffix = text.get(line.end..).unwrap_or_default();
    let extra = if suffix.starts_with("\r\n") {
        2
    } else {
        usize::from(!suffix.is_empty())
    };
    line.start..line.end + extra
}

const BLOCK: usize = 64;

/// Sparse checkpoints for finding the first selected visual row.
///
/// Use one index per immutable layout. Counts include any line terminator.
/// Walking to a position for the first time records one sum per 64 completed
/// rows. Returning to an indexed position visits at most 64 rows.
#[derive(Default)]
pub struct SelectionRows {
    ends: Vec<usize>,
}

impl SelectionRows {
    /// Returns (row index, first scalar of that row) or (row count, total scalars).
    pub fn locate<R>(
        &mut self,
        rows: &[R],
        from: usize,
        mut count: impl FnMut(&R) -> usize,
    ) -> (usize, usize) {
        let block = self.ends.partition_point(|&end| end <= from);
        let mut first = block
            .checked_sub(1)
            .and_then(|i| self.ends.get(i))
            .copied()
            .unwrap_or(0);
        let start = block * BLOCK;
        for (offset, row) in rows.get(start..).unwrap_or_default().iter().enumerate() {
            let index = start + offset;
            let next = first.saturating_add(count(row));
            if next > from {
                return (index, first);
            }
            first = next;
            if (index + 1).is_multiple_of(BLOCK) && (index + 1) / BLOCK > self.ends.len() {
                self.ends.push(first);
            }
        }
        (rows.len(), first)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checkpoints_follow_selection_in_both_directions() {
        let rows: Vec<usize> = (0..4097).map(|i| (i / 90) % 7).collect();
        let mut map = SelectionRows::default();
        for from in [0, 90, 8000, 225, usize::MAX, 7000, 320, 0] {
            let mut first = 0;
            let row = rows
                .iter()
                .position(|&n| {
                    if first + n > from {
                        return true;
                    }
                    first += n;
                    false
                })
                .unwrap_or(rows.len());
            assert_eq!(map.locate(&rows, from, |&n| n), (row, first));
        }
        let mut visits = 0;
        map.locate(&rows, 8000, |&n| {
            visits += 1;
            n
        });
        assert!(visits <= BLOCK);
        assert_eq!(map.ends.len(), rows.len() / BLOCK);
    }

    #[test]
    fn short_selections_do_not_scan_a_long_document() {
        let mut map = SelectionRows::default();
        let mut visits = 0;
        let pos = map.locate(&[2; 1024], 4, |&n| {
            visits += 1;
            n
        });
        assert_eq!((pos, visits), ((2, 4), 3));
        assert_eq!(map.ends.len(), 0);
    }
}
