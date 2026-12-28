//! A sparse, fixed-order hierarchy for the virtual list. Only branch
//! boundaries need storage. Subtrees are half-open ranges in preorder.

use super::{Button, Event, EventCx, Key, List, Point, Rc, Rows, Scroll, Signal, View};
use core::ops::Range;

/// A stable index in the source, independent of which branches are open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutlineRow {
    pub index: usize,
    pub parent: Option<usize>,
    pub depth: usize,
    pub branch: bool,
}

#[derive(Clone, PartialEq, Eq)]
struct Branch {
    span: Range<usize>,
    open: bool,
}

/// A contiguous slice of visible siblings, possibly ending in a branch.
#[derive(PartialEq, Eq)]
struct Run {
    span: Range<usize>,
    position: usize,
    parent: Option<usize>,
    depth: usize,
}

#[derive(Default, PartialEq, Eq)]
struct Index {
    branches: Vec<Branch>,
    runs: Vec<Run>,
    visible: usize,
}

impl Index {
    fn build(count: usize, branches: Vec<Branch>) -> Self {
        let mut runs = Vec::new();
        let mut visible = 0;
        let mut stack: Vec<&Range<usize>> = Vec::new();
        let mut emit = |span: Range<usize>, parents: &[&Range<usize>]| {
            if !span.is_empty() {
                let position = visible;
                visible += span.len();
                runs.push(Run {
                    span,
                    position,
                    parent: parents.last().map(|range| range.start),
                    depth: parents.len(),
                });
            }
        };
        let mut next = 0;
        for branch in &branches {
            let span = &branch.span;
            if span.start < next {
                continue;
            }
            while let Some(parent) = stack.last().filter(|p| p.end <= span.start) {
                emit(next..parent.end, &stack);
                next = parent.end;
                stack.pop();
            }
            emit(next..span.start + 1, &stack);
            if branch.open {
                stack.push(span);
                next = span.start + 1;
            } else {
                next = span.end;
            }
        }
        while let Some(parent) = stack.last() {
            emit(next..parent.end, &stack);
            next = parent.end;
            stack.pop();
        }
        emit(next..count, &stack);
        Self {
            branches,
            runs,
            visible,
        }
    }

    fn branch(&self, index: usize) -> Option<usize> {
        self.branches
            .binary_search_by_key(&index, |b| b.span.start)
            .ok()
    }

    fn row(&self, position: usize) -> Option<OutlineRow> {
        if position >= self.visible {
            return None;
        }
        let end = self.runs.partition_point(|run| run.position <= position);
        let run = self.runs.get(end.checked_sub(1)?)?;
        let index = run.span.start + (position - run.position);
        Some(OutlineRow {
            index,
            parent: run.parent,
            depth: run.depth,
            branch: self.branch(index).is_some(),
        })
    }

    fn position(&self, index: usize) -> Option<usize> {
        let run = self
            .runs
            .get(self.runs.partition_point(|run| run.span.end <= index))?;
        run.span
            .contains(&index)
            .then(|| run.position + (index - run.span.start))
    }
}

/// A forest with fixed row height. Rows have stable preorder indices. Only
/// visible rows and the list's small margin get views. Clones share state.
///
/// ```
/// use nodui_kit_core::view::{Outline, text};
/// let tree = Outline::new(1_000_000, [0..900_000, 1..10], 24.0).unwrap();
/// assert_eq!(tree.visible_count(), 100_001);
/// assert!(tree.toggle(0));
/// assert_eq!(tree.row(2).unwrap().index, 10);
/// let model = tree.clone();
/// let view = tree.view(move |row| {
///     let model = model.clone();
///     text(move || {
///         let marker = if !row.branch { " " } else if model.is_open(row.index) { "-" } else { "+" };
///         format!("{}{} {}", "  ".repeat(row.depth), marker, row.index)
///     })
/// });
/// ```
#[derive(Clone)]
pub struct Outline {
    count: usize,
    height: f32,
    index: Signal<Rc<Index>>,
    selected: Signal<Option<usize>>,
    pub scroll: Scroll,
}

