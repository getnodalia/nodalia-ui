# Nodalia UI

Nodalia UI is the immediate-mode UI engine that every Nodalia Rust app is built on.

It is the `egui` 0.37.0 code base (MIT OR Apache-2.0, Emil Ernerfeldt, Rerun and the egui
contributors; see `LICENSE-MIT`, `LICENSE-APACHE` and the upstream `README.md`), maintained by
Nodalia with its own patches. `PATCHES.md` lists every change relative to upstream 0.37.0, including
the subtler scroll rubber band.

## How apps use it

For now the crates keep their upstream names (`egui`, `eframe`, `egui-winit`, `egui-wgpu`,
`egui_glow`, `egui_extras`, ...), so the engine is a drop-in `[patch.crates-io]` that also covers
third-party crates that depend on `egui`:

```toml
[patch.crates-io]
egui = { git = "https://github.com/getnodalia/nodalia-ui", rev = "<tag commit>" }
# ... one line per egui-family crate the app uses, all with the same rev
```

Always pin a full commit of a release tag (`nodalia-ui-0.37.N`); never a branch. Every app uses the
same rev of the same tag.

`winit` is patched in the workspace to Nodalia's winit in `getnodalia/foundation` (`vendor/winit/*`).

## Upstream

Upstream changes and security advisories are tracked by hand per release: rebase `PATCHES.md`
entries onto each new egui minor, drop a patch when upstream contains it. This repository starts
from the 0.37.0 tree plus the full patch family; the earlier history lives in
`getnodalia/foundation` (`vendor/egui/*`).

## Snapshot images

Upstream keeps its `kittest` snapshot PNGs and demo media in Git LFS. Nodalia UI does not use LFS
(free CI), so those LFS pointers were removed: the engine's snapshot tests regenerate their images
(`UPDATE_SNAPSHOTS=1`) once Nodalia stores them as plain files.
