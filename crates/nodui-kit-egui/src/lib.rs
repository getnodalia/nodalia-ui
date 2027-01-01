//! Shows a [`nodui_kit_core`] interface inside an egui [`Ui`].
//!
//! This is how an app moves to Nodui's own core one panel at a time: the panel keeps its place in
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
//! use nodui_kit_core::{reactive::Signal, view::{column, text}};
//!
//! let name = Signal::new("Ada".to_owned());
//! let mut host = nodui_kit_egui::Host::new(column([text("Name:"), text(name.clone())]));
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

mod pane;
mod ramp;
mod text;

use alloc::rc::{Rc, Weak};
use alloc::sync::Arc;
use core::time::Duration;
use std::collections::HashMap;

use egui::epaint::text::{LayoutJob, TextDirection, TextWrapping};
use egui::epaint::{PathStroke, TextShape};
use egui::output::{IMEOutput, IMESurroundingText, ImeChangeCause};
use egui::{
    Color32, Context, CursorIcon, EventFilter, FocusDirection, FontFamily, FontId, Galley,
    ImeEvent, LayerId, MouseWheelSource, Order, Sense, Shape, Ui, UiKind, accesskit,
};
use nodui_kit_core::access::{Role, SemanticNode, TreeAction};
use nodui_kit_core::event::{
    Button, Cursor, Event, Ime, Key, Modifiers, Pointer, PointerKind, WheelSource,
};
use nodui_kit_core::geometry::{Point, Rect, Size};
use nodui_kit_core::scene::{
    self, Align, Bitmap, Color, Command, Direction, Family, Paragraph, Span, Stroke, TextMeasurer,
    TextStyle, Wrap,
};
use nodui_kit_core::text::TextLayout;
use nodui_kit_core::tree::{self, Blink, NodeId, Work};
use nodui_kit_core::view::View;

pub use crate::pane::{Pane, PanePlace, PaneShown, Room};
use crate::text::Shaped;
pub use crate::text::lines_of;

/// An interface of the core, and where it is on the egui side.
pub struct Host {
    ui: tree::Ui,
    /// What egui is asked to draw, in order.
    drawn: Vec<Drawn>,
    pictures: Pictures,
    origin: egui::Pos2,
    /// Laid out in every pass. egui forgets it, with everything else, when the fonts or the scale change
    /// or the glyphs are thrown out of the atlas, and then the shapes above point to nothing.
    sentinel: Option<Arc<Galley>>,
    wake: Rc<core::cell::RefCell<Option<Context>>>,
    measurer: Rc<Measurer>,
    pointer_inside: bool,
    window_focused: bool,
    /// egui gives a layer the pointer only from the second pass that shows it.
    held_passes: u8,
    /// The text the input method writes in, and how many there were. The system is told when it is another.
    writing: (Option<NodeId>, u64),
    keeps_tab: bool,
    keeps_arrows: bool,
}

/// The shapes of an element, kept until it is painted again.
struct Drawn {
    id: NodeId,
    revision: u64,
    opacity: f32,
    layer: usize,
    clip: egui::Rect,
    at: egui::Vec2,
    /// Each with what it is cut to, where it is cut to less than the element.
    shapes: Vec<(Shape, Option<egui::Rect>)>,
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

    fn shape(&self, text: &str, style: TextStyle, max_width: f32) -> Rc<dyn TextLayout> {
        let ctx = self.0.borrow();
        let Some(ctx) = ctx.as_ref() else {
            // Never shown: it is laid out again before that, with the fonts.
            return nodui_kit_core::scene::FixedMeasurer.shape(text, style, max_width);
        };
        Rc::new(ctx.fonts_mut(|f| {
            let font = to_font(f, style);
            let row_height = f.row_height(&font);
            let text = text.to_owned();
            let mut job = if style.wrap == Wrap::Words {
                LayoutJob::simple(text, font, Color32::PLACEHOLDER, max_width)
            } else {
                LayoutJob::simple_singleline(text, font, Color32::PLACEHOLDER)
            };
            // The caret goes after the spaces that were just written.
            job.keep_trailing_whitespace = true;
            Shaped::new(f.layout_job(job), row_height)
        }))
    }

