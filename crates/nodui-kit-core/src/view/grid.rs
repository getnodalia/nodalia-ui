//! Retained tables. Rows own their cell keys, so there is no flattened index.

use super::{
    Event, EventCx, Key, LayoutCx, MOST_ROWS, Role, RowHeights, Scroll, Semantics, Signal, View,
    Widget,
};
use crate::geometry::{Constraints, Point, Size};
use alloc::rc::Rc;
use core::ops::Range;

/// The sizes and scroll positions of one two-dimensional viewport.
/// Clones share both axes. The row and column counts are fixed.
#[derive(Clone)]
pub struct Grid {
    pub rows: RowHeights,
    /// The same sparse index used for heights, measured across instead of down.
    pub columns: RowHeights,
    pub x: Scroll,
    pub y: Scroll,
}

impl Grid {
    pub fn new(rows: RowHeights, columns: RowHeights) -> Self {
        Self {
            rows,
            columns,
            x: Scroll::default(),
            y: Scroll::default(),
        }
    }

    /// Bring a cell into view after layout. An oversized cell shows its start.
    /// Returns whether either axis moved. An invalid pair moves neither.
    pub fn show_cell(&self, row: usize, column: usize) -> bool {
        if row >= self.rows.len() || column >= self.columns.len() {
            return false;
        }
        let show = |scroll: &Scroll, index: usize, sizes: &RowHeights| {
            let (start, length) = sizes.geometry(index);
            let low = (start + f64::from(length) - scroll.view.get()).min(start);
            scroll.content.set(sizes.total());
            scroll.scroll_to(scroll.at().clamp(low, start))
        };
        let x = show(&self.x, column, &self.columns);
        let y = show(&self.y, row, &self.rows);
        x || y
    }
}

/// A table with explicit sizes and independent scrolling in both directions.
///
/// The builder receives zero-based row and column numbers. A cell keeps its
/// state until it leaves the mounted range. Keep edits in the app's model.
/// The grid retains a two-item margin and caps a frame at 1,000 items per
/// axis and 16,384 cells. Use sizes that fit the viewport within those limits.
///
/// ```
/// use nodui_kit_core::view::{Grid, RowHeights, grid, text};
/// let sheet = Grid::new(RowHeights::new(1_048_576, 22.0), RowHeights::new(16_384, 90.0));
/// sheet.columns.set(0, 144.0);
/// let table = grid(sheet.clone(), |row, col| text(format!("{row}, {col}")));
/// ```
pub fn grid(state: Grid, cell: impl Fn(usize, usize) -> View + 'static) -> View {
    View::new(
        Table {
            state,
            cell: Rc::new(cell),
            columns: Signal::new(Rc::default()),
        },
        Vec::new(),
    )
}

const MAX_CELLS: usize = 16_384;
const MARGIN: usize = 2;

type BuildCell = Rc<dyn Fn(usize, usize) -> View>;

#[derive(PartialEq)]
struct Column {
    key: u64,
    left: f32,
    width: f32,
}

// Compute the column coordinates once, even when many rows share them.
type Columns = Signal<Rc<Vec<Column>>>;

struct Table {
    state: Grid,
    cell: BuildCell,
    columns: Columns,
}

struct Row {
    index: usize,
    count: usize,
    cell: BuildCell,
    columns: Columns,
}

fn visible(sizes: &RowHeights, scroll: &Scroll, limit: usize) -> Range<usize> {
    let at = scroll.at();
    let end = at + scroll.view.get();
    let start = sizes.row_at(at).saturating_sub(MARGIN);
    let last = sizes.row_at(end);
    let stop = last
        .saturating_add(usize::from(sizes.top(last) < end))
        .saturating_add(MARGIN)
        .min(sizes.len());
    if end >= sizes.total() {
        start.max(stop.saturating_sub(limit))..stop
    } else {
        start..stop.min(start.saturating_add(limit))
    }
}

