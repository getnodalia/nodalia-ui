//! Making another program's window the parent of one of ours, as a portal's dialogs need:
//! `xdg_foreign` imports the other window from the handle its program exported, and `xdg_dialog`
//! says whether ours blocks it.

use sctk::globals::GlobalData;
use sctk::reexports::client::globals::GlobalList;
use sctk::reexports::client::protocol::wl_surface::WlSurface;
use sctk::reexports::client::{delegate_dispatch, Connection, Dispatch, Proxy, QueueHandle};
use sctk::reexports::protocols::xdg::dialog::v1::client::xdg_dialog_v1::XdgDialogV1;
use sctk::reexports::protocols::xdg::dialog::v1::client::xdg_wm_dialog_v1::XdgWmDialogV1;
use sctk::reexports::protocols::xdg::foreign::zv2::client::zxdg_imported_v2::ZxdgImportedV2;
use sctk::reexports::protocols::xdg::foreign::zv2::client::zxdg_importer_v2::ZxdgImporterV2;
use sctk::reexports::protocols::xdg::shell::client::xdg_toplevel::XdgToplevel;

use crate::platform_impl::wayland::state::WinitState;

/// The globals, when the compositor can import windows.
#[derive(Debug, Clone)]
pub struct XdgForeignState {
    importer: ZxdgImporterV2,
    dialog: Option<XdgWmDialogV1>,
}

impl XdgForeignState {
    pub fn bind(globals: &GlobalList, queue_handle: &QueueHandle<WinitState>) -> Option<Self> {
        let importer = globals.bind(queue_handle, 1..=1, GlobalData).ok()?;
        let dialog = globals.bind(queue_handle, 1..=1, GlobalData).ok();
        Some(Self { importer, dialog })
    }

    /// Makes the window exported as `handle` the parent of `surface`, whose toplevel is
    /// `toplevel`.
    pub fn set_parent(
        &self,
        queue_handle: &QueueHandle<WinitState>,
        handle: String,
        surface: &WlSurface,
        toplevel: &XdgToplevel,
        modal: bool,
    ) -> ForeignParent {
        let imported = self.importer.import_toplevel(handle, queue_handle, GlobalData);
        imported.set_parent_of(surface);
        let dialog = self.dialog.as_ref().filter(|_| modal).map(|wm| {
            let dialog = wm.get_xdg_dialog(toplevel, queue_handle, GlobalData);
            dialog.set_modal();
            dialog
        });
        ForeignParent { imported, dialog }
    }
}

/// The imported parent of one window, for as long as the window lasts.
#[derive(Debug)]
pub struct ForeignParent {
    imported: ZxdgImportedV2,
    dialog: Option<XdgDialogV1>,
}

impl Drop for ForeignParent {
    fn drop(&mut self) {
        if let Some(dialog) = self.dialog.take() {
            dialog.destroy();
        }
        self.imported.destroy();
    }
}

macro_rules! ignore_events {
    ($($proxy:ty),*) => {$(
        impl Dispatch<$proxy, GlobalData, WinitState> for XdgForeignState {
            fn event(
                _: &mut WinitState,
                _: &$proxy,
                _: <$proxy as Proxy>::Event,
                _: &GlobalData,
                _: &Connection,
                _: &QueueHandle<WinitState>,
            ) {
            }
        }

        delegate_dispatch!(WinitState: [$proxy: GlobalData] => XdgForeignState);
    )*};
}

ignore_events!(ZxdgImporterV2, ZxdgImportedV2, XdgWmDialogV1, XdgDialogV1);
