//! The tree through its public interface: what a change costs, and that what is drawn is right.

use core::cell::RefCell;
use std::rc::Rc;

use nodui_kit_core::access::Role;
use nodui_kit_core::event::{
    Button, Cursor, Event, Key, Modifiers, Pointer, PointerKind, WheelSource,
};
use nodui_kit_core::geometry::{Point, Rect, Size};
use nodui_kit_core::overlay::{OverlayKind, Placement};
use nodui_kit_core::reactive::Signal;
use nodui_kit_core::region::Region;
use nodui_kit_core::scene::{Color, Command, FixedMeasurer, Stroke, TextStyle};
use nodui_kit_core::tree::{MAX_DEPTH, Ui, Work};
use nodui_kit_core::view::{
    Align, FrameStyle, Scroll, ScrollBarStyle, View, button, canvas, column, column_with,
    context_menu, dropdown, dynamic, empty, enabled, frame, hint, list, list_with, menu_item,
    popup, radio, row, row_with, scroll, scroll_bar, scroll_bar_across, sized, stack, styled_text,
    submenu, tab, text, toggle, toggle_button, with_cursor,
};

const W: usize = 240;
const H: usize = 160;

fn ui(view: View) -> Ui {
    Ui::new(view, Size::new(W as f32, H as f32), Rc::new(FixedMeasurer))
}

/// Pixels for tests: every command fills its shape with a colour that depends on all it says.
#[derive(Clone, PartialEq)]
struct Screen(Vec<u64>);

impl Screen {
    fn new() -> Self {
        Self(vec![0; W * H])
    }

    fn fill(&mut self, r: Rect, cut: &Rect, color: u64) {
        let r = r.intersect(cut);
        if r.is_empty() {
            return;
        }
        // The pixels whose middle is inside.
        let span = |from: f32, to: f32, end: usize| {
            let first = (from - 0.5).ceil().max(0.0) as usize;
            first..((to - 0.5).ceil().max(0.0) as usize).min(end)
        };
        for y in span(r.min.y, r.max.y, H) {
            for x in span(r.min.x, r.max.x, W) {
                self.0[y * W + x] = color;
            }
        }
    }

    fn draw(&mut self, ui: &Ui, region: &Region) {
        for cut in region.rects() {
            self.fill(*cut, cut, 1);
            ui.replay(region, |placed| {
                let cut = cut.intersect(&placed.clip);
                let opacity = placed.opacity;
                for command in placed.commands {
                    let (command, cut) = match command {
                        Command::Clipped { to, command } => {
                            (&**command, cut.intersect(&to.translate(placed.origin)))
                        }
                        command => (command, cut),
                    };
                    match command {
                        Command::Circle {
                            center,
                            radius,
                            fill,
                        } => {
                            let dot = Rect::from_size(*center, Size::new(1.0, 1.0)).expand(*radius);
                            let ink = hash(&format!("{fill:?}{opacity}"));
                            self.fill(dot.translate(placed.origin), &cut, ink);
                        }
                        Command::Ring {
                            center,
                            radius,
                            stroke,
                        } => {
                            let dot = Rect::from_size(*center, Size::new(1.0, 1.0)).expand(*radius);
                            let ink = hash(&format!("{stroke:?}{opacity}"));
                            self.fill(dot.translate(placed.origin), &cut, ink);
                        }
                        Command::Border { rect, stroke, .. } => {
                            let ink = hash(&format!("{stroke:?}{opacity}"));
                            self.fill(rect.translate(placed.origin), &cut, ink);
                        }
                        Command::Polygon { points, fill } => {
                            for p in points.iter() {
                                let dot = Rect::from_size(*p, Size::new(1.0, 1.0));
                                let ink = hash(&format!("{fill:?}{opacity}"));
                                self.fill(dot.translate(placed.origin), &cut, ink);
                            }
                        }
                        Command::Gradient { rect, left, right } => {
                            let ink = hash(&format!("{left:?}{right:?}{opacity}"));
                            self.fill(rect.translate(placed.origin), &cut, ink);
                        }
                        Command::Ramp { rect, colors, .. } => {
                            let ink = hash(&format!("{colors:?}{opacity}"));
                            self.fill(rect.translate(placed.origin), &cut, ink);
                        }
                        Command::Path { points, .. } | Command::Triangles { points, .. } => {
                            let ink = hash(&format!("{points:?}{opacity}"));
                            for at in points.iter() {
                                let rect = nodui_kit_core::geometry::Rect::new(
                                    at.x,
                                    at.y,
                                    at.x + 1.0,
                                    at.y + 1.0,
                                );
                                self.fill(rect.translate(placed.origin), &cut, ink);
                            }
                        }
                        Command::Laid {
                            at, angle, color, ..
                        } => {
                            let ink = hash(&format!("{angle}{color:?}{opacity}"));
                            let rect = nodui_kit_core::geometry::Rect::new(
                                at.x,
                                at.y,
                                at.x + 1.0,
                                at.y + 1.0,
                            );
                            self.fill(rect.translate(placed.origin), &cut, ink);
                        }
                        Command::Turned {
                            rect,
                            angle,
                            text,
                            color,
                            ..
                        } => {
                            let ink = hash(&format!("{text}{angle}{color:?}{opacity}"));
                            self.fill(rect.translate(placed.origin), &cut, ink);
                        }
                        // One is never inside another.
                        Command::Clipped { .. } => {}
                        Command::Text {
                            rect,
                            text,
                            style,
                            color,
                        } => {
                            // A cell per character, so that text that moves shows other pixels.
                            // It stays inside its box, as the text of a real font does.
                            let count = text.chars().count().max(1);
                            let width = rect.width() / count as f32;
                            for (i, c) in text.chars().enumerate() {
                                let x = rect.min.x + i as f32 * width;
                                let cell = Rect::new(x, rect.min.y, x + width, rect.max.y);
                                let ink = hash(&format!("{c}{color:?}{style:?}{opacity}"));
                                self.fill(cell.translate(placed.origin), &cut, ink);
                            }
                        }
                        Command::Line { points, stroke } => {
                            for p in points.iter() {
                                let dot = Rect::from_size(*p, Size::new(1.0, 1.0))
                                    .expand(stroke.width / 2.0);
                                self.fill(
                                    dot.translate(placed.origin),
                                    &cut,
                                    hash(&format!("{stroke:?}{opacity}")),
                                );
                            }
                        }
                        Command::Image { rect, bitmap, .. } => {
                            let ink = hash(&format!("{:p}{opacity}", Rc::as_ptr(bitmap)));
                            self.fill(rect.translate(placed.origin), &cut, ink);
                        }
                        Command::Picture { rect, picture, .. } => {
                            let ink = hash(&format!("{picture}{opacity}"));
                            self.fill(rect.translate(placed.origin), &cut, ink);
                        }
                        Command::Shadow {
                            rect,
                            offset,
                            color,
                            ..
                        } => {
                            let ink = hash(&format!("{color:?}{opacity}"));
                            let rect = rect.translate(*offset);
                            self.fill(rect.translate(placed.origin), &cut, ink);
                        }
                        Command::Recoloured { at, color, .. } => {
                            let ink = hash(&format!("{color:?}{opacity}"));
                            let rect = nodui_kit_core::geometry::Rect::new(
                                at.x,
                                at.y,
                                at.x + 1.0,
                                at.y + 1.0,
                            );
                            self.fill(rect.translate(placed.origin), &cut, ink);
                        }
                        Command::Shaped { at, layout, color } => {
                            let ink = hash(&format!("{color:?}{opacity}"));
                            let r = Rect::from_size(*at, layout.size());
                            self.fill(r.translate(placed.origin), &cut, ink);
                        }
                        Command::Rect {
                            rect, fill, stroke, ..
                        } => {
                            let edge = rect.expand(stroke.width / 2.0).translate(placed.origin);
                            self.fill(edge, &cut, hash(&format!("{stroke:?}{opacity}")));
                            self.fill(
                                rect.translate(placed.origin),
                                &cut,
                                hash(&format!("{fill:?}{opacity}")),
                            );
                        }
                    }
                }
            });
        }
    }

    fn whole(ui: &Ui) -> Self {
        let mut all = Region::default();
        all.add(Rect::new(0.0, 0.0, W as f32, H as f32));
        let mut screen = Self::new();
        screen.draw(ui, &all);
        screen
    }
}

fn hash(s: &str) -> u64 {
    use core::hash::{Hash as _, Hasher as _};
    use std::hash::DefaultHasher;
    let mut h = DefaultHasher::new();
    s.hash(&mut h);
    h.finish() | 2
}

