//! The cursor of a tablet tool, which the seat's pointer does not share.

use std::collections::HashMap;
use std::fmt;
use std::iter;

use cursor_icon::CursorIcon;
use tracing::warn;
use wayland_cursor::CursorTheme;

use sctk::reexports::client::protocol::wl_shm::WlShm;
use sctk::reexports::client::protocol::wl_surface::WlSurface;
use sctk::reexports::client::{Connection, Proxy};
use sctk::reexports::protocols::wp::cursor_shape::v1::client::wp_cursor_shape_device_v1::{
    Shape, WpCursorShapeDeviceV1,
};
use sctk::reexports::protocols::wp::tablet::zv2::client::zwp_tablet_tool_v2::ZwpTabletToolV2;
use sctk::reexports::protocols::wp::viewporter::client::wp_viewport::WpViewport;

use crate::dpi::{LogicalPosition, LogicalSize, PhysicalPosition, PhysicalSize};
use crate::platform_impl::wayland::types::cursor::CustomCursor;

pub struct ToolCursor {
    surface: WlSurface,
    viewport: Option<WpViewport>,
    shape_device: Option<WpCursorShapeDeviceV1>,
    /// The cursor themes loaded so far, by scale.
    themes: HashMap<u32, CursorTheme>,
}

impl fmt::Debug for ToolCursor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ToolCursor").field("surface", &self.surface).finish_non_exhaustive()
    }
}

impl ToolCursor {
    pub(super) fn new(
        surface: WlSurface,
        viewport: Option<WpViewport>,
        shape_device: Option<WpCursorShapeDeviceV1>,
    ) -> Self {
        Self { surface, viewport, shape_device, themes: HashMap::new() }
    }

    pub fn set_icon(
        &mut self,
        connection: &Connection,
        shm: &WlShm,
        tool: &ZwpTabletToolV2,
        serial: u32,
        icon: CursorIcon,
        scale: f64,
    ) {
        if let Some(shape_device) = &self.shape_device {
            shape_device.set_shape(serial, shape(icon));
            return;
        }

        let scale = scale.ceil().clamp(1.0, 8.0) as u32;
        let theme = match self.themes.entry(scale) {
            std::collections::hash_map::Entry::Occupied(theme) => theme.into_mut(),
            std::collections::hash_map::Entry::Vacant(entry) => {
                let name = std::env::var("XCURSOR_THEME").unwrap_or_else(|_| "default".into());
                let size = std::env::var("XCURSOR_SIZE")
                    .ok()
                    .and_then(|size| size.parse::<u32>().ok())
                    .filter(|size| (1..=512).contains(size))
                    .unwrap_or(24);
                match CursorTheme::load_from_name(connection, shm.clone(), &name, size * scale) {
                    Ok(theme) => entry.insert(theme),
                    Err(error) => {
                        warn!("Failed to load the cursor theme for a tablet tool: {error}");
                        return;
                    },
                }
            },
        };
        let mut names = iter::once(icon.name()).chain(icon.alt_names().iter().copied());
        let Some(name) = names.find(|name| theme.get_cursor(name).is_some()) else {
            warn!("Failed to set a tablet tool's cursor to {icon:?}");
            return;
        };
        let Some(image) = theme.get_cursor(name).filter(|cursor| cursor.image_count() > 0) else {
            return;
        };
        let image = &image[0];
        let (width, height) = image.dimensions();
        let (hotspot_x, hotspot_y) = image.hotspot();
        let (width, height, scale) = (width as i32, height as i32, scale as i32);

        if let Some(viewport) = &self.viewport {
            // Undo what a custom cursor set.
            viewport.set_destination(-1, -1);
        }
        self.surface.set_buffer_scale(scale);
        self.surface.attach(Some(image), 0, 0);
        self.damage(width, height, (width / scale, height / scale));
        self.surface.commit();
        let (x, y) = (hotspot_x as i32 / scale, hotspot_y as i32 / scale);
        tool.set_cursor(serial, Some(&self.surface), x, y);
    }

