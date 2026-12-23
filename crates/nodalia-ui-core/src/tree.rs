//! The retained element tree: layout, painting and events, each only where something changed.
//!
//! Every element keeps its size, its place and the commands it drew. Two [`Tracker`]s per element
//! record the signals its layout and its painting read. [`Ui::update`] then
//!
//! 1. lays out again the elements whose layout read something that changed, from the top down, and
//!    their parents only when a size came out different;
//! 2. moves what has to move, without painting it again;
//! 3. paints the elements whose painting read something that changed;
//! 4. returns the [`Region`] of the window where the result differs from the last frame.

use alloc::rc::Rc;
use core::cell::RefCell;
use core::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

use crate::access::{SemanticNode, Semantics};
use crate::event::{Event, Key};
use crate::geometry::{Constraints, Point, Rect, Size};
use crate::reactive::{Tracker, untracked};
use crate::region::Region;
use crate::scene::{Command, Painter, TextMeasurer, TextStyle};
use crate::view::View;

/// Elements nested deeper than this are left out: layout recurses, and the stack is finite.
pub const MAX_DEPTH: u32 = 256;

/// Rounds of layout in one update. Layout that keeps setting what it reads goes on in the next one.
const MAX_ROUNDS: usize = 8;

/// Names an element. It is never given to another one, even after the element is gone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId {
    index: u32,
    generation: u32,
}

impl NodeId {
    /// The id as one number, for hosts that need it.
    pub fn to_u64(self) -> u64 {
        (u64::from(self.generation) << 32) | u64::from(self.index)
    }
}

/// How an element behaves. Elements in this crate are built from functions in [`crate::view`]; an app
/// implements this for a kind of element they cannot express.
///
/// Whatever `layout` and `paint` read from signals is what makes them run again.
pub trait Widget: 'static {
    /// Lay out and place the children, and return a size within the constraints.
    fn layout(&mut self, cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size;

    /// Draw the element, from (0, 0) to `size`. Children are drawn after it.
    fn paint(&self, _painter: &mut Painter, _size: Size) {}

    /// Returns whether the event was used. An event nobody used goes on to the parent.
    fn event(&mut self, _cx: &mut EventCx, _event: &Event) -> bool {
        false
    }

    fn semantics(&self) -> Option<Semantics> {
        None
    }

    /// Whether children are cut off at the edges of the element.
    fn clips(&self) -> bool {
        false
    }

    /// Whether the element can have the keyboard.
    fn focusable(&self) -> bool {
        false
    }
}

struct Node {
    parent: Option<NodeId>,
    depth: u32,
    children: Vec<NodeId>,
    key: u64,
    flex: f32,
    /// Absent only while one of its methods runs.
    widget: Option<Box<dyn Widget>>,
    layout_reads: Tracker,
    paint_reads: Tracker,
    needs_layout: bool,
    needs_paint: bool,
    constraints: Option<Constraints>,
    size: Size,
    /// From the parent's corner.
    offset: Point,
    /// In the window.
    origin: Point,
    /// What of the window this element may draw on, and what of it the children may.
    clip: Rect,
    child_clip: Rect,
    positioned: bool,
    /// Placed somewhere else, or cut differently, since it was last painted.
    displaced: bool,
    commands: Vec<Command>,
    revision: u64,
    /// The bounds of the commands, in the element.
    ink: Rect,
    /// Where on the window they were the last time a frame was made.
    painted: Rect,
}

#[derive(Default)]
struct Slot {
    generation: u32,
    node: Option<Box<Node>>,
}

/// The elements whose trackers went stale since the last update.
#[derive(Default)]
struct Queue {
    layout: RefCell<Vec<NodeId>>,
    paint: RefCell<Vec<NodeId>>,
    wake: RefCell<Option<Rc<dyn Fn()>>>,
}

