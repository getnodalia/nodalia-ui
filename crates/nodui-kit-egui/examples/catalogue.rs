//! What the core can show today, in a window: `cargo run -p nodui-kit-egui --example catalogue`.
//!
//! With a path, it writes a picture of itself there instead and ends:
//! `cargo run -p nodui-kit-egui --example catalogue -- catalogue.png`.

use std::rc::Rc;

use nodui_kit_core::field::{FieldColors, TextField};
use nodui_kit_core::geometry::{Point, Rect, Size};
use nodui_kit_core::overlay::{OverlayKind, Placement};
use nodui_kit_core::reactive::{Memo, Signal};
use nodui_kit_core::scene::{Color, Stroke, TextStyle};
use nodui_kit_core::view::{
    Align, FrameStyle, PressState, Scroll, ScrollBarStyle, View, button, canvas, column_with,
    dynamic, empty, enabled, frame, list, menu_item, popup, row_with, scroll_bar, sized,
    styled_text, text, toggle,
};
use nodui_kit_egui::Host;

const INK: Color = Color::rgb(0x1c, 0x1f, 0x26);
const QUIET: Color = Color::rgb(0x6b, 0x72, 0x80);
const PAPER: Color = Color::rgb(0xf0, 0xf1, 0xf4);
const ISLAND: Color = Color::WHITE;
const ACCENT: Color = Color::rgb(0x2f, 0x6f, 0xeb);
const ROWS: usize = 100_000;

fn filled(fill: Color, radius: f32) -> FrameStyle {
    FrameStyle {
        fill,
        radius,
        ..FrameStyle::default()
    }
}

fn island(title: &'static str, content: View) -> View {
    let title = styled_text(title, TextStyle::new(13.0), QUIET);
    let inside = column_with(10.0, Align::Start, [title, content]);
    frame(Point::new(16.0, 14.0), filled(ISLAND, 14.0), inside)
}

/// The background of something that can be pressed, from its state.
fn background(state: &PressState, rest: Color, over: Color) -> impl Fn() -> FrameStyle + 'static {
    let state = state.clone();
    move || {
        let lit = state.hovered.get() || state.pressed.get();
        FrameStyle {
            fill: if lit { over } else { rest },
            stroke: Stroke {
                width: if state.focused.get() { 2.0 } else { 0.0 },
                color: Color::rgb(0x9c, 0xbd, 0xf8),
            },
            radius: 9.0,
        }
    }
}

fn action(label: &'static str, run: impl Fn() + 'static) -> View {
    button(label, run, move |state| {
        let look = background(&state, ACCENT, Color::rgb(0x24, 0x5c, 0xc9));
        let label = styled_text(label, TextStyle::new(14.0), Color::WHITE);
        frame(Point::new(14.0, 7.0), look, label)
    })
}

fn check(label: &'static str, on: &Signal<bool>) -> View {
    toggle(label, on.clone(), move |state, on| {
        let mark = canvas("", Size::new(18.0, 18.0), move |p, size| {
            let on = on.get();
            let fill = if on {
                ACCENT
            } else {
                Color::rgb(0xdd, 0xe0, 0xe6)
            };
            p.fill(Rect::from_size(Point::ZERO, size), 5.0, fill);
            if on {
                let tick = [(4.0, 9.5), (7.5, 13.0), (14.0, 5.5)];
                let stroke = Stroke {
                    width: 2.0,
                    color: Color::WHITE,
                };
                p.line(tick.map(|(x, y)| Point::new(x, y)), stroke);
            }
        });
        let mark = sized(Some(18.0), Some(18.0), mark);
        let label = styled_text(label, TextStyle::new(14.0), INK);
        let look = background(&state, Color::TRANSPARENT, PAPER);
        let inside = row_with(9.0, Align::Center, [mark, label]);
        frame(Point::new(6.0, 5.0), look, inside)
    })
}

fn wave(count: Signal<i32>, harmonics: Signal<bool>) -> View {
    canvas("Plot of a wave", Size::new(380.0, 180.0), move |p, size| {
        p.fill(Rect::from_size(Point::ZERO, size), 10.0, PAPER);
        let waves = count.get() as f32;
        let third = if harmonics.get() { 0.33 } else { 0.0 };
        let points: Rc<[Point]> = (0..=380)
            .map(|x| {
                let along = x as f32 / 380.0;
                let t = along * core::f32::consts::TAU * waves;
                let y = t.sin() + third * (3.0 * t).sin();
                Point::new(along * size.width, size.height * (0.5 - 0.34 * y))
            })
            .collect();
        let stroke = Stroke {
            width: 2.0,
            color: ACCENT,
        };
        p.line(points, stroke);
    })
}

