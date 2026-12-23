//! State that knows who reads it.
//!
//! A [`Signal`] holds a value. A [`Memo`] holds a value computed from others. A [`Tracker`] runs code
//! and remembers every signal and memo the code read; when one of them changes it says so, once.
//! The element tree gives each element two trackers, one for its layout and one for its painting, which
//! is how a change reaches exactly the elements, and the phase, that used the value.
//!
//! Nothing runs when a value is set: readers are marked, and work happens when someone asks. A memo
//! whose new value equals the old one stops the change there.
//!
//! Handles are reference counted and cheap to clone. They belong to the thread that made them.

use alloc::rc::{Rc, Weak};
use core::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashSet};

/// Something that can be read: a signal or a memo.
trait Source {
    /// Bring the value up to date and return its version, which moves only when the value does.
    fn refresh(&self) -> u64;
    fn readers(&self) -> &Readers;
}

/// Something that reads: a memo or a tracker.
trait Observer {
    /// A source may have changed. Returns the readers to mark next, if this one was not marked yet.
    fn mark(&self) -> Vec<Rc<dyn Observer>>;
}

#[derive(Default)]
struct Readers(RefCell<BTreeMap<u64, Weak<dyn Observer>>>);

impl Readers {
    fn alive(&self) -> Vec<Rc<dyn Observer>> {
        self.0.borrow().values().filter_map(Weak::upgrade).collect()
    }

    /// Mark everything that depends on this source. A loop, not recursion: chains can be long.
    fn notify(&self) {
        let mut pending = self.alive();
        while let Some(observer) = pending.pop() {
            pending.extend(observer.mark());
        }
    }
}

/// The sources one run of an observer read, with the version it saw of each.
#[derive(Default)]
struct Reads {
    sources: Vec<(Rc<dyn Source>, u64)>,
    /// Addresses of the sources, kept only once a scan of the list would be slow.
    index: Option<HashSet<usize>>,
}

impl Reads {
    const SCAN: usize = 16;

    fn address(source: &Rc<dyn Source>) -> usize {
        Rc::as_ptr(source).cast::<()>() as usize
    }

    fn record(&mut self, source: Rc<dyn Source>, version: u64) {
        let address = Self::address(&source);
        if let Some(index) = &mut self.index {
            if !index.insert(address) {
                return;
            }
        } else if self
            .sources
            .iter()
            .any(|(s, _)| Self::address(s) == address)
        {
            return;
        }
        self.sources.push((source, version));
        if self.index.is_none() && self.sources.len() > Self::SCAN {
            self.index = Some(self.sources.iter().map(|(s, _)| Self::address(s)).collect());
        }
    }

    /// Whether a source has another version than the one that was read.
    fn changed(&self) -> bool {
        self.sources
            .iter()
            .any(|(source, seen)| source.refresh() != *seen)
    }

    fn subscribe(&self, id: u64, observer: &Weak<dyn Observer>) {
        for (source, _) in &self.sources {
            source
                .readers()
                .0
                .borrow_mut()
                .insert(id, Weak::clone(observer));
        }
    }

    fn unsubscribe(&self, id: u64) {
        for (source, _) in &self.sources {
            source.readers().0.borrow_mut().remove(&id);
        }
    }
}

thread_local! {
    /// One entry per run in progress; `None` where reads are not recorded.
    static RUNS: RefCell<Vec<Option<Reads>>> = const { RefCell::new(Vec::new()) };
    static NEXT_ID: Cell<u64> = const { Cell::new(1) };
}

fn next_id() -> u64 {
    NEXT_ID.with(|n| {
        let id = n.get();
        n.set(id.wrapping_add(1));
        id
    })
}

fn record(source: Rc<dyn Source>, version: u64) {
    RUNS.with(|runs| {
        if let Some(Some(reads)) = runs.borrow_mut().last_mut() {
            reads.record(source, version);
        }
    });
}

/// Pops its run when dropped, so a panic in the code that ran does not leave it on the stack.
struct Run;