fn click(ui: &mut Ui, x: f32, y: f32) {
    let (pointer, button) = (Pointer::mouse(x, y), Button::Primary);
    ui.event(&Event::PointerDown { pointer, button });
    ui.event(&Event::PointerUp { pointer, button });
}

fn key(ui: &mut Ui, key: Key) -> bool {
    ui.event(&Event::Key {
        key,
        modifiers: Modifiers::default(),
    })
}

fn labels(ui: &Ui) -> Vec<String> {
    ui.semantics()
        .into_iter()
        .filter(|n| n.semantics.role == Role::Label)
        .filter_map(|n| n.semantics.label)
        .collect()
}

#[test]
fn a_change_costs_the_same_in_a_small_and_in_a_large_interface() {
    let cost = |count: usize| {
        let cells: Vec<Signal<String>> =
            (0..count).map(|i| Signal::new(format!("{i:06}"))).collect();
        let mut ui = ui(column(cells.iter().cloned().map(text)));
        ui.update();
        assert_eq!(ui.work().laid_out, count + 1);
        assert!(ui.update().is_empty());
        assert_eq!(ui.work(), Work::default(), "nothing changed, nothing done");
        cells[3].set("######".to_owned());
        let region = ui.update();
        (ui.work(), region)
    };
    let (small, region) = cost(10);
    assert_eq!((small.laid_out, small.painted, small.moved), (1, 1, 0));
    assert_eq!(region.rects().len(), 1);
    assert_eq!(cost(5_000), (small, region));
}

#[test]
fn a_colour_is_painted_without_layout_and_a_size_moves_only_what_follows() {
    let color = Signal::new(Color::BLACK);
    let label = Signal::new("one".to_owned());
    let mut ui = ui(column([
        text("before"),
        styled_text(label.clone(), TextStyle::default(), color.clone()),
        text("after"),
        text("last"),
    ]));
    ui.update();
    color.set(Color::WHITE);
    ui.update();
    assert_eq!((ui.work().laid_out, ui.work().painted), (0, 1));
    label.set("two\nlines".to_owned());
    ui.update();
    let work = ui.work();
    // The label and the column; the other three texts keep their layout.
    assert_eq!((work.laid_out, work.moved, work.painted), (2, 2, 1));
}

#[test]
fn the_host_is_woken_once_for_any_number_of_changes() {
    let (a, b) = (Signal::new(1), Signal::new(1));
    let show = |s: &Signal<i32>| {
        let s = s.clone();
        text(move || s.get().to_string())
    };
    let mut ui = ui(column([show(&a), show(&b)]));
    let woken = Rc::new(RefCell::new(0));
    let count = Rc::clone(&woken);
    ui.on_wake(move || *count.borrow_mut() += 1);
    ui.update();
    *woken.borrow_mut() = 0;
    for i in 2..50 {
        a.set(i);
        b.set(i);
    }
    assert_eq!(*woken.borrow(), 1);
    assert!(ui.needs_update());
    ui.update();
    assert!(!ui.needs_update());
    a.set(100);
    assert_eq!(*woken.borrow(), 2);
}

#[test]
fn a_child_that_goes_away_does_not_run_on_what_is_gone() {
    let chosen = Signal::new(Some(7));
    let mut ui = ui(dynamic({
        let chosen = chosen.clone();
        move || {
            if chosen.with(Option::is_some) {
                let chosen = chosen.clone();
                text(move || {
                    chosen
                        .get()
                        .expect("shown only while something is chosen")
                        .to_string()
                })
            } else {
                empty()
            }
        }
    }));
    ui.update();
    assert_eq!(labels(&ui), ["7"]);
    chosen.set(Some(8));
    ui.update();
    assert_eq!(labels(&ui), ["8"]);
    chosen.set(None);
    assert!(!ui.update().is_empty());
    assert!(labels(&ui).is_empty());
}

#[test]
fn a_list_of_millions_holds_only_the_rows_in_view() {
    let offset = Signal::new(0.0);
    let mut ui = ui(list(5_000_000_usize, 20.0, offset.clone(), |i| {
        text(format!("row {i}"))
    }));
    ui.update();
    assert_eq!(ui.len(), 1 + 8 + 4, "160 pixels of rows, and four below");
    offset.set(3.0);
    ui.update();
    assert_eq!(ui.work().painted, 1, "one row came in, the rest only moved");
    // Far down, where a row's place in f32 would be off by several pixels.
    offset.set(4_000_000.0 * 20.0 + 5.0);
    ui.update();
    let nodes = ui.semantics();
    let row = nodes
        .iter()
        .find(|n| n.semantics.label.as_deref() == Some("row 4000001"))
        .expect("in view");
    assert_eq!((row.bounds.min.y, row.bounds.max.y), (15.0, 35.0));
    assert_eq!(nodes[0].semantics.position, Some((0, 5_000_000)));
}

#[test]
fn something_larger_than_its_window_is_painted_again_when_it_moves() {
    let offset = Signal::new(100.0);
    let mut ui = ui(list(3_usize, 1_000.0, offset.clone(), |_| {
        canvas("tall", Size::ZERO, |p, size| {
            p.fill(Rect::new(0.0, 0.0, size.width, 180.0), 0.0, Color::BLACK);
            p.fill(
                Rect::new(0.0, 180.0, size.width, size.height),
                0.0,
                Color::WHITE,
            );
        })
    }));
    let mut screen = Screen::new();
    for at in [100.0, 130.0, 60.0] {
        offset.set(at);
        let region = ui.update();
        screen.draw(&ui, &region);
        // It covers the same rectangle of the window each time, and shows another part of itself.
        assert!(screen == Screen::whole(&ui), "stale at {at}");
    }
}

#[test]
fn a_list_scrolls_with_the_wheel_and_the_keyboard_and_stops_at_its_ends() {
    let offset = Signal::new(0.0);
    let count = Signal::new(100_usize);
    let mut ui = ui(list(count.clone(), 20.0, offset.clone(), |i| {
        text(i.to_string())
    }));
    ui.update();
    let wheel = |ui: &mut Ui, y| {
        ui.event(&Event::Wheel {
            position: Point::new(5.0, 5.0),
            delta: Point::new(0.0, y),
            source: WheelSource::Wheel,
        })
    };
    assert!(
        !wheel(&mut ui, -10.0),
        "at the top it leaves the wheel to its parent"
    );
    assert!(wheel(&mut ui, 50.0));
    assert_eq!(offset.get(), 50.0);
    assert!(!wheel(&mut ui, f32::NAN));
    key(&mut ui, Key::Tab);
    assert!(key(&mut ui, Key::End));
    assert_eq!(offset.get(), 100.0 * 20.0 - H as f64);
    count.set(3);
    ui.update();
    assert_eq!(
        labels(&ui),
        ["0", "1", "2"],
        "fewer rows than it was scrolled past"
    );
}

#[test]
fn a_button_works_with_the_pointer_and_the_keyboard() {
    let presses = Signal::new(0);
    let look = Rc::new(RefCell::new(None));
    let kept = Rc::clone(&look);
    let mut ui = ui(column([
        button(
            "Save",
            {
                let presses = presses.clone();
                move || presses.update(|n| *n += 1)
            },
            move |state| {
                *kept.borrow_mut() = Some(state);
                text("Save")
            },
        ),
        text("elsewhere"),
    ]));
    ui.update();
    let state = look.borrow_mut().take().expect("drawn");
    let (inside, outside) = (Pointer::mouse(5.0, 5.0), Pointer::mouse(200.0, 150.0));
    let primary = Button::Primary;

    ui.event(&Event::PointerMove(inside));
    assert!(state.hovered.get() && !state.pressed.get());
    click(&mut ui, 5.0, 5.0);
    assert_eq!(presses.get(), 1);
    assert!(state.focused.get());

    ui.event(&Event::PointerDown {
        pointer: inside,
        button: primary,
    });
    assert!(state.pressed.get());
    ui.event(&Event::PointerMove(outside));
    assert!(
        !state.pressed.get(),
        "it shows that letting go here does nothing"
    );
    ui.event(&Event::PointerUp {
        pointer: outside,
        button: primary,
    });
    assert_eq!(presses.get(), 1);
    assert!(!state.hovered.get());

    ui.event(&Event::PointerDown {
        pointer: inside,
        button: primary,
    });
    ui.event(&Event::PointerCancel);
    ui.event(&Event::PointerUp {
        pointer: inside,
        button: primary,
    });
    assert_eq!(presses.get(), 1, "a press the system took away is no click");

    ui.set_focus(None);
    key(&mut ui, Key::Tab);
    assert!(key(&mut ui, Key::Enter) && key(&mut ui, Key::Space));
    assert_eq!(presses.get(), 3);
}

