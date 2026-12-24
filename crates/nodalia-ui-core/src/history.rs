//! What was changed in a text, to take it back.
//!
//! A step keeps only the part that changed, not the text before and after it, so that undoing in a
//! long text costs as much as what was typed.

use crate::text::Selection;

/// Steps further back than this are forgotten.
const MAX_STEPS: usize = 1_000;

/// So are those that, with what came after them, hold more than this many bytes.
const MAX_BYTES: usize = 16 << 20;

/// What is typed after a rest of this many seconds is a step of its own.
const REST: f64 = 1.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// Something typed. It joins what was typed right before it.
    Typed,
    /// Something erased with a key. It joins what was erased right beside it.
    Erased,
    /// Never joined to anything: pasted, dropped, set by the app.
    Whole,
}

#[derive(Clone, Debug)]
pub(crate) struct Change {
    /// In bytes, like everything here.
    pub at: usize,
    pub removed: String,
    pub inserted: String,
    pub before: Selection,
    pub after: Selection,
    pub kind: Kind,
    /// In seconds, or `None` without a clock.
    pub time: Option<f64>,
}

impl Change {
    fn bytes(&self) -> usize {
        self.removed.len() + self.inserted.len()
    }

    /// Put `next` in this step, or give it back if it is another one.
    fn join(&mut self, next: Self) -> Option<Self> {
        let rested = match (self.time, next.time) {
            (Some(before), Some(now)) => now - before > REST,
            _ => false,
        };
        let follows = self.kind == next.kind && self.after == next.before && !rested;
        let joined = match next.kind {
            _ if !follows => false,
            Kind::Typed => {
                let space = |c: Option<char>| c.is_some_and(char::is_whitespace);
                // Undoing takes back a word at a time.
                let word = space(self.inserted.chars().next_back())
                    && !space(next.inserted.chars().next());
                let on =
                    next.removed.is_empty() && self.at + self.inserted.len() == next.at && !word;
                if on {
                    self.inserted.push_str(&next.inserted);
                }
                on
            }
            Kind::Erased if next.at + next.removed.len() == self.at => {
                self.removed.insert_str(0, &next.removed);
                self.at = next.at;
                true
            }
            Kind::Erased if next.at == self.at => {
                self.removed.push_str(&next.removed);
                true
            }
            Kind::Erased | Kind::Whole => false,
        };
        if !joined {
            return Some(next);
        }
        self.after = next.after;
        self.time = next.time;
        None
    }
}

#[derive(Default)]
pub(crate) struct History {
    done: std::collections::VecDeque<Change>,
    undone: Vec<Change>,
    bytes: usize,
}

impl History {
    pub fn push(&mut self, change: Change) {
        for undone in self.undone.drain(..) {
            self.bytes = self.bytes.saturating_sub(undone.bytes());
        }
        self.bytes += change.bytes();
        let change = match self.done.back_mut() {
            Some(last) => last.join(change),
            None => Some(change),
        };
        let Some(change) = change else { return };
        self.done.push_back(change);
        while self.done.len() > MAX_STEPS || (self.bytes > MAX_BYTES && self.done.len() > 1) {
            if let Some(old) = self.done.pop_front() {
                self.bytes = self.bytes.saturating_sub(old.bytes());
            }
        }
    }

    /// Take back the last step. Returns what was selected before it.
    pub fn undo(&mut self, text: &mut String) -> Option<Selection> {
        let change = self.done.pop_back()?;
        let back = change.before;
        swap(text, change.at, &change.inserted, &change.removed)?;
        self.undone.push(change);
        Some(back)
    }

    /// Do again what was taken back last. Returns what was selected after it.
    pub fn redo(&mut self, text: &mut String) -> Option<Selection> {
        let change = self.undone.pop()?;
        let after = change.after;
        swap(text, change.at, &change.removed, &change.inserted)?;
        self.done.push_back(change);
        Some(after)
    }
}

/// Put `new` where `old` is. Does nothing if it is not there.
fn swap(text: &mut String, at: usize, old: &str, new: &str) -> Option<()> {
    let range = at..at.checked_add(old.len())?;
    (text.get(range.clone())? == old).then(|| text.replace_range(range, new))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(index: usize) -> Selection {
        Selection::at(index)
    }

    fn typed(at_byte: usize, what: &str, time: f64) -> Change {
        Change {
            at: at_byte,
            removed: String::new(),
            inserted: what.to_owned(),
            before: at(at_byte),
            after: at(at_byte + what.len()),
            kind: Kind::Typed,
            time: Some(time),
        }
    }

    #[test]
    fn typing_is_taken_back_by_words_and_rests() {
        let mut history = History::default();
        let mut text = String::new();
        for (i, c) in "one two".char_indices() {
            text.push(c);
            history.push(typed(i, &c.to_string(), 0.1 * i as f64));
        }
        text.push('!');
        history.push(typed(7, "!", 5.0));
        let mut seen = Vec::new();
        while history.undo(&mut text).is_some() {
            seen.push(text.clone());
        }
        assert_eq!(seen, ["one two", "one ", ""]);
        while history.redo(&mut text).is_some() {}
        assert_eq!(text, "one two!");
    }

    #[test]
    fn it_forgets_the_oldest_steps() {
        let mut history = History::default();
        for _ in 0..MAX_STEPS + 50 {
            history.push(Change {
                kind: Kind::Whole,
                ..typed(0, "x", 0.0)
            });
        }
        assert_eq!(history.done.len(), MAX_STEPS);
        for _ in 0..40 {
            history.push(Change {
                kind: Kind::Whole,
                ..typed(0, &"y".repeat(1 << 20), 0.0)
            });
        }
        assert!(history.bytes <= MAX_BYTES, "{}", history.bytes);
        let sum: usize = history.done.iter().map(Change::bytes).sum();
        assert_eq!(history.bytes, sum);
    }
}