impl Run {
    fn start(reads: Option<Reads>) -> Self {
        RUNS.with(|runs| runs.borrow_mut().push(reads));
        Self
    }

    #[expect(
        clippy::unused_self,
        reason = "a run can only be finished by whoever started it"
    )]
    fn finish(self) -> Reads {
        let reads = RUNS.with(|runs| runs.borrow_mut().last_mut().and_then(Option::take));
        reads.unwrap_or_default()
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        RUNS.with(|runs| {
            runs.borrow_mut().pop();
        });
    }
}

/// Run `f` without recording what it reads.
pub fn untracked<R>(f: impl FnOnce() -> R) -> R {
    let _run = Run::start(None);
    f()
}

struct SignalInner<T> {
    value: RefCell<Rc<T>>,
    version: Cell<u64>,
    readers: Readers,
}

impl<T: 'static> Source for SignalInner<T> {
    fn refresh(&self) -> u64 {
        self.version.get()
    }

    fn readers(&self) -> &Readers {
        &self.readers
    }
}

/// A value that can change, and that tells its readers when it does.
///
/// ```
/// use nodalia_ui_core::reactive::{Memo, Signal};
/// let price = Signal::new(10);
/// let double = Memo::new({
///     let price = price.clone();
///     move || price.get() * 2
/// });
/// price.set(21);
/// assert_eq!(double.get(), 42);
/// ```
pub struct Signal<T>(Rc<SignalInner<T>>);

impl<T> Clone for Signal<T> {
    fn clone(&self) -> Self {
        Self(Rc::clone(&self.0))
    }
}

impl<T: 'static> Signal<T> {
    pub fn new(value: T) -> Self {
        Self(Rc::new(SignalInner {
            value: RefCell::new(Rc::new(value)),
            version: Cell::new(0),
            readers: Readers::default(),
        }))
    }

    /// Read the value in place. `f` may read or set any signal, this one included.
    pub fn with<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        let value = Rc::clone(&self.0.value.borrow());
        record(Rc::<SignalInner<T>>::clone(&self.0), self.0.version.get());
        f(&value)
    }

    pub fn get(&self) -> T
    where
        T: Clone,
    {
        self.with(T::clone)
    }

    /// Read the value and keep it, without a copy. Two of the same version are the same `Rc`.
    pub fn shared(&self) -> Rc<T> {
        self.with(|_| ());
        Rc::clone(&self.0.value.borrow())
    }

    /// Replace the value. Readers are told only if it is a different one.
    pub fn set(&self, value: T)
    where
        T: PartialEq,
    {
        if **self.0.value.borrow() != value {
            self.replace(value);
        }
    }

    /// Replace the value and tell the readers, whatever it was.
    pub fn replace(&self, value: T) {
        let old = self.0.value.replace(Rc::new(value));
        self.0.version.set(self.0.version.get().wrapping_add(1));
        self.0.readers.notify();
        drop(old);
    }

    /// Change a copy of the value and put it in place of the old one.
    ///
    /// It copies `T`. For a large collection, keep a signal per item, or the collection in an `Rc`.
    pub fn update(&self, f: impl FnOnce(&mut T))
    where
        T: Clone,
    {
        let mut value = T::clone(&self.0.value.borrow());
        f(&mut value);
        self.replace(value);
    }
}

struct MemoInner<T> {
    id: u64,
    this: Weak<Self>,
    compute: Box<dyn Fn() -> T>,
    value: RefCell<Rc<T>>,
    version: Cell<u64>,
    stale: Cell<bool>,
    running: Cell<bool>,
    reads: RefCell<Reads>,
    readers: Readers,
}

/// Clears the flag when dropped, also when the computation panics.
struct Done<'a>(&'a Cell<bool>);

impl Drop for Done<'_> {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

