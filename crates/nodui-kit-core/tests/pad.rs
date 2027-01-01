//! What the person does on a [`Pad`].

use std::rc::Rc;

use nodui_kit_core::access::Role;
use nodui_kit_core::event::{Button, Event, Key, Modifiers, Pointer};
use nodui_kit_core::geometry::{Point, Size};
use nodui_kit_core::reactive::Signal;
use nodui_kit_core::scene::{Color, Command, FixedMeasurer};
use nodui_kit_core::tree::Ui;
use nodui_kit_core::view::{Pad, PadStyle, empty};

const RING: Color = Color {
    r: 255,
    g: 255,
    b: 255,
    a: 255,
};

/// A surface of 200 by 100.
fn ui(pad: Pad) -> Ui {
    let style = PadStyle {
        knob: 8.0,
        ring: RING,
        ..PadStyle::default()
    };
    let view = pad.view(style, empty());
    let mut ui = Ui::new(view, Size::new(200.0, 100.0), Rc::new(FixedMeasurer));
    ui.update();
    ui
}

fn down(ui: &mut Ui, x: f32, y: f32) {
    let (pointer, button) = (Pointer::mouse(x, y), Button::Primary);
    ui.event(&Event::PointerDown { pointer, button });
}

fn to(ui: &mut Ui, x: f32, y: f32, command: bool) {
    let mut pointer = Pointer::mouse(x, y);
    pointer.modifiers.command = command;
    ui.event(&Event::PointerMove(pointer));
}

fn up(ui: &mut Ui, x: f32, y: f32) {
    let (pointer, button) = (Pointer::mouse(x, y), Button::Primary);
    ui.event(&Event::PointerUp { pointer, button });
}

fn key(ui: &mut Ui, key: Key, shift: bool) -> bool {
    let modifiers = Modifiers {
        shift,
        ..Modifiers::default()
    };
    ui.event(&Event::Key { key, modifiers })
}

fn near(a: Point, b: (f32, f32)) -> bool {
    (a.x - b.0).abs() < 1e-3 && (a.y - b.1).abs() < 1e-3
}

#[test]
fn a_pad_follows_the_pointer_both_ways_and_stops_at_its_edges() {
    let value = Signal::new(Point::new(0.0, 0.0));
    let held = Signal::new(false);
    let mut ui = ui(Pad::new("Tone", value.clone()).held(held.clone()));
    down(&mut ui, 100.0, 25.0);
    assert!(held.get());
    assert!(near(value.get(), (0.5, 0.25)), "{:?}", value.get());
    to(&mut ui, 900.0, -40.0, false);
    assert!(near(value.get(), (1.0, 0.0)), "{:?}", value.get());
    up(&mut ui, 900.0, -40.0);
    assert!(!held.get());
    to(&mut ui, 20.0, 20.0, false);
    assert!(near(value.get(), (1.0, 0.0)), "released");
}

#[test]
fn the_arrows_move_the_knob_of_a_pad_and_shift_makes_them_longer() {
    let value = Signal::new(Point::new(0.5, 0.5));
    let mut ui = ui(Pad::new("Tone", value.clone()));
    down(&mut ui, 100.0, 50.0);
    up(&mut ui, 100.0, 50.0);
    assert!(key(&mut ui, Key::Right, false));
    assert!(key(&mut ui, Key::Up, true));
    assert!(near(value.get(), (0.51, 0.4)), "{:?}", value.get());
    assert!(!key(&mut ui, Key::Enter, false));
    let node = ui
        .semantics()
        .into_iter()
        .find(|n| n.semantics.role == Role::Slider)
        .expect("a slider");
    assert_eq!(node.semantics.label.as_deref(), Some("Tone"));
    assert_eq!(node.semantics.value.as_deref(), Some("51 %, 40 %"));
}

#[test]
fn escape_puts_back_what_a_drag_on_a_pad_changed() {
    let value = Signal::new(Point::new(0.5, 0.5));
    let mut ui = ui(Pad::new("Tone", value.clone()));
    down(&mut ui, 20.0, 20.0);
    to(&mut ui, 40.0, 40.0, false);
    ui.event(&Event::PointerCancel);
    assert!(near(value.get(), (0.5, 0.5)), "{:?}", value.get());
}

#[test]
fn a_double_press_resets_a_pad_and_ctrl_makes_a_drag_finer() {
    let value = Signal::new(Point::new(0.0, 0.0));
    let mut ui = ui(Pad::new("Tone", value.clone()).reset(Point::new(0.5, 0.5)));
    ui.tick(1.0);
    down(&mut ui, 20.0, 20.0);
    up(&mut ui, 20.0, 20.0);
    ui.tick(1.1);
    down(&mut ui, 20.0, 20.0);
    assert!(near(value.get(), (0.5, 0.5)), "{:?}", value.get());
    to(&mut ui, 22.0, 20.0, false);
    assert!(
        near(value.get(), (0.5, 0.5)),
        "the rest of it moves nothing"
    );
    up(&mut ui, 22.0, 20.0);
    ui.tick(5.0);
    down(&mut ui, 100.0, 50.0);
    to(&mut ui, 120.0, 50.0, true);
    assert!(near(value.get(), (0.51, 0.5)), "{:?}", value.get());
}

#[test]
fn a_round_pad_keeps_its_knob_in_the_circle() {
    let value = Signal::new(Point::new(0.5, 0.5));
    let mut ui = ui(Pad::new("Tint", value.clone()).round());
    down(&mut ui, 199.0, 99.0);
    let at = value.get();
    let away = (at.x - 0.5).hypot(at.y - 0.5);
    assert!((away - 0.5).abs() < 1e-3, "{at:?}");
}

#[test]
fn a_pad_draws_its_knob_over_the_ground_where_the_value_says() {
    let value = Signal::new(Point::new(0.25, f32::NAN));
    let mut ui = ui(Pad::new("Tone", value.clone()));
    let knob = |ui: &Ui| {
        let mut at = None;
        ui.replay_all(|placed| {
            for command in placed.commands {
                if let Command::Circle { center, fill, .. } = command {
                    if *fill == RING {
                        at = Some((center.x, center.y));
                    }
                }
            }
        });
        at
    };
    assert_eq!(
        knob(&ui),
        Some((50.0, 50.0)),
        "what is no number is the middle"
    );
    value.set(Point::new(1.0, 1.0));
    ui.update();
    assert_eq!(knob(&ui), Some((200.0, 100.0)));
}
