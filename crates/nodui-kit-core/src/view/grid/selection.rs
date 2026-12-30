//! Rectangular cell selection. The two endpoints live outside the mounted rows.

use super::{Event, EventCx, Grid, Key, Point, Signal, Size, View, headers};
use crate::event::{Button, Cursor, Modifiers, PointerKind};
use crate::field::TextField;
use crate::reactive::Memo;
use alloc::rc::Rc;
use alloc::string::String;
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
    editor: Option<GridEditor>,
    /// Whether headings choose whole columns and rows.
    lines: bool,
    fill: Option<Rc<Fill>>,
    /// While the corner is dragged: what is repeated, and as far as where.
    preview: Signal<Option<(CellRange, CellRange)>>,
}

/// Two presses on a cell closer than this in time open it.
const DOUBLE_PRESS: f64 = 0.4;

type Read = dyn Fn(usize, usize) -> String;
type Write = dyn Fn(usize, usize, String);
type Look = dyn Fn(TextField) -> View;
type Fill = dyn Fn(CellRange, CellRange);

/// How far from the corner of the selection a press still takes it.
const HANDLE: f32 = 4.0;

/// How the cells of an editable grid are written.
#[derive(Clone)]
pub(super) struct GridEditor {
    cell: Signal<Option<(usize, usize)>>,
    draft: Signal<String>,
    read: Rc<Read>,
    write: Rc<Write>,
    look: Option<Rc<Look>>,
}

impl GridEditor {
    pub(super) fn cell(&self) -> Option<(usize, usize)> {
        self.cell.get()
    }

    pub(super) fn draft(&self) -> Signal<String> {
        self.draft.clone()
    }

