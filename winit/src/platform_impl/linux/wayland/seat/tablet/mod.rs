//! Drawing tablets, from `zwp_tablet_manager_v2`.
//!
//! Whole file. A compositor sends a pen only to clients that bind this protocol; to the others it
//! emulates a mouse, or sends nothing. Here a pen drives the pointer and sends
//! [`WindowEvent::Pen`] before each of its events.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tracing::warn;

use sctk::reexports::client::globals::{BindError, GlobalList};
use sctk::reexports::client::protocol::wl_seat::WlSeat;
use sctk::reexports::client::protocol::wl_surface::WlSurface;
use sctk::reexports::client::{
    delegate_dispatch, event_created_child, Connection, Dispatch, Proxy, QueueHandle, WEnum,
};
use sctk::reexports::csd_frame::FrameClick;
use sctk::reexports::protocols::wp::cursor_shape::v1::client::wp_cursor_shape_manager_v1::WpCursorShapeManagerV1;
use sctk::reexports::protocols::wp::tablet::zv2::client::zwp_tablet_manager_v2::ZwpTabletManagerV2;
use sctk::reexports::protocols::wp::tablet::zv2::client::zwp_tablet_pad_dial_v2::ZwpTabletPadDialV2;
use sctk::reexports::protocols::wp::tablet::zv2::client::zwp_tablet_pad_group_v2::{
    self, ZwpTabletPadGroupV2,
};
use sctk::reexports::protocols::wp::tablet::zv2::client::zwp_tablet_pad_ring_v2::ZwpTabletPadRingV2;
use sctk::reexports::protocols::wp::tablet::zv2::client::zwp_tablet_pad_strip_v2::ZwpTabletPadStripV2;
use sctk::reexports::protocols::wp::tablet::zv2::client::zwp_tablet_pad_v2::{
    self, ZwpTabletPadV2,
};
use sctk::reexports::protocols::wp::tablet::zv2::client::zwp_tablet_seat_v2::{
    self, ZwpTabletSeatV2,
};
use sctk::reexports::protocols::wp::tablet::zv2::client::zwp_tablet_tool_v2::{
    self, ZwpTabletToolV2,
};
use sctk::reexports::protocols::wp::tablet::zv2::client::zwp_tablet_v2::{self, ZwpTabletV2};

use sctk::compositor::SurfaceData;
use sctk::globals::GlobalData;

use crate::dpi::{LogicalPosition, PhysicalPosition};
use crate::event::{ElementState, MouseButton, WindowEvent};
use crate::platform_impl::wayland::state::WinitState;
use crate::platform_impl::wayland::{self, DeviceId};

mod cursor;
mod tool;

pub use cursor::ToolCursor;
use tool::{Tool, ToolKind};

/// The globals tablets need, bound when the compositor has them.
#[derive(Debug)]
pub struct TabletState {
    manager: ZwpTabletManagerV2,
    /// Names the cursor of a tool. Without it the cursor's image is loaded here.
    cursor_shape: Option<WpCursorShapeManagerV1>,
}

impl TabletState {
    pub fn new(
        globals: &GlobalList,
        queue_handle: &QueueHandle<WinitState>,
    ) -> Result<Self, BindError> {
        Ok(Self {
            manager: globals.bind(queue_handle, 1..=1, GlobalData)?,
            cursor_shape: globals.bind(queue_handle, 1..=1, GlobalData).ok(),
        })
    }

    /// Report the tablets of `seat`.
    pub fn get_tablet_seat(
        &self,
        seat: &WlSeat,
        queue_handle: &QueueHandle<WinitState>,
    ) -> TabletSeat {
        let data = TabletSeatData { seat: seat.clone() };
        let tablet_seat = self.manager.get_tablet_seat(seat, queue_handle, data);
        TabletSeat { tablet_seat, tools: Vec::new() }
    }
}

/// The tablets of a seat.
#[derive(Debug)]
pub struct TabletSeat {
    tablet_seat: ZwpTabletSeatV2,
    tools: Vec<ZwpTabletToolV2>,
}

impl Drop for TabletSeat {
    fn drop(&mut self) {
        for tool in self.tools.drain(..) {
            tool.destroy_tool();
        }
        self.tablet_seat.destroy();
    }
}

#[derive(Debug)]
pub struct TabletSeatData {
    seat: WlSeat,
}

/// The data of a tool.
#[derive(Debug, Default)]
pub struct TabletToolData {
    inner: Mutex<TabletToolInner>,
}

