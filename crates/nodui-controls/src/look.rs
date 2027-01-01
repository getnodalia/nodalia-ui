//! How the controls look where the style of egui does not say it.

use crate::mark::Pressed as _;
use core::cell::RefCell;
use egui::{Color32, Id, Painter, Rect, Ui};
use nodui_kit_core::scene::{Color, Family, Stroke};
use nodui_kit_core::view::{self, PressState, Scroll, ScrollBarStyle, View};

/// What the style of egui has no word for.
///
/// An app that has its own colours tells them once with [`Look::set`]; the others get them from the
/// style.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    /// What is filled, on or chosen.
    pub accent: Color32,
    pub text: Color32,
    /// Words that say less than the others.
    pub faint: Color32,
    /// Under a dialog.
    pub panel: Color32,
    /// Under what has the pointer on it, and under what is pressed or on.
    pub hover: Color32,
    pub pressed: Color32,
    /// The corner of a button.
    pub radius: f32,
    /// The font of a title, its size left out.
    pub title: &'static str,
    /// Draws the disc that closes a dialog and says if it was pressed; its own cross without it.
    pub close: Option<fn(&mut Ui, Rect, Id) -> bool>,
    pub words: Words,
}

/// What the controls say, in the language of the app.
#[derive(Clone, Copy, Debug)]
pub struct Words {
    pub close: &'static str,
    pub hue: &'static str,
    pub saturation: &'static str,
    pub brightness: &'static str,
    pub opacity: &'static str,
    pub code: &'static str,
}

impl Default for Words {
    fn default() -> Self {
        Self {
            close: "Close",
            hue: "Hue",
            saturation: "Saturation",
            brightness: "Brightness",
            opacity: "Opacity",
            code: "Hex color",
        }
    }
}

impl Look {
    /// The one that a style gives.
    pub fn from_style(style: &egui::Style) -> Self {
        let visuals = &style.visuals;
        Self {
            accent: visuals.selection.bg_fill,
            text: visuals.text_color(),
            faint: visuals.weak_text_color(),
            panel: visuals.window_fill,
            hover: visuals.widgets.hovered.weak_bg_fill,
            pressed: visuals.widgets.active.weak_bg_fill,
            radius: f32::from(visuals.widgets.inactive.corner_radius.nw),
            title: "",
            close: None,
            words: Words::default(),
        }
    }

    /// The one of `ctx` from now on.
    pub fn set(self, ctx: &egui::Context) {
        ctx.data_mut(|d| d.insert_temp(Self::key(), self));
    }

    /// The one that was set, or else what the style gives.
    pub fn of(ctx: &egui::Context) -> Self {
        ctx.data(|d| d.get_temp(Self::key()))
            .unwrap_or_else(|| Self::from_style(&ctx.global_style()))
    }

    fn key() -> Id {
        Id::unique("nodui-look")
    }

    /// The font of a title.
    pub(crate) fn title_font(&self, ctx: &egui::Context, size: f32) -> egui::FontId {
        let family = egui::FontFamily::Name(self.title.into());
        let known =
            !self.title.is_empty() && ctx.fonts(|f| f.definitions().families.contains_key(&family));
        egui::FontId::new(
            size,
            if known {
                family
            } else {
                egui::FontFamily::Proportional
            },
        )
    }
}

/// The line around a control at rest, with the pointer on it, pressed and with the keyboard.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Edge([Stroke; 4]);

impl Edge {
    /// The ones of `style`. With none at rest (`ground` tells if it has a ground then) there is one
    /// only with the keyboard.
    pub fn new(style: &egui::Visuals, ground: bool) -> Self {
        let w = &style.widgets;
        let of = |s: egui::Stroke| Stroke {
            width: s.width,
            color: color(s.color),
        };
        let lined = w.inactive.bg_stroke.width > 0.0;
        let only = |on: bool, s: egui::Stroke| if on { of(s) } else { Stroke::default() };
        Self([
            only(lined && ground, w.inactive.bg_stroke),
            only(lined, w.hovered.bg_stroke),
            only(lined, w.active.bg_stroke),
            of(w.active.bg_stroke),
        ])
    }

    pub fn of(self, press: &PressState) -> Stroke {
        let [rest, over, down, keys] = self.0;
        if press.marked.get() {
            keys
        } else {
            press.of([rest, over, down])
        }
    }
}

/// How much of a disabled component the core shows; its colours are made stronger by as much.
pub(crate) const FADED: f32 = 0.4;

/// A colour of egui's for the core.
pub fn color(c: Color32) -> Color {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    Color::rgba(r, g, b, a)
}

thread_local! {
    /// The names of the families of the app, each of them kept for good the first time it is met.
    static FAMILIES: RefCell<Vec<&'static str>> = RefCell::default();
}

