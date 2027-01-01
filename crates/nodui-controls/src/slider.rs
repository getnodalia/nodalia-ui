//! Capsules to slide: in a row with their number, upright as a fader, round as a dial, or over colours.

use crate::look::{FADED, Look, color};
use crate::{Number, Shelf};
use core::cell::RefCell;
use egui::{Color32, Id, Rect};
use nodui_kit_core::reactive::Signal;
use nodui_kit_core::scene::Color;
use nodui_kit_core::view::{self, SliderStyle, View};
use nodui_kit_egui::Host;

/// What the person did to a control.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Change {
    pub value: f64,
    /// The first change of a drag, or one on its own: an undo step starts here.
    pub begins: bool,
}

/// What a control reports in a pass.
pub struct Shown {
    pub response: egui::Response,
    /// Escape during a drag changes it back.
    pub change: Option<Change>,
    /// Pressed and not released yet.
    pub held: bool,
    /// Released in this pass, wherever that left the value.
    pub released: bool,
}

/// How a [`Capsule`] is laid.
#[derive(Clone, Copy, PartialEq)]
enum Form {
    Across,
    Upright(Option<Scale>),
    Dial,
}

/// Where a value is along a capsule that does not spread them evenly, as the level of a mixer.
#[derive(Clone, Copy, Debug)]
pub struct Scale {
    /// Tells it from the others.
    pub name: &'static str,
    /// From a value to how far along it is, from 0 to 1, and back.
    pub along: fn(f32) -> f32,
    pub value: fn(f32) -> f32,
}

impl PartialEq for Scale {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
    }
}

/// What a capsule is made from; another one makes another component.
#[derive(Clone, PartialEq)]
struct Setup {
    form: Form,
    label: String,
    range: (f32, f32),
    from: Option<f32>,
    reset: Option<f32>,
    ramp: Vec<Color>,
    keyboard: bool,
}

/// A wide capsule slider: press or drag to set, double-click to reset, Escape to take a drag back.
pub struct Capsule {
    setup: Setup,
    value: f64,
    enabled: bool,
}

impl Capsule {
    /// `label` is what a screen reader calls it. A range on both sides of zero fills from zero.
    pub fn new(label: &str, value: f64, (lo, hi): (f64, f64)) -> Self {
        let setup = Setup {
            form: Form::Across,
            label: label.to_owned(),
            range: (lo as f32, hi as f32),
            from: (lo < 0.0 && hi > 0.0).then_some(0.0),
            reset: None,
            ramp: Vec::new(),
            keyboard: true,
        };
        Self {
            setup,
            value,
            enabled: true,
        }
    }

    /// An upright one, as high as its place. Only a drag moves it, so that no press makes what it sets jump.
    pub fn upright(label: &str, value: f64, range: (f64, f64)) -> Self {
        let mut upright = Self::new(label, value, range).filled_from_start();
        upright.setup.form = Form::Upright(None);
        upright
    }

    /// Spreads the values of an upright one by `scale`.
    pub fn scale(mut self, scale: Scale) -> Self {
        if let Form::Upright(own) = &mut self.setup.form {
            *own = Some(scale);
        }
        self
    }

    /// A round one, as wide as its place, that a drag to the right or up turns on.
    pub fn dial(label: &str, value: f64, range: (f64, f64)) -> Self {
        let mut dial = Self::new(label, value, range);
        dial.setup.form = Form::Dial;
        dial
    }

    /// Fills from the start whatever its range.
    pub fn filled_from_start(mut self) -> Self {
        self.setup.from = None;
        self
    }

    /// The value a double click goes back to.
    pub fn reset(mut self, value: Option<f64>) -> Self {
        self.setup.reset = value.map(|v| v as f32);
        self
    }

    /// Shows these colours from one side to the other in place of the bar.
    pub fn ramp(mut self, colors: &[Color32]) -> Self {
        self.setup.ramp = colors.iter().map(|c| color(*c)).collect();
        self
    }