#[test]
fn the_keyboard_goes_round_and_the_accessibility_tree_says_where_it_is() {
    let on = Signal::new(false);
    let plain = |label: &'static str| button(label, || {}, move |_| text(label));
    let mut ui = ui(row([
        plain("A"),
        toggle("Grid", on.clone(), |_, on| {
            text(move || if on.get() { "yes" } else { "no" })
        }),
        plain("C"),
    ]));
    ui.update();
    let focused = |ui: &Ui| {
        let nodes = ui.semantics();
        let n = nodes.into_iter().find(|n| n.focused)?;
        n.semantics.label
    };
    let mut seen = Vec::new();
    for _ in 0..4 {
        key(&mut ui, Key::Tab);
        seen.push(focused(&ui).unwrap_or_default());
    }
    assert_eq!(
        seen,
        ["A", "Grid", "C", ""],
        "past the last one, the host decides"
    );
    ui.event(&Event::Key {
        key: Key::Tab,
        modifiers: Modifiers {
            shift: true,
            ..Modifiers::default()
        },
    });
    assert_eq!(focused(&ui).as_deref(), Some("C"));
    let x = ui.semantics()[2].bounds.min.x + 1.0;
    click(&mut ui, x, 5.0);
    assert!(on.get());
    let nodes = ui.semantics();
    let grid = nodes
        .iter()
        .find(|n| n.semantics.role == Role::CheckBox)
        .expect("there");
    assert_eq!(grid.semantics.checked, Some(true));
    assert!(grid.focused && grid.focusable);
}

#[test]
fn a_toggle_button_says_whether_it_is_on_and_leaves_that_to_what_it_does() {
    let on = Signal::new(false);
    let presses = Signal::new(0);
    let count = presses.clone();
    let mut ui = ui(column([toggle_button(
        "Bold",
        on.clone(),
        move || count.update(|n| *n += 1),
        |_| text("Bold"),
    )]));
    ui.update();
    let said = |ui: &Ui| {
        let node = &ui.semantics()[0].semantics;
        (node.role, node.checked)
    };
    assert_eq!(said(&ui), (Role::Button, Some(false)));
    click(&mut ui, 5.0, 5.0);
    assert_eq!(presses.get(), 1);
    assert!(!on.get(), "pressing does not switch it by itself");
    on.set(true);
    ui.update();
    assert_eq!(said(&ui), (Role::Button, Some(true)));
}

#[test]
fn a_button_shows_the_keyboard_is_on_it_only_when_the_pointer_did_not_bring_it() {
    let ring = std::rc::Rc::new(core::cell::RefCell::new(None));
    let kept = std::rc::Rc::clone(&ring);
    let mut ui = ui(column([button(
        "Bold",
        || {},
        move |state| {
            *kept.borrow_mut() = Some(state.marked.clone());
            text("Bold")
        },
    )]));
    ui.update();
    let ringed = || ring.borrow().as_ref().is_some_and(Signal::get);

    click(&mut ui, 5.0, 5.0);
    assert!(ui.focus().is_some(), "a click still gives it the keyboard");
    assert!(!ringed(), "and shows nothing for it");

    ui.set_focus(None);
    ui.event(&Event::Key {
        key: Key::Tab,
        modifiers: Modifiers::default(),
    });
    assert!(ringed(), "coming by keyboard shows it");

    click(&mut ui, 5.0, 5.0);
    assert!(!ringed(), "pointing at it puts the mark away");
}

#[test]
fn flexible_children_share_what_is_left() {
    let mut ui = ui(row_with(
        10.0,
        Align::Stretch,
        [
            sized(Some(40.0), None, text("a")),
            text("b").flex(1.0),
            text("c").flex(3.0),
        ],
    ));
    ui.update();
    let at: Vec<(f32, f32, f32)> = ui
        .semantics()
        .iter()
        .map(|n| (n.bounds.min.x, n.bounds.width(), n.bounds.height()))
        .collect();
    let h = H as f32;
    assert_eq!(at, [(0.0, 40.0, h), (50.0, 45.0, h), (105.0, 135.0, h)]);
}

#[test]
fn a_tree_deeper_than_the_limit_is_cut_and_nothing_overflows() {
    let mut view = text("deep");
    for _ in 0..2_000 {
        view = column([view]);
    }
    let mut ui = ui(view);
    ui.update();
    assert_eq!(ui.len(), MAX_DEPTH as usize);
    ui.resize(Size::new(50.0, 50.0));
    ui.update();
}

#[test]
fn hostile_sizes_do_no_harm() {
    let offset = Signal::new(f64::NAN);
    let bad = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0, f32::MAX];
    for a in bad {
        for b in bad {
            let view = column_with(
                a,
                Align::Center,
                [
                    sized(Some(a), Some(b), text("x")).flex(b),
                    frame(Point::new(a, b), FrameStyle::default(), text("y")),
                    list_with(a, usize::MAX, b, offset.clone(), |i| text(i.to_string())),
                    canvas("c", Size::new(a, b), |p, s| {
                        p.fill(Rect::from_size(Point::ZERO, s), 0.0, Color::BLACK);
                    }),
                ],
            );
            let mut ui = Ui::new(view, Size::new(300.0, 200.0), Rc::new(FixedMeasurer));
            ui.update();
            ui.resize(Size::new(a, b));
            ui.update();
            ui.event(&Event::PointerMove(Pointer::mouse(a, b)));
            assert!(ui.len() < 1_100, "{a} {b}: {}", ui.len());
        }
    }
}

const BAR: ScrollBarStyle = ScrollBarStyle {
    width: 6.0,
    resting: 6.0,
    margin: 0.0,
    track: Color::TRANSPARENT,
    thumb: Color::BLACK,
    near: Color::BLACK,
    active: Color::WHITE,
    radius: 3.0,
    shortest: 12.0,
    time: 0.1,
};

#[test]
fn a_list_with_a_gap_has_none_after_its_last_row() {
    let scroll = Scroll::default();
    let row = |i| text(format!("{i}"));
    let mut ui = ui(list_with(6.0, 100_usize, 14.0, scroll.clone(), row));
    ui.update();
    let height = f64::from(ui.size().height);
    let places = |ui: &Ui| {
        let mut found = Vec::new();
        ui.replay_all(|p| found.push(p.origin.y));
        found
    };
    assert_eq!(places(&ui)[..3], [0.0, 20.0, 40.0]);
    scroll.scroll_to(f64::MAX);
    ui.update();
    assert_eq!(scroll.offset.get(), 100.0 * 20.0 - 6.0 - height);
    assert_eq!(places(&ui).last(), Some(&(height as f32 - 14.0)));
}

#[test]
fn a_scroll_bar_rests_thin_and_answers_in_all_its_width() {
    let bar = Scroll::default();
    let style = ScrollBarStyle {
        resting: 2.0,
        margin: 3.0,
        ..BAR
    };
    let rows = list(100_usize, 10.0, bar.clone(), |i| text(format!("{i}")));
    let view = stack(Align::End, [rows, scroll_bar(bar.clone(), style)]);
    let mut ui = ui(view);
    ui.update();
    let width = ui.size().width;
    let across = |ui: &Ui| {
        let mut found = None;
        ui.replay_all(|p| {
            if let [_, Command::Rect { rect, .. }] = p.commands {
                found = Some((p.origin.x + rect.min.x, p.origin.x + rect.max.x));
            }
        });
        found
    };
    let edge = width - 3.0;
    assert_eq!(across(&ui), Some((edge - 2.0, edge)));
    // Where only the wide bar is:
    ui.event(&Event::PointerMove(Pointer::mouse(edge - 5.0, 5.0)));
    ui.update();
    assert_eq!(across(&ui), Some((edge - 6.0, edge)));
    ui.event(&Event::PointerMove(Pointer::mouse(5.0, 5.0)));
    ui.update();
    assert_eq!(across(&ui), Some((edge - 2.0, edge)));
}

fn focused(ui: &Ui) -> Option<String> {
    let nodes = ui.semantics();
    nodes.into_iter().find(|n| n.focused)?.semantics.label
}

/// A button that says what it is, and writes that down when it is pressed.
fn noted(label: &'static str, log: &Signal<Vec<&'static str>>) -> View {
    let log = log.clone();
    button(
        label,
        move || log.update(|l| l.push(label)),
        move |_| text(label),
    )
}

