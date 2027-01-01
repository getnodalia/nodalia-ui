//! Buttons, as text: those of a row, a dialog or a menu, and those that show as chosen.
//!
//! They look as the style of the `Ui` they are in says, so the same one fits a panel and a menu, and
//! they answer with the response of any other control.

use super::look::{Edge, tick};
use super::mark::{Check, Pressed as _, Radio};
use super::{Shelf, color, family};
use core::cell::RefCell;
use egui::containers::menu::is_in_menu;
use egui::{
    Color32, FontSelection, InnerResponse, Response, TextStyle, Ui, Vec2, Widget, WidgetText, vec2,
};
use nodui_kit_core::geometry::Point;
use nodui_kit_core::reactive::Signal;
use nodui_kit_core::scene::{Color, Family, TextStyle as Face};
use nodui_kit_core::view::{self, Align, FrameStyle, PressState, View};
use nodui_kit_egui::Host;
use std::rc::Rc;

/// The room between the name and what is written at the other end.
const BETWEEN: f32 = 16.0;
/// The room beside the words of a button in a menu.
const INSET: f32 = 7.0;

/// A button with a name. It is a widget as egui's own: `ui.add(Button::new("Name"))`.
pub struct Button {
    name: WidgetText,
    beside: Option<WidgetText>,
    chosen: Option<bool>,
    /// Whether it has a ground at rest, and whether it has one at all.
    ground: (bool, bool),
    fill: Option<Color32>,
    radius: Option<f32>,
    min: Vec2,
    small: bool,
    /// Room at the end for a sign, which goes over it.
    sign: f32,
    before: Vec<(Vec2, Drawing)>,
    /// Whether what it stands for is on, if it can be.
    ticked: Option<bool>,
}

/// Draws something in a place.
type Drawing = Box<dyn FnOnce(&egui::Painter, egui::Rect)>;

/// The column of the ticks of a menu.
const TICK: Vec2 = Vec2::splat(14.0);

impl Button {
    pub fn new(name: impl Into<WidgetText>) -> Self {
        Self {
            name: name.into(),
            beside: None,
            chosen: None,
            ground: (true, true),
            fill: None,
            radius: None,
            min: Vec2::ZERO,
            small: false,
            sign: 0.0,
            before: Vec::new(),
            ticked: None,
        }
    }

    /// One of several to choose from: it has a ground only while it is chosen or the pointer is on it.
    pub fn choice(chosen: bool, name: impl Into<WidgetText>) -> Self {
        Self {
            ground: (chosen, true),
            ..Self::new(name).selected(chosen)
        }
    }

    /// One of the pages of a dialog, the shown one inverted like the screens of the header.
    pub fn tab(look: impl Into<crate::Look>, shown: bool, name: impl Into<String>) -> Self {
        let (look, name) = (look.into(), egui::RichText::new(name));
        let tab = if shown {
            Self::choice(true, name.color(look.panel)).fill(look.text)
        } else {
            Self::choice(false, name)
        };
        tab.corner_radius(14.0).min_size(vec2(0.0, 28.0))
    }

    pub fn selected(mut self, chosen: bool) -> Self {
        self.chosen = Some(chosen);
        self
    }

    pub fn frame(mut self, on: bool) -> Self {
        self.ground.1 = on;
        self
    }

    pub fn fill(mut self, fill: Color32) -> Self {
        self.fill = Some(fill);
        self
    }

    pub fn corner_radius(mut self, radius: f32) -> Self {
        self.radius = Some(radius);
        self
    }

    pub fn min_size(mut self, min: Vec2) -> Self {
        self.min = min;
        self
    }

