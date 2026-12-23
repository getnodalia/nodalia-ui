//! The same content made with egui and with the core shown inside egui, on the CPU, with no window.
//!
//! `pass` is what an app pays to have the shapes of a frame; `frame` adds turning them into triangles,
//! which egui does for the whole window in both cases. `docs/framework/benchmarks.md` says how to read
//! the results and what they leave out.

use core::hint::black_box;
use std::rc::Rc;

use criterion::{Criterion, criterion_group, criterion_main};
use egui::{Context, Pos2, RawInput, Ui, vec2};
use nodalia_ui_core::geometry::Size;
use nodalia_ui_core::reactive::Signal;
use nodalia_ui_core::scene::FixedMeasurer;
use nodalia_ui_core::view::{Align, View, column, list, row_with, sized, text};
use nodalia_ui_egui::Host;

const WINDOW: egui::Vec2 = vec2(1200.0, 800.0);
/// All in view.
const ROWS: usize = 40;
const COLUMNS: usize = 12;
const CELL: egui::Vec2 = vec2(96.0, 18.0);
const LIST: usize = 100_000;

fn context() -> Context {
    let ctx = Context::default();
    ctx.all_styles_mut(|s| {
        // The core's text cannot be selected yet, so egui does not pay for it either.
        s.interaction.selectable_labels = false;
        s.spacing.item_spacing = egui::Vec2::ZERO;
        s.spacing.interact_size = CELL;
        s.override_font_id = Some(egui::FontId::proportional(14.0));
    });
    ctx
}

fn pass(ctx: &Context, tessellate: bool, add: impl FnMut(&mut Ui)) {
    let input = RawInput {
        screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, WINDOW)),
        ..RawInput::default()
    };
    let mut output = ctx.run_ui(input, add);
    output.textures_delta.clear();
    if tessellate {
        black_box(ctx.tessellate(output.shapes, output.pixels_per_point));
    } else {
        black_box(output.shapes);
    }
}

fn egui_panel(ui: &mut Ui, cells: &[String]) {
    for row in cells.chunks(COLUMNS) {
        ui.horizontal(|ui| {
            for cell in row {
                ui.add_sized(CELL, egui::Label::new(cell.as_str()));
            }
        });
    }
}

fn core_panel(cells: &[Signal<String>]) -> View {
    column(cells.chunks(COLUMNS).map(|row| {
        row_with(
            0.0,
            Align::Start,
            row.iter()
                .map(|c| sized(Some(CELL.x), Some(CELL.y), text(c.clone()))),
        )
    }))
}

/// Every text of a frame that can be seen, with its place.
fn seen(ctx: &Context, add: impl FnMut(&mut Ui)) -> Vec<(String, i32, i32)> {
    let input = RawInput {
        screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, WINDOW)),
        ..RawInput::default()
    };
    let mut output = ctx.run_ui(input, add);
    output.textures_delta.clear();
    let mut all = Vec::new();
    let mut pending: Vec<_> = output
        .shapes
        .into_iter()
        .map(|c| (c.clip_rect, c.shape))
        .collect();
    while let Some((clip, shape)) = pending.pop() {
        match shape {
            egui::Shape::Vec(inside) => pending.extend(inside.into_iter().map(|s| (clip, s))),
            egui::Shape::Text(t) if t.visual_bounding_rect().intersects(clip) => {
                // The cell it is in: the two center text in a cell in ways of their own.
                let rect = t.visual_bounding_rect();
                let row = (rect.center().y / CELL.y).floor() as i32;
                let column = (rect.left() / CELL.x).floor() as i32;
                all.push((t.galley.text().to_owned(), column, row));
            }
            _ => {}
        }
    }
    all.sort();
    all
}

/// A comparison of two different things would say nothing.
fn check_same_panel() {
    let ctx = context();
    let cells = labels();
    let egui = seen(&ctx, |ui| egui_panel(ui, &cells));
    let signals: Vec<_> = cells.into_iter().map(Signal::new).collect();
    let mut host = Host::new(core_panel(&signals));
    let core = seen(&ctx, |ui| {
        host.show(ui, WINDOW);
    });
    assert_eq!(egui.len(), ROWS * COLUMNS, "some cells are out of view");
    assert_eq!(egui, core, "the two do not show the same");
}

fn labels() -> Vec<String> {
    (0..ROWS * COLUMNS).map(|i| format!("value {i}")).collect()
}