const BAR: ScrollBarStyle = ScrollBarStyle {
    width: 8.0,
    resting: 3.0,
    margin: 2.0,
    track: Color::TRANSPARENT,
    thumb: Color::rgb(0xc9, 0xcd, 0xd6),
    near: Color::rgb(0xb4, 0xb9, 0xc4),
    active: Color::rgb(0x9a, 0xa1, 0xae),
    radius: 4.0,
    shortest: 28.0,
    time: 0.1,
};

/// What is on top of the rest: an island with an edge.
fn raised(inside: View) -> View {
    let style = FrameStyle {
        stroke: Stroke {
            width: 1.0,
            color: Color::rgb(0xd5, 0xd8, 0xdf),
        },
        ..filled(ISLAND, 12.0)
    };
    frame(Point::new(6.0, 6.0), style, inside)
}

/// A menu to set the number of waves, and a dialog.
fn overlays(count: &Signal<i32>, menu: &Signal<bool>) -> View {
    let dialog = Signal::new(false);
    let choices = {
        let (count, menu) = (count.clone(), menu.clone());
        move || {
            let item = |waves: i32| {
                let (count, menu) = (count.clone(), menu.clone());
                let label = format!("{waves} waves");
                let choose = move || {
                    count.set(waves);
                    menu.set(false);
                };
                menu_item(label.clone(), choose, move |state| {
                    let look = background(&state, ISLAND, PAPER);
                    let text = styled_text(label, TextStyle::new(14.0), INK);
                    let text = sized(Some(130.0), None, text);
                    frame(Point::new(10.0, 6.0), look, text)
                })
            };
            raised(column_with(2.0, Align::Start, [2, 5, 8].map(item)))
        }
    };
    let show = |open: &Signal<bool>| {
        let open = open.clone();
        move || open.set(true)
    };
    let question = {
        let (count, dialog) = (count.clone(), dialog.clone());
        move || {
            let close = dialog.clone();
            let (count, done) = (count.clone(), dialog.clone());
            let reset = move || {
                count.set(3);
                done.set(false);
            };
            let actions = [
                action("Reset", reset),
                action("Cancel", move || close.set(false)),
            ];
            let words = "Go back to three waves?";
            let inside = [
                styled_text(words, TextStyle::new(16.0), INK),
                row_with(8.0, Align::Center, actions),
            ];
            let inside = column_with(16.0, Align::Start, inside);
            raised(frame(Point::new(18.0, 14.0), filled(ISLAND, 0.0), inside))
        }
    };
    let changed = {
        let count = count.clone();
        move || count.get() != 3
    };
    let (kind, place) = (OverlayKind::Menu, Placement::Below);
    let (modal, center) = (OverlayKind::Modal, Placement::Center);
    let (open, ask) = (
        action("Waves…", show(menu)),
        action("Reset…", show(&dialog)),
    );
    let ask = popup(
        "Reset",
        dialog,
        modal,
        center,
        enabled(changed, ask),
        question,
    );
    let open = popup("Waves", menu.clone(), kind, place, open, choices);
    row_with(10.0, Align::Center, [open, ask])
}

fn sample(i: usize) -> View {
    let name = styled_text(format!("Sample {}", i + 1), TextStyle::new(14.0), INK);
    let value = format!("{:.3} V", (i as f32 * 0.37).sin());
    let cells = [
        sized(Some(150.0), None, name),
        styled_text(value, TextStyle::new(14.0), QUIET),
    ];
    let fill = if i.is_multiple_of(2) { ISLAND } else { PAPER };
    frame(
        Point::new(8.0, 3.0),
        filled(fill, 6.0),
        row_with(0.0, Align::Start, cells),
    )
}