#[test]
fn a_menu_takes_the_keyboard_closes_from_outside_and_gives_it_back() {
    let log = Signal::new(Vec::new());
    let open = Signal::new(false);
    let show = open.clone();
    let mut ui = ui(column([
        text("above"),
        popup(
            "File",
            open.clone(),
            OverlayKind::Menu,
            Placement::Below,
            button("Open menu", move || show.set(true), |_| text("File")),
            {
                let log = log.clone();
                move || {
                    let item = |label: &'static str| {
                        let log = log.clone();
                        menu_item(
                            label,
                            move || log.update(|l| l.push(label)),
                            move |_| text(label),
                        )
                    };
                    column([item("New"), item("Close")])
                }
            },
        ),
        noted("under", &log),
        noted("far", &log),
    ]));
    ui.update();
    click(&mut ui, 5.0, 25.0);
    let region = ui.update();
    assert!(!region.is_empty() && ui.is_held());
    assert_eq!(focused(&ui).as_deref(), Some("New"));
    // The menu covers the button that is after it in the column.
    click(&mut ui, 5.0, 45.0);
    assert_eq!(log.get(), ["New"]);

    for (k, now) in [
        (Key::Down, "Close"),
        (Key::Down, "New"),
        (Key::Up, "Close"),
        (Key::Tab, "New"),
    ] {
        assert!(key(&mut ui, k));
        assert_eq!(focused(&ui).as_deref(), Some(now), "it goes round");
    }

    click(&mut ui, 5.0, 70.0);
    assert!(!open.get());
    assert_eq!(log.get(), ["New"], "the press only closed the menu");
    let region = ui.update();
    assert!(!region.is_empty() && !ui.is_held());
    assert_eq!(ui.overlay_count(), 0);
    assert_eq!(focused(&ui).as_deref(), Some("Open menu"));

    assert!(key(&mut ui, Key::Enter));
    ui.update();
    assert!(key(&mut ui, Key::Escape));
    assert!(!open.get());
    ui.update();
    assert!(!key(&mut ui, Key::Escape), "nothing to close");
}

#[test]
fn a_dialog_blocks_the_rest_and_a_menu_in_it_closes_first() {
    let log = Signal::new(Vec::new());
    let (dialog, menu) = (Signal::new(true), Signal::new(true));
    let mut ui = ui(popup(
        "Export",
        dialog.clone(),
        OverlayKind::Modal,
        Placement::Center,
        noted("behind", &log),
        {
            let (log, menu) = (log.clone(), menu.clone());
            move || {
                let log = log.clone();
                sized(
                    Some(100.0),
                    Some(100.0),
                    column([
                        noted("ok", &log),
                        popup(
                            "Format",
                            menu.clone(),
                            OverlayKind::Menu,
                            Placement::Below,
                            text("format"),
                            move || noted("png", &log),
                        ),
                    ]),
                )
            }
        },
    ));
    ui.update();
    let place = |ui: &Ui, label: &str| {
        let nodes = ui.semantics();
        let found = nodes.iter().find(|n| {
            n.semantics.role == Role::Button && n.semantics.label.as_deref() == Some(label)
        });
        found.expect("shown").bounds.min + Point::new(1.0, 1.0)
    };
    assert_eq!(focused(&ui).as_deref(), Some("png"));
    let (ok, png, behind) = (place(&ui, "ok"), place(&ui, "png"), place(&ui, "behind"));
    click(&mut ui, png.x, png.y);
    assert_eq!(log.get(), ["png"]);
    click(&mut ui, ok.x, ok.y);
    assert_eq!(
        (menu.get(), log.get().len()),
        (false, 1),
        "it closed the menu"
    );
    ui.update();
    click(&mut ui, ok.x, ok.y);
    assert_eq!(log.get(), ["png", "ok"]);
    click(&mut ui, behind.x, behind.y);
    assert_eq!((dialog.get(), log.get().len()), (true, 2));
    let nodes = ui.semantics();
    let hidden = nodes
        .iter()
        .find(|n| n.semantics.label.as_deref() == Some("behind"));
    ui.activate(hidden.expect("in the tree").id);
    assert_eq!(log.get().len(), 2, "nor with a screen reader");
    key(&mut ui, Key::Escape);
    ui.update();
    click(&mut ui, behind.x, behind.y);
    assert_eq!(log.get(), ["png", "ok", "behind"]);
}

#[test]
fn a_hint_shows_and_takes_nothing() {
    let log = Signal::new(Vec::new());
    let mut ui = ui(popup(
        "Saves the file",
        Signal::new(true),
        OverlayKind::Hint,
        Placement::Center,
        sized(Some(240.0), Some(160.0), noted("Save", &log)),
        || sized(Some(200.0), Some(120.0), text("Saves the file")),
    ));
    ui.update();
    assert_eq!(focused(&ui), None);
    click(&mut ui, 120.0, 80.0);
    assert_eq!(log.get(), ["Save"]);
    let mut layers = Vec::new();
    ui.replay_all(|p| layers.push(p.layer));
    assert_eq!(layers, [0, 1], "and it is drawn on top");
}

#[test]
fn an_overlay_follows_what_it_belongs_to_and_its_bounds() {
    let gap = Signal::new(0_usize);
    let mut ui = ui(column([
        text({
            let gap = gap.clone();
            move || "\n".repeat(gap.get())
        }),
        popup(
            "m",
            Signal::new(true),
            OverlayKind::Menu,
            Placement::Below,
            text("anchor"),
            || sized(Some(50.0), Some(60.0), text("menu")),
        ),
    ]));
    let menu = |ui: &Ui| {
        let nodes = ui.semantics();
        let menu = nodes.iter().find(|n| n.semantics.role == Role::Menu);
        menu.expect("open").bounds
    };
    ui.update();
    let first = menu(&ui);
    gap.set(1);
    ui.update();
    let line = menu(&ui).min.y - first.min.y;
    assert!(line > 0.0);
    gap.set(6);
    ui.update();
    let anchor = ui.semantics()[1].bounds;
    assert_eq!(menu(&ui).max.y, anchor.min.y, "above, where it fits");
    ui.set_overlay_bounds(Rect::new(-500.0, -500.0, 500.0, 500.0));
    ui.update();
    assert_eq!(menu(&ui).min.y, anchor.max.y, "it can leave its window now");
}

#[test]
fn what_is_disabled_takes_nothing_and_is_faded() {
    let log = Signal::new(Vec::new());
    let on = Signal::new(true);
    let mut ui = ui(column([
        enabled(on.clone(), column([noted("Save", &log), text("note")])),
        noted("Other", &log),
    ]));
    ui.update();
    let opacity = |ui: &Ui| {
        let mut all = Vec::new();
        ui.replay_all(|p| all.push(p.opacity));
        all
    };
    assert_eq!(opacity(&ui), [1.0; 3]);
    key(&mut ui, Key::Tab);
    ui.event(&Event::PointerMove(Pointer::mouse(3.0, 3.0)));
    assert_eq!(ui.cursor(), Cursor::Hand);
    // It is taken away while it is pressed.
    let (pointer, button) = (Pointer::mouse(3.0, 3.0), Button::Primary);
    ui.event(&Event::PointerDown { pointer, button });
    on.set(false);
    let region = ui.update();
    assert_eq!(ui.work().painted, 0, "faded, not painted again");
    assert!(!region.is_empty());
    ui.event(&Event::PointerUp { pointer, button });
    assert!(log.get().is_empty());
    let faded = opacity(&ui);
    assert!(faded[0] < 1.0 && faded[1] < 1.0 && faded[2] == 1.0);
    assert_eq!((focused(&ui), ui.cursor()), (None, Cursor::Default));

    click(&mut ui, 3.0, 3.0);
    key(&mut ui, Key::Tab);
    assert_eq!(focused(&ui).as_deref(), Some("Other"), "it is passed over");
    let nodes = ui.semantics();
    assert!(!nodes[0].enabled && !nodes[0].focusable);
    ui.activate(nodes[0].id);
    assert!(log.get().is_empty());
    on.set(true);
    ui.update();
    click(&mut ui, 3.0, 3.0);
    assert_eq!(log.get(), ["Save"]);
}

