# Nodui

A user interface framework in Rust for Linux, macOS, Windows and the web, for anyone who wants to use it.
Nodalia makes it and builds its own apps with it.

Today it is three things, and they are not equally mature:

- **The engine**: windows, text, input and drawing, immediate mode. It is what apps run on now. It is based on
  [egui](https://github.com/emilk/egui) 0.37.0 and keeps its API and crate names; egui's own readme is in
  [`docs/egui-readme.md`](docs/egui-readme.md).
- **The own core** (`crates/nodui-kit-core`, shown inside egui apps by `crates/nodui-kit-egui`): a retained,
  reactive interface written here, with no dependencies, that replaces the engine piece by piece. It is young:
  [`docs/framework/`](docs/framework/) says what each part can and cannot do, with measurements.
- **The controls** (`crates/nodui-controls`): buttons, fields, numbers, lists, sliders, colours and dialogs made on
  the own core, added to an egui panel the way egui's own are. They take the look of the app.

The crates are not on crates.io; depend on them with git and a pinned commit.

- [`NODALIA.md`](NODALIA.md): how an app uses the engine, versions, moving to a new egui.
- [`PATCHES.md`](PATCHES.md): every change relative to egui, with its author.
- [`AGENTS.md`](AGENTS.md): how to build, test and change it.

## Licence

MIT OR Apache-2.0, as egui. [`NOTICE`](NOTICE) credits egui's authors and the authors of each change.
