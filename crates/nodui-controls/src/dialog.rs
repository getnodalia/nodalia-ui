//! A dialog: an island over the app with its title and the disc that closes it on top.

use crate::Look;
use egui::{Align2, Area, Context, Frame, Id, LayerId, Rect, Sense, Ui, pos2, vec2};

/// The width of a dialog that does not ask for one.
const WIDTH: f32 = 340.0;

/// The lines of a title before the rest of it is left out.
const TITLE_ROWS: usize = 3;

/// What a [`Dialog`] showed.
pub struct Opened {
    /// It was asked to close: its disc was pressed, or Escape with it in front or, if it is over
    /// everything else, a place outside it.
    pub closed: bool,
    pub rect: Rect,
    /// Its title, by which it is moved, and its close disc.
    pub title: Rect,
    pub disc: Rect,
}

/// The one look of every dialog. It opens in the middle and is moved by any part that is not a
/// control.
#[must_use = "it shows nothing until show()"]
pub struct Dialog {
    id: Id,
    title: String,
    width: f32,
    height: f32,
    over: bool,
    aside: Option<egui::Vec2>,
}

impl Dialog {
    pub fn new(id: Id, title: impl Into<String>) -> Self {
        Self {
            id,
            title: title.into(),
            width: WIDTH,
            height: 0.0,
            over: false,
            aside: None,
        }
    }

    /// As wide as this inside its margins; wider if what it shows does not fit.
    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// At least as high as this under its title.
    pub fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    /// Over everything else, which waits until it is answered.
    pub fn over(mut self) -> Self {
        self.over = true;
        self
    }

    /// [`over`](Self::over) everything else and as far as this from the top right corner, with what is under it
    /// as clear as it was: for one that shows there what it does.
    pub fn aside(mut self, from_corner: egui::Vec2) -> Self {
        self.over = true;
        self.aside = Some(from_corner);
        self
    }

    /// Shows it; whether it was asked to close.
    #[must_use = "a dialog asked to close has to go"]
    pub fn show(self, ctx: &Context, look: impl Into<Look>, body: impl FnOnce(&mut Ui)) -> bool {
        self.open(ctx, look, body).closed
    }