    /// Out of the way of Tab, when a number beside it is where the keyboard sets the same value.
    pub fn for_the_pointer(mut self) -> Self {
        self.setup.keyboard = false;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn label(&self) -> &str {
        &self.setup.label
    }

    pub fn value(&self) -> f64 {
        self.value
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Shows it in `rect`. `id` is its own.
    pub fn show(self, ui: &mut egui::Ui, id: Id, rect: Rect, look: impl Into<Look>) -> Shown {
        let on = self.enabled && ui.is_enabled();
        let look = look.into();
        let look = match self.setup.form {
            Form::Across => style(&look, rect.height(), on),
            Form::Upright(_) => style(&look, rect.width(), on),
            Form::Dial => dial_style(&look, rect.width(), on),
        };
        CAPSULES.with_borrow_mut(|kept| {
            let capsule = kept.get(
                ui.ctx(),
                id,
                |k| k.setup == self.setup,
                || Kept::new(self.setup.clone(), look, on),
            );
            capsule.look.set(look);
            capsule.enabled.set(on);
            let before = self.value as f32;
            capsule.value.set(before);
            let was_held = capsule.held.get();
            let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(rect));
            let response = capsule.host.show_as(&mut inside, id, rect.size());
            let (value, held) = (capsule.value.get(), capsule.held.get());
            let (lo, hi) = self.setup.range;
            crate::carries(ui.ctx(), id, value.into(), (lo.into(), hi.into()));
            let change = (value != before).then(|| Change {
                value: f64::from(value),
                begins: !was_held,
            });
            Shown {
                response,
                change,
                held,
                released: was_held && !held,
            }
        })
    }
}

/// The height of a capsule in a dialog's row.
const TALL: f32 = 26.0;

/// A capsule with its value beside it, as a number that can be dragged or written.
pub struct Slider<'a> {
    label: &'a str,
    range: (f64, f64),
    numbers: (f64, f64),
    reset: Option<f64>,
    width: Option<f32>,
    decimals: usize,
    step: Option<f64>,
    suffix: &'a str,
    text: &'a str,
    logarithmic: bool,
}

impl<'a> Slider<'a> {
    pub fn new(label: &'a str, range: (f64, f64), decimals: usize) -> Self {
        Self {
            label,
            range,
            numbers: range,
            reset: None,
            width: None,
            decimals,
            step: None,
            suffix: "",
            text: "",
            logarithmic: false,
        }
    }

    /// What can be written, when that is more than the capsule covers.
    pub fn numbers(mut self, range: (f64, f64)) -> Self {
        self.numbers = range;
        self
    }

    pub fn reset(mut self, value: Option<f64>) -> Self {
        self.reset = value;
        self
    }

    /// The capsule's own width; the style's `slider_width` unless told.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    pub fn suffix(mut self, suffix: &'a str) -> Self {
        self.suffix = suffix;
        self
    }

    /// Written after the number.
    pub fn text(mut self, text: &'a str) -> Self {
        self.text = text;
        self
    }

    /// Spreads the values by their logarithm, if they are all above zero.
    pub fn logarithmic(mut self, on: bool) -> Self {
        self.logarithmic = on && self.range.0 > 0.0;
        self
    }

    /// What the capsule moves by; the last decimal shown unless told.
    pub fn step(mut self, step: f64) -> Self {
        self.step = Some(step).filter(|s| s.is_finite() && *s > 0.0);
        self
    }

    /// Adds it to `ui` and sets `value`. `id` is the capsule's own, and so is the response.
    pub fn show(self, ui: &mut egui::Ui, id: Id, value: &mut f64, look: impl Into<Look>) -> Shown {
        ui.horizontal(|ui| {
            let along = |v: f64| {
                if self.logarithmic {
                    v.max(f64::MIN_POSITIVE).ln()
                } else {
                    v
                }
            };
            let width = self
                .width
                .unwrap_or_else(|| ui.spacing().slider_width)
                .max(2.0 * TALL);
            let (rect, _) = ui.allocate_exact_size(egui::vec2(width, TALL), egui::Sense::hover());
            let (lo, hi) = self.range;
            let capsule = Capsule::new(self.label, along(*value), (along(lo), along(hi)))
                .filled_from_start()
                .reset(self.reset.map(along));
            let mut shown = capsule.show(ui, id, rect, look);
            if let Some(change) = &mut shown.change {
                let raw = if self.logarithmic {
                    change.value.exp()
                } else {
                    change.value
                };
                let per_unit = self
                    .step
                    .map_or_else(|| 10f64.powi(self.decimals as i32), |step| 1.0 / step);
                change.value = ((raw * per_unit).round() / per_unit).clamp(lo.min(hi), hi.max(lo));
                *value = change.value;
            }
            let (from, to) = self.numbers;
            let number = ui.add(
                Number::new(value)
                    .speed((hi - lo).abs() / 300.0)
                    .range(from..=to)
                    .max_decimals(self.decimals)
                    .suffix(self.suffix),
            );
            if number.changed() {
                shown.change = Some(Change {
                    value: *value,
                    begins: !number.dragged() || number.drag_started(),
                });
            }
            shown.held |= number.dragged();
            shown.released |= number.drag_stopped();
            crate::named(number, self.label);
            if !self.text.is_empty() {
                ui.label(self.text);
            }
            shown
        })
        .inner
    }
}

