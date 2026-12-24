//! Files on the clipboard, and files dragged out to other programs.
//!
//! A file list goes out as `text/uri-list` for any program, as `x-special/gnome-copied-files`
//! for file managers (which also says whether the files were cut), and as plain paths for text
//! fields. The drag uses the seat's own data device, like the clipboard and the drops.

use std::ffi::OsStr;
use std::io::{self, ErrorKind};
use std::os::fd::OwnedFd;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use percent_encoding::{percent_encode, AsciiSet, NON_ALPHANUMERIC};
use tracing::warn;

use sctk::data_device_manager::data_source::DataSourceData;
use sctk::data_device_manager::WritePipe;
use sctk::reexports::client::protocol::wl_data_device_manager::DndAction;
use sctk::reexports::client::protocol::wl_data_source::WlDataSource;
use sctk::reexports::client::protocol::wl_surface::WlSurface;
use sctk::reexports::client::Proxy;
use sctk::shm::slot::Buffer;

use super::{
    deadline_after, flush_queued, write_pipe_bytes, ClaimInstall, ClipboardState, ErrorMode,
    InputOrigin, OwnedPayload, ProtocolSource, ReadPreference, RegularTransferHandle,
    SelectionClaim, SelectionKind, TransferOptions, DEFAULT_TOTAL_DEADLINE, TEXT_MIME_TYPES,
};
use crate::platform_impl::wayland::seat::parse_uri_list;
use crate::window::WindowId;

pub(super) const URI_LIST_MIME: &str = "text/uri-list";
pub(super) const GNOME_FILES_MIME: &str = "x-special/gnome-copied-files";

/// Everything but the unreserved characters and the separator is escaped in a `file` URI.
const PATH: &AsciiSet =
    &NON_ALPHANUMERIC.remove(b'-').remove(b'.').remove(b'_').remove(b'~').remove(b'/');

/// How many files one list may name, so a huge selection cannot exhaust memory.
const MAX_FILES: usize = 100_000;

/// Files on the clipboard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardFiles {
    /// Absolute paths.
    pub paths: Vec<PathBuf>,
    /// Whether they were cut, to be moved when pasted, rather than copied.
    pub cut: bool,
}

impl ClipboardFiles {
    /// Reads what [`crate::platform::wayland::Clipboard::begin_load_files`] returns: the GNOME
    /// list, which starts with `copy` or `cut`, or a plain URI list. `None` when it names no
    /// local file.
    pub fn parse(text: &str) -> Option<Self> {
        let (cut, list) = match text.split_once('\n') {
            Some((verb, rest)) if verb.trim() == "cut" => (true, rest),
            Some((verb, rest)) if verb.trim() == "copy" => (false, rest),
            _ => (false, text),
        };
        let paths = parse_uri_list(list.as_bytes());
        (!paths.is_empty()).then_some(Self { paths, cut })
    }
}

fn file_uri(path: &Path) -> String {
    format!("file://{}", percent_encode(path.as_os_str().as_bytes(), PATH))
}

/// The three forms a file list is offered in, made once when it is claimed.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct FilePayload {
    pub(super) uri_list: Arc<str>,
    pub(super) gnome: Arc<str>,
    pub(super) text: Arc<str>,
}

impl FilePayload {
    pub(super) fn new(files: &ClipboardFiles) -> io::Result<Self> {
        if files.paths.is_empty() || files.paths.len() > MAX_FILES {
            return Err(io::Error::new(ErrorKind::InvalidInput, "no files, or too many"));
        }
        if files.paths.iter().any(|path| !path.is_absolute()) {
            return Err(io::Error::new(ErrorKind::InvalidInput, "a file path is not absolute"));
        }
        let uris: Vec<String> = files.paths.iter().map(|path| file_uri(path)).collect();
        let mut uri_list = uris.join("\r\n");
        uri_list.push_str("\r\n");
        let verb = if files.cut { "cut" } else { "copy" };
        let gnome = format!("{verb}\n{}", uris.join("\n"));
        let text = files
            .paths
            .iter()
            .map(|path| path.as_os_str())
            .map(OsStr::to_string_lossy)
            .collect::<Vec<_>>()
            .join("\n");
        Ok(Self { uri_list: uri_list.into(), gnome: gnome.into(), text: text.into() })
    }

    pub(super) fn len(&self) -> usize {
        self.uri_list.len() + self.gnome.len() + self.text.len()
    }

    pub(super) fn serves(&self, mime_type: &str) -> bool {
        mime_type == URI_LIST_MIME
            || mime_type == GNOME_FILES_MIME
            || TEXT_MIME_TYPES.contains(&mime_type)
    }