#[test]
fn a_scroll_bar_shows_and_moves_its_content() {
    let bar = Scroll::default();
    let mut ui = ui(row([
        sized(
            Some(100.0),
            None,
            scroll(
                bar.clone(),
                column((0..40).map(|i| sized(None, Some(20.0), text(i.to_string())))),
            ),
        ),
        scroll_bar(bar.clone(), BAR),
    ]));
    ui.update();
    let h = H as f32;
    let thumb = |ui: &Ui| {
        let mut found = None;
        ui.replay_all(|p| {
            if let [_, Command::Rect { rect, .. }] = p.commands {
                found = Some((rect.min.y, rect.max.y));
            }
        });
        found
    };
    // A fifth of the content is in view.
    assert_eq!(thumb(&ui), Some((0.0, h / 5.0)));
    let at = |y| Pointer::mouse(103.0, y);
    let button = Button::Primary;
    let pointer = at(10.0);
    ui.event(&Event::PointerDown { pointer, button });
    ui.event(&Event::PointerMove(at(10.0 + 64.0)));
    assert_eq!(bar.offset.get(), 320.0, "half of the bar, half of the way");
    ui.event(&Event::PointerMove(Pointer::mouse(0.0, 900.0)));
    assert_eq!(bar.offset.get(), 640.0, "and it stops at the end");
    let pointer = at(900.0);
    ui.event(&Event::PointerUp { pointer, button });
    ui.update();
    assert_eq!(thumb(&ui), Some((h * 0.8, h)));
    click(&mut ui, 103.0, 5.0);
    assert_eq!(bar.offset.get(), 480.0, "a page");
    ui.update();
    assert_eq!(ui.work().painted, 1, "the content only moved");
}

#[test]
fn a_text_that_repeats_the_name_of_its_button_is_not_read_twice() {
    let look = |_| row([text("Save"), text("Ctrl+S")]);
    let mut ui = ui(column([button("Save", || {}, look), text("Save")]));
    ui.update();
    let nodes = ui.semantics();
    let read = nodes
        .iter()
        .map(|n| (n.semantics.role, n.semantics.label.as_deref()));
    let read: Vec<_> = read.collect();
    let (button, label) = (Role::Button, Role::Label);
    let named = Some("Save");
    assert_eq!(
        read,
        [(button, named), (label, Some("Ctrl+S")), (label, named)]
    );
    assert_eq!(nodes[1].parent, Some(nodes[0].id));
}

#[test]
fn what_is_stacked_shares_its_place_and_the_last_is_in_front() {
    let log = Signal::new(Vec::new());
    let mut ui = ui(row([stack(
        Align::End,
        [
            sized(Some(100.0), Some(50.0), noted("back", &log)),
            sized(Some(30.0), Some(20.0), noted("front", &log)),
        ],
    )]));
    ui.update();
    let bounds = |i: usize| ui.semantics()[i].bounds;
    assert_eq!(bounds(0), Rect::new(0.0, 0.0, 100.0, 50.0));
    assert_eq!(bounds(1), Rect::new(70.0, 0.0, 100.0, 20.0));
    click(&mut ui, 80.0, 10.0);
    click(&mut ui, 10.0, 10.0);
    assert_eq!(log.get(), ["front", "back"]);
}

#[test]
fn the_keyboard_brings_what_it_reaches_into_view() {
    let log = Signal::new(Vec::new());
    let bar = Scroll::default();
    let names = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j"];
    let mut ui = ui(scroll(
        bar.clone(),
        column(names.map(|n| sized(None, Some(40.0), noted(n, &log)))),
    ));
    ui.update();
    for _ in 0..5 {
        key(&mut ui, Key::Tab);
        ui.update();
    }
    assert_eq!(focused(&ui).as_deref(), Some("e"));
    assert_eq!(bar.offset.get(), 40.0, "four fit, and the fifth is shown");
    assert!(key(&mut ui, Key::Home));
    ui.update();
    assert_eq!(bar.offset.get(), 0.0);
}

#[test]
fn the_pointer_takes_the_shape_of_what_it_is_over() {
    let shape = Signal::new(Cursor::Grab);
    let mut ui = ui(column([
        with_cursor(
            shape.clone(),
            column([text("drag"), button("b", || {}, |_| text("press"))]),
        ),
        text("rest"),
    ]));
    ui.update();
    let mut over = |y| {
        ui.event(&Event::PointerMove(Pointer::mouse(3.0, y)));
        ui.cursor()
    };
    assert_eq!(over(5.0), Cursor::Grab);
    assert_eq!(over(25.0), Cursor::Hand, "the closest one decides");
    assert_eq!(over(45.0), Cursor::Default);
    shape.set(Cursor::Grabbing);
    assert_eq!(over(5.0), Cursor::Grabbing);
}

/// A small generator, so that a failure can be repeated from its seed.
struct Random(u64);

impl Random {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % n
    }
}

/// The guarantee the whole design rests on: painting only the damaged region over the last frame gives
/// the same pixels as painting everything, and the kept tree is the one a new one would be.
#[test]
fn partial_frames_are_the_same_as_whole_ones() {
    for seed in 0..25 {
        let mut random = Random(seed);
        let words: Vec<Signal<String>> = (0..6).map(|i| Signal::new(format!("w{i}"))).collect();
        let color = Signal::new(Color::BLACK);
        let page = Signal::new(0_u64);
        let count = Signal::new(30_usize);
        let offset = Signal::new(0.0);
        let points = Signal::new(vec![Point::new(5.0, 5.0)]);
        let checked = Signal::new(false);
        let (open, sub, usable) = (Signal::new(false), Signal::new(false), Signal::new(true));
        let bar = Scroll::from(offset.clone());
        let page_scroll = Scroll::default();
        let build = || {
            let all = words.clone();
            let (words, page, points) = (words.clone(), page.clone(), points.clone());
            let color = color.clone();
            let look = {
                let color = color.clone();
                move || FrameStyle {
                    fill: color.get(),
                    stroke: Stroke {
                        width: 2.0,
                        color: Color::WHITE,
                    },
                    radius: 3.0,
                }
            };
            row_with(
                3.0,
                Align::Stretch,
                [
                    column([
                        text(words[0].clone()),
                        frame(Point::new(4.0, 2.0), look, text(words[1].clone())),
                        dynamic(move || match page.get() % 3 {
                            0 => text(words[2].clone()),
                            1 => row([text(words[3].clone()), text(words[4].clone())]),
                            _ => empty(),
                        }),
                        toggle("t", checked.clone(), |s, on| {
                            let (h, p) = (s.hovered, s.pressed);
                            let mark = |on: bool| if on { 'x' } else { '-' };
                            text(move || {
                                String::from_iter([mark(h.get()), mark(p.get()), mark(on.get())])
                            })
                        }),
                    ]),
                    enabled(
                        usable.clone(),
                        popup(
                            "menu",
                            open.clone(),
                            OverlayKind::Menu,
                            Placement::Below,
                            text(all[5].clone()),
                            {
                                let (sub, word) = (sub.clone(), all[0].clone());
                                move || {
                                    let word = word.clone();
                                    popup(
                                        "hint",
                                        sub.clone(),
                                        OverlayKind::Hint,
                                        Placement::Right,
                                        frame(
                                            Point::new(9.0, 9.0),
                                            FrameStyle::default(),
                                            text(word),
                                        ),
                                        || text("deeper"),
                                    )
                                }
                            },
                        ),
                    ),
                    sized(
                        Some(30.0),
                        Some(40.0),
                        scroll(page_scroll.clone(), column(all.iter().cloned().map(text))),
                    ),
                    scroll_bar(bar.clone(), BAR),
                    list(count.clone(), 13.0, bar.clone(), |i| {
                        // Larger than its row, and cut by the list.
                        frame(
                            Point::new(1.0, 1.0),
                            FrameStyle {
                                fill: Color::rgb(i as u8, 9, 9),
                                ..FrameStyle::default()
                            },
                            text(format!("line {i}")),
                        )
                    })
                    .flex(1.0),
                    canvas("plot", Size::new(40.0, 40.0), move |p, size| {
                        p.fill(Rect::from_size(Point::ZERO, size), 0.0, Color::WHITE);
                        p.line(
                            points.get(),
                            Stroke {
                                width: 1.0,
                                color: Color::BLACK,
                            },
                        );
                    })
                    .flex(1.0),
                ],
            )
        };
        let mut now = 0.0;
        let mut ui = ui(build());
        ui.tick(now);
        let mut screen = Screen::new();
        for step in 0..60 {
            for _ in 0..=random.below(2) {
                let n = random.below(1000);
                match random.below(15) {
                    0 => words[n as usize % 6].set("x".repeat(n as usize % 9)),
                    1 => words[n as usize % 6].set("two\nlines".to_owned()),
                    2 => color.set(Color::rgb(n as u8, 0, 0)),
                    3 => page.set(n),
                    4 => count.set(n as usize % 40),
                    5 => offset.set(n as f64 / 3.0),
                    6 => points.update(|p| p.push(Point::new((n % 97) as f32, (n % 89) as f32))),
                    7 => open.set(!n.is_multiple_of(3)),
                    8 => sub.set(!n.is_multiple_of(2)),
                    9 => usable.set(!n.is_multiple_of(2)),
                    10 => page_scroll.offset.set(n as f64 / 9.0),
                    11 => {
                        ui.event(&Event::PointerMove(Pointer::mouse(
                            (n % 240) as f32,
                            (n % 160) as f32,
                        )));
                    }
                    12 => {
                        let sources = [WheelSource::Trackpad, WheelSource::Momentum];
                        ui.event(&Event::Wheel {
                            position: Point::new((n % 240) as f32, 20.0),
                            delta: Point::new(0.0, n as f32 - 500.0),
                            source: sources[n as usize % 2],
                        });
                    }
                    13 => {
                        now += n as f64 / 5_000.0;
                        ui.tick(now);
                    }
                    _ => click(&mut ui, (n % 60) as f32, (n % 160) as f32),
                }
            }
            let region = ui.update();
            screen.draw(&ui, &region);
            let whole = Screen::whole(&ui);
            let stale = (0..W * H).filter(|i| screen.0[*i] != whole.0[*i]);
            let stale: Vec<_> = stale.map(|i| (i % W, i / W)).collect();
            assert!(
                stale.is_empty(),
                "seed {seed}, step {step}: {} stale pixels from {:?} to {:?}, repainted {region:?}\n{}",
                stale.len(),
                stale[0],
                stale[stale.len() - 1],
                ui.dump()
            );
            assert!(!ui.needs_update());

            // Whatever the interface went through, it is the one its state describes.
            let mut fresh = self::ui(build());
            fresh.update();
            let shape = |ui: &Ui| -> Vec<_> {
                let nodes = ui.semantics().into_iter();
                nodes.map(|n| (n.bounds, n.semantics.role)).collect()
            };
            assert_eq!(shape(&ui), shape(&fresh), "seed {seed}, step {step}");
        }
    }
}