impl Queue {
    fn push(&self, list: &RefCell<Vec<NodeId>>, id: NodeId) {
        let first = self.is_empty();
        list.borrow_mut().push(id);
        if first {
            let wake = self.wake.borrow().clone();
            if let Some(wake) = wake {
                wake();
            }
        }
    }

    fn is_empty(&self) -> bool {
        self.layout.borrow().is_empty() && self.paint.borrow().is_empty()
    }
}

/// How much work an update did. The numbers do not depend on the machine, so tests can hold them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Work {
    /// Elements created.
    pub built: usize,
    pub laid_out: usize,
    /// Elements that kept their commands and went somewhere else.
    pub moved: usize,
    pub painted: usize,
    /// Texts measured.
    pub measured: usize,
}

/// An element with commands, on its way to a renderer.
#[derive(Clone, Copy, Debug)]
pub struct Placed<'a> {
    pub id: NodeId,
    /// Where the element's (0, 0) is in the window.
    pub origin: Point,
    /// Nothing may be drawn outside this rectangle of the window.
    pub clip: Rect,
    pub commands: &'a [Command],
    /// Different whenever the commands of this element are, so that a renderer can keep what it made.
    pub revision: u64,
}

/// A window's worth of interface.
pub struct Ui {
    slots: Vec<Slot>,
    free: Vec<u32>,
    root: Option<NodeId>,
    size: Size,
    measurer: Rc<dyn TextMeasurer>,
    queue: Rc<Queue>,
    /// Elements whose place has to be worked out again.
    unplaced: Vec<NodeId>,
    /// Elements to paint or to compare with what they drew before.
    touched: Vec<NodeId>,
    damage: Region,
    work: Work,
    built: usize,
    focus: Option<NodeId>,
    capture: Option<NodeId>,
    /// The elements under the pointer, outermost first.
    hovered: Vec<NodeId>,
}

impl Ui {
    /// Build `view` in a window of `size`.
    pub fn new(view: View, size: Size, measurer: Rc<dyn TextMeasurer>) -> Self {
        let mut ui = Self {
            slots: Vec::new(),
            free: Vec::new(),
            root: None,
            size,
            measurer,
            queue: Rc::default(),
            unplaced: Vec::new(),
            touched: Vec::new(),
            damage: Region::default(),
            work: Work::default(),
            built: 0,
            focus: None,
            capture: None,
            hovered: Vec::new(),
        };
        ui.root = ui.build(view, None, 0);
        ui.unplaced.extend(ui.root);
        ui.damage.add(Rect::from_size(Point::ZERO, size));
        ui
    }

    /// Call `wake` when there is something to update and there was nothing before, so that the host
    /// asks for a frame only then.
    pub fn on_wake(&self, wake: impl Fn() + 'static) {
        self.queue.wake.replace(Some(Rc::new(wake)));
    }

    /// Whether [`Self::update`] has anything to do.
    pub fn needs_update(&self) -> bool {
        !self.queue.is_empty() || !self.damage.is_empty() || self.root_needs_layout()
    }

    fn root_needs_layout(&self) -> bool {
        self.root
            .and_then(|r| self.node(r))
            .is_some_and(|n| n.needs_layout)
    }

    pub fn size(&self) -> Size {
        self.size
    }

    pub fn resize(&mut self, size: Size) {
        if size != self.size {
            self.size = size;
            self.damage.clear();
            self.damage.add(Rect::from_size(Point::ZERO, size));
            if let Some(root) = self.root {
                self.request_layout(root);
            }
        }
    }

    /// Lay out and paint everything again: the fonts or the scale changed.
    pub fn invalidate_all(&mut self) {
        let ids: Vec<NodeId> = self.ids().collect();
        for id in ids {
            self.request_layout(id);
            self.request_paint(id);
        }
        self.damage.add(Rect::from_size(Point::ZERO, self.size));
    }

    /// How many elements there are.
    pub fn len(&self) -> usize {
        self.slots.iter().filter(|s| s.node.is_some()).count()
    }

    pub fn is_empty(&self) -> bool {
        self.root.is_none()
    }

