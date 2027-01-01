# Nodui: instructions for agents

Engineering rules for every Nodalia repository: [getnodalia/foundation](https://github.com/getnodalia/foundation)
([engineering](https://github.com/getnodalia/foundation/blob/main/standards/engineering.md),
[CI](https://github.com/getnodalia/foundation/blob/main/standards/ci.md),
[security](https://github.com/getnodalia/foundation/blob/main/standards/security.md),
[dependencies and licences](https://github.com/getnodalia/foundation/blob/main/standards/dependencies.md),
[release](https://github.com/getnodalia/foundation/blob/main/standards/release.md)).

## What this is

Nodui: a general UI framework in Rust that anyone can use, made by Nodalia and used by its apps. Its engine is based on egui 0.37.0. Licence: MIT OR Apache-2.0,
upstream credited in `NOTICE`. `NODALIA.md` says how apps pin it. Nodalia's look (palette, widgets,
icons) is not here: it is `nodalia-theme`, in getnodalia/nodalia-design, on top of this engine.

## Architecture

`ARCHITECTURE.md` is upstream's crate map. In short: `emath` and `ecolor` → `epaint` (shapes, text) →
`egui` (the library) → `egui-winit`, `egui-wgpu`, `egui_glow` (integrations) → `eframe` (the app
framework). `egui_extras` and `egui_kittest` sit beside them.

`crates/nodui-kit-core` is Nodui's own core, which will replace the derived engine step by step: state,
element tree, layout, damage, components. It takes nothing from egui, has no dependencies, and must stay
that way. `crates/nodui-kit-egui` shows it inside egui apps. `crates/nodui-controls` are the
controls of an app made with both, which an app's panels use in place of egui's. Design, maturity, roadmap, benchmarks and
what is ours: `docs/framework/`.

`winit/` is Nodalia's winit, a Cargo workspace of its own; its changes go in `winit/PATCHES.md`.

## Build and test

```bash
scripts/fetch_snapshots.py                       # once: the reference images of the snapshot tests
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-features --all-targets -- -D warnings
cargo clippy --locked -p egui_demo_app --lib --target wasm32-unknown-unknown -- -D warnings
cargo test --locked --workspace --all-features --no-fail-fast
cargo test --locked --manifest-path winit/Cargo.toml --lib --tests
```

The snapshot tests need a Vulkan driver; on Linux without a GPU, `mesa-vulkan-drivers`.

## Rules

- A change to the engine gets a row in `PATCHES.md` (what, why, upstream status, author) and a test
  that fails without it. Keep patches small and separate, so they survive the next upstream release.
- The core never does more work than a change needs: tests count it (`Ui::work`) and compare partial
  frames with whole ones. Claims about speed come with a benchmark, and `docs/framework/` says what each
  part can do and what it cannot, never more than the tests show.
- When you port someone else's commit, keep its author (`git am`, `git cherry-pick`) and credit new
  authors in `NOTICE`. Never rewrite where a change came from.
- Keep the public API compatible with upstream's: third-party egui crates build against it.
- Crate names and versions stay upstream's; `VERSION` is ours.
- Reference images change only when the rendering change is intended, and the pull request shows it.
- No Git LFS.

## Release

A pull request that raises `VERSION` and adds `docs/release-notes/vX.Y.Z.md` releases it when it merges:
`release-auto.yml` tags the merge and publishes the notes. Nobody pushes a tag by hand. Apps then move
their pin to that tag's commit.
