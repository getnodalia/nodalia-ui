//! Nodui's own core.
//!
//! An interface is a tree of elements that stays in memory. Functions such as [`view::column`] and
//! [`view::text`] describe it once; signals ([`reactive`]) change it. A change lays out and paints the
//! elements that used it and no others, and [`tree::Ui::update`] returns the rectangles of the window
//! that are different, which may be none.
//!
//! The core has no dependencies: a host gives it a [`scene::TextMeasurer`] and the input, and draws the
//! [`scene::Command`]s. `nodui-kit-egui` is a host inside an egui app.
//!
//! ```
//! use std::rc::Rc;
//! use nodui_kit_core::{event::{Button, Event, Pointer}, geometry::Size, reactive::Signal};
//! use nodui_kit_core::{scene::FixedMeasurer, tree::Ui, view::{button, column, text}};
//!
//! let count = Signal::new(0);
//! let view = column([
//!     text({ let count = count.clone(); move || format!("{} clicks", count.get()) }),
//!     button("Click", { let count = count.clone(); move || count.update(|c| *c += 1) }, |_| text("Click")),
//! ]);
//! let mut ui = Ui::new(view, Size::new(200.0, 100.0), Rc::new(FixedMeasurer));
//! ui.update();
//!
//! let pointer = Pointer::mouse(5.0, 25.0);
//! ui.event(&Event::PointerDown { pointer, button: Button::Primary });
//! ui.event(&Event::PointerUp { pointer, button: Button::Primary });
//! assert_eq!(count.get(), 1);
//! assert!(!ui.update().is_empty());
//! assert_eq!(ui.work().painted, 1, "only the counter was painted again");
//! ```
#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unimplemented,
        clippy::todo,
        clippy::unreachable,
        clippy::indexing_slicing
    )
)]

extern crate alloc;

pub mod access;
pub mod event;
pub mod field;
pub mod geometry;
mod history;
mod motion;
pub mod overlay;
pub mod reactive;
pub mod region;
mod rows;
pub mod scene;
pub mod text;
pub mod tree;
pub mod view;
