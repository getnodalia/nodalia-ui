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
