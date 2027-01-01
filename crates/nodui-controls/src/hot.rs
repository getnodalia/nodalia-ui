//! What a figure that is dragged in the text of a panel has of its own: no ground until it is written,
//! its text lit under the pointer, the paces of its drag and the steps of the arrows in it.

use super::Number;
use egui::{Event, Key, Ui};
use nodui_kit_core::geometry::{Constraints, Rect, Size};
use nodui_kit_core::reactive::Signal;
use nodui_kit_core::scene::{Color, Painter};
use nodui_kit_core::text::Selection;
use nodui_kit_core::tree::{LayoutCx, Widget as Element};
use nodui_kit_core::view::{PressState, View, Writing};

/// Times a drag and an arrow are faster with Shift and with Command.
pub(super) const PACES: (f64, f64) = (10.0, 0.1);

/// The room at each side of a figure.
pub(super) const PADDING: f32 = 2.0;

/// The line under a figure that says it can be dragged.
pub(super) struct Underline {
    pub state: PressState,
    pub color: Color,
}

impl Underline {
    pub fn view(self) -> View {
        View::new(self, Vec::new())
    }
}

impl Element for Underline {
    fn layout(&mut self, _: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        constraints.max
    }

    fn paint(&self, painter: &mut Painter, size: Size) {
        // written, it has the edge of a field
        if !self.state.focused.get() && (self.state.hovered.get() || self.state.pressed.get()) {
            let line = Rect::new(
                PADDING,
                size.height - 1.0,
                size.width - PADDING,
                size.height,
            );
            painter.fill(line, 0.0, self.color);
        }
    }
}

/// The arrows pressed in a figure that is being written, before the field sees them.
///
/// Up and Down step it at once: by 1, or by the last digit it shows if its range is narrow. Left and
/// Right go from its last digit while all of it is chosen, and not from its start.
pub(super) fn arrows(ui: &Ui, writing: &Writing, value: &Signal<f64>, of: &Number<'_>) {
    let Some(pace) = upwards(ui) else {
        let side = ui.input(|i| {
            i.modifiers.is_none()
                && (i.key_pressed(Key::ArrowLeft) || i.key_pressed(Key::ArrowRight))
        });
        let end = writing.text.with(String::len);
        if side
            && end > 0
            && writing
                .selection
                .with(|s| s.anchor.index.abs_diff(s.head.index))
                == end
        {
            writing.selection.set(Selection::at(end));
        }
        return;
    };
    let typed = writing.text.get();
    let Some(now) = of.means(&typed, value.get()) else {
        return;
    };
    let (min, max) = of.range;
    let (text, next) = stepped(&typed, now, pace, (min, max));
    writing.selection.set(Selection::new(0, text.len()));
    writing.text.set(text);
    if next != value.get() {
        value.set(next);
    }
}

/// How many steps Up or Down asks for, more than none up, with the keys taken from everything else.
fn upwards(ui: &Ui) -> Option<f64> {
    let mut steps = None;
    ui.input_mut(|i| {
        for (key, way) in [(Key::ArrowUp, 1.0), (Key::ArrowDown, -1.0)] {
            // those of the press itself
            let held = i.events.iter().find_map(|e| match e {
                Event::Key {
                    key: k,
                    pressed: true,
                    modifiers,
                    ..
                } if *k == key => Some(*modifiers),
                _ => None,
            });
            let Some(held) = held else { continue };
            if steps.is_none() && i.consume_key(held, key) {
                let pace = if held.shift {
                    PACES.0
                } else if held.command {
                    PACES.1
                } else {
                    1.0
                };
                steps = Some(way * pace);
            }
        }
    });
    steps
}

/// What `typed`, which means `now`, says after `steps`, and how much that is.
fn stepped(typed: &str, now: f64, steps: f64, (min, max): (f64, f64)) -> (String, f64) {
    let decimals = |text: &str| {
        text.split_once('.')
            .map_or(0, |(_, d)| d.chars().filter(char::is_ascii_digit).count())
            .min(6)
    };
    // those of a plain number as it is typed; of a sum, those of its result
    let shown = if typed.trim().parse::<f64>().is_ok() {
        decimals(typed)
    } else {
        decimals(format!("{now:.6}").trim_end_matches('0'))
    };
    let narrow = (max - min).abs() <= 10.0;
    let step = steps
        * if narrow {
            0.1_f64.powi(shown as i32)
        } else {
            1.0
        };
    // a step is a power of ten; up to a tenth of the sixth decimal
    let changes = (-step.abs().log10()).round().clamp(0.0, 7.0) as usize;
    let text = format!("{:.*}", shown.max(changes), (now + step).max(min).min(max));
    let next = text.parse().unwrap_or(now);
    (text, next)
}
