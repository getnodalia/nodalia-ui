//! Retained tables. Rows own their cell keys, so there is no flattened index.

use super::{
    Event, EventCx, Key, LayoutCx, MOST_ROWS, Role, RowHeights, Scroll, Semantics, Signal, View,
    Widget,
};
use crate::event::Cursor;
use crate::geometry::{Constraints, Point, Size};
use alloc::rc::Rc;
use core::ops::Range;

mod headers;
pub use headers::grid_with_headers;
mod edit;
mod merge;
use merge::Merged;
mod selection;
pub use selection::{CellRange, GridSelection};

/// The sizes and scroll positions of one two-dimensional viewport.
/// Clones share both axes. The row and column counts are fixed.
#[derive(Clone)]
pub struct Grid {
    pub rows: RowHeights,
    /// The same sparse index used for heights, measured across instead of down.
    pub columns: RowHeights,
    pub x: Scroll,
    pub y: Scroll,
    /// Leading rows and columns that do not scroll.
    frozen: (usize, usize),
    merges: Merged,
    /// Whether headings can be dragged by their edges.
    resizable: bool,
}

impl Grid {
    pub fn new(rows: RowHeights, columns: RowHeights) -> Self {
        Self {
            rows,
            columns,
            x: Scroll::default(),
            y: Scroll::default(),
            frozen: (0, 0),
            merges: Signal::new(Rc::default()),
            resizable: false,
        }
    }

    /// Keep the first `rows` rows and `columns` columns in place, as a spreadsheet's frozen
    /// panes. Set it before building the table; at most [`MAX_FROZEN`] of each stay put.
    #[must_use]
    pub fn frozen(mut self, rows: usize, columns: usize) -> Self {
        self.frozen = (
            rows.min(MAX_FROZEN).min(self.rows.len()),
            columns.min(MAX_FROZEN).min(self.columns.len()),
        );
        self
    }

    /// Let a drag on the edge between two headings change the size of the one before it. Set it before
    /// building the table.
    #[must_use]
    pub fn resizable(mut self) -> Self {
        self.resizable = true;
        self
    }

    /// The row and column sizes that scroll, after the frozen ones.
    fn scrolled(&self) -> (RowHeights, RowHeights) {
        (
            self.rows.window(self.frozen.0, usize::MAX),
            self.columns.window(self.frozen.1, usize::MAX),
        )
    }

    /// How much of the viewport the frozen items take from its start, with the gap after them.
    fn covered(&self) -> (f64, f64) {
        let across = self.columns.top(self.frozen.1);
        let down = self.rows.top(self.frozen.0);
        (
            if self.frozen.1 == 0 { 0.0 } else { across },
            if self.frozen.0 == 0 { 0.0 } else { down },
        )
    }

    fn size(&self, constraints: Constraints, bands: Size) -> Size {
        let extent = |max: f32, estimate: f32, count: f32, band: f32| {
            if max.is_finite() {
                max
            } else {
                (estimate * count + band).min(f32::MAX)
            }
        };
        constraints.constrain(Size::new(
            extent(
                constraints.max.width,
                self.columns.estimate(),
                12.0,
                bands.width,
            ),
            extent(
                constraints.max.height,
                self.rows.estimate(),
                32.0,
                bands.height,
            ),
        ))
    }

    /// The scrolled rows and columns to mount, numbered in the whole table.
    fn ranges(&self) -> (Range<usize>, Range<usize>) {
        let (down, across) = self.scrolled();
        let rows = visible(&down, &self.y, MOST_ROWS);
        let columns = visible(
            &across,
            &self.x,
            MOST_ROWS.min(MAX_CELLS / (rows.len() + self.frozen.0).max(1)),
        );
        let (first_row, first_column) = self.frozen;
        (
            rows.start + first_row..rows.end + first_row,
            columns.start + first_column..columns.end + first_column,
        )
    }

    fn input(&self, cx: &mut EventCx, event: &Event) -> bool {
        let (x, y) = (&self.x, &self.y);
        let (rows, columns) = &self.scrolled();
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

    /// Bring a cell into view after layout. An oversized cell shows its start.
    /// Returns whether either axis moved. An invalid pair moves neither.
    pub fn show_cell(&self, row: usize, column: usize) -> bool {
        if row >= self.rows.len() || column >= self.columns.len() {
            return false;
        }
        let (row_span, column_span) = self
            .merged(row, column)
            .unwrap_or((row..=row, column..=column));
        let show = |scroll: &Scroll, first: usize, last: usize, sizes: &RowHeights| {
            let (start, _) = sizes.geometry(first);
            let (end, height) = sizes.geometry(last);
            let length = (end - start) as f32 + height;
            let low = (start + f64::from(length) - scroll.view.get()).min(start);
            scroll.content.set(sizes.total());
            scroll.scroll_to(scroll.at().clamp(low, start))
        };
        let (rows, columns) = self.scrolled();
        // A frozen row or column is in view already.
        let x = column_span
            .end()
            .checked_sub(self.frozen.1)
            .is_some_and(|last| {
                let first = column_span.start().saturating_sub(self.frozen.1);
                show(&self.x, first, last, &columns)
            });
        let y = row_span
            .end()
            .checked_sub(self.frozen.0)
            .is_some_and(|last| {
                let first = row_span.start().saturating_sub(self.frozen.0);
                show(&self.y, first, last, &rows)
            });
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
    table(state, cell, None)
}

fn table(
    state: Grid,
    cell: impl Fn(usize, usize) -> View + 'static,
    input: Option<Box<selection::Input>>,
) -> View {
    let cell: BuildCell = Rc::new(cell);
    let editor = input.as_ref().and_then(|input| input.editor());
    let pane = |part| {
        View::new(
            Pane {
                state: state.clone(),
                part,
                cell: Rc::clone(&cell),
                columns: Signal::new(Rc::default()),
                editor: editor.clone(),
            },
            Vec::new(),
        )
    };
    // The scrolled pane comes first: the frozen ones are drawn and hit over it.
    let mut parts = vec![Part::default()];
    let (rows, columns) = state.frozen;
    if rows > 0 {
        parts.push(Part {
            top: true,
            left: false,
        });
    }
    if columns > 0 {
        parts.push(Part {
            top: false,
            left: true,
        });
    }
    if rows > 0 && columns > 0 {
        parts.push(Part {
            top: true,
            left: true,
        });
    }
    // With nothing frozen the body is its own pane, one node less.
    let (body, panes) = if parts.len() == 1 {
        let whole = Pane {
            state: state.clone(),
            part: Part::default(),
            cell: Rc::clone(&cell),
            columns: Signal::new(Rc::default()),
            editor: editor.clone(),
        };
        (Some(whole), Vec::new())
    } else {
        (None, parts.iter().map(|&part| pane(part)).collect())
    };
    View::new(
        Table {
            state,
            input,
            body,
            parts,
        },
        panes,
    )
}

const MAX_CELLS: usize = 16_384;
/// The most rows or columns a grid keeps frozen.
pub const MAX_FROZEN: usize = 100;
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

/// Which frozen bands a pane belongs to. Neither is the part that scrolls.
#[derive(Clone, Copy, Default)]
struct Part {
    top: bool,
    left: bool,
}

/// The whole body: it takes the input and lays its panes out.
struct Table {
    state: Grid,
    input: Option<Box<selection::Input>>,
    /// The only pane, when nothing is frozen.
    body: Option<Pane>,
    /// Otherwise, the frozen bands each child is.
    parts: Vec<Part>,
}

struct Pane {
    state: Grid,
    part: Part,
    cell: BuildCell,
    columns: Columns,
    editor: Option<selection::GridEditor>,
}

struct Row {
    index: usize,
    count: usize,
    cell: BuildCell,
    columns: Columns,
    merges: Merged,
}

/// Marks the key of a cell a merge covers, so that unmerging builds it anew.
const COVERED: u64 = 1 << 63;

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
        let size = grid.size(constraints, Size::ZERO);
        let empty = grid.rows.is_empty() || grid.columns.is_empty();
        let (rows, columns) = grid.scrolled();
        let (across, down) = grid.covered();
        let across = (across as f32).min(size.width);
        let down = (down as f32).min(size.height);
        grid.x.view.set(f64::from(size.width - across));
        grid.y.view.set(f64::from(size.height - down));
        grid.x
            .content
            .set(if empty { 0.0 } else { columns.total() });
        grid.y.content.set(if empty { 0.0 } else { rows.total() });
        if let Some(body) = &mut self.body {
            body.layout(cx, Constraints::tight(size));
            return size;
        }
        for (child, part) in self.parts.iter().enumerate() {
            let (left, width) = if part.left {
                (0.0, across)
            } else {
                (across, size.width - across)
            };
            let (top, height) = if part.top {
                (0.0, down)
            } else {
                (down, size.height - down)
            };
            cx.layout_child(child, Constraints::tight(Size::new(width, height)));
            cx.place_child(child, Point::new(left, top));
        }
        size
    }

