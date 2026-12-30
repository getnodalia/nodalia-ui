use std::rc::Rc;

use nodui_kit_core::access::Role;
use nodui_kit_core::event::{Button, Cursor, Event, Key, Modifiers, Pointer};
use nodui_kit_core::geometry::Size;
use nodui_kit_core::reactive::Signal;
use nodui_kit_core::scene::{Bitmap, Color, FixedMeasurer};
use nodui_kit_core::tree::Ui;
use nodui_kit_core::view::{SliderStyle, SplitStyle, View, empty, image, slider, split, text};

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
        track: Color::default(),
        fill: Color::default(),
        knob: Color::default(),
        focus: Color::default(),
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
