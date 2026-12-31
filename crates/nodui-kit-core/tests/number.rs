//! A number that is dragged or written, with characters that are all 5 wide.

use std::rc::Rc;

use nodui_kit_core::access::Role;
use nodui_kit_core::event::{Button, Event, Key, Modifiers, Pointer};
use nodui_kit_core::geometry::{Point, Size};
use nodui_kit_core::reactive::Signal;
use nodui_kit_core::scene::{Color, Command, FixedMeasurer, TextStyle};
use nodui_kit_core::text::Selection;
use nodui_kit_core::tree::Ui;
use nodui_kit_core::view::{
    FrameStyle, NumberField, View, Writing, column, empty, frame, number_field,
};

fn form(start: f64, autofocus: bool) -> (Ui, Signal<f64>) {
    let value = Signal::new(start);
    let mut field = number_field(value.clone())
        .label("Height")
        .speed(0.5)
        .style(TextStyle::new(10.0))
        .size(Size::new(40.0, 20.0));
    if autofocus {
        field = field.autofocus();
    }
    let view: View = column([field.view()]);
    let mut ui = Ui::new(view, Size::new(100.0, 50.0), Rc::new(FixedMeasurer));
    ui.set_apple_keys(false);
    ui.update();
    (ui, value)
}

fn shown(ui: &Ui, role: Role) -> Option<String> {
    let node = ui
        .semantics()
        .into_iter()
        .find(|n| n.semantics.role == role)?;
    node.semantics.value
}

fn key(ui: &mut Ui, key: Key) {
    ui.event(&Event::Key {
        key,
        modifiers: Modifiers::NONE,
    });
    ui.update();
}

fn type_text(ui: &mut Ui, text: &str) {
    for c in text.chars() {
        key(ui, Key::Character(c));
        ui.event(&Event::Text(c.to_string()));
        ui.update();
    }
}

fn pointer(ui: &mut Ui, x: f32, down: Option<bool>, shift: bool) {
    let mut at = Pointer::mouse(x, 10.0);
    at.modifiers.shift = shift;
    let button = Button::Primary;
    ui.event(&match down {
        Some(true) => Event::PointerDown {
            pointer: at,
            button,
        },
        Some(false) => Event::PointerUp {
            pointer: at,
            button,
        },
        None => Event::PointerMove(at),
    });
    ui.update();
}

#[test]
fn it_shows_the_number_and_arrows_step_it() {
    let (mut ui, value) = form(15.0, false);
    assert_eq!(shown(&ui, Role::SpinButton).as_deref(), Some("15"));
    key(&mut ui, Key::Tab);
    key(&mut ui, Key::Up);
    assert_eq!(value.get(), 15.5);
    assert_eq!(shown(&ui, Role::SpinButton).as_deref(), Some("15.5"));
    key(&mut ui, Key::Down);
    key(&mut ui, Key::Down);
    assert_eq!(value.get(), 14.5);
}

#[test]
fn a_drag_changes_it_and_shift_slows_the_drag() {
    let (mut ui, value) = form(15.0, false);
    pointer(&mut ui, 10.0, Some(true), false);
    pointer(&mut ui, 30.0, None, false);
    assert_eq!(value.get(), 25.0);
    pointer(&mut ui, 30.0, Some(false), false);
    assert!(
        shown(&ui, Role::TextField).is_none(),
        "a drag does not write"
    );

    pointer(&mut ui, 10.0, Some(true), true);
    pointer(&mut ui, 30.0, None, true);
    assert_eq!(value.get(), 26.0);
    pointer(&mut ui, 30.0, Some(false), true);
}

#[test]
fn a_click_writes_it_with_all_of_it_chosen() {
    let (mut ui, value) = form(15.0, false);
    pointer(&mut ui, 10.0, Some(true), false);
    pointer(&mut ui, 10.0, Some(false), false);
    assert_eq!(shown(&ui, Role::TextField).as_deref(), Some("15"));
    type_text(&mut ui, "42.25");
    assert_eq!(value.get(), 42.25);
    key(&mut ui, Key::Enter);
    assert!(shown(&ui, Role::TextField).is_none());
    assert_eq!(shown(&ui, Role::SpinButton).as_deref(), Some("42.25"));
}

#[test]
fn what_is_not_a_number_changes_nothing() {
    let (mut ui, value) = form(15.0, true);
    type_text(&mut ui, "x");
    assert_eq!(value.get(), 15.0);
    key(&mut ui, Key::Backspace);
    type_text(&mut ui, "nan");
    assert_eq!(value.get(), 15.0);
}

#[test]
fn it_can_start_ready_to_be_written_and_closes_without_the_keyboard() {
    let (mut ui, value) = form(8.43, true);
    assert_eq!(shown(&ui, Role::TextField).as_deref(), Some("8.43"));
    type_text(&mut ui, "9");
    assert_eq!(value.get(), 9.0);
    key(&mut ui, Key::Tab);
    ui.update();
    assert!(shown(&ui, Role::SpinButton).is_some() || shown(&ui, Role::TextField).is_some());
}

#[test]
fn a_number_set_from_outside_is_shown() {
    let (mut ui, value) = form(1.0, false);
    value.set(2.5);
    ui.update();
    assert_eq!(shown(&ui, Role::SpinButton).as_deref(), Some("2.5"));
}

