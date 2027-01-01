//! A colour: the small field that shows it, and what it is chosen with: a surface with the saturation and
//! the brightness of a hue, a capsule with the hues, and its number.

use super::{Capsule, Field, Shelf, Shown, Spot, color};
use crate::Look;
use core::cell::RefCell;
use egui::epaint::CornerRadius;
use egui::{
    Color32, Id, Popup, PopupCloseBehavior, Rect, Response, Sense, StrokeKind, TextStyle, Ui, Vec2,
    vec2,
};
use nodui_kit_core::geometry::Point;
use nodui_kit_core::reactive::Signal;
use nodui_kit_core::scene::Bitmap;
use nodui_kit_core::view::{self, FrameStyle, Pad, PadStyle};
use nodui_kit_egui::Host;
use std::rc::Rc;

/// The size of the field in a row.
const SWATCH: Vec2 = vec2(40.0, 22.0);
const SWATCH_RADIUS: u8 = 7;

/// The surface, in points, and the picture of it, which is made wider without showing its dots: the colours
/// between two of them are those of a straight line.
const PAD: Vec2 = vec2(228.0, 140.0);
const PICTURE: (u32, u32) = (57, 35);
const PAD_RADIUS: f32 = 10.0;
const KNOB: f32 = 8.0;
const OVER: f32 = KNOB + 1.0;

/// The height of the capsules under it, and how many colours they are drawn with.
const STRIP: f32 = 18.0;
const STOPS: u16 = 36;
/// Between one part and the next.
const GAP: f32 = 10.0;

/// A colour as it is chosen: its hue, its saturation and its brightness, from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Tone {
    hue: f32,
    saturation: f32,
    brightness: f32,
}

impl Tone {
    fn rgb(self) -> [u8; 3] {
        let (turn, full) = (self.hue.rem_euclid(1.0) * 6.0, self.brightness);
        // how much of it each channel has at its hue
        let [r, g, b] = [
            (turn - 3.0).abs() - 1.0,
            2.0 - (turn - 2.0).abs(),
            2.0 - (turn - 4.0).abs(),
        ]
        .map(|c| c.clamp(0.0, 1.0));
        [r, g, b].map(|c| (full * (1.0 - self.saturation * (1.0 - c)) * 255.0).round() as u8)
    }

    /// The one of `rgb`. A grey has no hue and black no saturation: those stay as they were.
    fn of(rgb: [u8; 3], before: Self) -> Self {
        let [r, g, b] = rgb.map(|c| f32::from(c) / 255.0);
        let (full, least) = (r.max(g).max(b), r.min(g).min(b));
        let spread = full - least;
        if full <= 0.0 {
            return Self {
                brightness: 0.0,
                ..before
            };
        }
        if spread <= 0.0 {
            return Self {
                hue: before.hue,
                saturation: 0.0,
                brightness: full,
            };
        }
        let turn = if full == r {
            (g - b) / spread
        } else if full == g {
            2.0 + (b - r) / spread
        } else {
            4.0 + (r - g) / spread
        };
        Self {
            hue: (turn / 6.0).rem_euclid(1.0),
            saturation: spread / full,
            brightness: full,
        }
    }
}

/// The surface of a hue: its greys at the left, the brightest at the top.
fn picture(hue: f32) -> Bitmap {
    let (width, height) = PICTURE;
    let share = |at: u32, of: u32| at as f32 / (of - 1) as f32;
    let dot = |x: u32, y: u32| {
        Tone {
            hue,
            saturation: share(x, width),
            brightness: 1.0 - share(y, height),
        }
        .rgb()
    };
    let pixels = (0..height)
        .flat_map(|y| (0..width).map(move |x| dot(x, y)))
        .flat_map(|[r, g, b]| [r, g, b, 255])
        .collect();
    Bitmap {
        width,
        height,
        pixels,
    }
}

struct Kept {
    host: Host,
    tone: Tone,
    /// Where the knob is, and the surface under it with the hue it is of.
    at: Signal<Point>,
    ground: Signal<Rc<Bitmap>>,
    hue: f32,
    held: Signal<bool>,
    look: Signal<PadStyle>,
    name: String,
}

thread_local! {
    static PADS: RefCell<Shelf<Kept>> = RefCell::default();
}

