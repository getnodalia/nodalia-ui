//! Heights for a list whose rows are measured by the application.
//! Unchanged ranges have no nodes. Each branch stores the sum of its children's
//! heights, excluding gaps, so a change and a lookup follow one path.

use alloc::rc::Rc;
use core::cell::RefCell;

use crate::reactive::Signal;

type Link = Option<Box<Branch>>;

#[derive(Default)]
struct Branch {
    sum: f64,
    left: Link,
    right: Link,
}

fn height(node: Option<&Branch>, count: usize, estimate: f64) -> f64 {
    node.map_or(count as f64 * estimate, |branch| branch.sum)
}

fn change(node: &mut Link, count: usize, index: usize, value: f64, estimate: f64) -> bool {
    if count == 1 {
        if height(node.as_deref(), 1, estimate) == value {
            return false;
        }
        *node = (value != estimate).then(|| {
            Box::new(Branch {
                sum: value,
                ..Branch::default()
            })
        });
        return true;
    }
    if node.is_none() && value == estimate {
        return false;
    }
    let here = node.get_or_insert_with(Box::default);
    let half = count / 2;
    let changed = if index < half {
        change(&mut here.left, half, index, value, estimate)
    } else {
        change(&mut here.right, count - half, index - half, value, estimate)
    };
    if here.left.is_none() && here.right.is_none() {
        *node = None;
    } else if changed {
        here.sum = height(here.left.as_deref(), half, estimate)
            + height(here.right.as_deref(), count - half, estimate);
    }
    changed
}

/// Heights shared with a [variable list](crate::view::variable_list). Clones share changes.
///
/// The number of rows is fixed. Until measured, a row uses the estimate.
/// Updating a height preserves the scroll offset in pixels, subject to the end of the list.
///
/// ```
/// use nodui_kit_core::view::{RowHeights, Scroll, text, variable_list};
/// let rows = RowHeights::new(1_000_000, 20.0);
/// let list = variable_list(rows.clone(), Scroll::default(), |i| text(format!("Row {i}")));
/// rows.set(0, 40.0);
/// assert_eq!(rows.top(1), 40.0);
/// ```
#[derive(Clone)]
pub struct RowHeights {
    /// The rows a window of these heights leaves out before its first one.
    first: usize,
    /// The rows the index covers, of which a window shows `count`.
    whole: usize,
    count: usize,
    estimate: f64,
    gap: f64,
    root: Rc<RefCell<Link>>,
    changed: Signal<()>,
}

impl RowHeights {
    pub fn new(count: usize, estimate: f32) -> Self {
        Self::with_gap(count, estimate, 0.0)
    }

    /// The gap is between rows only. A non-finite length takes the minimum.
    pub fn with_gap(count: usize, estimate: f32, gap: f32) -> Self {
        Self {
            first: 0,
            whole: count,
            count,
            estimate: f64::from(if estimate.is_finite() {
                estimate.max(1.0)
            } else {
                1.0
            }),
            gap: f64::from(if gap.is_finite() { gap.max(0.0) } else { 0.0 }),
            root: Rc::default(),
            changed: Signal::new(()),
        }
    }

    pub fn len(&self) -> usize {
        self.count
    }

