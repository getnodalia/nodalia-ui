//! Lists that ask the retained children how tall they are, at the actual width.

use core::ops::Range;

use super::{List, MOST_ROWS, Measurement, OVERSCAN, Rows, Scroll, View};
use crate::geometry::{Constraints, Point, Size};
use crate::reactive::untracked;
use crate::rows::RowHeights;
use crate::tree::LayoutCx;

/// A list of a fixed number of rows with heights determined by their contents.
///
/// Each mounted row takes the available width and its natural height (at least one
/// pixel). Unvisited rows use `estimate`. A width change forgets the old measurements.
/// The first visible row stays in place as rows above it are measured. At the end
/// of a scrolled list the bottom stays in view instead. The scrollbar's range is
/// approximate until all rows at this width have been seen.
///
/// ```
/// use nodui_kit_core::view::{Scroll, measured_list, text};
/// let list = measured_list(100_000, 24.0, 2.0, Scroll::default(), |i| {
///     text(format!("Message {i}\nSecond line"))
/// });
/// ```
pub fn measured_list(
    count: usize,
    estimate: f32,
    gap: f32,
    scroll: impl Into<Scroll>,
    row: impl Fn(usize) -> View + 'static,
) -> View {
    View::new(
        List {
            rows: Rows::Measured(
                RowHeights::with_gap(count, estimate, gap),
                Measurement::Natural { width: None },
            ),
            row: Box::new(row),
            scroll: scroll.into(),
        },
        Vec::new(),
    )
}

struct Anchor {
    index: usize,
    inset: f64,
    bottom: bool,
}

impl Anchor {
    fn offset(&self, rows: &RowHeights, view: f64) -> f64 {
        let end = (rows.total() - view).max(0.0);
        if self.bottom {
            return end;
        }
        let (top, height) = rows.geometry(self.index);
        // Keep the text in view even if the old pixel now lands in a gap.
        let at = if self.inset < f64::from(height) {
            top + self.inset
        } else {
            top
        };
        at.clamp(0.0, end)
    }

    fn range(&self, rows: &RowHeights, view: f64) -> Range<usize> {
        let y = self.offset(rows, view);
        let first = rows.row_at(y).saturating_sub(OVERSCAN);
        let last = rows.row_at(y + view);
        let stop = last.saturating_add(usize::from(rows.top(last) < y + view));
        let end = stop.saturating_add(OVERSCAN).min(rows.len());
        if self.bottom {
            first.max(end.saturating_sub(MOST_ROWS))..end
        } else {
            first..end.min(first.saturating_add(MOST_ROWS))
        }
    }
}

fn mount(cx: &mut LayoutCx<'_>, range: Range<usize>, row: &dyn Fn(usize) -> View) {
    let keys: Vec<_> = range.map(|index| index as u64).collect();
    cx.set_children(&keys, |key| row(key as usize));
}