#[derive(Debug, Default)]
struct TabletToolInner {
    seat: Option<WlSeat>,
    tool: Tool,
    /// The surface the tool is over.
    surface: Option<WlSurface>,
    /// The tool came over the surface since the last frame.
    entered: bool,
    /// The tool left the surface since the last frame.
    left: bool,
    enter_serial: u32,
    click_serial: u32,
    cursor: Option<ToolCursor>,
}

impl TabletToolData {
    fn lock(&self) -> MutexGuard<'_, TabletToolInner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub trait TabletToolExt {
    /// The seat and the serial of the last press, for requests that need one.
    fn seat_and_click_serial(&self) -> Option<(WlSeat, u32)>;

    /// Run `callback` with the cursor of the tool and the serial of its entrance.
    fn with_cursor(&self, callback: impl FnOnce(&ZwpTabletToolV2, &mut ToolCursor, u32));

    fn destroy_tool(&self);
}

impl TabletToolExt for ZwpTabletToolV2 {
    fn seat_and_click_serial(&self) -> Option<(WlSeat, u32)> {
        let inner = self.data::<TabletToolData>()?.lock();
        Some((inner.seat.clone()?, inner.click_serial))
    }

    fn with_cursor(&self, callback: impl FnOnce(&ZwpTabletToolV2, &mut ToolCursor, u32)) {
        if let Some(mut inner) = self.data::<TabletToolData>().map(TabletToolData::lock) {
            let serial = inner.enter_serial;
            if let Some(cursor) = inner.cursor.as_mut() {
                callback(self, cursor, serial);
            }
        }
    }

    fn destroy_tool(&self) {
        if let Some(data) = self.data::<TabletToolData>() {
            // The cursor's objects refer to the tool, so they go first.
            data.lock().cursor = None;
        }
        self.destroy();
    }
}

impl WinitState {
    /// Everything a tool did since the last frame, in the order the pointer would do it.
    fn tablet_tool_frame(&mut self, connection: &Connection, proxy: &ZwpTabletToolV2, time: u32) {
        let Some(data) = proxy.data::<TabletToolData>() else { return };
        let (seat, surface, entered, left, clicks, moved, position, pen) = {
            let mut inner = data.lock();
            let entered = std::mem::take(&mut inner.entered);
            let left = std::mem::take(&mut inner.left);
            if left {
                inner.tool.leave();
            }
            let surface = if left { inner.surface.take() } else { inner.surface.clone() };
            let clicks = std::mem::take(&mut inner.tool.clicks);
            let moved = std::mem::take(&mut inner.tool.moved);
            if let Some(click) = clicks.iter().rev().find(|click| click.pressed) {
                inner.click_serial = click.serial;
            }
            let Some((seat, surface)) = inner.seat.clone().zip(surface) else { return };
            (seat, surface, entered, left, clicks, moved, inner.tool.position, inner.tool.pen())
        };

        let Some(parent) = surface
            .data::<SurfaceData>()
            .map(|data| data.parent_surface().unwrap_or(&surface).clone())
        else {
            return;
        };
        let window_id = wayland::make_wid(&parent);
        let Some(window) = self.windows.get_mut().get(&window_id).cloned() else { return };
        let mut window = window.lock().unwrap_or_else(PoisonError::into_inner);

        if parent != surface {
            // On the decorations.
            let timestamp = Duration::from_millis(u64::from(time));
            if entered || moved {
                let (x, y) = position;
                if let Some(icon) = window.frame_point_moved(&seat, &surface, timestamp, x, y) {
                    let (scale, shm) = (window.scale_factor(), window.shm().clone());
                    proxy.with_cursor(|tool, cursor, serial| {
                        cursor.set_icon(connection, &shm, tool, serial, icon, scale);
                    });
                }
            }
            for click in clicks {
                let kind = match click.button {
                    MouseButton::Left => FrameClick::Normal,
                    MouseButton::Right => FrameClick::Alternate,
                    _ => continue,
                };
                window.frame_click(
                    kind,
                    click.pressed,
                    &seat,
                    click.serial,
                    timestamp,
                    window_id,
                    &mut self.window_compositor_updates,
                );
            }
            if left {
                window.frame_point_left();
            }
            return;
        }

        let device_id = device_id();
        if entered {
            self.events_sink.push_window_event(WindowEvent::CursorEntered { device_id }, window_id);
            window.tablet_tool_entered(proxy.clone());
        }

        // A tablet's mouse is a pointer like any other.
        let only_left = left && !moved && clicks.is_empty();
        if !only_left && (pen.is_some() || self.pen_window == Some(window_id)) {
            self.pen_window = pen.map(|_| window_id);
            self.events_sink.push_window_event(WindowEvent::Pen { device_id, pen }, window_id);
        }

        if entered || moved {
            let position: PhysicalPosition<f64> =
                LogicalPosition::new(position.0, position.1).to_physical(window.scale_factor());
            self.events_sink
                .push_window_event(WindowEvent::CursorMoved { device_id, position }, window_id);
        }

        for click in clicks {
            // A release has no serial of its own for the clipboard to use.
            if click.pressed {
                self.clipboard.pointer_input(
                    &seat.id(),
                    click.serial,
                    crate::window::WindowId(window_id),
                    true,
                );
            }
            let state = if click.pressed { ElementState::Pressed } else { ElementState::Released };
            self.events_sink.push_window_event(
                WindowEvent::MouseInput { device_id, state, button: click.button },
                window_id,
            );
        }

        if left {
            window.tablet_tool_left(proxy);
            if self.pen_window == Some(window_id) {
                self.pen_window = None;
                self.events_sink
                    .push_window_event(WindowEvent::Pen { device_id, pen: None }, window_id);
            }
            self.events_sink.push_window_event(WindowEvent::CursorLeft { device_id }, window_id);
        }
    }
}

