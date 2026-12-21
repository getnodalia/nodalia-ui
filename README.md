# Nodalia UI

The immediate-mode interface engine behind Nodalia's Rust apps: windows, text, input and drawing on
Linux, macOS, Windows and the web. It is based on [egui](https://github.com/emilk/egui) 0.37.0, whose
own readme is in [`docs/egui-readme.md`](docs/egui-readme.md).

- [`NODALIA.md`](NODALIA.md): how an app uses it, versions, moving to a new egui.
- [`PATCHES.md`](PATCHES.md): every change relative to egui, with its author.
- [`AGENTS.md`](AGENTS.md): how to build, test and change it.

It is made for Nodalia's apps. If you want an interface library for your own project, use egui.

## Licence

MIT OR Apache-2.0, as egui. [`NOTICE`](NOTICE) credits egui's authors and the authors of each change.