impl Outline {
    /// Each range includes the branch itself and all its descendants.
    /// Supply branches in strictly increasing order of start. They start
    /// closed. Leaves need no entry. Reject crossing ranges, branches with
    /// no children, out-of-bounds indices and invalid heights.
    pub fn new(
        count: usize,
        spans: impl IntoIterator<Item = Range<usize>>,
        height: f32,
    ) -> Option<Self> {
        if !height.is_finite() || height < 1.0 {
            return None;
        }
        let mut ends = Vec::new();
        let mut previous = None;
        let mut branches = Vec::new();
        for span in spans {
            while ends.last().is_some_and(|&end| end <= span.start) {
                ends.pop();
            }
            if span.len() < 2
                || span.end > ends.last().copied().unwrap_or(count)
                || previous.is_some_and(|start| start >= span.start)
            {
                return None;
            }
            previous = Some(span.start);
            ends.push(span.end);
            branches.push(Branch { span, open: false });
        }
        Some(Self {
            count,
            height,
            index: Signal::new(Rc::new(Index::build(count, branches))),
            selected: Signal::new((count != 0).then_some(0)),
            scroll: Scroll::default(),
        })
    }

    /// The number of rows left after folding, including those outside the viewport.
    pub fn visible_count(&self) -> usize {
        self.index.get().visible
    }

    pub fn row(&self, position: usize) -> Option<OutlineRow> {
        self.index.get().row(position)
    }

    /// The visible position of a source index. Hidden rows return `None`.
    pub fn position(&self, index: usize) -> Option<usize> {
        self.index.get().position(index)
    }

    pub fn current(&self) -> Option<usize> {
        self.selected.get()
    }

    pub fn is_open(&self, index: usize) -> bool {
        let data = self.index.get();
        data.branch(index)
            .and_then(|i| data.branches.get(i))
            .is_some_and(|branch| branch.open)
    }

    fn sync_height(&self) {
        self.scroll
            .content
            .set(self.visible_count() as f64 * f64::from(self.height));
    }

    /// Select a visible source row and bring it into view after layout.
    pub fn select(&self, index: usize) -> bool {
        let Some(position) = self.position(index) else {
            return false;
        };
        self.selected.set(Some(index));
        self.sync_height();
        let height = f64::from(self.height);
        let start = position as f64 * height;
        let low = (start + height - self.scroll.view.get()).min(start);
        self.scroll.scroll_to(self.scroll.at().clamp(low, start));
        true
    }

    /// Open or close a visible branch. Keep nested expansion choices. A
    /// hidden selection moves to the folded branch. Keep the top row in place
    /// unless it too was folded away or the new end is above the viewport.
    pub fn toggle(&self, index: usize) -> bool {
        let old = self.index.get();
        let Some(i) = old.branch(index) else {
            return false;
        };
        let Some(position) = old.position(index) else {
            return false;
        };
        let height = f64::from(self.height);
        let offset = self.scroll.at();
        let first = (offset / height) as usize;
        let anchor = old.row(first);
        let mut branches = old.branches.clone();
        let Some(branch) = branches.get_mut(i) else {
            return false;
        };
        branch.open = !branch.open;
        let next = Index::build(self.count, branches);
        if self
            .current()
            .is_some_and(|current| next.position(current).is_none())
        {
            self.selected.set(Some(index));
        }
        let top = anchor
            .and_then(|row| next.position(row.index))
            .map_or(position as f64 * height, |pos| {
                pos as f64 * height + (offset - first as f64 * height)
            });
        self.index.set(Rc::new(next));
        self.sync_height();
        self.scroll.scroll_to(top);
        true
    }

    /// The builder receives stable metadata once per mount. Read
    /// `current` and `is_open` in reactive properties for changing styles.
    pub fn view(&self, row: impl Fn(OutlineRow) -> View + 'static) -> View {
        let model = self.clone();
        View::new(
            List {
                rows: Rows::Outline(Box::new(Input {
                    model: self.clone(),
                    pressed: None,
                })),
                scroll: self.scroll.clone(),
                row: Box::new(move |index| {
                    let data = model.index.get();
                    let item = data.position(index).and_then(|pos| data.row(pos));
                    item.map_or_else(super::empty, &row)
                }),
            },
            Vec::new(),
        )
    }
}

pub(super) struct Input {
    pub(super) model: Outline,
    pressed: Option<usize>,
}

impl Input {
    pub(super) fn height(&self) -> f32 {
        self.model.height
    }