    /// What the last [`Self::update`] did.
    pub fn work(&self) -> Work {
        self.work
    }

    fn ids(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.slots.iter().enumerate().filter_map(|(i, s)| {
            s.node.as_ref()?;
            Some(NodeId {
                index: u32::try_from(i).ok()?,
                generation: s.generation,
            })
        })
    }

    fn node(&self, id: NodeId) -> Option<&Node> {
        let slot = self.slots.get(id.index as usize)?;
        (slot.generation == id.generation)
            .then_some(slot.node.as_deref())
            .flatten()
    }

    fn node_mut(&mut self, id: NodeId) -> Option<&mut Node> {
        let slot = self.slots.get_mut(id.index as usize)?;
        (slot.generation == id.generation)
            .then_some(slot.node.as_deref_mut())
            .flatten()
    }

    /// The rectangle of an element in the window, before clipping.
    pub fn bounds(&self, id: NodeId) -> Option<Rect> {
        self.node(id).map(|n| Rect::from_size(n.origin, n.size))
    }

    // ---------------------------------------------------------------- building

    fn build(&mut self, view: View, parent: Option<NodeId>, depth: u32) -> Option<NodeId> {
        if depth >= MAX_DEPTH {
            return None;
        }
        let index = if let Some(index) = self.free.pop() {
            index
        } else {
            let index = u32::try_from(self.slots.len()).ok()?;
            self.slots.push(Slot::default());
            index
        };
        let id = NodeId {
            index,
            generation: self.slots.get(index as usize)?.generation,
        };
        let tracker = |layout: bool| {
            let queue = Rc::downgrade(&self.queue);
            Tracker::new(move || {
                if let Some(queue) = queue.upgrade() {
                    let list = if layout { &queue.layout } else { &queue.paint };
                    queue.push(list, id);
                }
            })
        };
        let node = Node {
            parent,
            depth,
            children: Vec::new(),
            key: view.key,
            flex: view.flex,
            widget: Some(view.widget),
            layout_reads: tracker(true),
            paint_reads: tracker(false),
            needs_layout: true,
            needs_paint: true,
            constraints: None,
            size: Size::ZERO,
            offset: Point::ZERO,
            origin: Point::ZERO,
            clip: Rect::EMPTY,
            child_clip: Rect::EMPTY,
            positioned: false,
            displaced: false,
            commands: Vec::new(),
            revision: 0,
            ink: Rect::EMPTY,
            painted: Rect::EMPTY,
        };
        self.slots.get_mut(index as usize)?.node = Some(Box::new(node));
        self.built += 1;
        self.touched.push(id);
        let children: Vec<NodeId> = view
            .children
            .into_iter()
            .filter_map(|child| self.build(child, Some(id), depth + 1))
            .collect();
        if let Some(node) = self.node_mut(id) {
            node.children = children;
        }
        Some(id)
    }

    fn remove(&mut self, id: NodeId) {
        let mut pending = vec![id];
        while let Some(id) = pending.pop() {
            let Some(slot) = self.slots.get_mut(id.index as usize) else {
                continue;
            };
            if slot.generation != id.generation {
                continue;
            }
            let Some(node) = slot.node.take() else {
                continue;
            };
            // A slot that ran out of generations is retired instead of naming two elements alike.
            if let Some(next) = slot.generation.checked_add(1) {
                slot.generation = next;
                self.free.push(id.index);
            }
            self.damage.add(node.painted);
            pending.extend(node.children);
            self.focus = self.focus.filter(|f| *f != id);
            self.capture = self.capture.filter(|c| *c != id);
            self.hovered.retain(|h| *h != id);
        }
    }

    // ---------------------------------------------------------------- updating

    fn request_layout(&mut self, id: NodeId) {
        if let Some(node) = self.node_mut(id)
            && !node.needs_layout
        {
            node.needs_layout = true;
            self.queue.push(&self.queue.layout, id);
        }
    }

