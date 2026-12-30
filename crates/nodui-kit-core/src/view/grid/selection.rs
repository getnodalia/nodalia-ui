//! Rectangular cell selection. The two endpoints live outside the mounted rows.

use super::{Event, EventCx, Grid, Key, Point, Signal, Size, View, headers};
use crate::event::{Button, Modifiers, PointerKind};
use crate::reactive::Memo;
use core::ops::RangeInclusive;

/// The first and the moving endpoint, both zero-based (row, column) pairs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellRange {
    pub anchor: (usize, usize),
    pub active: (usize, usize),
}

impl CellRange {
    pub fn rows(self) -> RangeInclusive<usize> {
        self.anchor.0.min(self.active.0)..=self.anchor.0.max(self.active.0)
    }

    pub fn columns(self) -> RangeInclusive<usize> {
        self.anchor.1.min(self.active.1)..=self.anchor.1.max(self.active.1)
    }

    pub fn contains(self, row: usize, column: usize) -> bool {
        self.rows().contains(&row) && self.columns().contains(&column)
    }
}

/// A table with an optional rectangular selection. Clones share the viewport
/// and the two endpoints. The application supplies the appearance of each cell.
///
/// ```
/// use nodui_kit_core::reactive::Memo;
/// use nodui_kit_core::view::{Grid, GridSelection, RowHeights, text};
/// let grid = Grid::new(RowHeights::new(1_048_576, 20.0), RowHeights::new(16_384, 80.0));
/// let selection = GridSelection::new(grid);
/// let model = selection.clone();
/// let view = selection.table(move |row, col| {
///     let selected = model.selected(row, col);
///     text(Memo::new(move || if selected.get() { "yes" } else { "no" }))
/// });
/// selection.select(3, 5, false);
/// selection.select(1, 2, true);
/// assert!(selection.current().unwrap().contains(2, 4));
/// ```
#[derive(Clone)]
pub struct GridSelection {
    grid: Grid,
    range: Signal<Option<CellRange>>,
}

impl GridSelection {
    /// Start at the first cell. An empty table has no selection.
    pub fn new(grid: Grid) -> Self {
        let first = (!grid.rows.is_empty() && !grid.columns.is_empty()).then_some(CellRange {
            anchor: (0, 0),
            active: (0, 0),
        });
        Self {
            grid,
            range: Signal::new(first),
        }
    }

    /// Reading this in a reactive computation tracks both endpoints.
    pub fn current(&self) -> Option<CellRange> {
        self.range.get()
    }

    /// The rows and columns the selection covers: its range, widened to whole merges.
    pub fn area(&self) -> Option<(RangeInclusive<usize>, RangeInclusive<usize>)> {
        Some(widened(&self.grid.merges.get(), self.range.get()?))
    }

    /// Use a memo per mounted cell so that only changed membership invalidates its view.
    pub fn selected(&self, row: usize, column: usize) -> Memo<bool> {
        let range = self.range.clone();
        let merges = self.grid.merges.clone();
        Memo::new(move || {
            range.get().is_some_and(|range| {
                let (rows, columns) = widened(&merges.get(), range);
                rows.contains(&row) && columns.contains(&column)
            })
        })
    }

    /// Choose a cell, optionally preserving the anchor. A valid request also
    /// reveals the active cell. An invalid one leaves both axes alone.
    pub fn select(&self, row: usize, column: usize, extend: bool) -> bool {
        if row >= self.grid.rows.len() || column >= self.grid.columns.len() {
            return false;
        }
        self.set_active((row, column), extend);
        self.grid.show_cell(row, column);
        true
    }

    /// The first cell of the merge that has this one, or the cell itself.
    fn first_of(&self, (row, column): (usize, usize)) -> (usize, usize) {
        self.grid
            .merges
            .get()
            .at(row, column)
            .map_or((row, column), |area| (area.rows.0, area.columns.0))
    }

    fn set_active(&self, active: (usize, usize), extend: bool) {
        let active = self.first_of(active);
        let anchor = if extend {
            self.current().map_or(active, |range| range.anchor)
        } else {
            active
        };
        self.range.set(Some(CellRange { anchor, active }));
    }

    /// A selectable table with the same mounting budget as the plain grid.
    pub fn table(&self, cell: impl Fn(usize, usize) -> View + 'static) -> View {
        let input = Input {
            model: self.clone(),
            pressed: None,
            outside: None,
        };
        super::table(self.grid.clone(), cell, Some(Box::new(input)))
    }

