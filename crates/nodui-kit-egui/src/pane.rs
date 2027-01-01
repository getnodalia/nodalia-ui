//! A part of an egui window that scrolls, up and down, from side to side or both, moved by the core: its inertia, its bounce and its bar
//! are those of an interface made with the kit, and what is in it can be anything of egui's.

use egui::emath::GuiRounding as _;
use egui::{
    Color32, Direction, Rangef, Sense, Ui, UiBuilder, UiKind, UiStackInfo, Vec2, Vec2b, lerp, pos2,
    vec2,
};
use nodui_kit_core::event::Event;
use nodui_kit_core::geometry::{Constraints, Point, Size};
use nodui_kit_core::reactive::Signal;
use nodui_kit_core::tree::{EventCx, LayoutCx, Widget};
use nodui_kit_core::view::{Scroll, ScrollBarStyle, View, scroll_bar, scroll_bar_across};

use crate::Host;

/// How much room a [`Pane`] takes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    /// It is no taller than this, nor than the place it is in.
    pub most: f32,
    /// It is no wider than this.
    pub widest: f32,
    /// It is this tall when the place it is in is less, if its contents are.
    pub least: f32,
    /// Whether it is as narrow and as low as its contents where there is room to spare.
    pub shrinks: [bool; 2],
    /// Whether it scrolls from side to side, and whether up and down. Where it does not, its contents take the
    /// room they want.
    pub scrolls: [bool; 2],
}

