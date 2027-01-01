//! What is kept of the controls on screen from one pass to the next.
//!
//! A thread may show more than one egui, as tests do one after another, and each more than one window.
//! Each window has its own controls and counts its own passes.

use core::sync::atomic::{AtomicU64, Ordering};
use egui::{Id, ViewportId};
use std::collections::HashMap;

/// Passes a control may be off screen before it is dropped.
const KEPT: u64 = 120;

/// The components of one kind that live on between passes, by the id of their control.
pub struct Shelf<T> {
    kept: HashMap<(Whose, Id), (T, u64)>,
    /// The last pass seen of each.
    passes: HashMap<Whose, u64>,
}

/// Which window of which egui something is kept for. The number stays with its context, whose place in
/// memory another may get.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Whose(u64, ViewportId);

impl Whose {
    fn of(ctx: &egui::Context) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let id = Id::unique("nodui-controls shelf");
        let number = ctx.data_mut(|d| {
            *d.get_temp_mut_or_insert_with(id, || NEXT.fetch_add(1, Ordering::Relaxed))
        });
        Self(number, ctx.viewport_id())
    }
}

impl<T> Default for Shelf<T> {
    fn default() -> Self {
        Self {
            kept: HashMap::new(),
            passes: HashMap::new(),
        }
    }
}

impl<T> Shelf<T> {
    /// The one of `id`, or another if there is none or it is no longer `same`.
    pub fn get(
        &mut self,
        ctx: &egui::Context,
        id: Id,
        same: impl Fn(&T) -> bool,
        make: impl FnOnce() -> T,
    ) -> &mut T {
        let pass = ctx.cumulative_pass_nr();
        let whose = Whose::of(ctx);
        let id = (whose, id);
        if self.passes.insert(whose, pass) != Some(pass) {
            self.kept
                .retain(|(of, _), (_, seen)| *of != whose || pass.saturating_sub(*seen) <= KEPT);
        }
        if self.kept.get(&id).is_some_and(|(kept, _)| !same(kept)) {
            self.kept.remove(&id);
        }
        let (kept, seen) = self.kept.entry(id).or_insert_with(|| (make(), pass));
        *seen = pass;
        kept
    }
}

#[cfg(test)]
mod tests {
    use super::{KEPT, Shelf};
    use egui::{Context, Id, RawInput, ViewportId};

    fn kept(shelf: &mut Shelf<u8>, ctx: &Context, made: u8) -> u8 {
        *shelf.get(ctx, Id::unique("one"), |_| true, || made)
    }

    #[test]
    fn what_is_kept_for_an_egui_is_not_for_another() {
        let mut shelf = Shelf::default();
        let (one, other) = (Context::default(), Context::default());
        assert_eq!(kept(&mut shelf, &one, 1), 1);
        assert_eq!(kept(&mut shelf, &other, 2), 2);
        assert_eq!(kept(&mut shelf, &one, 3), 1);
    }

    #[test]
    fn a_new_window_keeps_its_own_beside_one_open_for_long() {
        let mut shelf = Shelf::default();
        let ctx = Context::default();
        let mut pass = |window, made| {
            let input = RawInput {
                viewport_id: window,
                viewports: core::iter::once((window, Default::default())).collect(),
                ..RawInput::default()
            };
            let mut is = 0;
            ctx.run_ui(input, |ui| is = kept(&mut shelf, ui.ctx(), made))
                .textures_delta
                .clear();
            is
        };
        for _ in 0..2 * KEPT {
            pass(ViewportId::ROOT, 1);
        }
        for made in 2..5 {
            assert_eq!(pass(ViewportId::from_hash_of("window"), made), 2);
            assert_eq!(pass(ViewportId::ROOT, made), 1);
        }
    }

    #[test]
    fn what_is_off_screen_for_long_is_dropped() {
        let mut shelf = Shelf::default();
        let (ctx, other) = (Context::default(), Context::default());
        kept(&mut shelf, &ctx, 1);
        kept(&mut shelf, &other, 2);
        for _ in 0..=KEPT {
            ctx.run_ui(RawInput::default(), |_| {})
                .textures_delta
                .clear();
        }
        shelf.get(&ctx, Id::unique("another"), |_| true, || 3);
        assert_eq!(kept(&mut shelf, &ctx, 4), 4);
        assert_eq!(kept(&mut shelf, &other, 5), 2);
    }
}
