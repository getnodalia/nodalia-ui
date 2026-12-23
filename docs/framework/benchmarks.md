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
- The first frame is slower because the tree has to be built. It happens once per panel, but it is a
  loss, and the next cycles should bring it down.
- The list costs the core more than a changed label because rows come in and are built.
