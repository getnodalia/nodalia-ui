//! A pen on Wayland, from the compositor's events to the window's: a small compositor in this
//! process sends the strokes a real one would.

#![cfg(all(target_os = "linux", feature = "wayland"))]

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use wayland_protocols::wp::cursor_shape::v1::server::wp_cursor_shape_device_v1::{
    self, WpCursorShapeDeviceV1,
};
use wayland_protocols::wp::cursor_shape::v1::server::wp_cursor_shape_manager_v1::{
    self, WpCursorShapeManagerV1,
};
use wayland_protocols::wp::tablet::zv2::server::zwp_tablet_manager_v2::{self, ZwpTabletManagerV2};
use wayland_protocols::wp::tablet::zv2::server::zwp_tablet_seat_v2::ZwpTabletSeatV2;
use wayland_protocols::wp::tablet::zv2::server::zwp_tablet_tool_v2::{
    ButtonState, Type, ZwpTabletToolV2,
};
use wayland_protocols::wp::tablet::zv2::server::zwp_tablet_v2::ZwpTabletV2;
use wayland_protocols::xdg::shell::server::xdg_surface::{self, XdgSurface};
use wayland_protocols::xdg::shell::server::xdg_toplevel::{self, XdgToplevel};
use wayland_protocols::xdg::shell::server::xdg_wm_base::{self, XdgWmBase};
use wayland_server::backend::{ClientData, ClientId, DisconnectReason};
use wayland_server::protocol::wl_compositor::{self, WlCompositor};
use wayland_server::protocol::wl_pointer::{ButtonState as PointerButtonState, WlPointer};
use wayland_server::protocol::wl_seat::{self, WlSeat};
use wayland_server::protocol::wl_shm::WlShm;
use wayland_server::protocol::wl_shm_pool::{self, WlShmPool};
use wayland_server::protocol::wl_surface::{self, WlSurface};
use wayland_server::{
    Client, DataInit, Dispatch, Display, DisplayHandle, GlobalDispatch, ListeningSocket, New,
    Resource,
};

use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, Pen, PenTool, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::platform::wayland::EventLoopBuilderExtWayland;
use winit::window::{CursorIcon, Window, WindowId};

/// What the window received, without device ids.
#[derive(Debug, Clone, PartialEq)]
enum Seen {
    Entered,
    Pen(Option<Pen>),
    Moved(f64, f64),
    Button(ElementState, MouseButton),
    Left,
}

/// What the compositor learns from the client.
#[derive(Debug, PartialEq)]
enum Request {
    Shape(u32),
    Move(u32),
}

#[derive(Default)]
struct Compositor {
    surfaces: Vec<WlSurface>,
    xdg_surface: Option<XdgSurface>,
    toplevel: Option<XdgToplevel>,
    window: Option<WlSurface>,
    configured: bool,
    acked: bool,
    pointer: Option<WlPointer>,
    tablet_seat: Option<ZwpTabletSeatV2>,
    requests: Vec<Request>,
}

struct Client1;
impl ClientData for Client1 {
    fn initialized(&self, _: ClientId) {}
    fn disconnected(&self, _: ClientId, _: DisconnectReason) {}
}

macro_rules! global {
    ($($interface:ty $(=> $on_bind:expr)?),* $(,)?) => {$(
        impl GlobalDispatch<$interface, ()> for Compositor {
            fn bind(
                _: &mut Self,
                _: &DisplayHandle,
                _: &Client,
                resource: New<$interface>,
                _: &(),
                data_init: &mut DataInit<'_, Self>,
            ) {
                let _resource = data_init.init(resource, ());
                $(($on_bind)(&_resource);)?
            }
        }
    )*};
}
global!(
    WlCompositor, WlShm, XdgWmBase, ZwpTabletManagerV2, WpCursorShapeManagerV1,
    WlSeat => |seat: &WlSeat| seat.capabilities(wl_seat::Capability::Pointer),
);