impl<T: PartialEq + 'static> Source for MemoInner<T> {
    fn refresh(&self) -> u64 {
        // A memo that reads itself sees its last value.
        if !self.stale.get() || self.running.get() {
            return self.version.get();
        }
        self.running.set(true);
        let _done = Done(&self.running);
        let old = self.reads.take();
        if old.changed() {
            old.unsubscribe(self.id);
            self.stale.set(false);
            let run = Run::start(Some(Reads::default()));
            let value = (self.compute)();
            let reads = run.finish();
            let this: Weak<dyn Observer> = Weak::<Self>::clone(&self.this);
            reads.subscribe(self.id, &this);
            self.reads.replace(reads);
            if **self.value.borrow() != value {
                self.value.replace(Rc::new(value));
                self.version.set(self.version.get().wrapping_add(1));
            }
        } else {
            self.reads.replace(old);
            self.stale.set(false);
        }
        self.version.get()
    }

    fn readers(&self) -> &Readers {
        &self.readers
    }
}

impl<T: 'static> Observer for MemoInner<T> {
    fn mark(&self) -> Vec<Rc<dyn Observer>> {
        if self.stale.replace(true) {
            Vec::new()
        } else {
            self.readers.alive()
        }
    }
}

impl<T> Drop for MemoInner<T> {
    fn drop(&mut self) {
        self.reads.get_mut().unsubscribe(self.id);
    }
}

/// A value computed from signals and other memos, and computed again only when one of them changed
/// and someone reads it.
pub struct Memo<T>(Rc<MemoInner<T>>);

impl<T> Clone for Memo<T> {
    fn clone(&self) -> Self {
        Self(Rc::clone(&self.0))
    }
}

impl<T: PartialEq + 'static> Memo<T> {
    /// Computes the value once now.
    pub fn new(compute: impl Fn() -> T + 'static) -> Self {
        let run = Run::start(Some(Reads::default()));
        let value = compute();
        let reads = run.finish();
        let inner = Rc::new_cyclic(|this| MemoInner {
            id: next_id(),
            this: Weak::clone(this),
            compute: Box::new(compute),
            value: RefCell::new(Rc::new(value)),
            version: Cell::new(0),
            stale: Cell::new(false),
            running: Cell::new(false),
            reads: RefCell::new(reads),
            readers: Readers::default(),
        });
        let this: Weak<dyn Observer> = Weak::<MemoInner<T>>::clone(&inner.this);
        inner.reads.borrow().subscribe(inner.id, &this);
        // A source set while `compute` ran would have found nobody to mark.
        let changed = inner.reads.borrow().changed();
        inner.stale.set(changed);
        Self(inner)
    }

    pub fn with<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        let version = self.0.refresh();
        let value = Rc::clone(&self.0.value.borrow());
        record(Rc::<MemoInner<T>>::clone(&self.0), version);
        f(&value)
    }

    pub fn get(&self) -> T
    where
        T: Clone,
    {
        self.with(T::clone)
    }
}

/// `F` is what runs when it goes stale, kept in the same allocation.
struct TrackerInner<F: ?Sized> {
    id: u64,
    this: Weak<dyn Observer>,
    reads: RefCell<Reads>,
    stale: Cell<bool>,
    on_stale: F,
}

impl<F: ?Sized + Fn()> TrackerInner<F> {
    fn mark_stale(&self) {
        if !self.stale.replace(true) {
            (self.on_stale)();
        }
    }
}

impl<F: Fn()> Observer for TrackerInner<F> {
    fn mark(&self) -> Vec<Rc<dyn Observer>> {
        self.mark_stale();
        Vec::new()
    }
}

impl<F: ?Sized> Drop for TrackerInner<F> {
    fn drop(&mut self) {
        self.reads.get_mut().unsubscribe(self.id);
    }
}

/// Runs code and knows when what it read has changed.
#[derive(Clone)]
pub struct Tracker(Rc<TrackerInner<dyn Fn()>>);

impl Tracker {
    /// `on_stale` is called once when something the last run read may have changed. It should only take
    /// note: it runs inside the `set` that caused it.
    pub fn new(on_stale: impl Fn() + 'static) -> Self {
        Self(Rc::new_cyclic(|this| {
            let this: Weak<dyn Observer> = Weak::<TrackerInner<_>>::clone(this);
            TrackerInner {
                id: next_id(),
                this,
                reads: RefCell::new(Reads::default()),
                stale: Cell::new(false),
                on_stale,
            }
        }))
    }

