# nodui-kit-core

Nodui's own core, with no dependencies and nothing from egui in it.

- **State** (`reactive`): signals, memos and trackers. Whoever reads a value goes stale when it changes.
- **Tree** (`tree`): elements stay in memory. Each one tracks what its layout reads and what its painting
  reads, so a change reaches one phase of one element.
- **Repaint** (`region`): an update returns the rectangles of the window that are different. A test
  compares painting only those with painting everything, pixel by pixel, through random changes.
- **Building blocks** (`view`): text, frames, rows and columns, structure that changes, lists that only
  hold the rows in view, a canvas drawn by hand, and buttons and check boxes that know how to behave and
  leave the look to a function.
- **Text that is written** (`field`, `history`): caret, selection, undo, clipboard, input methods and text in
  both directions. The host lays the text out (`text`); the look is a function here too.
- **Input and accessibility** (`event`, `access`): pointers, wheel, keys, focus, and the tree a screen
  reader needs.

The crate's documentation has a small example, and `nodui-kit-egui` has a catalogue in a window. What is
missing is in `docs/framework/capabilities.md`; how it works and why, in `docs/framework/architecture.md`.

## Input during display changes

Pass the new logical size to `Ui::resize` and the available popup area to
`Ui::set_overlay_bounds` before dispatching events. When the scale changes text
metrics, call `Ui::invalidate_all` with the new measurer settings in place.
`Ui::event` resolves the initial layout even when input arrives before the
first paint. After a viewport change, `Ui::tell`, `Ui::activate` and
`Ui::tree_action` check their targets against the updated layout. Hosts that
query semantic nodes to route actions can call `Ui::prepare_input` first.

The next `Ui::update` paints and returns the accumulated damage. Its `Ui::work`
includes any layout done to route input. Until that update, the counters still
describe the last completed frame. The `display_changes` tests exercise a press
across a resize and a click in the same pass as a scale change with simulated
input. Testing a live move between physical monitors is still pending.

## Lists with variable row heights

Use `view::list` for uniform rows. For a fixed number of rows of different heights, give
`view::variable_list` a shared `view::RowHeights`. The app supplies measurements through
`set(index, height)`. A gap separates rows and adds nothing after the last row.
The index keeps sums for ranges with overrides. Returning a row to the estimate frees
unneeded branches. Both updating a height and looking up the row at a pixel offset follow
at most one path through the tree. The list keeps a pixel offset when a row changes.

In `a_million_variable_rows_build_only_the_view_and_the_margin`, the 240 × 120 view uses
20-pixel rows with two overrides. Jumping to row 900,000 builds at most 14 rows including
the margin. Resizing a row below the view builds and paints zero rows. Resizing the first
visible row from 32 to 37.5 pixels repaints one and reuses the rest. The test compares
the resulting commands and positions with both a full repaint and a freshly built list.

## Measuring rows automatically

Use `view::measured_list(count, estimate, gap, scroll, row)` for wrapped text and
other rows that can report a natural height. The list measures the mounted rows
at the available width, with a one-pixel minimum. Unseen rows use the estimate.
It forgets measurements for the old width on a resize. A change to offscreen
content takes effect when the row is mounted again.

The first visible row and the offset within it stay in place when possible.
A shorter row that loses the old offset starts at the top. When scrolled to the
bottom, the last row stays against the bottom edge. The thumb and total height
remain approximate while rows are unknown. As in the other virtual lists, the
safety limit is 1,000 mounted rows per list.

## Tables with a large number of rows and columns

`view::grid` takes a `view::Grid` and a builder receiving the row and column.
Supply one sparse `RowHeights` per axis. Each mounted row owns its cell keys.
Use `show_cell(row, column)` after layout to reveal an item, or scroll the
two axes separately with `x` and `y`. Arrow keys follow the current sizes.
Home and End move horizontally. With the command modifier they move both
axes. Shift with Page Up or Page Down moves by a viewport width.

With 1,048,576 rows of 20 pixels and 16,384 columns of 80 pixels, the
320 × 120 test viewport shows 24 cells. After a jump into the interior it
holds 80 cells including the margin, ten row containers and the table.
A one-column step builds ten new cells. A one-row step builds one row and
eight cells. Changing a single signal in a cell repaints just that cell.

The counts are fixed. The app supplies explicit sizes and stores edits
across eviction. At most 1,000 items per axis and 16,384 cells are mounted.
If smaller cells would exceed that budget part of the view may be blank.
A horizontal touch drag can start on a scrollable table. It cancels a cell
press even at the edge, including when a parent owns the overscroll.
A vertical list keeps its previous behavior.