impl Default for Room {
    fn default() -> Self {
        Self {
            most: f32::INFINITY,
            widest: f32::INFINITY,
            least: 64.0,
            shrinks: [true, true],
            scrolls: [false, true],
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

/// How a [`Pane`] is scrolled, across and down: how far, of how much, and how much of it is in view.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PanePlace([[f64; 3]; 2]);

/// What moves a [`Pane`], with its bars inside at the right and at the bottom.
struct Body {
    /// Across and down, as all pairs here.
    scrolls: [Scroll; 2],
    /// The size of what it scrolls.
    content: Signal<Vec2>,
    along: Signal<Vec2b>,
    bar: Signal<ScrollBarStyle>,
}

impl Widget for Body {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        let size = constraints.max;
        let (content, along) = (self.content.get(), self.along.get());
        // One it does not scroll along is all in view.
        let whole = Vec2::new(
            if along.x { content.x } else { 0.0 },
            if along.y { content.y } else { 0.0 },
        );
        let [x, y] = &self.scrolls;
        for (scroll, whole, seen) in [(x, whole.x, size.width), (y, whole.y, size.height)] {
            scroll.view.set(seen.into());
            scroll.content.set(whole.into());
        }
        let both = whole.x > size.width && whole.y > size.height;
        // Each leaves the corner to the other one.
        let style = self.bar.get();
        let wide = style.width + style.margin;
        let corner = if both { wide } else { 0.0 };
        let room = Size::new(size.width, (size.height - corner).max(0.0));
        let bar = cx.layout_child(0, Constraints::loose(room));
        cx.place_child(0, Point::new(size.width - bar.width, 0.0));
        let room = Size::new((size.width - corner).max(0.0), size.height);
        let bar = cx.layout_child(1, Constraints::loose(room));
        cx.place_child(1, Point::new(0.0, size.height - bar.height));
        size
    }

    fn event(&mut self, cx: &mut EventCx, event: &Event) -> bool {
        // The keys are for what it scrolls.
        if matches!(event, Event::Key { .. }) {
            return false;
        }
        let along = self.along.get();
        // One that does not move still has to hear that the pointer left.
        let [x, y] = &self.scrolls;
        let across = x.event_across(cx, event) && along.x;
        let down = y.event(cx, event, 0.0) && along.y;
        across || down
    }

    fn accepts_horizontal_pan(&self) -> bool {
        self.along.get().x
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

/// The part of `rect` where the bars are: they stay in sight where the place is less than what is in it.
fn seen(ui: &Ui, rect: egui::Rect) -> egui::Rect {
    egui::Rect::from_min_max(rect.min, rect.max.min(ui.clip_rect().right_bottom()))
}

/// How much there is to see in `place`. What egui rounds up is not more to scroll to.
fn fitting(used: Vec2, place: Vec2) -> Vec2 {
    let fits = |used: f32, place: f32| {
        if used - place < egui::emath::GUI_ROUNDING {
            used.min(place)
        } else {
            used
        }
    };
    vec2(fits(used.x, place.x), fits(used.y, place.y))
}

/// Something of egui's that scrolls. Keep one for as long as it is shown.
pub struct Pane {
    host: Host,
    scrolls: [Scroll; 2],
    content: Signal<Vec2>,
    along: Signal<Vec2b>,
    bar: Signal<ScrollBarStyle>,
    glides: [Option<Glide>; 2],
    /// Where it was. A finger has to be heard before what it is on.
    rect: egui::Rect,
}

impl Pane {
    pub fn new(bar: ScrollBarStyle) -> Self {
        let scrolls = [Scroll::default(), Scroll::default()];
        let (content, along) = (
            Signal::new(Vec2::ZERO),
            Signal::new(Vec2b::new(false, true)),
        );
        let bar = Signal::new(bar);
        let body = Body {
            scrolls: scrolls.clone(),
            content: content.clone(),
            along: along.clone(),
            bar: bar.clone(),
        };
        let down = scroll_bar(scrolls[1].clone(), bar.clone());
        let across = scroll_bar_across(scrolls[0].clone(), bar.clone());
        Self {
            host: Host::new(View::new(body, vec![down, across])),
            scrolls,
            content,
            along,
            bar,
            glides: [None, None],
            rect: egui::Rect::NOTHING,
        }
    }

    /// One that goes on where another [was](Self::place).
    pub fn at(bar: ScrollBarStyle, place: PanePlace) -> Self {
        let pane = Self::new(bar);
        for (scroll, [offset, content, view]) in pane.scrolls.iter().zip(place.0) {
            scroll.content.set(content);
            scroll.view.set(view);
            scroll.offset.set(offset);
        }
        let [[_, x, _], [_, y, _]] = place.0;
        pane.along.set(Vec2b::new(x > 0.0, y > 0.0));
        pane.content.set(vec2(x as f32, y as f32));
        pane
    }

    /// How it is scrolled, to go on [from there](Self::at) when it is shown again.
    pub fn place(&self) -> PanePlace {
        let of = |scroll: &Scroll| [&scroll.offset, &scroll.content, &scroll.view].map(Signal::get);
        let [x, y] = &self.scrolls;
        PanePlace([of(x), of(y)])
    }

    /// How far down it is scrolled, to read it or to move it.
    pub fn scroll(&self) -> &Scroll {
        let [_, down] = &self.scrolls;
        down
    }

    /// The same from side to side.
    pub fn scroll_across(&self) -> &Scroll {
        let [across, _] = &self.scrolls;
        across
    }

    /// Another look for its bars.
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
        let (along, shrinks) = (Vec2b::from(room.scrolls), Vec2b::from(room.shrinks));
        if self.along.get() != along {
            self.along.set(along);
        }
        let place = ui.available_rect_before_wrap();
        let mut size = vec2(
            place.width().min(room.widest),
            place.height().min(room.most),
        );
        for axis in [0, 1] {
            if along[axis] {
                size[axis] = size[axis].max(room.least);
            }
        }
        let inner = egui::Rect::from_min_size(place.min, size);
        let finger = self.begin(ui, id);

        let [across, down] = &self.scrolls;
        let x = if along.x { across.shown() } else { 0.0 } as f32;
        let y = if along.y { down.shown() } else { 0.0 } as f32;
        // On whole pixels, or texts would tremble as they move.
        let at = egui::Rect::from_min_size(inner.min - vec2(x, y), size)
            .round_to_pixels(ui.pixels_per_point())
            .round_ui();
        let stack = UiStackInfo::new(UiKind::ScrollArea);
        let mut content = ui.new_child(UiBuilder::new().ui_stack_info(stack).max_rect(at));
        // Where it does not scroll its contents may go out of it.
        let whole = ui.clip_rect();
        let cut = |axis: usize, seen: Rangef, whole: Rangef| {
            if along[axis] {
                seen.intersection(whole)
            } else {
                whole
            }
        };
        let clip = egui::Rect::from_x_y_ranges(
            cut(0, inner.x_range(), whole.x_range()),
            cut(1, inner.y_range(), whole.y_range()),
        );
        content.set_clip_rect(clip);
        let margin = ui.spacing().scroll.content_margin;
        let outer = [0, 1].map(|axis| ui.ctx().replace_scroll_target(axis, None));
        let inner_response = egui::Frame::NONE
            .inner_margin(margin)
            .show(&mut content, contents);
        let used = content.min_size();

        let mut shrunk = size;
        for axis in [0, 1] {
            shrunk[axis] = match (along[axis], shrinks[axis]) {
                (true, true) => size[axis].min(used[axis]),
                (true, false) => size[axis],
                (false, true) => used[axis],
                (false, false) => size[axis].max(used[axis]),
            };
        }
        let rect = egui::Rect::from_min_size(place.min, shrunk);
        self.content.set(fitting(used, seen(ui, rect).size()));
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
        let now = ui.input(|i| i.time);
        for (glide, scroll) in self.glides.iter_mut().zip(&self.scrolls) {
            if let Some(Glide { from, to, time, at }) = glide {
                let way = ((now - time.0) / (time.1 - time.0)).clamp(0.0, 1.0) as f32;
                // Or the person moved it.
                let goes = scroll.offset.get() == *at;
                if goes {
                    let eased = f64::from(egui::emath::ease_in_ease_out(way));
                    scroll.scroll_to(lerp(*from..=*to, eased));
                    *at = scroll.offset.get();
                }
                if !goes || way >= 1.0 {
                    *glide = None;
                }
            }
        }
        // Before the contents, which are over it. It is there before a finger comes, or that would miss it.
        if !(ui.input(|i| i.has_touch_screen()) && ui.is_enabled()) {
            return false;
        }
        let area = ui.interact(self.rect, id.with("area"), Sense::DRAG);
        area.is_pointer_button_down_on() && ui.input(|i| i.any_touches())
    }

    /// Go to what the contents asked to have in view.
    fn reveal(&mut self, content: &Ui, rect: egui::Rect) {
        let (ctx, along) = (content.ctx(), self.along.get());
        let now = ctx.input(|i| i.time);
        let seen = [rect.x_range(), rect.y_range()];
        let parts = self.scrolls.iter().zip(&mut self.glides).zip(seen);
        for (axis, ((scroll, glide), seen)) in parts.enumerate() {
            // Taken where it does not scroll too: they are not for what is around.
            let (by, mut animation) = ctx.take_scroll_delta(axis);
            let mut delta = -by;
            if let Some(target) = ctx.replace_scroll_target(axis, None) {
                let gap = content.spacing().item_spacing[axis];
                animation = target.animation;
                delta += way_to(target.range, target.align, seen, gap);
            }
            if !along[axis] || delta == 0.0 || !delta.is_finite() {
                continue;
            }
            let from = scroll.offset.get();
            let end = (content.min_size()[axis] - rect.size()[axis]).max(0.0);
            let to = (from + f64::from(delta)).clamp(0.0, end.into());
            let Rangef { min, max } = animation.duration;
            let time = (delta.abs() / animation.points_per_second).clamp(min, max);
            let time = (now, now + f64::from(time));
            // It may be asked for in every pass.
            let time = glide.as_ref().map_or(time, |glide| glide.time);
            if time.1 <= now {
                *glide = None;
                scroll.scroll_to(to);
            } else if let Some(glide) = glide {
                glide.to = to;
            } else {
                let at = from;
                *glide = Some(Glide { from, to, time, at });
            }
            ctx.request_repaint();
        }
    }

    /// Hear the pointer and draw the bars, over the contents.
    fn end(&mut self, ui: &Ui, id: egui::Id, finger: bool) {
        let ctx = ui.ctx().clone();
        let seen = seen(ui, self.rect);
        let host = &mut self.host;
        host.ui
            .resize(Size::new(seen.width().max(0.0), seen.height().max(0.0)));
        let settled = host.ui.update();
        let style = self.bar.get();
        let corner = seen.max - Vec2::splat(style.width + style.margin);
        let strips = [pos2(seen.left(), corner.y), pos2(corner.x, seen.top())];
        let mut on_bar = false;
        for (axis, (scroll, from)) in self.scrolls.iter().zip(strips).enumerate() {
            if style.width > 0.0 && scroll.content.get() > scroll.view.get() {
                let strip = egui::Rect::from_min_max(from, seen.max);
                let bar = ui.interact(strip, id.with(("bar", axis)), Sense::click_and_drag());
                bar.widget_info(|| egui::WidgetInfo::new(egui::Role::ScrollBar));
                on_bar |= bar.is_pointer_button_down_on();
            }
        }
        let inside = ui.is_enabled() && ui.rect_contains_pointer(seen);
        let held = finger || on_bar;
        host.feed(ui, seen, (inside, held, held), |_| ());
        let wheel = ui.input(|i| i.smooth_scroll_delta());
        for (axis, by) in [vec2(wheel.x, 0.0), vec2(0.0, wheel.y)]
            .into_iter()
            .enumerate()
        {
            if inside && host.wheel(ui, seen, by) {
                // Or what is around would scroll as well.
                ui.input_mut(|i| i.smooth_scroll_delta[axis] = 0.0);
            }
        }
        let damage = host.ui.update();
        if !settled.is_empty() || !damage.is_empty() || host.origin != seen.min {
            host.origin = seen.min;
            host.rebuild(&ctx);
        }
        if self.glides.iter().any(Option::is_some) {
            ctx.request_repaint();
        }
        host.ask_for_frames(&ctx);
        fade(ui, self.rect, &self.scrolls);
        host.draw(ui, seen, ui.layer_id());
        host.wake.replace(Some(ctx));
    }
}

/// What goes on past an edge fades there, as much as the style of `ui` says.
fn fade(ui: &Ui, rect: egui::Rect, scrolls: &[Scroll; 2]) {
    let style = ui.spacing().scroll.fade;
    if style.strength <= 0.0 || style.size <= 0.0 {
        return;
    }
    let ground = ui.stack().bg_color();
    let [x, y] = scrolls;
    let before = |s: &Scroll| s.offset.get();
    let after = |s: &Scroll| s.content.get() - s.view.get() - s.offset.get();
    let (wide, right) = (rect.x_range(), rect.right() - style.size);
    let (high, bottom) = (rect.y_range(), rect.bottom() - style.size);
    let band = |from: f32| Rangef::new(from, from + style.size);
    let edges = [
        (before(y), Direction::TopDown, wide, band(rect.top())),
        (after(y), Direction::BottomUp, wide, band(bottom)),
        (before(x), Direction::LeftToRight, band(rect.left()), high),
        (after(x), Direction::RightToLeft, band(right), high),
    ];
    for (more, direction, columns, rows) in edges {
        let much = (more as f32 / style.size).clamp(0.0, 1.0) * style.strength;
        if much > 0.0 {
            let colors = [ground.gamma_multiply(much), Color32::TRANSPARENT];
            let edge = egui::Rect::from_x_y_ranges(columns, rows);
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