fn device_id() -> crate::event::DeviceId {
    crate::event::DeviceId(crate::platform_impl::DeviceId::Wayland(DeviceId))
}

impl Dispatch<ZwpTabletSeatV2, TabletSeatData, WinitState> for TabletState {
    event_created_child!(WinitState, ZwpTabletSeatV2, [
        zwp_tablet_seat_v2::EVT_TABLET_ADDED_OPCODE => (ZwpTabletV2, GlobalData),
        zwp_tablet_seat_v2::EVT_TOOL_ADDED_OPCODE => (ZwpTabletToolV2, TabletToolData::default()),
        zwp_tablet_seat_v2::EVT_PAD_ADDED_OPCODE => (ZwpTabletPadV2, GlobalData),
    ]);

    fn event(
        state: &mut WinitState,
        _: &ZwpTabletSeatV2,
        event: zwp_tablet_seat_v2::Event,
        data: &TabletSeatData,
        _: &Connection,
        queue_handle: &QueueHandle<WinitState>,
    ) {
        let zwp_tablet_seat_v2::Event::ToolAdded { id: tool } = event else { return };
        let Some(tablet) =
            state.seats.get_mut(&data.seat.id()).and_then(|seat| seat.tablet.as_mut())
        else {
            warn!("Received a tablet tool for an unknown seat");
            tool.destroy();
            return;
        };
        if let Some(tool_data) = tool.data::<TabletToolData>() {
            let surface = state.compositor_state.create_surface(queue_handle);
            let viewport = state
                .viewporter_state
                .as_ref()
                .map(|viewporter| viewporter.get_viewport(&surface, queue_handle));
            let shape_device = state
                .tablets
                .as_ref()
                .and_then(|tablets| tablets.cursor_shape.as_ref())
                .map(|manager| manager.get_tablet_tool_v2(&tool, queue_handle, GlobalData));
            let mut inner = tool_data.lock();
            inner.seat = Some(data.seat.clone());
            inner.cursor = Some(ToolCursor::new(surface, viewport, shape_device));
        }
        tablet.tools.push(tool);
    }
}