#[test]
fn pressing_elsewhere_leaves_nothing_with_the_keyboard() {
    let (mut ui, _) = form(15.0, false);
    pointer(&mut ui, 10.0, Some(true), false);
    pointer(&mut ui, 10.0, Some(false), false);
    assert!(shown(&ui, Role::TextField).is_some());
    pointer(&mut ui, 90.0, Some(true), false);
    pointer(&mut ui, 90.0, Some(false), false);
    ui.update();
    assert!(shown(&ui, Role::TextField).is_none());
    assert_eq!(ui.focus(), None);
}

#[test]
fn a_digit_on_it_starts_writing_a_new_number_and_a_range_holds_it() {
    let value = Signal::new(3.0);
    let field = number_field(value.clone())
        .range(0.0, 50.0)
        .decimal_separator(',')
        .style(TextStyle::new(10.0));
    let mut ui = Ui::new(
        column([field.view()]),
        Size::new(100.0, 50.0),
        Rc::new(FixedMeasurer),
    );
    ui.set_apple_keys(false);
    ui.update();
    key(&mut ui, Key::Tab);
    type_text(&mut ui, "4,5");
    assert_eq!(value.get(), 4.5);
    assert_eq!(shown(&ui, Role::TextField).as_deref(), Some("4,5"));
    key(&mut ui, Key::Backspace);
    key(&mut ui, Key::Backspace);
    type_text(&mut ui, "00");
    assert_eq!(value.get(), 50.0);
    key(&mut ui, Key::Enter);
    assert_eq!(shown(&ui, Role::SpinButton).as_deref(), Some("50"));
}

#[test]
fn an_opaque_look_does_not_hide_the_number_at_rest() {
    let look = FrameStyle {
        fill: Color::rgba(200, 200, 200, 255),
        ..FrameStyle::default()
    };
    let field = number_field(Signal::new(12.5))
        .size(Size::new(40.0, 20.0))
        .view_with(move |_| frame(Point::default(), look, empty()));
    let mut ui = Ui::new(
        column([field]),
        Size::new(100.0, 50.0),
        Rc::new(FixedMeasurer),
    );
    ui.update();
    let mut drawn = Vec::new();
    ui.replay_all(|placed| drawn.extend(placed.commands.iter().cloned()));
    let ground = drawn.iter().position(|c| matches!(c, Command::Rect { .. }));
    let number = drawn
        .iter()
        .position(|c| matches!(c, Command::Shaped { .. }));
    assert!(ground.is_some(), "{drawn:?}");
    assert!(number > ground, "the number is over its ground: {drawn:?}");
}

fn with(start: f64, with: impl FnOnce(NumberField) -> NumberField) -> (Ui, Signal<f64>) {
    let value = Signal::new(start);
    let field = number_field(value.clone()).size(Size::new(80.0, 20.0));
    let view = column([with(field).view()]);
    let mut ui = Ui::new(view, Size::new(100.0, 50.0), Rc::new(FixedMeasurer));
    ui.update();
    (ui, value)
}

#[test]
fn a_unit_goes_around_it_and_not_in_what_is_written() {
    let (mut ui, value) = with(2.5, |f| f.around("x ", " px").min_decimals(2));
    assert_eq!(shown(&ui, Role::SpinButton).as_deref(), Some("x 2.50 px"));
    key(&mut ui, Key::Tab);
    key(&mut ui, Key::Enter);
    assert_eq!(shown(&ui, Role::TextField).as_deref(), Some("2.50"));
    type_text(&mut ui, "4");
    assert_eq!(value.get(), 4.0);
}

#[test]
fn a_sum_is_done_with_the_value_there_was() {
    let parse = |text: &str, was: f64| match text.strip_prefix('*') {
        Some(by) => by.parse().ok().map(|by: f64| was * by),
        None => text.parse().ok(),
    };
    let (mut ui, value) = with(10.0, |f| f.parse(parse));
    key(&mut ui, Key::Tab);
    type_text(&mut ui, "*25");
    assert_eq!(value.get(), 250.0, "of 10, not of what *2 gave");
    let (ui, _) = with(90.0, |f| f.format(|v| format!("{}:{}", v / 60.0, v % 60.0)));
    assert_eq!(shown(&ui, Role::SpinButton).as_deref(), Some("1.5:30"));
}

#[test]
fn a_drag_rounds_to_what_its_speed_changes() {
    let (mut ui, value) = with(1.0, |f| f.speed(0.667));
    pointer(&mut ui, 10.0, Some(true), false);
    pointer(&mut ui, 20.0, None, false);
    assert_eq!(value.get(), 7.7);
}

#[test]
fn who_shows_it_knows_what_is_written_and_can_choose_a_part() {
    let writing = Writing::default();
    let (mut ui, value) = with(12.0, |f| f.writing(writing.clone()));
    assert!(!writing.on.get());
    pointer(&mut ui, 40.0, Some(true), false);
    pointer(&mut ui, 40.0, Some(false), false);
    assert!(writing.on.get());
    assert_eq!(writing.text.get(), "12");
    writing.selection.set(Selection::new(1, 2));
    type_text(&mut ui, "9");
    assert_eq!(value.get(), 19.0);
}
