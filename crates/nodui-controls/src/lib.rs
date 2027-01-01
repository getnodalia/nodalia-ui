//! The controls of an app, made on the core of Nodui and shown inside egui panels.
//!
//! They take the place of egui's own: a button, a check box, a field, a number, a list to choose from,
//! a menu, a capsule to slide, a colour, a dialog, a place that scrolls. They are added to an
//! [`egui::Ui`] the same way, so a panel moves to them one line at a time, and they follow the
//! [`egui::Style`] of the app; what it has no word for is in [`Look`].
//!
//! A panel is drawn anew each pass and the components of the core live on between passes, so the ones
//! on screen are kept here under the id of their control, and dropped once they are no longer shown.

#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unimplemented,
        clippy::todo,
        clippy::unreachable
    )
)]

mod area;
mod button;
mod combo;
mod dialog;
mod field;
mod hot;
mod look;
mod mark;
mod menu;
mod number;
mod progress;
mod shelf;
mod slider;
mod spot;
pub mod sum;
mod swatch;

pub use area::{Area, Scrolled};
pub use button::{Button, Controls};
pub use combo::Combo;
pub use dialog::{Dialog, Opened, dialog_open, escape_closes};
pub use field::Field;
pub use look::{Look, Words, color, family, scroll_bar, scroll_bar_style};
pub use mark::{Check, Radio};
pub use number::{Hot, Number, Told};
pub use progress::{paint_progress, progress};
pub use shelf::Shelf;
pub use slider::{Capsule, Change, Scale, Shown, Slider};
pub use spot::Spot;
pub use swatch::{Change as ColorChange, Picked, Swatch, editor as color_editor};

/// Tells a screen reader the number in the element `id`, and how far it goes.
fn carries(ctx: &egui::Context, id: egui::Id, value: f64, (lo, hi): (f64, f64)) {
    if !ctx.has_accesskit_node(id) {
        return;
    }
    ctx.accesskit_node_builder(id, |node| {
        node.set_numeric_value(value);
        for (end, set) in [
            (
                lo,
                egui::accesskit::Node::set_min_numeric_value as fn(&mut _, _),
            ),
            (hi, egui::accesskit::Node::set_max_numeric_value),
        ] {
            // as far as there is, for one that has no end
            if end.is_finite() && end.abs() < f64::MAX {
                set(node, end);
            }
        }
    });
}

/// Gives `response` a name for a screen reader, unless it has one.
///
/// A control beside the words that tell what it is has none of its own.
pub fn named(response: egui::Response, name: impl Into<String>) -> egui::Response {
    let name = name.into();
    response.ctx.accesskit_node_builder(response.id, |node| {
        if node.label().is_none_or(|label| label.trim().is_empty()) {
            node.set_label(name);
        }
    });
    response
}