    fn event(&mut self, cx: &mut EventCx, event: &Event) -> bool {
        if let Some(input) = &mut self.input {
            if matches!(event, Event::Key { modifiers, .. } if modifiers.alt || modifiers.control) {
                return false;
            }
            // While a cell is written, what its field leaves over scrolls nothing.
            if input.is_editing() && matches!(event, Event::Key { .. }) {
                return input.event(cx, event);
            }
            if input.event(cx, event) {
                return true;
            }
        }
        self.state.input(cx, event)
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
    fn cursor(&self) -> Option<Cursor> {
        self.input.as_ref()?.cursor()
    }
    fn focusable(&self) -> bool {
        true
    }
}

impl Widget for Pane {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        let grid = &self.state;
        let size = constraints.max;
        if grid.rows.is_empty()
            || grid.columns.is_empty()
            || size.width == 0.0
            || size.height == 0.0
        {
            self.columns.set(Rc::default());
            cx.set_children(&[], |_| super::empty());
            return size;
        }
        let (scrolled_rows, scrolled_columns) = grid.ranges();
        let (rows, y) = if self.part.top {
            (0..grid.frozen.0, 0.0)
        } else {
            (scrolled_rows, grid.covered().1 + grid.y.shown())
        };
        let (columns, x) = if self.part.left {
            (0..grid.frozen.1, 0.0)
        } else {
            (scrolled_columns, grid.covered().0 + grid.x.shown())
        };
        self.columns.set(Rc::new(
            columns
                .clone()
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
        let merged = if rows.is_empty() || columns.is_empty() {
            Vec::new()
        } else {
            self.state.merges.get().within(&rows, &columns)
        };
        let row_count = rows.len();
        // The cell being written stays mounted wherever it has scrolled to.
        let editing = self.editor.as_ref().and_then(|editor| {
            let (row, column) = editor.cell()?;
            let here = (row < grid.frozen.0) == self.part.top
                && (column < grid.frozen.1) == self.part.left;
            here.then_some((row, column))
        });
        let mut keys: Vec<_> = rows.clone().map(|row| row as u64).collect();
        keys.extend(
            merged
                .iter()
                .map(|area| merge::key(area.rows.0, area.columns.0)),
        );
        if let Some((row, column)) = editing {
            keys.push(edit::key(row, column));
        }
        cx.set_children(&keys, |key| {
            if key & edit::KEY != 0
                && key & COVERED == 0
                && let Some(editor) = &self.editor
            {
                return edit::view(editor);
            }
            if key & COVERED != 0 {
                let (row, column) = merge::anchor(key);
                return (self.cell)(row, column);
            }
            View::new(
                Row {
                    index: key as usize,
                    count: grid.rows.len(),
                    cell: Rc::clone(&self.cell),
                    columns: self.columns.clone(),
                    merges: grid.merges.clone(),
                },
                Vec::new(),
            )
        });
        for (child, row) in rows.enumerate() {
            let (top, height) = grid.rows.geometry(row);
            cx.layout_child(child, Constraints::tight(Size::new(size.width, height)));
            cx.place_child(child, Point::new(0.0, (top - y) as f32));
        }
        // Merged cells come after the rows, so they are drawn and hit over them.
        for (child, area) in merged.iter().enumerate() {
            let child = child + row_count;
            let (left, top, merged_size) = grid.area(area);
            cx.layout_child(child, Constraints::tight(merged_size));
            cx.place_child(child, Point::new((left - x) as f32, (top - y) as f32));
        }
        if let Some((row, column)) = editing {
            let child = row_count + merged.len();
            let area = grid.merges.get().at(row, column).unwrap_or(merge::Area {
                rows: (row, row),
                columns: (column, column),
            });
            let (left, top, editor_size) = grid.area(&area);
            cx.layout_child(child, Constraints::tight(editor_size));
            cx.place_child(child, Point::new((left - x) as f32, (top - y) as f32));
        }
        size
    }

    fn clips(&self) -> bool {
        true
    }
}

impl Widget for Row {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        let columns = self.columns.get();
        let merges = self.merges.get();
        let keys: Vec<_> = columns
            .iter()
            .map(|column| {
                if merges.at(self.index, column.key as usize).is_some() {
                    column.key | COVERED
                } else {
                    column.key
                }
            })
            .collect();
        cx.set_children(&keys, |key| {
            if key & COVERED != 0 {
                super::empty()
            } else {
                (self.cell)(self.index, key as usize)
            }
        });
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
    use crate::view::grid::headers::LEAST_SIZE;
    use crate::view::{empty, text};