thread_local! {
    static CAPSULES: RefCell<Shelf<Kept>> = RefCell::default();
}

/// A capsule that lives on between passes.
struct Kept {
    setup: Setup,
    host: Host,
    value: Signal<f32>,
    held: Signal<bool>,
    enabled: Signal<bool>,
    look: Signal<SliderStyle>,
}

impl Kept {
    fn new(setup: Setup, look: SliderStyle, on: bool) -> Self {
        let (value, held, enabled, look) = (
            Signal::new(setup.range.0),
            Signal::new(false),
            Signal::new(on),
            Signal::new(look),
        );
        let host = Host::new(build(&setup, &value, &held, &enabled, &look));
        Self {
            setup,
            host,
            value,
            held,
            enabled,
            look,
        }
    }
}

fn build(
    setup: &Setup,
    value: &Signal<f32>,
    held: &Signal<bool>,
    on: &Signal<bool>,
    look: &Signal<SliderStyle>,
) -> View {
    // A drag must not take the arrow keys and the space bar from the timeline.
    let mut slider = view::Slider::new(&setup.label, value.clone(), setup.range)
        .held(held.clone())
        .keyboard_on_press(false)
        .keyboard(setup.keyboard)
        .ramp(setup.ramp.clone());
    slider = match setup.form {
        Form::Across => slider,
        Form::Upright(None) => slider.upright().relative(),
        Form::Upright(Some(scale)) => slider.upright().relative().scale(scale.along, scale.value),
        Form::Dial => slider.dial(),
    };
    if let Some(from) = setup.from {
        slider = slider.from(from);
    }
    if let Some(reset) = setup.reset {
        slider = slider.reset(reset);
    }
    let (on, look) = (on.clone(), look.clone());
    view::enabled(move || on.get(), slider.view(move || look.get()))
}

/// A capsule `height` thick.
fn style(look: &Look, height: f32, on: bool) -> SliderStyle {
    let Look { text, accent, .. } = *look;
    let (track, fill) = if on {
        (text.gamma_multiply(0.13), accent)
    } else {
        (
            text.gamma_multiply(0.13 / FADED),
            text.gamma_multiply(0.3 / FADED),
        )
    };
    SliderStyle {
        height,
        inset: 3.0,
        track: color(track),
        fill: color(fill),
        knob: color(Color32::WHITE),
        shade: color(Color32::from_black_alpha(46)),
        focus: color(accent),
    }
}

/// A dial of the same colours.
fn dial_style(look: &Look, width: f32, on: bool) -> SliderStyle {
    SliderStyle {
        inset: (width * 0.1).clamp(3.0, 4.5),
        ..style(look, width, on)
    }
}

#[cfg(test)]
mod tests {
    use super::Capsule;
    use crate::Look;
    use egui::{Id, Key, Role, vec2};
    use egui_kittest::{Harness, kittest::Queryable as _};

    #[test]
    fn tab_passes_by_one_that_is_for_the_pointer() {
        let mut h = Harness::new_ui(|ui| {
            for (name, pointer) in [("Pointer", true), ("Both", false)] {
                let (_, rect) = ui.allocate_space(vec2(120.0, 20.0));
                let mut capsule = Capsule::new(name, 1.0, (0.0, 2.0));
                if pointer {
                    capsule = capsule.for_the_pointer();
                }
                let look = Look::of(ui.ctx());
                capsule.show(ui, Id::unique(("tab_passes_by", name)), rect, look);
            }
        });
        h.run();
        for _ in 0..2 {
            h.key_press(Key::Tab);
            h.run();
            let pointer = h.get_by_role_and_label(Role::Slider, "Pointer");
            assert!(!pointer.is_focused());
        }
        h.key_press(Key::Tab);
        h.run();
        assert!(h.get_by_role_and_label(Role::Slider, "Both").is_focused());
    }
}