    /// Run `f` and remember what it reads, in place of what the last run read.
    pub fn observe<R>(&self, f: impl FnOnce() -> R) -> R {
        self.forget();
        let (result, reads) = collect(f);
        self.remember(reads);
        result
    }

    /// [`Self::observe`] with a tracker that is only made once there is something to remember: most
    /// elements of a tree read nothing that can change.
    pub(crate) fn observe_in<R, N: Fn() + 'static>(
        slot: &mut Option<Self>,
        on_stale: impl FnOnce() -> N,
        f: impl FnOnce() -> R,
    ) -> R {
        if let Some(tracker) = slot {
            return tracker.observe(f);
        }
        let (result, reads) = collect(f);
        if !reads.sources.is_empty() {
            slot.insert(Self::new(on_stale())).remember(reads);
        }
        result
    }

    fn forget(&self) {
        self.0.reads.take().unsubscribe(self.0.id);
        self.0.stale.set(false);
    }

    fn remember(&self, reads: Reads) {
        let inner = &self.0;
        reads.subscribe(inner.id, &inner.this);
        // Something that was read and then set during the run is out of date already.
        let changed = reads.changed();
        inner.reads.replace(reads);
        if changed {
            inner.mark_stale();
        }
    }

    /// Whether what the last run read has really changed. A memo that came to the same value has not.
    pub fn changed(&self) -> bool {
        if !self.0.stale.get() {
            return false;
        }
        let reads = self.0.reads.take();
        let changed = reads.changed();
        self.0.reads.replace(reads);
        self.0.stale.set(changed);
        changed
    }
}