    pub fn open(self, ctx: &Context, look: impl Into<Look>, body: impl FnOnce(&mut Ui)) -> Opened {
        let look = look.into();
        let frame = Frame::window(&ctx.global_style()).fill(look.panel);
        if self.over {
            let mut area = egui::Modal::default_area(self.id).accessible_name(self.title.clone());
            let mut modal = egui::Modal::new(self.id).frame(frame);
            if let Some(from) = self.aside {
                area = area.anchor(Align2::RIGHT_TOP, vec2(-from.x, from.y));
                modal = modal.backdrop_color(egui::Color32::TRANSPARENT);
            }
            let shown = modal.area(area).show(ctx, |ui| self.inside(ui, look, body));
            // Escape with a button held gives up what is being dragged, not the dialog (#580)
            let left = shown.should_close() && !ctx.input(|i| i.pointer.any_down());
            let mut opened = shown.inner;
            opened.closed |= left;
            return opened;
        }
        let area = Area::new(self.id)
            .pivot(Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .accessible_name(self.title.clone())
            .role(egui::accesskit::Role::Window);
        // Escape is for the list that is open in it, if there is one
        let list = egui::Popup::is_any_open(ctx);
        let shown = area.show(ctx, |ui| {
            frame.show(ui, |ui| self.inside(ui, look, body)).inner
        });
        let mut opened = shown.inner;
        opened.closed |= foremost(ctx, shown.response.layer_id) && !list && escape_closes(ctx);
        opened
    }

    fn inside(&self, ui: &mut Ui, look: Look, body: impl FnOnce(&mut Ui)) -> Opened {
        let ctx = ui.ctx().clone();
        let pass = ctx.cumulative_pass_nr();
        ctx.data_mut(|d| d.insert_temp(Id::unique("dialog-open"), pass));
        let key = self.id.with("dialog-width");
        // as wide as it came to be while it is open, and no longer once it has been closed
        let held = ctx
            .data(|d| d.get_temp::<(f32, u64)>(key))
            .filter(|(_, seen)| seen.abs_diff(pass) <= 2)
            .map_or(0.0, |(w, _)| w);
        let margins = ui.spacing().window_margin.sum().x;
        let width = self
            .width
            .max(held)
            .min((ctx.content_rect().width() - margins).max(0.0));
        ui.set_width(width);
        // what scrolls in it is as high as the window lets it, not as high as the dialog was before;
        // ahead of its title, as it starts over from the top of what is there
        ui.set_max_height(ctx.content_rect().height());
        let (title, disc, closed) = header(ui, &look, &self.title);
        let top = ui.cursor().min.y;
        body(ui);
        let short = self.height - (ui.min_rect().max.y - top);
        if short > 0.0 {
            ui.add_space(short);
        }
        let came = ui.min_rect().width();
        // what is a hair wider by rounding would make it a little wider on every frame
        let wider = came > width + 0.5;
        ctx.data_mut(|d| d.insert_temp(key, (if wider { came } else { width }, pass)));
        if wider {
            // its title and its buttons were put for a narrower one
            ctx.request_discard("a dialog that came out wider");
        }
        Opened {
            closed,
            rect: ui
                .min_rect()
                .expand2(ui.spacing().window_margin.sum() / 2.0),
            title,
            disc,
        }
    }
}

/// Escape closes what is open only when no button of the pointer is held: with one held it gives up
/// what is being dragged.
pub fn escape_closes(ctx: &Context) -> bool {
    ctx.input(|i| i.key_pressed(egui::Key::Escape) && !i.pointer.any_down())
}

/// The title and the disc that closes it, and if it was pressed.
fn header(ui: &mut Ui, look: &Look, title: &str) -> (Rect, Rect, bool) {
    let width = ui.available_width();
    let mut job = egui::text::LayoutJob::simple_singleline(
        title.to_owned(),
        look.title_font(ui.ctx(), 15.0),
        look.text,
    );
    // one that asks something is a sentence: whole, and in no more lines than it takes
    job.wrap = egui::text::TextWrapping {
        max_width: (width - 40.0).max(0.0),
        max_rows: TITLE_ROWS,
        ..Default::default()
    };
    let words = ui.painter().layout_job(job);
    let (row, _) = ui.allocate_exact_size(vec2(width, words.size().y.max(28.0)), Sense::hover());
    ui.painter().galley(
        pos2(row.left(), row.center().y - words.size().y / 2.0),
        words,
        look.text,
    );
    let disc = Rect::from_center_size(pos2(row.right() - 12.0, row.top() + 14.0), vec2(24.0, 24.0));
    let id = ui.scope_id().with("dialog-close");
    let closed = match look.close {
        Some(draw) => draw(ui, disc, id),
        None => cross(ui, look, disc, id),
    };
    ui.ctx()
        .accesskit_node_builder(id, |n| n.set_label(look.words.close));
    ui.add_space(8.0);
    (
        Rect::from_min_max(row.min, pos2(disc.left(), row.bottom())),
        disc,
        closed,
    )
}

fn cross(ui: &mut Ui, look: &Look, disc: Rect, id: Id) -> bool {
    let spot = crate::Spot::new(disc, id, look.words.close)
        .quiet()
        .ground([look.hover, look.pressed, look.pressed], 12.0);
    let (ink, draw) = (egui::Stroke::new(1.5, look.text), 9.0);
    let response = spot.drawn(ui, draw, |painter, r, _| {
        painter.line_segment([r.left_top(), r.right_bottom()], ink);
        painter.line_segment([r.right_top(), r.left_bottom()], ink);
    });
    response.clicked()
}

/// Whether the dialog in `layer` is in front of the others that are open.
fn foremost(ctx: &Context, layer: LayerId) -> bool {
    let pass = ctx.cumulative_pass_nr();
    let open = ctx.data_mut(|d| {
        let open: &mut Vec<(LayerId, u64)> = d.get_temp_mut_or_default(Id::unique("dialogs-open"));
        open.retain(|(l, seen)| *l != layer && seen.abs_diff(pass) <= 2);
        open.push((layer, pass));
        open.clone()
    });
    ctx.memory(|m| {
        m.layer_ids()
            .filter(|l| open.iter().any(|(o, _)| o == l))
            .last()
    }) == Some(layer)
}

/// Whether a dialog is open: one was shown in this pass or the one before.
pub fn dialog_open(ctx: &Context) -> bool {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<u64>(Id::unique("dialog-open")))
        .is_some_and(|shown| pass.abs_diff(shown) <= 1)
}