    /// As tall as its text, to be among text.
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }

    /// One of a menu with a column for ticks: it has its room, and a tick there while it is on.
    pub fn ticked(mut self, on: Option<bool>) -> Self {
        self.ticked = on;
        self.before(TICK, move |painter, place| {
            if on == Some(true) {
                let ink = painter.ctx().global_style().visuals.text_color();
                tick(painter, place.center(), ink);
            }
        })
    }

    /// Has something before its name: a place of this size, where `draw` draws.
    pub fn before(
        mut self,
        size: Vec2,
        draw: impl FnOnce(&egui::Painter, egui::Rect) + 'static,
    ) -> Self {
        self.before.push((size, Box::new(draw)));
        self
    }

    pub(super) fn sign_room(mut self, width: f32) -> Self {
        self.sign = width;
        self
    }

    /// Says its keys at the other end, fainter.
    pub fn shortcut_text(mut self, keys: impl Into<WidgetText>) -> Self {
        self.beside = Some(keys.into());
        self
    }
}

/// What a button is built from; another one makes another component.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Setup {
    pub size: f32,
    pub family: Family,
    pub pad: f32,
    /// There is less room than the name needs: it ends in dots.
    pub cut: bool,
    pub middle: bool,
    pub toggles: bool,
    /// Room at the start and at the end for what goes over the button.
    pub start: f32,
    pub end: f32,
}

/// At rest, with the pointer on it and pressed.
#[derive(Clone, PartialEq)]
pub(super) struct Look {
    pub name: Rc<str>,
    pub beside: Rc<str>,
    pub ink: [Color; 3],
    pub faint: Color,
    pub fill: [Color; 3],
    pub edge: Edge,
    pub radius: f32,
}

struct Kept {
    setup: Setup,
    host: Host,
    look: Signal<Look>,
    chosen: Signal<bool>,
    pressed: Signal<bool>,
}

impl Kept {
    fn new(setup: Setup, look: Look) -> Self {
        let (look, chosen, pressed) = (Signal::new(look), Signal::new(false), Signal::new(false));
        let host = Host::new(build(setup, &look, &chosen, &pressed));
        Self {
            setup,
            host,
            look,
            chosen,
            pressed,
        }
    }
}

fn build(setup: Setup, look: &Signal<Look>, chosen: &Signal<bool>, pressed: &Signal<bool>) -> View {
    let inside = {
        let look = look.clone();
        move |press: PressState| {
            let (name, ink, style) = (look.clone(), look.clone(), look.clone());
            let (beside, faint) = (look.clone(), look);
            let (on_ink, on_fill) = (press.clone(), press);
            let face = Face::new(setup.size).family(setup.family).one_line();
            let name = view::styled_text(
                move || name.with(|l| Rc::clone(&l.name)),
                face,
                move || on_ink.of(ink.with(|l| l.ink)),
            );
            let beside = view::styled_text(
                move || beside.with(|l| Rc::clone(&l.beside)),
                face,
                move || faint.with(|l| l.faint),
            );
            let room = || view::empty().flex(1.0);
            let start = || view::sized(Some(setup.start), None, view::empty());
            let parts = match (setup.cut, setup.middle) {
                (true, _) => vec![
                    start(),
                    name.flex(1.0),
                    view::sized(Some(setup.end), None, view::empty()),
                ],
                (false, true) => vec![room(), name, room()],
                (false, false) => vec![
                    start(),
                    name,
                    room(),
                    beside,
                    view::sized(Some(setup.end), None, view::empty()),
                ],
            };
            let style = move || {
                let (fill, edge, radius) = style.with(|l| (l.fill, l.edge, l.radius));
                FrameStyle {
                    fill: on_fill.of(fill),
                    stroke: edge.of(&on_fill),
                    radius,
                }
            };
            view::frame(
                Point::new(setup.pad, 0.0),
                style,
                view::row_with(0.0, Align::Center, parts),
            )
        }
    };
    let name = look.clone();
    let name = move || name.with(|l| Rc::clone(&l.name));
    let pressed = pressed.clone();
    let press = move || pressed.set(true);
    // The arrow keys and the space bar go on being those of the timeline after a click.
    view::leave_keyboard(if setup.toggles {
        view::toggle_button(name, chosen.clone(), press, inside)
    } else {
        view::button(name, press, inside)
    })
}