    fn headed(state: &Grid, size: Size, bands: Size) -> Ui {
        let table = grid_with_headers(
            state.clone(),
            bands,
            text("corner"),
            |j| text(format!("column {j}")),
            |i| text(format!("row {i}")),
            |i, j| text(format!("{i}/{j}")),
        );
        let mut ui = Ui::new(table, size, Rc::new(FixedMeasurer));
        ui.update();
        ui
    }

    #[test]
    fn headings_follow_their_own_axis_and_recycle_with_the_cells() {
        let state = sheet();
        let size = Size::new(376.0, 144.0);
        let bands = Size::new(56.0, 24.0);
        let mut ui = headed(&state, size, bands);
        assert_eq!(ui.len(), 57 + 5 + 6 + 8);
        assert_eq!((state.x.view.get(), state.y.view.get()), (320.0, 120.0));
        let corner = id(&ui, "corner");
        assert!(state.show_cell(900_000, 12_000));
        ui.update();
        assert_eq!(ui.len(), 91 + 5 + 8 + 10);
        let row = id(&ui, "row 900000");
        let col = id(&ui, "column 12000");
        let cell = id(&ui, "900000/12000");
        assert_eq!(ui.bounds(cell).unwrap().min, Point::new(296.0, 124.0));
        state.x.scroll_to(state.x.at() + 80.0);
        ui.update();
        assert_eq!(ui.work().built, 11);
        state.y.scroll_to(state.y.at() + 20.0);
        ui.update();
        assert_eq!(ui.work().built, 10);
        assert_eq!(ui.bounds(cell).unwrap().min, Point::new(216.0, 104.0));
        assert_eq!(ui.bounds(col).unwrap().min, Point::new(216.0, 0.0));
        assert_eq!(ui.bounds(row).unwrap().min, Point::new(0.0, 104.0));
        assert_eq!(ui.hit(Point::new(5.0, 4.0)), Some(corner));
        assert_eq!(frame(&ui), frame(&headed(&state, size, bands)));
        assert!(ui.update().is_empty());
        assert_eq!(ui.work().laid_out, 0);
    }

    #[test]
    fn a_wheel_on_a_heading_preserves_fractional_alignment_and_clips_the_corner() {
        let state = Grid::new(
            RowHeights::with_gap(100, 20.0, 1.25),
            RowHeights::with_gap(200, 80.0, 1.5),
        );
        let mut ui = headed(&state, Size::new(288.0, 115.0), Size::new(48.0, 24.0));
        state.rows.set(0, 33.25);
        state.columns.set(0, 95.75);
        ui.update();
        for position in [Point::new(78.0, 8.0), Point::new(5.0, 36.0)] {
            assert!(ui.event(&Event::Wheel {
                position,
                delta: Point::new(15.25, 4.75),
                source: WheelSource::Wheel,
            }));
            ui.update();
        }
        let at = |label| ui.bounds(id(&ui, label)).unwrap().min;
        assert_eq!(at("1/1"), Point::new(114.75, 49.0));
        assert_eq!(at("column 1"), Point::new(114.75, 0.0));
        assert_eq!(at("row 1"), Point::new(0.0, 49.0));
        for (x, y, label) in [
            (45.0, 18.0, "corner"),
            (55.0, 18.0, "column 0"),
            (45.0, 26.0, "row 0"),
            (55.0, 26.0, "0/0"),
        ] {
            assert_eq!(ui.hit(Point::new(x, y)), Some(id(&ui, label)));
        }
        let clipped = frame(&ui);
        ui.invalidate_all();
        ui.update();
        assert_eq!(clipped, frame(&ui));
    }

    #[test]
    fn a_touch_on_the_top_band_pans_the_table_once() {
        let state = sheet();
        let mut ui = headed(&state, Size::new(376.0, 144.0), Size::new(56.0, 24.0));
        ui.tick(0.0);
        ui.event(&down(240.0, 10.0));
        ui.tick(0.04);
        assert!(ui.event(&Event::PointerMove(finger(168.0, 10.0))));
        ui.update();
        assert_eq!(state.x.offset.get(), 72.0);
        assert_eq!(ui.bounds(id(&ui, "column 1")).unwrap().min.x, 64.0);
        assert_eq!(ui.bounds(id(&ui, "0/1")).unwrap().min.x, 64.0);
        ui.event(&up(168.0, 10.0));
        ui.tick(0.06);
        ui.update();
        assert!(state.x.offset.get() > 72.0);
        assert_eq!(
            ui.bounds(id(&ui, "column 1")).unwrap().min.x,
            ui.bounds(id(&ui, "0/1")).unwrap().min.x
        );
    }

    #[test]
    fn bands_hide_independently_and_release_cells_when_the_body_collapses() {
        let state = sheet();
        let full = Size::new(376.0, 144.0);
        let both = Size::new(56.0, 24.0);
        let mut ui = headed(&state, Size::ZERO, both);
        assert_eq!(ui.len(), 6);
        for size in [full, Size::new(50.0, 80.0), Size::new(360.0, 12.0), full] {
            ui.resize(size);
            ui.update();
            assert_eq!(frame(&ui), frame(&headed(&state, size, both)));
            assert_eq!(ui.len(), if size == full { 76 } else { 6 });
        }
        let plain = headed(&state, full, Size::new(-1.0, f32::NAN));
        assert_eq!(frame(&plain), frame(&mount(&state, full)));
        let top = headed(&state, full, Size::new(0.0, 24.0));
        assert_eq!(top.hit(Point::new(4.0, 5.0)), Some(id(&top, "column 0")));
        let left = headed(&state, full, Size::new(56.0, 0.0));
        assert_eq!(left.hit(Point::new(4.0, 5.0)), Some(id(&left, "row 0")));
        let empty = Grid::new(RowHeights::new(0, 12.0), RowHeights::new(5, 90.0));
        assert_eq!(headed(&empty, full, both).len(), 6);
    }

    #[test]
    fn header_frames_match_after_resizes_and_sparse_edits() {
        let state = sheet();
        let bands = Size::new(52.5, 23.75);
        let mut ui = headed(&state, Size::new(240.0, 120.0), bands);
        for n in 0..128 {
            let row = n * 8191;
            let col = n * 127;
            state.rows.set(row, 18.25 + (n % 23) as f32);
            state.columns.set(col, 66.75 + (n % 47) as f32);
            state.show_cell(row, col);
            let size = Size::new(184.0 + (n % 99) as f32, 90.5 + (n % 61) as f32);
            ui.resize(size);
            ui.update();
            assert!(ui.len() < 160);
            let drawn = frame(&ui);
            ui.invalidate_all();
            ui.update();
            assert_eq!(drawn, frame(&ui), "redraw at step {n}");
            assert_eq!(
                drawn,
                frame(&headed(&state, size, bands)),
                "remount at step {n}"
            );
            assert!(ui.update().is_empty());
            assert_eq!(ui.work().laid_out, 0);
        }
    }