/// Run `f` and collect what it reads.
fn collect<R>(f: impl FnOnce() -> R) -> (R, Reads) {
    let run = Run::start(Some(Reads::default()));
    let result = f();
    (result, run.finish())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counter() -> (Rc<Cell<u32>>, impl Fn() + 'static) {
        let count = Rc::new(Cell::new(0));
        let inner = Rc::clone(&count);
        (count, move || inner.set(inner.get() + 1))
    }

    #[test]
    fn a_memo_runs_only_when_read_after_a_change() {
        let (runs, ran) = counter();
        let a = Signal::new(1);
        let memo = Memo::new({
            let a = a.clone();
            move || {
                ran();
                a.get() + 1
            }
        });
        assert_eq!((memo.get(), runs.get()), (2, 1));
        a.set(5);
        a.set(6);
        assert_eq!(runs.get(), 1, "setting runs nothing");
        assert_eq!((memo.get(), memo.get(), runs.get()), (7, 7, 2));
        a.set(6);
        assert_eq!(
            (memo.get(), runs.get()),
            (7, 2),
            "the same value is no change"
        );
    }

    #[test]
    fn a_diamond_is_computed_once_and_never_seen_half_done() {
        let a = Signal::new(1);
        let double = Memo::new({
            let a = a.clone();
            move || a.get() * 2
        });
        let triple = Memo::new({
            let a = a.clone();
            move || a.get() * 3
        });
        let (runs, ran) = counter();
        let sum = Memo::new({
            let (a, double, triple) = (a.clone(), double, triple);
            move || {
                ran();
                assert_eq!(double.get() + triple.get(), a.get() * 5);
                double.get() + triple.get()
            }
        });
        a.set(4);
        assert_eq!((sum.get(), runs.get()), (20, 2));
    }

    #[test]
    fn an_equal_memo_stops_the_change() {
        let a = Signal::new(1);
        let even = Memo::new({
            let a = a.clone();
            move || a.get() % 2 == 0
        });
        let (marks, mark) = counter();
        let tracker = Tracker::new(mark);
        tracker.observe(|| even.get());
        a.set(3);
        assert_eq!(marks.get(), 1);
        assert!(!tracker.changed());
        a.set(4);
        assert!(
            tracker.changed(),
            "marked again after it was found unchanged"
        );
    }

    #[test]
    fn dependencies_follow_the_branch_taken() {
        let (which, left, right) = (Signal::new(true), Signal::new(1), Signal::new(2));
        let tracker = Tracker::new(|| {});
        let run = || tracker.observe(|| if which.get() { left.get() } else { right.get() });
        assert_eq!(run(), 1);
        right.set(20);
        assert!(!tracker.changed());
        which.set(false);
        assert!(tracker.changed());
        assert_eq!(run(), 20);
        left.set(10);
        assert!(!tracker.changed(), "the branch not taken is forgotten");
    }

    #[test]
    fn nested_and_untracked_reads_belong_to_whoever_asked() {
        let (a, b, c) = (Signal::new(0), Signal::new(0), Signal::new(0));
        let (outer, inner) = (Tracker::new(|| {}), Tracker::new(|| {}));
        outer.observe(|| {
            a.get();
            inner.observe(|| b.get());
            untracked(|| c.get());
        });
        b.set(1);
        assert!(inner.changed() && !outer.changed());
        c.set(1);
        assert!(!outer.changed());
        a.set(1);
        assert!(outer.changed());
    }

    #[test]
    fn a_value_set_while_it_is_being_read_is_seen_as_a_change() {
        let a = Signal::new(0);
        let tracker = Tracker::new(|| {});
        tracker.observe(|| {
            if a.get() == 0 {
                a.set(1);
            }
        });
        assert!(tracker.changed());
        a.with(|old| {
            a.set(old + 1);
            assert_eq!((*old, a.get()), (1, 2));
        });
    }

    #[test]
    fn dropped_readers_are_forgotten() {
        let a = Signal::new(0);
        for _ in 0..10 {
            let tracker = Tracker::new(|| {});
            tracker.observe(|| a.get());
        }
        assert!(a.0.readers.0.borrow().is_empty());
    }

    #[test]
    fn many_sources_are_each_recorded_once() {
        let all: Vec<Signal<usize>> = (0..200).map(Signal::new).collect();
        let tracker = Tracker::new(|| {});
        tracker.observe(|| {
            for _ in 0..3 {
                for s in &all {
                    s.get();
                }
            }
        });
        assert_eq!(tracker.0.reads.borrow().sources.len(), 200);
        for s in &all {
            s.update(|v| *v += 1);
            assert!(tracker.changed());
            tracker.observe(|| all.iter().map(Signal::get).sum::<usize>());
        }
    }

    #[test]
    fn a_panic_in_a_run_leaves_later_runs_right() {
        let a = Signal::new(0);
        let tracker = Tracker::new(|| {});
        #[expect(clippy::disallowed_methods, reason = "tests are built with unwinding")]
        let result = std::panic::catch_unwind(core::panic::AssertUnwindSafe(|| {
            tracker.observe(|| panic!("in the interface code"));
        }));
        assert!(result.is_err());
        tracker.observe(|| a.get());
        a.set(1);
        assert!(tracker.changed());
        assert!(RUNS.with(|r| r.borrow().is_empty()));
    }

    #[test]
    fn a_tracker_is_made_only_once_something_is_read() {
        let (stale, told) = counter();
        let a = Signal::new(1);
        let mut slot = None;
        Tracker::observe_in(&mut slot, || || {}, || 0);
        assert!(slot.is_none(), "nothing to remember");

        let told = Rc::new(told);
        let read = a.clone();
        Tracker::observe_in(
            &mut slot,
            {
                let told = Rc::clone(&told);
                move || move || told()
            },
            move || read.get(),
        );
        a.set(2);
        a.set(3);
        assert_eq!(stale.get(), 1, "told once");
        assert!(slot.as_ref().is_some_and(Tracker::changed));
    }

    #[test]
    fn what_is_set_while_it_is_read_leaves_a_new_tracker_stale() {
        let (stale, told) = counter();
        let a = Signal::new(1);
        let mut slot = None;
        Tracker::observe_in(
            &mut slot,
            || told,
            || {
                let seen = a.get();
                a.set(seen + 1);
            },
        );
        assert_eq!(stale.get(), 1);
    }
}