impl Kept {
    fn new(name: String) -> Self {
        let tone = Tone {
            hue: 0.0,
            saturation: 0.0,
            brightness: 0.0,
        };
        let (at, held, look) = (
            Signal::new(Point::ZERO),
            Signal::new(false),
            Signal::new(PadStyle::default()),
        );
        let ground = Signal::new(Rc::new(picture(tone.hue)));
        let (shown, style) = (ground.clone(), look.clone());
        let image = view::image("", move || shown.get(), PAD_RADIUS);
        let pad = Pad::new(&name, at.clone())
            .held(held.clone())
            .view(move || style.get(), image);
        // room around it for the knob at an edge, which the host would cut
        let round = view::frame(Point::new(OVER, OVER), FrameStyle::default(), pad);
        Self {
            host: Host::new(round),
            tone,
            at,
            ground,
            hue: tone.hue,
            held,
            look,
            name,
        }
    }

    fn show(&mut self, ui: &mut Ui, id: Id, rect: Rect, look: &Look) -> Change {
        if self.tone.hue != self.hue {
            self.hue = self.tone.hue;
            self.ground.set(Rc::new(picture(self.hue)));
        }
        let [r, g, b] = self.tone.rgb();
        self.look.set(PadStyle {
            knob: KNOB,
            fill: color(Color32::from_rgb(r, g, b)),
            ring: color(Color32::WHITE),
            shade: color(Color32::from_black_alpha(70)),
            radius: PAD_RADIUS,
            focus: color(look.accent),
        });
        let (before, was_held) = (
            Point::new(self.tone.saturation, 1.0 - self.tone.brightness),
            self.held.get(),
        );
        self.at.set(before);
        let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(rect.expand(OVER)));
        self.host
            .show_as(&mut inside, id, rect.size() + Vec2::splat(2.0 * OVER));
        let after = self.at.get();
        if after == before {
            return Change::None;
        }
        (self.tone.saturation, self.tone.brightness) = (after.x, 1.0 - after.y);
        if was_held {
            Change::Goes
        } else {
            Change::Begins
        }
    }
}

/// What the person did to a colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    None,
    /// The first of a drag, or one on its own: an undo step starts here.
    Begins,
    /// One more of the same drag.
    Goes,
}

impl Change {
    fn of(shown: &Shown) -> Self {
        match shown.change {
            None => Self::None,
            Some(change) if change.begins => Self::Begins,
            Some(_) => Self::Goes,
        }
    }

    fn or(self, other: Self) -> Self {
        if self == Self::None { other } else { self }
    }
}

/// The colours of a capsule whose knob does not reach its ends: `of` says the one at each share of its way.
fn stops(width: f32, of: impl Fn(f32) -> Color32) -> Vec<Color32> {
    let (edge, way) = (STRIP / 2.0, width - STRIP);
    (0..=STOPS)
        .map(|i| of(((f32::from(i) / f32::from(STOPS) * width - edge) / way).clamp(0.0, 1.0)))
        .collect()
}

fn strip(ui: &mut Ui) -> Rect {
    ui.add_space(GAP - ui.spacing().item_spacing.y);
    ui.allocate_exact_size(vec2(PAD.x, STRIP), Sense::hover()).0
}

/// The surface and the capsule of the hues, and that of the opacity with `opacity`. `chosen` changes with them.
pub fn editor(ui: &mut Ui, id: Id, chosen: &mut Color32, opacity: bool) -> (Rect, Change) {
    let look = Look::of(ui.ctx());
    let [r, g, b, alpha] = chosen.to_srgba_unmultiplied();
    let name = format!("{}, {}", look.words.saturation, look.words.brightness);
    let (rect, _) = ui.allocate_exact_size(PAD, Sense::hover());
    let hues = strip(ui);
    let (tone, mut change) = PADS.with_borrow_mut(|all| {
        let kept = all.get(ui.ctx(), id, |k| k.name == name, || Kept::new(name.clone()));
        if kept.tone.rgb() != [r, g, b] {
            kept.tone = Tone::of([r, g, b], kept.tone);
        }
        let change = kept.show(ui, id.with("tone"), rect, &look);
        let ramp = stops(hues.width(), |hue| {
            let [r, g, b] = Tone {
                hue,
                saturation: 1.0,
                brightness: 1.0,
            }
            .rgb();
            Color32::from_rgb(r, g, b)
        });
        let degrees = f64::from(kept.tone.hue * 360.0);
        let shown = Capsule::new(look.words.hue, degrees, (0.0, 360.0))
            .ramp(&ramp)
            .show(ui, id.with("hue"), hues, look);
        if let Some(turned) = shown.change {
            kept.tone.hue = turned.value as f32 / 360.0;
        }
        (kept.tone, change.or(Change::of(&shown)))
    });
    // a grey that turns is the same grey: nothing to tell
    let [r2, g2, b2] = tone.rgb();
    if [r2, g2, b2] == [r, g, b] {
        change = Change::None;
    }
    let mut alpha2 = alpha;
    if opacity {
        let (solid, clear) = (
            Color32::from_rgb(r2, g2, b2),
            ui.visuals().window_fill.lerp_to_gamma(look.text, 0.12),
        );
        let ramp = stops(PAD.x, |share| clear.lerp_to_gamma(solid, share));
        let place = strip(ui);
        let shown = Capsule::new(look.words.opacity, f64::from(alpha), (0.0, 255.0))
            .ramp(&ramp)
            .show(ui, id.with("opacity"), place, look);
        if let Some(moved) = shown.change {
            alpha2 = moved.value.round().clamp(0.0, 255.0) as u8;
            if alpha2 != alpha {
                change = change.or(Change::of(&shown));
            }
        }
    }
    if change != Change::None {
        *chosen = Color32::from_rgba_unmultiplied(r2, g2, b2, alpha2);
    }
    (rect.union(hues), change)
}