    fn lay_spans(
        &self,
        spans: &[Span<'_>],
        wrap_width: f32,
        align: Align,
        direction: Direction,
    ) -> Rc<dyn TextLayout> {
        let ctx = self.0.borrow();
        let Some(ctx) = ctx.as_ref() else {
            return nodui_kit_core::scene::FixedMeasurer
                .lay_spans(spans, wrap_width, align, direction);
        };
        Rc::new(ctx.fonts_mut(|f| {
            let mut job = LayoutJob::default();
            job.wrap.max_width = wrap_width;
            job.direction = to_direction(direction);
            job.halign = to_align(align);
            let mut row_height = 0.0_f32;
            for span in spans {
                let font = face_font(f, span.face, span.size);
                row_height = row_height.max(f.row_height(&font));
                let color = to_color(span.color);
                let line = |on| {
                    if on {
                        egui::Stroke::new(1.0, color)
                    } else {
                        egui::Stroke::NONE
                    }
                };
                job.append(
                    span.text,
                    0.0,
                    egui::TextFormat {
                        font_id: font,
                        color,
                        underline: line(span.underline),
                        strikethrough: line(span.strike),
                        ..Default::default()
                    },
                );
            }
            Shaped::new(f.layout_job(job), row_height)
        }))
    }

    fn lay(&self, paragraph: &Paragraph<'_>) -> Rc<dyn TextLayout> {
        let ctx = self.0.borrow();
        let Some(ctx) = ctx.as_ref() else {
            return nodui_kit_core::scene::FixedMeasurer.lay(paragraph);
        };
        Rc::new(ctx.fonts_mut(|f| {
            let font = face_font(f, paragraph.face, paragraph.size);
            let row_height = f.row_height(&font);
            let mut job = LayoutJob::simple(
                paragraph.text.to_owned(),
                font,
                Color32::PLACEHOLDER,
                paragraph.wrap_width,
            );
            job.direction = to_direction(paragraph.direction);
            job.halign = to_align(paragraph.align);
            job.halign_min_is_start = false;
            Shaped::new(f.layout_job(job), row_height)
        }))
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

fn to_direction(direction: Direction) -> TextDirection {
    match direction {
        Direction::Auto => TextDirection::Auto,
        Direction::LeftToRight => TextDirection::LeftToRight,
        Direction::RightToLeft => TextDirection::RightToLeft,
    }
}

fn to_align(align: Align) -> egui::Align {
    match align {
        Align::Start => egui::Align::LEFT,
        Align::Center => egui::Align::Center,
        Align::End => egui::Align::RIGHT,
    }
}

/// The number [`Command::Picture`] knows a texture of egui's by.
pub fn picture_of(texture: egui::TextureId) -> u64 {
    match texture {
        egui::TextureId::Managed(n) => n & !USER_TEXTURE,
        egui::TextureId::User(n) => n | USER_TEXTURE,
    }
}

/// The bit that tells a texture the app registered from one egui manages.
const USER_TEXTURE: u64 = 1 << 63;

fn texture_of(picture: u64) -> egui::TextureId {
    if picture & USER_TEXTURE == 0 {
        egui::TextureId::Managed(picture)
    } else {
        egui::TextureId::User(picture & !USER_TEXTURE)
    }
}

fn to_font(fonts: &egui::epaint::text::FontsView<'_>, style: TextStyle) -> FontId {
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
    // egui panics on a face it does not have.
    let known = fonts.definitions().families.contains_key(&family);
    let family = if known {
        family
    } else {
        FontFamily::Proportional
    };
    FontId::new(size, family)
}

/// The face named `face`, or the interface's where egui has none of that name.
fn face_font(fonts: &egui::epaint::text::FontsView<'_>, face: &str, size: f32) -> FontId {
    let size = if size.is_finite() {
        size.clamp(0.1, 1_000.0)
    } else {
        TextStyle::default().size
    };
    let family = FontFamily::Name(face.into());
    if fonts.definitions().families.contains_key(&family) {
        FontId::new(size, family)
    } else {
        FontId::proportional(size)
    }
}

fn layout_at(ctx: &Context, text: &str, style: TextStyle, max_width: f32) -> Arc<Galley> {
    ctx.fonts_mut(|f| {
        let font = to_font(f, style);
        if style.wrap == Wrap::Words {
            return f.layout_delayed_color(text.to_owned(), font, max_width);
        }
        let mut job = LayoutJob::simple_singleline(text.to_owned(), font, Color32::PLACEHOLDER);
        job.wrap = TextWrapping::truncate_at_width(max_width);
        f.layout_job(job)
    })
}

/// Drawing with the kit where a tree of elements does not fit, such as a sheet that reads a whole
/// document as it draws. It is drawn again in every pass. Keep one for as long as what it draws.
#[derive(Default)]
pub struct Sketch {
    measurer: Rc<Measurer>,
    pictures: Pictures,
}

impl Sketch {
    /// Draw what `draw` asks for with `painter`, in the coordinates of its screen and within its clip.
    pub fn paint(&mut self, painter: &egui::Painter, draw: impl FnOnce(&mut scene::Painter)) {
        let ctx = painter.ctx().clone();
        *self.measurer.0.borrow_mut() = Some(ctx.clone());
        let measurer: Rc<dyn TextMeasurer> = Rc::<Measurer>::clone(&self.measurer);
        let mut kit = scene::Painter::measured_by(measurer);
        draw(&mut kit);
        for command in kit.into_commands() {
            let shape = to_shape(&ctx, &mut self.pictures, &command, egui::Vec2::ZERO, 1.0);
            match command {
                Command::Clipped { to, .. } => painter
                    .with_clip_rect(painter.clip_rect().intersect(to_rect(to)))
                    .add(shape),
                _ => painter.add(shape),
            };
        }
        self.pictures.forget_dropped();
    }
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
            pictures: Pictures::default(),
            origin: egui::Pos2::ZERO,
            sentinel: None,
            wake,
            measurer,
            pointer_inside: false,
            window_focused: false,
            held_passes: 0,
            writing: (None, 0),
            keeps_tab: false,
            keeps_arrows: false,
        }
    }

    /// Whether a Tab that nothing in it uses leaves the keyboard here, for the app to do something else
    /// with it.
    pub fn keep_tab(&mut self, on: bool) {
        self.keeps_tab = on;
    }

    /// Whether an arrow that nothing in it uses leaves the keyboard here, as where somebody writes.
    pub fn keep_arrows(&mut self, on: bool) {
        self.keeps_arrows = on;
    }

    /// What the last [`Self::show`] had to do.
    pub fn work(&self) -> Work {
        self.ui.work()
    }

    /// The interface itself, for tests and tools.
    pub fn core(&self) -> &tree::Ui {
        &self.ui
    }

    /// Show the interface in `size` points of `ui`. A squeezed panel can come out smaller than its
    /// margins: a size below zero is no room, as in the core.
    pub fn show(&mut self, ui: &mut Ui, size: egui::Vec2) -> egui::Response {
        let (id, rect) = ui.allocate_space(size.max(egui::Vec2::ZERO));
        self.show_at(ui, id, rect)
    }

    /// [`Host::show`] under an `id` of the app's choosing, for an interface that moves between
    /// layouts and must keep the keyboard, or that the app asks for it by name. No other widget
    /// may use the same `id` in the same pass.
    pub fn show_as(&mut self, ui: &mut Ui, id: egui::Id, size: egui::Vec2) -> egui::Response {
        let (_, rect) = ui.allocate_space(size.max(egui::Vec2::ZERO));
        self.show_at(ui, id, rect)
    }

    /// How tall the interface wants to be `width` wide, with the fonts of `ui`, so an app can ask
    /// before it gives it that much in [`Host::show`].
    pub fn natural_height(&mut self, ui: &Ui, width: f32) -> f32 {
        self.measurer.0.replace(Some(ui.ctx().clone()));
        let height = self.ui.natural_height(width);
        self.measurer.0.replace(None);
        height
    }

    fn show_at(&mut self, ui: &Ui, id: egui::Id, rect: egui::Rect) -> egui::Response {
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

        let apple = ctx.os() == egui::os::OperatingSystem::Mac;
        self.ui.set_apple_keys(apple);
        let turned = self.ui.set_usable(ui.is_enabled());
        let caret = ui.visuals().text_cursor.clone();
        // In a window without the keyboard it says that nobody can write there.
        let blinks = caret.blink && ui.input(|i| i.focused);
        self.ui.set_blink(blinks.then(|| Blink {
            on: caret.on_duration.into(),
            off: caret.off_duration.into(),
        }));

        // Events need it as well: where a caret goes depends on the fonts.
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
        let moved = self.origin != rect.min;
        self.origin = rect.min;
        // Whether it can have the keyboard is asked below, and it keeps none it cannot have.
        if turned || ui.input(|input| !input.events.is_empty()) {
            self.ui.prepare_input();
        }

        // Before egui decides who has the keyboard, so that Tab can go on past the last element.
        let leaving = ui.memory(|m| m.has_focus(id)) && {
            // The app gave it since the last pass, and these keys are already for it.
            self.receive_keyboard(ui);
            self.keys(ui)
        };
        // Tab passes by one in which nothing can have it. What is held needs it for Escape.
        let sense = if self.ui.can_have_keyboard() || self.ui.is_held() {
            Sense::click_and_drag()
        } else {
            Sense::CLICK | Sense::DRAG
        };
        let response = ui.interact(rect, id, sense);
        let over = self.cover(&ctx, id);
        self.pointer(ui, &response, over.as_ref());
        self.requests(ui, id);
        self.sync_focus(ui, &response, leaving);

        let damage = self.ui.update();
        if !damage.is_empty() || moved {
            self.rebuild(&ctx);
        }
        self.measurer.0.replace(None);

        // An overlay that opened has the keyboard, whoever had it on the egui side.
        if (self.ui.focus().is_some() || self.ui.is_held()) && !ui.memory(|m| m.has_focus(id)) {
            ui.memory_mut(|m| m.request_focus(id));
        }
        self.ask_for_frames(&ctx);
        if let Some(copied) = self.ui.take_copied() {
            ctx.copy_text(copied);
        }
        if self.ui.take_drops_composition() {
            ui.memory_mut(egui::Memory::interrupt_ime);
        }
        self.input_method(ui, id);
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

    /// Ask egui to come back when something is to move.
    fn ask_for_frames(&self, ctx: &Context) {
        let waiting = self.ui.is_held() && self.held_passes < 3;
        if self.ui.needs_update() || self.ui.wants_frame() || waiting {
            ctx.request_repaint();
        } else if let Some(wait) = self.ui.next_frame()
            && let Ok(wait) = Duration::try_from_secs_f64(wait)
        {
            ctx.request_repaint_after(wait);
        }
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
                for (shape, to) in group.iter().flat_map(|d| &d.shapes) {
                    match to {
                        Some(to) => painter.with_clip_rect(*to).add(shape.clone()),
                        None => painter.add(shape.clone()),
                    };
                }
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
        let pictures = &mut self.pictures;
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
                    for (shape, to) in &mut kept.shapes {
                        shape.translate(at - kept.at);
                        *to = to.map(|to| to.translate(at - kept.at));
                    }
                }
                kept.shapes
            } else {
                let commands = placed.commands.iter();
                commands
                    .map(|c| match c {
                        Command::Clipped { to, command } => (
                            to_shape(ctx, pictures, command, at, placed.opacity),
                            Some(to_rect(*to).translate(at)),
                        ),
                        c => (to_shape(ctx, pictures, c, at, placed.opacity), None),
                    })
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
        self.pictures.forget_dropped();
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
        self.feed(ui, response.rect, (inside, held, inside), |core| {
            if core.focus().is_some() || core.is_held() {
                response.request_focus();
            } else {
                response.surrender_focus();
            }
        });

        if over.is_some() && self.ui.focus().is_some() {
            response.request_focus();
        }

        if inside && self.wheel(ui, response.rect, ui.input(|i| i.smooth_scroll_delta())) {
            // Or the panel around would scroll as well.
            ui.input_mut(|i| i.smooth_scroll_delta = egui::Vec2::ZERO);
        }
    }

    /// Tell the interface at `rect` what the pointer did: whether it is `inside`, whether something
    /// of the interface is `held`, and whether a press now is `pressable`, and so for it.
    fn feed(
        &mut self,
        ui: &Ui,
        rect: egui::Rect,
        (inside, held, pressable): (bool, bool, bool),
        mut pressed_it: impl FnMut(&tree::Ui),
    ) {
        let (events, focused) = ui.input(|i| (i.events.clone(), i.focused));
        // Pens, their pressure and their tilt come with a later version.
        let kind = if ui.input(|i| i.any_touches()) {
            PointerKind::Touch
        } else {
            PointerKind::Mouse
        };
        let held_keys = to_modifiers(ui, ui.input(|i| i.modifiers));
        let at = |pos| {
            let p = Self::point(ui, rect, pos);
            Pointer {
                kind,
                modifiers: held_keys,
                ..Pointer::mouse(p.x, p.y)
            }
        };
        let mut out = Vec::new();
        // Some integrations only update RawInput::focused. Cancel once on
        // the falling edge, before a delayed release. Preserve the order of
        // explicit focus events and accept fresh presses on unfocused panels.
        if self.window_focused
            && !focused
            && !events
                .iter()
                .any(|e| matches!(e, egui::Event::WindowFocused(false)))
        {
            out.push(Event::PointerCancel);
        }
        self.window_focused = focused;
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
                    } else if pressable {
                        out.push(Event::PointerDown { pointer, button });
                    }
                }
                egui::Event::PointerGone => out.push(Event::PointerLeave),
                // It ends a drag of egui's as well.
                egui::Event::Key {
                    key: egui::Key::Escape,
                    pressed: true,
                    ..
                } if self.ui.has_pointer() => out.push(Event::PointerCancel),
                // The window can lose focus and regain it in the same pass.
                // Cancel in order, before a stale release can reach the control.
                egui::Event::WindowFocused(false) => out.push(Event::PointerCancel),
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
                pressed_it(&self.ui);
            }
        }
    }

    /// Scroll by `delta` what the pointer is over in the interface at `rect`. Returns whether
    /// something moved, or held it.
    fn wheel(&mut self, ui: &Ui, rect: egui::Rect, delta: egui::Vec2) -> bool {
        let Some(pos) = ui.input(|i| i.pointer.latest_pos()) else {
            return false;
        };
        delta != egui::Vec2::ZERO
            && self.ui.event(&Event::Wheel {
                position: Self::point(ui, rect, pos),
                delta: Point::new(-delta.x, -delta.y),
                source: match ui.input(|i| i.scroll_source()) {
                    Some(MouseWheelSource::Trackpad) => WheelSource::Trackpad,
                    Some(MouseWheelSource::Momentum) => WheelSource::Momentum,
                    _ => WheelSource::Wheel,
                },
            })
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
                } => match to_key(key, modifiers) {
                    Some(key) => (key, modifiers),
                    None => continue,
                },
                egui::Event::Text(text) => {
                    let event = Event::Text(text);
                    if !self.ui.event(&event)
                        && let Event::Text(text) = event
                    {
                        // Nobody writes, so they are for whoever goes by letters, as menus do.
                        for c in text.chars().filter(|c| *c != ' ') {
                            self.ui.event(&Event::Key {
                                key: Key::Character(c),
                                modifiers: Modifiers::default(),
                            });
                        }
                    }
                    continue;
                }
                egui::Event::Copy => {
                    self.ui.event(&Event::Copy);
                    continue;
                }
                egui::Event::Cut => {
                    self.ui.event(&Event::Cut);
                    continue;
                }
                egui::Event::Paste(text) => {
                    self.ui.event(&Event::Paste(text));
                    continue;
                }
                egui::Event::Ime(event) => {
                    if let Some(event) = self.to_ime(event) {
                        self.ui.event(&Event::Ime(event));
                    }
                    continue;
                }
                _ => continue,
            };
            let tab = key == Key::Tab;
            let way = match key {
                _ if modifiers.any() => None,
                Key::Up => Some(FocusDirection::Up),
                Key::Down => Some(FocusDirection::Down),
                Key::Left => Some(FocusDirection::Left),
                Key::Right => Some(FocusDirection::Right),
                _ => None,
            };
            let used = self.ui.event(&Event::Key {
                key,
                modifiers: to_modifiers(ui, modifiers),
            });
            if let Some(way) = way.filter(|_| !used && !self.keeps_arrows) {
                // What is there does nothing with it, so it goes the way it points, as from a control of
                // egui's.
                ui.memory_mut(|m| m.move_focus(way));
            }
            if tab && !used && !self.keeps_tab {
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

    fn to_ime(&self, event: ImeEvent) -> Option<Ime> {
        Some(match event {
            ImeEvent::Preedit {
                text,
                active_range_chars,
            } => {
                let byte = |index| {
                    let start = text.char_indices().nth(index);
                    start.map_or(text.len(), |(i, _)| i)
                };
                let active = active_range_chars.map(|r| byte(r.start)..byte(r.end));
                Ime::Compose { text, active }
            }
            ImeEvent::Commit(text) => Ime::Commit(text),
            ImeEvent::DeleteSurroundingBytes {
                before_bytes,
                after_bytes,
            } => Ime::DeleteAround {
                before: before_bytes,
                after: after_bytes,
            },
            ImeEvent::DeleteSurrounding {
                before_chars,
                after_chars,
            } => {
                let input = self.ui.text_input()?;
                let range = input.selection.range();
                let before = input.text.get(..range.start)?.chars().rev();
                let after = input.text.get(range.end..)?.chars();
                Ime::DeleteAround {
                    before: before.take(before_chars).map(char::len_utf8).sum(),
                    after: after.take(after_chars).map(char::len_utf8).sum(),
                }
            }
            #[expect(deprecated)]
            ImeEvent::Enabled | ImeEvent::Disabled => return None,
        })
    }

    /// Tell the system where the person writes, and what is around the caret.
    fn input_method(&mut self, ui: &Ui, id: egui::Id) {
        let input = self.ui.text_input().filter(|input| !input.read_only);
        let owner = input.as_ref().and_then(|input| input.id);
        if self.writing.0 != owner {
            self.writing = (owner, self.writing.1.wrapping_add(1));
        }
        let Some(input) = input else { return };
        if !ui.memory(|m| m.owns_ime_events(id)) {
            return;
        }
        let to_global = ui.ctx().layer_transform_to_global(ui.layer_id());
        let place = |r: Rect| {
            let r = to_rect(r).translate(self.origin.to_vec2());
            to_global.map_or(r, |t| t * r)
        };
        let mut output = IMEOutput::new(
            id,
            self.writing.1,
            egui::IMEPurpose::Normal,
            place(input.bounds),
            place(input.caret),
        );
        output.surrounding_text = IMESurroundingText::from_text(
            &input.text,
            input.selection.head.index,
            input.selection.anchor.index,
            None,
        );
        if input.by_input_method {
            output.change_cause = ImeChangeCause::InputMethod;
        }
        ui.output_mut(|o| o.ime = Some(output));
    }

    fn sync_focus(&mut self, ui: &Ui, response: &egui::Response, leaving: bool) {
        if leaving {
            return;
        }
        let held = self.ui.is_held();
        // `has_focus` says no in a window in the background, where the keyboard only waits.
        if !ui.memory(|m| m.has_focus(response.id)) && !held {
            // egui takes the keyboard with that key, which here may mean something else than leaving.
            let escape = |i: &egui::InputState| i.key_pressed(egui::Key::Escape);
            if self.ui.focus().is_some() && ui.input(escape) {
                self.ui.event(&Event::Key {
                    key: Key::Escape,
                    modifiers: Modifiers::default(),
                });
            }
            self.ui.set_focus(None);
            return;
        }
        self.receive_keyboard(ui);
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

    /// The keyboard came from another widget: to the first element, or to the last.
    fn receive_keyboard(&mut self, ui: &Ui) {
        if self.ui.focus().is_some() || self.ui.is_held() {
            return;
        }
        let shift = ui.input(|i| i.modifiers.shift);
        self.ui.event(&Event::Key {
            key: Key::Tab,
            modifiers: Modifiers {
                shift,
                ..Modifiers::default()
            },
        });
    }

    // ---------------------------------------------------------------- accessibility

    fn accessibility(&self, ui: &Ui, id: egui::Id) {
        let ctx = ui.ctx();
        let on = ctx.accesskit_node_builder(id, |node| node.set_role(accesskit::Role::Group));
        if on.is_none() {
            return;
        }
        let nodes = self.ui.semantics();
        let names = Names::new(id, &nodes, self.ui.size());
        for item in nodes {
            let node_id = names.of(item.id);
            let parent = item.parent.map_or(id, |p| names.of(p));
            if node_id != id {
                ctx.register_accesskit_parent(node_id, parent);
            }
            if matches!(item.semantics.role, Role::TreeItem { selected: true, .. }) {
                ctx.accesskit_node_builder(parent, |node| {
                    node.set_active_descendant(node_id.accesskit_id());
                });
            }
            let bounds = to_rect(item.bounds).translate(self.origin.to_vec2());
            ctx.accesskit_node_builder(node_id, |node| {
                let role = match item.semantics.role {
                    Role::Group => accesskit::Role::Group,
                    Role::Label => accesskit::Role::Label,
                    Role::Button => accesskit::Role::Button,
                    Role::CheckBox => accesskit::Role::CheckBox,
                    Role::RadioButton => accesskit::Role::RadioButton,
                    Role::Tab => accesskit::Role::Tab,
                    Role::Slider => accesskit::Role::Slider,
                    Role::SpinButton => accesskit::Role::SpinButton,
                    Role::Image => accesskit::Role::Image,
                    Role::List => accesskit::Role::List,
                    Role::ListItem => accesskit::Role::ListItem,
                    Role::Tree => accesskit::Role::Tree,
                    Role::TreeItem {
                        level,
                        expanded,
                        selected,
                    } => {
                        node.set_level(level);
                        node.set_selected(selected);
                        if let Some(open) = expanded {
                            node.set_expanded(open);
                            if item.enabled {
                                node.add_action(if open {
                                    accesskit::Action::Collapse
                                } else {
                                    accesskit::Action::Expand
                                });
                            }
                        }
                        if item.enabled {
                            node.add_action(accesskit::Action::Focus);
                            node.add_action(accesskit::Action::Click);
                        }
                        accesskit::Role::TreeItem
                    }
                    Role::Canvas => accesskit::Role::Canvas,
                    Role::Menu => accesskit::Role::Menu,
                    Role::MenuItem => accesskit::Role::MenuItem,
                    Role::Dialog => accesskit::Role::Dialog,
                    Role::TextField => accesskit::Role::TextInput,
                    Role::TextArea => accesskit::Role::MultilineTextInput,
                    Role::PasswordField => accesskit::Role::PasswordInput,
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
                match (item.semantics.checked, item.semantics.role) {
                    (Some(chosen), Role::ListItem) => node.set_selected(chosen),
                    (Some(checked), _) => node.set_toggled(checked.into()),
                    (None, _) => {}
                }
                if let Some((index, count)) = item.semantics.position {
                    if matches!(item.semantics.role, Role::TreeItem { .. }) {
                        node.set_position_in_set(index);
                    } else {
                        node.set_size_of_set(count);
                    }
                }
                let writes = matches!(
                    item.semantics.role,
                    Role::TextField | Role::TextArea | Role::PasswordField
                );
                if writes && item.semantics.read_only {
                    node.set_read_only();
                } else if writes && item.enabled {
                    node.add_action(accesskit::Action::SetValue);
                    node.add_action(accesskit::Action::ReplaceSelectedText);
                }
                if item.focusable {
                    node.add_action(accesskit::Action::Focus);
                }
                let pressed = match item.semantics.role {
                    Role::Button
                    | Role::CheckBox
                    | Role::RadioButton
                    | Role::Tab
                    | Role::MenuItem => true,
                    Role::ListItem => item.focusable,
                    _ => false,
                };
                if pressed && item.enabled {
                    node.add_action(accesskit::Action::Click);
                }
            });
        }
        // Its rows go under its node, so only once that has its place under the panel.
        if let Some(input) = self.ui.text_input()
            && let Some(node) = input.id
            && let Some(shaped) = input.layout.as_any().downcast_ref::<Shaped>()
        {
            let at = self.origin + egui::vec2(input.origin.x, input.origin.y);
            text::describe(shaped, ctx, names.of(node), at, input.shown_selection);
        }
    }

    /// What a screen reader asked of an element.
    fn requests(&mut self, ui: &Ui, id: egui::Id) {
        let asked: Vec<_> = ui.input(|i| {
            let requests = i.events.iter().filter_map(|e| match e {
                egui::Event::AccessKitActionRequest(r) => Some((r.clone(), e.clone())),
                _ => None,
            });
            requests.collect()
        });
        if asked.is_empty() {
            return;
        }
        let nodes = self.ui.semantics();
        let names = Names::new(id, &nodes, self.ui.size());
        for (request, event) in asked {
            let own = |n: &&SemanticNode| names.of(n.id).accesskit_id() == request.target_node;
            let Some(node) = nodes.iter().find(own) else {
                continue;
            };
            let value = match request.data {
                Some(accesskit::ActionData::Value(value)) => Some(value.to_string()),
                Some(accesskit::ActionData::NumericValue(value)) => Some(value.to_string()),
                _ => None,
            };
            match (request.action, value) {
                (action, _) if matches!(node.semantics.role, Role::TreeItem { .. }) => {
                    let intent = match action {
                        accesskit::Action::Click | accesskit::Action::Focus => TreeAction::Select,
                        accesskit::Action::Expand => TreeAction::Expand,
                        accesskit::Action::Collapse => TreeAction::Collapse,
                        _ => continue,
                    };
                    if !self.ui.tree_action(node.id, intent) {
                        continue;
                    }
                }
                (accesskit::Action::Focus, _) => self.ui.set_focus(Some(node.id)),
                (accesskit::Action::Click, _) => self.ui.activate(node.id),
                (accesskit::Action::SetValue, Some(text)) => {
                    self.ui.tell(node.id, &Event::SetText(text));
                }
                (accesskit::Action::ReplaceSelectedText, Some(text)) => {
                    self.ui.tell(node.id, &Event::Paste(text));
                }
                (accesskit::Action::SetTextSelection, _) => {
                    // Its places are named after the rows, which only the text with the keyboard has.
                    let input = self.ui.text_input().filter(|i| i.id == Some(node.id));
                    let layout = input.map(|input| input.layout);
                    let shaped = layout.as_ref().and_then(|l| l.as_any().downcast_ref());
                    if let Some(shaped) = shaped
                        && let Some(selection) =
                            text::asked(shaped, ui.ctx(), &event, names.of(node.id))
                    {
                        self.ui.tell(node.id, &Event::Select(selection));
                    }
                }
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

/// What the elements of a host are called in the accessibility tree.
struct Names {
    host: egui::Id,
    /// The control that takes the whole host. It goes by the name of the host, so that a program finds it
    /// where it finds one of egui's, and no group with nothing else in it is read around it.
    whole: Option<NodeId>,
}

impl Names {
    fn new(host: egui::Id, nodes: &[SemanticNode], size: Size) -> Self {
        let takes_all = |n: &&SemanticNode| {
            let left = (n.bounds.min.x, n.bounds.min.y) == (0.0, 0.0);
            left && n.bounds.max.x >= size.width && n.bounds.max.y >= size.height
        };
        let whole = nodes.first().filter(takes_all).map(|n| n.id);
        Self { host, whole }
    }

    fn of(&self, node: NodeId) -> egui::Id {
        if self.whole == Some(node) {
            self.host
        } else {
            self.host.with(node.to_u64())
        }
    }
}

fn to_rect(r: Rect) -> egui::Rect {
    egui::Rect::from_min_max(egui::pos2(r.min.x, r.min.y), egui::pos2(r.max.x, r.max.y))
}

fn to_color(c: Color) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a)
}

/// The textures of the pictures that are shown, one for each bitmap.
#[derive(Default)]
struct Pictures(HashMap<usize, (Weak<Bitmap>, egui::TextureHandle)>);

impl Pictures {
    /// Nothing for a bitmap that egui cannot take.
    fn texture(&mut self, ctx: &Context, bitmap: &Rc<Bitmap>) -> Option<egui::TextureId> {
        // The weak pointer keeps the address from being given to another bitmap while it is here.
        let key = Rc::as_ptr(bitmap) as usize;
        if let Some((_, texture)) = self.0.get(&key) {
            return Some(texture.id());
        }
        let largest = ctx.input(|i| i.max_texture_side);
        let size = [bitmap.width as usize, bitmap.height as usize];
        if !bitmap.is_whole() || size.iter().any(|side| *side > largest) {
            return None;
        }
        let pixels = egui::ColorImage::from_rgba_unmultiplied(size, &bitmap.pixels);
        let texture = ctx.load_texture("nodui-image", pixels, egui::TextureOptions::LINEAR);
        let id = texture.id();
        self.0.insert(key, (Rc::downgrade(bitmap), texture));
        Some(id)
    }

    fn forget_dropped(&mut self) {
        self.0.retain(|_, (bitmap, _)| bitmap.strong_count() > 0);
    }
}

/// The part of a `width` by `height` picture that covers `rect` without being stretched.
fn cover(rect: egui::Rect, width: f32, height: f32) -> egui::Rect {
    let scale = (rect.width() / width).max(rect.height() / height);
    let part = if scale > 0.0 && scale.is_finite() {
        egui::vec2(rect.width() / width, rect.height() / height) / scale
    } else {
        egui::vec2(1.0, 1.0)
    };
    egui::Rect::from_center_size(egui::pos2(0.5, 0.5), part)
}

fn to_shape(
    ctx: &Context,
    pictures: &mut Pictures,
    command: &Command,
    by: egui::Vec2,
    opacity: f32,
) -> Shape {
    let to_color = |c: Color| to_color(c).gamma_multiply(opacity);
    let to_stroke = |s: Stroke| egui::Stroke::new(s.width, to_color(s.color));
    match command {
        Command::Circle {
            center,
            radius,
            fill,
        } => Shape::circle_filled(
            egui::pos2(center.x, center.y) + by,
            *radius,
            to_color(*fill),
        ),
        Command::Ring {
            center,
            radius,
            stroke,
        } => Shape::circle_stroke(
            egui::pos2(center.x, center.y) + by,
            *radius,
            to_stroke(*stroke),
        ),
        Command::Border {
            rect,
            radius,
            stroke,
        } => egui::epaint::RectShape::stroke(
            to_rect(*rect).translate(by),
            *radius,
            to_stroke(*stroke),
            egui::StrokeKind::Inside,
        )
        .into(),
        Command::Polygon { points, fill } => Shape::convex_polygon(
            points.iter().map(|p| egui::pos2(p.x, p.y) + by).collect(),
            to_color(*fill),
            egui::Stroke::NONE,
        ),
        Command::Path {
            points,
            closed,
            fill,
            stroke,
        } => egui::epaint::PathShape {
            points: points.iter().map(|p| egui::pos2(p.x, p.y) + by).collect(),
            closed: *closed,
            fill: to_color(*fill),
            stroke: PathStroke::new(stroke.width, to_color(stroke.color)),
        }
        .into(),
        Command::Triangles {
            points,
            corners,
            fill,
        } => {
            let color = to_color(*fill);
            let mut mesh = egui::Mesh::default();
            for point in points.iter() {
                mesh.colored_vertex(egui::pos2(point.x, point.y) + by, color);
            }
            let there = |corner: &u32| (*corner as usize) < points.len();
            for &[a, b, c] in corners.iter().filter(|three| three.iter().all(there)) {
                mesh.add_triangle(a, b, c);
            }
            Shape::mesh(mesh)
        }
        Command::Ramp {
            rect,
            radius,
            colors,
        } => {
            let feather = 1.0 / ctx.pixels_per_point().max(0.1);
            let rect = to_rect(*rect).translate(by);
            ramp::shape(rect, *radius, colors, opacity, feather)
        }
        Command::Gradient { rect, left, right } => {
            let rect = to_rect(*rect).translate(by);
            let (left, right) = (to_color(*left), to_color(*right));
            let mut mesh = egui::Mesh::default();
            mesh.colored_vertex(rect.left_top(), left);
            mesh.colored_vertex(rect.right_top(), right);
            mesh.colored_vertex(rect.right_bottom(), right);
            mesh.colored_vertex(rect.left_bottom(), left);
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            Shape::mesh(mesh)
        }
        Command::Turned {
            rect,
            angle,
            text,
            style,
            color,
        } => {
            let galley = layout(ctx, text, *style, rect.width() + 0.5);
            let at = egui::pos2(rect.min.x, rect.min.y) + by;
            let mut shape = TextShape::new(at, galley, to_color(*color));
            shape.angle = if angle.is_finite() { *angle } else { 0.0 };
            shape.into()
        }
        // The one that keeps the shapes takes the cut off first, and one is never inside another.
        Command::Clipped { command, .. } => to_shape(ctx, pictures, command, by, opacity),
        Command::Image {
            rect,
            bitmap,
            radius,
        } => {
            let Some(texture) = pictures.texture(ctx, bitmap) else {
                return Shape::Noop;
            };
            let rect = to_rect(*rect).translate(by);
            let part = cover(rect, bitmap.width as f32, bitmap.height as f32);
            let tint = Color32::WHITE.gamma_multiply(opacity);
            egui::epaint::RectShape::filled(rect, *radius, tint)
                .with_texture(texture, part)
                .into()
        }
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
            // Two ends make a segment, which the tessellator lines up with the pixels.
            if let [from, to] = **points {
                return Shape::line_segment(
                    [egui::pos2(from.x, from.y) + by, egui::pos2(to.x, to.y) + by],
                    to_stroke(*stroke),
                );
            }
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
        Command::Laid {
            at,
            angle,
            layout,
            color,
        } => {
            let Some(shaped) = layout.as_any().downcast_ref::<Shaped>() else {
                return Shape::Noop;
            };
            let at = egui::pos2(at.x, at.y) + by;
            let mut text = TextShape::new(at, Arc::clone(&shaped.galley), to_color(*color));
            text.angle = *angle;
            text.into()
        }
        Command::Picture {
            rect,
            picture,
            from,
        } => Shape::image(
            texture_of(*picture),
            to_rect(*rect).translate(by),
            to_rect(*from),
            Color32::WHITE.gamma_multiply(opacity),
        ),
        Command::Shadow {
            rect,
            radius,
            offset,
            blur,
            spread,
            color,
        } => {
            // egui's shadow takes whole points; so does this one here.
            let shadow = egui::epaint::Shadow {
                offset: [offset.x as i8, offset.y as i8],
                blur: *blur as u8,
                spread: *spread as u8,
                color: to_color(*color),
            };
            shadow
                .as_shape(to_rect(*rect).translate(by), *radius)
                .into()
        }
        Command::Recoloured { at, layout, color } => {
            let Some(shaped) = layout.as_any().downcast_ref::<Shaped>() else {
                return Shape::Noop;
            };
            let at = egui::pos2(at.x, at.y) + by;
            let color = to_color(*color);
            TextShape::new(at, Arc::clone(&shaped.galley), color)
                .with_override_text_color(color)
                .into()
        }
        Command::Shaped { at, layout, color } => {
            // The one measurer there is made it, except before the first pass.
            let Some(shaped) = layout.as_any().downcast_ref::<Shaped>() else {
                return Shape::Noop;
            };
            let galley = Arc::clone(&shaped.galley);
            let at = egui::pos2(at.x, at.y) + by - galley.rect.min.to_vec2();
            TextShape::new(at, galley, to_color(*color)).into()
        }
    }
}

fn to_modifiers(ui: &Ui, modifiers: egui::Modifiers) -> Modifiers {
    Modifiers {
        shift: modifiers.shift,
        alt: modifiers.alt,
        command: modifiers.command,
        control: modifiers.ctrl && ui.ctx().os() == egui::os::OperatingSystem::Mac,
    }
}

fn to_key(key: egui::Key, modifiers: egui::Modifiers) -> Option<Key> {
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
        // Those that write come as a text.
        _ if modifiers.command || modifiers.ctrl => {
            let mut name = key.name().chars();
            let letter = name.next().filter(char::is_ascii_alphabetic)?;
            if name.next().is_some() {
                return None;
            }
            Key::Character(letter.to_ascii_lowercase())
        }
        _ => return None,
    })
}

#[cfg(test)]
mod outline_access {
    use super::*;
    use nodui_kit_core::view::{Outline, text};

    #[test]
    fn tree_items_announce_their_level_and_accept_screen_reader_requests() {
        let model = Outline::new(8, [0..6, 1..4], 20.).unwrap();
        let mut host = Host::new(model.named_view(
            "Files",
            |row| format!("row {}", row.index),
            |_| text("icon"),
        ));
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut frame = |request: Option<(accesskit::NodeId, accesskit::Action)>| {
            let events = request
                .into_iter()
                .map(|(target_node, action)| {
                    egui::Event::AccessKitActionRequest(accesskit::ActionRequest {
                        action,
                        target_tree: accesskit::TreeId::ROOT,
                        target_node,
                        data: None,
                    })
                })
                .collect();
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                host.show(ui, egui::vec2(260., 160.));
            });
            out.textures_delta.clear();
            out.platform_output.accesskit_update.unwrap().nodes
        };
        let row = |nodes: &[(accesskit::NodeId, accesskit::Node)], name: &str| {
            nodes
                .iter()
                .find(|(_, n)| n.role() == accesskit::Role::TreeItem && n.label() == Some(name))
                .cloned()
                .unwrap()
        };
        let initial = frame(None);
        let (root, closed) = row(&initial, "row 0");
        assert_eq!(closed.level(), Some(0));
        assert_eq!(closed.position_in_set(), Some(0));
        assert_eq!(closed.is_expanded(), Some(false));
        assert_eq!(closed.is_selected(), Some(true));
        assert!(closed.supports_action(accesskit::Action::Expand));
        assert!(!closed.supports_action(accesskit::Action::Collapse));
        let next = frame(Some((root, accesskit::Action::Expand)));
        let (same, open) = row(&next, "row 0");
        assert_eq!(root, same);
        assert!(open.supports_action(accesskit::Action::Collapse));
        assert_eq!(open.is_expanded(), Some(true));
        let (child, branch) = row(&next, "row 1");
        assert_eq!(branch.level(), Some(1));
        let nested = frame(Some((child, accesskit::Action::Expand)));
        let (leaf, entry) = row(&nested, "row 2");
        assert_eq!(entry.level(), Some(2));
        assert_eq!(entry.is_expanded(), None);
        assert_eq!(entry.position_in_set(), Some(2));
        assert!(!entry.supports_action(accesskit::Action::Expand));
        let selected = frame(Some((leaf, accesskit::Action::Focus)));
        assert_eq!(model.current(), Some(2));
        let tree = selected
            .iter()
            .find(|(_, n)| n.role() == accesskit::Role::Tree)
            .unwrap();
        assert_eq!(tree.1.label(), Some("Files"));
        assert_eq!(tree.1.active_descendant(), Some(leaf));
        assert_eq!(tree.1.size_of_set(), Some(8));
        let folded = frame(Some((root, accesskit::Action::Collapse)));
        assert_eq!(model.current(), Some(0));
        assert!(!folded.iter().any(|(id, _)| *id == leaf));
        frame(Some((leaf, accesskit::Action::Click)));
        assert_eq!(model.current(), Some(0));
    }
}