const FRAME: f64 = 1.0 / 60.0;

/// The first row of a list, and where it is.
fn first_row(ui: &Ui) -> (String, f32) {
    let nodes = ui.semantics();
    let row = nodes.iter().find(|n| n.semantics.role == Role::Label);
    let row = row.expect("a row in view");
    (
        row.semantics.label.clone().unwrap_or_default(),
        row.bounds.min.y,
    )
}

/// Frames until nothing moves.
fn settle(ui: &mut Ui, now: &mut f64) -> usize {
    ui.update();
    for n in 0..600 {
        if !ui.wants_frame() {
            return n;
        }
        *now += FRAME;
        ui.tick(*now);
        ui.update();
    }
    panic!("it never stops");
}

fn wheel(ui: &mut Ui, y: f32, source: WheelSource) -> bool {
    ui.event(&Event::Wheel {
        position: Point::new(5.0, 50.0),
        delta: Point::new(0.0, y),
        source,
    })
}

#[test]
fn a_trackpad_stretches_the_end_of_a_list_and_a_wheel_does_not() {
    let bar = Scroll::default();
    let mut ui = ui(list(100_usize, 20.0, bar.clone(), |i| text(i.to_string())));
    let mut now = 1.0;
    ui.tick(now);
    ui.update();
    assert!(!wheel(&mut ui, -50.0, WheelSource::Wheel));
    ui.set_outer_scroll(true);
    assert!(
        !wheel(&mut ui, -50.0, WheelSource::Trackpad),
        "what is around may scroll"
    );
    ui.set_outer_scroll(false);

    ui.set_fingers(true);
    assert!(wheel(&mut ui, -50.0, WheelSource::Trackpad));
    ui.update();
    let (row, y) = first_row(&ui);
    assert!(row == "0" && y > 3.0 && y < 0.07 * H as f32, "{row} at {y}");
    assert_eq!(bar.offset.get(), 0.0, "the offset stays inside its limits");
    for _ in 0..30 {
        now += FRAME;
        ui.tick(now);
        ui.update();
    }
    assert_eq!(first_row(&ui).1, y, "the fingers hold it");
    ui.set_fingers(false);
    let frames = settle(&mut ui, &mut now);
    assert!((5..60).contains(&frames), "{frames}");
    assert_eq!((first_row(&ui).1, bar.stretch.get()), (0.0, 0.0));

    ui.set_bounce(false);
    assert!(!wheel(&mut ui, -50.0, WheelSource::Trackpad));
}

#[test]
fn momentum_bounces_once_and_the_rest_of_it_does_nothing() {
    let bar = Scroll::default();
    let mut ui = ui(list(100_usize, 20.0, bar.clone(), |i| text(i.to_string())));
    let mut now = 1.0;
    ui.tick(now);
    ui.update();
    bar.scroll_to(30.0);
    let mut most = 0.0_f64;
    for _ in 0..90 {
        now += FRAME;
        ui.tick(now);
        assert!(wheel(&mut ui, -40.0, WheelSource::Momentum));
        ui.update();
        most = most.max(-bar.stretch.get());
    }
    assert!(most > 3.0 && most <= 0.07 * H as f64, "{most}");
    assert!(!ui.wants_frame() && bar.stretch.get() == 0.0);
    assert!(wheel(&mut ui, 25.0, WheelSource::Trackpad));
    assert_eq!(bar.offset.get(), 25.0);
}

#[test]
fn a_finger_drags_flings_and_catches_a_list_and_presses_nothing_meanwhile() {
    let bar = Scroll::default();
    let presses = Signal::new(0);
    let rows = {
        let presses = presses.clone();
        move |i: usize| {
            let presses = presses.clone();
            let look = move |_| text(i.to_string());
            button(i.to_string(), move || presses.set(presses.get() + 1), look)
        }
    };
    let mut ui = ui(list(500_usize, 20.0, bar.clone(), rows));
    let mut now = 1.0;
    ui.tick(now);
    ui.update();
    let finger = |y| Pointer {
        kind: PointerKind::Touch,
        ..Pointer::mouse(5.0, y)
    };
    let button = Button::Primary;
    let down = |ui: &mut Ui, y| {
        ui.event(&Event::PointerDown {
            pointer: finger(y),
            button,
        })
    };
    let up = |ui: &mut Ui, y| {
        ui.event(&Event::PointerUp {
            pointer: finger(y),
            button,
        })
    };
    // A finger is never quite still.
    down(&mut ui, 110.0);
    ui.event(&Event::PointerMove(finger(107.0)));
    up(&mut ui, 107.0);
    assert_eq!((presses.get(), bar.offset.get()), (1, 0.0));

    let swipe = |ui: &mut Ui, now: &mut f64| {
        down(ui, 150.0);
        for n in 1..=10 {
            *now += FRAME;
            ui.tick(*now);
            ui.event(&Event::PointerMove(finger(150.0 - 10.0 * n as f32)));
            ui.update();
        }
        up(ui, 50.0);
    };
    swipe(&mut ui, &mut now);
    assert_eq!((presses.get(), bar.offset.get()), (1, 100.0));
    settle(&mut ui, &mut now);
    // It left at 600 pixels per second and coasts for half a second's worth of that.
    let end = bar.offset.get();
    assert!((end - 400.0).abs() < 2.0, "{end}");

    swipe(&mut ui, &mut now);
    for _ in 0..5 {
        now += FRAME;
        ui.tick(now);
        ui.update();
    }
    let caught = bar.offset.get();
    assert!(down(&mut ui, 80.0) && caught > end + 100.0);
    settle(&mut ui, &mut now);
    up(&mut ui, 80.0);
    settle(&mut ui, &mut now);
    assert_eq!(
        (presses.get(), bar.offset.get()),
        (1, caught),
        "the finger that stops it does not press"
    );
}

#[test]
fn a_scroll_bar_opens_little_by_little_and_then_costs_nothing() {
    let bar = Scroll::default();
    let style = ScrollBarStyle {
        resting: 2.0,
        ..BAR
    };
    let rows = list(100_usize, 10.0, bar.clone(), |i| text(format!("{i}")));
    let mut ui = ui(stack(Align::End, [rows, scroll_bar(bar, style)]));
    let mut now = 1.0;
    ui.tick(now);
    ui.update();
    let width = |ui: &Ui| {
        let mut found = 0.0;
        ui.replay_all(|p| {
            if let [_, Command::Rect { rect, .. }] = p.commands {
                found = rect.width();
            }
        });
        found
    };
    ui.event(&Event::PointerMove(Pointer::mouse(W as f32 - 1.0, 5.0)));
    ui.update();
    assert_eq!(width(&ui), 2.0);
    now += 0.05;
    ui.tick(now);
    ui.update();
    let half = width(&ui);
    assert!(half > 3.0 && half < 6.0, "{half}");
    assert_eq!(ui.work().painted, 1);
    settle(&mut ui, &mut now);
    assert_eq!(width(&ui), 6.0);
    assert!(!ui.needs_update() && !ui.wants_frame());
}

