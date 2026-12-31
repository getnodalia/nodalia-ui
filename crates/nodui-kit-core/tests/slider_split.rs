use std::rc::Rc;

use nodui_kit_core::access::Role;
use nodui_kit_core::event::{Button, Cursor, Event, Key, Modifiers, Pointer};
use nodui_kit_core::geometry::Size;
use nodui_kit_core::reactive::Signal;
use nodui_kit_core::scene::{Bitmap, Color, Command, FixedMeasurer};
use nodui_kit_core::tree::Ui;
use nodui_kit_core::view::{
    Slider, SliderStyle, SplitStyle, View, empty, image, slider, split, text,
};

fn ui(view: View, width: f32, height: f32) -> Ui {
    let mut ui = Ui::new(view, Size::new(width, height), Rc::new(FixedMeasurer));
    ui.update();
    ui
}

fn down(ui: &mut Ui, x: f32, y: f32) {
    let (pointer, button) = (Pointer::mouse(x, y), Button::Primary);
    ui.event(&Event::PointerDown { pointer, button });
}

fn to(ui: &mut Ui, x: f32, y: f32) {
    ui.event(&Event::PointerMove(Pointer::mouse(x, y)));
}

fn up(ui: &mut Ui, x: f32, y: f32) {
    let (pointer, button) = (Pointer::mouse(x, y), Button::Primary);
    ui.event(&Event::PointerUp { pointer, button });
}

fn key(ui: &mut Ui, key: Key) -> bool {
    ui.event(&Event::Key {
        key,
        modifiers: Modifiers::default(),
    })
}

fn style() -> SliderStyle {
    SliderStyle {
        height: 20.0,
        ..SliderStyle::default()
    }
}

#[test]
fn a_slider_follows_the_pointer_and_the_keys_within_its_range() {
    let value = Signal::new(0.0);
    let view = slider("Scale", value.clone(), (0.0, 200.0), 10.0, style());
    // The knob travels from 10 to 110.
    let mut ui = ui(view, 120.0, 20.0);
    down(&mut ui, 60.0, 10.0);
    assert_eq!(value.get(), 100.0);
    to(&mut ui, 500.0, 90.0);
    assert_eq!(value.get(), 200.0);
    to(&mut ui, -500.0, 10.0);
    assert_eq!(value.get(), 0.0);
    up(&mut ui, -500.0, 10.0);
    to(&mut ui, 60.0, 10.0);
    assert_eq!(value.get(), 0.0, "released");
    assert!(key(&mut ui, Key::Right));
    assert_eq!(value.get(), 10.0);
    assert!(key(&mut ui, Key::End));
    assert_eq!(value.get(), 200.0);
    assert!(key(&mut ui, Key::Right));
    assert_eq!(value.get(), 200.0);
    let node = ui
        .semantics()
        .into_iter()
        .find(|n| n.semantics.role == Role::Slider);
    assert_eq!(node.and_then(|n| n.semantics.value).as_deref(), Some("200"));
}

#[test]
fn a_slider_with_no_room_or_a_bad_range_takes_nothing() {
    for range in [(5.0, 5.0), (10.0, 0.0), (f32::NAN, 1.0)] {
        let value = Signal::new(0.0);
        let mut ui = ui(slider("x", value.clone(), range, 0.0, style()), 8.0, 20.0);
        down(&mut ui, 4.0, 10.0);
        key(&mut ui, Key::End);
        assert!(value.get().is_finite(), "{range:?}");
    }
}

/// What the interface draws, without where each element is.
fn drawn(ui: &Ui) -> Vec<Command> {
    let mut commands = Vec::new();
    ui.replay_all(|placed| commands.extend(placed.commands.iter().cloned()));
    commands
}

const FILL: Color = Color {
    r: 1,
    g: 2,
    b: 3,
    a: 255,
};

fn bar(ui: &Ui) -> Option<(f32, f32)> {
    drawn(ui).iter().find_map(|command| match command {
        Command::Rect { rect, fill, .. } if *fill == FILL => Some((rect.min.x, rect.max.x)),
        _ => None,
    })
}

