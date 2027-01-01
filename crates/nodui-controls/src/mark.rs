//! Check boxes and the marks of one choice among several, with their words beside them.

use super::button::inset;
use super::button::{room, words};
use super::look::Edge;
use super::{Shelf, color, family};
use core::cell::RefCell;
use egui::{Color32, Response, Ui, Widget, WidgetText, vec2};
use nodui_kit_core::geometry::{Constraints, Point, Rect, Size};
use nodui_kit_core::reactive::Signal;
use nodui_kit_core::scene::{Color, Command, Family, Painter, Stroke, TextStyle as Face};
use nodui_kit_core::tree::{LayoutCx, Widget as Element};
use nodui_kit_core::view::{self, Align, PressState, View};
use nodui_kit_egui::Host;
use std::rc::Rc;

/// A check box over a value.
pub struct Check<'a> {
    on: &'a mut bool,
    words: WidgetText,
    name: Option<&'a str>,
}

impl<'a> Check<'a> {
    pub fn new(on: &'a mut bool, words: impl Into<WidgetText>) -> Self {
        Self {
            on,
            words: words.into(),
            name: None,
        }
    }

    /// What a screen reader calls one whose words are elsewhere.
    pub fn named(mut self, name: &'a str) -> Self {
        self.name = Some(name);
        self
    }
}

/// The mark of one choice among several: it only says whether it is the one.
pub struct Radio {
    on: bool,
    words: WidgetText,
}

impl Radio {
    pub fn new(on: bool, words: impl Into<WidgetText>) -> Self {
        Self {
            on,
            words: words.into(),
        }
    }
}

/// What a mark is built from; another one makes another component.
#[derive(Clone, Copy, PartialEq)]
struct Setup {
    round: bool,
    font: f32,
    family: Family,
    /// The width of the mark, of what is in it and of the room after it.
    widths: [f32; 3],
    /// Words with no room end in an ellipsis, as the place they go in asks.
    cut: bool,
}

/// The colours are those at rest, with the pointer on it and pressed.
#[derive(Clone, PartialEq)]
struct Look {
    name: Rc<str>,
    words: Rc<str>,
    ink: [Color; 3],
    fill: [Color; 3],
    edge: Edge,
    radius: f32,
    /// How thick the tick is.
    tick: [f32; 3],
}

struct Kept {
    setup: Setup,
    host: Host,
    look: Signal<Look>,
    on: Signal<bool>,
    chosen: Signal<usize>,
}

/// The box or the circle.
struct Sign {
    setup: Setup,
    look: Signal<Look>,
    press: PressState,
    on: Box<dyn Fn() -> bool>,
}

impl Element for Sign {
    fn layout(&mut self, _: &mut LayoutCx<'_>, _: Constraints) -> Size {
        Size::new(self.setup.widths[0], self.setup.widths[0])
    }

    fn paint(&self, painter: &mut Painter, size: Size) {
        let (ink, fill, edge, radius) = self.look.with(|l| {
            let edge = l.edge.of(&self.press);
            (self.press.of(l.ink), self.press.of(l.fill), edge, l.radius)
        });
        let [_, inner, _] = self.setup.widths;
        let radius = if self.setup.round {
            size.width / 2.0
        } else {
            radius
        };
        let whole = Rect::from_size(Point::ZERO, size);
        painter.push(Command::Rect {
            rect: whole,
            radius,
            fill,
            stroke: edge,
        });
        if !(self.on)() {
            return;
        }
        let (middle, half) = (Point::new(size.width / 2.0, size.height / 2.0), inner / 2.0);
        if self.setup.round {
            let r = inner / 3.0;
            painter.fill(
                Rect::new(middle.x - r, middle.y - r, middle.x + r, middle.y + r),
                r,
                ink,
            );
        } else {
            let at = |x: f32, y: f32| Point::new(middle.x + x * half, middle.y + y * half);
            painter.line(
                [at(-1.0, 0.0), at(0.0, 1.0), at(1.0, -1.0)],
                Stroke {
                    width: self.press.of(self.look.with(|l| l.tick)),
                    color: ink,
                },
            );
        }
    }
}

/// The one of three colours that goes with how it is.
pub(super) trait Pressed {
    fn of<T: Copy>(&self, looks: [T; 3]) -> T;
}

impl Pressed for PressState {
    fn of<T: Copy>(&self, [rest, over, down]: [T; 3]) -> T {
        if self.marked.get() || self.pressed.get() {
            down
        } else if self.hovered.get() {
            over
        } else {
            rest
        }
    }
}

fn build(setup: Setup, look: &Signal<Look>, on: &Signal<bool>, chosen: &Signal<usize>) -> View {
    let inside = {
        let look = look.clone();
        move |press: PressState, on: Box<dyn Fn() -> bool>| {
            let (words, ink, pressed) = (look.clone(), look.clone(), press.clone());
            let sign = View::new(
                Sign {
                    setup,
                    look,
                    press,
                    on,
                },
                Vec::new(),
            );
            let face = Face::new(setup.font).family(setup.family);
            let face = if setup.cut { face.one_line() } else { face };
            let words = view::styled_text(
                move || words.with(|l| Rc::clone(&l.words)),
                face,
                move || pressed.of(ink.with(|l| l.ink)),
            );
            view::row_with(setup.widths[2], Align::Center, [sign, words.flex(1.0)])
        }
    };
    let name = look.clone();
    let name = move || name.with(|l| Rc::clone(&l.name));
    view::leave_keyboard(if setup.round {
        view::radio(name, 1, chosen.clone(), |press, on| {
            inside(press, Box::new(move || on.get()))
        })
    } else {
        view::toggle(name, on.clone(), |press, on| {
            inside(press, Box::new(move || on.get()))
        })
    })
}