#[test]
fn a_scroll_moves_with_the_wheel_over_its_bar_too() {
    let bar = Scroll::default();
    let rows = list(100_usize, 10.0, bar.clone(), |i| text(format!("{i}")));
    let mut ui = ui(row([rows.flex(1.0), scroll_bar(bar.clone(), BAR)]));
    let mut now = 1.0;
    ui.tick(now);
    ui.update();
    let roll = |ui: &mut Ui, y, source| {
        ui.event(&Event::Wheel {
            position: Point::new(W as f32 - 1.0, 50.0),
            delta: Point::new(0.0, y),
            source,
        })
    };
    assert!(roll(&mut ui, 40.0, WheelSource::Wheel));
    assert_eq!(bar.offset.get(), 40.0);
    // Thrown at the start it bounces once, as over the list.
    assert!(roll(&mut ui, -90.0, WheelSource::Momentum));
    assert!(settle(&mut ui, &mut now) > 2);
    assert_eq!((bar.offset.get(), bar.stretch.get()), (0.0, 0.0));
}

#[test]
fn a_bar_from_side_to_side_does_what_one_up_and_down_does() {
    // Each on a square, where the same gesture is the other one on its side.
    let square = |across: bool| {
        let scroll = Scroll::default();
        scroll.content.set(1_000.0);
        scroll.view.set(100.0);
        let view = if across {
            scroll_bar_across(scroll.clone(), BAR)
        } else {
            scroll_bar(scroll.clone(), BAR)
        };
        let mut ui = Ui::new(view, Size::new(100.0, 100.0), Rc::new(FixedMeasurer));
        ui.update();
        (ui, scroll)
    };
    let ((mut down, y), (mut across, x)) = (square(false), square(true));
    let painted = |ui: &Ui| {
        let mut rects = Vec::new();
        ui.replay_all(|p| {
            for command in p.commands {
                if let Command::Rect { rect, .. } = command {
                    rects.push((rect.min, rect.max));
                }
            }
        });
        rects
    };
    // A press beside the thumb, a drag, and the wheel.
    let gestures: [(&str, f32); 7] = [
        ("move", 60.0),
        ("down", 60.0),
        ("up", 60.0),
        ("down", 12.0),
        ("move", 42.0),
        ("up", 42.0),
        ("wheel", -25.0),
    ];
    for (what, at) in gestures {
        let mut moved = Vec::new();
        for (ui, scroll, side) in [(&mut down, &y, false), (&mut across, &x, true)] {
            let turn = |a: f32, b: f32| if side { (b, a) } else { (a, b) };
            let of = |(x, y)| Point::new(x, y);
            let (px, py) = turn(97.0, at);
            let pointer = Pointer::mouse(px, py);
            let button = Button::Primary;
            ui.event(&match what {
                "move" => Event::PointerMove(pointer),
                "down" => Event::PointerDown { pointer, button },
                "up" => Event::PointerUp { pointer, button },
                _ => Event::Wheel {
                    position: Point::new(97.0, 97.0),
                    delta: of(turn(0.0, at)),
                    source: WheelSource::Wheel,
                },
            });
            ui.update();
            let rects = painted(ui).into_iter();
            let rects = rects.map(|(a, b)| (turn(a.x, a.y), turn(b.x, b.y)));
            moved.push((scroll.offset.get(), rects.collect::<Vec<_>>()));
        }
        assert!(moved[0].1.len() == 2 && moved[0].0 > 0.0 || what == "move");
        assert_eq!(moved[0], moved[1], "{what}");
    }
}

#[test]
fn what_comes_under_a_still_pointer_knows_it() {
    let offset = Signal::new(0.0);
    let mut ui = ui(list(100_usize, 20.0, offset.clone(), |i| {
        button(
            i.to_string(),
            || {},
            move |state| {
                let hovered = state.hovered;
                text(move || format!("{i}{}", if hovered.get() { " over" } else { "" }))
            },
        )
    }));
    let over = |ui: &Ui| {
        let all = labels(ui).into_iter();
        all.filter(|l| l.ends_with("over")).collect::<Vec<_>>()
    };
    ui.event(&Event::PointerMove(Pointer::mouse(5.0, 50.0)));
    ui.update();
    assert_eq!(
        over(&ui),
        ["2 over"],
        "it was not there when the pointer came"
    );
    offset.set(60.0);
    ui.update();
    assert_eq!(over(&ui), ["5 over"]);
    assert!(!ui.needs_update());
}

#[test]
fn a_hint_opens_after_the_pointer_rests_and_leaves_with_a_press_or_the_pointer() {
    let log = Signal::new(Vec::new());
    let mut ui = ui(column([
        hint("Saves the file", noted("Save", &log), || {
            text("Saves the file")
        }),
        sized(Some(200.0), Some(80.0), text("elsewhere")),
    ]));
    let shown = |ui: &Ui| {
        let nodes = ui.semantics();
        nodes
            .iter()
            .any(|n| n.semantics.label.as_deref() == Some("Saves the file"))
    };
    ui.tick(1.0);
    ui.update();
    let move_to = |ui: &mut Ui, y: f32| {
        ui.event(&Event::PointerMove(Pointer::mouse(5.0, y)));
    };
    move_to(&mut ui, 5.0);
    ui.tick(1.3);
    ui.update();
    assert!(!shown(&ui), "not at once");
    ui.tick(1.6);
    ui.update();
    assert!(shown(&ui), "after resting");
    click(&mut ui, 5.0, 5.0);
    ui.update();
    assert_eq!(
        (shown(&ui), log.get().len()),
        (false, 1),
        "a press hides it"
    );
    ui.tick(5.0);
    ui.update();
    assert!(!shown(&ui), "and it stays away");
    move_to(&mut ui, 100.0);
    move_to(&mut ui, 5.0);
    ui.tick(6.0);
    ui.update();
    assert!(shown(&ui), "until the pointer comes back");
    move_to(&mut ui, 100.0);
    ui.update();
    assert!(!shown(&ui), "leaving hides it");
    move_to(&mut ui, 5.0);
    move_to(&mut ui, 100.0);
    ui.tick(9.0);
    ui.update();
    assert!(!shown(&ui), "passing over opens nothing");
    assert_eq!(ui.next_frame(), None, "and nothing is waited for");
}

#[test]
fn a_dropdown_shows_its_choice_and_takes_another_with_pointer_or_keys() {
    let chosen = Signal::new(0_usize);
    let mut ui = ui(column([dropdown(
        "Font",
        vec!["Inter".into(), "Serif".into(), "Mono".into()],
        chosen.clone(),
        |_| empty(),
        |option, _| sized(Some(100.0), Some(20.0), text(option)),
    )]));
    ui.update();
    let labels = |ui: &Ui, role: Role| -> Vec<String> {
        let nodes = ui.semantics();
        let named = nodes.iter().filter(|n| n.semantics.role == role);
        named.filter_map(|n| n.semantics.label.clone()).collect()
    };
    assert_eq!(labels(&ui, Role::Button), ["Font: Inter"]);
    assert!(labels(&ui, Role::MenuItem).is_empty(), "closed");
    key(&mut ui, Key::Tab);
    key(&mut ui, Key::Enter);
    ui.update();
    assert_eq!(labels(&ui, Role::MenuItem), ["Inter", "Serif", "Mono"]);
    key(&mut ui, Key::Down);
    key(&mut ui, Key::Enter);
    ui.update();
    assert_eq!(chosen.get(), 1);
    assert_eq!(labels(&ui, Role::Button), ["Font: Serif"]);
    assert!(labels(&ui, Role::MenuItem).is_empty(), "and closes");
    let button = ui.semantics();
    let button = button.iter().find(|n| n.semantics.role == Role::Button);
    ui.activate(button.expect("there").id);
    ui.update();
    let nodes = ui.semantics();
    let mono = nodes
        .iter()
        .find(|n| n.semantics.label.as_deref() == Some("Mono"))
        .expect("open");
    let at = (mono.bounds.min.x + 2.0, mono.bounds.min.y + 2.0);
    click(&mut ui, at.0, at.1);
    ui.update();
    assert_eq!(chosen.get(), 2);
    assert!(labels(&ui, Role::MenuItem).is_empty());
    chosen.set(9);
    ui.update();
    assert_eq!(
        labels(&ui, Role::Button),
        ["Font"],
        "a choice that is not there"
    );
}