#[test]
fn a_bar_starts_where_the_slider_says() {
    let value = Signal::new(50.0);
    let look = SliderStyle {
        inset: 3.0,
        fill: FILL,
        ..style()
    };
    let view = Slider::new("Tint", value.clone(), (-100.0, 100.0))
        .from(0.0)
        .view(look);
    let mut ui = ui(view, 120.0, 20.0);
    // The knob travels from 10 to 110, and is 7 wide on each side.
    assert_eq!(bar(&ui), Some((60.0, 92.0)));
    value.set(-50.0);
    ui.update();
    assert_eq!(bar(&ui), Some((28.0, 60.0)));
    value.set(-900.0);
    ui.update();
    assert_eq!(bar(&ui), Some((3.0, 60.0)), "never past the end");
}

#[test]
fn a_ramp_takes_the_place_of_the_bar() {
    let look = SliderStyle {
        fill: FILL,
        ..style()
    };
    let view = Slider::new("Hue", Signal::new(0.0), (0.0, 1.0))
        .ramp([FILL, Color::default()])
        .view(look);
    let ui = ui(view, 120.0, 20.0);
    assert_eq!(bar(&ui), None);
    let ramp = |c: &Command| matches!(c, Command::Ramp { colors, .. } if colors.len() == 2);
    assert!(drawn(&ui).iter().any(ramp));
}

#[test]
fn a_double_press_resets_and_two_presses_apart_do_not() {
    let value = Signal::new(0.0);
    let view = Slider::new("Scale", value.clone(), (0.0, 100.0))
        .reset(25.0)
        .view(style());
    let mut ui = ui(view, 120.0, 20.0);
    let mut press = |time: f64, x: f32| {
        ui.tick(time);
        down(&mut ui, x, 10.0);
        // A hand is never still.
        to(&mut ui, x + 1.0, 10.0);
        up(&mut ui, x + 1.0, 10.0);
        value.get()
    };
    assert_eq!(press(1.0, 60.0), 51.0);
    assert_eq!(press(1.2, 60.0), 25.0);
    assert_eq!(press(1.4, 60.0), 51.0, "the third is a new press");
    assert_eq!(press(3.0, 60.0), 51.0, "too late");
    assert_eq!(press(3.2, 90.0), 81.0, "somewhere else");
}

#[test]
fn a_slider_says_while_it_is_held_and_can_leave_the_keyboard_alone() {
    let held = Signal::new(false);
    let value = Signal::new(7.0);
    let view = Slider::new("Scale", value.clone(), (0.0, 100.0))
        .held(held.clone())
        .keyboard_on_press(false)
        .view(style());
    let mut ui = ui(view, 120.0, 20.0);
    down(&mut ui, 60.0, 10.0);
    assert!(held.get());
    assert_eq!(ui.focus(), None);
    up(&mut ui, 60.0, 10.0);
    assert!(!held.get());
    assert_eq!(value.get(), 50.0);
    down(&mut ui, 80.0, 10.0);
    to(&mut ui, 90.0, 10.0);
    assert_eq!(value.get(), 80.0);
    ui.event(&Event::PointerCancel);
    assert!(!held.get(), "taken away");
    assert_eq!(value.get(), 50.0, "as before that press");
    to(&mut ui, 20.0, 10.0);
    assert_eq!(value.get(), 50.0);
    assert!(key(&mut ui, Key::Tab));
    assert!(ui.focus().is_some(), "Tab still reaches it");
}

#[test]
fn a_knob_grows_while_it_is_held_and_then_rests() {
    let mut ui = ui(
        slider("x", Signal::new(0.0), (0.0, 1.0), 0.0, style()),
        120.0,
        20.0,
    );
    let knob = |ui: &Ui| {
        drawn(ui).iter().rev().find_map(|c| match c {
            Command::Circle { radius, .. } => Some(*radius),
            _ => None,
        })
    };
    let wait = |ui: &mut Ui, from: f64| {
        for frame in 0..30 {
            ui.tick(from + f64::from(frame) / 60.0);
            ui.update();
        }
        knob(ui)
    };
    assert_eq!(wait(&mut ui, 0.0), Some(10.0));
    down(&mut ui, 60.0, 10.0);
    assert_eq!(wait(&mut ui, 1.0), Some(12.0));
    up(&mut ui, 60.0, 10.0);
    assert_eq!(wait(&mut ui, 2.0), Some(11.0), "still under the pointer");
    ui.set_focus(None);
    ui.event(&Event::PointerLeave);
    assert_eq!(wait(&mut ui, 3.0), Some(10.0));
    assert!(!ui.wants_frame(), "nothing left to move");
}