    // Find the first run once, then walk only the requested siblings.
    pub(super) fn keys(&self, window: Range<usize>) -> Vec<u64> {
        let data = self.model.index.get();
        let first = data
            .runs
            .partition_point(|run| run.position + run.span.len() <= window.start);
        let mut keys = Vec::with_capacity(window.len());
        for run in data
            .runs
            .iter()
            .skip(first)
            .take_while(|r| r.position < window.end)
        {
            let from = run.span.start + window.start.saturating_sub(run.position);
            let len = (window.end - run.position).min(run.span.len());
            keys.extend((from..run.span.start + len).map(|key| key as u64));
        }
        keys
    }

    fn key(&self, key: &Key) -> bool {
        let model = &self.model;
        let Some(index) = model.current() else {
            return false;
        };
        let Some(pos) = model.position(index) else {
            return false;
        };
        let last = model.visible_count() - 1;
        let page = (model.scroll.view.get() / f64::from(model.height)).max(1.0) as usize;
        let target = match key {
            Key::Home => 0,
            Key::End => last,
            Key::Up => pos.saturating_sub(1),
            Key::Down => (pos + 1).min(last),
            Key::PageUp => pos.saturating_sub(page),
            Key::PageDown => pos.saturating_add(page).min(last),
            Key::Right if model.is_open(index) => pos + 1,
            Key::Left if !model.is_open(index) => {
                return model
                    .row(pos)
                    .and_then(|row| row.parent)
                    .is_some_and(|parent| model.select(parent));
            }
            Key::Enter | Key::Space | Key::Left | Key::Right => {
                return model.toggle(index) && model.select(index);
            }
            _ => return false,
        };
        model.row(target).is_some_and(|row| model.select(row.index))
    }

    fn hit(&self, cx: &EventCx, point: Point) -> Option<usize> {
        let size = cx.size();
        if !(0.0..size.width).contains(&point.x) || !(0.0..size.height).contains(&point.y) {
            return None;
        }
        let y = f64::from(point.y) + self.model.scroll.shown();
        if y < 0.0 {
            return None;
        }
        self.model
            .row((y / f64::from(self.height())) as usize)
            .map(|row| row.index)
    }