    fn request_paint(&mut self, id: NodeId) {
        if let Some(node) = self.node_mut(id)
            && !node.needs_paint
        {
            node.needs_paint = true;
            self.queue.push(&self.queue.paint, id);
        }
    }

    /// Bring everything up to date and return what has to be drawn again. Empty means that the window
    /// already shows the right thing.
    pub fn update(&mut self) -> Region {
        self.work = Work::default();
        for _ in 0..MAX_ROUNDS {
            if !self.layout_round() {
                break;
            }
        }
        self.place();
        self.paint();
        // The constructor builds before the first update.
        self.work.built = core::mem::take(&mut self.built);
        core::mem::take(&mut self.damage)
    }

    /// Lay out what needs it. Returns whether it did anything.
    fn layout_round(&mut self) -> bool {
        // From the top: a parent that drops a child must do so before the child runs again, since
        // what the child reads may be gone.
        let mut pending: BinaryHeap<Reverse<(u32, NodeId)>> = BinaryHeap::new();
        let queued = self.queue.layout.take();
        for id in queued.into_iter().chain(self.root) {
            if let Some(node) = self.node_mut(id) {
                node.needs_layout |= node.layout_reads.changed();
                if node.needs_layout {
                    pending.push(Reverse((node.depth, id)));
                }
            }
        }
        let any = !pending.is_empty();
        while let Some(Reverse((_, id))) = pending.pop() {
            let window = Constraints::tight(self.size);
            let root = self.root == Some(id);
            let Some(node) = self.node(id) else { continue };
            let known = if root { Some(window) } else { node.constraints };
            // Never laid out: its parent has not asked for it, and will if it wants it.
            let (true, Some(constraints)) = (node.needs_layout || root, known) else {
                continue;
            };
            let (parent, old) = (node.parent, node.size);
            if self.layout_node(id, constraints) != old
                && let Some(parent) = parent
                && let Some(node) = self.node_mut(parent)
            {
                node.needs_layout = true;
                pending.push(Reverse((node.depth, parent)));
            }
        }
        any
    }

    fn layout_node(&mut self, id: NodeId, constraints: Constraints) -> Size {
        let Some(node) = self.node_mut(id) else {
            return Size::ZERO;
        };
        if !node.needs_layout && node.constraints == Some(constraints) {
            return node.size;
        }
        let Some(mut widget) = node.widget.take() else {
            return node.size;
        };
        node.needs_layout = false;
        node.constraints = Some(constraints);
        let reads = node.layout_reads.clone();
        self.work.laid_out += 1;
        let mut cx = LayoutCx { ui: self, id };
        let size = reads.observe(|| widget.layout(&mut cx, constraints));
        let size = constraints.constrain(size);
        if let Some(node) = self.node_mut(id) {
            node.widget = Some(widget);
            if node.size != size {
                node.size = size;
                node.needs_paint = true;
                self.touched.push(id);
                self.unplaced.push(id);
            }
        }
        size
    }

    /// Work out where the elements that moved are now.
    fn place(&mut self) {
        let mut unplaced = core::mem::take(&mut self.unplaced);
        unplaced.sort_by_key(|id| self.node(*id).map_or(u32::MAX, |n| n.depth));
        let mut pending = Vec::new();
        for start in unplaced {
            pending.push(start);
            while let Some(id) = pending.pop() {
                let Some(node) = self.node(id) else { continue };
                let (origin, clip) = match node.parent {
                    None => (Point::ZERO, Rect::from_size(Point::ZERO, self.size)),
                    // A parent that was never placed places its children when it is.
                    Some(parent) => match self.node(parent) {
                        Some(p) if p.positioned => (p.origin + node.offset, p.child_clip),
                        _ => continue,
                    },
                };
                let child_clip = if node.widget.as_ref().is_some_and(|w| w.clips()) {
                    clip.intersect(&Rect::from_size(origin, node.size))
                } else {
                    clip
                };
                let same = node.positioned && node.origin == origin && node.clip == clip;
                if same && node.child_clip == child_clip {
                    continue;
                }
                pending.extend_from_slice(&node.children);
                if let Some(node) = self.node_mut(id) {
                    let first = !node.positioned;
                    node.positioned = true;
                    node.origin = origin;
                    node.clip = clip;
                    node.child_clip = child_clip;
                    if !same {
                        node.displaced = true;
                        self.touched.push(id);
                        self.work.moved += usize::from(!first);
                    }
                }
            }
        }
    }