macro_rules! requests {
    ($($interface:ty => |$state:ident, $resource:ident, $request:ident, $init:ident| $body:block)*) => {$(
        impl Dispatch<$interface, ()> for Compositor {
            #[allow(unused_variables)]
            fn request(
                $state: &mut Self,
                _: &Client,
                $resource: &$interface,
                $request: <$interface as Resource>::Request,
                _: &(),
                _: &DisplayHandle,
                $init: &mut DataInit<'_, Self>,
            ) $body
        }
    )*};
}
requests! {
    WlCompositor => |state, resource, request, init| {
        match request {
            wl_compositor::Request::CreateSurface { id } => {
                let surface = init.init(id, ());
                state.surfaces.push(surface);
            },
            wl_compositor::Request::CreateRegion { id } => { init.init(id, ()); },
            _ => (),
        }
    }
    wayland_server::protocol::wl_region::WlRegion => |state, resource, request, init| {}
    WlSurface => |state, resource, request, init| {
        match request {
            wl_surface::Request::Frame { callback } => { init.init(callback, ()); },
            wl_surface::Request::Commit
                if state.window.as_ref() == Some(resource) && !state.configured =>
            {
                state.configured = true;
                if let Some((toplevel, surface)) = state.toplevel.as_ref().zip(state.xdg_surface.as_ref()) {
                    toplevel.configure(400, 300, Vec::new());
                    surface.configure(1);
                }
            },
            _ => (),
        }
    }
    wayland_server::protocol::wl_callback::WlCallback => |state, resource, request, init| {}
    WlShm => |state, resource, request, init| {
        if let wayland_server::protocol::wl_shm::Request::CreatePool { id, .. } = request {
            init.init(id, ());
        }
    }
    WlShmPool => |state, resource, request, init| {
        if let wl_shm_pool::Request::CreateBuffer { id, .. } = request {
            init.init(id, ());
        }
    }
    wayland_server::protocol::wl_buffer::WlBuffer => |state, resource, request, init| {}
    WlSeat => |state, resource, request, init| {
        if let wl_seat::Request::GetPointer { id } = request {
            state.pointer = Some(init.init(id, ()));
        }
    }
    WlPointer => |state, resource, request, init| {}
    XdgWmBase => |state, resource, request, init| {
        if let xdg_wm_base::Request::GetXdgSurface { id, surface } = request {
            state.window = Some(surface);
            state.xdg_surface = Some(init.init(id, ()));
        }
    }
    XdgSurface => |state, resource, request, init| {
        match request {
            xdg_surface::Request::GetToplevel { id } => state.toplevel = Some(init.init(id, ())),
            xdg_surface::Request::AckConfigure { .. } => state.acked = true,
            _ => (),
        }
    }
    XdgToplevel => |state, resource, request, init| {
        if let xdg_toplevel::Request::Move { serial, .. } = request {
            state.requests.push(Request::Move(serial));
        }
    }
    ZwpTabletManagerV2 => |state, resource, request, init| {
        if let zwp_tablet_manager_v2::Request::GetTabletSeat { tablet_seat, .. } = request {
            state.tablet_seat = Some(init.init(tablet_seat, ()));
        }
    }
    ZwpTabletSeatV2 => |state, resource, request, init| {}
    ZwpTabletV2 => |state, resource, request, init| {}
    ZwpTabletToolV2 => |state, resource, request, init| {}
    WpCursorShapeManagerV1 => |state, resource, request, init| {
        match request {
            wp_cursor_shape_manager_v1::Request::GetPointer { cursor_shape_device, .. } => {
                init.init(cursor_shape_device, false);
            },
            wp_cursor_shape_manager_v1::Request::GetTabletToolV2 { cursor_shape_device, .. } => {
                init.init(cursor_shape_device, true);
            },
            _ => (),
        }
    }
}

/// The user data is whether the device is a tablet tool's.
impl Dispatch<WpCursorShapeDeviceV1, bool> for Compositor {
    fn request(
        state: &mut Self,
        _: &Client,
        _: &WpCursorShapeDeviceV1,
        request: wp_cursor_shape_device_v1::Request,
        of_a_tool: &bool,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let wp_cursor_shape_device_v1::Request::SetShape { shape, .. } = request {
            if *of_a_tool {
                state.requests.push(Request::Shape(shape.into()));
            }
        }
    }
}

struct Server {
    display: Display<Compositor>,
    state: Compositor,
    socket: ListeningSocket,
    client: Option<Client>,
}

