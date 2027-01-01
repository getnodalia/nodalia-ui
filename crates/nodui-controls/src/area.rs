//! A part of a panel that scrolls.

use crate::Shelf;
use crate::look::{BAR, scroll_bar_style};
use core::cell::RefCell;
use core::ops::Range;
use egui::{AsIdSalt, Frame, IdSalt, Margin, Rect, Ui, UiBuilder};
use nodui_kit_egui::{Pane, PanePlace, Room};

/// Nodui's in the place of egui's `ScrollArea`.
#[must_use = "it shows nothing until show()"]
pub struct Area {
    salt: IdSalt,
    room: Room,
    beside: bool,
    bar: bool,
    marked: bool,
    follows: bool,
    /// Where it is put, across and down.
    to: [Option<f32>; 2],
}

/// What an [`Area`] showed.
pub struct Scrolled<R> {
    pub inner: R,
    pub inner_rect: Rect,
    pub offset: egui::Vec2,
    /// How large what is in it is, in view or not.
    pub content_size: egui::Vec2,
}

thread_local! {
    static PANES: RefCell<Shelf<Option<Pane>>> = RefCell::default();
}

impl Area {
    pub fn vertical() -> Self {
        Self::that_scrolls([false, true])
    }

    pub fn horizontal() -> Self {
        Self::that_scrolls([true, false])
    }

    pub fn both() -> Self {
        Self::that_scrolls([true, true])
    }

    fn that_scrolls(scrolls: [bool; 2]) -> Self {
        Self {
            salt: IdSalt::new("scroll_area"),
            room: Room {
                scrolls,
                ..Room::default()
            },
            beside: false,
            bar: true,
            marked: false,
            follows: false,
            to: [None; 2],
        }
    }

    /// Scrolled as far as this from the left.
    pub fn across_at(mut self, x: f32) -> Self {
        self.to[0] = Some(x);
        self
    }

    /// Scrolled as far as this both ways.
    pub fn at(mut self, to: egui::Vec2) -> Self {
        self.to = [Some(to.x), Some(to.y)];
        self
    }

    /// Its own among those of its place. Under it what is scrolled stays where it was.
    pub fn id_salt(mut self, salt: impl AsIdSalt) -> Self {
        self.salt = IdSalt::new(salt);
        self
    }

    pub fn max_height(mut self, height: f32) -> Self {
        self.room.most = height;
        self
    }

    pub fn max_width(mut self, width: f32) -> Self {
        self.room.widest = width;
        self
    }

    /// However little room there is.
    pub fn min_scrolled_height(mut self, height: f32) -> Self {
        self.room.least = height;
        self
    }

    /// Whether it is as narrow and as low as what is in it.
    pub fn auto_shrink(mut self, shrinks: [bool; 2]) -> Self {
        self.room.shrinks = shrinks;
        self
    }

    /// With its bar in the margin at the right of its place, and not over what goes from side to side of it.
    pub fn beside(mut self) -> Self {
        self.beside = true;
        self
    }

    /// With a bar that stands out with the pointer away from it too: for what has nothing else to say
    /// that there is more of it.
    pub fn marked(mut self) -> Self {
        self.marked = true;
        self
    }

    /// Without a bar: it scrolls with the wheel and with the finger.
    pub fn no_bar(mut self) -> Self {
        self.bar = false;
        self
    }

    /// At its end it stays at its end when there is more, as what a program writes does.
    pub fn follows(mut self) -> Self {
        self.follows = true;
        self
    }

    /// As many `rows` of a `height` as there are, of which `contents` makes only those in view.
    pub fn rows<R>(
        self,
        ui: &mut Ui,
        height: f32,
        rows: usize,
        contents: impl FnOnce(&mut Ui, Range<usize>) -> R,
    ) -> Scrolled<R> {
        let each = height + ui.spacing().item_spacing.y;
        self.show(ui, |ui| {
            let place = ui.max_rect();
            let all = (each * rows as f32 - ui.spacing().item_spacing.y).max(0.0);
            ui.set_height(all);
            let seen = ui.clip_rect().y_range();
            let row = |y: f32| ((y - place.top()) / each).max(0.0);
            let first = (row(seen.min).floor() as usize).min(rows);
            let last = (row(seen.max).ceil() as usize).clamp(first, rows);
            let top = place.top() + first as f32 * each;
            let those =
                Rect::from_x_y_ranges(place.x_range(), top..=top + (last - first) as f32 * each);
            ui.scope_builder(UiBuilder::new().max_rect(those), |ui| {
                // what a row keeps is its own, whichever is the first in view
                ui.skip_ahead_auto_ids(first);
                contents(ui, first..last)
            })
            .inner
        })
    }

