use core::cell::RefCell;
use std::rc::Rc;

use nodui_kit_core::event::{Button, Event, Key, Modifiers, Pointer, PointerKind};
use nodui_kit_core::geometry::{Point, Size};
use nodui_kit_core::reactive::Signal;
use nodui_kit_core::scene::FixedMeasurer;
use nodui_kit_core::tree::Ui;
use nodui_kit_core::view::{ItemAction, ItemState, empty, item, sized};

struct Shown {
    ui: Ui,
    did: Rc<RefCell<Vec<ItemAction>>>,
    state: ItemState,
    chosen: Signal<bool>,
}

fn shown() -> Shown {
    let did = Rc::new(RefCell::new(Vec::new()));
    let chosen = Signal::new(false);
    let mut state = None;
    let log = Rc::clone(&did);
    let view = item(
        "Clip",
        chosen.clone(),
        move |action| log.borrow_mut().push(action),
        |s| {
            state = Some(s);
            sized(Some(100.0), Some(50.0), empty())
        },
    );
    let mut ui = Ui::new(view, Size::new(100.0, 50.0), Rc::new(FixedMeasurer));
    ui.update();
    let state = state.expect("drawn");
    Shown {
        ui,
        did,
        state,
        chosen,
    }
}

impl Shown {
    fn down(&mut self, x: f32, button: Button) {
        let pointer = Pointer::mouse(x, 10.0);
        self.ui.event(&Event::PointerDown { pointer, button });
    }

    fn up(&mut self, x: f32, button: Button) {
        let pointer = Pointer::mouse(x, 10.0);
        self.ui.event(&Event::PointerUp { pointer, button });
    }

    fn go(&mut self, x: f32) {
        self.ui.event(&Event::PointerMove(Pointer::mouse(x, 10.0)));
    }

    fn click(&mut self, x: f32) {
        self.down(x, Button::Primary);
        self.up(x, Button::Primary);
    }

    fn did(&self) -> Vec<ItemAction> {
        self.did.take()
    }
}

fn click(x: f32, times: u32) -> ItemAction {
    ItemAction::Click {
        at: Point::new(x, 10.0),
        modifiers: Modifiers::NONE,
        times,
    }
}

#[test]
fn clicks_close_in_time_and_place_are_counted() {
    let mut s = shown();
    s.ui.tick(1.0);
    s.click(20.0);
    s.ui.tick(1.2);
    s.click(21.0);
    assert_eq!(s.did(), [click(20.0, 1), click(21.0, 2)]);
    s.ui.tick(1.3);
    s.click(60.0);
    s.ui.tick(2.5);
    s.click(60.0);
    assert_eq!(s.did(), [click(60.0, 1), click(60.0, 1)]);
}

#[test]
fn what_is_carried_away_is_not_clicked() {
    let mut s = shown();
    s.down(20.0, Button::Primary);
    s.go(23.0);
    assert!(s.state.press.pressed.get() && s.did().is_empty());
    s.go(40.0);
    s.go(300.0);
    s.go(30.0);
    s.up(30.0, Button::Primary);
    let from = Point::new(20.0, 10.0);
    let modifiers = Modifiers::NONE;
    assert_eq!(s.did(), [ItemAction::Drag { from, modifiers }]);
    // Nor is a press that is released outside, or that the host takes away.
    s.down(98.0, Button::Primary);
    s.up(102.0, Button::Primary);
    s.down(20.0, Button::Primary);
    s.ui.event(&Event::PointerCancel);
    s.up(20.0, Button::Primary);
    assert_eq!(s.did(), []);
}

#[test]
fn a_finger_does_not_carry_it_away() {
    let mut s = shown();
    let finger = |x| Pointer {
        kind: PointerKind::Touch,
        ..Pointer::mouse(x, 10.0)
    };
    s.ui.event(&Event::PointerDown {
        pointer: finger(20.0),
        button: Button::Primary,
    });
    s.ui.event(&Event::PointerMove(finger(60.0)));
    assert_eq!(s.did(), []);
}

#[test]
fn the_secondary_button_and_the_keyboard_work_it() {
    let mut s = shown();
    s.down(20.0, Button::Secondary);
    s.go(60.0);
    s.up(60.0, Button::Secondary);
    let at = Point::new(60.0, 10.0);
    let modifiers = Modifiers::NONE;
    assert_eq!(s.did(), [ItemAction::Menu { at, modifiers }]);
    for key in [Key::Tab, Key::Space, Key::Enter] {
        s.ui.event(&Event::Key { key, modifiers });
    }
    let by_key = |times| ItemAction::Click {
        at: Point::ZERO,
        modifiers,
        times,
    };
    assert_eq!(s.did(), [by_key(1), by_key(2)]);
}

#[test]
fn it_says_where_the_pointer_is_and_whether_it_is_chosen() {
    let mut s = shown();
    s.go(30.0);
    assert_eq!(s.state.pointer.get(), Some(Point::new(30.0, 10.0)));
    s.ui.event(&Event::PointerLeave);
    assert!(s.state.pointer.get().is_none() && !s.state.press.hovered.get());
    let checked = |ui: &Ui| ui.semantics().first().and_then(|n| n.semantics.checked);
    assert_eq!(checked(&s.ui), Some(false));
    s.chosen.set(true);
    s.ui.update();
    assert_eq!(checked(&s.ui), Some(true));
}

#[test]
fn it_tells_when_the_keyboard_did_not_come_with_the_pointer() {
    let mut s = shown();
    s.click(20.0);
    let press = s.state.press.clone();
    assert_eq!((press.focused.get(), press.marked.get()), (true, false));
    s.ui.set_focus(None);
    s.ui.event(&Event::Key {
        key: Key::Tab,
        modifiers: Modifiers::default(),
    });
    assert!(press.marked.get(), "coming by keyboard shows it");
    s.down(20.0, Button::Primary);
    assert!(!press.marked.get(), "the pointer is used on it");
}