    fn selectable(selection: &GridSelection) -> Ui {
        let model = selection.clone();
        let body = selection.table(move |row, col| {
            let selected = model.selected(row, col);
            text(crate::reactive::Memo::new(move || {
                if selected.get() { "yes" } else { "no" }
            }))
        });
        let mut ui = Ui::new(body, Size::new(320.0, 120.0), Rc::new(FixedMeasurer));
        ui.update();
        ui
    }

    #[test]
    fn reversed_ranges_survive_eviction_and_invalid_requests_change_nothing() {
        let state = sheet();
        let selection = GridSelection::new(state.clone());
        let mut ui = selectable(&selection);
        assert!(selection.select(900_000, 12_000, false));
        ui.update();
        assert_eq!(ui.len(), 91);
        assert!(selection.select(2, 1, true));
        ui.update();
        let range = selection.current().unwrap();
        assert_eq!(range.rows(), 2..=900_000);
        assert_eq!(range.columns(), 1..=12_000);
        assert!(range.contains(320, 40));
        assert!(!range.contains(1, 40));
        let offset = (state.x.at(), state.y.at());
        assert!(!selection.select(usize::MAX, 10, true));
        assert!(!selection.select(7, 16_384, false));
        assert_eq!(selection.current(), Some(range));
        assert_eq!((state.x.at(), state.y.at()), offset);
        assert!(ui.update().is_empty());
        assert!(ui.len() < 120);
    }

    #[test]
    fn moving_the_active_cell_only_repaints_changed_membership() {
        let selection = GridSelection::new(sheet());
        let mut ui = selectable(&selection);
        let shift = Modifiers {
            shift: true,
            ..Modifiers::NONE
        };
        let press = |key, modifiers| Event::Key { key, modifiers };
        assert!(ui.event(&press(Key::Right, Modifiers::NONE)));
        ui.update();
        assert_eq!((ui.work().built, ui.work().painted), (0, 2));
        assert!(ui.event(&press(Key::Down, shift)));
        ui.update();
        assert_eq!((ui.work().built, ui.work().painted), (0, 1));
        assert_eq!(selection.current().unwrap().anchor, (0, 1));
        assert_eq!(selection.current().unwrap().active, (1, 1));
        assert!(ui.event(&press(Key::Escape, Modifiers::NONE)));
        ui.update();
        assert_eq!(ui.work().painted, 1);
        assert_eq!(selection.current().unwrap().anchor, (1, 1));
        assert!(!ui.event(&press(Key::Escape, Modifiers::NONE)));
        assert_eq!(frame(&ui), frame(&selectable(&selection)));
    }

    #[test]
    fn selecting_the_whole_sheet_keeps_the_view_in_place() {
        let state = sheet();
        state.rows.set(0, 80.0);
        let selection = GridSelection::new(state.clone());
        let mut ui = selectable(&selection);
        let command = Modifiers {
            command: true,
            ..Modifiers::NONE
        };
        let press = |key, modifiers| Event::Key { key, modifiers };
        assert!(ui.event(&press(Key::PageDown, Modifiers::NONE)));
        assert_eq!(selection.current().unwrap().active, (3, 0));
        ui.update();
        let before = state.y.at();
        let count = ui.len();
        assert!(ui.event(&press(Key::Character('a'), command)));
        ui.update();
        let last = (1_048_575, 16_383);
        assert_eq!(selection.current().unwrap().active, last);
        assert_eq!(selection.current().unwrap().anchor, (0, 0));
        assert_eq!(state.y.at(), before);
        assert_eq!(ui.len(), count);
        assert_eq!(ui.work().built, 0);
        assert!(ui.event(&press(Key::End, command)));
        ui.update();
        assert_eq!(selection.current().unwrap().anchor, last);
        assert_eq!(state.y.at(), state.y.end());
        assert_eq!(state.x.at(), state.x.end());
        assert!(ui.len() < 120);
        assert!(ui.event(&press(Key::Home, command)));
        assert_eq!((state.x.at(), state.y.at()), (0.0, 0.0));
    }

    #[test]
    fn headings_and_gaps_are_outside_the_range_and_mouse_drags_keep_the_anchor() {
        let grid = Grid::new(
            RowHeights::with_gap(100, 20.0, 4.0),
            RowHeights::with_gap(100, 80.0, 4.0),
        );
        let selection = GridSelection::new(grid);
        let table = selection.with_headers(
            Size::new(50.0, 25.0),
            text("corner"),
            |_| text("column"),
            |_| text("row"),
            |_, _| text("cell"),
        );
        let mut ui = Ui::new(table, Size::new(370.0, 145.0), Rc::new(FixedMeasurer));
        ui.update();
        let press = |x, y| Event::PointerDown {
            pointer: Pointer::mouse(x, y),
            button: Button::Primary,
        };
        assert!(!ui.event(&press(150.0, 10.0)));
        assert!(!ui.event(&press(132.0, 35.0)));
        assert!(!ui.event(&press(150.0, 47.0)));
        assert_eq!(selection.current().unwrap().active, (0, 0));
        assert!(ui.event(&press(150.0, 60.0)));
        assert!(ui.event(&Event::PointerMove(Pointer::mouse(235.0, 82.0))));
        assert!(ui.event(&Event::PointerUp {
            pointer: Pointer::mouse(235.0, 82.0),
            button: Button::Primary,
        }));
        assert_eq!(selection.current().unwrap().anchor, (1, 1));
        assert_eq!(selection.current().unwrap().active, (2, 2));
        assert!(ui.event(&Event::Key {
            key: Key::Right,
            modifiers: Modifiers::NONE,
        }));
        assert_eq!(selection.current().unwrap().active, (2, 3));
    }

    #[test]
    fn touch_taps_select_but_a_pan_cancels_the_tap() {
        let state = sheet();
        let selection = GridSelection::new(state.clone());
        let mut ui = selectable(&selection);
        ui.tick(0.0);
        assert!(ui.event(&down(94.0, 37.0)));
        assert_eq!(selection.current().unwrap().active, (0, 0));
        assert!(ui.event(&up(94.0, 37.0)));
        assert_eq!(selection.current().unwrap().active, (1, 1));
        assert!(ui.event(&down(225.0, 64.0)));
        ui.tick(0.04);
        assert!(ui.event(&Event::PointerMove(finger(145.0, 64.0))));
        ui.event(&up(145.0, 64.0));
        assert_eq!(state.x.at(), 80.0);
        assert_eq!(selection.current().unwrap().active, (1, 1));
    }

    #[test]
    fn empty_tables_have_no_active_cell() {
        for (rows, cols) in [(0, 1), (12, 0)] {
            let state = Grid::new(RowHeights::new(rows, 20.0), RowHeights::new(cols, 80.0));
            let selection = GridSelection::new(state);
            let mut ui = selectable(&selection);
            assert!(!selection.select(0, 0, true));
            ui.event(&Event::Key {
                key: Key::End,
                modifiers: Modifiers::NONE,
            });
            assert_eq!(selection.current(), None);
            assert_eq!(ui.len(), 1);
        }
    }