    fn paint(&mut self) {
        let mut touched = core::mem::take(&mut self.touched);
        for id in self.queue.paint.take() {
            if let Some(node) = self.node_mut(id) {
                node.needs_paint |= node.paint_reads.changed();
                if node.needs_paint {
                    touched.push(id);
                }
            }
        }
        for id in touched {
            let Some(node) = self.node_mut(id) else {
                continue;
            };
            if !node.positioned {
                // Not on the window. It is painted when its parent places it.
                continue;
            }
            let mut redrawn = false;
            if core::mem::take(&mut node.needs_paint)
                && let Some(widget) = &node.widget
            {
                let mut painter = Painter::default();
                let size = node.size;
                node.paint_reads
                    .observe(|| widget.paint(&mut painter, size));
                if painter.commands != node.commands {
                    node.commands = painter.commands;
                    node.revision += 1;
                    node.ink = node
                        .commands
                        .iter()
                        .fold(Rect::EMPTY, |r, c| r.union(&c.bounds()));
                    redrawn = true;
                }
                self.work.painted += 1;
            }
            let Some(node) = self.node_mut(id) else {
                continue;
            };
            let old = node.painted;
            let new = node.ink.translate(node.origin).intersect(&node.clip);
            node.painted = new;
            // An element larger than its clip shows other pixels in the same rectangle when it moves,
            // so the rectangle alone does not say whether anything changed.
            if core::mem::take(&mut node.displaced) || redrawn {
                self.damage.add(old);
                self.damage.add(new);
            }
        }
    }

    // ---------------------------------------------------------------- drawing

