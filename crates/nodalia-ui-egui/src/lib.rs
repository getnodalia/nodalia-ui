//! Shows a [`nodalia_ui_core`] interface inside an egui [`Ui`].
//!
//! This is how an app moves to Nodalia UI's own core one panel at a time: the panel keeps its place in
//! the egui layout, uses the app's fonts, and takes its turn with the pointer, the keyboard and the
//! screen reader like any widget.
//!
//! egui draws the whole window in every pass, so here the core saves the work of building, laying out
//! and turning into shapes what did not change, but not that of tessellating and drawing it. A renderer
//! that keeps the last frame would save that too.
//!
//! Menus, dialogs and hints of the core are shown over the whole egui window, and while one of them has the
//! keyboard the rest of the window gets no clicks.
//!
//! ```
//! use nodalia_ui_core::{reactive::Signal, view::{column, text}};
//!
//! let name = Signal::new("Ada".to_owned());
//! let mut host = nodalia_ui_egui::Host::new(column([text("Name:"), text(name.clone())]));
//! egui::__run_test_ui(|ui| {
//!     host.show(ui, egui::vec2(200.0, 100.0));
//! });
//! name.set("Grace".to_owned()); // Asks egui for a pass, which repaints one element.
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

use alloc::rc::Rc;
use alloc::sync::Arc;
use std::collections::HashMap;

use egui::epaint::text::{LayoutJob, TextWrapping};
use egui::epaint::{PathStroke, TextShape};
use egui::{
    Color32, Context, CursorIcon, EventFilter, FocusDirection, FontFamily, FontId, Galley, LayerId,
    MouseWheelSource, Order, Sense, Shape, Ui, UiKind, accesskit,
};
use nodalia_ui_core::access::Role;
use nodalia_ui_core::event::{
    Button, Cursor, Event, Key, Modifiers, Pointer, PointerKind, WheelSource,
};
use nodalia_ui_core::geometry::{Point, Rect, Size};
use nodalia_ui_core::scene::{Color, Command, Family, Stroke, TextMeasurer, TextStyle, Wrap};
use nodalia_ui_core::tree::{self, NodeId, Work};
use nodalia_ui_core::view::View;

/// An interface of the core, and where it is on the egui side.
pub struct Host {
    ui: tree::Ui,
    /// What egui is asked to draw, in order.
    drawn: Vec<Drawn>,
    origin: egui::Pos2,
    /// Laid out in every pass. egui forgets it, with everything else, when the fonts or the scale change
    /// or the glyphs are thrown out of the atlas, and then the shapes above point to nothing.
    sentinel: Option<Arc<Galley>>,
    wake: Rc<core::cell::RefCell<Option<Context>>>,
    measurer: Rc<Measurer>,
    pointer_inside: bool,
    /// egui gives a layer the pointer only from the second pass that shows it.
    held_passes: u8,
}

/// The shapes of an element, kept until it is painted again.
struct Drawn {
    id: NodeId,
    revision: u64,
    opacity: f32,
    layer: usize,
    clip: egui::Rect,
    at: egui::Vec2,
    shapes: Vec<Shape>,
}

/// Measures with egui's fonts, in the pass that is running.
#[derive(Default)]
struct Measurer(core::cell::RefCell<Option<Context>>);

impl TextMeasurer for Measurer {
    fn measure(&self, text: &str, style: TextStyle, max_width: f32) -> Size {
        let ctx = self.0.borrow();
        let Some(ctx) = ctx.as_ref() else {
            return Size::ZERO;
        };
        let size = layout(ctx, text, style, max_width).size();
        Size::new(size.x, size.y)
    }
}

/// Text in lines of at most `max_width`.
///
/// It is tried in one line first. Most text fits, and then measuring it, drawing it and resizing what
/// it is in all use the same galley.
fn layout(ctx: &Context, text: &str, style: TextStyle, max_width: f32) -> Arc<Galley> {
    let line = layout_at(ctx, text, style, f32::INFINITY);
    if line.size().x <= max_width || max_width.is_nan() {
        line
    } else {
        layout_at(ctx, text, style, max_width)
    }
}