/// The number of a colour, `#rrggbb`, to be written. What is written stays while it is not yet one.
fn number(ui: &mut Ui, id: Id, chosen: &mut Color32) -> bool {
    let [r, g, b, alpha] = chosen.to_srgba_unmultiplied();
    let mut text = ui
        .data(|d| d.get_temp::<String>(id))
        .unwrap_or_else(|| format!("#{r:02x}{g:02x}{b:02x}"));
    let field = Field::line(&mut text)
        .id(id.with("field"))
        .desired_width(ui.available_width())
        .margin(egui::Margin::symmetric(8, 4))
        .font(TextStyle::Monospace)
        .char_limit(7);
    let response = crate::named(ui.add(field), Look::of(ui.ctx()).words.code);
    if !response.has_focus() {
        ui.data_mut(|d| d.remove::<String>(id));
        return false;
    }
    let written = code(&text);
    ui.data_mut(|d| d.insert_temp(id, text));
    match written {
        Some([r2, g2, b2]) if response.changed() && [r2, g2, b2] != [r, g, b] => {
            *chosen = Color32::from_rgba_unmultiplied(r2, g2, b2, alpha);
            true
        }
        _ => false,
    }
}

/// The colour of six digits, with its `#` or without it.
fn code(text: &str) -> Option<[u8; 3]> {
    let digits = text.trim().trim_start_matches('#');
    let all = u32::from_str_radix(digits, 16)
        .ok()
        .filter(|_| digits.len() == 6 && !digits.starts_with('+'))?;
    let [_, r, g, b] = all.to_be_bytes();
    Some([r, g, b])
}

/// A field that shows a colour and opens what it is chosen with.
pub struct Swatch<'a> {
    salt: Id,
    name: &'a str,
    opacity: bool,
}

/// What a [`Swatch`] reports: its field, which says if the colour changed, and how.
pub struct Picked {
    pub response: Response,
    pub change: Change,
}

impl<'a> Swatch<'a> {
    /// `name` is what a screen reader calls it, and its id is its own in the place it goes in.
    pub fn new(salt: impl core::hash::Hash + core::fmt::Debug, name: &'a str) -> Self {
        Self {
            salt: Id::unique(salt),
            name,
            opacity: false,
        }
    }

    /// Its opacity is chosen too.
    pub fn opacity(mut self, opacity: bool) -> Self {
        self.opacity = opacity;
        self
    }

    /// Shows one without opacity. The response says if it changed.
    pub fn show_rgb(self, ui: &mut Ui, rgb: &mut [u8; 3]) -> Response {
        let mut chosen = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
        let response = self.show(ui, &mut chosen).response;
        if response.changed() {
            *rgb = [chosen.r(), chosen.g(), chosen.b()];
        }
        response
    }

