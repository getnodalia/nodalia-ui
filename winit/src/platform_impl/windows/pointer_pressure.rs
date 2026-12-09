//! Which pressure a pointer message's history entry gets (plain Rust: `tests/pointer_patches.rs`
//! includes this file and runs its tests on every platform).
//!
//! A `WM_POINTERUPDATE` carries the pointer's whole frame history, oldest input last, because
//! Windows coalesces the samples a pen reports between two messages. `GetPointerPenInfo` and
//! `GetPointerTouchInfo` answer for the pointer's *latest* sample, whichever history entry is
//! being delivered, so every coalesced move of a stroke took the pressure of the newest one and
//! pressure moved in steps, once per message (storytold/photocraft#2046). The `...InfoHistory`
//! calls return one record per entry, newest first like the frame history, and this module says
//! when that array can stand in for the entries.

/// The per-entry pressures to use for a frame of `entries` history entries, or `None` when they
/// don't line up with it and the latest sample is the better answer.
///
/// `pressures` is what the `...InfoHistory` call returned (newest first). The frame history is
/// `entries * pointers` records, indexed the same way only when a single pointer made the frame;
/// and a call that came back with a different number of entries (input arrived between the two
/// calls) can't be matched entry for entry.
pub(crate) fn usable_history(
    pressures: Vec<u32>,
    entries: usize,
    pointers: usize,
) -> Option<Vec<u32>> {
    (pointers == 1 && entries > 0 && pressures.len() == entries).then_some(pressures)
}

/// The pressure of frame-history entry `index`, if the history covers it.
pub(crate) fn entry_pressure(history: Option<&[u32]>, index: usize) -> Option<u32> {
    history.and_then(|h| h.get(index)).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_history_that_lines_up_gives_each_entry_its_own_pressure() {
        // Newest first: the pen pressed harder over the frame, so the oldest entry (the last
        // one) is the lightest. Winit delivers them oldest first.
        let h = usable_history(vec![900, 600, 300], 3, 1).expect("lines up");
        let delivered: Vec<_> = (0..h.len()).rev().map(|i| entry_pressure(Some(&h), i)).collect();
        assert_eq!(delivered, vec![Some(300), Some(600), Some(900)]);
    }

    #[test]
    fn a_history_that_does_not_line_up_is_not_used() {
        assert_eq!(usable_history(vec![1, 2], 3, 1), None, "input arrived between the calls");
        assert_eq!(usable_history(vec![1, 2, 3, 4], 2, 1), None);
        assert_eq!(
            usable_history(vec![1, 2, 3, 4], 2, 2),
            None,
            "a multi-pointer frame is not indexed by entry"
        );
        assert_eq!(usable_history(Vec::new(), 0, 1), None);
    }

    #[test]
    fn an_entry_past_the_history_falls_back_to_the_latest_sample() {
        assert_eq!(entry_pressure(None, 0), None);
        assert_eq!(entry_pressure(Some(&[5]), 1), None);
        assert_eq!(entry_pressure(Some(&[5]), 0), Some(5));
    }
}