fn panel(c: &mut Criterion) {
    check_same_panel();
    for (case, change) in [("one_label_changes", true), ("nothing_changes", false)] {
        for (kind, tessellate) in [("pass", false), ("frame", true)] {
            let mut group = c.benchmark_group(format!("panel_480/{case}/{kind}"));
            group.bench_function("egui", |b| {
                let ctx = context();
                let mut cells = labels();
                let mut n = 0_u64;
                pass(&ctx, tessellate, |ui| egui_panel(ui, &cells));
                b.iter(|| {
                    if change {
                        n += 1;
                        cells[100] = format!("value {}", n % 1000);
                    }
                    pass(&ctx, tessellate, |ui| egui_panel(ui, &cells));
                });
            });
            group.bench_function("core_in_egui", |b| {
                let ctx = context();
                let cells: Vec<_> = labels().into_iter().map(Signal::new).collect();
                let mut host = Host::new(core_panel(&cells));
                let mut n = 0_u64;
                pass(&ctx, tessellate, |ui| {
                    host.show(ui, WINDOW);
                });
                b.iter(|| {
                    if change {
                        n += 1;
                        cells[100].set(format!("value {}", n % 1000));
                    }
                    pass(&ctx, tessellate, |ui| {
                        host.show(ui, WINDOW);
                    });
                });
            });
            group.finish();
        }
    }

    // Glyphs are already in the atlas; the interface is new. egui has nothing to build, so this is
    // where keeping a tree costs.
    let mut group = c.benchmark_group("panel_480/first_frame/pass");
    group.bench_function("egui", |b| {
        let ctx = context();
        let cells = labels();
        b.iter(|| {
            // Without the text egui kept from the pass before.
            pass(&ctx, false, |_| {});
            pass(&ctx, false, |_| {});
            pass(&ctx, false, |ui| egui_panel(ui, &cells));
        });
    });
    group.bench_function("core_in_egui", |b| {
        let ctx = context();
        let cells = labels();
        b.iter(|| {
            pass(&ctx, false, |_| {});
            pass(&ctx, false, |_| {});
            let cells: Vec<_> = cells.iter().cloned().map(Signal::new).collect();
            let mut host = Host::new(core_panel(&cells));
            pass(&ctx, false, |ui| {
                host.show(ui, WINDOW);
            });
        });
    });
    group.finish();
}

/// A list of 100,000 rows of three texts that moves 7 points in every pass.
fn scroll(c: &mut Criterion) {
    let cell = |i: usize, column: usize| match column {
        0 => format!("row {i}"),
        1 => format!("{} KB", i % 977),
        _ => format!("item-{}", i % 31),
    };
    let end = (LIST as f32 - 100.0) * CELL.y;
    for (kind, tessellate) in [("pass", false), ("frame", true)] {
        let mut group = c.benchmark_group(format!("list_100k/scroll/{kind}"));
        group.bench_function("egui", |b| {
            let ctx = context();
            let mut offset = 0.0_f32;
            b.iter(|| {
                offset = (offset + 7.0) % end;
                pass(&ctx, tessellate, |ui| {
                    egui::ScrollArea::vertical()
                        .auto_shrink(false)
                        .vertical_scroll_offset(offset)
                        .show_rows(ui, CELL.y, LIST, |ui, rows| {
                            for i in rows {
                                ui.horizontal(|ui| {
                                    for column in 0..3 {
                                        ui.add_sized(CELL, egui::Label::new(cell(i, column)));
                                    }
                                });
                            }
                        });
                });
            });
        });
        group.bench_function("core_in_egui", |b| {
            let ctx = context();
            let offset = Signal::new(0.0);
            let view = list(LIST, CELL.y, offset.clone(), move |i| {
                let cells = (0..3).map(|c| sized(Some(CELL.x), Some(CELL.y), text(cell(i, c))));
                row_with(0.0, Align::Start, cells)
            });
            let mut host = Host::new(view);
            b.iter(|| {
                offset.update(|o| *o = (*o + 7.0) % f64::from(end));
                pass(&ctx, tessellate, |ui| {
                    host.show(ui, WINDOW);
                });
            });
        });
        group.finish();
    }
}

/// The core by itself, with text of a fixed width: how its cost grows with the interface.
fn core_alone(c: &mut Criterion) {
    let mut group = c.benchmark_group("core_alone/one_label_changes");
    for count in [100, 1_000, 10_000] {
        let cells: Vec<_> = (0..count).map(|i| Signal::new(format!("{i:05}"))).collect();
        let size = Size::new(WINDOW.x, WINDOW.y);
        let mut ui =
            nodalia_ui_core::tree::Ui::new(core_panel(&cells), size, Rc::new(FixedMeasurer));
        ui.update();
        let mut n = 0_u64;
        group.bench_function(count.to_string(), |b| {
            b.iter(|| {
                n += 1;
                cells[50].set(format!("{:05}", n % 1000));
                black_box(ui.update())
            });
        });
    }
    group.finish();
}

criterion_group!(benches, panel, scroll, core_alone);
criterion_main!(benches);