    pub(super) fn event(&mut self, cx: &mut EventCx, event: &Event) -> bool {
        match event {
            Event::Key { key, modifiers } => {
                *modifiers == crate::event::Modifiers::NONE && self.key(key)
            }
            Event::PointerDown {
                pointer,
                button: Button::Primary,
            } => {
                self.pressed = self.hit(cx, pointer.position);
                if self.pressed.is_some() {
                    cx.capture_press();
                }
                self.pressed.is_some()
            }
            Event::PointerUp {
                pointer,
                button: Button::Primary,
            } => {
                let Some(index) = self.pressed.take() else {
                    return false;
                };
                if self.hit(cx, pointer.position) == Some(index) {
                    self.model.select(index);
                    self.model.toggle(index);
                }
                true
            }
            Event::PointerCancel | Event::Focus(false) => self.pressed.take().is_some(),
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{Modifiers, Pointer, PointerKind};
    use crate::geometry::{Rect, Size};
    use crate::scene::{Command, FixedMeasurer};
    use crate::tree::{NodeId, Ui};
    use crate::view::text;

    fn mount(tree: &Outline) -> Ui {
        let model = tree.clone();
        let view = tree.view(move |row| {
            let model = model.clone();
            text(move || {
                let index = row.index;
                let picked = if model.current() == Some(index) {
                    "*"
                } else {
                    ""
                };
                let open = if model.is_open(index) { "+" } else { "" };
                format!("{picked}{index}{open}")
            })
        });
        let mut ui = Ui::new(view, Size::new(240.0, 120.0), Rc::new(FixedMeasurer));
        ui.update();
        ui
    }

    fn id(ui: &Ui, label: &str) -> NodeId {
        ui.semantics()
            .into_iter()
            .find(|node| node.semantics.label.as_deref() == Some(label))
            .unwrap()
            .id
    }

    fn frame(ui: &Ui) -> Vec<(Point, Rect, Vec<Command>)> {
        let mut result = Vec::new();
        ui.replay_all(|part| result.push((part.origin, part.clip, part.commands.to_vec())));
        result
    }

    #[test]
    fn every_combination_of_seven_branches_matches_a_flat_walk() {
        let spans = [0..20, 1..13, 2..6, 8..13, 13..18, 21..28, 24..27];
        for mask in 0..128 {
            let model = Outline::new(30, spans.clone(), 20.0).unwrap();
            let mut closed: Vec<&Range<usize>> = Vec::new();
            for (bit, span) in spans.iter().enumerate() {
                if mask & (1 << bit) != 0 {
                    let visible = !closed.iter().any(|parent| parent.contains(&span.start));
                    assert_eq!(model.toggle(span.start), visible);
                } else {
                    closed.push(span);
                }
            }
            let mut expected = Vec::new();
            for index in 0..30 {
                let below = |span: &&Range<usize>| span.start < index && span.end > index;
                if closed.iter().copied().any(|span| below(&span)) {
                    assert_eq!(model.position(index), None);
                    continue;
                }
                let ancestors: Vec<_> = spans.iter().filter(below).collect();
                let row = OutlineRow {
                    index,
                    parent: ancestors.last().map(|span| span.start),
                    depth: ancestors.len(),
                    branch: spans.iter().any(|span| span.start == index),
                };
                assert_eq!(model.position(index), Some(expected.len()));
                assert_eq!(model.row(expected.len()), Some(row));
                expected.push(index as u64);
            }
            assert_eq!(model.visible_count(), expected.len());
            let input = Input {
                model,
                pressed: None,
            };
            for start in 0..=expected.len() {
                let stop = (start + 7).min(expected.len());
                assert_eq!(input.keys(start..stop), &expected[start..stop]);
            }
        }
    }

    #[test]
    fn invalid_subtrees_are_rejected_and_empty_forests_stay_empty() {
        for spans in [
            vec![0..4, 2..5],
            vec![1..5, 1..3],
            vec![3..6, 0..2],
            vec![0..1, 2..4],
            vec![0..2, 3..8],
            vec![0..2, 3..7],
        ] {
            assert!(Outline::new(6, spans, 20.0).is_none());
        }
        for height in [f32::NAN, f32::INFINITY, 0.0, -1.0] {
            assert!(Outline::new(10, [], height).is_none());
        }
        let tree = Outline::new(0, [], 20.0).unwrap();
        assert_eq!(tree.current(), None);
        assert!(tree.row(0).is_none());
        assert!(!tree.toggle(0));
        assert!(!tree.select(0));
        assert_eq!(mount(&tree).len(), 1);
    }

    #[test]
    fn closing_a_subtree_above_the_view_recovers_the_folded_row() {
        let model = Outline::new(1_000_000, [1..990_000, 3..30], 21.25).unwrap();
        let mut ui = mount(&model);
        assert!(model.toggle(1));
        assert!(model.select(880_000));
        ui.update();
        assert!(model.toggle(1));
        ui.update();
        assert_eq!(model.current(), Some(1));
        assert_eq!(ui.bounds(id(&ui, "*1")).unwrap().min.y, 0.0);
        assert_eq!(frame(&ui), frame(&mount(&model)));
    }

    #[test]
    fn collapsed_ancestors_keep_inner_choices_and_adopt_the_selection() {
        let tree = Outline::new(20, [0..10, 1..5, 5..10, 7..10, 11..15], 20.0).unwrap();
        assert_eq!(tree.visible_count(), 8);
        assert!(!tree.toggle(1));
        assert!(!tree.select(9));
        for index in [0, 5, 7] {
            assert!(tree.toggle(index));
        }
        assert_eq!(
            tree.row(6),
            Some(OutlineRow {
                index: 9,
                depth: 3,
                parent: Some(7),
                branch: false
            })
        );
        assert_eq!(tree.row(7).unwrap().parent, None);
        assert!(tree.select(9));
        assert!(tree.toggle(0));
        assert_eq!(tree.current(), Some(0));
        assert!(tree.position(9).is_none());
        assert!(tree.toggle(0));
        assert_eq!(tree.position(9), Some(6));
        assert!(!tree.toggle(9));
        assert!(!tree.select(20));
        assert!(tree.row(tree.visible_count()).is_none());
        assert!(tree.position(usize::MAX).is_none());
    }

    #[test]
    fn a_hundred_million_items_only_mount_the_view_and_margin() {
        let tree = Outline::new(100_000_000, [0..95_000_000, 1..50_000_000], 20.0).unwrap();
        let mut ui = mount(&tree);
        assert_eq!(ui.len(), 11);
        assert!(tree.select(98_000_000));
        ui.update();
        assert_eq!(ui.len(), 15);
        tree.scroll.scroll_to(tree.scroll.at() + 3.75);
        ui.update();
        let last = id(&ui, "*98000000");
        let before = ui.bounds(last).unwrap();
        assert_eq!(ui.len(), 16);
        assert!(tree.toggle(0));
        ui.update();
        assert_eq!(ui.work().built, 0);
        assert_eq!(ui.bounds(last), Some(before));
        assert_eq!(ui.len(), 16);
        assert_eq!(frame(&ui), frame(&mount(&tree)));
        assert!(tree.toggle(1));
        ui.update();
        assert_eq!(ui.bounds(last), Some(before));
        assert_eq!(ui.work().built, 0);
        assert!(tree.index.get().runs.len() <= 5);
        assert!(ui.update().is_empty());
        assert_eq!(ui.work().laid_out, 0);
    }

    #[test]
    fn a_fold_keeps_sibling_identity_and_repaints_the_right_rows() {
        let tree = Outline::new(15, [0..4, 5..9], 20.0).unwrap();
        let mut ui = mount(&tree);
        let sibling = id(&ui, "4");
        assert!(tree.toggle(0));
        ui.update();
        assert_eq!(id(&ui, "4"), sibling);
        assert_eq!(ui.bounds(sibling).unwrap().min.y, 80.0);
        assert_eq!(frame(&ui), frame(&mount(&tree)));
        assert!(tree.select(1));
        ui.update();
        assert_eq!(ui.work().built, 0);
        assert_eq!(frame(&ui), frame(&mount(&tree)));
        assert!(tree.toggle(0));
        ui.update();
        assert_eq!(ui.bounds(sibling).unwrap().min.y, 20.0);
        assert_eq!(frame(&ui), frame(&mount(&tree)));
    }

    #[test]
    fn keys_navigate_visible_rows_and_restore_parents() {
        let tree = Outline::new(2_000, [0..1000, 1..100], 20.0).unwrap();
        let mut ui = mount(&tree);
        for (key, selected) in [
            (Key::Tab, 0),
            (Key::Right, 0),
            (Key::Right, 1),
            (Key::Enter, 1),
            (Key::Down, 2),
            (Key::Left, 1),
            (Key::Left, 1),
            (Key::Down, 100),
            (Key::Up, 1),
            (Key::Left, 0),
            (Key::Space, 0),
            (Key::PageDown, 1005),
            (Key::End, 1999),
            (Key::PageUp, 1993),
            (Key::Home, 0),
        ] {
            assert!(ui.event(&Event::Key {
                key,
                modifiers: Modifiers::NONE
            }));
            ui.update();
            assert_eq!(tree.current(), Some(selected));
            assert_eq!(frame(&ui), frame(&mount(&tree)));
        }
        assert!(!ui.event(&Event::Key {
            key: Key::Right,
            modifiers: Modifiers {
                command: true,
                ..Modifiers::NONE
            }
        }));
        assert!(!tree.is_open(0));
    }

    #[test]
    fn a_touch_pan_or_reordered_press_does_not_activate_a_different_row() {
        let tree = Outline::new(100, [0..4, 4..8], 20.0).unwrap();
        let mut ui = mount(&tree);
        let pointer = Pointer {
            kind: PointerKind::Touch,
            ..Pointer::mouse(8.0, 25.0)
        };
        let down = Event::PointerDown {
            pointer,
            button: Button::Primary,
        };
        let up = Event::PointerUp {
            pointer,
            button: Button::Primary,
        };
        assert!(ui.event(&down));
        ui.event(&Event::PointerMove(Pointer {
            position: Point::new(8.0, 0.0),
            ..pointer
        }));
        ui.event(&up);
        ui.update();
        assert!(!tree.is_open(4));
        assert_eq!(tree.current(), Some(0));
        tree.scroll.scroll_to(0.0);
        ui.update();
        assert!(ui.event(&down));
        tree.toggle(0);
        ui.update();
        ui.event(&up);
        assert_eq!(tree.current(), Some(0));
        tree.toggle(0);
        ui.update();
        assert!(ui.event(&down));
        assert!(ui.event(&up));
        ui.update();
        assert_eq!(tree.current(), Some(4));
        assert!(tree.is_open(4));
        assert_eq!(frame(&ui), frame(&mount(&tree)));
    }
}