fn left_of(ui: &Ui, label: &str) -> Option<f32> {
    ui.semantics()
        .into_iter()
        .find(|n| n.semantics.label.as_deref() == Some(label))
        .map(|n| n.bounds.min.x)
}

#[test]
fn a_divider_is_dragged_and_stops_at_the_least_sizes() {
    let size = Signal::new(100.0);
    let style = SplitStyle {
        vertical: false,
        thickness: 10.0,
        line: Color::default(),
        least: (50.0, 60.0),
    };
    let view = split("Panes", size.clone(), style, empty(), text("second"));
    let mut ui = ui(view, 300.0, 100.0);
    assert_eq!(left_of(&ui, "second"), Some(110.0));
    to(&mut ui, 105.0, 50.0);
    ui.update();
    assert_eq!(ui.cursor(), Cursor::ResizeHorizontal);
    down(&mut ui, 105.0, 50.0);
    // Several moves before a frame is drawn must not add up.
    to(&mut ui, 125.0, 50.0);
    to(&mut ui, 135.0, 50.0);
    ui.update();
    assert_eq!(size.get(), 130.0);
    assert_eq!(left_of(&ui, "second"), Some(140.0));
    to(&mut ui, 900.0, 50.0);
    ui.update();
    assert_eq!(size.get(), 230.0, "the second pane keeps its least");
    to(&mut ui, -900.0, 50.0);
    ui.update();
    assert_eq!(size.get(), 50.0);
    up(&mut ui, -900.0, 50.0);
}

#[test]
fn a_small_window_shows_less_and_keeps_the_size() {
    let size = Signal::new(200.0);
    let style = SplitStyle {
        vertical: true,
        thickness: 8.0,
        line: Color::default(),
        least: (40.0, 40.0),
    };
    let view = split("Panes", size.clone(), style, empty(), empty());
    let mut ui = ui(view, 100.0, 20.0);
    assert_eq!(size.get(), 200.0);
    ui.resize(Size::new(100.0, 400.0));
    ui.update();
    assert_eq!(size.get(), 200.0);
}

#[test]
fn a_picture_is_one_command_that_changes_only_with_its_bitmap() {
    let bitmap = |width, height, bytes| {
        Rc::new(Bitmap {
            width,
            height,
            pixels: vec![0; bytes],
        })
    };
    assert!(bitmap(2, 2, 16).is_whole());
    for (w, h, n) in [(2, 2, 15), (0, 2, 0), (u32::MAX, u32::MAX, 4)] {
        assert!(!bitmap(w, h, n).is_whole(), "{w}x{h} with {n}");
    }
    let shown = Signal::new(Shown(bitmap(2, 2, 16)));
    let read = shown.clone();
    let mut ui = ui(image("Frame", move || read.get().0, 8.0), 40.0, 30.0);
    shown.set(Shown(bitmap(2, 2, 16)));
    assert!(!ui.update().is_empty(), "another picture is painted");
    let node = ui
        .semantics()
        .into_iter()
        .find(|n| n.semantics.role == Role::Image);
    assert_eq!(
        node.and_then(|n| n.semantics.label).as_deref(),
        Some("Frame")
    );
}

#[derive(Clone)]
struct Shown(Rc<Bitmap>);

impl PartialEq for Shown {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// So a signal can hold one, and setting the same one again draws nothing.
#[test]
fn two_bitmaps_are_the_same_only_when_they_are_one() {
    let make = || {
        Rc::new(Bitmap {
            width: 1,
            height: 1,
            pixels: vec![0; 4],
        })
    };
    let (one, other) = (make(), make());
    assert!(one == Rc::clone(&one) && one != other);
}