impl Server {
    fn new(socket: ListeningSocket) -> Self {
        let display = Display::<Compositor>::new().unwrap();
        let handle = display.handle();
        handle.create_global::<Compositor, WlCompositor, _>(5, ());
        handle.create_global::<Compositor, WlShm, _>(1, ());
        handle.create_global::<Compositor, WlSeat, _>(5, ());
        handle.create_global::<Compositor, XdgWmBase, _>(1, ());
        handle.create_global::<Compositor, ZwpTabletManagerV2, _>(1, ());
        handle.create_global::<Compositor, WpCursorShapeManagerV1, _>(1, ());
        Self { display, state: Compositor::default(), socket, client: None }
    }

    /// Serve the client until `done`.
    fn run_until(&mut self, what: &str, mut done: impl FnMut(&mut Compositor) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            if self.client.is_none() {
                if let Some(stream) = self.socket.accept().unwrap() {
                    let client = self.display.handle().insert_client(stream, Arc::new(Client1));
                    self.client = Some(client.unwrap());
                }
            }
            self.display.dispatch_clients(&mut self.state).unwrap();
            self.display.flush_clients().unwrap();
            if done(&mut self.state) {
                return;
            }
            assert!(Instant::now() < deadline, "the client never did this: {what}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn add_tool(&mut self, kind: Type) -> (ZwpTabletV2, ZwpTabletToolV2) {
        let handle = self.display.handle();
        let client = self.client.clone().unwrap();
        let seat = self.state.tablet_seat.clone().unwrap();
        let tablet = client.create_resource::<ZwpTabletV2, _, Compositor>(&handle, 1, ()).unwrap();
        seat.tablet_added(&tablet);
        tablet.done();
        let tool =
            client.create_resource::<ZwpTabletToolV2, _, Compositor>(&handle, 1, ()).unwrap();
        seat.tool_added(&tool);
        tool._type(kind);
        tool.done();
        (tablet, tool)
    }
}

struct App {
    window: Option<Window>,
    seen: Sender<Seen>,
    done: Receiver<()>,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let attributes = Window::default_attributes().with_cursor(CursorIcon::Crosshair);
        self.window = Some(event_loop.create_window(attributes).unwrap());
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let seen = match event {
            WindowEvent::CursorEntered { .. } => Seen::Entered,
            WindowEvent::CursorLeft { .. } => Seen::Left,
            WindowEvent::CursorMoved { position, .. } => Seen::Moved(position.x, position.y),
            WindowEvent::Pen { pen, .. } => Seen::Pen(pen),
            WindowEvent::MouseInput { state, button, .. } => {
                if state == ElementState::Pressed && button == MouseButton::Right {
                    self.window.as_ref().unwrap().drag_window().unwrap();
                }
                Seen::Button(state, button)
            },
            _ => return,
        };
        let _ = self.seen.send(seen);
        let _ = event_loop;
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.done.try_recv().is_ok() {
            event_loop.exit();
        }
    }
}

fn next(seen: &Receiver<Seen>, server: &mut Server, count: usize) -> Vec<Seen> {
    let mut events = Vec::new();
    server.run_until("send its window's events", |_| {
        events.extend(seen.try_iter());
        events.len() >= count
    });
    events
}

