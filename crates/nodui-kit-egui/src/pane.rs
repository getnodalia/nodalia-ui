//! A part of an egui window that scrolls up and down, moved by the core: its inertia, its bounce and its bar
//! are those of an interface made with the kit, and what is in it can be anything of egui's.

use egui::emath::GuiRounding as _;
use egui::{
    Color32, Direction, Rangef, Sense, Ui, UiBuilder, UiKind, UiStackInfo, Vec2, lerp, pos2, vec2,
};
use nodui_kit_core::event::Event;
use nodui_kit_core::geometry::{Constraints, Point, Size};
use nodui_kit_core::reactive::Signal;
use nodui_kit_core::tree::{EventCx, LayoutCx, Widget};
use nodui_kit_core::view::{Scroll, ScrollBarStyle, View, scroll_bar};

use crate::Host;

/// How much room a [`Pane`] takes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    /// It is no taller than this, nor than the place it is in.
    pub most: f32,
    /// It is this tall when the place it is in is less, if its contents are.
    pub least: f32,
    /// Whether it is as narrow and as low as its contents where there is room to spare.
    pub shrinks: [bool; 2],
}

impl Default for Room {
    fn default() -> Self {
        Self {
            most: f32::INFINITY,
            least: 64.0,
            shrinks: [true, true],
        }
    }
}

/// What a [`Pane`] showed.
pub struct PaneShown<R> {
    pub inner: R,
    /// Where it is, with its bar.
    pub rect: egui::Rect,
    /// The size of its contents.
    pub content: Vec2,
}

/// How a [`Pane`] is scrolled: how far, of how much, and how much of it is in view.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PanePlace {
    offset: f64,
    content: f64,
    view: f64,
}

/// What moves a [`Pane`], with its bar inside at the right.
struct Body {
    scroll: Scroll,
    /// How tall what it scrolls is.
    height: Signal<f32>,
}

impl Widget for Body {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        let size = constraints.max;
        self.scroll.view.set(size.height.into());
        self.scroll.content.set(self.height.get().into());
        let bar = cx.layout_child(0, Constraints::loose(size));
        cx.place_child(0, Point::new(size.width - bar.width, 0.0));
        size
    }

    fn event(&mut self, cx: &mut EventCx, event: &Event) -> bool {
        // The keys are for what it scrolls.
        !matches!(event, Event::Key { .. }) && self.scroll.event(cx, event, 0.0)
    }
}

/// On its way to what it was asked to show.
struct Glide {
    from: f64,
    to: f64,
    /// When it left and when it gets there.
    time: (f64, f64),
    /// Where it left the scroll. When that is somewhere else the person moved it.
    at: f64,
}

/// Something of egui's that scrolls up and down. Keep one for as long as it is shown.
pub struct Pane {
    host: Host,
    scroll: Scroll,
    height: Signal<f32>,
    bar: Signal<ScrollBarStyle>,
    glide: Option<Glide>,
    /// Where it was. A finger has to be heard before what it is on.
    rect: egui::Rect,
}

impl Pane {
    pub fn new(bar: ScrollBarStyle) -> Self {
        let (moved, height, bar) = (Scroll::default(), Signal::new(0.0), Signal::new(bar));
        let body = Body {
            scroll: moved.clone(),
            height: height.clone(),
        };
        let bar_view = scroll_bar(moved.clone(), bar.clone());
        Self {
            host: Host::new(View::new(body, vec![bar_view])),
            scroll: moved,
            height,
            bar,
            glide: None,
            rect: egui::Rect::NOTHING,
        }
    }

    /// One that goes on where another [was](Self::place).
    pub fn at(bar: ScrollBarStyle, place: PanePlace) -> Self {
        let pane = Self::new(bar);
        pane.height.set(place.content as f32);
        pane.scroll.content.set(place.content);
        pane.scroll.view.set(place.view);
        pane.scroll.offset.set(place.offset);
        pane
    }

    /// How it is scrolled, to go on [from there](Self::at) when it is shown again.
    pub fn place(&self) -> PanePlace {
        PanePlace {
            offset: self.scroll.offset.get(),
            content: self.scroll.content.get(),
            view: self.scroll.view.get(),
        }
    }

    /// How far it is scrolled, to read it or to move it.
    pub fn scroll(&self) -> &Scroll {
        &self.scroll
    }

    /// Another look for its bar.
    pub fn set_bar(&self, style: ScrollBarStyle) {
        if self.bar.get() != style {
            self.bar.set(style);
        }
    }

