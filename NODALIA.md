# Nodalia UI

Nodalia UI is the immediate-mode UI engine behind Nodalia's Rust apps, maintained by Nodalia. It is
based on `egui` 0.37.0. `PATCHES.md` lists every change relative to upstream and who wrote it;
`NOTICE` credits the authors.

## How apps use it

The crates keep their upstream names (`egui`, `eframe`, `egui-winit`, `egui-wgpu`, `egui_glow`,
`egui_extras`...), so the engine is a drop-in `[patch.crates-io]` that also covers third-party crates
that depend on `egui`:

```toml
[patch.crates-io]
egui = { git = "https://github.com/getnodalia/nodalia-ui", rev = "<commit of a release tag>" }
# one line per egui-family crate the app uses, all with the same rev
winit = { git = "https://github.com/getnodalia/nodalia-ui", rev = "<the same commit>" }
```

The `winit` line is required: `egui-winit` uses what Nodalia added to winit. Since 0.2.0 winit is in this
repository (`winit/`, a workspace of its own, Apache-2.0; `winit/PATCHES.md`), so one commit pins both.

Pin the full commit of a release tag, never a branch, and use one release across all the apps.

## Pens and drawing tablets

A pen drives the pointer like a mouse, so buttons and menus need nothing. To draw with it, read every
point of the frame, with its pressure, instead of the last position:

```rust
for point in ui.input(|i| i.pointer_path()) {
    let width = brush_size * point.pressure().unwrap_or(1.0); // a mouse has no pressure
    let erase = point.is_eraser();
    // extend the stroke to `point.pos`; `point.pen` has the tilt and the rotation
}
```

A widget that senses clicks and drags learns that a press is a drag some points later: start its stroke
with `InputState::pointer_press_path`, which has every point since the press.

`InputState::pen` is the pen as it is now, for a cursor that shows the size of the brush while
hovering. The Painting demo is a complete example. A pen reports 130 to 300 points a second: add them
to the stroke as they come and smooth it afterwards, never skip them.

What each system tells: Windows (pointer messages, not Wintab), macOS, X11 (XInput 2), Wayland
(tablet-v2) and browsers give pressure and the eraser end; tilt and rotation where the pen has them.
The barrel buttons press the secondary or middle button everywhere; `Pen::barrel` is not known on macOS
and X11, where the driver decides what they do. iOS and Android report pens as touches, whose force
`PointerPathPoint::pressure` returns.

## Decimal comma or point

`DragValue`, `Slider` and `RangeSlider` write numbers with a point until the app says otherwise, once,
on start:

```rust
ctx.options_mut(|o| o.decimal_separator = nodalia_region::system().decimal);
```

With `','` they show `1,5` and accept `1,5`, `1.234,5` and `1.5`. A custom formatter still returns
`1.5` and a custom parser still receives it: the widget translates. Text that is not one plain number
stays as it is. Numbers an app draws itself or reads from its own `TextEdit` need `nodalia-region`.

## The own core

`crates/nodalia-ui-core` and `crates/nodalia-ui-egui` are the start of a framework that does not depend on
egui. No app uses them yet: see `docs/framework/capabilities.md` for what they can do.

## Versions

`VERSION` is Nodalia UI's own version, separate from the crates' (they stay on upstream's, `0.37.0`, so
that `egui = "0.37"` resolves to them).

## Upstream

Upstream fixes and security advisories are followed by hand. To move to a new egui release, start
from its tag and carry over the patches of `PATCHES.md`, dropping those upstream now contains.

## Reference images

The snapshot tests compare against upstream's own images. Upstream keeps them in Git LFS; here
`scripts/fetch_snapshots.py` downloads them from the upstream release and checks their SHA-256. An image
that Nodalia changes on purpose is committed instead.

Fifteen of them are committed: upstream's were drawn on a Mac's GPU, and CI here draws with Mesa's
software driver (Ubuntu 24.04), which differs by a few pixels. Unpatched egui 0.37.0 and this engine
draw all fifteen identically with that driver (checked 2026-12-21), so they still show upstream's look.
