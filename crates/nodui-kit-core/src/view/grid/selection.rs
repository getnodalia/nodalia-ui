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

    /// Use a memo per mounted cell so that only changed membership invalidates its view.
    pub fn selected(&self, row: usize, column: usize) -> Memo<bool> {
        let range = self.range.clone();
        Memo::new(move || range.get().is_some_and(|r| r.contains(row, column)))
    }

    /// Choose a cell, optionally preserving the anchor. A valid request also
    /// reveals the active cell. An invalid one leaves both axes alone.
    pub fn select(&self, row: usize, column: usize, extend: bool) -> bool {
        if row >= self.grid.rows.len() || column >= self.grid.columns.len() {
            return false;
        }
        let active = (row, column);
        let anchor = if extend {
            self.current().map_or(active, |range| range.anchor)
        } else {
            active
        };
        self.range.set(Some(CellRange { anchor, active }));
        self.grid.show_cell(row, column);
        true
    }

    /// A selectable table with the same mounting budget as the plain grid.
    pub fn table(&self, cell: impl Fn(usize, usize) -> View + 'static) -> View {
        let input = Input {
            model: self.clone(),
            pressed: None,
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
        match key {
            Key::Left if command => col = 0,
            Key::Right if command => col = right,
            Key::Up if command => row = 0,
            Key::Down if command => row = bottom,
            Key::Left => col = col.saturating_sub(1),
            Key::Right => col = (col + 1).min(right),
            Key::Up => row = row.saturating_sub(1),
            Key::Down => row = (row + 1).min(bottom),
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
        let coordinate = |value: f32, scroll: &super::Scroll| {
            let value = f64::from(value);
            (0.0..scroll.view.get())
                .contains(&value)
                .then(|| value + scroll.shown())
        };
        let x = coordinate(at.x, &grid.x)?;
        let y = coordinate(at.y, &grid.y)?;
        let row = grid.rows.row_at(y);
        let col = grid.columns.row_at(x);
        let (rows, cols) = grid.ranges();
        if !rows.contains(&row) || !cols.contains(&col) {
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

// A press belongs to one mounted table, even when two views share a model.
pub(super) struct Input {
    model: GridSelection,
    pressed: Option<(usize, usize)>,
}

impl Input {
    pub(super) fn event(&mut self, cx: &mut EventCx, event: &Event) -> bool {
        match event {
            Event::Key { key, modifiers } => self.model.key(key, *modifiers),
            Event::PointerDown {
                pointer,
                button: Button::Primary,
            } => {
                let Some(cell) = self.model.hit(pointer.position) else {
                    return false;
                };
                self.pressed = Some(cell);
                cx.capture_press();
                if pointer.kind != PointerKind::Touch {
                    self.model.select(cell.0, cell.1, pointer.modifiers.shift);
                }
                true
            }
            Event::PointerMove(pointer) if self.pressed.is_some() => {
                if pointer.kind != PointerKind::Touch
                    && let Some((row, col)) = self.model.hit(pointer.position)
                {
                    self.model.select(row, col, true);
                }
                true
            }
            Event::PointerUp {
                pointer,
                button: Button::Primary,
            } => {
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
            Event::PointerCancel => self.pressed.take().is_some(),
            _ => false,
        }
    }
}