    /// Show `contents` in the `room` there is in `ui`. `id` is its own among the panes of `ui`.
    pub fn show<R>(
        &mut self,
        ui: &mut Ui,
        id: impl egui::AsIdSalt,
        room: Room,
        contents: impl FnOnce(&mut Ui) -> R,
    ) -> PaneShown<R> {
        let id = ui.make_persistent_id(id);
        let place = ui.available_rect_before_wrap();
        let size = vec2(place.width(), place.height().min(room.most).max(room.least));
        let inner = egui::Rect::from_min_size(place.min, size);
        let finger = self.begin(ui, id);

        let top = inner.min - vec2(0.0, self.scroll.shown() as f32);
        // On whole pixels, or texts would tremble as they move.
        let at = egui::Rect::from_min_size(top, size)
            .round_to_pixels(ui.pixels_per_point())
            .round_ui();
        let stack = UiStackInfo::new(UiKind::ScrollArea);
        let mut content = ui.new_child(UiBuilder::new().ui_stack_info(stack).max_rect(at));
        let clip = ui.clip_rect();
        let rows = inner.y_range().intersection(clip.y_range());
        content.set_clip_rect(egui::Rect::from_x_y_ranges(clip.x_range(), rows));
        let margin = ui.spacing().scroll.content_margin;
        let outer = [0, 1].map(|axis| ui.ctx().replace_scroll_target(axis, None));
        let inner_response = egui::Frame::NONE
            .inner_margin(margin)
            .show(&mut content, contents);
        let used = content.min_size();

        let shrunk = vec2(
            if room.shrinks[0] {
                used.x
            } else {
                size.x.max(used.x)
            },
            if room.shrinks[1] {
                size.y.min(used.y)
            } else {
                size.y
            },
        );
        let rect = egui::Rect::from_min_size(place.min, shrunk);
        self.height.set(used.y);
        self.rect = rect;
        self.reveal(&content, rect);
        for (axis, target) in outer.into_iter().enumerate() {
            ui.ctx().replace_scroll_target(axis, target);
        }
        ui.advance_cursor_after_rect(rect);
        self.end(ui, id, finger);
        PaneShown {
            inner: inner_response.inner,
            rect,
            content: used,
        }
    }

    /// Let time pass. Returns whether a finger on the screen has it.
    fn begin(&mut self, ui: &Ui, id: egui::Id) -> bool {
        self.host.wake.replace(None);
        let over = ui.rect_contains_pointer(self.rect);
        let fingers = ui.input(|i| i.scroll_source()) == Some(egui::MouseWheelSource::Trackpad);
        let core = &mut self.host.ui;
        core.set_fingers(fingers && over);
        core.set_bounce(ui.style().spacing.scroll.kinetic.rubber_band);
        let outer = |s: &egui::UiStack| s.kind() == Some(UiKind::ScrollArea);
        core.set_outer_scroll(ui.stack().iter().any(outer));
        core.set_usable(ui.is_enabled());
        core.tick(ui.input(|i| i.time));
        if let Some(glide) = &mut self.glide {
            let now = ui.input(|i| i.time);
            let (left, there) = glide.time;
            let way = ((now - left) / (there - left)).clamp(0.0, 1.0) as f32;
            // Or the person moved it.
            let goes = self.scroll.offset.get() == glide.at;
            if goes {
                let eased = f64::from(egui::emath::ease_in_ease_out(way));
                self.scroll.scroll_to(lerp(glide.from..=glide.to, eased));
                glide.at = self.scroll.offset.get();
            }
            if !goes || way >= 1.0 {
                self.glide = None;
            }
        }
        // Before the contents, which are over it.
        let touched = ui.input(|i| i.any_touches()) && ui.is_enabled();
        touched
            && ui
                .interact(self.rect, id.with("area"), Sense::DRAG)
                .is_pointer_button_down_on()
    }

