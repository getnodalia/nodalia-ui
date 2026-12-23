# Benchmarks

```bash
cargo bench -p nodalia-ui-egui --bench compare
```

The same content is made with egui and with the core shown inside egui: a panel of 480 labels, all in
view, and a list of 100,000 rows of three texts that moves 7 points per frame. The benchmark first checks
that both panels show the same texts in the same cells. egui's text cannot be selected here, because the
core's cannot yet.

- **shapes**: what the app does to have the shapes of a frame.
- **frame**: that, and turning them into triangles. egui does this for the whole window in both cases.

## 2026-12-23, writing in a field

The same virtual machine, one window with one field, one whole pass (input, layout and shapes). Both fields are
checked to hold the same text first. Each key writes another letter than the one before: with the same one,
egui finds the layout it kept two frames ago, which does not happen to a person who writes.

| Pass | egui | Core inside egui | egui / core |
|---|--:|--:|--:|
| A name, a letter written | 9.9 µs | 14.1 µs | **0.7: the core is dearer** |
| A name, the caret goes left and right (2 passes) | 11.7 µs | 14.8 µs | **0.8: the core is dearer** |
| A name, nothing | 4.9 µs | 4.4 µs | 1.1 |
| 2,000 lines, a letter written | 486 µs | 475 µs | 1.0 |
| 2,000 lines, the caret goes left and right (2 passes) | 99.9 µs | 16.5 µs | 6 |
| 2,000 lines, nothing | 34.5 µs | 4.7 µs | 7 |

In a long text nearly all of a key's cost is the layout, which is the same code for both. In a short one the
core pays about 4 µs for keeping a tree. Undo keeps what changed instead of whole copies of the text, but its
memory was not measured.

## 2026-12-23, trackers made only when there is something to remember

Most elements of a tree read nothing that can change, and each made two trackers anyway. A tracker is now made
the first time a layout or a painting reads something, and keeps what it calls in the same allocation. The
`first_frame` case, the binaries built from before and after, run one after the other three times on the same
4-core virtual machine:

| First frame, shapes | Before | After |
|---|--:|--:|
| egui | 1.97 · 2.03 · 1.87 ms | 2.16 · 1.93 · 2.08 ms |
| Core inside egui | 2.47 · 2.60 · 2.56 ms | 2.18 · 2.13 · 2.42 ms |
| Core / egui | 1.25 · 1.28 · 1.37 | 1.01 · 1.11 · 1.16 |

Instructions, which do not vary: 1.5 million fewer per first frame of the 480 cells, about 5 % of the core's.
The time gained is larger than that in every run; it is not known why. Timed apart over 20 runs, drawing a
first frame now costs the core what it costs egui (1,828 and 1,846 µs, medians), making the tree takes
128 µs where it took 189, and dropping it 115 µs where it took 148.
**The core is still behind:** making and dropping the tree is work that egui does not have.

## 2026-12-23, kept shape plans

Laying out text was 72 % of the core's first frame and 83 % of egui's. 41 % of that was working out, for every
label again, which features and lookups of the font apply to its script. A face now keeps those plans, for
egui and for the core. The same machine as below, nothing else running, before and after one after the other,
two runs:

| First frame, shapes | Before | After |
|---|--:|--:|
| egui | 3,647 · 3,839 µs | 2,489 · 2,333 µs |
| Core inside egui | 4,202 · 5,144 µs | 2,885 · 2,503 µs |
| Core / egui | 1.15 · 1.34 | 1.16 · 1.07 |

Instructions of 20 first frames, which do not vary: egui 721 to 436 million, the core 835 to 549 million.
**The core is still behind**, and no longer inside the frame (418 million against 412): what is left is
making and dropping 480 signals and their views.

## 2026-12-23, cycle 2

The same benchmark after overlays, disabled parts, scroll bars, named faces and stacks. A virtual machine
with 4 cores and nothing else running, two runs, the middle estimate of each. The machine is not the one of
cycle 1 and is faster for both, so compare the last column, not the times.

| Case | egui | Core inside egui | egui / core |
|---|--:|--:|--:|
| One label changes, shapes | 466 · 585 µs | 47 · 54 µs | 10 to 11 |
| One label changes, frame | 623 · 614 µs | 190 · 242 µs | 2.5 to 3.3 |
| Nothing changes, shapes | 518 · 484 µs | 27 · 26 µs | 18 to 20 |
| Nothing changes, frame | 701 · 723 µs | 111 · 110 µs | 6.3 to 6.6 |
| List scrolls, shapes | 228 · 179 µs | 71 · 59 µs | 3.0 to 3.2 |
| List scrolls, frame | 201 · 186 µs | 80 · 79 µs | 2.4 to 2.5 |
| First frame, shapes | 2,805 · 2,950 µs | 4,940 · 3,267 µs | **0.6 to 0.9: the core is slower** |

What cycle 2 added costs nothing that these cases can see. The first frame is still behind.

The core by itself takes 0.49 to 0.52 µs to change one label among 100, among 1,000 and among 10,000.

## 2026-12-22, cycle 1

A virtual machine with 4 cores of a 2.1 GHz Xeon and nothing else running, engine 0.3.0, Rust 1.95. Two
runs, and the middle estimate of each: the machine varies by up to a third between runs, so smaller
differences say nothing.

| Case | egui | Core inside egui | egui / core |
|---|--:|--:|--:|
| One label changes, shapes | 728 · 632 µs | 86 · 60 µs | 8 to 11 |
| One label changes, frame | 879 · 1,139 µs | 377 · 336 µs | 2.3 to 3.4 |
| Nothing changes, shapes | 817 · 905 µs | 35 · 37 µs | 23 to 25 |
| Nothing changes, frame | 1,059 · 1,130 µs | 168 · 215 µs | 5 to 6 |
| List scrolls, shapes | 227 · 338 µs | 128 · 94 µs | 1.8 to 3.6 |
| List scrolls, frame | 320 · 422 µs | 131 · 135 µs | 2.4 to 3.1 |
| First frame, shapes | 4,511 · 3,635 µs | 5,607 · 5,953 µs | **0.6 to 0.8: the core is slower** |

The core by itself, with text of a fixed width, takes 0.65 to 0.9 µs to change one label among 100, among
1,000 and among 10,000: the cost does not follow the size of the interface.

## What this does not say

- **Nothing about the GPU**, about memory, or about how long until a click is on the screen.
- **Nothing about other frameworks.** Only egui was measured.
- **egui also rests when nothing happens.** "Nothing changes" matters when something else in the window
  asks for frames: an animation, a moving pointer, a viewport that plays.
- The first frame is slower because the signals and the tree have to be made. It happens once per panel, but
  it is a loss, and the next cycles should bring it down.
- The list costs the core more than a changed label because rows come in and are built.