thread_local! {
    static BUTTONS: RefCell<Shelf<Kept>> = RefCell::default();
}

/// The words of a text with their font and colour, which are those of its first part.
pub(super) fn words(ui: &Ui, text: WidgetText) -> (Rc<str>, egui::FontId, Option<Color32>) {
    let job = text.into_layout_job(
        ui.style(),
        FontSelection::Style(TextStyle::Button),
        egui::Align::Center,
    );
    let format = job
        .sections
        .first()
        .map(|s| (s.format.font_id.clone(), s.format.color));
    let (font, ink) =
        format.unwrap_or_else(|| (TextStyle::Button.resolve(ui.style()), Color32::PLACEHOLDER));
    (
        Rc::from(job.text.as_str()),
        font,
        (ink != Color32::PLACEHOLDER).then_some(ink),
    )
}

/// Shows the button of `id`, which has the place its `Ui` has next.
pub(super) fn show(
    ui: &mut Ui,
    id: egui::Id,
    size: Vec2,
    setup: Setup,
    look: Look,
    chosen: bool,
) -> Response {
    BUTTONS.with_borrow_mut(|all| {
        let kept = all.get(
            ui.ctx(),
            id,
            |k| k.setup == setup,
            || Kept::new(setup, look.clone()),
        );
        kept.look.set(look);
        kept.chosen.set(chosen);
        kept.pressed.set(false);
        let mut response = kept.host.show_as(ui, id, size);
        // A slow press, or one that moved a little, is a click here and may not be for egui.
        if kept.pressed.get() {
            response
                .flags
                .insert(egui::response::Flags::FAKE_PRIMARY_CLICKED);
        }
        response
    })
}

/// How wide something that is not cut may be in the place it goes in, which may go on without an end.
pub(super) fn room(ui: &Ui) -> f32 {
    match ui.wrap_mode() {
        egui::TextWrapMode::Extend => f32::INFINITY,
        // what does not fit goes on in another line
        _ if ui.layout().is_horizontal() && ui.layout().main_wrap() => ui.max_rect().width(),
        _ => ui.available_width(),
    }
}

/// The room on both sides of the words, which the style leaves almost out in a menu.
pub(super) fn padding(ui: &Ui) -> Vec2 {
    let pad = ui.spacing().button_padding;
    if is_in_menu(ui) && pad.x < INSET / 2.0 {
        vec2(INSET, pad.y)
    } else {
        pad
    }
}

/// What is no button in a menu, with its start under the words of the buttons.
pub(super) fn inset<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    if !is_in_menu(ui) {
        return add(ui);
    }
    let place = ui.horizontal(|ui| {
        ui.add_space(INSET);
        add(ui)
    });
    place.inner
}

