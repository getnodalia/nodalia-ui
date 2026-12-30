# Roadmap of the framework

Each cycle ends in a pull request with tests and measurements. The order follows what lets a real panel
move, not the length of the list.

| Cycle | What | Done when |
|---|---|---|
| 1 ✓ | State, tree, layout, damage, basic components, host inside egui, comparison with egui | this document's first version |
| 2, first part ✓ | Overlays, scroll bars, disabled parts, pointer shapes | their rows in `capabilities.md` |
| 2, second part ✓ | A clock, inertia, the bounce at an end, a finger that scrolls | a list moves like one of egui's under the same gesture |
| 2, third part | Tokens for themes; first panel of a real app (Ábaco) behind a switch | the panel looks and behaves the same, and its frame is cheaper |
| 3, first part ✓ | Text editing: selection, undo, IME, bidirectional text, clipboard | it does the same as egui's field in long random sessions |
| 3, second part | A field in a real app; passwords, a menu of its own, tabs, the primary selection of X11 | someone writes in it every day |
| 4, first part ✓ | Lists with different row heights supplied by the app | `rows::tests` covers changing a height and seeking into a million rows |
| 4, second part ✓ | Measure mounted rows as content wraps | `view::measure::tests` covers width changes, unstable estimates and preserving the visible row |
| 4, third part ✓ | Virtualize both axes of a table with explicit sizes | `view::grid::tests` bounds mounts and checks scrolling, resizing and repaint |
| 4, fourth part ✓ | Keep a corner and virtual headings fixed on their respective axes | `view::grid::tests` covers clipping, input and retained layout |
| 4, fifth part ✓ | Select a rectangle by key, pointer or touch | `view::grid::tests` covers eviction, cancellation and cell-level repaint counts |
| 4, sixth part ✓ | Extend a range outside the viewport with a held mouse or pen | `view::grid::tests` covers two axes, frame cadence, cancellation and header alignment |
| 4, seventh part ✓ | Fold a virtual tree of fixed-height rows | `view::outline::tests` covers nested expansion, stable identities, recentering and navigation |
| 4, eighth part ✓ | Reveal a source item and fold or expand branches together | `view::outline::tests` covers independent anchors and a 20,000-level path in 100 million source rows |
| 4, ninth part ✓ | Tree semantics and actions in the AccessKit host | `view::outline::tests` covers lazy names, embedded controls and disabled rows. `outline_access` drives a nested tree through the host |
| 4, tenth part ✓ | Resolve input targets after changes to the viewport or scale | `display_changes` exercises both the core and the host, including a press across a resize and the first idle frame |
| 4, next | Application trials, real screen readers and mutable topology | Celdas's grid and Torno's tree as test loads |
| 5 | Our own renderer over `wgpu`: kept geometry, damage, loss of the GPU | equal pictures to the current one, and less CPU and GPU time in the comparison |
| 6 | Inspector, tree viewer and profiler inside any app; catalogue on the web | usable from Código |
| 7 | Touch, pens and gestures; animation | what `nodalia-ui` 0.3.0 does with pens |
| 8 | Docking, tabs, ribbon, timelines, node editor | one app of each suite |
| later | Paragraph layout, windows, Android and iOS study | |

GTK apps move only if the result is as good or better there. No app is rewritten in one go.