fn layout_at(ctx: &Context, text: &str, style: TextStyle, max_width: f32) -> Arc<Galley> {
    let size = if style.size.is_finite() {
        style.size.clamp(0.1, 1_000.0)
    } else {
        TextStyle::default().size
    };
    let family = match style.family {
        Family::Body => FontFamily::Proportional,
        Family::Monospace => FontFamily::Monospace,
        Family::Named(name) => FontFamily::Name(name.into()),
    };
    ctx.fonts_mut(|f| {
        // egui panics on a face it does not have.
        let known = f.definitions().families.contains_key(&family);
        let font = FontId::new(
            size,
            if known {
                family
            } else {
                FontFamily::Proportional
            },
        );
        if style.wrap == Wrap::Words {
            return f.layout_delayed_color(text.to_owned(), font, max_width);
        }
        let mut job = LayoutJob::simple_singleline(text.to_owned(), font, Color32::PLACEHOLDER);
        job.wrap = TextWrapping::truncate_at_width(max_width);
        f.layout_job(job)
    })
}

impl Host {
    /// The interface is built now, and laid out when it is first shown.
    pub fn new(view: View) -> Self {
        let measurer = Rc::new(Measurer::default());
        let as_measurer = Rc::<Measurer>::clone(&measurer);
        let ui = tree::Ui::new(view, Size::ZERO, as_measurer);
        let wake = Rc::<core::cell::RefCell<Option<Context>>>::default();
        ui.on_wake({
            let wake = Rc::clone(&wake);
            move || {
                if let Some(ctx) = wake.borrow().as_ref() {
                    ctx.request_repaint();
                }
            }
        });
        Self {
            ui,
            drawn: Vec::new(),
            origin: egui::Pos2::ZERO,
            sentinel: None,
            wake,
            measurer,
            pointer_inside: false,
            held_passes: 0,
        }
    }

    /// What the last [`Self::show`] had to do.
    pub fn work(&self) -> Work {
        self.ui.work()
    }

    /// The interface itself, for tests and tools.
    pub fn core(&self) -> &tree::Ui {
        &self.ui
    }

    /// Show the interface in `size` points of `ui`.
    pub fn show(&mut self, ui: &mut Ui, size: egui::Vec2) -> egui::Response {
        let (id, rect) = ui.allocate_space(size);
        let ctx = ui.ctx().clone();
        // Not while events are handled: egui is running a pass already.
        self.wake.replace(None);

        let fingers = ui.input(|i| i.scroll_source()) == Some(MouseWheelSource::Trackpad);
        self.ui.set_fingers(fingers);
        self.ui
            .set_bounce(ui.style().spacing.scroll.kinetic.rubber_band);
        let outer = |s: &egui::UiStack| s.kind() == Some(UiKind::ScrollArea);
        self.ui.set_outer_scroll(ui.stack().iter().any(outer));
        self.ui.tick(ui.input(|i| i.time));

        // Before egui decides who has the keyboard, so that Tab can go on past the last element.
        let leaving = ui.memory(|m| m.has_focus(id)) && self.keys(ui);
        let response = ui.interact(rect, id, Sense::click_and_drag());
        let over = self.cover(&ctx, id);
        self.pointer(ui, &response, over.as_ref());
        self.requests(ui, id);
        self.sync_focus(ui, &response, leaving);

        self.measurer.0.replace(Some(ctx.clone()));
        let sentinel = layout(&ctx, "Nodalia", TextStyle::default(), f32::INFINITY);
        let same = self
            .sentinel
            .as_ref()
            .is_some_and(|s| Arc::ptr_eq(s, &sentinel));
        if !same {
            self.sentinel = Some(sentinel);
            self.drawn.clear();
            self.ui.invalidate_all();
        }
        self.ui.resize(Size::new(rect.width(), rect.height()));
        let window = ctx.content_rect().translate(-rect.min.to_vec2());
        self.ui.set_overlay_bounds(Rect::new(
            window.min.x,
            window.min.y,
            window.max.x,
            window.max.y,
        ));
        let damage = self.ui.update();
        if !damage.is_empty() || self.origin != rect.min {
            self.origin = rect.min;
            self.rebuild(&ctx);
        }
        self.measurer.0.replace(None);

        // An overlay that opened has the keyboard, whoever had it on the egui side.
        if (self.ui.focus().is_some() || self.ui.is_held()) && !ui.memory(|m| m.has_focus(id)) {
            ui.memory_mut(|m| m.request_focus(id));
        }
        let waiting = self.ui.is_held() && self.held_passes < 3;
        if self.ui.needs_update() || self.ui.wants_frame() || waiting {
            ctx.request_repaint();
        }
        if self.pointer_inside {
            let icon = to_icon(self.ui.cursor());
            if icon != CursorIcon::Default {
                ctx.set_cursor_icon(icon);
            }
        }
        self.draw(ui, rect, overlay_layer(id));
        self.accessibility(ui, id);
        self.wake.replace(Some(ctx));
        response
    }