impl Widget for Button {
    fn ui(self, ui: &mut Ui) -> Response {
        let (name, font, ink) = words(ui, self.name);
        let beside = self
            .beside
            .map(|text| words(ui, text).0)
            .unwrap_or_default();
        let wide = |text: &str| {
            ui.painter()
                .layout_no_wrap(text.to_owned(), font.clone(), Color32::PLACEHOLDER)
                .size()
        };
        let (text, spacing) = (wide(&name), ui.spacing());
        let pad = if self.ground.1 {
            padding(ui)
        } else {
            Vec2::ZERO
        };
        let least = if self.small {
            self.min
        } else {
            self.min.max(vec2(0.0, spacing.interact_size.y))
        };
        let pad = if self.small { vec2(pad.x, 0.0) } else { pad };
        let sign = if self.sign > 0.0 {
            BETWEEN + self.sign
        } else {
            0.0
        };
        let end = sign
            + if beside.is_empty() {
                0.0
            } else {
                BETWEEN + wide(&beside).x
            };
        let gap = spacing.icon_spacing;
        let (start, high) = self
            .before
            .iter()
            .fold((0.0, 0.0_f32), |(wide, high), (size, _)| {
                (wide + size.x + gap, high.max(size.y))
            });
        let full = (vec2(start + text.x + end, text.y.max(high)) + 2.0 * pad).max(least);
        let room = room(ui);
        let size = vec2(full.x.min(room), full.y);
        let middle = beside.is_empty()
            && start + sign == 0.0
            && (ui.layout().horizontal_placement() != egui::Align::Min || self.min.x > 0.0);

        let style = ui.visuals();
        let chosen = self.chosen == Some(true);
        let states = [
            &style.widgets.inactive,
            &style.widgets.hovered,
            &style.widgets.active,
        ];
        let fill = states.map(|s| {
            self.fill.unwrap_or(if chosen {
                style.selection.bg_fill
            } else {
                s.weak_bg_fill
            })
        });
        let [rest, over, down] = fill;
        let shown = match self.ground {
            (_, false) => [Color32::TRANSPARENT; 3],
            (false, true) => [Color32::TRANSPARENT, over, down],
            _ => [rest, over, down],
        };
        let of = |s: &egui::style::WidgetVisuals| {
            style.override_text_color.unwrap_or_else(|| {
                if chosen {
                    style.selection.stroke.color
                } else {
                    s.text_color()
                }
            })
        };
        let look = Look {
            name: Rc::clone(&name),
            beside,
            ink: states.map(|s| color(ink.unwrap_or_else(|| of(s)))),
            faint: color(style.weak_text_color()),
            fill: shown.map(color),
            edge: Edge::new(style, self.ground.0 || chosen),
            radius: self
                .radius
                .unwrap_or_else(|| f32::from(style.widgets.inactive.corner_radius.nw)),
        };
        let cut = size.x < full.x - 0.5;
        let setup = Setup {
            size: font.size,
            family: family(&font.family),
            pad: pad.x,
            cut,
            middle,
            toggles: self.chosen.is_some(),
            start,
            end: sign,
        };

        let id = ui.next_auto_id();
        let mut response = show(ui, id, size, setup, look, chosen);
        let mut from = response.rect.left_center() + vec2(pad.x, 0.0);
        for (size, draw) in self.before {
            let middle = from + vec2(size.x / 2.0, 0.0);
            draw(ui.painter(), egui::Rect::from_center_size(middle, size));
            from.x += size.x + gap;
        }
        if let Some(on) = self.ticked
            && ui.ctx().has_accesskit_node(response.id)
        {
            ui.ctx()
                .accesskit_node_builder(response.id, |node| node.set_toggled(on.into()));
        }
        if cut {
            response = response.on_hover_text(&*name);
        }
        response
    }
}