    /// Hand every element with something to draw inside `region` to `draw`, in painting order.
    ///
    /// Painting a frame is: fill the rectangles of the region with the window's background, then draw
    /// these, cut to `clip` and to the region.
    pub fn replay(&self, region: &Region, mut draw: impl FnMut(Placed<'_>)) {
        self.visit(|id, node| {
            if !node.commands.is_empty() && region.intersects(&node.painted) {
                draw(Placed {
                    id,
                    origin: node.origin,
                    clip: node.clip,
                    commands: &node.commands,
                    revision: node.revision,
                });
            }
        });
    }

    /// Everything, for a renderer that keeps nothing.
    pub fn replay_all(&self, draw: impl FnMut(Placed<'_>)) {
        let mut region = Region::default();
        region.add(Rect::from_size(Point::ZERO, self.size));
        self.replay(&region, draw);
    }

    /// Parents before children, and children in order.
    fn visit<'a>(&'a self, mut f: impl FnMut(NodeId, &'a Node)) {
        let mut pending: Vec<NodeId> = self.root.into_iter().collect();
        while let Some(id) = pending.pop() {
            if let Some(node) = self.node(id)
                && node.positioned
            {
                f(id, node);
                pending.extend(node.children.iter().rev());
            }
        }
    }

    /// The accessibility tree.
    pub fn semantics(&self) -> Vec<SemanticNode> {
        let mut nodes = Vec::new();
        let mut inside: HashMap<NodeId, NodeId> = HashMap::new();
        self.visit(|id, node| {
            let above = node.parent.and_then(|p| inside.get(&p).copied());
            let widget = node.widget.as_ref();
            if let Some(semantics) = widget.and_then(|w| untracked(|| w.semantics())) {
                nodes.push(SemanticNode {
                    id,
                    parent: above,
                    bounds: Rect::from_size(node.origin, node.size).intersect(&node.clip),
                    focused: self.focus == Some(id),
                    focusable: widget.is_some_and(|w| w.focusable()),
                    semantics,
                });
                inside.insert(id, id);
            } else if let Some(above) = above {
                inside.insert(id, above);
            }
        });
        nodes
    }

    /// The tree as text, one element per line: for diagnosis.
    pub fn dump(&self) -> String {
        use core::fmt::Write as _;
        let mut out = String::new();
        self.visit(|id, node| {
            let r = Rect::from_size(node.origin, node.size);
            let what = node
                .widget
                .as_ref()
                .and_then(|w| untracked(|| w.semantics()))
                .map_or_else(String::new, |s| {
                    format!(" {:?} {:?}", s.role, s.label.unwrap_or_default())
                });
            // Writing to a `String` cannot fail.
            let _ok = writeln!(
                out,
                "{:indent$}#{} [{} {} {} {}] {} commands{what}",
                "",
                id.index,
                r.min.x,
                r.min.y,
                r.width(),
                r.height(),
                node.commands.len(),
                indent = node.depth as usize * 2,
            );
        });
        out
    }

    // ---------------------------------------------------------------- events

    /// The topmost element at a point of the window.
    pub fn hit(&self, point: Point) -> Option<NodeId> {
        let mut found = None;
        // The last one in painting order is on top.
        self.visit(|id, node| {
            if node.clip.contains(point) && Rect::from_size(node.origin, node.size).contains(point)
            {
                found = Some(id);
            }
        });
        found
    }

    pub fn focus(&self) -> Option<NodeId> {
        self.focus
    }

    /// Give the keyboard to an element, or to none.
    pub fn set_focus(&mut self, id: Option<NodeId>) {
        let id = id.filter(|id| self.is_focusable(*id));
        if id != self.focus {
            let old = core::mem::replace(&mut self.focus, id);
            for (node, gained) in [(old, false), (id, true)] {
                if let Some(node) = node {
                    self.send(node, &Event::Focus(gained));
                }
            }
        }
    }

    fn is_focusable(&self, id: NodeId) -> bool {
        self.node(id)
            .and_then(|n| n.widget.as_ref())
            .is_some_and(|w| w.focusable())
    }

    /// Returns whether there was a next one.
    fn move_focus(&mut self, back: bool) -> bool {
        let mut order = Vec::new();
        self.visit(|id, node| {
            if node.widget.as_ref().is_some_and(|w| w.focusable()) {
                order.push(id);
            }
        });
        let at = order.iter().position(|id| Some(*id) == self.focus);
        let next = match (at, back) {
            (Some(i), false) => i.checked_add(1),
            (None, false) => Some(0),
            (Some(i), true) => i.checked_sub(1),
            (None, true) => order.len().checked_sub(1),
        };
        self.set_focus(next.and_then(|i| order.get(i)).copied());
        self.focus.is_some()
    }

    /// Press an element as an assistive technology does, without a pointer.
    pub fn activate(&mut self, id: NodeId) {
        self.set_focus(Some(id));
        self.send(
            id,
            &Event::Key {
                key: Key::Enter,
                modifiers: crate::event::Modifiers::default(),
            },
        );
    }

    /// Give an event to the interface. Returns whether an element used it.
    ///
    /// Tab goes through the focusable elements, and past the last one no element has the keyboard and
    /// the event counts as unused: the host can give it to what comes next, or send Tab again to start
    /// over.
    pub fn event(&mut self, event: &Event) -> bool {
        match event {
            Event::PointerDown { pointer, .. } => {
                self.hover(Some(pointer.position));
                let target = self.hit(pointer.position);
                // The closest focusable element gets the keyboard, or none does.
                let focus = target
                    .into_iter()
                    .chain(self.ancestors(target))
                    .find(|id| self.is_focusable(*id));
                self.set_focus(focus);
                self.bubble(target, event)
            }
            Event::PointerMove(pointer) => {
                self.hover(Some(pointer.position));
                let target = self.capture.or_else(|| self.hit(pointer.position));
                self.bubble(target, event)
            }
            Event::PointerUp { pointer, .. } => {
                let captured = self.capture.take();
                let target = captured.or_else(|| self.hit(pointer.position));
                let used = self.bubble(target, event);
                self.hover(Some(pointer.position));
                used
            }
            Event::PointerLeave | Event::PointerCancel => {
                let captured = self.capture.take();
                let used = captured.is_some_and(|id| self.send(id, &Event::PointerCancel));
                self.hover(None);
                used
            }
            Event::Wheel { position, .. } => {
                let target = self.hit(*position);
                self.bubble(target, event)
            }
            Event::Key { key, modifiers } => {
                let target = self.focus.or(self.root);
                let used = self.bubble(target, event);
                if !used && *key == Key::Tab {
                    return self.move_focus(modifiers.shift);
                }
                used
            }
            Event::PointerEnter | Event::Focus(_) => false,
        }
    }

    fn ancestors(&self, id: Option<NodeId>) -> Vec<NodeId> {
        let mut out = Vec::new();
        let mut at = id.and_then(|id| self.node(id)).and_then(|n| n.parent);
        while let Some(id) = at {
            out.push(id);
            at = self.node(id).and_then(|n| n.parent);
        }
        out
    }

    fn hover(&mut self, point: Option<Point>) {
        let target = point.and_then(|p| self.hit(p));
        let mut now = self.ancestors(target);
        now.reverse();
        now.extend(target);
        if now == self.hovered {
            return;
        }
        let before = core::mem::replace(&mut self.hovered, now.clone());
        for id in before.iter().rev().filter(|id| !now.contains(id)) {
            self.send(*id, &Event::PointerLeave);
        }
        for id in now.iter().filter(|id| !before.contains(id)) {
            self.send(*id, &Event::PointerEnter);
        }
    }

    fn bubble(&mut self, target: Option<NodeId>, event: &Event) -> bool {
        // Listed first: a handler may change the tree.
        let path = target.into_iter().chain(self.ancestors(target));
        for id in path.collect::<Vec<_>>() {
            if self.send(id, event) {
                return true;
            }
        }
        false
    }

    /// Give an event to one element, with positions in its own coordinates.
    fn send(&mut self, id: NodeId, event: &Event) -> bool {
        let Some(node) = self.node_mut(id) else {
            return false;
        };
        let Some(mut widget) = node.widget.take() else {
            return false;
        };
        let (origin, size) = (node.origin, node.size);
        let mut event = event.clone();
        match &mut event {
            Event::PointerDown { pointer, .. }
            | Event::PointerMove(pointer)
            | Event::PointerUp { pointer, .. } => pointer.position = pointer.position - origin,
            Event::Wheel { position, .. } => *position = *position - origin,
            _ => {}
        }
        let mut cx = EventCx {
            size,
            layout: false,
            paint: false,
            capture: false,
        };
        let used = untracked(|| widget.event(&mut cx, &event));
        let EventCx {
            layout,
            paint,
            capture,
            ..
        } = cx;
        if let Some(node) = self.node_mut(id) {
            node.widget = Some(widget);
        }
        if layout {
            self.request_layout(id);
        }
        if paint {
            self.request_paint(id);
        }
        if capture {
            self.capture = Some(id);
        }
        used
    }
}

/// What an element can do while it is laid out.
pub struct LayoutCx<'a> {
    ui: &'a mut Ui,
    id: NodeId,
}

impl LayoutCx<'_> {
    fn child(&self, index: usize) -> Option<NodeId> {
        self.ui.node(self.id)?.children.get(index).copied()
    }

