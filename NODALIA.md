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