    pub(super) fn representation(&self, mime_type: &str) -> Arc<str> {
        match mime_type {
            URI_LIST_MIME => self.uri_list.clone(),
            GNOME_FILES_MIME => self.gnome.clone(),
            _ => self.text.clone(),
        }
    }
}

/// The picture that follows the pointer while files are dragged.
#[derive(Clone, Debug)]
pub struct DragIcon {
    /// `width * height` pixels of four bytes, red first, with straight alpha.
    pub rgba: Vec<u8>,
    /// In pixels; a multiple of `scale`, at most 1024.
    pub width: u32,
    /// In pixels; a multiple of `scale`, at most 1024.
    pub height: u32,
    /// Pixels per logical pixel.
    pub scale: u32,
}

/// Straight RGBA as the premultiplied ARGB8888 (blue first in memory) that shared memory takes.
pub(crate) fn premultiplied_argb(rgba: &[u8], argb: &mut [u8]) {
    for (out, pixel) in argb.chunks_exact_mut(4).zip(rgba.chunks_exact(4)) {
        let alpha = u16::from(pixel[3]);
        let channel = |value: u8| ((u16::from(value) * alpha + 127) / 255) as u8;
        out.copy_from_slice(&[channel(pixel[2]), channel(pixel[1]), channel(pixel[0]), pixel[3]]);
    }
}

/// A drag icon ready to show.
#[derive(Debug)]
pub(crate) struct DragImage {
    pub surface: WlSurface,
    /// Kept so its memory is not reused while the drag lasts.
    pub buffer: Buffer,
}

impl Drop for DragImage {
    fn drop(&mut self) {
        self.surface.destroy();
    }
}

/// A drag this program started and that has not ended.
#[derive(Debug)]
pub(super) struct OutgoingDrag {
    source: WlDataSource,
    payload: FilePayload,
    _image: Option<DragImage>,
}

impl Drop for OutgoingDrag {
    fn drop(&mut self) {
        if self.source.is_alive() {
            self.source.destroy();
        }
    }
}

impl ClipboardState {
    /// Claims the regular clipboard with a file list, on the triggering input serial.
    pub fn claim_files(&self, files: ClipboardFiles, claim: SelectionClaim) -> io::Result<()> {
        let payload = Arc::new(FilePayload::new(&files)?);
        let manager = self
            .manager
            .as_ref()
            .ok_or_else(|| io::Error::new(ErrorKind::Unsupported, "no data device manager"))?;
        let (token, marker) = self.new_source();
        let source = manager.create_data_source(&self.queue_handle, DataSourceData::default());
        source.offer(GNOME_FILES_MIME.to_owned());
        source.offer(URI_LIST_MIME.to_owned());
        for mime in TEXT_MIME_TYPES {
            source.offer(mime.to_owned());
        }
        source.offer(marker.clone());
        self.install_claim(
            ClaimInstall {
                kind: SelectionKind::Regular,
                token,
                marker,
                payload: OwnedPayload::Files(payload),
                target_window: claim.target_window,
                caller_generation: claim.caller_generation,
                protocol: Some(ProtocolSource::Regular(source)),
            },
            claim,
        )
    }

    /// Begins reading the file list on the regular clipboard.
    pub fn begin_load_files(
        &self,
        options: TransferOptions,
    ) -> Result<RegularTransferHandle, super::ClipboardError> {
        self.begin_load_typed(
            options,
            SelectionKind::Regular,
            ReadPreference::Files,
            ErrorMode::Typed,
        )
        .map(|slot| RegularTransferHandle { slot })
    }

    /// Starts dragging `files` from `origin`, a surface of `window` on which a pointer button is
    /// held down.
    pub(crate) fn start_file_drag(
        &self,
        window: WindowId,
        origin: &WlSurface,
        files: &ClipboardFiles,
        image: Option<DragImage>,
    ) -> io::Result<()> {
        let payload = FilePayload::new(files)?;
        let manager = self
            .manager
            .as_ref()
            .ok_or_else(|| io::Error::new(ErrorKind::Unsupported, "no data device manager"))?;
        let (device, serial) = {
            let inner = self.inner.lock().unwrap();
            inner
                .seats
                .iter()
                .filter_map(|seat| {
                    let press = seat.input.pointer?;
                    let pressed =
                        press.origin == InputOrigin::PointerPress && press.window == window;
                    let device = seat.device.clone()?;
                    pressed.then_some((device, press.serial, press.at))
                })
                .max_by_key(|&(.., at)| at)
                .map(|(device, serial, _)| (device, serial))
                .ok_or_else(|| {
                    io::Error::new(ErrorKind::InvalidInput, "no button is held on the window")
                })?
        };

        let source = manager.create_data_source(&self.queue_handle, DataSourceData::default());
        source.offer(URI_LIST_MIME.to_owned());
        for mime in TEXT_MIME_TYPES {
            source.offer(mime.to_owned());
        }
        if source.version() >= 3 {
            source.set_actions(DndAction::Copy | DndAction::Move);
        }
        let surface = image.as_ref().map(|image| image.surface.clone());
        device.start_drag(Some(&source), origin, surface.as_ref(), serial);
        // The image is shown once the surface has its role, which the drag just gave it.
        if let Some(image) = &image {
            if let Err(error) = image.buffer.attach_to(&image.surface) {
                warn!("Failed to show the drag image: {error}");
            }
            image.surface.damage(0, 0, i32::MAX, i32::MAX);
            image.surface.commit();
        }
        *self.drag.lock().unwrap() = Some(OutgoingDrag { source, payload, _image: image });
        flush_queued(self.connection.flush())
    }