#[cfg(test)]
mod display_changes {
    use super::*;
    use core::cell::Cell;
    use nodui_kit_core::view::{button, row, text};

    #[test]
    fn switching_away_mid_press_never_activates_a_button_on_return() {
        check_interruption(
            true,
            vec![
                egui::Event::WindowFocused(false),
                egui::Event::WindowFocused(true),
            ],
        );
    }

    #[test]
    fn a_backend_reporting_only_raw_focus_still_cancels_the_press() {
        check_interruption(false, vec![]);
    }

    fn check_interruption(focused: bool, mut events: Vec<egui::Event>) {
        let count = Rc::new(Cell::new(0));
        let calls = Rc::clone(&count);
        let mut host = Host::new(button(
            "Apply",
            move || calls.set(calls.get() + 1),
            |_| text("Apply"),
        ));
        let ctx = egui::Context::default();
        let mut frame = |focused, events| {
            let raw = egui::RawInput {
                focused,
                events,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(320., 120.),
                )),
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| {
                host.show(ui, egui::vec2(160., 50.));
            });
            out.textures_delta.clear();
            host.work()
        };
        let pos = egui::pos2(14., 9.);
        let click = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(true, vec![]);
        frame(true, vec![egui::Event::PointerMoved(pos), click(true)]);
        events.push(click(false));
        frame(focused, events);
        assert_eq!(count.get(), 0, "a release after losing focus is stale");
        // Fresh input is valid even on surfaces without keyboard focus.
        frame(focused, vec![click(true), click(false)]);
        assert_eq!(count.get(), 1, "the next press still works");
        assert_eq!(frame(true, vec![]), Work::default());
    }

    #[test]
    fn a_click_in_the_resize_pass_uses_the_new_split_and_scale() {
        let picked = Rc::new(Cell::new(""));
        let option = |name: &'static str| {
            let selected = Rc::clone(&picked);
            button(name, move || selected.set(name), |_| text(name)).flex(1.)
        };
        let mut host = Host::new(row([option("Left"), option("Right")]));
        let ctx = egui::Context::default();
        let mut frame = |width, scale, events| {
            let mut raw = egui::RawInput {
                events,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(500., 180.),
                )),
                ..Default::default()
            };
            raw.viewports
                .entry(egui::ViewportId::ROOT)
                .or_default()
                .native_pixels_per_point = Some(scale);
            let mut out = ctx.run_ui(raw, |ui| {
                host.show(ui, egui::vec2(width, 60.));
            });
            out.textures_delta.clear();
            host.work()
        };
        let pos = egui::pos2(123., 9.);
        let click = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(360., 1., vec![]);
        frame(360., 1., vec![egui::Event::PointerMoved(pos)]);
        let work = frame(
            168.,
            1.5,
            vec![egui::Event::PointerMoved(pos), click(true), click(false)],
        );
        assert_eq!(picked.get(), "Right");
        assert!(work.laid_out > 0);
        assert_eq!(work.built, 0);
        assert_eq!(frame(168., 1.5, vec![]), Work::default());
        let again = frame(
            360.,
            2.,
            vec![egui::Event::PointerMoved(pos), click(true), click(false)],
        );
        assert_eq!(picked.get(), "Left");
        assert_eq!(again.built, 0);
    }
}

#[cfg(test)]
mod picture_tests {
    use super::*;

    #[test]
    fn a_bitmap_is_uploaded_once_and_forgotten_when_dropped() {
        let ctx = Context::default();
        let mut pictures = Pictures::default();
        let bitmap = |pixels| {
            Rc::new(Bitmap {
                width: 2,
                height: 2,
                pixels: vec![0; pixels],
            })
        };
        assert_eq!(pictures.texture(&ctx, &bitmap(3)), None, "egui would panic");
        let good = bitmap(16);
        let texture = pictures.texture(&ctx, &good);
        assert!(texture.is_some());
        assert_eq!(pictures.texture(&ctx, &good), texture);
        drop(good);
        pictures.forget_dropped();
        assert!(pictures.0.is_empty());
    }

    #[test]
    fn a_picture_is_cut_and_never_stretched() {
        let square = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(10.0, 10.0));
        let part = cover(square, 200.0, 100.0);
        assert_eq!((part.width(), part.height()), (0.5, 1.0));
        let part = cover(square, 100.0, 200.0);
        assert_eq!((part.width(), part.height()), (1.0, 0.5));
        assert!(cover(egui::Rect::ZERO, 2.0, 2.0).is_finite());
    }
}