    fn draw(&self, ui: &Ui, rect: egui::Rect, over: LayerId) {
        let groups = self.drawn.chunk_by(|a, b| {
            // The overlays share a layer.
            a.clip == b.clip && (a.layer == 0) == (b.layer == 0)
        });
        for group in groups {
            let Some(first) = group.first() else { continue };
            let painter = if first.layer > 0 {
                ui.ctx().layer_painter(over).with_clip_rect(first.clip)
            } else if ui.is_rect_visible(rect) {
                let clip = first.clip.intersect(ui.clip_rect());
                ui.painter().with_clip_rect(clip)
            } else {
                continue;
            };
            if painter.clip_rect().is_positive() {
                painter.extend(group.iter().flat_map(|d| d.shapes.iter().cloned()));
            }
        }
    }

    /// While an overlay has the pointer, take it from everything else in the window.
    fn cover(&mut self, ctx: &Context, id: egui::Id) -> Option<egui::Response> {
        // To the end of the press that closed it, or egui would take the release for a click elsewhere.
        let ending =
            self.held_passes > 0 && ctx.input(|i| i.pointer.any_down() || i.pointer.any_released());
        if !self.ui.is_held() && !ending {
            self.held_passes = 0;
            return None;
        }
        self.held_passes = self.held_passes.saturating_add(1);
        let window = ctx.content_rect();
        let layer = overlay_layer(id);
        let area = egui::Area::new(layer.id)
            .order(layer.order)
            .fixed_pos(window.min)
            .constrain(false)
            .fade_in(false);
        let shown = area.show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(window.size(), Sense::hover());
            ui.interact(
                rect,
                egui::Id::unique((layer.id, "cover")),
                Sense::click_and_drag(),
            )
        });
        Some(shown.inner)
    }

    /// Make the shapes of what changed, and move those of what moved.
    fn rebuild(&mut self, ctx: &Context) {
        let origin = self.origin.to_vec2();
        let mut old = core::mem::take(&mut self.drawn).into_iter().peekable();
        // Filled only when the order is not the one before.
        let mut rest: HashMap<NodeId, Drawn> = HashMap::new();
        let mut drawn = Vec::with_capacity(old.len());
        self.ui.replay_all(|placed| {
            let kept = old.next_if(|d| d.id == placed.id).or_else(|| {
                rest.extend(old.by_ref().map(|d| (d.id, d)));
                rest.remove(&placed.id)
            });
            let at = origin + egui::vec2(placed.origin.x, placed.origin.y);
            let shapes = if let Some(mut kept) =
                kept.filter(|d| d.revision == placed.revision && d.opacity == placed.opacity)
            {
                if kept.at != at {
                    for shape in &mut kept.shapes {
                        shape.translate(at - kept.at);
                    }
                }
                kept.shapes
            } else {
                let commands = placed.commands.iter();
                commands
                    .map(|c| to_shape(ctx, c, at, placed.opacity))
                    .collect()
            };
            drawn.push(Drawn {
                id: placed.id,
                revision: placed.revision,
                opacity: placed.opacity,
                layer: placed.layer,
                clip: to_rect(placed.clip).translate(origin),
                at,
                shapes,
            });
        });
        self.drawn = drawn;
    }

    // ---------------------------------------------------------------- input

    fn point(ui: &Ui, rect: egui::Rect, pos: egui::Pos2) -> Point {
        let from_global = ui.ctx().layer_transform_from_global(ui.layer_id());
        let pos = from_global.map_or(pos, |t| t * pos) - rect.min;
        Point::new(pos.x, pos.y)
    }

    fn pointer(&mut self, ui: &Ui, response: &egui::Response, over: Option<&egui::Response>) {
        let either = |f: fn(&egui::Response) -> bool| f(response) || over.is_some_and(f);
        let inside = either(egui::Response::contains_pointer);
        let held = either(egui::Response::is_pointer_button_down_on);
        let events = ui.input(|i| i.events.clone());
        // Pens, their pressure and their tilt come with a later version.
        let kind = if ui.input(|i| i.any_touches()) {
            PointerKind::Touch
        } else {
            PointerKind::Mouse
        };
        let at = |pos| {
            let p = Self::point(ui, response.rect, pos);
            Pointer {
                kind,
                ..Pointer::mouse(p.x, p.y)
            }
        };
        let mut out = Vec::new();
        for event in &events {
            match event {
                egui::Event::PointerMoved(pos) if inside || held => {
                    out.push(Event::PointerMove(at(*pos)));
                }
                egui::Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    ..
                } => {
                    let button = match button {
                        egui::PointerButton::Primary => Button::Primary,
                        egui::PointerButton::Secondary => Button::Secondary,
                        egui::PointerButton::Middle => Button::Middle,
                        _ => continue,
                    };
                    let pointer = at(*pos);
                    if !*pressed {
                        out.push(Event::PointerUp { pointer, button });
                    } else if inside {
                        out.push(Event::PointerDown { pointer, button });
                    }
                }
                egui::Event::PointerGone => out.push(Event::PointerLeave),
                _ => {}
            }
        }
        if self.pointer_inside && !inside && !held {
            out.push(Event::PointerLeave);
        }
        self.pointer_inside = inside || held;
        for event in out {
            let pressed = matches!(event, Event::PointerDown { .. });
            self.ui.event(&event);
            if pressed {
                if self.ui.focus().is_some() || self.ui.is_held() {
                    response.request_focus();
                } else {
                    response.surrender_focus();
                }
            }
        }

        if over.is_some() && self.ui.focus().is_some() {
            response.request_focus();
        }

        let scroll = ui.input(|i| i.smooth_scroll_delta());
        if inside
            && scroll != egui::Vec2::ZERO
            && let Some(pos) = ui.input(|i| i.pointer.latest_pos())
        {
            let event = Event::Wheel {
                position: Self::point(ui, response.rect, pos),
                delta: Point::new(-scroll.x, -scroll.y),
                source: match ui.input(|i| i.scroll_source()) {
                    Some(MouseWheelSource::Trackpad) => WheelSource::Trackpad,
                    Some(MouseWheelSource::Momentum) => WheelSource::Momentum,
                    _ => WheelSource::Wheel,
                },
            };
            if self.ui.event(&event) {
                // Or the panel around would scroll as well.
                ui.input_mut(|i| i.smooth_scroll_delta = egui::Vec2::ZERO);
            }
        }
    }

    /// Returns whether the keyboard went past the last element.
    fn keys(&mut self, ui: &Ui) -> bool {
        let mut left = false;
        for event in ui.input(|i| i.events.clone()) {
            let (key, modifiers) = match event {
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => match to_key(key) {
                    Some(key) => (key, modifiers),
                    None => continue,
                },
                egui::Event::Text(text) => {
                    for c in text.chars().filter(|c| *c != ' ') {
                        self.ui.event(&Event::Key {
                            key: Key::Character(c),
                            modifiers: Modifiers::default(),
                        });
                    }
                    continue;
                }
                _ => continue,
            };
            let tab = key == Key::Tab;
            let used = self.ui.event(&Event::Key {
                key,
                modifiers: Modifiers {
                    shift: modifiers.shift,
                    alt: modifiers.alt,
                    command: modifiers.command,
                },
            });
            if tab && !used {
                left = true;
                let direction = if modifiers.shift {
                    FocusDirection::Previous
                } else {
                    FocusDirection::Next
                };
                ui.memory_mut(|m| m.move_focus(direction));
            }
        }
        left
    }

    fn sync_focus(&mut self, ui: &Ui, response: &egui::Response, leaving: bool) {
        if leaving {
            return;
        }
        let held = self.ui.is_held();
        if !response.has_focus() && !held {
            self.ui.set_focus(None);
            return;
        }
        if self.ui.focus().is_none() && !held {
            // The keyboard came from another widget: to the first element, or to the last.
            let shift = ui.input(|i| i.modifiers.shift);
            self.ui.event(&Event::Key {
                key: Key::Tab,
                modifiers: Modifiers {
                    shift,
                    ..Modifiers::default()
                },
            });
        }
        let inside = held || self.ui.focus().is_some();
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                response.id,
                EventFilter {
                    tab: inside,
                    horizontal_arrows: inside,
                    vertical_arrows: inside,
                    escape: held,
                },
            );
        });
    }

    // ---------------------------------------------------------------- accessibility

    fn accessibility(&self, ui: &Ui, id: egui::Id) {
        let ctx = ui.ctx();
        let on = ctx.accesskit_node_builder(id, |node| node.set_role(accesskit::Role::Group));
        if on.is_none() {
            return;
        }
        for item in self.ui.semantics() {
            let node_id = accessible_id(id, item.id);
            let parent = item.parent.map_or(id, |p| accessible_id(id, p));
            ctx.register_accesskit_parent(node_id, parent);
            let bounds = to_rect(item.bounds).translate(self.origin.to_vec2());
            ctx.accesskit_node_builder(node_id, |node| {
                let role = match item.semantics.role {
                    Role::Group => accesskit::Role::Group,
                    Role::Label => accesskit::Role::Label,
                    Role::Button => accesskit::Role::Button,
                    Role::CheckBox => accesskit::Role::CheckBox,
                    Role::List => accesskit::Role::List,
                    Role::ListItem => accesskit::Role::ListItem,
                    Role::Canvas => accesskit::Role::Canvas,
                    Role::Menu => accesskit::Role::Menu,
                    Role::MenuItem => accesskit::Role::MenuItem,
                    Role::Dialog => accesskit::Role::Dialog,
                };
                if item.semantics.role == Role::Dialog {
                    node.set_modal();
                }
                if !item.enabled {
                    node.set_disabled();
                }
                node.set_role(role);
                node.set_bounds(accesskit::Rect {
                    x0: bounds.min.x.into(),
                    y0: bounds.min.y.into(),
                    x1: bounds.max.x.into(),
                    y1: bounds.max.y.into(),
                });
                match (item.semantics.label, item.semantics.role) {
                    // What a label says is its value: a name would be read twice.
                    (Some(text), Role::Label) => node.set_value(text),
                    (Some(text), _) => node.set_label(text),
                    (None, _) => {}
                }
                if let Some(value) = item.semantics.value {
                    node.set_value(value);
                }
                if let Some(checked) = item.semantics.checked {
                    node.set_toggled(checked.into());
                }
                if let Some((_, count)) = item.semantics.position {
                    node.set_size_of_set(count);
                }
                if item.focusable {
                    node.add_action(accesskit::Action::Focus);
                }
                let pressed = matches!(
                    item.semantics.role,
                    Role::Button | Role::CheckBox | Role::MenuItem
                );
                if pressed && item.enabled {
                    node.add_action(accesskit::Action::Click);
                }
            });
        }
    }

    /// What a screen reader asked of an element.
    fn requests(&mut self, ui: &Ui, id: egui::Id) {
        let asked: Vec<_> = ui.input(|i| {
            let requests = i.events.iter().filter_map(|e| match e {
                egui::Event::AccessKitActionRequest(r) => Some((r.target_node, r.action)),
                _ => None,
            });
            requests.collect()
        });
        if asked.is_empty() {
            return;
        }
        let nodes = self.ui.semantics();
        for (target, action) in asked {
            let found = nodes
                .iter()
                .find(|n| accessible_id(id, n.id).accesskit_id() == target);
            let Some(node) = found else {
                continue;
            };
            match action {
                accesskit::Action::Focus => self.ui.set_focus(Some(node.id)),
                accesskit::Action::Click => self.ui.activate(node.id),
                _ => continue,
            }
            ui.memory_mut(|m| m.request_focus(id));
        }
    }
}