    /// The rows from `first` on, `count` of them at most, numbered from zero and measured
    /// from the first one. It shares its heights with this list.
    pub(crate) fn window(&self, first: usize, count: usize) -> Self {
        let first = first.min(self.count);
        Self {
            first: self.first + first,
            count: count.min(self.count - first),
            ..self.clone()
        }
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// Only for a natural list's private index. Old widths have different line breaks.
    pub(crate) fn clear_measurements(&self) {
        self.root.borrow_mut().take();
    }

    pub(crate) fn estimate(&self) -> f32 {
        self.estimate as f32
    }

    /// Set a row's height in logical pixels. A non-finite value restores the estimate.
    /// Returns false for an unchanged height or an index outside the list.
    pub fn set(&self, index: usize, value: f32) -> bool {
        if index >= self.count {
            return false;
        }
        let value = if value.is_finite() {
            f64::from(value.max(1.0))
        } else {
            self.estimate
        };
        let changed = change(
            &mut self.root.borrow_mut(),
            self.whole,
            self.first + index,
            value,
            self.estimate,
        );
        if changed {
            self.changed.replace(());
        }
        changed
    }

    /// Height of all the rows and the gaps between them.
    pub fn total(&self) -> f64 {
        self.changed.get();
        if self.count < self.whole {
            let Some(last) = self.count.checked_sub(1) else {
                return 0.0;
            };
            let (top, height) = self.geometry(last);
            return top + f64::from(height);
        }
        height(self.root.borrow().as_deref(), self.count, self.estimate)
            + self.count.saturating_sub(1) as f64 * self.gap
    }

    /// Distance from the top of the list, or the end for an out-of-range index.
    pub fn top(&self, index: usize) -> f64 {
        if index >= self.count {
            return self.total();
        }
        self.geometry(index).0
    }

    /// Top and height in a single descent.
    pub(crate) fn geometry(&self, index: usize) -> (f64, f32) {
        let (top, height) = self.locate(self.first + index);
        if self.first == 0 {
            return (top, height);
        }
        (top - self.locate(self.first).0, height)
    }

    /// Top and height of a row of the whole index. One past the last is where it would start.
    fn locate(&self, mut index: usize) -> (f64, f32) {
        self.changed.get();
        let root = self.root.borrow();
        let mut node = root.as_deref();
        let mut n = self.whole;
        let mut y = index as f64 * self.gap;
        if index >= n {
            y += height(node, n, self.estimate);
            return (y, self.estimate());
        }
        while let Some(here) = node {
            if n == 1 {
                return (y, here.sum as f32);
            }
            let half = n / 2;
            if index < half {
                node = here.left.as_deref();
                n = half;
            } else {
                y += height(here.left.as_deref(), half, self.estimate);
                node = here.right.as_deref();
                index -= half;
                n -= half;
            }
        }
        (y + index as f64 * self.estimate, self.estimate())
    }

    /// Row at a scroll offset. A gap belongs to the preceding row. The end,
    /// including the end of an empty list, is represented by [`Self::len`].
    pub fn row_at(&self, offset: f64) -> usize {
        let mut y = offset.max(0.0);
        if y >= self.total() {
            return self.count;
        }
        if self.first > 0 {
            y += self.locate(self.first).0;
        }
        let root = self.root.borrow();
        let mut node = root.as_deref();
        let (mut index, mut n) = (0_usize, self.whole);
        while let Some(here) = node {
            if n == 1 {
                return index.saturating_sub(self.first).min(self.count - 1);
            }
            let half = n / 2;
            let split = height(here.left.as_deref(), half, self.estimate) + half as f64 * self.gap;
            if y < split {
                node = here.left.as_deref();
                n = half;
            } else {
                y -= split;
                node = here.right.as_deref();
                index += half;
                n -= half;
            }
        }
        let index = index + ((y / (self.estimate + self.gap)) as usize).min(n - 1);
        index.saturating_sub(self.first).min(self.count - 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{Event, Key, Modifiers};
    use crate::geometry::{Point, Rect, Size};
    use crate::scene::{Command, FixedMeasurer};
    use crate::tree::Ui;
    use crate::view::{Scroll, text, variable_list};

    #[test]
    fn a_window_agrees_with_the_whole_list() {
        let rows = RowHeights::with_gap(103, 13.5, 1.25);
        let window = rows.window(7, 50);
        rows.set(3, 40.0);
        rows.set(9, 27.0);
        assert!(window.set(30, 55.0));
        assert_eq!(rows.geometry(37).1, 55.0);
        assert_eq!(window.len(), 50);
        for i in 0..50 {
            let top = rows.top(7 + i) - rows.top(7);
            assert_eq!(window.top(i), top, "row {i}");
            assert_eq!(window.row_at(top), i);
        }
        let end = rows.top(57) - 1.25 - rows.top(7);
        assert_eq!(window.total(), end);
        assert_eq!(window.row_at(end), 50);
        assert!(!window.set(50, 1.0));
        assert_eq!(rows.window(200, 5).total(), 0.0);
        assert_eq!(rows.window(100, 50).len(), 3);
    }

    #[test]
    fn only_different_heights_have_storage() {
        let rows = RowHeights::with_gap(1_000_000, 20.0, 0.5);
        assert!(rows.root.borrow().is_none());
        assert!(!rows.set(0, 20.0));
        assert!(!rows.set(rows.len(), 12.0));
        assert!(rows.set(999_999, 44.25));
        assert_eq!(rows.total(), 20_500_023.75);
        assert_eq!(rows.top(999_999), 20_499_979.5);
        assert_eq!(rows.row_at(20_499_979.49), 999_998);
        assert_eq!(rows.row_at(20_499_979.5), 999_999);
        assert_eq!(rows.row_at(rows.total()), rows.len());
        assert!(rows.set(999_999, f32::NAN));
        assert!(rows.root.borrow().is_none());
        assert_eq!(rows.top(usize::MAX), 20_499_999.5);
    }

    #[test]
    fn odd_ranges_and_gaps_agree_with_a_linear_scan_after_changes() {
        let rows = RowHeights::with_gap(103, 13.5, 1.25);
        let mut heights = vec![13.5; rows.len()];
        let mut seed = 41_u32;
        for _ in 0..500 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let at = seed as usize % rows.len();
            let value = (seed >> 23) as f32 * 0.25;
            heights[at] = f64::from(value.max(1.0));
            rows.set(at, value);
            let mut y = 0.0;
            for (i, &h) in heights.iter().enumerate() {
                assert_eq!(rows.top(i), y);
                assert_eq!(rows.row_at(y), i);
                assert_eq!(rows.row_at(y + h - 0.25), i);
                if i + 1 < heights.len() {
                    assert_eq!(rows.row_at(y + h + 1.0), i);
                }
                y += h + 1.25;
            }
            assert_eq!(rows.total(), y - 1.25);
        }
    }

    fn mounted(rows: &RowHeights, scroll: &Scroll) -> Ui {
        let list = variable_list(rows.clone(), scroll.clone(), |i| text(format!("Row {i}")));
        let mut ui = Ui::new(list, Size::new(240.0, 120.0), Rc::new(FixedMeasurer));
        ui.update();
        ui
    }

    fn top(ui: &Ui, label: &str) -> f32 {
        let node = ui
            .semantics()
            .into_iter()
            .find(|n| n.semantics.label.as_deref() == Some(label))
            .unwrap();
        ui.bounds(node.id).unwrap().min.y
    }

    fn scene(ui: &Ui) -> Vec<(Point, Rect, Vec<Command>)> {
        let mut frame = Vec::new();
        ui.replay_all(|part| frame.push((part.origin, part.clip, part.commands.to_vec())));
        frame
    }

    #[test]
    fn a_million_variable_rows_build_only_the_view_and_the_margin() {
        let rows = RowHeights::new(1_000_000, 20.0);
        let scroll = Scroll::default();
        rows.set(8, 24.5);
        rows.set(900_000, 32.0);
        let mut ui = mounted(&rows, &scroll);
        assert!(ui.len() <= 11);
        assert!(scroll.scroll_to(rows.top(900_000) + 0.5));
        ui.update();
        assert!(ui.len() <= 15);
        assert!(ui.work().built <= 14);
        assert_eq!(top(&ui, "Row 900000"), -0.5);
        assert_eq!(top(&ui, "Row 900001"), 31.5);
        assert!(!rows.set(900_000, 32.0));
        assert!(ui.update().is_empty());
        assert_eq!(ui.work().laid_out, 0);
        rows.set(999_994, 99.0);
        assert!(ui.update().is_empty());
        assert_eq!(ui.work().painted, 0);
        assert_eq!(ui.work().built, 0);
        rows.set(900_000, 37.5);
        assert!(!ui.update().is_empty());
        assert_eq!(ui.work().built, 0);
        assert_eq!(ui.work().painted, 1);
        let partial = scene(&ui);
        assert_eq!(top(&ui, "Row 900001"), 37.0);
        ui.invalidate_all();
        ui.update();
        assert_eq!(scene(&ui), partial);
        assert_eq!(scene(&mounted(&rows, &scroll)), partial);
    }

    #[test]
    fn keys_step_between_actual_tops_and_the_end_clips_with_no_last_gap() {
        let rows = RowHeights::with_gap(100, 18.0, 2.0);
        rows.set(0, 35.5);
        rows.set(1, 10.0);
        let scroll = Scroll::default();
        let mut ui = mounted(&rows, &scroll);
        let list = ui.semantics().into_iter().find(|n| n.focusable).unwrap();
        assert_eq!(list.semantics.position, Some((0, 100)));
        ui.set_focus(Some(list.id));
        let press = |key| Event::Key {
            key,
            modifiers: Modifiers::NONE,
        };
        for (key, y) in [
            (Key::Down, 37.5),
            (Key::Down, 49.5),
            (Key::Up, 37.5),
            (Key::End, 1887.5),
        ] {
            assert!(ui.event(&press(key)));
            ui.update();
            assert_eq!(scroll.offset.get(), y);
        }
        let bottom = scene(&ui);
        assert_eq!(bottom.last().unwrap().0.y, 102.0);
        assert_eq!(scroll.content.get(), rows.total());
    }

    #[test]
    fn estimated_rows_match_fixed_ones_until_their_first_measurement() {
        let scroll = Scroll::default();
        let other = Scroll::default();
        let rows = RowHeights::with_gap(1_000_000, 20.25, 1.5);
        let mut measured = mounted(&rows, &scroll);
        let fixed = crate::view::list_with(1.5, 1_000_000_usize, 20.25, other.clone(), |i| {
            text(format!("Row {i}"))
        });
        let mut uniform = Ui::new(fixed, measured.size(), Rc::new(FixedMeasurer));
        uniform.update();
        for offset in [0.0, 0.25, 20.5, 21.75, 4_090_001.25, f64::MAX, 42.0] {
            scroll.scroll_to(offset);
            other.scroll_to(offset);
            measured.update();
            uniform.update();
            assert_eq!(measured.len(), uniform.len());
            assert_eq!(scene(&measured), scene(&uniform));
        }
    }

    #[test]
    fn empty_ranges_and_bad_measurements_stay_finite() {
        let empty = RowHeights::with_gap(0, f32::NAN, f32::INFINITY);
        assert!(empty.is_empty());
        assert_eq!(empty.row_at(f64::NAN), 0);
        assert_eq!(empty.total(), 0.0);
        assert!(!empty.set(0, 20.0));
        assert_eq!(mounted(&empty, &Scroll::default()).len(), 1);
        let rows = RowHeights::with_gap(2, 10.0, -1.0);
        rows.set(0, -100.0);
        assert_eq!(rows.total(), 11.0);
        assert_eq!(rows.row_at(f64::INFINITY), 2);
        assert_eq!(rows.row_at(f64::NAN), 0);
        assert_eq!(rows.row_at(-1.0), 0);
    }
}