Use `view::grid_with_headers` to reserve a fixed top band, a left band or
both. Pass the size of the corner, a corner view, a column builder, a row
builder and the cell builder. A zero width omits row labels and a zero
height omits column headings. The corner appears when both bands are in
use. Labels share the body's mounted ranges and fractional positions.
Each band clips its children to keep the corner clear. Touch and wheel
motion on a label use the same scroll state as motion on the body.

For a 56 × 24 corner and a 376 × 144 view the body still measures 320 × 120.
At the same interior position as above, the two bands add eight column
headings and ten row labels. A one-column step builds one new heading and
ten cells. A one-row step builds one new label, one row and eight cells.

### Selecting a rectangle

Wrap a `Grid` in `GridSelection::new` and use its `table` or `with_headers`
builder. A nonempty sheet starts at (0, 0). The selection keeps an anchor
and an active cell, both zero-based. The inclusive rows and columns in
`current()` work in both directions. Use `selected(row, column)` for a
reactive cell decoration. The application supplies the visual treatment.

- Arrows move by one cell. Home and End move to the first and last column.
  Ctrl or Cmd with these keys moves to an edge or a corner. Page Up and
  Page Down use the measured row positions and the body height.
- Shift extends from the anchor. Ctrl or Cmd with A selects the entire
  sheet without scrolling. Escape collapses a range to the active cell.
- Press and drag across visible cells, Shift-click, or tap. A touch pan
  cancels the pending tap. A heading or a gap cannot start a range.
  Inner controls still handle their own events first.

Only the selectable variants use these keys. A plain table retains its
scroll shortcuts.

With a frame clock, holding the mouse or pen outside the table body moves
the viewport and extends the range. Each axis moves independently. The
speed increases with the distance outside the view up to 1,600 logical
pixels per second. A long pause contributes at most 50 ms of motion.
The anchor stays fixed, even while the original cell is unmounted.
Returning inside, releasing, losing focus or cancelling stops this motion.
A touch drag still pans. Without a clock the selection reaches the nearest
visible edge and the view stays put.

Cell editing, a horizontal scroll bar and application integration remain open.

## Expandable trees

Use `view::Outline::new(count, branches, height)` for a fixed tree or forest in
preorder. A branch occupies a half-open range from its own index through the
end of its descendants. Supply those ranges in order of start. Omit leaves.
For example, with 8 items, `[0..6, 1..4]` starts with 0, 6 and 7 visible.
Opening 0 adds 1, 4 and 5. Opening 1 also shows 2 and 3. A folded ancestor
remembers which inner branches were open.

`row(position)` returns a stable source index, depth, parent and branch flag.
`position(index)` performs the reverse lookup for visible rows. Use
`view(builder)` with reactive properties for `current()` and `is_open(index)`.
A click or tap selects the row and toggles a branch. Right opens a branch or
enters it. Left closes it or moves to its parent. Enter and Space toggle.
Up, Down, Home, End and the page keys move among visible rows.

Pass a search result to `reveal(index)` to open its ancestors, select the
source item and bring it into view. The target's own expansion and unrelated
branches keep their state. The call returns false for an invalid index.
`select(index)` still accepts visible rows only.

`set_subtree(index, open)` changes a visible branch and every nested branch,
including choices remembered inside a folded subtree. `set_all(open)` applies
to all roots and their descendants. Both return true only for a change.
Folding moves the selection and the top row to their respective visible
ancestors if needed. A surviving top row keeps its fractional offset up to
the new scroll limit. Each of these operations rebuilds the index at most once.

Folding rebuilds a sparse index in linear time in the number of branches.
A lookup uses binary search. Leaves outside the viewport require no individual
storage in the index. The list shares its four-row margin on each side and
1,000-row cap with plain lists. A test in a 240 × 120 viewport with 20-pixel
rows and two branches in 100 million source rows mounts at most 16 elements
including the list and keeps the top row at the same fractional offset.

The app supplies the appearance. The host exposes a tree with one keyboard
focus target. Each mounted row reports its zero-based level, selection and
position in the visible projection. Only branches report expansion. The host
uses flattened positions across the whole tree.
The selected item becomes the active descendant while mounted.

`view` keeps a text row's label. Use
`outline.named_view("Files", |row| file_name(row.index), draw_row)` for a
tree name and item names independent of icons or visual badges. The name
callback runs during semantic queries, only for mounted tree items. A row
root that is itself a button or field keeps its control role. Wrap such a
control in a row to expose both the tree item and the control.

The egui host sends select, expand and collapse requests to the tree by
stable node identity. Disabled, hidden and expired targets are ignored.
The AccessKit tests use synthetic requests. Real reader sessions, changes
to the hierarchy in place, variable heights and app integration remain open.