    /// Writes the dragged files to whoever they were dropped on. Gives the pipe back when
    /// `source` is not the drag's.
    pub(crate) fn send_drag(
        &self,
        source: &WlDataSource,
        mime_type: &str,
        pipe: WritePipe,
    ) -> Result<(), WritePipe> {
        let drag = self.drag.lock().unwrap();
        let Some(drag) = drag.as_ref().filter(|drag| &drag.source == source) else {
            return Err(pipe);
        };
        if !drag.payload.serves(mime_type) {
            return Ok(());
        }
        let bytes = drag.payload.representation(mime_type);
        let fd = OwnedFd::from(pipe);
        // Off the event loop: the reader may be this very program, or a slow one.
        let spawned = std::thread::Builder::new().name("winit-file-drag".into()).spawn(move || {
            let written = deadline_after(DEFAULT_TOTAL_DEADLINE)
                .and_then(|deadline| write_pipe_bytes(&fd, bytes.as_bytes(), deadline, || false));
            if let Err(error) = written {
                warn!("Failed to send dragged files: {error}");
            }
        });
        if let Err(error) = spawned {
            warn!("Failed to send dragged files: {error}");
        }
        Ok(())
    }

    /// Forgets the drag once it is dropped and read, or cancelled. `false` when `source` is not
    /// the drag's.
    pub(crate) fn end_drag(&self, source: &WlDataSource) -> bool {
        let mut drag = self.drag.lock().unwrap();
        if drag.as_ref().is_some_and(|drag| &drag.source == source) {
            *drag = None;
            let _ = self.connection.flush();
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::ffi::OsStringExt;

    use super::*;

    fn files(cut: bool) -> ClipboardFiles {
        ClipboardFiles {
            paths: vec![
                PathBuf::from("/home/me/informe año.pdf"),
                PathBuf::from(std::ffi::OsString::from_vec(b"/tmp/raw\xff#?%".to_vec())),
            ],
            cut,
        }
    }

    #[test]
    fn a_list_survives_both_forms() {
        for cut in [false, true] {
            let payload = FilePayload::new(&files(cut)).unwrap();
            assert_eq!(ClipboardFiles::parse(&payload.gnome), Some(files(cut)));
            // A plain URI list cannot say that the files were cut.
            assert_eq!(ClipboardFiles::parse(&payload.uri_list), Some(files(false)));
        }
    }

    #[test]
    fn uris_are_escaped() {
        let payload = FilePayload::new(&files(false)).unwrap();
        assert_eq!(
            &*payload.uri_list,
            "file:///home/me/informe%20a%C3%B1o.pdf\r\nfile:///tmp/raw%FF%23%3F%25\r\n"
        );
        assert!(payload.gnome.starts_with("copy\nfile://"));
    }

    #[test]
    fn each_type_gets_its_form() {
        let payload = FilePayload::new(&files(true)).unwrap();
        assert!(payload.representation(GNOME_FILES_MIME).starts_with("cut\n"));
        assert!(payload.representation(URI_LIST_MIME).ends_with("\r\n"));
        assert!(payload.representation("text/plain").starts_with("/home/me/informe año.pdf\n"));
        assert!(!payload.serves("image/png"));
    }

    #[test]
    fn icons_are_premultiplied_blue_first() {
        let mut argb = [0; 8];
        premultiplied_argb(&[200, 100, 50, 255, 200, 100, 50, 128], &mut argb);
        assert_eq!(argb, [50, 100, 200, 255, 25, 50, 100, 128]);
    }

    #[test]
    fn refuses_empty_relative_and_foreign_lists() {
        assert!(FilePayload::new(&ClipboardFiles { paths: Vec::new(), cut: false }).is_err());
        let relative = ClipboardFiles { paths: vec![PathBuf::from("a")], cut: false };
        assert!(FilePayload::new(&relative).is_err());
        assert_eq!(ClipboardFiles::parse("copy\nhttps://example.com/a"), None);
        assert_eq!(ClipboardFiles::parse("hello"), None);
    }
}
