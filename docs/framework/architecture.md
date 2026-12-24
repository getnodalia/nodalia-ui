# Architecture of Nodalia UI's own core

Decided 2026-12-22. Status: first cycle done, in `crates/nodalia-ui-core`.

## The problem

egui describes the whole interface in every frame. That is simple and it is why the apps got this far,
but every frame costs as much as everything in view, whether anything changed or not, and there is
nothing that remembers an element between frames: no place for its layout, its drawing or its state
except what each widget hides in a map.

## The decision

A tree of elements that stays in memory, with fine-grained reactive state.

- A **signal** holds a value. A **memo** is computed from signals, and only when it is read. A
  **tracker** notes what a piece of code read.
- Every element has two trackers, one for its **layout** and one for its **painting**. Changing a signal
  marks the phases that read it and nothing else. There is no comparison of trees, because no second tree
  is ever built.
- **Layout** goes down with limits and up with sizes. An element is laid out again when its limits or
  something it read changed, and its parent only if its size came out different.
- **Painting** fills a list of commands that the element keeps. An element that only moved is not
  painted again.
- An update returns the **damage**: at most eight rectangles of the window. A renderer that keeps the last
  frame draws those; one that does not, draws everything from the kept commands.
- A **canvas** is drawn by hand with the same commands, for editors, plots and viewers, where describing
  thousands of shapes as elements would be the wrong tool.
- **Behaviour has no look.** `button` knows about capture, cancelled presses, Enter and Space; a function
  draws it from its state. Themes belong to whoever makes them: Nodalia's is in nodalia-design.
- **Text that is written** belongs to the core: caret, selection, undo and what each key does. The host lays the
  text out and answers where each place is. The caret is an element of its own, so it blinks and moves without
  painting the text again.
- The core has **no dependencies**. The host measures text and draws.

## What others do

| | Between frames | What a change costs | What is drawn again |
|---|---|---|---|
| egui 0.37 | nothing but widget state | everything in view | the window |
| [Slint](https://docs.rs/crate/i-slint-core/latest/source/partial_renderer.rs) | elements and their properties | the properties that depend on it | up to three rectangles, in its software renderer |
| [Xilem](https://docs.rs/crate/xilem/latest/source/ARCHITECTURE.md) | widgets, and the last view tree | building views and comparing them | see its renderer |
| [GPUI](https://zed.dev/blog/this-month-in-gpui-2026-11) | cached views, layout nodes and text | the views up to the root | the scene |
| [Qt Quick](https://doc.qt.io/QT-6/qtquick-visualcanvas-scenegraph-renderer.html) | the scene graph and its batches | the bindings that depend on it | the window, from kept batches |

Ours is closest to Slint in how changes travel, with an interface written in plain Rust instead of a
language of its own. This table comes from their documentation; none of them has been measured here.

## How apps get there

`nodalia-ui-egui` shows a core interface inside an egui app: it uses the app's fonts, takes part in focus
and clicks, and gives its elements to the screen reader. An app moves one panel at a time and nothing has
to be rewritten at once. egui stays underneath until the core has its own renderer and window.

## What was left out on purpose

- **Threads.** A tree belongs to one thread. Work in other threads comes back through the host.
- **Two-pass layout.** Asking children for their natural size before laying them out doubles the cost at
  every level of nesting. `Align::Stretch` needs a limit from the parent instead.
- **Comparing with a copy of the state.** Signals say what changed; nothing has to be found out.

## On top of the rest

A menu, a dialog or a hint is an element like the others: it belongs to the one it opens from, and goes
away with it. What makes it an overlay is `Widget::overlay`, which the tree asks once:

- **Place.** Its parent has no say. It goes beside the parent, on the other side when there is more room,
  and inside the bounds the host gives: the whole window, even when the interface is only a panel of it.
- **Order.** `replay` hands overlays out last, in the order they were opened, with their layer. The damage
  is worked out as for any element, so opening a menu repaints the menu.
- **Input.** While a menu or a dialog is open nothing under it is reached. `Ui::holding` lists what can be:
  a menu, the menus it came from, and the dialog they are in. Tab goes round inside, Escape closes the one
  on top, and the keyboard goes back to who had it.

Whether an element can be used comes down the tree with its place, like what cuts it. Disabling a part
therefore paints nothing again: the same commands are handed out with less opacity.

## Things that move

The host says the time with `Ui::tick` at the start of a frame. An element that is on its way somewhere asks
for the next frame, from its events or while it paints, and gets `Event::Frame` with the seconds since it
asked. Nothing asks when nothing moves, so a still window needs no frames. Without a clock everything
jumps to its end, which is what a test or a picture made without a window wants.

- **The offset of a scroll stays inside its limits.** What gives way past an end is `Scroll::stretch`, apart from
  it: the app never reads an offset that is not one, and the rows to build do not depend on it.
- **Steps are exact.** `motion.rs` solves the coasting and the spring over the time of the frame, and a pull
  past an end over all of the gesture, so the frame rate does not change where things go.
- **Who gives way.** First whoever can use the gesture, from the inside out. Only if nobody can, and nothing of
  the host around scrolls, it comes back as `Event::Overscroll`.
- **A finger presses until it moves.** Past six pixels it scrolls, the press is cancelled, and a finger that
  stops something that was moving presses nothing. Whoever follows the pointer, like the thumb of a scroll
  bar, takes it with `capture_pointer` and keeps it; a button takes it with `capture_press`.