#[test]
fn radio_buttons_and_tabs_hold_one_choice_among_them() {
    let align = Signal::new(0_usize);
    let sheet = Signal::new(1_usize);
    let look = |name: &'static str| move |_, _| sized(Some(60.0), Some(20.0), text(name));
    let mut ui = ui(column([
        radio("Left", 0, align.clone(), look("Left")),
        radio("Right", 1, align.clone(), look("Right")),
        row([
            tab("Sheet1", 0, sheet.clone(), look("Sheet1")),
            tab("Sheet2", 1, sheet.clone(), look("Sheet2")),
        ]),
    ]));
    ui.update();
    let states = |ui: &Ui, role: Role| -> Vec<(String, Option<bool>)> {
        let nodes = ui.semantics();
        nodes
            .iter()
            .filter(|n| n.semantics.role == role)
            .filter_map(|n| Some((n.semantics.label.clone()?, n.semantics.checked)))
            .collect()
    };
    let on =
        |a: &str, x: bool, b: &str, y: bool| vec![(a.to_owned(), Some(x)), (b.to_owned(), Some(y))];
    assert_eq!(
        states(&ui, Role::RadioButton),
        on("Left", true, "Right", false)
    );
    assert_eq!(states(&ui, Role::Tab), on("Sheet1", false, "Sheet2", true));
    key(&mut ui, Key::Tab);
    key(&mut ui, Key::Tab);
    key(&mut ui, Key::Space);
    ui.update();
    assert_eq!((align.get(), sheet.get()), (1, 1));
    assert_eq!(
        states(&ui, Role::RadioButton),
        on("Left", false, "Right", true)
    );
    key(&mut ui, Key::Space);
    assert_eq!(align.get(), 1, "choosing again changes nothing");
    key(&mut ui, Key::Tab);
    key(&mut ui, Key::Enter);
    ui.update();
    assert_eq!(states(&ui, Role::Tab), on("Sheet1", true, "Sheet2", false));
}

#[test]
fn a_secondary_press_opens_a_menu_where_the_pointer_is() {
    let log = Signal::new(Vec::new());
    let items = log.clone();
    let mut ui = ui(context_menu(
        "Cell",
        sized(Some(240.0), Some(160.0), noted("behind", &log)),
        move |open| {
            let items = items.clone();
            let copy = move || {
                items.update(|l| l.push("Copy"));
                open.set(false);
            };
            sized(
                Some(60.0),
                Some(20.0),
                menu_item("Copy", copy, |_| text("Copy")),
            )
        },
    ));
    ui.update();
    let item = |ui: &Ui| {
        let nodes = ui.semantics();
        let copy = nodes
            .into_iter()
            .find(|n| n.semantics.label.as_deref() == Some("Copy"));
        copy.map(|n| (n.bounds.min.x, n.bounds.min.y))
    };
    assert_eq!(item(&ui), None);
    let secondary = |ui: &mut Ui, x: f32, y: f32| {
        ui.event(&Event::PointerDown {
            pointer: Pointer::mouse(x, y),
            button: Button::Secondary,
        });
        ui.event(&Event::PointerUp {
            pointer: Pointer::mouse(x, y),
            button: Button::Secondary,
        });
        ui.update();
    };
    secondary(&mut ui, 30.0, 40.0);
    assert_eq!(item(&ui), Some((30.0, 40.0)));
    assert!(log.get().is_empty(), "it presses nothing behind");
    click(&mut ui, 35.0, 45.0);
    assert_eq!(log.get(), ["Copy"]);
    ui.update();
    assert_eq!(item(&ui), None, "an entry closes it");
    secondary(&mut ui, 100.0, 50.0);
    assert_eq!(item(&ui), Some((100.0, 50.0)), "and again elsewhere");
}

/// A menu with an entry, an entry that opens another menu, and what was chosen.
fn menu_with_a_submenu(log: &Signal<Vec<&'static str>>, open: &Signal<bool>) -> Ui {
    let log = log.clone();
    let mut ui = ui(popup(
        "File",
        open.clone(),
        OverlayKind::Menu,
        Placement::Below,
        sized(Some(10.0), Some(10.0), empty()),
        move || {
            let (log, inner) = (log.clone(), log.clone());
            let item = |name: &'static str, log: &Signal<Vec<&'static str>>| {
                let log = log.clone();
                menu_item(
                    name,
                    move || {
                        let mut seen = log.get();
                        seen.push(name);
                        log.set(seen);
                    },
                    move |_| sized(Some(60.0), Some(20.0), text(name)),
                )
            };
            column([
                item("open", &log),
                submenu(
                    "recent",
                    |_| sized(Some(60.0), Some(20.0), text("recent")),
                    move || column([item("one", &inner)]),
                ),
            ])
        },
    ));
    ui.update();
    ui
}

fn centre(ui: &Ui, label: &str) -> Option<Point> {
    let nodes = ui.semantics();
    let found = nodes.into_iter().find(|n| {
        n.semantics.role == Role::MenuItem && n.semantics.label.as_deref() == Some(label)
    })?;
    Some(Point::new(
        f32::midpoint(found.bounds.min.x, found.bounds.max.x),
        f32::midpoint(found.bounds.min.y, found.bounds.max.y),
    ))
}

fn point_at(ui: &mut Ui, label: &str) {
    let at = centre(ui, label).expect("shown");
    ui.event(&Event::PointerMove(Pointer::mouse(at.x, at.y)));
    ui.update();
}

#[test]
fn a_submenu_opens_beside_its_entry_under_the_pointer_and_leaves_for_another() {
    let (log, open) = (Signal::new(Vec::new()), Signal::new(true));
    let mut ui = menu_with_a_submenu(&log, &open);
    assert_eq!(centre(&ui, "one"), None);
    point_at(&mut ui, "recent");
    let (entry, inner) = (centre(&ui, "recent"), centre(&ui, "one").expect("opened"));
    assert!(inner.x > entry.expect("still there").x + 30.0, "beside it");
    point_at(&mut ui, "one");
    assert!(centre(&ui, "one").is_some(), "the pointer is in it");
    point_at(&mut ui, "open");
    assert_eq!(centre(&ui, "one"), None, "another entry closes it");
    assert!(open.get(), "and not the menu it came from");
}

#[test]
fn a_submenu_is_worked_with_the_arrows() {
    let (log, open) = (Signal::new(Vec::new()), Signal::new(true));
    let mut ui = menu_with_a_submenu(&log, &open);
    key(&mut ui, Key::Down);
    ui.update();
    assert_eq!(focused(&ui).as_deref(), Some("recent"));
    key(&mut ui, Key::Right);
    ui.update();
    assert_eq!(focused(&ui).as_deref(), Some("one"));
    key(&mut ui, Key::Left);
    ui.update();
    assert_eq!(centre(&ui, "one"), None);
    assert_eq!(focused(&ui).as_deref(), Some("recent"));
    assert!(open.get());
}

#[test]
fn what_is_in_a_submenu_is_chosen_and_a_press_outside_closes_both() {
    let (log, open) = (Signal::new(Vec::new()), Signal::new(true));
    let mut ui = menu_with_a_submenu(&log, &open);
    point_at(&mut ui, "recent");
    let at = centre(&ui, "one").expect("opened");
    click(&mut ui, at.x, at.y);
    assert_eq!(log.get(), ["one"]);
    assert!(open.get(), "what an entry does is up to the app");
    ui.update();
    click(&mut ui, 230.0, 150.0);
    ui.update();
    assert!(!open.get());
    assert_eq!(centre(&ui, "one"), None);
}

#[test]
fn the_natural_height_is_asked_for_without_showing_it_that_way() {
    let mut ui = ui(column_with(
        4.0,
        Align::Start,
        [
            sized(Some(100.0), Some(30.0), empty()),
            styled_text(
                "one two three four five",
                TextStyle::new(14.0),
                Color::BLACK,
            ),
        ],
    ));
    ui.update();
    // FixedMeasurer wraps a narrow text onto more lines.
    let wide = ui.natural_height(1000.0);
    let narrow = ui.natural_height(40.0);
    assert!(wide > 34.0 && wide < narrow, "{wide} {narrow}");
    // Shown again at its own size, nothing has moved.
    ui.update();
    assert_eq!(ui.size(), Size::new(W as f32, H as f32));
    let drawn = Screen::whole(&ui);
    ui.invalidate_all();
    ui.update();
    assert!(drawn == Screen::whole(&ui));
}