/// A family of fonts of egui's for the core.
pub fn family(of: &egui::FontFamily) -> Family {
    match of {
        egui::FontFamily::Proportional => Family::Body,
        egui::FontFamily::Monospace => Family::Monospace,
        egui::FontFamily::Name(name) => FAMILIES.with_borrow_mut(|known| {
            if let Some(known) = known.iter().find(|k| **k == &**name) {
                return Family::Named(known);
            }
            let name: &'static str = Box::leak(Box::from(&**name));
            known.push(name);
            Family::Named(name)
        }),
    }
}

/// The scroll bar of a panel of the core, like that of an [`Area`](crate::Area): thin until the pointer is on it.
pub fn scroll_bar(scroll: Scroll, text: Color32) -> View {
    view::scroll_bar(scroll, scroll_bar_style(text))
}

/// How wide a scroll bar is with the pointer on it.
pub(crate) const BAR: f32 = 8.0;

pub fn scroll_bar_style(text: Color32) -> ScrollBarStyle {
    let ink = |much| color(text.gamma_multiply(much));
    ScrollBarStyle {
        width: BAR,
        resting: 3.0,
        margin: 0.0,
        track: color(Color32::TRANSPARENT),
        thumb: ink(0.18),
        near: ink(0.32),
        active: ink(0.62),
        radius: 4.0,
        shortest: 36.0,
        time: 0.12,
    }
}

/// Which way a [`chevron`] points.
#[derive(Clone, Copy)]
pub(crate) enum Way {
    Down,
    Right,
}

/// The sign of what opens.
pub(crate) fn chevron(painter: &Painter, middle: egui::Pos2, side: f32, way: Way, ink: Color32) {
    let (long, short) = (side * 0.34, side * 0.17);
    let at = |along: f32, out: f32| match way {
        Way::Down => middle + egui::vec2(along, out),
        Way::Right => middle + egui::vec2(out, along),
    };
    painter.line(
        vec![at(-long, -short), at(0.0, short), at(long, -short)],
        egui::Stroke::new(1.5, ink),
    );
}

/// The sign of what is on, in a menu.
pub(crate) fn tick(painter: &Painter, middle: egui::Pos2, ink: Color32) {
    let at = |x: f32, y: f32| middle + egui::vec2(x, y);
    painter.line(
        vec![at(-4.0, 0.5), at(-1.0, 3.5), at(4.5, -3.0)],
        egui::Stroke::new(1.6, ink),
    );
}

#[cfg(test)]
mod tests {
    use super::{Edge, Family, Look, PressState, Words, family};
    use egui::{Color32, FontFamily};

    #[test]
    fn it_follows_the_style_until_the_app_sets_its_own() {
        let ctx = egui::Context::default();
        assert_eq!(
            Look::of(&ctx).accent,
            ctx.global_style().visuals.selection.bg_fill
        );
        let words = Words {
            close: "Cerrar",
            ..Words::default()
        };
        Look {
            accent: Color32::GOLD,
            words,
            ..Look::of(&ctx)
        }
        .set(&ctx);
        let look = Look::of(&ctx);
        assert_eq!(
            (look.accent, look.words.close, look.words.hue),
            (Color32::GOLD, "Cerrar", "Hue")
        );
    }

    #[test]
    fn a_control_has_a_line_where_the_style_gives_it_one_and_always_with_the_keyboard() {
        let press = |pressed, marked| {
            let of = nodui_kit_core::reactive::Signal::new;
            PressState {
                hovered: of(false),
                pressed: of(pressed),
                focused: of(marked),
                marked: of(marked),
            }
        };
        let mut style = egui::Visuals::dark();
        style.widgets.inactive.bg_stroke = egui::Stroke::NONE;
        style.widgets.active.bg_stroke = egui::Stroke::new(2.0, Color32::GOLD);
        let widths = |style: &egui::Visuals, ground: bool| {
            let edge = Edge::new(style, ground);
            [(false, false), (true, false), (false, true)].map(|(p, m)| edge.of(&press(p, m)).width)
        };
        assert_eq!(widths(&style, true), [0.0, 0.0, 2.0]);
        style.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, Color32::GRAY);
        assert_eq!(widths(&style, true), [1.0, 2.0, 2.0]);
        assert_eq!(widths(&style, false), [0.0, 2.0, 2.0]);
    }

    #[test]
    fn a_family_of_the_app_goes_by_its_name() {
        let of = |name: &str| family(&FontFamily::Name(name.into()));
        assert_eq!(of("semibold"), Family::Named("semibold"));
        assert_eq!(of("semibold"), of("semibold"));
        assert_ne!(of("semibold"), of("medium"));
        assert_eq!(family(&FontFamily::Proportional), Family::Body);
    }
}