    fn mouse_down(x: f32, y: f32) -> Event {
        Event::PointerDown {
            pointer: Pointer::mouse(x, y),
            button: Button::Primary,
        }
    }

    fn drag(x: f32, y: f32) -> Event {
        Event::PointerMove(Pointer::mouse(x, y))
    }

    #[test]
    fn held_drag_scrolls_both_axes_then_releases_all_frame_requests() {
        let grid = sheet();
        let selection = GridSelection::new(grid.clone());
        let mut ui = selectable(&selection);
        ui.tick(0.0);
        assert!(ui.event(&mouse_down(90.0, 26.0)));
        assert!(ui.event(&drag(480.0, 240.0)));
        assert!(ui.wants_frame());
        let first = selection.current().unwrap();
        assert_eq!(first.anchor, (1, 1));
        assert_eq!(first.active, (5, 3));
        ui.tick(0.05);
        ui.update();
        assert_eq!((grid.x.at(), grid.y.at()), (80.0, 72.0));
        assert_eq!(selection.current().unwrap().active, (9, 4));
        ui.tick(0.10);
        ui.update();
        assert_eq!(selection.current().unwrap().active, (13, 5));
        assert_eq!(selection.current().unwrap().anchor, (1, 1));
        assert!(ui.event(&Event::PointerUp {
            pointer: Pointer::mouse(480.0, 240.0),
            button: Button::Primary,
        }));
        assert!(!ui.wants_frame());
        ui.tick(0.5);
        assert_eq!((grid.x.at(), grid.y.at()), (160.0, 144.0));
        assert_eq!(frame(&ui), frame(&selectable(&selection)));
    }

    #[test]
    fn dragging_back_over_the_headers_returns_to_the_first_cell_and_stops() {
        let grid = sheet();
        let selection = GridSelection::new(grid.clone());
        let view = selection.with_headers(
            Size::new(56.0, 24.0),
            text("corner"),
            |_| text("col"),
            |_| text("row"),
            |_, _| text("cell"),
        );
        let mut ui = Ui::new(view, Size::new(376.0, 144.0), Rc::new(FixedMeasurer));
        ui.update();
        grid.x.scroll_to(48.0);
        grid.y.scroll_to(20.0);
        ui.update();
        ui.tick(0.0);
        assert!(ui.event(&mouse_down(145.0, 60.0)));
        assert!(ui.event(&drag(8.0, 4.0)));
        for step in 1..=4 {
            ui.tick(f64::from(step) / 20.0);
            ui.update();
        }
        let range = selection.current().unwrap();
        assert_eq!(range.anchor, (2, 1));
        assert_eq!(range.active, (0, 0));
        assert_eq!((grid.x.at(), grid.y.at()), (0.0, 0.0));
        assert!(!ui.wants_frame());
    }

    #[test]
    fn reentry_cancellation_and_hidden_views_stop_edge_scrolling() {
        let grid = sheet();
        let selection = GridSelection::new(grid.clone());
        let mut ui = selectable(&selection);
        ui.tick(0.0);
        assert!(ui.event(&mouse_down(40.0, 25.0)));
        for at in [drag(200.0, 80.0), drag(f32::NAN, 4.0), Event::PointerCancel] {
            assert!(ui.event(&drag(420.0, 90.0)));
            assert!(ui.wants_frame());
            assert!(ui.event(&at));
            assert!(!ui.wants_frame());
        }
        assert!(ui.event(&mouse_down(10.0, 10.0)));
        assert!(ui.event(&drag(390.0, 180.0)));
        ui.resize(Size::ZERO);
        ui.update();
        ui.tick(0.1);
        assert_eq!((grid.x.at(), grid.y.at()), (0.0, 0.0));
        assert!(!ui.wants_frame());
    }

    #[test]
    fn a_stalled_tick_cannot_skip_a_sheet_and_a_finished_axis_stays_still() {
        let grid = Grid::new(RowHeights::new(8, 20.0), RowHeights::new(256, 80.0));
        let selection = GridSelection::new(grid.clone());
        let mut ui = selectable(&selection);
        ui.tick(0.0);
        assert!(ui.event(&mouse_down(10.0, 10.0)));
        assert!(ui.event(&drag(5000.0, 5000.0)));
        ui.tick(60.0);
        ui.update();
        assert_eq!((grid.x.at(), grid.y.at()), (80.0, 40.0));
        assert!(ui.wants_frame());
        ui.tick(90.0);
        ui.update();
        assert_eq!((grid.x.at(), grid.y.at()), (160.0, 40.0));
        assert_eq!(selection.current().unwrap().active, (7, 5));
        ui.event(&Event::Key {
            key: Key::Escape,
            modifiers: Modifiers::NONE,
        });
        assert!(!ui.wants_frame());
        assert_eq!(selection.current().unwrap().anchor, (7, 5));
    }

    #[test]
    fn dragging_with_a_pen_keeps_fractional_cells_and_gaps_aligned() {
        let grid = Grid::new(
            RowHeights::with_gap(1_000_000, 20.25, 1.5),
            RowHeights::with_gap(1_000_000, 60.5, 2.25),
        );
        let selection = GridSelection::new(grid.clone());
        let mut ui = selectable(&selection);
        let pen = |x, y| Pointer {
            kind: PointerKind::Pen,
            ..Pointer::mouse(x, y)
        };
        ui.tick(0.0);
        assert!(ui.event(&Event::PointerDown {
            pointer: pen(3.0, 5.0),
            button: Button::Primary
        }));
        assert!(ui.event(&Event::PointerMove(pen(425.0, 215.0))));
        for step in 1..=90 {
            ui.tick(f64::from(step) / 60.0);
            ui.update();
            let range = selection.current().unwrap();
            assert_eq!(range.anchor, (0, 0));
            assert_eq!(
                range.active.0,
                grid.rows.row_at((grid.y.at() + 120.0).next_down())
            );
            assert_eq!(
                range.active.1,
                grid.columns.row_at((grid.x.at() + 320.0).next_down())
            );
            assert!(ui.len() < 150);
            if step % 15 == 0 {
                assert_eq!(frame(&ui), frame(&selectable(&selection)));
            }
        }
        assert!(ui.event(&Event::PointerCancel));
        assert!(!ui.wants_frame());
    }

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
    fn dragging_the_edge_of_a_heading_resizes_that_column_or_row() {
        let state = sheet().resizable();
        let view = grid_with_headers(
            state.clone(),
            Size::new(56.0, 24.0),
            empty(),
            |_| empty(),
            |_| empty(),
            |_, _| empty(),
        );
        let mut ui = Ui::new(view, Size::new(400.0, 240.0), Rc::new(FixedMeasurer));
        ui.update();
        let width = |column| state.columns.top(column + 1) - state.columns.top(column);
        let height = |row| state.rows.top(row + 1) - state.rows.top(row);
        let drag = |ui: &mut Ui, from: (f32, f32), to: (f32, f32)| {
            ui.event(&mouse_down(from.0, from.1));
            ui.event(&Event::PointerMove(Pointer::mouse(to.0, to.1)));
            ui.event(&Event::PointerUp {
                pointer: Pointer::mouse(to.0, to.1),
                button: Button::Primary,
            });
            ui.update();
        };
        ui.event(&Event::PointerMove(Pointer::mouse(137.0, 12.0)));
        assert_eq!(ui.cursor(), Cursor::ResizeHorizontal);
        ui.event(&Event::PointerMove(Pointer::mouse(100.0, 12.0)));
        assert_eq!(ui.cursor(), Cursor::Default);
        drag(&mut ui, (134.0, 12.0), (164.0, 12.0));
        assert_eq!((width(0), width(1)), (110.0, 80.0));
        // The edge is where the column now ends.
        drag(&mut ui, (167.0, 12.0), (0.0, 12.0));
        assert_eq!(width(0), LEAST_SIZE);
        ui.event(&Event::PointerMove(Pointer::mouse(20.0, 43.0)));
        assert_eq!(ui.cursor(), Cursor::ResizeVertical);
        drag(&mut ui, (20.0, 45.0), (20.0, 55.0));
        assert_eq!((height(0), height(1)), (30.0, 20.0));
        ui.event(&mouse_down(20.0, 54.0));
        ui.event(&Event::PointerMove(Pointer::mouse(20.0, 90.0)));
        ui.event(&Event::PointerCancel);
        assert_eq!(height(0), 30.0, "a cancelled drag changes nothing");
    }

