//! One thing among others that is chosen, opened and carried somewhere else, such as a file or a clip.

use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::vec::Vec;

use super::{IntoProp, PressState, Prop, View};
use crate::access::{Role, Semantics};
use crate::event::{Button, Event, Key, Modifiers, PointerKind};
use crate::geometry::{Constraints, Point, Rect, Size};
use crate::reactive::Signal;
use crate::tree::{EventCx, LayoutCx, Widget};

/// Seconds between two clicks that count as one after the other.
const NEXT_CLICK: f64 = 0.4;
/// How far a press may move and still be a click.
const REACH: f32 = 5.0;

/// What the person did to an [`item`]. Points are in the item.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ItemAction {
    /// Pressed and released on it. `times` is 2 for the second click of a double one, which comes after the
    /// first, and so on. Space is a click, and Enter is the second of two.
    Click {
        at: Point,
        modifiers: Modifiers,
        times: u32,
    },
    /// The pointer went away with it, from here: the app carries it to where it is dropped. It comes once
    /// in a press, which then is not a click. A finger scrolls instead.
    Drag { from: Point, modifiers: Modifiers },
    /// Pressed and released with the secondary button.
    Menu { at: Point, modifiers: Modifiers },
}

/// The state of an [`item`], for whoever draws it.
#[derive(Clone)]
pub struct ItemState {
    pub press: PressState,
    /// Where the pointer is over it, for something that follows it.
    pub pointer: Signal<Option<Point>>,
}

struct Press {
    button: Button,
    from: Point,
    dragged: bool,
}

struct Item {
    label: Prop<Rc<str>>,
    chosen: Prop<bool>,
    state: ItemState,
    press: Option<Press>,
    /// When and where the last click was, and which it was.
    last: Option<(f64, Point, u32)>,
    on: Box<dyn Fn(ItemAction)>,
}

fn apart(a: Point, b: Point) -> bool {
    (a.x - b.x).abs().max((a.y - b.y).abs()) > REACH
}

impl Item {
    fn times(&mut self, cx: &EventCx, at: Point) -> u32 {
        let Some(now) = cx.now() else {
            return 1;
        };
        let times = match self.last {
            Some((then, there, times)) if now - then <= NEXT_CLICK && !apart(there, at) => {
                times.saturating_add(1)
            }
            _ => 1,
        };
        self.last = Some((now, at, times));
        times
    }

    fn end(&mut self) -> Option<Press> {
        self.state.press.pressed.set(false);
        self.press.take()
    }
}

impl Widget for Item {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        let size = cx.layout_child(0, constraints);
        cx.place_child(0, Point::ZERO);
        size
    }

    fn event(&mut self, cx: &mut EventCx, event: &Event) -> bool {
        match event {
            Event::PointerDown { button, pointer } if *button != Button::Middle => {
                self.press = Some(Press {
                    button: *button,
                    from: pointer.position,
                    dragged: false,
                });
                self.state.press.pressed.set(*button == Button::Primary);
                self.state.press.marked.set(false);
                cx.capture_press();
            }
            Event::PointerMove(pointer) => {
                let at = pointer.position;
                let over = Rect::from_size(Point::ZERO, cx.size()).contains(at);
                self.state.pointer.set(over.then_some(at));
                let Some(press) = &mut self.press else {
                    return false;
                };
                let carries = press.button == Button::Primary && pointer.kind != PointerKind::Touch;
                if carries && !press.dragged && apart(press.from, at) {
                    press.dragged = true;
                    let (from, modifiers) = (press.from, pointer.modifiers);
                    self.last = None;
                    self.state.press.pressed.set(false);
                    (self.on)(ItemAction::Drag { from, modifiers });
                }
            }
            Event::PointerUp { pointer, button } => {
                let Some(press) = self.end().filter(|p| p.button == *button) else {
                    return false;
                };
                let (at, modifiers) = (pointer.position, pointer.modifiers);
                if press.dragged || !Rect::from_size(Point::ZERO, cx.size()).contains(at) {
                    return true;
                }
                let action = if press.button == Button::Secondary {
                    ItemAction::Menu { at, modifiers }
                } else {
                    let times = self.times(cx, at);
                    ItemAction::Click {
                        at,
                        modifiers,
                        times,
                    }
                };
                (self.on)(action);
            }
            Event::PointerCancel => {
                self.end();
            }
            Event::PointerEnter => self.state.press.hovered.set(true),
            Event::PointerLeave => {
                self.state.press.hovered.set(false);
                self.state.pointer.set(None);
            }
            Event::Focus(focused) => {
                self.state.press.focused.set(*focused);
                // While the pointer holds it, the keyboard is here because of the pointer.
                self.state
                    .press
                    .marked
                    .set(*focused && self.press.is_none());
            }
            Event::Key {
                key: key @ (Key::Enter | Key::Space),
                modifiers,
            } => (self.on)(ItemAction::Click {
                at: Point::ZERO,
                modifiers: *modifiers,
                times: if *key == Key::Enter { 2 } else { 1 },
            }),
            _ => return false,
        }
        true
    }

    fn semantics(&self) -> Option<Semantics> {
        let mut semantics = Semantics::new(Role::ListItem).label(&*self.label.get());
        semantics.checked = Some(self.chosen.get());
        Some(semantics)
    }

    fn focusable(&self) -> bool {
        true
    }
}

/// Something that is chosen, opened, carried away and has a menu, drawn by `look` from its state.
///
/// It decides nothing: `on` gets what the person did, and `chosen` says whether it is one of those that are
/// chosen. `label` is its name for those who cannot see it.
pub fn item<M, N>(
    label: impl IntoProp<Rc<str>, M>,
    chosen: impl IntoProp<bool, N>,
    on: impl Fn(ItemAction) + 'static,
    look: impl FnOnce(ItemState) -> View,
) -> View {
    let state = ItemState {
        press: PressState {
            hovered: Signal::new(false),
            pressed: Signal::new(false),
            focused: Signal::new(false),
            marked: Signal::new(false),
        },
        pointer: Signal::new(None),
    };
    let child = look(state.clone());
    let widget = Item {
        label: label.into_prop(),
        chosen: chosen.into_prop(),
        state,
        press: None,
        last: None,
        on: Box::new(on),
    };
    View::new(widget, Vec::from([child]))
}
