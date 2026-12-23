# Technological independence

What of Nodalia UI is ours, what is derived from someone else's code, and what is a dependency. Kept up
to date by whoever changes it.

- **Own**: written for Nodalia UI, with nothing taken from another project.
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
| `egui` | 70,401 | 59,250 | 11,151 | derived |
| `egui-wgpu` | 4,748 | 3,325 | 1,423 | derived |
| `egui-winit` | 15,285 | 3,515 | 11,770 | derived |
| `egui_demo_app` | 2,972 | 2,972 | 0 | derived |
| `egui_demo_lib` | 10,991 | 10,935 | 56 | derived |
| `egui_extras` | 6,556 | 6,511 | 45 | derived |
| `egui_glow` | 1,825 | 1,824 | 1 | derived |
| `egui_inspection` | 878 | 878 | 0 | derived |
| `egui_kittest` | 8,181 | 8,131 | 50 | derived |
| `egui_system_font_provider` | 376 | 376 | 0 | derived |
| `emath` | 5,056 | 5,056 | 0 | derived |
| `epaint` | 23,335 | 18,768 | 4,567 | derived |
| `epaint_default_fonts` | 114 | 114 | 0 | derived |
| `nodalia-ui-core` | 3,658 | 0 | 3,658 | **own** |
| `nodalia-ui-egui` | 1,353 | 0 | 1,353 | **own** |
| `winit` | 82,059 | 59,931 | 22,128 | derived |
| All | 255,658 | 195,192 | 60,466 | 5,011 own |

76.3 % of the lines are as upstream wrote them; 2.0 % are in parts of our own.
<!-- /table -->

## By module

| Module | Today | Origin | Next |
|---|---|---|---|
| State and reactivity | `nodalia-ui-core::reactive` | own | in use by the core |
| Element tree, layout, composition | `nodalia-ui-core::tree`, `view`; egui for the apps | own / derived | text editing and overlays, then panels of real apps |
| Events and interaction | `nodalia-ui-core::event`; egui for the apps | own / derived | gestures, drag and drop, shortcuts |
| Accessibility tree | `nodalia-ui-core::access`; `accesskit` talks to the systems | own / external | keep `accesskit` |
| Drawing commands and damage | `nodalia-ui-core::scene`, `region` | own | images, paths and gradients |
| Tessellation and GPU renderer | `epaint`, `egui-wgpu`, `egui_glow` | derived | a renderer of our own over `wgpu` that keeps the last frame |
| Text: shaping, fonts, line breaking | `epaint` over `harfrust`, `skrifa`, `unicode-*`, `vello_cpu` | derived / external | our own paragraph layout; keep the crates below it |
| Windows and system integration | `winit/`, `egui-winit`, `eframe` | derived | last: it works, it is large, and changing it brings the least |
| Components and themes | egui's, and `nodalia-theme` in nodalia-design | derived / own | components without a look in the core, themes in nodalia-design |
| GPU access | `wgpu` | external | keep |

"Keep" is a decision, not a pending task: replacing a solid crate that many projects test only to have
written it ourselves would make Nodalia UI worse.