fn overlay_layer(host: egui::Id) -> LayerId {
    LayerId::new(Order::Foreground, egui::Id::unique((host, "overlays")))
}

fn to_icon(cursor: Cursor) -> CursorIcon {
    match cursor {
        Cursor::Default => CursorIcon::Default,
        Cursor::Hand => CursorIcon::PointingHand,
        Cursor::Text => CursorIcon::Text,
        Cursor::Crosshair => CursorIcon::Crosshair,
        Cursor::Grab => CursorIcon::Grab,
        Cursor::Grabbing => CursorIcon::Grabbing,
        Cursor::ResizeHorizontal => CursorIcon::ResizeHorizontal,
        Cursor::ResizeVertical => CursorIcon::ResizeVertical,
    }
}

fn accessible_id(host: egui::Id, node: NodeId) -> egui::Id {
    host.with(node.to_u64())
}

fn to_rect(r: Rect) -> egui::Rect {
    egui::Rect::from_min_max(egui::pos2(r.min.x, r.min.y), egui::pos2(r.max.x, r.max.y))
}

fn to_color(c: Color) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a)
}

fn to_shape(ctx: &Context, command: &Command, by: egui::Vec2, opacity: f32) -> Shape {
    let to_color = |c: Color| to_color(c).gamma_multiply(opacity);
    let to_stroke = |s: Stroke| egui::Stroke::new(s.width, to_color(s.color));
    match command {
        Command::Rect {
            rect,
            radius,
            fill,
            stroke,
        } => egui::epaint::RectShape::new(
            to_rect(*rect).translate(by),
            *radius,
            to_color(*fill),
            to_stroke(*stroke),
            egui::StrokeKind::Middle,
        )
        .into(),
        Command::Line { points, stroke } => {
            let points = points.iter().map(|p| egui::pos2(p.x, p.y) + by).collect();
            Shape::line(points, PathStroke::from(to_stroke(*stroke)))
        }
        Command::Text {
            rect,
            text,
            style,
            color,
        } => {
            // A little more room than measured, so that rounding never breaks a line that fitted.
            let galley = layout(ctx, text, *style, rect.width() + 0.5);
            let at = egui::pos2(rect.min.x, rect.min.y) + by;
            TextShape::new(at, galley, to_color(*color)).into()
        }
    }
}

fn to_key(key: egui::Key) -> Option<Key> {
    Some(match key {
        egui::Key::Tab => Key::Tab,
        egui::Key::Enter => Key::Enter,
        egui::Key::Space => Key::Space,
        egui::Key::Escape => Key::Escape,
        egui::Key::ArrowUp => Key::Up,
        egui::Key::ArrowDown => Key::Down,
        egui::Key::ArrowLeft => Key::Left,
        egui::Key::ArrowRight => Key::Right,
        egui::Key::Home => Key::Home,
        egui::Key::End => Key::End,
        egui::Key::PageUp => Key::PageUp,
        egui::Key::PageDown => Key::PageDown,
        egui::Key::Backspace => Key::Backspace,
        egui::Key::Delete => Key::Delete,
        _ => return None,
    })
}