    pub(super) fn look(&self) -> Option<&Look> {
        self.look.as_deref()
    }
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
            editor: None,
            lines: false,
            fill: None,
            preview: Signal::new(None),
        }
    }

    /// Let cells be written in place. `read` gives the text a cell opens with and `write`
    /// takes what was written. Enter, two presses or typing open the active
    /// cell; Enter and Tab write it and step on, Escape leaves it as it was, and
    /// Delete clears it. Build the table after this. A press elsewhere in the table writes
    /// too; call [`Self::commit`] when the keyboard leaves it.
    #[must_use]
    pub fn editable(
        mut self,
        read: impl Fn(usize, usize) -> String + 'static,
        write: impl Fn(usize, usize, String) + 'static,
    ) -> Self {
        self.editor = Some(GridEditor {
            cell: Signal::new(None),
            draft: Signal::new(String::new()),
            read: Rc::new(read),
            write: Rc::new(write),
            look: None,
        });
        self
    }

    /// Give the field a cell is written in its look. Without this it is black on white.
    #[must_use]
    pub fn editor_look(mut self, look: impl Fn(TextField) -> View + 'static) -> Self {
        if let Some(editor) = &mut self.editor {
            editor.look = Some(Rc::new(look));
        }
        self
    }

    /// Let the bottom right corner of the selection be dragged down, up or to a side to repeat what
    /// it holds. `fill` is given the selected cells and the larger range that now includes them, and
    /// writes the new ones. Build the table after this. Draw the handle where [`Self::fill_handle`]
    /// says and the cells about to be written where [`Self::filling`] does. A finger cannot take the
    /// corner.
    #[must_use]
    pub fn fillable(mut self, fill: impl Fn(CellRange, CellRange) + 'static) -> Self {
        self.fill = Some(Rc::new(fill));
        self
    }

    /// Whether this cell holds the bottom right corner of a selection that can be dragged.
    pub fn fill_handle(&self, row: usize, column: usize) -> Memo<bool> {
        let range = self.range.clone();
        let merges = self.grid.merges.clone();
        let on = self.fill.is_some();
        Memo::new(move || {
            on && range.get().is_some_and(|range| {
                let (rows, columns) = widened(&merges.get(), range);
                (row, column) == (*rows.end(), *columns.end())
            })
        })
    }

    /// Whether a drag of the corner is about to write this cell.
    pub fn filling(&self, row: usize, column: usize) -> Memo<bool> {
        let preview = self.preview.clone();
        Memo::new(move || {
            preview
                .get()
                .is_some_and(|(from, to)| to.contains(row, column) && !from.contains(row, column))
        })
    }

    /// The cell being written, as (row, column).
    pub fn editing(&self) -> Option<(usize, usize)> {
        self.editor.as_ref()?.cell.get()
    }

    /// Open the active cell, with `text` in place of its value if given. Returns false
    /// without a selection, or for a grid that is not editable.
    pub fn begin_edit(&self, text: Option<String>) -> bool {
        let (Some(editor), Some(range)) = (&self.editor, self.current()) else {
            return false;
        };
        let (row, column) = range.active;
        self.grid.show_cell(row, column);
        editor
            .draft
            .set(text.unwrap_or_else(|| (editor.read)(row, column)));
        editor.cell.set(Some((row, column)));
        true
    }

    /// Write the open cell and close it. Returns whether there was one.
    pub fn commit(&self) -> bool {
        let Some(editor) = &self.editor else {
            return false;
        };
        let Some((row, column)) = editor.cell.get() else {
            return false;
        };
        editor.cell.set(None);
        (editor.write)(row, column, editor.draft.get());
        true
    }

    /// Close the open cell without writing it. Returns whether there was one.
    pub fn cancel_edit(&self) -> bool {
        let Some(editor) = &self.editor else {
            return false;
        };
        let open = editor.cell.get().is_some();
        editor.cell.set(None);
        open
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

    /// Choose a whole column or row, or all of them from the anchor to it, without scrolling.
    fn select_line(&self, column: bool, index: usize, extend: bool) {
        let (Some(bottom), Some(right)) = (
            self.grid.rows.len().checked_sub(1),
            self.grid.columns.len().checked_sub(1),
        ) else {
            return;
        };
        self.commit();
        let from = self.current().filter(|_| extend);
        let from = from.map(|range| {
            if column {
                range.anchor.1
            } else {
                range.anchor.0
            }
        });
        let from = from.unwrap_or(index);
        // The active cell is the first of the line.
        let (anchor, active) = if column {
            ((bottom, from), (0, index))
        } else {
            ((from, right), (index, 0))
        };
        self.range.set(Some(CellRange { anchor, active }));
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

    /// Let a press on a heading of [`Self::with_headers`] choose its whole column or row, and a drag
    /// or a press with Shift several of them.
    #[must_use]
    pub fn selecting_lines(mut self) -> Self {
        self.lines = true;
        self
    }

    /// A selectable table with the same mounting budget as the plain grid.
    pub fn table(&self, cell: impl Fn(usize, usize) -> View + 'static) -> View {
        let input = Input {
            model: self.clone(),
            pressed: None,
            over_handle: false,
            outside: None,
            last_press: None,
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
        let model = self.clone();
        let choose = self.lines.then(|| -> headers::Choose {
            Rc::new(move |across, index, extend| model.select_line(across, index, extend))
        });
        headers::wrap(
            self.grid.clone(),
            bands,
            corner,
            column,
            row,
            self.table(cell),
            choose.as_ref(),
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

/// The most selected cells that Delete goes through.
const MOST_CLEARED: usize = 100_000;

// A press belongs to one mounted table, even when two views share a model.
pub(super) struct Input {
    model: GridSelection,
    pressed: Option<(usize, usize)>,
    /// The pointer rests on the corner that fills.
    over_handle: bool,
    /// A captured mouse or pen outside the body, in body coordinates.
    outside: Option<Point>,
    /// When and where the last press was, to tell two in a row.
    last_press: Option<(f64, (usize, usize))>,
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
    pub(super) fn editor(&self) -> Option<GridEditor> {
        self.model.editor.clone()
    }

    pub(super) fn is_editing(&self) -> bool {
        self.model.editing().is_some()
    }

    /// The keys that the field of an open cell leaves to the table.
    fn edit_key(&self, key: &Key, modifiers: Modifiers) -> bool {
        let step = match key {
            Key::Enter if modifiers.shift => Key::Up,
            Key::Enter => Key::Down,
            Key::Tab if modifiers.shift => Key::Left,
            Key::Tab => Key::Right,
            Key::Escape => return self.model.cancel_edit(),
            // Nothing else moves the selection under an open cell.
            _ => return !modifiers.command,
        };
        self.model.commit();
        self.model.key(&step, Modifiers::NONE);
        true
    }

    /// The keys that open or clear a cell of an editable table.
    fn open_key(&self, key: &Key, modifiers: Modifiers) -> bool {
        let Some(editor) = &self.model.editor else {
            return false;
        };
        if modifiers.command {
            return false;
        }
        match key {
            Key::Enter => self.model.begin_edit(None),
            Key::Delete | Key::Backspace => {
                let Some((rows, columns)) = self.model.area() else {
                    return false;
                };
                // A whole column can be selected: only what has a value is written.
                let cells = rows.clone().count().saturating_mul(columns.clone().count());
                if cells <= MOST_CLEARED {
                    for row in rows {
                        for column in columns.clone() {
                            if !(editor.read)(row, column).is_empty() {
                                (editor.write)(row, column, String::new());
                            }
                        }
                    }
                }
                true
            }
            _ => false,
        }
    }

    fn stop_scroll(&mut self, cx: &mut EventCx) {
        if self.outside.take().is_some() {
            cx.forget_frame();
        }
    }

    fn pressed_twice(&mut self, cx: &EventCx, cell: (usize, usize)) -> bool {
        let Some(now) = cx.now() else {
            return false;
        };
        let twice = self
            .last_press
            .is_some_and(|(then, at)| at == cell && now - then <= DOUBLE_PRESS);
        self.last_press = (!twice).then_some((now, cell));
        twice
    }

    pub(super) fn cursor(&self) -> Option<Cursor> {
        (self.over_handle || self.model.preview.get().is_some()).then_some(Cursor::Crosshair)
    }

    /// The selection, if `at` is on the corner that fills it.
    fn on_handle(&self, at: Point) -> Option<CellRange> {
        self.model.fill.as_ref()?;
        let (rows, columns) = self.model.area()?;
        let grid = &self.model.grid;
        let end = |sizes: &super::RowHeights, scroll: &super::Scroll, index: usize, frozen| {
            let (start, length) = sizes.geometry(index);
            let scrolled = if index < frozen { 0.0 } else { scroll.shown() };
            (start + f64::from(length) - scrolled) as f32
        };
        let x = end(&grid.columns, &grid.x, *columns.end(), grid.frozen.1);
        let y = end(&grid.rows, &grid.y, *rows.end(), grid.frozen.0);
        let near = (at.x - x).abs() <= HANDLE && (at.y - y).abs() <= HANDLE;
        // The corner is not taken through a frozen pane that covers it.
        let inside = Point::new(x - 1.0, y - 1.0);
        let corner = self.model.first_of((*rows.end(), *columns.end()));
        (near && self.model.hit(inside) == Some(corner)).then_some(CellRange {
            anchor: (*rows.start(), *columns.start()),
            active: (*rows.end(), *columns.end()),
        })
    }

    /// Take the drag to a cell: more of the selection, or more to fill.
    fn reach(&self, cell: (usize, usize)) {
        let Some((from, _)) = self.model.preview.get() else {
            self.model.set_active(cell, true);
            return;
        };
        let (mut to, (row, column)) = (from, cell);
        let ((top, left), (bottom, right)) = (from.anchor, from.active);
        let down = row.saturating_sub(bottom).max(top.saturating_sub(row));
        let across = column
            .saturating_sub(right)
            .max(left.saturating_sub(column));
        // One axis at a time, the one dragged farther.
        if down >= across {
            to.anchor.0 = top.min(row);
            to.active.0 = bottom.max(row);
        } else {
            to.anchor.1 = left.min(column);
            to.active.1 = right.max(column);
        }
        self.model.preview.set(Some((from, to)));
    }

    /// Give up a drag of the corner. Returns whether there was one.
    fn drop_fill(&self) -> bool {
        let filling = self.model.preview.get().is_some();
        if filling {
            self.model.preview.set(None);
        }
        filling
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
                self.reach(cell);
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
            self.reach((row, col));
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
                if self.is_editing() {
                    return self.edit_key(key, *modifiers);
                }
                if *key == Key::Escape {
                    self.stop_scroll(cx);
                    self.pressed = None;
                    if self.drop_fill() {
                        return true;
                    }
                }
                self.open_key(key, *modifiers) || self.model.key(key, *modifiers)
            }
            Event::Text(text) => {
                !text.chars().any(char::is_control)
                    && !text.is_empty()
                    && self.model.begin_edit(Some(text.clone()))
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
                button: Button::Secondary,
            } => {
                let Some(cell) = self.model.hit(pointer.position) else {
                    return false;
                };
                let chosen = self.model.area().is_some_and(|(rows, columns)| {
                    rows.contains(&cell.0) && columns.contains(&cell.1)
                });
                if !chosen {
                    self.model.commit();
                    self.model.select(cell.0, cell.1, false);
                }
                // Left for a menu around the table.
                false
            }
            Event::PointerDown {
                pointer,
                button: Button::Primary,
            } => {
                if pointer.kind != PointerKind::Touch
                    && let Some(from) = self.on_handle(pointer.position)
                {
                    self.stop_scroll(cx);
                    self.model.commit();
                    self.pressed = Some(from.active);
                    self.model.preview.set(Some((from, from)));
                    cx.capture_press();
                    return true;
                }
                let Some(cell) = self.model.hit(pointer.position) else {
                    return false;
                };
                self.stop_scroll(cx);
                self.model.commit();
                self.pressed = Some(cell);
                cx.capture_press();
                if pointer.kind != PointerKind::Touch {
                    self.model.select(cell.0, cell.1, pointer.modifiers.shift);
                    if self.pressed_twice(cx, cell) {
                        self.pressed = None;
                        self.model.begin_edit(None);
                    }
                }
                true
            }
            Event::PointerMove(pointer) if self.pressed.is_some() => {
                if pointer.kind != PointerKind::Touch {
                    self.drag(cx, pointer.position, 0.0);
                }
                true
            }
            Event::PointerMove(pointer) => {
                self.over_handle = self.on_handle(pointer.position).is_some();
                self.over_handle
            }
            Event::PointerLeave => {
                self.over_handle = false;
                false
            }
            Event::PointerUp {
                pointer,
                button: Button::Primary,
            } => {
                self.stop_scroll(cx);
                let Some(cell) = self.pressed.take() else {
                    return false;
                };
                if let Some((from, to)) = self.model.preview.get() {
                    self.model.preview.set(None);
                    if from != to
                        && let Some(fill) = &self.model.fill
                    {
                        self.model.range.set(Some(to));
                        fill(from, to);
                    }
                    return true;
                }
                if pointer.kind == PointerKind::Touch
                    && self.model.hit(pointer.position) == Some(cell)
                {
                    self.model.select(cell.0, cell.1, pointer.modifiers.shift);
                    if self.pressed_twice(cx, cell) {
                        self.model.begin_edit(None);
                    }
                }
                true
            }
            Event::PointerCancel | Event::Focus(false) => {
                self.stop_scroll(cx);
                self.drop_fill();
                self.pressed.take().is_some()
            }
            _ => false,
        }
    }
}