    #[test]
    fn pressing_a_heading_selects_its_whole_column_or_row() {
        let state = sheet().resizable();
        let selection = GridSelection::new(state.clone()).selecting_lines();
        let view = selection.with_headers(
            Size::new(56.0, 24.0),
            empty(),
            |_| empty(),
            |_| empty(),
            |_, _| empty(),
        );
        let mut ui = Ui::new(view, Size::new(400.0, 240.0), Rc::new(FixedMeasurer));
        ui.update();
        let bottom = state.rows.len() - 1;
        let right = state.columns.len() - 1;
        let press = |ui: &mut Ui, x: f32, y: f32, shift: bool| {
            let mut pointer = Pointer::mouse(x, y);
            pointer.modifiers.shift = shift;
            ui.event(&Event::PointerDown {
                pointer,
                button: Button::Primary,
            });
            ui.event(&Event::PointerUp {
                pointer,
                button: Button::Primary,
            });
            ui.update();
        };
        let range = || {
            let range = selection.current().unwrap();
            (range.anchor, range.active)
        };
        press(&mut ui, 180.0, 12.0, false);
        assert_eq!(range(), ((bottom, 1), (0, 1)), "a column");
        press(&mut ui, 260.0, 12.0, true);
        assert_eq!(range(), ((bottom, 1), (0, 2)), "and the next");
        press(&mut ui, 20.0, 74.0, false);
        assert_eq!(range(), ((2, right), (2, 0)), "a row");
        assert_eq!((state.x.at(), state.y.at()), (0.0, 0.0), "nothing moves");
        ui.event(&mouse_down(20.0, 54.0));
        ui.event(&Event::PointerMove(Pointer::mouse(20.0, 94.0)));
        ui.event(&Event::PointerUp {
            pointer: Pointer::mouse(20.0, 94.0),
            button: Button::Primary,
        });
        assert_eq!(range(), ((1, right), (3, 0)), "a drag takes several");
    }

    #[test]
    fn a_secondary_press_chooses_the_cell_unless_it_is_already_chosen() {
        let selection = GridSelection::new(sheet());
        let mut ui = selectable(&selection);
        let secondary = |ui: &mut Ui, x: f32, y: f32| {
            ui.event(&Event::PointerDown {
                pointer: Pointer::mouse(x, y),
                button: Button::Secondary,
            });
            ui.event(&Event::PointerUp {
                pointer: Pointer::mouse(x, y),
                button: Button::Secondary,
            });
        };
        assert!(selection.select(0, 0, false));
        assert!(selection.select(2, 2, true));
        secondary(&mut ui, 90.0, 26.0);
        let range = selection.current().unwrap();
        assert_eq!((range.anchor, range.active), ((0, 0), (2, 2)), "inside");
        secondary(&mut ui, 250.0, 90.0);
        let range = selection.current().unwrap();
        assert_eq!((range.anchor, range.active), ((4, 3), (4, 3)), "outside");
    }