    pub fn show<R>(self, ui: &mut Ui, contents: impl FnOnce(&mut Ui) -> R) -> Scrolled<R> {
        let (ctx, id) = (ui.ctx().clone(), ui.make_persistent_id(self.salt));
        let mut bar = scroll_bar_style(ui.visuals().text_color());
        if self.marked {
            (bar.thumb, bar.near) = (bar.active, bar.active);
        }
        if !self.bar {
            (bar.width, bar.resting) = (0.0, 0.0);
        }
        // out of the shelf meanwhile: there may be another inside
        let kept = PANES.with_borrow_mut(|panes| panes.get(&ctx, id, |_| true, || None).take());
        // how it was scrolled is remembered for longer than it is kept
        let mut pane = kept.unwrap_or_else(|| {
            Pane::at(
                bar,
                ctx.data(|d| d.get_temp::<PanePlace>(id))
                    .unwrap_or_default(),
            )
        });
        pane.set_bar(bar);
        for (scroll, to) in [pane.scroll_across(), pane.scroll()]
            .into_iter()
            .zip(self.to)
        {
            if let Some(to) = to {
                scroll.scroll_to(to.into());
            }
        }
        let down = pane.scroll();
        let at_its_end = down.offset.get() + down.view.get() + 1.0 >= down.content.get();
        let out = if self.beside { way_out(ui) } else { 0 };
        let shown = if out > 0 {
            let mut place = ui.available_rect_before_wrap();
            place.max.x += f32::from(out);
            let mut wider = ui.new_child(UiBuilder::new().max_rect(place));
            let inside = Frame::NONE.inner_margin(Margin {
                right: out,
                ..Margin::ZERO
            });
            let shown = pane.show(&mut wider, self.salt, self.room, |ui| {
                inside.show(ui, contents).inner
            });
            ui.advance_cursor_after_rect(
                shown.rect.with_max_x(shown.rect.right() - f32::from(out)),
            );
            shown
        } else {
            pane.show(ui, self.salt, self.room, contents)
        };
        let down = pane.scroll();
        let end = down.content.get() - down.view.get();
        if self.follows && at_its_end && down.offset.get() < end {
            down.scroll_to(end);
            ctx.request_repaint();
        }
        ctx.data_mut(|d| d.insert_temp(id, pane.place()));
        let offset = egui::vec2(
            pane.scroll_across().offset.get() as f32,
            pane.scroll().offset.get() as f32,
        );
        PANES.with_borrow_mut(|panes| *panes.get(&ctx, id, |_| true, || None) = Some(pane));
        Scrolled {
            inner: shown.inner,
            inner_rect: shown.rect,
            offset,
            content_size: shown.content,
        }
    }
}

/// How far the bar goes into the margin at the right of `ui`: to its middle, or as far as it is wide.
fn way_out(ui: &Ui) -> i8 {
    let margin = ui.clip_rect().right() - ui.available_rect_before_wrap().right();
    (margin / 2.0).clamp(0.0, BAR) as i8
}

#[cfg(test)]
mod tests {
    use super::Area;
    use egui::{Rect, Role, UiBuilder, pos2, vec2};
    use egui_kittest::{Harness, kittest::Queryable as _};

    #[test]
    fn a_screen_reader_knows_its_bar() {
        let mut h = Harness::new_ui(|ui| {
            Area::vertical().max_height(50.0).show(ui, |ui| {
                ui.allocate_space(vec2(80.0, 400.0));
            });
        });
        h.run();
        assert_eq!(h.get_all_by_role(Role::ScrollBar).count(), 1);
    }

    #[test]
    fn it_is_no_wider_than_it_is_told() {
        let mut h = Harness::new_ui(|ui| {
            let shown = Area::horizontal().max_width(90.0).show(ui, |ui| {
                ui.allocate_space(vec2(300.0, 20.0));
            });
            assert_eq!(shown.inner_rect.width(), 90.0);
            assert_eq!(shown.content_size.x, 300.0);
        });
        h.run();
    }

