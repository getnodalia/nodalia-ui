//! WinTab 1.4 pens, for tablet drivers used with Windows Ink turned off. Off until
//! [`crate::platform::windows::WindowExtWindows::set_wintab`] turns it on for a window.
//!
//! Each window has its own context, kept by the thread that runs the window. Packets become
//! [`crate::event::WindowEvent::Pen`]; the driver sends the pointer events as mouse messages.

use std::cell::RefCell;
use std::collections::HashMap;

use windows_sys::Win32::Foundation::HWND;

use super::wintab_pen::RawWintab;
use crate::event::Pen;

wintab::packet! {
    struct PenPacket { status, buttons, x, y, normal_pressure, orientation }
}

wintab::packet! {
    struct PressurePacket { status, buttons, x, y, normal_pressure }
}

/// A device without orientation axes is opened without that field, so a zero it never fills does
/// not become a tilt.
enum Backend {
    Oriented { context: wintab::Context<PenPacket>, axes: [wintab::Axis; 3] },
    PressureOnly { context: wintab::Context<PressurePacket> },
}

struct State {
    backend: Backend,
    pressure_axis: wintab::Axis,
    /// A sample was sent since the pen last left.
    sent: bool,
}

thread_local! {
    static CONTEXTS: RefCell<HashMap<isize, State>> = RefCell::new(HashMap::new());
}

/// The messages of WinTab (`WT_DEFBASE` and after).
pub(crate) fn is_message(msg: u32) -> bool {
    (0x7ff0..0x8000).contains(&msg)
}

fn open(window: HWND) -> Result<State, String> {
    let wintab = wintab::Wintab::load().map_err(|e| e.to_string())?;
    let device = wintab.device(0).ok_or("no WinTab digitizer")?;
    let pressure_axis = device.pressure.ok_or("the WinTab device has no pressure axis")?;
    let options = wintab::ContextOptions::new().system(true).name("Nodalia UI");
    let backend = match device.orientation {
        Some(axes) => Backend::Oriented {
            context: wintab.open::<PenPacket>(window, &options).map_err(|e| e.to_string())?,
            axes,
        },
        None => Backend::PressureOnly {
            context: wintab.open::<PressurePacket>(window, &options).map_err(|e| e.to_string())?,
        },
    };
    Ok(State { backend, pressure_axis, sent: false })
}

/// Another tablet application can take the top overlap priority: ask for it while focused.
fn overlap(state: &State, top: bool) {
    let result = match &state.backend {
        Backend::Oriented { context, .. } => context.overlap(top),
        Backend::PressureOnly { context } => context.overlap(top),
    };
    if let Err(error) = result {
        tracing::warn!("WinTab: could not change the overlap priority: {error}");
    }
}

/// Run `f` on the window's context. A driver call that pumps messages can come back here while the
/// contexts are borrowed; that message is skipped.
fn with<T>(window: HWND, f: impl FnOnce(&mut State) -> T) -> Option<T> {
    CONTEXTS.try_with(|cell| cell.try_borrow_mut().ok()?.get_mut(&(window)).map(f)).ok().flatten()
}

/// Turn WinTab on or off for a window. Call on the window's thread.
pub(crate) fn set_enabled(window: HWND, enabled: bool) {
    if !enabled {
        remove(window);
        return;
    }
    if with(window, |_| ()).is_some() {
        return;
    }
    match open(window) {
        Ok(state) => {
            overlap(&state, true);
            let _ = CONTEXTS.try_with(|cell| {
                if let Ok(mut contexts) = cell.try_borrow_mut() {
                    contexts.insert(window, state);
                }
            });
        },
        Err(error) => tracing::warn!("WinTab: {error}"),
    }
}

/// Close the window's context.
pub(crate) fn remove(window: HWND) {
    let _ = CONTEXTS.try_with(|cell| {
        if let Ok(mut contexts) = cell.try_borrow_mut() {
            contexts.remove(&(window));
        }
    });
}

pub(crate) fn focus(window: HWND, focused: bool) {
    with(window, |state| overlap(state, focused));
}

/// The queued samples, oldest first, as `Some`; a pen that left the tablet as `None`.
fn drain(state: &mut State) -> Vec<Option<Pen>> {
    let mut samples = Vec::new();
    let State { backend, pressure_axis, sent } = state;
    let pressure = |value: u32| f64::from(pressure_axis.normalize(value as i32));
    let mut push = |out_of_context: bool, raw: RawWintab| {
        if !out_of_context {
            *sent = true;
            samples.push(Some(raw.sample()));
        } else if std::mem::take(sent) {
            samples.push(None);
        }
    };
    match backend {
        Backend::Oriented { context, axes } => {
            let mut packets = Vec::new();
            context.drain(&mut packets);
            for packet in packets {
                // Angles come from the device's own axes, falling back to tenths of a degree.
                let degrees = |axis: &wintab::Axis, value: i32| {
                    axis.degrees(value).map_or(f64::from(value) / 10.0, f64::from)
                };
                let angles = packet.orientation;
                let raw = RawWintab {
                    pressure: pressure(packet.normal_pressure),
                    orientation: Some((
                        degrees(&axes[0], angles.azimuth),
                        degrees(&axes[1], angles.altitude),
                        degrees(&axes[2], angles.twist),
                    )),
                    inverted: packet.status.inverted(),
                };
                push(packet.status.out_of_context(), raw);
            }
        },
        Backend::PressureOnly { context } => {
            let mut packets = Vec::new();
            context.drain(&mut packets);
            for packet in packets {
                let raw = RawWintab {
                    pressure: pressure(packet.normal_pressure),
                    orientation: None,
                    inverted: packet.status.inverted(),
                };
                push(packet.status.out_of_context(), raw);
            }
        },
    }
    samples
}

/// The samples that wait in the window's queue: read them before a mouse message is handled, so a
/// sample comes before the pointer event it belongs to.
pub(crate) fn take(window: HWND) -> Vec<Option<Pen>> {
    with(window, drain).unwrap_or_default()
}

/// Handle a WinTab message and return the samples it brings.
pub(crate) fn message(window: HWND, msg: u32, wparam: usize, lparam: isize) -> Vec<Option<Pen>> {
    with(window, |state| {
        let decoded = match &state.backend {
            Backend::Oriented { context, .. } => context.message(msg, wparam, lparam),
            Backend::PressureOnly { context } => context.message(msg, wparam, lparam),
        };
        if decoded.is_none() {
            return Vec::new();
        }
        let mut samples = drain(state);
        // A hardware proximity leave is a message of its own; some drivers send no packet for it.
        if matches!(decoded, Some(wintab::Message::Proximity { entering: false, hardware: true }))
            && std::mem::take(&mut state.sent)
        {
            samples.push(None);
        }
        samples
    })
    .unwrap_or_default()
}
