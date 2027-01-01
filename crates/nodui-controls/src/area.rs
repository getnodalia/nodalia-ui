//! A part of a panel that scrolls.

use crate::Shelf;
use crate::look::{BAR, scroll_bar_style};
use core::cell::RefCell;
use egui::{AsIdSalt, Frame, IdSalt, Margin, Rect, Ui, UiBuilder};
use nodui_kit_egui::{Pane, PanePlace, Room};

/// Nodui's in the place of egui's `ScrollArea`.
#[must_use = "it shows nothing until show()"]
pub struct Area {
    salt: IdSalt,
    room: Room,
    beside: bool,
    /// Where it is put, across and down.
    to: [Option<f32>; 2],
}

/// What an [`Area`] showed.
pub struct Shown<R> {
    pub inner: R,
    pub inner_rect: Rect,
    pub offset: egui::Vec2,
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

    pub fn show<R>(self, ui: &mut Ui, contents: impl FnOnce(&mut Ui) -> R) -> Shown<R> {
        let (ctx, id) = (ui.ctx().clone(), ui.make_persistent_id(self.salt));
        let bar = scroll_bar_style(ui.visuals().text_color());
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
        ctx.data_mut(|d| d.insert_temp(id, pane.place()));
        let offset = egui::vec2(
            pane.scroll_across().offset.get() as f32,
            pane.scroll().offset.get() as f32,
        );
        PANES.with_borrow_mut(|panes| *panes.get(&ctx, id, |_| true, || None) = Some(pane));
        Shown {
            inner: shown.inner,
            inner_rect: shown.rect,
            offset,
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
    use egui::{Rect, UiBuilder, pos2, vec2};
    use egui_kittest::Harness;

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