impl Widget for Table {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        let grid = &self.state;
        let extent = |max: f32, estimate: f32, count: f32| {
            if max.is_finite() {
                max
            } else {
                (estimate * count).min(f32::MAX)
            }
        };
        let size = constraints.constrain(Size::new(
            extent(constraints.max.width, grid.columns.estimate(), 12.0),
            extent(constraints.max.height, grid.rows.estimate(), 32.0),
        ));
        let empty = grid.rows.is_empty() || grid.columns.is_empty();
        grid.x.view.set(f64::from(size.width));
        grid.y.view.set(f64::from(size.height));
        grid.x
            .content
            .set(if empty { 0.0 } else { grid.columns.total() });
        grid.y
            .content
            .set(if empty { 0.0 } else { grid.rows.total() });
        if empty || size.width == 0.0 || size.height == 0.0 {
            self.columns.set(Rc::default());
            cx.set_children(&[], |_| super::empty());
            return size;
        }
        let rows = visible(&grid.rows, &grid.y, MOST_ROWS);
        let columns = visible(
            &grid.columns,
            &grid.x,
            MOST_ROWS.min(MAX_CELLS / rows.len().max(1)),
        );
        let x = grid.x.shown();
        let y = grid.y.shown();
        self.columns.set(Rc::new(
            columns
                .map(|index| {
                    let (left, width) = grid.columns.geometry(index);
                    Column {
                        key: index as u64,
                        left: (left - x) as f32,
                        width,
                    }
                })
                .collect(),
        ));
        let keys: Vec<_> = rows.clone().map(|row| row as u64).collect();
        cx.set_children(&keys, |key| {
            View::new(
                Row {
                    index: key as usize,
                    count: grid.rows.len(),
                    cell: Rc::clone(&self.cell),
                    columns: self.columns.clone(),
                },
                Vec::new(),
            )
        });
        for (child, row) in rows.enumerate() {
            let (top, height) = grid.rows.geometry(row);
            cx.layout_child(child, Constraints::tight(Size::new(size.width, height)));
            cx.place_child(child, Point::new(0.0, (top - y) as f32));
        }
        size
    }

    fn event(&mut self, cx: &mut EventCx, event: &Event) -> bool {
        let Grid {
            x,
            y,
            rows,
            columns,
        } = &self.state;
        if let Event::Key { key, modifiers } = event {
            return match key {
                Key::Left | Key::Right => x.step_item(columns, *key == Key::Right),
                Key::Up | Key::Down => y.step_item(rows, *key == Key::Down),
                Key::Home | Key::End => {
                    let at = if *key == Key::Home { 0.0 } else { f64::MAX };
                    let across = x.scroll_to(at);
                    let down = modifiers.command && y.scroll_to(at);
                    across || down
                }
                Key::PageUp | Key::PageDown if modifiers.shift => x.event(cx, event, 0.0),
                _ => y.event(cx, event, 0.0),
            };
        }
        // Neither call may short-circuit the other on diagonal motion or reveal.
        let across = x.axis_event(cx, event, 0.0, true);
        let down = y.event(cx, event, 0.0);
        across || down
    }

    fn semantics(&self) -> Option<Semantics> {
        let mut info = Semantics::new(Role::List);
        info.position = Some((0, self.state.rows.len()));
        Some(info)
    }

    fn accepts_horizontal_pan(&self) -> bool {
        self.state.x.end() > 0.0
    }

    fn clips(&self) -> bool {
        true
    }
    fn focusable(&self) -> bool {
        true
    }
}