thread_local! {
    static MARKS: RefCell<Shelf<Kept>> = RefCell::default();
}

/// Shows a mark; the answer says as well whether it was pressed.
fn show(
    ui: &mut Ui,
    on: bool,
    text: WidgetText,
    name: Option<&str>,
    round: bool,
) -> (Response, bool) {
    let (words, font, ink) = words(ui, text);
    let (style, spacing) = (ui.visuals(), ui.spacing());
    let widths = [
        spacing.icon_width,
        spacing.icon_width_inner,
        spacing.icon_spacing,
    ];
    let before = widths[0] + if words.is_empty() { 0.0 } else { widths[2] };
    // the words go on in another line where the place is narrow
    let room = room(ui);
    let cut = ui.wrap_mode() == egui::TextWrapMode::Truncate;
    let across = (room - before).max(1.0);
    let size = ui
        .painter()
        .layout(
            words.to_string(),
            font.clone(),
            Color32::PLACEHOLDER,
            if cut { f32::INFINITY } else { across },
        )
        .size();
    let size = vec2(size.x.min(across), size.y);
    let size = vec2(
        (before + size.x).ceil(),
        size.y.max(spacing.interact_size.y),
    );
    let states = [
        &style.widgets.inactive,
        &style.widgets.hovered,
        &style.widgets.active,
    ];
    // a step above the fields, for it is small
    let grounds = [
        &style.widgets.hovered,
        &style.widgets.active,
        &style.widgets.active,
    ];
    let look = Look {
        name: name.map_or_else(|| Rc::clone(&words), Rc::from),
        words,
        ink: states.map(|s| {
            color(
                ink.or(style.override_text_color)
                    .unwrap_or_else(|| s.text_color()),
            )
        }),
        fill: grounds.map(|s| color(s.weak_bg_fill)),
        edge: Edge::new(style, true),
        tick: states.map(|s| s.fg_stroke.width),
        radius: f32::from(style.widgets.inactive.corner_radius.nw).min((0.3 * widths[0]).round()),
    };
    let setup = Setup {
        round,
        font: font.size,
        family: family(&font.family),
        widths,
        cut,
    };
    let id = ui.next_auto_id();
    MARKS.with_borrow_mut(|all| {
        let kept = all.get(
            ui.ctx(),
            id,
            |k| k.setup == setup,
            || {
                let (look, on, chosen) =
                    (Signal::new(look.clone()), Signal::new(on), Signal::new(0));
                let host = Host::new(build(setup, &look, &on, &chosen));
                Kept {
                    setup,
                    host,
                    look,
                    on,
                    chosen,
                }
            },
        );
        kept.look.set(look);
        kept.on.set(on);
        kept.chosen.set(usize::from(on));
        let mut response = kept.host.show_as(ui, id, size);
        let now = if round {
            kept.chosen.get() == 1
        } else {
            kept.on.get()
        };
        if now != on {
            response
                .flags
                .insert(egui::response::Flags::FAKE_PRIMARY_CLICKED);
        }
        (response, now != on)
    })
}

impl Widget for Check<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let (mut response, pressed) =
            inset(ui, |ui| show(ui, *self.on, self.words, self.name, false));
        if pressed {
            *self.on = !*self.on;
            response.mark_changed();
        }
        response
    }
}

impl Widget for Radio {
    fn ui(self, ui: &mut Ui) -> Response {
        inset(ui, |ui| show(ui, self.on, self.words, None, true)).0
    }
}

#[cfg(test)]
mod tests {
    use super::super::Controls as _;
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT as _, Queryable as _};

    #[test]
    fn a_check_box_and_the_marks_of_a_choice_answer_to_a_press_and_say_how_they_are() {
        let mut h = Harness::new_ui_state(
            |ui, (on, which): &mut (bool, u8)| {
                ui.check(on, "Loop");
                ui.mark_value(which, 1, "One");
                ui.mark_value(which, 2, "Two");
            },
            (false, 1),
        );
        h.get_by_label("Loop").click();
        h.run();
        assert!(h.state().0);
        h.get_by_label("Two").click();
        h.run();
        let (two, one) = (
            h.get_by_label("Two").accesskit_node().toggled(),
            h.get_by_label("One").accesskit_node().toggled(),
        );
        assert_eq!(
            (h.state().1, two, one),
            (2, Some(true.into()), Some(false.into()))
        );
        // the one that is already chosen stays chosen
        h.get_by_label("Two").click();
        h.run();
        assert_eq!(h.state().1, 2);
    }

    #[test]
    fn long_words_go_on_in_another_line_where_there_is_no_room() {
        let words = "Draft decoding at a reduced playback resolution, faster and with less detail";
        let mut on = false;
        let mut h = Harness::builder()
            .with_size(egui::vec2(180.0, 200.0))
            .build_ui(|ui| {
                ui.check(&mut on, words);
            });
        h.run();
        let r = h.get_by_label(words).rect();
        assert!(r.width() <= 180.0 && r.height() > 30.0, "{r:?}");
    }

    #[test]
    fn long_words_are_cut_where_the_place_asks_for_one_line() {
        let words = "Import as Image Sequence, one picture a frame, in the order of their names";
        let mut on = false;
        let mut h = Harness::builder()
            .with_size(egui::vec2(180.0, 200.0))
            .build_ui(|ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                ui.check(&mut on, words);
            });
        h.run();
        let r = h.get_by_label(words).rect();
        assert!(r.width() <= 180.0 && r.height() < 30.0, "{r:?}");
    }
}