impl Dispatch<ZwpTabletToolV2, TabletToolData, WinitState> for TabletState {
    fn event(
        state: &mut WinitState,
        proxy: &ZwpTabletToolV2,
        event: zwp_tablet_tool_v2::Event,
        data: &TabletToolData,
        connection: &Connection,
        _: &QueueHandle<WinitState>,
    ) {
        use zwp_tablet_tool_v2::{ButtonState, Event, Type};

        let mut inner = data.lock();
        match event {
            Event::Type { tool_type: WEnum::Value(tool_type) } => {
                inner.tool.kind = match tool_type {
                    Type::Eraser => ToolKind::Eraser,
                    Type::Finger | Type::Mouse | Type::Lens => ToolKind::Pointer,
                    _ => ToolKind::Tip,
                };
            },
            Event::ProximityIn { serial, surface, .. } => {
                inner.surface = Some(surface);
                inner.enter_serial = serial;
                inner.entered = true;
                inner.left = false;
            },
            Event::ProximityOut => inner.left = true,
            Event::Down { serial } => inner.tool.down(serial),
            Event::Up => inner.tool.up(),
            Event::Motion { x, y } => inner.tool.motion(x, y),
            Event::Pressure { pressure } => inner.tool.pressure(pressure),
            Event::Tilt { tilt_x, tilt_y } => inner.tool.tilt(tilt_x, tilt_y),
            Event::Rotation { degrees } => inner.tool.rotation(degrees),
            Event::Button { serial, button, state: WEnum::Value(button_state) } => {
                inner.tool.button(button, button_state == ButtonState::Pressed, serial);
            },
            Event::Frame { time } => {
                drop(inner);
                state.tablet_tool_frame(connection, proxy, time);
            },
            Event::Removed => {
                inner.left = inner.surface.is_some();
                drop(inner);
                state.tablet_tool_frame(connection, proxy, 0);
                for tablet in state.seats.values_mut().filter_map(|seat| seat.tablet.as_mut()) {
                    tablet.tools.retain(|tool| tool != proxy);
                }
                proxy.destroy_tool();
            },
            _ => (),
        }
    }
}

impl Dispatch<ZwpTabletV2, GlobalData, WinitState> for TabletState {
    fn event(
        _: &mut WinitState,
        proxy: &ZwpTabletV2,
        event: zwp_tablet_v2::Event,
        _: &GlobalData,
        _: &Connection,
        _: &QueueHandle<WinitState>,
    ) {
        if let zwp_tablet_v2::Event::Removed = event {
            proxy.destroy();
        }
    }
}

// The buttons, rings and strips of a tablet are not used; their objects still have to be accepted.
impl Dispatch<ZwpTabletPadV2, GlobalData, WinitState> for TabletState {
    event_created_child!(WinitState, ZwpTabletPadV2, [
        zwp_tablet_pad_v2::EVT_GROUP_OPCODE => (ZwpTabletPadGroupV2, GlobalData),
    ]);

    fn event(
        _: &mut WinitState,
        proxy: &ZwpTabletPadV2,
        event: zwp_tablet_pad_v2::Event,
        _: &GlobalData,
        _: &Connection,
        _: &QueueHandle<WinitState>,
    ) {
        if let zwp_tablet_pad_v2::Event::Removed = event {
            proxy.destroy();
        }
    }
}

impl Dispatch<ZwpTabletPadGroupV2, GlobalData, WinitState> for TabletState {
    event_created_child!(WinitState, ZwpTabletPadGroupV2, [
        zwp_tablet_pad_group_v2::EVT_RING_OPCODE => (ZwpTabletPadRingV2, GlobalData),
        zwp_tablet_pad_group_v2::EVT_STRIP_OPCODE => (ZwpTabletPadStripV2, GlobalData),
        zwp_tablet_pad_group_v2::EVT_DIAL_OPCODE => (ZwpTabletPadDialV2, GlobalData),
    ]);

    fn event(
        _: &mut WinitState,
        _: &ZwpTabletPadGroupV2,
        _: zwp_tablet_pad_group_v2::Event,
        _: &GlobalData,
        _: &Connection,
        _: &QueueHandle<WinitState>,
    ) {
    }
}

macro_rules! ignore_events {
    ($($interface:ty),* $(,)?) => {$(
        impl Dispatch<$interface, GlobalData, WinitState> for TabletState {
            fn event(
                _: &mut WinitState,
                _: &$interface,
                _: <$interface as Proxy>::Event,
                _: &GlobalData,
                _: &Connection,
                _: &QueueHandle<WinitState>,
            ) {
            }
        }

        delegate_dispatch!(WinitState: [$interface: GlobalData] => TabletState);
    )*};
}

ignore_events!(ZwpTabletManagerV2, ZwpTabletPadRingV2, ZwpTabletPadStripV2, ZwpTabletPadDialV2);

delegate_dispatch!(WinitState: [ZwpTabletSeatV2: TabletSeatData] => TabletState);
delegate_dispatch!(WinitState: [ZwpTabletToolV2: TabletToolData] => TabletState);
delegate_dispatch!(WinitState: [ZwpTabletV2: GlobalData] => TabletState);
delegate_dispatch!(WinitState: [ZwpTabletPadV2: GlobalData] => TabletState);
delegate_dispatch!(WinitState: [ZwpTabletPadGroupV2: GlobalData] => TabletState);