pub(super) fn layout(
    cx: &mut LayoutCx<'_>,
    size: Size,
    rows: &RowHeights,
    previous: &mut Option<f32>,
    scroll: &Scroll,
    row: &dyn Fn(usize) -> View,
) {
    let view = f64::from(size.height);
    let at = untracked(|| scroll.offset.get()).max(0.0);
    // Private height updates are already reflected in this pass. Each child
    // tracks its own dependencies inside layout_child.
    let (offset, visible) = untracked(|| {
        let old_view = if previous.is_some() {
            scroll.view.get()
        } else {
            view
        };
        let mut index = rows.row_at(at).min(rows.len().saturating_sub(1));
        let (top, height) = rows.geometry(index);
        if at >= top + f64::from(height) && index + 1 < rows.len() {
            // A gap belongs visually to the row just below it.
            index += 1;
        }
        let anchor = Anchor {
            index,
            inset: at - rows.top(index),
            bottom: at > 0.0 && at >= rows.total() - old_view,
        };
        if previous
            .replace(size.width)
            .is_some_and(|w| w != size.width)
        {
            rows.clear_measurements();
        }
        let limits = Constraints {
            min: Size::new(size.width, 1.0),
            max: Size::new(size.width, f32::INFINITY),
        };
        let mut range = anchor.range(rows, view);
        // Avoid building a screenful of one-pixel estimates before seeing any
        // real rows. Keep previously mounted rows available on an unchanged view.
        let budget = cx.child_count().max(24);
        if range.len() > budget {
            if anchor.bottom {
                range.start = range.end - budget;
            } else {
                range.end = range.start + budget;
            }
        }
        loop {
            mount(cx, range.clone(), row);
            for (child, i) in range.clone().enumerate() {
                rows.set(i, cx.layout_child(child, limits).height);
            }
            let needed = anchor.range(rows, view);
            if needed.start >= range.start && needed.end <= range.end {
                if needed != range {
                    mount(cx, needed.clone(), row);
                }
                break (anchor.offset(rows, view), needed);
            }
            // Geometric expansion bounds the number of reconciliation rounds
            // when the estimate was much too tall. Reused children stay cached.
            if range.len() == MOST_ROWS {
                break (anchor.offset(rows, view), range);
            }
            let step = (range.len() / 2).max(OVERSCAN);
            if needed.start < range.start {
                let left = if rows.top(range.start) > anchor.offset(rows, view) {
                    step.max(range.start - needed.start)
                } else {
                    range.start - needed.start
                };
                range.start = range
                    .start
                    .saturating_sub(left.min(MOST_ROWS - range.len()));
            }
            if needed.end > range.end {
                let right = if rows.top(range.end) < anchor.offset(rows, view) + view {
                    step.max(needed.end - range.end)
                } else {
                    needed.end - range.end
                };
                range.end = range
                    .end
                    .saturating_add(right.min(MOST_ROWS - range.len()))
                    .min(rows.len());
            }
        }
    });
    scroll.content.set(rows.total());
    scroll.view.set(view);
    scroll.offset.set(offset);
    let shown = scroll.shown();
    for (child, index) in visible.enumerate() {
        cx.place_child(child, Point::new(0.0, (rows.top(index) - shown) as f32));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reactive::Signal;
    use crate::scene::{Command, FixedMeasurer};
    use crate::tree::Ui;
    use crate::view::text;
    use alloc::rc::Rc;

    fn mount_list(view: View, size: Size) -> Ui {
        let mut ui = Ui::new(view, size, Rc::new(FixedMeasurer));
        ui.update();
        ui
    }

    fn lines(ui: &Ui) -> Vec<(String, f32, f32)> {
        let mut visible = Vec::new();
        ui.replay_all(|part| {
            for cmd in part.commands {
                if let Command::Text { text, rect, .. } = cmd
                    && part.origin.y + rect.max.y > part.clip.min.y
                    && part.origin.y + rect.min.y < part.clip.max.y
                {
                    visible.push((text.to_string(), part.origin.y, rect.height()));
                }
            }
        });
        visible
    }

    #[test]
    fn text_reflows_and_later_rows_move_in_the_same_frame() {
        let scroll = Scroll::default();
        let copy = scroll.clone();
        let build = |width| {
            let view = measured_list(3, 10.0, 2.0, copy.clone(), |i| {
                text("x".repeat(5 * (i + 1)))
            });
            mount_list(view, Size::new(width, 180.0))
        };
        let mut ui = build(70.0);
        assert_eq!(scroll.content.get(), 74.0);
        assert_eq!(lines(&ui)[2].1, 39.0);
        ui.resize(Size::new(35.0, 180.0));
        ui.update();
        assert_eq!(scroll.content.get(), 109.0);
        assert_eq!(lines(&ui)[2].1, 56.5);
        assert_eq!(ui.work().built, 0);
        assert_eq!(lines(&ui), lines(&build(35.0)));
        assert!(ui.update().is_empty());
        assert_eq!(ui.work().laid_out, 0);
    }

    #[test]
    fn changing_an_earlier_row_preserves_the_reader_and_the_bottom() {
        let scroll = Scroll::default();
        let changed = Signal::new(false);
        let list = measured_list(100, 17.5, 0.0, scroll.clone(), {
            let changed = changed.clone();
            move |i| {
                let changed = changed.clone();
                text(move || {
                    if i == 8 && changed.get() {
                        "Long\nSecond\nThird".into()
                    } else {
                        format!("Item {i}")
                    }
                })
            }
        });
        let mut ui = mount_list(list, Size::new(150.0, 90.0));
        scroll.scroll_to(177.5);
        ui.update();
        let before = lines(&ui);
        assert_eq!(before[0], ("Item 10".into(), -2.5, 17.5));
        changed.set(true);
        assert!(ui.update().is_empty());
        assert_eq!(scroll.offset.get(), 212.5);
        assert_eq!(ui.work().built, 0);
        assert_eq!(lines(&ui), before);
        scroll.scroll_to(f64::MAX);
        ui.update();
        let end = lines(&ui);
        assert_eq!(end.last().unwrap().1, 72.5);
        ui.resize(Size::new(21.0, 120.0));
        ui.update();
        let (_, y, h) = *lines(&ui).last().unwrap();
        assert_eq!(y + h, 120.0);
        assert_eq!(scroll.offset.get() + 120.0, scroll.content.get());
    }

    #[test]
    fn an_inset_that_becomes_a_gap_does_not_skip_the_shortened_row() {
        let scroll = Scroll::default();
        let short = Signal::new(false);
        let list = measured_list(100, 17.5, 1.5, scroll.clone(), {
            let short = short.clone();
            move |i| {
                let short = short.clone();
                text(move || {
                    if i == 0 && !short.get() {
                        "First\nSecond".into()
                    } else {
                        format!("Row {i}")
                    }
                })
            }
        });
        let mut ui = mount_list(list, Size::new(150.0, 90.0));
        scroll.scroll_to(18.0);
        ui.update();
        assert_eq!(lines(&ui)[0].1, -18.0);
        short.set(true);
        ui.update();
        assert_eq!(lines(&ui)[0], ("Row 0".into(), 0.0, 17.5));
        scroll.scroll_to(18.0);
        ui.update();
        assert_eq!(lines(&ui)[0], ("Row 1".into(), 1.0, 17.5));
        short.set(false);
        ui.update();
        assert_eq!(lines(&ui)[0], ("Row 1".into(), 1.0, 17.5));
    }

    #[test]
    fn wildly_wrong_estimates_still_cover_a_large_jump_in_one_update() {
        for estimate in [1.0, 17.5, 1_000.0] {
            let scroll = Scroll::default();
            let list = measured_list(100_000_000, estimate, 0.0, scroll.clone(), |i| {
                text(format!("Row {i}"))
            });
            let mut ui = mount_list(list, Size::new(240.0, 525.0));
            for target in [scroll.content.get() * 0.9, f64::MAX, 0.0] {
                scroll.scroll_to(target);
                ui.update();
                let rows = lines(&ui);
                assert!(rows[0].1 <= 0.0);
                assert!(rows.last().unwrap().1 + 17.5 >= 525.0);
                assert!(ui.len() <= 40);
                assert!(ui.work().built <= 65);
                let visible = lines(&ui);
                ui.invalidate_all();
                ui.update();
                assert_eq!(lines(&ui), visible);
                assert!(ui.update().is_empty());
                assert_eq!(ui.work().laid_out, 0);
            }
        }
    }

    #[test]
    fn scrolling_resizing_and_editing_keep_the_view_covered() {
        let count = 100_000_000;
        for estimate in [1.0, 17.5, 83.0, 1750.0] {
            let scroll = Scroll::default();
            let change = Signal::new(0_usize);
            let list = measured_list(count, estimate, 1.5, scroll.clone(), {
                let body = change.clone();
                move |i| {
                    let body = body.clone();
                    text(move || format!("{i} {}", "x".repeat((i * 3 + body.get()) % 91)))
                }
            });
            let mut ui = mount_list(list, Size::new(320.0, 240.0));
            let mut seed = 42_139_085_u64;
            let mut next = || {
                seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                seed >> 32
            };
            for step in 0..1250 {
                let before = lines(&ui);
                let old = scroll.offset.get();
                let bottom = scroll.content.get() - f64::from(ui.size().height);
                let pinned = old > 0.0 && old >= bottom;
                let op = next() % 10;
                match op {
                    0 => {
                        scroll.scroll_to(0.0);
                    }
                    1 => {
                        scroll.scroll_to(f64::MAX);
                    }
                    2 | 3 => {
                        let fraction = (next() % 1_000_000) as f64 / 1e6;
                        scroll.scroll_to(fraction * scroll.content.get());
                    }
                    4 | 5 => {
                        let width = (next() % 405 + 70) as f32;
                        let height = (next() % 705 + 52) as f32;
                        ui.resize(Size::new(width, height));
                    }
                    6 | 7 => {
                        change.set(next() as usize % 91);
                    }
                    8 => {
                        scroll.scroll_to(old + (next() % 2400) as f64 / 4.0 - 300.0);
                    }
                    _ => {}
                }
                ui.update();
                let frame = lines(&ui);
                let first = &frame[0];
                let last = frame.last().unwrap();
                assert!(first.1 <= 1.5);
                assert!(last.1 + last.2 + 1.5 >= ui.size().height);
                let index = |s: &str| s.split_once(' ').unwrap().0.parse::<usize>().unwrap();
                for pair in frame.windows(2) {
                    assert_eq!(index(&pair[0].0) + 1, index(&pair[1].0));
                    let distance = pair[1].1 - pair[0].1;
                    assert!((distance - pair[0].2 - 1.5).abs() < 0.00025);
                }
                let reflow = (4..8).contains(&op);
                let end = scroll.content.get() - f64::from(ui.size().height);
                if op == 1 || (pinned && reflow) {
                    assert_eq!(index(&last.0), count - 1);
                    assert_eq!(last.1 + last.2, ui.size().height);
                } else if reflow && before[0].1 <= 0.0 && scroll.offset.get() < end {
                    assert_eq!(index(&first.0), index(&before[0].0));
                }
                if step % 5 == 1 {
                    ui.invalidate_all();
                    ui.update();
                    assert_eq!(lines(&ui), frame);
                }
                assert!(ui.update().is_empty());
                assert_eq!(ui.work().laid_out, 0);
            }
        }
    }
}
