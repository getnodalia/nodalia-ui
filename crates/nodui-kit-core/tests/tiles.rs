use std::rc::Rc;

use nodui_kit_core::access::Role;
use nodui_kit_core::event::{Button, Event, Key, Modifiers, Pointer};
use nodui_kit_core::field::TextField;
use nodui_kit_core::geometry::{Rect, Size};
use nodui_kit_core::reactive::Signal;
use nodui_kit_core::scene::FixedMeasurer;
use nodui_kit_core::tree::Ui;
use nodui_kit_core::view::{
    Align, Tiles, View, button, column, column_with, empty, leave_keyboard, proportion, sized,
    tiles,
};

fn ui(view: View, width: f32, height: f32) -> Ui {
    let mut ui = Ui::new(view, Size::new(width, height), Rc::new(FixedMeasurer));
    ui.update();
    ui
}

/// Where each button is.
fn buttons(ui: &Ui) -> Vec<Rect> {
    let nodes = ui.semantics();
    let buttons = nodes.iter().filter(|n| n.semantics.role == Role::Button);
    buttons.map(|n| n.bounds).collect()
}

fn tall(height: f32) -> View {
    button("b", || {}, move |_| sized(None, Some(height), empty()))
}

const THREE: Tiles = Tiles {
    narrowest: 90.0,
    gap: 10.0,
    most: 3,
};

#[test]
fn tiles_share_the_width_and_a_row_is_as_tall_as_its_tallest() {
    let view = || column([tiles(THREE, [20.0, 40.0, 30.0, 50.0].map(tall))]);
    let mut shown = ui(view(), 210.0, 300.0);
    let at = |x: f32, y: f32, h: f32| Rect::new(x, y, x + 100.0, y + h);
    let two = [
        at(0.0, 0.0, 20.0),
        at(110.0, 0.0, 40.0),
        at(0.0, 50.0, 30.0),
        at(110.0, 50.0, 50.0),
    ];
    assert_eq!(buttons(&shown), two);
    // Room for one, for less than one, and for more than the most.
    for (width, columns) in [(120.0, 1), (40.0, 1), (900.0, 3)] {
        shown.resize(Size::new(width, 300.0));
        shown.update();
        let row = buttons(&shown);
        assert_eq!(row.iter().filter(|b| b.min.y == 0.0).count(), columns);
        assert!(row.iter().all(|b| b.max.x <= width + 0.01), "{row:?}");
    }
}

#[test]
fn a_proportion_is_kept_in_whatever_room_there_is() {
    let size = |ratio: f32, width: f32, height: f32| {
        let inner = button("b", || {}, |_| empty());
        let kept = column([proportion(ratio, inner)]);
        let shown = ui(kept, width, height);
        let bounds = buttons(&shown)[0];
        (bounds.max.x - bounds.min.x, bounds.max.y - bounds.min.y)
    };
    assert_eq!(size(2.0, 100.0, 300.0), (100.0, 50.0));
    assert_eq!(size(f32::NAN, 100.0, 300.0), (100.0, 100.0));
    assert_eq!(size(-1.0, 100.0, 300.0), (100.0, 100.0));
}

#[test]
fn a_press_leaves_the_keyboard_where_it_was_except_on_a_text() {
    let pressed = Signal::new(0);
    let count = pressed.clone();
    let push = button(
        "b",
        move || count.set(count.get() + 1),
        |_| sized(None, Some(20.0), empty()),
    );
    let write = TextField::new(Signal::new(String::new())).view();
    let mut ui = ui(
        leave_keyboard(column_with(
            0.0,
            Align::Stretch,
            [push, sized(None, Some(30.0), write)],
        )),
        100.0,
        60.0,
    );
    let press = |ui: &mut Ui, y: f32| {
        let (pointer, button) = (Pointer::mouse(50.0, y), Button::Primary);
        ui.event(&Event::PointerDown { pointer, button });
        ui.event(&Event::PointerUp { pointer, button });
    };
    press(&mut ui, 10.0);
    assert_eq!((pressed.get(), ui.focus()), (1, None));
    // The Tab key gives it the keyboard, and a press on it does not take that away.
    let (key, modifiers) = (Key::Tab, Modifiers::default());
    ui.event(&Event::Key { key, modifiers });
    let there = ui.focus();
    assert!(there.is_some());
    press(&mut ui, 10.0);
    assert_eq!((pressed.get(), ui.focus()), (2, there));
    press(&mut ui, 35.0);
    assert!(ui.focus().is_some() && ui.focus() != there);
}