    /// A selectable body inside fixed headings. Only body cells start a range.
    pub fn with_headers(
        &self,
        bands: Size,
        corner: View,
        column: impl Fn(usize) -> View + 'static,
        row: impl Fn(usize) -> View + 'static,
        cell: impl Fn(usize, usize) -> View + 'static,
    ) -> View {
        headers::wrap(
            self.grid.clone(),
            bands,
            corner,
            column,
            row,
            self.table(cell),
        )
    }

    fn key(&self, key: &Key, modifiers: Modifiers) -> bool {
        let Some(range) = self.current() else {
            return false;
        };
        let (mut row, mut col) = range.active;
        let bottom = self.grid.rows.len() - 1;
        let right = self.grid.columns.len() - 1;
        let command = modifiers.command;
        // A step leaves the whole of a merged cell.
        let (rows, columns) = self.grid.merged(row, col).unwrap_or((row..=row, col..=col));
        match key {
            Key::Left if command => col = 0,
            Key::Right if command => col = right,
            Key::Up if command => row = 0,
            Key::Down if command => row = bottom,
            Key::Left => col = columns.start().saturating_sub(1),
            Key::Right => col = (columns.end() + 1).min(right),
            Key::Up => row = rows.start().saturating_sub(1),
            Key::Down => row = (rows.end() + 1).min(bottom),
            Key::Home | Key::End => {
                let end = *key == Key::End;
                col = if end { right } else { 0 };
                if command {
                    row = if end { bottom } else { 0 };
                }
            }
            Key::PageUp | Key::PageDown => {
                let page = self.grid.y.view.get();
                let rows = &self.grid.rows;
                let top = rows.top(row);
                row = if *key == Key::PageDown {
                    rows.row_at(top + page).max(row + 1).min(bottom)
                } else {
                    rows.row_at(top - page).min(row.saturating_sub(1))
                };
            }
            Key::Character('a' | 'A') if command => {
                self.range.set(Some(CellRange {
                    anchor: (0, 0),
                    active: (bottom, right),
                }));
                return true;
            }
            Key::Escape if range.anchor != range.active => return self.select(row, col, false),
            _ => return false,
        }
        self.select(row, col, modifiers.shift)
    }

    fn hit(&self, at: Point) -> Option<(usize, usize)> {
        let grid = &self.grid;
        let (across, down) = grid.covered();
        let coordinate = |value: f32, covered: f64, scroll: &super::Scroll| {
            let value = f64::from(value);
            (0.0..covered + scroll.view.get())
                .contains(&value)
                .then(|| {
                    if value < covered {
                        value
                    } else {
                        value + scroll.shown()
                    }
                })
        };
        let x = coordinate(at.x, across, &grid.x)?;
        let y = coordinate(at.y, down, &grid.y)?;
        let row = grid.rows.row_at(y);
        let col = grid.columns.row_at(x);
        if grid.merges.get().at(row, col).is_some() {
            return Some(self.first_of((row, col)));
        }
        let (rows, cols) = grid.ranges();
        if !(row < grid.frozen.0 || rows.contains(&row))
            || !(col < grid.frozen.1 || cols.contains(&col))
        {
            return None;
        }
        let (left, width) = grid.columns.geometry(col);
        let (top, height) = grid.rows.geometry(row);
        // row_at assigns a gap to its preceding item. A gap is not a cell.
        if (left..left + f64::from(width)).contains(&x)
            && (top..top + f64::from(height)).contains(&y)
        {
            Some((row, col))
        } else {
            None
        }
    }
}

fn widened(
    merges: &super::merge::Merges,
    range: CellRange,
) -> (RangeInclusive<usize>, RangeInclusive<usize>) {
    let area = merges.around(super::merge::Area {
        rows: (*range.rows().start(), *range.rows().end()),
        columns: (*range.columns().start(), *range.columns().end()),
    });
    (area.rows.0..=area.rows.1, area.columns.0..=area.columns.1)
}

// A press belongs to one mounted table, even when two views share a model.
pub(super) struct Input {
    model: GridSelection,
    pressed: Option<(usize, usize)>,
    /// A captured mouse or pen outside the body, in body coordinates.
    outside: Option<Point>,
}