impl Widget for Row {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        let columns = self.columns.get();
        let keys: Vec<_> = columns.iter().map(|column| column.key).collect();
        cx.set_children(&keys, |key| (self.cell)(self.index, key as usize));
        for (child, column) in columns.iter().enumerate() {
            let size = Size::new(column.width, constraints.max.height);
            cx.layout_child(child, Constraints::tight(size));
            cx.place_child(child, Point::new(column.left, 0.0));
        }
        constraints.max
    }

    fn semantics(&self) -> Option<Semantics> {
        let mut info = Semantics::new(Role::ListItem);
        info.position = Some((self.index, self.count));
        Some(info)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{Button, Modifiers, Pointer, PointerKind, WheelSource};
    use crate::geometry::Rect;
    use crate::scene::{Command, FixedMeasurer};
    use crate::tree::{NodeId, Ui};
    use crate::view::text;

    fn sheet() -> Grid {
        Grid::new(
            RowHeights::new(1_048_576, 20.0),
            RowHeights::new(16_384, 80.0),
        )
    }

    fn mount(state: &Grid, size: Size) -> Ui {
        let table = grid(state.clone(), |i, j| text(format!("{i}/{j}")));
        let mut ui = Ui::new(table, size, Rc::new(FixedMeasurer));
        ui.update();
        ui
    }

    fn frame(ui: &Ui) -> Vec<(Point, Rect, Vec<Command>)> {
        let mut result = Vec::new();
        ui.replay_all(|part| result.push((part.origin, part.clip, part.commands.to_vec())));
        result
    }

    fn id(ui: &Ui, label: &str) -> NodeId {
        ui.semantics()
            .into_iter()
            .find(|node| node.semantics.label.as_deref() == Some(label))
            .unwrap()
            .id
    }

    #[test]
    fn a_sheet_keeps_only_the_visible_cells_and_the_margin() {
        let state = sheet();
        let size = Size::new(320.0, 120.0);
        let mut ui = mount(&state, size);
        assert_eq!(ui.len(), 1 + 8 * (1 + 6));
        assert!(state.show_cell(900_000, 12_000));
        ui.update();
        assert_eq!(ui.len(), 1 + 10 * (1 + 8));
        assert_eq!(ui.work().built, 90);
        let same = id(&ui, "900000/12000");
        assert_eq!(ui.bounds(same).unwrap().min, Point::new(240.0, 100.0));
        assert!(!state.show_cell(900_000, 12_000));
        assert!(!state.show_cell(0, 16_384));
        assert!(!state.show_cell(1_048_576, 0));
        assert!(ui.update().is_empty());
        assert_eq!(ui.work().laid_out, 0);
        state.x.scroll_to(state.x.at() + 80.0);
        ui.update();
        assert_eq!(ui.work().built, 10);
        assert_eq!(id(&ui, "900000/12000"), same);
        assert_eq!(ui.bounds(same).unwrap().min, Point::new(160.0, 100.0));
        state.y.scroll_to(state.y.at() + 20.0);
        ui.update();
        assert_eq!(ui.work().built, 9);
        assert_eq!(id(&ui, "900000/12000"), same);
        assert_eq!(ui.bounds(same).unwrap().min, Point::new(160.0, 80.0));
        assert_eq!(frame(&ui), frame(&mount(&state, size)));
    }

    #[test]
    fn diagonal_wheel_and_keys_use_the_actual_widths_and_heights() {
        let state = Grid::new(
            RowHeights::with_gap(100, 20.0, 2.0),
            RowHeights::with_gap(200, 80.0, 1.0),
        );
        state.rows.set(0, 32.25);
        state.columns.set(0, 97.5);
        let mut ui = mount(&state, Size::new(180.0, 80.0));
        assert!(ui.event(&Event::Wheel {
            position: Point::new(5.0, 8.0),
            delta: Point::new(12.25, 4.5),
            source: WheelSource::Wheel,
        }));
        ui.update();
        assert_eq!(
            ui.bounds(id(&ui, "1/1")).unwrap().min,
            Point::new(86.25, 29.75)
        );
        let press = |key, modifiers| Event::Key { key, modifiers };
        for (key, x, y) in [
            (Key::Right, 98.5, 4.5),
            (Key::Down, 98.5, 34.25),
            (Key::Left, 0.0, 34.25),
            (Key::Up, 0.0, 0.0),
            (Key::PageDown, 0.0, 80.0),
        ] {
            assert!(ui.event(&press(key, Modifiers::NONE)));
            ui.update();
            assert_eq!((state.x.offset.get(), state.y.offset.get()), (x, y));
        }
        assert!(ui.event(&press(
            Key::PageDown,
            Modifiers {
                shift: true,
                ..Modifiers::NONE
            }
        )));
        assert_eq!(state.x.offset.get(), 180.0);
        assert!(ui.event(&press(
            Key::End,
            Modifiers {
                command: true,
                ..Modifiers::NONE
            }
        )));
        ui.update();
        assert_eq!(
            ui.bounds(id(&ui, "99/199")).unwrap().max,
            Point::new(180.0, 80.0)
        );
        assert_eq!(state.x.content.get(), 16_216.5);
        assert_eq!(state.y.content.get(), 2210.25);
    }

    #[test]
    fn sparse_changes_reuse_cells_and_match_a_fresh_layout() {
        let state = sheet();
        let mut ui = mount(&state, Size::new(270.0, 130.0));
        state.columns.set(5000, 211.0);
        state.rows.set(900_000, 56.0);
        assert!(ui.update().is_empty());
        assert_eq!((ui.work().built, ui.work().painted), (0, 0));
        let cell = id(&ui, "1/1");
        state.columns.set(0, 95.25);
        state.rows.set(0, 24.5);
        assert!(!ui.update().is_empty());
        assert_eq!(ui.work().built, 0);
        assert_eq!(ui.bounds(cell).unwrap().min, Point::new(95.25, 24.5));
        assert_eq!(frame(&ui), frame(&mount(&state, ui.size())));
        state.columns.set(1, 512.0);
        state.rows.set(1, 256.0);
        assert!(state.show_cell(1, 1));
        ui.update();
        assert_eq!(ui.bounds(cell).unwrap().min, Point::ZERO);
        assert_eq!(frame(&ui), frame(&mount(&state, ui.size())));
    }

    #[test]
    fn either_empty_axis_or_a_hidden_view_builds_no_cells() {
        for (rows, cols) in [(0, 17), (900_000, 0), (0, 0)] {
            let state = Grid::new(RowHeights::new(rows, 1.0), RowHeights::new(cols, 1.0));
            let ui = mount(&state, Size::new(300.0, 150.0));
            assert_eq!(ui.len(), 1);
            assert_eq!((state.x.content.get(), state.y.content.get()), (0.0, 0.0));
        }
        let state = sheet();
        let mut ui = mount(&state, Size::ZERO);
        assert_eq!(ui.len(), 1);
        ui.resize(Size::new(320.0, 120.0));
        ui.update();
        assert_eq!(ui.len(), 57);
        ui.resize(Size::new(320.0, 0.0));
        ui.update();
        assert_eq!(ui.len(), 1);
    }

    #[test]
    fn extreme_viewports_have_a_budget_and_can_still_reach_the_last_cell() {
        let state = Grid::new(
            RowHeights::new(1_000_000, 1.0),
            RowHeights::new(1_000_000, 1.0),
        );
        let built = Rc::new(core::cell::Cell::new(0));
        let last = Rc::new(core::cell::Cell::new((0, 0)));
        let table = grid(state.clone(), {
            let count = Rc::clone(&built);
            let end = Rc::clone(&last);
            move |row, col| {
                count.set(count.get() + 1);
                end.set((row, col));
                crate::view::empty()
            }
        });
        let mut ui = Ui::new(table, Size::new(4096.0, 2048.0), Rc::new(FixedMeasurer));
        ui.update();
        assert!((1..=MAX_CELLS).contains(&built.replace(0)));
        assert!(state.show_cell(999_999, 999_999));
        ui.update();
        assert!((1..=MAX_CELLS).contains(&built.get()));
        assert_eq!(last.get(), (999_999, 999_999));
    }

    #[test]
    fn a_changed_cell_repaints_alone_and_an_evicted_cell_unsubscribes() {
        let state = sheet();
        let value = Signal::new("one".to_owned());
        let table = grid(state.clone(), {
            let value = value.clone();
            move |i, j| {
                if (i, j) == (0, 0) {
                    text(value.clone())
                } else {
                    text("other")
                }
            }
        });
        let mut ui = Ui::new(table, Size::new(240.0, 80.0), Rc::new(FixedMeasurer));
        ui.update();
        let first = id(&ui, "one");
        value.set("two".to_owned());
        assert!(!ui.update().is_empty());
        assert_eq!(id(&ui, "two"), first);
        assert_eq!((ui.work().built, ui.work().painted), (0, 1));
        state.show_cell(10_000, 1000);
        ui.update();
        value.set("three".to_owned());
        assert!(ui.update().is_empty());
        assert_eq!((ui.work().laid_out, ui.work().painted), (0, 0));
        state.show_cell(0, 0);
        ui.update();
        assert_ne!(id(&ui, "three"), first);
    }

    fn finger(x: f32, y: f32) -> Pointer {
        Pointer {
            kind: PointerKind::Touch,
            ..Pointer::mouse(x, y)
        }
    }
    fn down(x: f32, y: f32) -> Event {
        Event::PointerDown {
            pointer: finger(x, y),
            button: Button::Primary,
        }
    }
    fn up(x: f32, y: f32) -> Event {
        Event::PointerUp {
            pointer: finger(x, y),
            button: Button::Primary,
        }
    }

    #[test]
    fn horizontal_touch_scrolls_the_grid_and_cancels_the_cell_press() {
        let state = sheet();
        let hits = Signal::new(0);
        let table = grid(state.clone(), {
            let hits = hits.clone();
            move |_, _| {
                let hits = hits.clone();
                crate::view::button("cell", move || hits.update(|n| *n += 1), |_| text("A"))
            }
        });
        let mut ui = Ui::new(table, Size::new(240.0, 100.0), Rc::new(FixedMeasurer));
        ui.update();
        assert!(ui.event(&down(60.0, 10.0)));
        ui.event(&Event::PointerMove(finger(58.0, 10.0)));
        assert!(ui.event(&up(58.0, 10.0)));
        assert_eq!(hits.get(), 1);
        assert!(ui.event(&down(60.0, 10.0)));
        assert!(ui.event(&Event::PointerMove(finger(32.0, 10.0))));
        assert!(ui.event(&up(32.0, 10.0)));
        ui.update();
        assert_eq!(state.x.offset.get(), 28.0);
        assert_eq!(state.y.offset.get(), 0.0);
        assert_eq!(hits.get(), 1);
        // No bounce, no motion and no accidental activation at the boundary.
        ui.set_outer_scroll(true);
        state.x.scroll_to(0.0);
        ui.update();
        ui.event(&down(30.0, 10.0));
        ui.event(&Event::PointerMove(finger(55.0, 10.0)));
        ui.event(&up(55.0, 10.0));
        assert_eq!(hits.get(), 1);
        assert_eq!(state.x.offset.get(), 0.0);
    }

    #[test]
    fn a_moving_grid_can_be_caught_and_a_vertical_list_does_not_take_a_sideways_swipe() {
        let state = sheet();
        let size = Size::new(320.0, 120.0);
        let mut ui = mount(&state, size);
        ui.tick(0.0);
        ui.event(&down(220.0, 72.0));
        ui.tick(0.04);
        assert!(ui.event(&Event::PointerMove(finger(148.0, 72.0))));
        assert_eq!(state.x.offset.get(), 72.0);
        ui.event(&up(148.0, 72.0));
        ui.tick(0.06);
        ui.update();
        let caught = state.x.offset.get();
        assert!(caught > 72.0);
        assert!(ui.event(&down(140.0, 72.0)));
        ui.tick(0.08);
        ui.update();
        assert_eq!(state.x.offset.get(), caught);
        ui.event(&up(140.0, 72.0));
        ui.tick(0.10);
        assert_eq!(state.x.offset.get(), caught);
        let scroll = Scroll::default();
        let list = crate::view::list(100_usize, 20.0, scroll.clone(), |_| text("row"));
        let mut ordinary = Ui::new(list, size, Rc::new(FixedMeasurer));
        ordinary.update();
        ordinary.event(&down(200.0, 80.0));
        ordinary.event(&Event::PointerMove(finger(90.0, 65.0)));
        ordinary.event(&up(90.0, 65.0));
        assert_eq!(scroll.offset.get(), 0.0);
    }

    #[test]
    fn scrolling_and_resizing_match_full_repaint_and_remount() {
        let state = Grid::new(
            RowHeights::with_gap(1_100_000, 23.25, 0.75),
            RowHeights::with_gap(2_000_000, 86.5, 1.5),
        );
        let mut ui = mount(&state, Size::new(230.0, 75.0));
        let mut seed = 49_u32;
        let mut next = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            seed
        };
        for i in 0..180 {
            let row = (next() as usize) % state.rows.len();
            let col = (next() as usize) % state.columns.len();
            state.rows.set(row, 10.0 + (next() % 203) as f32 * 0.25);
            state.columns.set(col, 66.0 + (next() % 191) as f32 * 0.25);
            state.show_cell(row, col);
            ui.resize(Size::new(
                88.0 + (next() % 248) as f32,
                17.0 + (next() % 118) as f32,
            ));
            ui.update();
            assert!(ui.len() < 150);
            let partial = frame(&ui);
            ui.invalidate_all();
            ui.update();
            assert_eq!(partial, frame(&ui), "redraw at step {i}");
            assert_eq!(
                partial,
                frame(&mount(&state, ui.size())),
                "remount at step {i}"
            );
            assert!(ui.update().is_empty());
            assert_eq!(ui.work().laid_out, 0);
        }
    }
}