    pub fn show(self, ui: &mut Ui, chosen: &mut Color32) -> Picked {
        let id = ui.make_persistent_id(self.salt);
        let (rect, _) = ui.allocate_exact_size(SWATCH, Sense::hover());
        // out of view it has its place too, which is where the panel scrolls to
        let mut response = if ui.is_rect_visible(rect) {
            Spot::new(rect, id, self.name).quiet().show(ui)
        } else {
            ui.interact(rect, id, Sense::click())
        };
        paint(
            ui,
            rect,
            *chosen,
            response.hovered() || response.has_focus(),
        );
        if ui.ctx().has_accesskit_node(id) {
            let [r, g, b, _] = chosen.to_srgba_unmultiplied();
            ui.ctx().accesskit_node_builder(id, |node| {
                node.set_role(egui::accesskit::Role::ColorWell);
                node.set_label(self.name);
                node.set_value(format!("#{r:02x}{g:02x}{b:02x}"));
            });
        }
        let menu = Popup::menu(&response)
            .id(id.with("popup"))
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside);
        let inside = menu
            .frame(egui::Frame::popup(ui.style()).inner_margin(GAP))
            .show(|ui| {
                ui.set_width(PAD.x);
                let (_, change) = editor(ui, id.with("editor"), chosen, self.opacity);
                ui.add_space(GAP - ui.spacing().item_spacing.y);
                if number(ui, id.with("number"), chosen) {
                    Change::Begins
                } else {
                    change
                }
            });
        let change = inside.map_or(Change::None, |i| i.inner);
        if change != Change::None {
            response.mark_changed();
        }
        Picked { response, change }
    }
}

/// The colour in its field, whose right half shows how much of it is see-through.
fn paint(ui: &Ui, rect: Rect, chosen: Color32, lit: bool) {
    let (painter, [r, g, b, alpha]) = (ui.painter(), chosen.to_srgba_unmultiplied());
    let round = CornerRadius::same(SWATCH_RADIUS);
    painter.rect_filled(rect, round, Color32::from_rgb(r, g, b));
    if alpha < 255 {
        let (half, ends) = (
            rect.with_min_x(rect.center().x),
            CornerRadius {
                nw: 0,
                sw: 0,
                ..round
            },
        );
        painter.rect_filled(half, ends, ui.visuals().panel_fill);
        painter.rect_filled(half, ends, chosen);
    }
    // an edge, or a colour like that of the panel would not be seen
    let ink = ui
        .visuals()
        .text_color()
        .gamma_multiply(if lit { 0.5 } else { 0.2 });
    painter.rect_stroke(rect, round, (1.0, ink), StrokeKind::Inside);
}