#[test]
fn a_stroke_reaches_the_window_sample_by_sample() {
    let dir = std::env::temp_dir().join(format!("winit-tablet-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::env::set_var("XDG_RUNTIME_DIR", &dir);
    std::env::set_var("WAYLAND_DISPLAY", "winit-tablet-0");
    let mut server = Server::new(ListeningSocket::bind("winit-tablet-0").unwrap());

    let (seen_sender, seen) = channel();
    let (done_sender, done) = channel();
    let client = std::thread::spawn(move || {
        let event_loop = EventLoop::builder().with_wayland().with_any_thread(true).build().unwrap();
        event_loop.run_app(&mut App { window: None, seen: seen_sender, done }).unwrap();
    });

    server.run_until("show a window and ask for tablets", |state| {
        state.acked && state.tablet_seat.is_some() && state.pointer.is_some()
    });
    let window = server.state.window.clone().unwrap();

    // Hover, touch, draw two samples, lift, leave.
    let (tablet, pen) = server.add_tool(Type::Pen);
    pen.proximity_in(10, &tablet, &window);
    pen.motion(20.0, 30.0);
    pen.tilt(15.0, -10.0);
    pen.frame(1);
    pen.down(11);
    pen.pressure(13107);
    pen.frame(2);
    pen.motion(21.5, 31.0);
    pen.pressure(32768);
    pen.frame(3);
    pen.motion(23.0, 32.0);
    pen.pressure(65535);
    pen.frame(4);
    pen.pressure(6554);
    pen.frame(5);
    pen.up();
    pen.frame(6);

    let sample = |in_contact, pressure: Option<f64>| {
        Seen::Pen(Some(Pen {
            tool: PenTool::Tip,
            in_contact,
            pressure,
            tilt: Some((15.0, -10.0)),
            rotation: None,
            barrel: false,
        }))
    };
    let expected = [
        Seen::Entered,
        sample(false, None),
        Seen::Moved(20.0, 30.0),
        sample(true, Some(13107.0 / 65535.0)),
        Seen::Button(ElementState::Pressed, MouseButton::Left),
        sample(true, Some(32768.0 / 65535.0)),
        Seen::Moved(21.5, 31.0),
        sample(true, Some(1.0)),
        Seen::Moved(23.0, 32.0),
        sample(true, Some(6554.0 / 65535.0)),
        sample(false, Some(0.0)),
        Seen::Button(ElementState::Released, MouseButton::Left),
    ];
    assert_eq!(next(&seen, &mut server, expected.len()), expected);

    // The window's cursor is the pen's too.
    let crosshair = wp_cursor_shape_device_v1::Shape::Crosshair as u32;
    server.run_until("give the pen a cursor", |state| {
        state.requests.contains(&Request::Shape(crosshair))
    });

    // The barrel button, and a request that needs its serial.
    pen.button(12, 0x14b, ButtonState::Pressed);
    pen.frame(7);
    server.run_until("move the window with the pen's serial", |state| {
        state.requests.contains(&Request::Move(12))
    });
    // The compositor takes the pen away with the button held.
    pen.proximity_out();
    pen.frame(8);
    let events = next(&seen, &mut server, 6);
    assert!(matches!(events[0], Seen::Pen(Some(Pen { barrel: true, .. }))), "{events:?}");
    assert_eq!(events[1], Seen::Button(ElementState::Pressed, MouseButton::Right));
    assert!(matches!(events[2], Seen::Pen(Some(Pen { barrel: false, .. }))), "{events:?}");
    assert_eq!(
        events[3..],
        [Seen::Button(ElementState::Released, MouseButton::Right), Seen::Pen(None), Seen::Left]
    );

    // The other end of the pen, then a mouse that takes over from it.
    let pointer = server.state.pointer.clone().unwrap();
    pointer.enter(20, &window, 5.0, 5.0);
    pointer.frame();
    assert_eq!(next(&seen, &mut server, 2), [Seen::Entered, Seen::Moved(5.0, 5.0)]);
    let (tablet, eraser) = server.add_tool(Type::Eraser);
    eraser.proximity_in(21, &tablet, &window);
    eraser.motion(50.0, 60.0);
    eraser.frame(9);
    let events = next(&seen, &mut server, 3);
    assert!(matches!(events[1], Seen::Pen(Some(Pen { tool: PenTool::Eraser, .. }))), "{events:?}");
    assert_eq!(events[2], Seen::Moved(50.0, 60.0));
    pointer.motion(10, 6.0, 5.0);
    pointer.frame();
    pointer.button(22, 11, 0x110, PointerButtonState::Pressed);
    pointer.frame();
    assert_eq!(
        next(&seen, &mut server, 3),
        [
            Seen::Pen(None),
            Seen::Moved(6.0, 5.0),
            Seen::Button(ElementState::Pressed, MouseButton::Left)
        ]
    );

    // Unplugged while it is over the window.
    eraser.removed();
    assert_eq!(next(&seen, &mut server, 1), [Seen::Left]);

    done_sender.send(()).unwrap();
    pointer.motion(12, 7.0, 5.0);
    pointer.frame();
    server.run_until("quit", |_| client.is_finished());
    client.join().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}