/// The controls of the app as methods of the place they go in.
pub trait Controls {
    /// A [`Button`], where the `Ui` has the next one.
    fn press(&mut self, name: impl Into<WidgetText>) -> Response;
    fn small_press(&mut self, name: impl Into<WidgetText>) -> Response;
    /// A [`Button::choice`].
    fn choice(&mut self, chosen: bool, name: impl Into<WidgetText>) -> Response;
    /// A [`Button::choice`] that makes `now` its `value`.
    fn choose<T: PartialEq>(
        &mut self,
        now: &mut T,
        value: T,
        name: impl Into<WidgetText>,
    ) -> Response;
    /// A [`Button`] that opens a menu with `contents`, beside the one it is in if it is in one.
    fn menu<R>(
        &mut self,
        name: impl Into<WidgetText>,
        contents: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<Option<R>>;
    /// The same, opened by a button that is not only a name.
    fn menu_of<R>(
        &mut self,
        button: Button,
        contents: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<Option<R>>;
    /// Words that are no button, in a menu.
    fn note(&mut self, words: impl Into<WidgetText>) -> Response;
    /// A [`Check`].
    fn check(&mut self, on: &mut bool, words: impl Into<WidgetText>) -> Response;
    /// A [`Radio`].
    fn mark(&mut self, on: bool, words: impl Into<WidgetText>) -> Response;
    /// A [`Radio`] that makes `now` be `value`.
    fn mark_value<T: PartialEq>(
        &mut self,
        now: &mut T,
        value: T,
        words: impl Into<WidgetText>,
    ) -> Response;
}

impl Controls for Ui {
    fn note(&mut self, words: impl Into<WidgetText>) -> Response {
        inset(self, |ui| ui.label(words))
    }

    fn menu<R>(
        &mut self,
        name: impl Into<WidgetText>,
        contents: impl FnOnce(&mut Self) -> R,
    ) -> InnerResponse<Option<R>> {
        super::menu::show(self, Button::new(name), contents)
    }

    fn menu_of<R>(
        &mut self,
        button: Button,
        contents: impl FnOnce(&mut Self) -> R,
    ) -> InnerResponse<Option<R>> {
        super::menu::show(self, button, contents)
    }

    fn check(&mut self, on: &mut bool, words: impl Into<WidgetText>) -> Response {
        self.add(Check::new(on, words))
    }

    fn mark(&mut self, on: bool, words: impl Into<WidgetText>) -> Response {
        self.add(Radio::new(on, words))
    }

    fn mark_value<T: PartialEq>(
        &mut self,
        now: &mut T,
        value: T,
        words: impl Into<WidgetText>,
    ) -> Response {
        let mut response = self.mark(*now == value, words);
        if response.clicked() && *now != value {
            *now = value;
            response.mark_changed();
        }
        response
    }

    fn press(&mut self, name: impl Into<WidgetText>) -> Response {
        self.add(Button::new(name))
    }

    fn small_press(&mut self, name: impl Into<WidgetText>) -> Response {
        self.add(Button::new(name).small())
    }

    fn choice(&mut self, chosen: bool, name: impl Into<WidgetText>) -> Response {
        self.add(Button::choice(chosen, name))
    }

    fn choose<T: PartialEq>(
        &mut self,
        now: &mut T,
        value: T,
        name: impl Into<WidgetText>,
    ) -> Response {
        let mut response = self.choice(*now == value, name);
        if response.clicked() && *now != value {
            *now = value;
            response.mark_changed();
        }
        response
    }
}

#[cfg(test)]
mod tests {
    use super::Button;
    use core::cell::Cell;
    use egui::{Rect, vec2};
    use egui_kittest::{
        Harness,
        kittest::{NodeT as _, Queryable as _},
    };
    use std::rc::Rc;

    #[test]
    fn a_tick_is_told_and_keeps_its_column_when_there_is_none() {
        let mut wide = [0.0; 3];
        let mut h = Harness::new_ui(|ui| {
            for (wide, on) in wide.iter_mut().zip([None, Some(false), Some(true)]) {
                let r = ui.add(Button::new("Snap").ticked(on));
                *wide = r.rect.width();
            }
        });
        h.run();
        let told: Vec<_> = h
            .get_all_by_role(egui::Role::Button)
            .map(|b| b.accesskit_node().toggled())
            .collect();
        assert_eq!(told, [None, Some(false.into()), Some(true.into())]);
        drop(h);
        let [first, ..] = wide;
        assert_eq!(wide, [first; 3]);
    }

    #[test]
    fn what_goes_before_a_name_has_its_own_room() {
        let places = Rc::new(Cell::new((Rect::NOTHING, Rect::NOTHING, 0.0)));
        let told = Rc::clone(&places);
        Harness::new_ui(move |ui| {
            let sign = Rc::new(Cell::new(Rect::NOTHING));
            let seen = Rc::clone(&sign);
            let size = vec2(12.0, 12.0);
            let with = ui.add(Button::new("Red").before(size, move |_, at| seen.set(at)));
            let without = ui.add(Button::new("Red"));
            let more = with.rect.width() - without.rect.width();
            told.set((with.rect, sign.get(), more));
        })
        .run();
        let (button, sign, more) = places.get();
        assert!(button.contains_rect(sign));
        assert_eq!(sign.size(), vec2(12.0, 12.0));
        assert!(more > 12.0, "{more} more for a sign 12 wide");
    }
}