    pub fn set_custom(
        &self,
        tool: &ZwpTabletToolV2,
        serial: u32,
        cursor: &CustomCursor,
        scale: f64,
    ) {
        let scale = match &self.viewport {
            Some(viewport) => {
                let size: LogicalSize<i32> =
                    PhysicalSize::new(cursor.w, cursor.h).to_logical(scale);
                self.surface.set_buffer_scale(1);
                viewport.set_destination(size.width.max(1), size.height.max(1));
                scale
            },
            None => {
                // The size of a buffer has to be a multiple of its scale.
                let scale = scale.ceil().max(1.0) as i32;
                let scale = if cursor.w % scale == 0 && cursor.h % scale == 0 { scale } else { 1 };
                self.surface.set_buffer_scale(scale);
                f64::from(scale)
            },
        };
        self.surface.attach(Some(cursor.buffer.wl_buffer()), 0, 0);
        let size: LogicalSize<i32> = PhysicalSize::new(cursor.w, cursor.h).to_logical(scale);
        self.damage(cursor.w, cursor.h, size.into());
        self.surface.commit();
        let hotspot: LogicalPosition<i32> =
            PhysicalPosition::new(cursor.hotspot_x, cursor.hotspot_y).to_logical(scale);
        tool.set_cursor(serial, Some(&self.surface), hotspot.x, hotspot.y);
    }

    pub fn hide(tool: &ZwpTabletToolV2, serial: u32) {
        tool.set_cursor(serial, None, 0, 0);
    }

    fn damage(&self, width: i32, height: i32, logical: (i32, i32)) {
        if self.surface.version() >= 4 {
            self.surface.damage_buffer(0, 0, width, height);
        } else {
            self.surface.damage(0, 0, logical.0, logical.1);
        }
    }
}

impl Drop for ToolCursor {
    fn drop(&mut self) {
        if let Some(shape_device) = self.shape_device.take() {
            shape_device.destroy();
        }
        if let Some(viewport) = self.viewport.take() {
            viewport.destroy();
        }
        self.surface.destroy();
    }
}

fn shape(icon: CursorIcon) -> Shape {
    match icon {
        CursorIcon::ContextMenu => Shape::ContextMenu,
        CursorIcon::Help => Shape::Help,
        CursorIcon::Pointer => Shape::Pointer,
        CursorIcon::Progress => Shape::Progress,
        CursorIcon::Wait => Shape::Wait,
        CursorIcon::Cell => Shape::Cell,
        CursorIcon::Crosshair => Shape::Crosshair,
        CursorIcon::Text => Shape::Text,
        CursorIcon::VerticalText => Shape::VerticalText,
        CursorIcon::Alias => Shape::Alias,
        CursorIcon::Copy => Shape::Copy,
        CursorIcon::Move => Shape::Move,
        CursorIcon::NoDrop => Shape::NoDrop,
        CursorIcon::NotAllowed => Shape::NotAllowed,
        CursorIcon::Grab => Shape::Grab,
        CursorIcon::Grabbing => Shape::Grabbing,
        CursorIcon::EResize => Shape::EResize,
        CursorIcon::NResize => Shape::NResize,
        CursorIcon::NeResize => Shape::NeResize,
        CursorIcon::NwResize => Shape::NwResize,
        CursorIcon::SResize => Shape::SResize,
        CursorIcon::SeResize => Shape::SeResize,
        CursorIcon::SwResize => Shape::SwResize,
        CursorIcon::WResize => Shape::WResize,
        CursorIcon::EwResize => Shape::EwResize,
        CursorIcon::NsResize => Shape::NsResize,
        CursorIcon::NeswResize => Shape::NeswResize,
        CursorIcon::NwseResize => Shape::NwseResize,
        CursorIcon::ColResize => Shape::ColResize,
        CursorIcon::RowResize => Shape::RowResize,
        CursorIcon::AllScroll => Shape::AllScroll,
        CursorIcon::ZoomIn => Shape::ZoomIn,
        CursorIcon::ZoomOut => Shape::ZoomOut,
        _ => Shape::Default,
    }
}