    /// Go to what the contents asked to have in view.
    fn reveal(&mut self, content: &Ui, rect: egui::Rect) {
        let ctx = content.ctx();
        ctx.replace_scroll_target(0, None);
        let (by, mut animation) = ctx.take_scroll_delta(1);
        let mut delta = -by;
        if let Some(target) = ctx.replace_scroll_target(1, None) {
            let gap = content.spacing().item_spacing.y;
            animation = target.animation;
            delta += way_to(target.range, target.align, rect.y_range(), gap);
        }
        if delta == 0.0 || !delta.is_finite() {
            return;
        }
        let from = self.scroll.offset.get();
        let end = f64::from((content.min_size().y - rect.height()).max(0.0));
        let to = (from + f64::from(delta)).clamp(0.0, end);
        let now = ctx.input(|i| i.time);
        let Rangef { min, max } = animation.duration;
        let time = (delta.abs() / animation.points_per_second).clamp(min, max);
        let time = (now, now + f64::from(time));
        // It may be asked for in every pass.
        let time = self.glide.as_ref().map_or(time, |glide| glide.time);
        if time.1 <= now {
            self.glide = None;
            self.scroll.scroll_to(to);
        } else if let Some(glide) = &mut self.glide {
            glide.to = to;
        } else {
            self.glide = Some(Glide {
                from,
                to,
                time,
                at: from,
            });
        }
        ctx.request_repaint();
    }

    /// Hear the pointer and draw the bar, over the contents.
    fn end(&mut self, ui: &Ui, id: egui::Id, finger: bool) {
        let ctx = ui.ctx().clone();
        // The bar stays in sight where the place is narrower than what is in it.
        let right = self.rect.right().min(ui.clip_rect().right());
        let seen = egui::Rect::from_min_max(self.rect.min, pos2(right, self.rect.bottom()));
        let host = &mut self.host;
        host.ui
            .resize(Size::new(seen.width().max(0.0), seen.height().max(0.0)));
        let settled = host.ui.update();
        let moves = self.scroll.content.get() > self.scroll.view.get();
        let style = self.bar.get();
        let strip = egui::Rect::from_min_max(
            pos2(right - style.width - style.margin, seen.top()),
            seen.max,
        );
        let on_bar = moves
            && ui
                .interact(strip, id.with("bar"), Sense::click_and_drag())
                .is_pointer_button_down_on();
        let inside = ui.is_enabled() && ui.rect_contains_pointer(seen);
        let held = finger || on_bar;
        host.feed(ui, seen, (inside, held, held), |_| ());
        let wheel = ui.input(|i| i.smooth_scroll_delta()).y;
        if inside && host.wheel(ui, seen, vec2(0.0, wheel)) {
            // Or what is around would scroll as well.
            ui.input_mut(|i| i.smooth_scroll_delta.y = 0.0);
        }
        let damage = host.ui.update();
        if !settled.is_empty() || !damage.is_empty() || host.origin != seen.min {
            host.origin = seen.min;
            host.rebuild(&ctx);
        }
        if self.glide.is_some() {
            ctx.request_repaint();
        }
        host.ask_for_frames(&ctx);
        fade(ui, self.rect, &self.scroll);
        host.draw(ui, seen, ui.layer_id());
        host.wake.replace(Some(ctx));
    }
}

/// What goes on past an edge fades there, as much as the style of `ui` says.
fn fade(ui: &Ui, rect: egui::Rect, scroll: &Scroll) {
    let style = ui.spacing().scroll.fade;
    if style.strength <= 0.0 || style.size <= 0.0 {
        return;
    }
    let ground = ui.stack().bg_color();
    let before = scroll.offset.get();
    let after = scroll.content.get() - scroll.view.get() - before;
    let edges = [
        (before, Direction::TopDown, rect.top()),
        (after, Direction::BottomUp, rect.bottom() - style.size),
    ];
    for (more, direction, top) in edges {
        let much = (more as f32 / style.size).clamp(0.0, 1.0) * style.strength;
        if much > 0.0 {
            let rows = Rangef::new(top, top + style.size);
            let colors = [ground.gamma_multiply(much), Color32::TRANSPARENT];
            let edge = egui::Rect::from_x_y_ranges(rect.x_range(), rows);
            ui.painter()
                .add(egui::Shape::gradient_rect(edge, direction, colors));
        }
    }
}

/// How far it is to have `range` in view, which is `seen` now: at the side `align` says, or as near as it is.
fn way_to(range: Rangef, align: Option<egui::Align>, seen: Rangef, gap: f32) -> f32 {
    if let Some(align) = align {
        let side = align.to_factor();
        let of = |r: Rangef| lerp(r.min..=r.max, side);
        return of(range) - of(seen) + gap * (2.0 * side - 1.0);
    }
    if range.min < seen.min && range.max < seen.max {
        -(seen.min - range.min + gap).min(seen.max - range.max - gap)
    } else if range.max > seen.max && range.min > seen.min {
        (range.max - seen.max + gap).min(range.min - seen.min - gap)
    } else {
        0.0
    }
}
