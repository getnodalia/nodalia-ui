# Technological independence

What of Nodui is ours, what is derived from someone else's code, and what is a dependency. Kept up
to date by whoever changes it.

- **Own**: written for Nodui, with nothing taken from another project.
- **Derived**: the code of egui or winit, with or without changes. Its licence and its authors are in
  `NOTICE`, and stay there for as long as any of it does.
- **External**: a crate used as it is published.

## The code in this repository

Made by `scripts/independence.py --write`, against egui 0.37.0 and winit 0.30.13. A changed line is not
always a line of ours: many are ports of other people's patches (`PATCHES.md`, `NOTICE`).

<!-- table -->
| Part | Lines | As upstream | Changed or new | Origin |
|---|--:|--:|--:|---|
| `ecolor` | 1,845 | 1,845 | 0 | derived |
| `eframe` | 16,025 | 11,761 | 4,264 | derived |
| `egui` | 70,744 | 59,242 | 11,502 | derived |
| `egui-wgpu` | 4,748 | 3,325 | 1,423 | derived |
| `egui-winit` | 15,301 | 3,515 | 11,786 | derived |
| `egui_demo_app` | 2,972 | 2,972 | 0 | derived |
| `egui_demo_lib` | 10,991 | 10,935 | 56 | derived |
| `egui_extras` | 6,556 | 6,511 | 45 | derived |
| `egui_glow` | 1,825 | 1,824 | 1 | derived |
| `egui_inspection` | 878 | 878 | 0 | derived |
| `egui_kittest` | 8,227 | 8,131 | 96 | derived |
| `egui_system_font_provider` | 376 | 376 | 0 | derived |
| `emath` | 5,056 | 5,056 | 0 | derived |
| `epaint` | 23,571 | 18,731 | 4,840 | derived |
| `epaint_default_fonts` | 114 | 114 | 0 | derived |
| `nodui-controls` | 5,726 | 0 | 5,726 | **own** |
| `nodui-kit-core` | 20,817 | 0 | 20,817 | **own** |
| `nodui-kit-egui` | 6,028 | 0 | 6,028 | **own** |
| `winit` | 83,108 | 59,929 | 23,179 | derived |
| All | 284,908 | 195,145 | 89,763 | 32,571 own |

68.5 % of the lines are as upstream wrote them; 11.4 % are in parts of our own.
<!-- /table -->

## By module

| Module | Today | Origin | Next |
|---|---|---|---|
| State and reactivity | `nodui-kit-core::reactive` | own | in use by the core |
| Element tree, layout, composition | `nodui-kit-core::tree`, `view`; egui for the apps | own / derived | application trials of tables and trees |
| Events and interaction | `nodui-kit-core::event`; egui for the apps | own / derived | gestures, drag and drop, shortcuts |
| Accessibility tree | `nodui-kit-core::access`; `accesskit` talks to the systems | own / external | keep `accesskit` |
| Drawing commands and damage | `nodui-kit-core::scene`, `region` | own | images, paths and gradients |
| Tessellation and GPU renderer | `epaint`, `egui-wgpu`, `egui_glow` | derived | a renderer of our own over `wgpu` that keeps the last frame |
| Text: shaping, fonts, line breaking | `epaint` over `harfrust`, `skrifa`, `unicode-*`, `vello_cpu` | derived / external | our own paragraph layout; keep the crates below it |
| Windows and system integration | `winit/`, `egui-winit`, `eframe` | derived | last: it works, it is large, and changing it brings the least |
| Components and themes | egui's, and `nodalia-theme` in nodalia-design | derived / own | components without a look in the core, themes in nodalia-design |
| GPU access | `wgpu` | external | keep |

"Keep" is a decision, not a pending task: replacing a solid crate that many projects test only to have
written it ourselves would make Nodui worse.
