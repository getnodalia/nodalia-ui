# nodalia-ui-core

Nodalia UI's own core, with no dependencies and nothing from egui in it.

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

The crate's documentation has a small example, and `nodalia-ui-egui` has a catalogue in a window. What is
missing is in `docs/framework/capabilities.md`; how it works and why, in `docs/framework/architecture.md`.