    pub fn child_count(&self) -> usize {
        self.ui.node(self.id).map_or(0, |n| n.children.len())
    }

    /// The share of the free space a child asked for with [`View::flex`].
    pub fn child_flex(&self, index: usize) -> f32 {
        self.child(index)
            .and_then(|id| self.ui.node(id))
            .map_or(0.0, |n| n.flex)
    }

    /// Lay out a child. It costs nothing when neither the constraints nor the child changed.
    pub fn layout_child(&mut self, index: usize, constraints: Constraints) -> Size {
        match self.child(index) {
            Some(id) => self.ui.layout_node(id, constraints),
            None => Size::ZERO,
        }
    }

    /// Put a child at `offset` from the corner of this element. A child that was never placed is not
    /// shown.
    pub fn place_child(&mut self, index: usize, offset: Point) {
        if let Some(id) = self.child(index)
            && let Some(node) = self.ui.node_mut(id)
            && (!node.positioned || node.offset != offset)
        {
            node.offset = offset;
            self.ui.unplaced.push(id);
        }
    }

    /// Make the children those of `keys`, in that order. An element whose key stays, stays, with its
    /// state; `build` makes the new ones. Of a repeated key, only the first counts.
    pub fn set_children(&mut self, keys: &[u64], mut build: impl FnMut(u64) -> View) {
        let Some(node) = self.ui.node_mut(self.id) else {
            return;
        };
        let depth = node.depth + 1;
        let old = core::mem::take(&mut node.children);
        if old.len() == keys.len()
            && old
                .iter()
                .zip(keys)
                .all(|(id, key)| self.ui.node(*id).is_some_and(|n| n.key == *key))
        {
            if let Some(node) = self.ui.node_mut(self.id) {
                node.children = old;
            }
            return;
        }
        let mut kept: HashMap<u64, (usize, NodeId)> = old
            .iter()
            .enumerate()
            .filter_map(|(i, id)| Some((self.ui.node(*id)?.key, (i, *id))))
            .collect();
        let mut children = Vec::with_capacity(keys.len());
        let mut used: std::collections::HashSet<u64> =
            std::collections::HashSet::with_capacity(keys.len());
        let (mut last, mut reordered) = (0, false);
        for key in keys {
            if !used.insert(*key) {
                continue;
            }
            if let Some((index, id)) = kept.remove(key) {
                reordered |= index < last;
                last = index;
                children.push(id);
            } else {
                // What a child reads while it is built is not a reason to lay out its parent.
                let view = untracked(|| build(*key));
                if let Some(id) = self.ui.build(view.key(*key), Some(self.id), depth) {
                    children.push(id);
                }
            }
        }
        for (_, id) in kept.into_values() {
            self.ui.remove(id);
        }
        if reordered {
            // Overlapping children may now cover each other the other way round.
            for id in &children {
                self.ui.damage_subtree(*id);
            }
        }
        if let Some(node) = self.ui.node_mut(self.id) {
            node.children = children;
        }
    }

    pub fn measure_text(&mut self, text: &str, style: TextStyle, max_width: f32) -> Size {
        self.ui.work.measured += 1;
        self.ui.measurer.measure(text, style, max_width)
    }
}

impl Ui {
    fn damage_subtree(&mut self, id: NodeId) {
        let mut pending = vec![id];
        while let Some(id) = pending.pop() {
            if let Some(node) = self.node(id) {
                pending.extend_from_slice(&node.children);
                let painted = node.painted;
                self.damage.add(painted);
            }
        }
    }
}

/// What an element can ask for while it handles an event.
pub struct EventCx {
    size: Size,
    layout: bool,
    paint: bool,
    capture: bool,
}

impl EventCx {
    /// The size of the element.
    pub fn size(&self) -> Size {
        self.size
    }

    /// Lay out this element again. Not needed for changes in signals its layout reads.
    pub fn request_layout(&mut self) {
        self.layout = true;
    }

    /// Paint this element again. Not needed for changes in signals its painting reads.
    pub fn request_paint(&mut self) {
        self.paint = true;
    }

    /// Get the pointer's events until it is released, wherever it goes.
    pub fn capture_pointer(&mut self) {
        self.capture = true;
    }
}