    #[test]
    fn dragging_the_corner_of_the_selection_fills_along_one_axis() {
        let grid = sheet();
        let filled = Rc::new(core::cell::RefCell::new(Vec::new()));
        let log = Rc::clone(&filled);
        let selection = GridSelection::new(grid.clone())
            .fillable(move |from, to| log.borrow_mut().push((from, to)));
        let mut ui = selectable(&selection);
        let cell = |row: usize, column: usize| {
            let (left, width) = grid.columns.geometry(column);
            let (top, height) = grid.rows.geometry(row);
            (left as f32, top as f32, width, height)
        };
        let middle = |row, column| {
            let (x, y, width, height) = cell(row, column);
            (x + width / 2.0, y + height / 2.0)
        };
        let corner = |row, column| {
            let (x, y, width, height) = cell(row, column);
            (x + width, y + height)
        };
        let up = |x, y| Event::PointerUp {
            pointer: Pointer::mouse(x, y),
            button: Button::Primary,
        };
        let range = |anchor, active| CellRange { anchor, active };
        assert!(selection.select(0, 0, false));
        assert!(selection.select(1, 1, true));
        assert!(selection.fill_handle(1, 1).get());
        assert!(!selection.fill_handle(0, 0).get());

        let (x, y) = corner(1, 1);
        assert!(ui.event(&Event::PointerMove(Pointer::mouse(x, y))));
        assert_eq!(ui.cursor(), Cursor::Crosshair);
        assert!(ui.event(&mouse_down(x, y)));
        let (x, y) = middle(4, 2);
        assert!(ui.event(&drag(x, y)));
        assert!(selection.filling(4, 1).get(), "the longer way wins");
        assert!(!selection.filling(4, 2).get());
        assert!(!selection.filling(1, 1).get(), "not the source");
        assert!(filled.borrow().is_empty());
        assert!(ui.event(&up(x, y)));
        assert!(!selection.filling(4, 1).get());
        assert_eq!(
            filled.borrow_mut().pop(),
            Some((range((0, 0), (1, 1)), range((0, 0), (4, 1))))
        );
        assert_eq!(selection.current(), Some(range((0, 0), (4, 1))));

        // Escape drops it.
        let (x, y) = corner(4, 1);
        assert!(ui.event(&mouse_down(x, y)));
        let (x, y) = middle(4, 4);
        assert!(ui.event(&drag(x, y)));
        ui.event(&Event::Key {
            key: Key::Escape,
            modifiers: Modifiers::NONE,
        });
        ui.event(&up(x, y));
        assert!(filled.borrow().is_empty());
        assert_eq!(selection.current(), Some(range((0, 0), (4, 1))));

        // Back inside the selection nothing is written.
        let (x, y) = corner(4, 1);
        assert!(ui.event(&mouse_down(x, y)));
        let (x, y) = middle(2, 0);
        assert!(ui.event(&drag(x, y)));
        assert!(ui.event(&up(x, y)));
        assert!(filled.borrow().is_empty());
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

    fn frozen(size: Size) -> (Grid, Ui) {
        let state = sheet().frozen(2, 1);
        let ui = mount(&state, size);
        (state, ui)
    }

    #[test]
    fn frozen_rows_and_columns_stay_while_the_rest_scrolls_under_them() {
        let size = Size::new(376.0, 144.0);
        let (state, mut ui) = frozen(size);
        assert!(state.y.scroll_to(20.0 * 500.0));
        assert!(state.x.scroll_to(80.0 * 40.0));
        ui.update();
        let at = |ui: &Ui, label| ui.bounds(id(ui, label)).unwrap().min;
        // The sheet's columns are 80 wide and its rows 20 high.
        assert_eq!(at(&ui, "0/0"), Point::new(0.0, 0.0));
        assert_eq!(at(&ui, "1/41"), Point::new(80.0, 20.0));
        assert_eq!(at(&ui, "502/0"), Point::new(0.0, 40.0));
        assert_eq!(at(&ui, "502/41"), Point::new(80.0, 40.0));
        assert_eq!(ui.hit(Point::new(5.0, 5.0)), Some(id(&ui, "0/0")));
        assert_eq!(ui.hit(Point::new(90.0, 25.0)), Some(id(&ui, "1/41")));
        assert_eq!(ui.hit(Point::new(90.0, 41.0)), Some(id(&ui, "502/41")));
        assert!(ui.len() < 140);
        let drawn = frame(&ui);
        ui.invalidate_all();
        ui.update();
        assert_eq!(drawn, frame(&ui));
        assert_eq!(drawn, frame(&mount(&state, size)));
    }

    #[test]
    fn showing_a_cell_counts_the_frozen_area_as_covered() {
        let (state, mut ui) = frozen(Size::new(376.0, 144.0));
        assert!(!state.show_cell(1, 0));
        assert_eq!((state.x.offset.get(), state.y.offset.get()), (0.0, 0.0));
        assert!(state.show_cell(100, 30));
        ui.update();
        let cell = ui.bounds(id(&ui, "100/30")).unwrap();
        assert!(cell.min.x >= 80.0 && cell.max.x <= 376.0);
        assert!(cell.min.y >= 40.0 && cell.max.y <= 144.0);
        assert!(state.show_cell(2, 1));
        ui.update();
        assert_eq!(
            ui.bounds(id(&ui, "2/1")).unwrap().min,
            Point::new(80.0, 40.0)
        );
    }

    #[test]
    fn a_wheel_over_a_frozen_cell_scrolls_the_table() {
        let (state, mut ui) = frozen(Size::new(376.0, 144.0));
        assert!(ui.event(&Event::Wheel {
            position: Point::new(5.0, 5.0),
            delta: Point::new(30.0, 25.0),
            source: WheelSource::Wheel,
        }));
        assert!(state.x.offset.get() > 0.0 && state.y.offset.get() > 0.0);
    }

    #[test]
    fn frozen_headings_stay_with_their_frozen_cells() {
        let state = sheet().frozen(2, 1);
        let size = Size::new(376.0, 144.0);
        let bands = Size::new(56.0, 24.0);
        let mut ui = headed(&state, size, bands);
        assert!(state.y.scroll_to(20.0 * 500.0));
        assert!(state.x.scroll_to(80.0 * 40.0));
        ui.update();
        let at = |ui: &Ui, label| ui.bounds(id(ui, label)).unwrap().min;
        assert_eq!(at(&ui, "column 0"), Point::new(56.0, 0.0));
        assert_eq!(at(&ui, "row 1"), Point::new(0.0, 44.0));
        assert_eq!(at(&ui, "column 41"), Point::new(136.0, 0.0));
        assert_eq!(at(&ui, "row 502"), Point::new(0.0, 64.0));
        assert_eq!(at(&ui, "502/41"), Point::new(136.0, 64.0));
        assert_eq!(ui.hit(Point::new(60.0, 4.0)), Some(id(&ui, "column 0")));
        assert_eq!(ui.hit(Point::new(140.0, 4.0)), Some(id(&ui, "column 41")));
        assert_eq!(frame(&ui), frame(&headed(&state, size, bands)));
    }

    #[test]
    fn a_selection_crosses_from_frozen_cells_to_scrolled_ones() {
        let state = sheet().frozen(2, 1);
        let selection = GridSelection::new(state.clone());
        let mut ui = selectable(&selection);
        state.y.scroll_to(20.0 * 500.0);
        ui.update();
        assert!(ui.event(&down(5.0, 25.0)));
        assert!(ui.event(&up(5.0, 25.0)));
        ui.update();
        assert_eq!(selection.current().unwrap().active, (1, 0));
        assert!(ui.event(&Event::Key {
            key: Key::Down,
            modifiers: Modifiers::NONE,
        }));
        ui.update();
        assert_eq!(selection.current().unwrap().active, (2, 0));
        assert_eq!(state.y.offset.get(), 0.0);
    }

    fn labels(ui: &Ui) -> Vec<String> {
        ui.semantics()
            .into_iter()
            .filter_map(|node| node.semantics.label.clone())
            .collect()
    }

    #[test]
    fn a_merged_cell_takes_the_room_of_the_cells_it_covers() {
        let state = sheet();
        let size = Size::new(376.0, 144.0);
        let mut ui = mount(&state, size);
        assert!(state.merge(1..=2, 1..=2));
        ui.update();
        let cell = ui.bounds(id(&ui, "1/1")).unwrap();
        assert_eq!(cell.min, Point::new(80.0, 20.0));
        assert_eq!(cell.max, Point::new(240.0, 60.0));
        for covered in ["1/2", "2/1", "2/2"] {
            assert!(!labels(&ui).iter().any(|l| l == covered), "{covered}");
        }
        assert_eq!(ui.hit(Point::new(170.0, 45.0)), Some(id(&ui, "1/1")));
        assert_eq!(frame(&ui), frame(&mount(&state, size)));
        assert!(state.unmerge(2, 2));
        ui.update();
        assert!(labels(&ui).iter().any(|l| l == "2/2"));
        assert_eq!(ui.bounds(id(&ui, "1/1")).unwrap().max.x, 160.0);
    }

    #[test]
    fn a_merge_that_overlaps_another_or_leaves_the_sheet_is_refused() {
        let state = sheet();
        assert!(state.merge(1..=2, 1..=2));
        assert!(!state.merge(2..=3, 2..=3));
        assert!(!state.merge(5..=5, 5..=5));
        assert!(!state.merge(0..=1, 16_383..=16_384));
        assert!(!state.merge(1_048_575..=usize::MAX, 0..=1));
        assert!(!state.unmerge(9, 9));
        assert_eq!(state.merged(2, 1), Some((1..=2, 1..=2)));
        assert_eq!(state.merged(3, 3), None);
    }

    #[test]
    fn a_merge_stays_while_its_first_cell_is_scrolled_away() {
        let state = sheet();
        state.merge(0..=400, 0..=1);
        let size = Size::new(376.0, 144.0);
        let mut ui = mount(&state, size);
        state.y.scroll_to(20.0 * 200.0);
        ui.update();
        assert_eq!(ui.bounds(id(&ui, "0/0")).unwrap().min.y, -4000.0);
        assert_eq!(ui.hit(Point::new(5.0, 100.0)), Some(id(&ui, "0/0")));
        assert_eq!(frame(&ui), frame(&mount(&state, size)));
    }

    #[test]
    fn keys_and_the_selection_treat_a_merge_as_one_cell() {
        let state = sheet();
        state.merge(1..=2, 1..=2);
        let selection = GridSelection::new(state.clone());
        let mut ui = selectable(&selection);
        let press = |key| Event::Key {
            key,
            modifiers: Modifiers::NONE,
        };
        assert!(selection.select(2, 2, false));
        assert_eq!(selection.current().unwrap().active, (1, 1));
        assert!(ui.event(&press(Key::Right)));
        assert_eq!(selection.current().unwrap().active, (1, 3));
        assert!(ui.event(&press(Key::Left)));
        assert!(ui.event(&press(Key::Down)));
        assert_eq!(selection.current().unwrap().active, (3, 1));
        assert!(selection.select(0, 0, false));
        assert!(selection.select(1, 1, true));
        assert_eq!(selection.area(), Some((0..=2, 0..=2)));
        let inside = selection.selected(2, 2);
        assert!(inside.get());
    }

    type Sheet = Rc<core::cell::RefCell<alloc::collections::BTreeMap<(usize, usize), String>>>;

    fn editable(state: &Grid) -> (Sheet, GridSelection, Ui) {
        let values = Sheet::default();
        values.borrow_mut().insert((1, 1), "old".to_owned());
        let read = Rc::clone(&values);
        let write = Rc::clone(&values);
        let selection = GridSelection::new(state.clone()).editable(
            move |i, j| read.borrow().get(&(i, j)).cloned().unwrap_or_default(),
            move |i, j, value| {
                write.borrow_mut().insert((i, j), value);
            },
        );
        let ui = selectable(&selection);
        (values, selection, ui)
    }

    fn press(ui: &mut Ui, key: Key, shift: bool) -> bool {
        let used = ui.event(&Event::Key {
            key,
            modifiers: Modifiers {
                shift,
                ..Modifiers::NONE
            },
        });
        ui.update();
        used
    }

    fn write(ui: &mut Ui, text: &str) {
        ui.event(&Event::Text(text.to_owned()));
        ui.update();
    }

    fn at(values: &Sheet, row: usize, column: usize) -> Option<String> {
        values.borrow().get(&(row, column)).cloned()
    }

    #[test]
    fn enter_opens_the_value_and_enter_again_writes_it_and_steps_down() {
        let (values, selection, mut ui) = editable(&sheet());
        ui.event(&down(90.0, 25.0));
        ui.event(&up(90.0, 25.0));
        ui.update();
        let table = ui.focus();
        assert!(press(&mut ui, Key::Enter, false));
        assert_eq!(selection.editing(), Some((1, 1)));
        assert_ne!(ui.focus(), table);
        write(&mut ui, "er");
        assert!(press(&mut ui, Key::Enter, false));
        assert_eq!(at(&values, 1, 1).as_deref(), Some("older"));
        assert_eq!(selection.editing(), None);
        assert_eq!(selection.current().unwrap().active, (2, 1));
        assert_eq!(ui.focus(), table);
        // What is written next opens the next cell.
        write(&mut ui, "n");
        write(&mut ui, "ew");
        assert!(press(&mut ui, Key::Tab, false));
        assert_eq!(at(&values, 2, 1).as_deref(), Some("new"));
        assert_eq!(selection.current().unwrap().active, (2, 2));
        assert_eq!(ui.focus(), table);
    }

    #[test]
    fn escape_leaves_the_value_and_delete_clears_it() {
        let (values, selection, mut ui) = editable(&sheet());
        ui.set_focus(None);
        assert!(selection.select(1, 1, false));
        ui.event(&down(90.0, 25.0));
        ui.event(&up(90.0, 25.0));
        ui.update();
        write(&mut ui, "x");
        assert!(press(&mut ui, Key::Escape, false));
        assert_eq!(selection.editing(), None);
        assert_eq!(at(&values, 1, 1).as_deref(), Some("old"));
        assert!(press(&mut ui, Key::Delete, false));
        assert_eq!(at(&values, 1, 1).as_deref(), Some(""));
    }

    #[test]
    fn a_press_on_another_cell_writes_the_value_first() {
        let (values, selection, mut ui) = editable(&sheet());
        ui.event(&down(90.0, 25.0));
        ui.event(&up(90.0, 25.0));
        write(&mut ui, "typed");
        ui.tick(10.0);
        ui.event(&down(250.0, 65.0));
        ui.event(&up(250.0, 65.0));
        ui.update();
        assert_eq!(at(&values, 1, 1).as_deref(), Some("typed"));
        assert_eq!(selection.editing(), None);
        assert_eq!(selection.current().unwrap().active, (3, 3));
    }

    #[test]
    fn two_presses_in_a_row_open_a_cell_and_the_editor_outlives_scrolling() {
        let state = sheet();
        let (values, selection, mut ui) = editable(&state);
        ui.tick(5.0);
        for _ in 0..2 {
            ui.event(&down(90.0, 25.0));
            ui.event(&up(90.0, 25.0));
        }
        ui.update();
        assert_eq!(selection.editing(), Some((1, 1)));
        write(&mut ui, "!");
        state.y.scroll_to(20.0 * 800.0);
        ui.update();
        write(&mut ui, "?");
        assert!(press(&mut ui, Key::Enter, true));
        assert_eq!(at(&values, 1, 1).as_deref(), Some("old!?"));
        assert_eq!(selection.current().unwrap().active, (0, 1));
    }
}