#[cfg(test)]
mod tests {
    use super::{Dialog, Opened};
    use crate::Look;
    use egui::{
        Context, Event, Id, Modifiers, PointerButton, Pos2, RawInput, Rect, Ui, pos2, vec2,
    };

    const SCREEN: Rect = Rect {
        min: Pos2::ZERO,
        max: pos2(1200.0, 800.0),
    };

    fn frame(ctx: &Context, events: Vec<Event>, over: bool, body: fn(&mut Ui)) -> Opened {
        let mut shown = None;
        let input = RawInput {
            screen_rect: Some(SCREEN),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            let ctx = ui.ctx().clone();
            let mut dialog = Dialog::new(Id::unique("Dialog"), "Dialog");
            if over {
                dialog = dialog.over();
            }
            shown = Some(dialog.open(&ctx, Look::of(&ctx), body));
        });
        out.textures_delta.clear();
        shown.expect("the dialog was shown")
    }

    fn of(dialog: impl Fn() -> Dialog) -> Opened {
        let ctx = context();
        let mut shown = None;
        for _ in 0..2 {
            let input = RawInput {
                screen_rect: Some(SCREEN),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                let ctx = ui.ctx().clone();
                shown = Some(dialog().open(&ctx, Look::of(&ctx), short));
            });
            out.textures_delta.clear();
        }
        shown.expect("the dialog was shown")
    }

    #[test]
    fn a_long_title_is_shown_whole_in_as_many_lines_as_it_takes() {
        let asks = |title: &'static str| of(|| Dialog::new(Id::unique("asks"), title).over());
        let (one, more) = (
            asks("Save?"),
            asks("Save changes to “The long name of a file” before closing the window it is in?"),
        );
        assert!(more.title.height() > one.title.height() + 4.0);
        assert!(
            (more.disc.top() - more.title.top() - (one.disc.top() - one.title.top())).abs() < 0.5,
            "its disc stays by the first line"
        );
    }

    #[test]
    fn one_aside_is_by_the_top_right_corner() {
        let shown = of(|| Dialog::new(Id::unique("aside"), "Blur").aside(vec2(10.0, 96.0)));
        assert!(
            (shown.rect.right_top() - pos2(1190.0, 96.0)).length() < 1.5,
            "{:?}",
            shown.rect
        );
    }

    fn short(ui: &mut Ui) {
        let shown = ui.label("body");
        ui.data_mut(|d| d.insert_temp(Id::unique("Dialog body"), shown.rect));
    }

    fn press(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    fn context() -> Context {
        let ctx = Context::default();
        ctx.all_styles_mut(|style| style.spacing.window_margin = egui::Margin::same(16));
        ctx
    }

    #[test]
    fn opens_in_the_middle_and_is_dragged_by_its_title() {
        let ctx = context();
        frame(&ctx, Vec::new(), false, short);
        let start = frame(&ctx, Vec::new(), false, short);
        assert!(
            (start.rect.center() - SCREEN.center()).length() < 1.5,
            "opens centred: {:?}",
            start.rect
        );
        let grab = start.title.center();
        let by = vec2(-200.0, -150.0);
        frame(
            &ctx,
            vec![Event::PointerMoved(grab), press(grab, true)],
            false,
            short,
        );
        frame(
            &ctx,
            vec![Event::PointerMoved(grab + by / 2.0)],
            false,
            short,
        );
        frame(&ctx, vec![Event::PointerMoved(grab + by)], false, short);
        frame(&ctx, vec![press(grab + by, false)], false, short);
        let end = frame(&ctx, Vec::new(), false, short);
        assert!(
            (end.rect.center() - start.rect.center() - by).length() < 2.0,
            "{:?} -> {:?}",
            start.rect,
            end.rect
        );
        assert!(!end.closed);
    }

    #[test]
    fn its_disc_closes_it_and_a_place_outside_only_one_over_everything() {
        for over in [false, true] {
            let ctx = context();
            frame(&ctx, Vec::new(), over, short);
            let shown = frame(&ctx, Vec::new(), over, short);
            for (at, closes) in [
                (shown.disc.center(), true),
                (shown.title.left_center(), false),
                (pos2(20.0, 20.0), over),
            ] {
                frame(&ctx, vec![Event::PointerMoved(at)], over, short);
                frame(&ctx, vec![press(at, true)], over, short);
                assert_eq!(
                    frame(&ctx, vec![press(at, false)], over, short).closed,
                    closes,
                    "over {over}, {at:?}"
                );
                frame(&ctx, Vec::new(), over, short);
            }
        }
    }

    #[test]
    fn its_disc_is_at_the_end_of_what_is_wider_than_it_asked_for() {
        fn wide(ui: &mut Ui) {
            ui.allocate_space(vec2(600.0, 20.0));
        }
        let ctx = context();
        for _ in 0..3 {
            frame(&ctx, Vec::new(), false, wide);
        }
        let shown = frame(&ctx, Vec::new(), false, wide);
        assert!((shown.rect.width() - 632.0).abs() < 1.5, "{:?}", shown.rect);
        assert!(
            (shown.rect.max.x - 16.0 - shown.disc.max.x).abs() < 1.5,
            "{:?} in {:?}",
            shown.disc,
            shown.rect
        );
        // and it is no wider than it asks for the next time it is opened
        for _ in 0..4 {
            let _ = ctx.run_ui(
                RawInput {
                    screen_rect: Some(SCREEN),
                    ..Default::default()
                },
                |_| {},
            );
        }
        assert!((frame(&ctx, Vec::new(), false, short).rect.width() - 372.0).abs() < 1.5);
    }

    #[test]
    fn it_does_not_grow_by_rounding() {
        fn hair(ui: &mut Ui) {
            ui.allocate_space(vec2(ui.available_width() + 0.3, 20.0));
        }
        let ctx = context();
        let widths: Vec<f32> = (0..12)
            .map(|_| frame(&ctx, Vec::new(), false, hair).rect.width())
            .collect();
        assert!((widths[11] - 372.0).abs() < 1.0, "{widths:?}");
    }

    #[test]
    fn what_scrolls_in_it_has_its_height_from_the_first_frame() {
        fn long(ui: &mut Ui) {
            crate::Area::vertical()
                .max_height(500.0)
                .show(ui, |ui| ui.allocate_space(vec2(100.0, 900.0)));
        }
        let ctx = context();
        frame(&ctx, Vec::new(), false, short);
        frame(&ctx, Vec::new(), false, long);
        let second = frame(&ctx, Vec::new(), false, long);
        assert!(second.rect.height() > 530.0, "{:?}", second.rect);
        assert!(
            (second.rect.center().y - SCREEN.center().y).abs() < 1.5,
            "{:?}",
            second.rect
        );
        assert!(SCREEN.contains_rect(second.rect));
    }

    #[test]
    fn what_it_shows_starts_under_its_title() {
        for over in [false, true] {
            let ctx = context();
            frame(&ctx, Vec::new(), over, short);
            let shown = frame(&ctx, Vec::new(), over, short);
            let body = ctx
                .data(|d| d.get_temp::<Rect>(Id::unique("Dialog body")))
                .expect("its body");
            assert!(
                body.min.y >= shown.title.max.y,
                "{body:?} under {:?}",
                shown.title
            );
        }
    }

    #[test]
    fn escape_closes_the_one_in_front() {
        let ctx = context();
        let look = Look::of(&ctx);
        let two = |events: Vec<Event>| {
            let mut closed = Vec::new();
            let input = RawInput {
                screen_rect: Some(SCREEN),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                let ctx = ui.ctx().clone();
                closed = ["behind", "in front"]
                    .map(|name| Dialog::new(Id::unique(name), name).show(&ctx, look, short))
                    .to_vec();
            });
            out.textures_delta.clear();
            closed
        };
        let escape = || Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        two(Vec::new());
        assert_eq!(two(Vec::new()), [false, false]);
        assert_eq!(two(vec![escape()]), [false, true]);
        two(vec![Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
        // with a button held it gives up what is being dragged
        assert_eq!(
            two(vec![
                Event::PointerMoved(pos2(5.0, 5.0)),
                press(pos2(5.0, 5.0), true),
                escape()
            ]),
            [false, false]
        );
    }
}