/// A field with an edge that says when it has the keyboard.
fn field(field: TextField) -> View {
    let colors = FieldColors {
        text: INK,
        hint: QUIET,
        selection: Color::rgb(0xc6, 0xda, 0xfc),
        selected_text: None,
        caret: ACCENT,
    };
    let field = field.style(TextStyle::new(14.0)).colors(colors);
    field.padding(Point::new(10.0, 7.0)).view_with(|state| {
        canvas("", Size::ZERO, move |p, size| {
            let (width, color) = if state.focused.get() {
                (2.0, ACCENT)
            } else {
                (1.0, Color::rgb(0xd5, 0xd8, 0xdf))
            };
            let rect = Rect::from_size(Point::ZERO, size);
            p.fill(rect, 9.0, color);
            let inside = Rect::new(width, width, size.width - width, size.height - width);
            p.fill(inside, 9.0 - width, ISLAND);
        })
    })
}

/// A line, and a text with how long it is.
fn writing() -> View {
    let name = Signal::new(String::new());
    let notes = "Ada wrote the first program.\nIt was for a machine that nobody had built.";
    let notes = Signal::new(notes.to_owned());
    let long = {
        let notes = notes.clone();
        move || format!("{} characters", notes.with(|n| n.chars().count()))
    };
    let fields = [
        field(TextField::new(name).label("Name").hint("Name")),
        field(TextField::new(notes).label("Notes").many_lines(3)),
        styled_text(long, TextStyle::new(13.0), QUIET),
    ];
    sized(Some(380.0), None, column_with(8.0, Align::Stretch, fields))
}

fn catalogue(menu: &Signal<bool>) -> View {
    let count = Signal::new(3_i32);
    let harmonics = Signal::new(true);
    let details = Signal::new(true);
    let halves = Memo::new({
        let count = count.clone();
        move || count.get() * 2
    });

    let step = |by: i32| {
        let count = count.clone();
        move || count.update(|n| *n = (*n + by).clamp(1, 12))
    };
    let shown = {
        let count = count.clone();
        move || format!("{} waves, {} half waves", count.get(), halves.get())
    };
    let counter = [
        action("Less", step(-1)),
        action("More", step(1)),
        styled_text(shown, TextStyle::new(14.0), INK),
    ];
    let options = [
        check("Third harmonic", &harmonics),
        check("Explanation", &details),
    ];
    let explanation = dynamic(move || {
        if details.get() {
            let words =
                "The plot reads two signals. When one changes, only the plot is drawn again.";
            sized(
                Some(300.0),
                None,
                styled_text(words, TextStyle::new(13.0), QUIET),
            )
        } else {
            empty()
        }
    });
    let left = [
        island("State", row_with(10.0, Align::Center, counter)),
        island(
            "Behaviour without a look",
            column_with(2.0, Align::Start, options),
        ),
        island("Text and structure", explanation),
        island("On top of the rest", overlays(&count, menu)),
        island("Text to write", writing()),
    ];
    let place = Scroll::default();
    let files = [
        list(ROWS, 24.0, place.clone(), sample).flex(1.0),
        scroll_bar(place, BAR),
    ];
    let files = row_with(4.0, Align::Stretch, files);
    let plot = wave(count, harmonics);
    let right = [
        island("Canvas", sized(Some(380.0), Some(180.0), plot)),
        island("100,000 rows", sized(Some(380.0), Some(336.0), files)),
    ];
    let title = [
        styled_text("Nodui core", TextStyle::new(22.0), INK),
        text("Elements stay in memory, and only what changes is laid out and painted."),
    ];
    let columns = [
        sized(Some(420.0), None, column_with(12.0, Align::Stretch, left)),
        column_with(12.0, Align::Stretch, right),
    ];
    let page = [
        column_with(2.0, Align::Start, title),
        row_with(12.0, Align::Start, columns),
    ];
    frame(
        Point::new(20.0, 18.0),
        filled(PAPER, 0.0),
        column_with(16.0, Align::Start, page),
    )
}

fn main() -> Result<(), Box<dyn core::error::Error>> {
    let menu = Signal::new(false);
    let mut host = Host::new(catalogue(&menu));
    let mut show = move |ui: &mut egui::Ui| {
        let size = ui.available_size();
        host.show(ui, size);
    };
    if let Some(path) = std::env::args().nth(1) {
        let mut harness = egui_kittest::Harness::builder()
            .with_size([900.0, 760.0])
            .with_pixels_per_point(2.0)
            .wgpu()
            .build_ui(show);
        harness.run();
        menu.set(true);
        harness.run();
        harness.render()?.save(path)?;
        return Ok(());
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([900.0, 760.0]),
        ..eframe::NativeOptions::default()
    };
    eframe::run_ui_native("Nodui core", options, move |ui, _| show(ui))?;
    Ok(())
}
