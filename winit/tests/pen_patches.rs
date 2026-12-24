//! The parts of the pen support that are plain Rust, tested on every platform: each module below
//! is a source file of one platform's backend.

#![allow(dead_code)]

/// The paths the included modules use.
mod event {
    pub use winit::event::{MouseButton, Pen, PenTool};
}

#[path = "../src/platform_impl/windows/pointer_pen.rs"]
mod pointer_pen;

#[path = "../src/platform_impl/windows/wintab_pen.rs"]
mod wintab_pen;

#[path = "../src/platform_impl/macos/pen.rs"]
mod macos_pen;

#[path = "../src/platform_impl/linux/x11/pen.rs"]
mod x11_pen;

#[path = "../src/platform_impl/linux/wayland/seat/tablet/tool.rs"]
mod wayland_tablet_tool;