#[cfg(test)]
mod tests {
    use super::{Change, PAD, Swatch, Tone, code, editor};
    use egui::{Color32, Id, Rect, vec2};
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT as _, Queryable as _};

    const START: Tone = Tone {
        hue: 0.6,
        saturation: 0.3,
        brightness: 0.2,
    };

    #[test]
    fn every_colour_comes_back_as_it_was() {
        for r in (0..=255u8).step_by(5) {
            for g in (0..=255u8).step_by(15) {
                for b in (0..=255u8).step_by(17) {
                    assert_eq!(Tone::of([r, g, b], START).rgb(), [r, g, b]);
                }
            }
        }
    }

    #[test]
    fn a_grey_keeps_the_hue_and_black_the_saturation_too() {
        assert_eq!(Tone::of([80, 80, 80], START).hue, START.hue);
        let black = Tone::of([0, 0, 0], START);
        assert_eq!(
            (black.hue, black.saturation, black.brightness),
            (START.hue, START.saturation, 0.0)
        );
    }

    #[test]
    fn a_code_has_six_digits() {
        for (text, is) in [
            ("#1a2B3c", Some([0x1a, 0x2b, 0x3c])),
            (" ff0000 ", Some([255, 0, 0])),
            ("#fff", None),
            ("+12345", None),
            ("#12345g", None),
        ] {
            assert_eq!(code(text), is, "{text}");
        }
    }

    #[derive(Default)]
    struct State {
        color: Color32,
        opacity: bool,
        changes: Vec<Change>,
    }

    fn swatch(color: Color32, opacity: bool) -> Harness<'static, State> {
        let state = State {
            color,
            opacity,
            changes: Vec::new(),
        };
        let builder = Harness::builder()
            .with_size(vec2(400.0, 400.0))
            .with_step_dt(1.0 / 60.0)
            .with_max_steps(30);
        let mut h = builder.build_ui_state(
            |ui, s: &mut State| {
                let picked = Swatch::new("fill", "Fill color")
                    .opacity(s.opacity)
                    .show(ui, &mut s.color);
                assert_eq!(picked.response.changed(), picked.change != Change::None);
                if picked.change != Change::None {
                    s.changes.push(picked.change);
                }
            },
            state,
        );
        h.get_by_label("Fill color").click();
        h.run();
        h
    }

    #[test]
    fn a_drag_over_the_surface_is_one_change_that_goes_on() {
        let mut h = swatch(Color32::RED, false);
        assert_eq!(
            h.get_by_label("Fill color")
                .accesskit_node()
                .value()
                .as_deref(),
            Some("#ff0000")
        );
        let pad = h.get_by_label("Saturation, Brightness").rect();
        assert_eq!(pad.size(), PAD);
        h.drag_at(pad.center());
        h.run();
        assert_eq!(h.state().color, Color32::from_rgb(128, 64, 64));
        h.hover_at(pad.left_top());
        h.run();
        h.drop_at(pad.left_top());
        h.run();
        assert_eq!(h.state().color, Color32::WHITE);
        assert_eq!(h.state().changes, [Change::Begins, Change::Goes]);
    }

    #[test]
    fn the_hue_turns_and_is_not_lost_in_a_grey() {
        let mut h = swatch(Color32::from_rgb(0, 0, 200), false);
        let pad = h.get_by_label("Saturation, Brightness").rect();
        let hues = h.get_by_label("Hue").rect();
        for at in [pad.left_center(), pad.right_top() + vec2(-0.5, 0.5)] {
            h.drag_at(at);
            h.run();
            h.drop_at(at);
            h.run();
        }
        let [r, g, b, _] = h.state().color.to_array();
        assert!(
            r < 4 && g < 4 && b > 250,
            "blue again, and not red: {r} {g} {b}"
        );
        h.drag_at(hues.center());
        h.run();
        h.drop_at(hues.center());
        h.run();
        let [r, g, b, _] = h.state().color.to_array();
        assert!(r < 4 && g > 250 && b > 250, "{r} {g} {b}");
    }

    #[test]
    fn its_number_can_be_written_and_half_of_one_changes_nothing() {
        let mut h = swatch(Color32::RED, false);
        h.get_by_label("Hex color").focus();
        h.run();
        for (text, color) in [
            ("#12", Color32::RED),
            ("#12abcd", Color32::from_rgb(0x12, 0xab, 0xcd)),
        ] {
            h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
            h.event(egui::Event::Text(text.into()));
            h.run();
            assert_eq!(h.state().color, color, "{text}");
        }
    }

    #[test]
    fn only_one_with_opacity_offers_it() {
        assert!(
            swatch(Color32::RED, false)
                .query_by_label("Opacity")
                .is_none()
        );
        let mut h = swatch(Color32::RED, true);
        let at = h.get_by_label("Opacity").rect().center();
        h.drag_at(at);
        h.run();
        h.drop_at(at);
        h.run();
        let [r, g, b, alpha] = h.state().color.to_srgba_unmultiplied();
        assert_eq!((g, b, alpha), (0, 0, 128));
        assert!(r >= 253, "{r}");
    }

    #[test]
    fn it_opens_whole_in_the_corner_of_a_window() {
        let mut h = Harness::builder()
            .with_size(vec2(300.0, 300.0))
            .build_ui(|ui| {
                ui.add_space(250.0);
                ui.horizontal(|ui| {
                    ui.add_space(230.0);
                    Swatch::new("corner", "Corner").show(ui, &mut Color32::from_rgb(1, 2, 3));
                });
            });
        h.get_by_label("Corner").click();
        h.run();
        let whole = h
            .get_by_label("Saturation, Brightness")
            .rect()
            .union(h.get_by_label("Hex color").rect());
        assert!(
            Rect::from_min_size(egui::Pos2::ZERO, vec2(300.0, 300.0)).contains_rect(whole),
            "{whole}"
        );
    }

    #[test]
    fn it_has_its_place_also_where_it_is_not_in_view() {
        let mut h = Harness::builder()
            .with_size(vec2(300.0, 100.0))
            .build_ui(|ui| {
                ui.add_space(500.0);
                let rect = Swatch::new("far", "Far")
                    .show(ui, &mut Color32::from_rgb(1, 2, 3))
                    .response
                    .rect;
                assert!(rect.min.y >= 500.0 && rect.is_finite(), "{rect}");
            });
        h.run();
    }

    #[test]
    fn two_editors_keep_their_own_hue() {
        let mut h = Harness::builder()
            .with_size(vec2(300.0, 500.0))
            .build_ui_state(
                |ui, colors: &mut [Color32; 2]| {
                    for (i, color) in colors.iter_mut().enumerate() {
                        editor(ui, Id::unique(("own", i)), color, false);
                    }
                },
                [Color32::BLACK, Color32::GREEN],
            );
        h.run();
        assert_eq!(
            *h.state(),
            [Color32::BLACK, Color32::GREEN],
            "showing them changes nothing"
        );
    }
}
