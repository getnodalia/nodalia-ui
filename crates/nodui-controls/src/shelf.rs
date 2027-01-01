//! What is kept of the controls on screen from one pass to the next.

use egui::Id;
use std::collections::HashMap;

/// Passes a control may be off screen before it is dropped.
const KEPT: u64 = 120;

/// The components of one kind that live on between passes, by the id of their control.
pub struct Shelf<T> {
    kept: HashMap<Id, (T, u64)>,
    pass: u64,
}

impl<T> Default for Shelf<T> {
    fn default() -> Self {
        Self {
            kept: HashMap::new(),
            pass: 0,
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
        if self.pass != pass {
            self.pass = pass;
            self.kept.retain(|_, (_, seen)| seen.abs_diff(pass) <= KEPT);
        }
        if self.kept.get(&id).is_some_and(|(kept, _)| !same(kept)) {
            self.kept.remove(&id);
        }
        let (kept, seen) = self.kept.entry(id).or_insert_with(|| (make(), pass));
        *seen = pass;
        kept
    }
}