/// Scroll faster when the pointer is farther beyond the edge. Bound both
/// the speed and the time step after a stalled frame. Report the nearest
/// visible item and whether this axis still needs another frame.
fn advance(
    sizes: &super::RowHeights,
    scroll: &super::Scroll,
    pointer: f32,
    elapsed: f64,
) -> (usize, bool) {
    let edge = scroll.view.get();
    let pointer = f64::from(pointer);
    let distance = pointer - pointer.clamp(0.0, edge);
    let speed = (distance * 12.0).clamp(-1600.0, 1600.0);
    if elapsed > 0.0 && speed != 0.0 {
        scroll.scroll_to(scroll.at() + speed * elapsed.min(0.05));
    }
    let at = scroll.at();
    let moving = (speed < 0.0 && at > 0.0) || (speed > 0.0 && at < scroll.end());
    // An exact right or bottom edge belongs to the last visible cell.
    let point = (at + pointer.max(0.0)).min((at + edge).next_down());
    let mut index = sizes.row_at(point).min(sizes.len() - 1);
    // For a leading gap prefer the next visible label, not a hidden one.
    if pointer <= 0.0 && index + 1 < sizes.len() {
        let (start, length) = sizes.geometry(index);
        if start + f64::from(length) <= at {
            index += 1;
        }
    }
    (index, moving)
}

impl Input {
    fn stop_scroll(&mut self, cx: &mut EventCx) {
        if self.outside.take().is_some() {
            cx.forget_frame();
        }
    }

    fn drag(&mut self, cx: &mut EventCx, at: Point, elapsed: f64) {
        let grid = &self.model.grid;
        let size = cx.size();
        if !at.x.is_finite() || !at.y.is_finite() || size.width == 0.0 || size.height == 0.0 {
            self.stop_scroll(cx);
            return;
        }
        if (0.0..size.width).contains(&at.x) && (0.0..size.height).contains(&at.y) {
            self.stop_scroll(cx);
            if let Some(cell) = self.model.hit(at) {
                self.model.set_active(cell, true);
            }
            return;
        }
        let (scrolled_rows, scrolled_columns) = grid.scrolled();
        let (left, top) = grid.covered();
        // Dragging into the frozen area scrolls back first, then reaches the frozen items.
        let reach = |sizes: &super::RowHeights,
                     all: &super::RowHeights,
                     scroll: &super::Scroll,
                     pointer: f32,
                     covered: f64,
                     frozen: usize| {
            if sizes.is_empty() {
                return (all.row_at(f64::from(pointer.max(0.0))), false);
            }
            let (index, moving) = advance(sizes, scroll, pointer - covered as f32, elapsed);
            let index = if frozen > 0 && f64::from(pointer) < covered && scroll.at() <= 0.0 {
                all.row_at(f64::from(pointer.max(0.0)))
            } else {
                index + frozen
            };
            (index, moving)
        };
        let (col, across) = reach(
            &scrolled_columns,
            &grid.columns,
            &grid.x,
            at.x,
            left,
            grid.frozen.1,
        );
        let (row, down) = reach(
            &scrolled_rows,
            &grid.rows,
            &grid.y,
            at.y,
            top,
            grid.frozen.0,
        );
        let (rows, cols) = grid.ranges();
        if (row < grid.frozen.0 || rows.contains(&row))
            && (col < grid.frozen.1 || cols.contains(&col))
        {
            self.model.set_active((row, col), true);
        }
        if (across || down) && cx.now().is_some() {
            self.outside = Some(at);
            cx.request_frame();
        } else {
            self.stop_scroll(cx);
        }
    }

    pub(super) fn event(&mut self, cx: &mut EventCx, event: &Event) -> bool {
        match event {
            Event::Key { key, modifiers } => {
                if *key == Key::Escape {
                    self.stop_scroll(cx);
                    self.pressed = None;
                }
                self.model.key(key, *modifiers)
            }
            Event::Frame(elapsed) => {
                let Some(at) = self.outside else {
                    return false;
                };
                self.drag(cx, at, *elapsed);
                true
            }
            Event::PointerDown {
                pointer,
                button: Button::Primary,
            } => {
                let Some(cell) = self.model.hit(pointer.position) else {
                    return false;
                };
                self.stop_scroll(cx);
                self.pressed = Some(cell);
                cx.capture_press();
                if pointer.kind != PointerKind::Touch {
                    self.model.select(cell.0, cell.1, pointer.modifiers.shift);
                }
                true
            }
            Event::PointerMove(pointer) if self.pressed.is_some() => {
                if pointer.kind != PointerKind::Touch {
                    self.drag(cx, pointer.position, 0.0);
                }
                true
            }
            Event::PointerUp {
                pointer,
                button: Button::Primary,
            } => {
                self.stop_scroll(cx);
                let Some(cell) = self.pressed.take() else {
                    return false;
                };
                if pointer.kind == PointerKind::Touch
                    && self.model.hit(pointer.position) == Some(cell)
                {
                    self.model.select(cell.0, cell.1, pointer.modifiers.shift);
                }
                true
            }
            Event::PointerCancel | Event::Focus(false) => {
                self.stop_scroll(cx);
                self.pressed.take().is_some()
            }
            _ => false,
        }
    }
}