    #[test]
    fn of_many_rows_it_makes_those_in_view() {
        let (mut made, mut from, mut tall) = (0..0, 0.0, 0.0);
        let mut h = Harness::new_ui(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let area = Area::vertical().max_height(100.0).at(vec2(0.0, 205.0));
            let shown = area.rows(ui, 10.0, 1000, |ui, rows| {
                for row in rows.clone() {
                    let place = ui.allocate_space(vec2(80.0, 10.0)).1;
                    from = place.top() - ui.clip_rect().top() - 10.0 * row as f32;
                }
                made = rows;
            });
            tall = shown.inner_rect.height();
        });
        h.run();
        drop(h);
        assert_eq!((made, from, tall), (20..31, -205.0, 100.0));
    }

    /// How far down one that had `before` in it, and then `after`, is.
    fn after_more(before: f32, after: f32, to: Option<f32>) -> f32 {
        let down = core::cell::Cell::new(0.0);
        let mut h = Harness::new_ui_state(
            |ui, (tall, to): &mut (f32, Option<f32>)| {
                let mut area = Area::vertical().max_height(100.0).follows();
                if let Some(to) = to.take() {
                    area = area.at(vec2(0.0, to));
                }
                let shown = area.show(ui, |ui| ui.allocate_space(vec2(80.0, *tall)));
                down.set(shown.offset.y);
            },
            (before, None),
        );
        h.run();
        h.state_mut().1 = to;
        h.run();
        h.state_mut().0 = after;
        h.run();
        drop(h);
        down.get()
    }

    #[test]
    fn at_its_end_it_follows_what_is_added_and_elsewhere_it_stays() {
        assert_eq!(after_more(40.0, 200.0, None), 100.0);
        assert_eq!(after_more(200.0, 300.0, None), 200.0);
        assert_eq!(after_more(200.0, 300.0, Some(20.0)), 20.0);
    }

    #[test]
    fn without_a_bar_there_is_none() {
        let mut h = Harness::new_ui(|ui| {
            Area::vertical().no_bar().max_height(50.0).show(ui, |ui| {
                ui.allocate_space(vec2(80.0, 400.0));
            });
        });
        h.run();
        assert_eq!(h.query_all_by_role(Role::ScrollBar).count(), 0);
    }

    /// The ink of the bar of an area that nothing points at.
    fn ink(marked: bool) -> egui::Color32 {
        let mut h = Harness::new_ui(|ui| {
            let area = Area::vertical().max_height(50.0);
            let area = if marked { area.marked() } else { area };
            area.show(ui, |ui| ui.allocate_space(vec2(80.0, 400.0)));
        });
        h.run();
        let bar = h.get_by_role(Role::ScrollBar).rect();
        let mut inks = h.output().shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Rect(r) if bar.contains_rect(r.rect) && r.fill.a() > 0 => Some(r.fill),
            _ => None,
        });
        inks.next_back().expect("the bar is painted")
    }

    #[test]
    fn a_marked_bar_stands_out() {
        assert!(ink(true).a() > 2 * ink(false).a());
    }

    /// Where what an area in a place with a margin around it has is, and where the area is.
    fn across(beside: bool) -> (egui::Rangef, egui::Rangef) {
        let place = Rect::from_min_size(pos2(20.0, 20.0), vec2(200.0, 100.0));
        let (mut inside, mut around) = (egui::Rangef::NOTHING, egui::Rangef::NOTHING);
        Harness::new_ui(|ui| {
            let mut panel = ui.new_child(UiBuilder::new().max_rect(place));
            panel.set_clip_rect(place.expand(12.0));
            let area = Area::vertical()
                .id_salt(("area", beside))
                .auto_shrink([false, false]);
            let area = if beside { area.beside() } else { area };
            let shown = area.show(&mut panel, |ui| {
                ui.allocate_space(vec2(ui.available_width(), 400.0)).1
            });
            (inside, around) = (shown.inner.x_range(), shown.inner_rect.x_range());
            assert_eq!(panel.cursor().top(), 120.0 + panel.spacing().item_spacing.y);
        })
        .run();
        (inside, around)
    }

    #[test]
    fn its_bar_goes_in_the_margin_and_leaves_its_contents_where_they_were() {
        assert_eq!(
            across(false),
            (
                egui::Rangef::new(20.0, 220.0),
                egui::Rangef::new(20.0, 220.0)
            )
        );
        assert_eq!(
            across(true),
            (
                egui::Rangef::new(20.0, 220.0),
                egui::Rangef::new(20.0, 226.0)
            )
        );
    }
}
