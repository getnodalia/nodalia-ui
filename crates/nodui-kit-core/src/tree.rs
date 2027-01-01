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

use crate::access::{Role, SemanticNode, Semantics, TreeAction};
use crate::event::{Button, Cursor, Event, Key, PointerKind, WheelSource};
use crate::geometry::{Constraints, Point, Rect, Size};
use crate::overlay::{Overlay, OverlayKind};
use crate::reactive::{Tracker, untracked};
use crate::region::Region;
use crate::scene::{Command, Painter, TextMeasurer, TextStyle};
use crate::text::{Selection, TextLayout};
use crate::view::View;

/// Elements nested deeper than this are left out: layout recurses, and the stack is finite.
pub const MAX_DEPTH: u32 = 256;

/// How much of what is disabled is seen.
const DISABLED_OPACITY: f32 = 0.4;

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

    /// Whether the control inside the element is the element itself to whoever reads it: it is then said to
    /// be as large as the element.
    fn is_its_content(&self) -> bool {
        false
    }

    /// Describe a virtual outline child by its stable key, when applicable.
    fn tree_item(&self, _key: u64) -> Option<Semantics> {
        None
    }

    /// Handle an action on a current child without synthesizing input.
    fn tree_action(&self, _key: u64, _action: TreeAction) -> bool {
        false
    }

    /// Whether children are cut off at the edges of the element.
    fn clips(&self) -> bool {
        false
    }

    /// Whether a predominantly horizontal touch drag can begin scrolling here.
    /// Vertical scroll areas leave this false so a sideways swipe stays with the child.
    fn accepts_horizontal_pan(&self) -> bool {
        false
    }

    /// Whether the element can have the keyboard.
    fn focusable(&self) -> bool {
        false
    }

    /// Whether a press on an element that can have the keyboard gives it that. With `false` it takes the press
    /// and only the Tab key reaches it, so that who presses it goes on using the keyboard where it was.
    fn takes_keyboard_on_press(&self) -> bool {
        true
    }

    /// Whether a press on what is in the element leaves the keyboard where it was, unless it is on a text.
    fn leaves_keyboard(&self) -> bool {
        false
    }

    /// Whether the element and everything in it can be used. Asked after each layout.
    fn enabled(&self) -> bool {
        true
    }

    /// The shape of the pointer over the element, or that of its parent.
    fn cursor(&self) -> Option<Cursor> {
        None
    }

    /// What an input method and a screen reader have to know, for an element that edits text.
    fn text_input(&self) -> Option<TextInput> {
        None
    }

    /// How the element is shown on top of the rest, if it is. Asked once, when it is made. Its parent
    /// lays it out like any child, and has no say in its limits, its place or what cuts it.
    fn overlay(&self) -> Option<Overlay> {
        None
    }

    /// Whether the first focusable element inside takes the keyboard when this one appears,
    /// and who had it gets it back when this one goes.
    fn takes_focus(&self) -> bool {
        false
    }

    /// Whether a press on the element or inside it sends it [`Event::Dismiss`], even when something inside
    /// takes the press.
    fn dismisses_on_press(&self) -> bool {
        false
    }

    /// Whether it is an overlay opened from an entry of a menu, to be sent [`Event::Dismiss`] when the
    /// pointer goes to something else in that menu.
    fn leaves_with_pointer(&self) -> bool {
        false
    }
}

/// The text that has the keyboard. See [`Ui::text_input`].
#[derive(Clone)]
pub struct TextInput {
    /// The element it is in.
    pub id: Option<NodeId>,
    pub bounds: Rect,
    /// Where the text begins, which is outside of `bounds` when it is scrolled.
    pub origin: Point,
    pub caret: Rect,
    /// Without what is being composed.
    pub text: Rc<String>,
    pub selection: Selection,
    /// As it is shown, with what is being composed.
    pub layout: Rc<dyn TextLayout>,
    pub shown_selection: Selection,
    pub read_only: bool,
    /// Whether the last change came from the input method.
    pub by_input_method: bool,
}

/// How long a caret is shown and then hidden, in seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blink {
    pub on: f64,
    pub off: f64,
}

struct Node {
    parent: Option<NodeId>,
    depth: u32,
    children: Vec<NodeId>,
    key: u64,
    flex: f32,
    /// Absent only while one of its methods runs.
    widget: Option<Box<dyn Widget>>,
    /// Made the first time there is something to remember.
    layout_reads: Option<Tracker>,
    paint_reads: Option<Tracker>,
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
    overlay: Option<Overlay>,
    /// What had the keyboard before this overlay took it.
    restore: Option<NodeId>,
    /// What the element says of itself, and that together with what it is in.
    own_enabled: bool,
    enabled: bool,
    /// Placed somewhere else, or cut differently or disabled, since it was last painted.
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
    /// How much of it is seen, from 0 to 1.
    pub opacity: f32,
    /// 0 for the interface itself, and from 1 for what is on top of it.
    pub layer: usize,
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
    // Resizing and changing the font atlas can move targets before the next paint.
    refit_before_input: bool,
    input_work: Work,
    built: usize,
    focus: Option<NodeId>,
    capture: Option<NodeId>,
    /// Only the button that began the gesture can finish it.
    capture_button: Button,
    /// Whether a finger that has it may scroll instead.
    capture_yields: bool,
    /// The elements under the pointer, outermost first.
    hovered: Vec<NodeId>,
    pointer: Option<Point>,
    /// From the first that was opened to the last, which is on top.
    overlays: Vec<NodeId>,
    /// Those that have not taken the keyboard yet.
    opened: Vec<NodeId>,
    /// Who gets the keyboard back from an overlay that was closed.
    returned: Option<NodeId>,
    overlay_bounds: Option<Rect>,
    /// In seconds, if the host ever said.
    now: Option<f64>,
    /// How long the last frame took, or 0 without a clock.
    frame: f64,
    /// Who asked for a frame.
    waiting: Vec<Waiting>,
    blink: Option<Blink>,
    apple: bool,
    /// Whether the host lets it be used.
    usable: bool,
    /// How many times the fonts may have changed.
    fonts: u64,
    copied: Option<String>,
    drops_composition: bool,
    /// Parts of elements to bring into view once everything has its place.
    reveals: Vec<(NodeId, Rect)>,
    fingers: bool,
    bounce: bool,
    outer_scroll: bool,
    touch: Option<Touch>,
}

struct Waiting {
    id: NodeId,
    asked: f64,
    /// Not before this time.
    due: f64,
}

/// A finger on the screen that may scroll.
struct Touch {
    /// Where it was put down, until it scrolls something, and then that.
    target: Option<NodeId>,
    scrolls: bool,
    last: Point,
    /// Where it was lately, and when.
    trail: Vec<(f64, Point)>,
}

/// A finger that moves less than this is pressing.
const TOUCH_SLOP: f32 = 6.0;

/// The speed of a finger is the one it had in this time before it left, in seconds.
const TOUCH_TRAIL: f64 = 0.1;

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
            refit_before_input: true,
            input_work: Work::default(),
            built: 0,
            focus: None,
            capture: None,
            capture_button: Button::Primary,
            capture_yields: false,
            hovered: Vec::new(),
            pointer: None,
            overlays: Vec::new(),
            opened: Vec::new(),
            returned: None,
            overlay_bounds: None,
            now: None,
            frame: 0.0,
            waiting: Vec::new(),
            blink: None,
            apple: cfg!(target_os = "macos"),
            usable: true,
            fonts: 0,
            copied: None,
            drops_composition: false,
            reveals: Vec::new(),
            fingers: false,
            bounce: true,
            outer_scroll: false,
            touch: None,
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

    /// Say what time it is, in seconds from any moment, at the start of each frame and before its events.
    ///
    /// Without it nothing moves by itself: scrolls stop at once, and what would change little by little changes
    /// at once.
    pub fn tick(&mut self, now: f64) {
        if !now.is_finite() {
            return;
        }
        let Some(last) = self.now.replace(now) else {
            self.frame = 1.0 / 60.0;
            return;
        };
        if now <= last {
            // Another pass of the same frame, or a clock that was set back.
            for w in &mut self.waiting {
                let wait = w.due - w.asked;
                w.asked = w.asked.min(now);
                w.due = w.due.min(now + wait);
            }
            return;
        }
        self.frame = (now - last).clamp(0.001, 0.1);
        let (due, later) = core::mem::take(&mut self.waiting)
            .into_iter()
            .partition(|w: &Waiting| w.due <= now);
        self.waiting = later;
        for w in due {
            self.send(w.id, &Event::Frame(now - w.asked));
        }
    }

    /// Whether something is moving, so that the host has to go on giving it frames.
    pub fn wants_frame(&self) -> bool {
        self.next_frame() == Some(0.0)
    }

    /// In how many seconds something will change by itself, if it will: 0 while something is moving.
    pub fn next_frame(&self) -> Option<f64> {
        let now = self.now?;
        let waits = self.waiting.iter().map(|w| (w.due - now).max(0.0));
        waits.reduce(f64::min)
    }

    fn request_frame(&mut self, id: NodeId, wait: f64) {
        if !wait.is_finite() {
            self.waiting.retain(|w| w.id != id);
            return;
        }
        let Some(now) = self.now else {
            return;
        };
        let due = now + wait;
        if let Some(waiting) = self.waiting.iter_mut().find(|w| w.id == id) {
            waiting.due = due;
        } else {
            self.waiting.push(Waiting {
                id,
                asked: now,
                due,
            });
        }
    }

    /// How carets blink. They do not without it, nor should they in a window that does not have the keyboard.
    pub fn set_blink(&mut self, blink: Option<Blink>) {
        let blink = blink.filter(|b| b.on > 0.0 && b.off > 0.0);
        if self.blink != blink {
            self.blink = blink;
            if let Some(id) = self.text_input().and_then(|input| input.id) {
                self.send(id, &Event::Frame(0.0));
            }
        }
    }

    /// Whether the keys that move a caret are those of a Mac. Where this crate was built for one, they are.
    pub fn set_apple_keys(&mut self, on: bool) {
        self.apple = on;
    }

    /// Whether it can be used at all, as where the host has disabled the place it is shown in. While it
    /// cannot, everything in it is as inside [`crate::view::enabled`] but not faded: the host fades it
    /// with the rest of that place.
    ///
    /// Returns whether that changed. [`Self::prepare_input`] makes it so for what is asked of the tree
    /// before the next [`Self::update`], as [`Self::can_have_keyboard`].
    pub fn set_usable(&mut self, on: bool) -> bool {
        let changed = self.usable != on;
        if changed {
            self.usable = on;
            self.unplaced.extend(self.root);
            self.refit_before_input = true;
        }
        changed
    }

    /// What was copied or cut since the last time, for the clipboard of the system.
    pub fn take_copied(&mut self) -> Option<String> {
        self.copied.take()
    }

    /// Whether the input method has to forget what it was composing: the caret went elsewhere.
    pub fn take_drops_composition(&mut self) -> bool {
        core::mem::take(&mut self.drops_composition)
    }

    /// The text that has the keyboard, in the coordinates of the window.
    pub fn text_input(&self) -> Option<TextInput> {
        let id = self.focus?;
        let node = self.node(id)?;
        let widget = node.widget.as_ref()?;
        let mut input = untracked(|| widget.text_input())?;
        input.id = Some(id);
        input.bounds = input.bounds.translate(node.origin);
        input.origin = input.origin + node.origin;
        input.caret = input.caret.translate(node.origin);
        Some(input)
    }

    /// Give an event to one element, from something that is not the person's hands. Returns whether it was
    /// used, which it is not if the element is disabled or behind a dialog.
    pub fn tell(&mut self, id: NodeId, event: &Event) -> bool {
        self.is_reached(id) && self.send(id, event)
    }

    /// Say whether there are fingers on the trackpad. What they hold past its end does not come back until they
    /// leave.
    pub fn set_fingers(&mut self, down: bool) {
        self.fingers = down;
    }

    /// Whether scrolls give way past their ends. They do unless told otherwise.
    pub fn set_bounce(&mut self, on: bool) {
        self.bounce = on;
    }

    /// Say whether this interface is inside something of the host that scrolls. Then a gesture that starts at
    /// the end of a scroll is left to it.
    pub fn set_outer_scroll(&mut self, there: bool) {
        self.outer_scroll = there;
    }

    pub fn size(&self) -> Size {
        self.size
    }

    /// How tall the interface would be `width` wide with all the height it wants, for a host that
    /// has to give it a height. It goes back to its own size at the next [`Self::update`].
    pub fn natural_height(&mut self, width: f32) -> f32 {
        let Some(root) = self.root else {
            return 0.0;
        };
        let loose = Constraints::loose(Size::new(width, f32::INFINITY));
        let height = self.layout_node(root, loose).height;
        self.request_layout(root);
        self.refit_before_input = true;
        if height.is_finite() { height } else { 0.0 }
    }

    pub fn resize(&mut self, size: Size) {
        if size != self.size {
            self.size = size;
            self.refit_before_input = true;
            self.damage.clear();
            self.damage.add(Rect::from_size(Point::ZERO, size));
            if let Some(root) = self.root {
                self.request_layout(root);
            }
            self.refit_overlays();
        }
    }

    /// Let overlays use `bounds`, in the coordinates of the window, instead of the window alone: for a host
    /// that shows this interface in a part of a larger window.
    pub fn set_overlay_bounds(&mut self, bounds: Rect) {
        if self.overlay_bounds != Some(bounds) {
            self.overlay_bounds = Some(bounds);
            self.refit_before_input |= !self.overlays.is_empty();
            self.refit_overlays();
        }
    }

    fn overlay_bounds(&self) -> Rect {
        self.overlay_bounds
            .unwrap_or_else(|| Rect::from_size(Point::ZERO, self.size))
    }

    fn overlay_limits(&self) -> Constraints {
        let bounds = self.overlay_bounds();
        Constraints::loose(Size::new(bounds.width(), bounds.height()))
    }

    fn refit_overlays(&mut self) {
        let limits = self.overlay_limits();
        for id in self.overlays.clone() {
            if let Some(node) = self.node_mut(id)
                && node.constraints.is_some()
            {
                node.constraints = Some(limits);
                self.request_layout(id);
                self.unplaced.push(id);
            }
        }
    }

    /// Lay out and paint everything again: the fonts or the scale changed.
    pub fn invalidate_all(&mut self) {
        self.refit_before_input = true;
        self.fonts += 1;
        let ids: Vec<NodeId> = self.ids().collect();
        for id in ids {
            self.request_layout(id);
            self.request_paint(id);
        }
        self.damage.add(self.everything());
    }

    fn everything(&self) -> Rect {
        Rect::from_size(Point::ZERO, self.size).union(&self.overlay_bounds())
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
        let overlay = view.widget.overlay();
        if overlay.is_some() {
            self.overlays.push(id);
        }
        if overlay.is_some() || view.widget.takes_focus() {
            self.opened.push(id);
        }
        let node = Node {
            parent,
            depth,
            children: Vec::new(),
            key: view.key,
            flex: view.flex,
            widget: Some(view.widget),
            layout_reads: None,
            paint_reads: None,
            needs_layout: true,
            needs_paint: true,
            constraints: None,
            size: Size::ZERO,
            offset: Point::ZERO,
            origin: Point::ZERO,
            clip: Rect::EMPTY,
            child_clip: Rect::EMPTY,
            positioned: false,
            overlay,
            restore: None,
            own_enabled: true,
            enabled: true,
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
            // Gone with the keyboard, or after someone else took it.
            let held = self.holds_focus(id);
            self.focus = self.focus.filter(|f| *f != id);
            self.capture = self.capture.filter(|c| *c != id);
            self.hovered.retain(|h| *h != id);
            self.opened.retain(|o| *o != id);
            if node.overlay.is_some() {
                self.overlays.retain(|o| *o != id);
            }
            if node.overlay.map_or_else(
                || held && node.widget.as_ref().is_some_and(|w| w.takes_focus()),
                |o| o.kind != OverlayKind::Hint,
            ) {
                // Of a menu and its submenus, the menu is the first to go.
                self.returned = self.returned.or(node.restore);
            }
        }
    }

    /// Whether the keyboard is in the element or in something inside it.
    fn holds_focus(&self, id: NodeId) -> bool {
        let mut at = self.focus;
        while let Some(node) = at {
            if node == id {
                return true;
            }
            at = self.node(node).and_then(|n| n.parent);
        }
        false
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

    /// Resolve initial geometry and display changes before looking up an input target.
    /// Event dispatch and directed actions do this automatically. Hosts routing by
    /// semantic node can call this before querying the tree. Repeated calls without
    /// another geometry change do no work. Painting, damage and accounting stay
    /// with the next [`Self::update`].
    pub fn prepare_input(&mut self) {
        if core::mem::take(&mut self.refit_before_input) {
            core::mem::swap(&mut self.work, &mut self.input_work);
            self.arrange();
            core::mem::swap(&mut self.work, &mut self.input_work);
        }
    }

    /// Bring everything up to date and return what has to be drawn again. Empty means that the window
    /// already shows the right thing.
    pub fn update(&mut self) -> Region {
        self.refit_before_input = false;
        self.work = core::mem::take(&mut self.input_work);
        self.arrange();
        // What moved may be under a pointer that did not.
        let moved = self.work.laid_out + self.work.moved > 0;
        let under = moved && self.hover(self.pointer);
        let mut again = self.settle() || under;
        for (id, part) in core::mem::take(&mut self.reveals) {
            if let Some(origin) = self.node(id).map(|n| n.origin) {
                self.reveal_part(Some(id), part.translate(origin));
                again = true;
            }
        }
        if again {
            self.arrange();
        }
        self.paint();
        // The constructor builds before the first update.
        self.work.built = core::mem::take(&mut self.built);
        core::mem::take(&mut self.damage)
    }

    fn arrange(&mut self) {
        for _ in 0..MAX_ROUNDS {
            if !self.layout_round() {
                break;
            }
        }
        self.place();
    }

    /// Give the keyboard to an overlay that was opened, or back to who had it, and take it and the
    /// pointer from what was disabled. Returns whether any element was told.
    fn settle(&mut self) -> bool {
        let back = self.returned.take();
        let mut told = self.focus.is_none() && back.is_some();
        if told {
            self.set_focus(back);
        }
        for id in core::mem::take(&mut self.opened) {
            let holds = self.node(id).is_some_and(|n| {
                n.overlay.map_or_else(
                    || n.widget.as_ref().is_some_and(|w| w.takes_focus()),
                    |o| o.kind != OverlayKind::Hint,
                )
            });
            if holds {
                let before = self.focus;
                if let Some(node) = self.node_mut(id) {
                    node.restore = before;
                }
                let first = self.focus_order(id).first().copied();
                self.set_focus(first);
                told = true;
            }
        }
        if self.focus.is_some_and(|id| !self.is_focusable(id)) {
            self.set_focus(None);
            told = true;
        }
        if let Some(id) = self.capture.filter(|id| !self.is_enabled(*id)) {
            self.capture = None;
            self.send(id, &Event::PointerCancel);
            told = true;
        }
        let (kept, lost): (Vec<_>, Vec<_>) = core::mem::take(&mut self.hovered)
            .into_iter()
            .partition(|id| self.is_enabled(*id));
        self.hovered = kept;
        for id in lost.into_iter().rev() {
            self.send(id, &Event::PointerLeave);
            told = true;
        }
        told
    }

    /// Lay out what needs it. Returns whether it did anything.
    fn layout_round(&mut self) -> bool {
        // From the top: a parent that drops a child must do so before the child runs again, since
        // what the child reads may be gone.
        let mut pending: BinaryHeap<Reverse<(u32, NodeId)>> = BinaryHeap::new();
        let queued = self.queue.layout.take();
        for id in queued.into_iter().chain(self.root) {
            if let Some(node) = self.node_mut(id) {
                node.needs_layout |= node.layout_reads.as_ref().is_some_and(Tracker::changed);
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

    /// What tells the queue that an element has to be laid out, or painted, again.
    fn on_stale(queue: &Rc<Queue>, id: NodeId, layout: bool) -> impl Fn() + 'static {
        let queue = Rc::downgrade(queue);
        move || {
            if let Some(queue) = queue.upgrade() {
                let list = if layout { &queue.layout } else { &queue.paint };
                queue.push(list, id);
            }
        }
    }

    fn layout_node(&mut self, id: NodeId, constraints: Constraints) -> Size {
        let constraints = match self.node(id) {
            Some(node) if node.overlay.is_some() => self.overlay_limits(),
            _ => constraints,
        };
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
        let mut reads = node.layout_reads.take();
        self.work.laid_out += 1;
        let queue = Rc::clone(&self.queue);
        let mut cx = LayoutCx { ui: self, id };
        let size = Tracker::observe_in(
            &mut reads,
            || Self::on_stale(&queue, id, true),
            || widget.layout(&mut cx, constraints),
        );
        let size = constraints.constrain(size);
        let enabled = widget.enabled();
        if let Some(node) = self.node_mut(id) {
            node.widget = Some(widget);
            node.layout_reads = reads;
            let resized = node.size != size;
            if resized {
                node.size = size;
                node.needs_paint = true;
            }
            if resized || node.own_enabled != enabled {
                node.own_enabled = enabled;
                self.unplaced.push(id);
            }
            if resized {
                self.touched.push(id);
            }
            if resized && !self.overlays.is_empty() {
                // Overlays go by the size of their parent as well as by its place.
                let children = self.node(id).map_or_else(Vec::new, |n| n.children.clone());
                let overlays = children.into_iter().filter(|c| self.overlays.contains(c));
                self.unplaced.extend(overlays.collect::<Vec<_>>());
            }
        }
        size
    }

    /// Work out where the elements that moved are now.
    fn place(&mut self) {
        let bounds = self.overlay_bounds();
        let mut unplaced = core::mem::take(&mut self.unplaced);
        unplaced.sort_by_key(|id| self.node(*id).map_or(u32::MAX, |n| n.depth));
        let mut pending = Vec::new();
        for start in unplaced {
            pending.push(start);
            while let Some(id) = pending.pop() {
                let Some(node) = self.node(id) else { continue };
                let (origin, clip, enabled) = match node.parent {
                    None => (
                        Point::ZERO,
                        Rect::from_size(Point::ZERO, self.size),
                        self.usable,
                    ),
                    // A parent that was never placed places its children when it is.
                    Some(parent) => match self.node(parent) {
                        Some(p) if p.positioned => {
                            if let Some(overlay) = node.overlay {
                                let anchor = Rect::from_size(p.origin, p.size);
                                let at = overlay.placement.corner(anchor, node.size, bounds);
                                (at, bounds, p.enabled)
                            } else {
                                (p.origin + node.offset, p.child_clip, p.enabled)
                            }
                        }
                        _ => continue,
                    },
                };
                let enabled = enabled && node.own_enabled;
                let child_clip = if node.widget.as_ref().is_some_and(|w| w.clips()) {
                    clip.intersect(&Rect::from_size(origin, node.size))
                } else {
                    clip
                };
                let same = node.positioned && node.origin == origin && node.clip == clip;
                let switched = node.enabled != enabled;
                if same && !switched && node.child_clip == child_clip {
                    continue;
                }
                pending.extend_from_slice(&node.children);
                if let Some(node) = self.node_mut(id) {
                    let first = !node.positioned;
                    node.positioned = true;
                    node.origin = origin;
                    node.clip = clip;
                    node.child_clip = child_clip;
                    node.enabled = enabled;
                    if !same || switched {
                        node.displaced = true;
                        self.touched.push(id);
                        self.work.moved += usize::from(!first && !same);
                    }
                }
            }
        }
    }

    fn paint(&mut self) {
        let clock = self.now.is_some();
        let queue = Rc::clone(&self.queue);
        let mut touched = core::mem::take(&mut self.touched);
        for id in self.queue.paint.take() {
            if let Some(node) = self.node_mut(id) {
                node.needs_paint |= node.paint_reads.as_ref().is_some_and(Tracker::changed);
                if node.needs_paint {
                    touched.push(id);
                }
            }
        }
        for id in touched {
            let measurer = Rc::clone(&self.measurer);
            let Some(node) = self.node_mut(id) else {
                continue;
            };
            if !node.positioned {
                // Not on the window. It is painted when its parent places it.
                continue;
            }
            let (mut redrawn, mut frame) = (false, false);
            if core::mem::take(&mut node.needs_paint)
                && let Some(widget) = &node.widget
            {
                let mut painter = Painter {
                    clock,
                    measurer: Some(measurer),
                    ..Painter::default()
                };
                let size = node.size;
                Tracker::observe_in(
                    &mut node.paint_reads,
                    || Self::on_stale(&queue, id, false),
                    || widget.paint(&mut painter, size),
                );
                frame = painter.frame;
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
            if frame {
                self.request_frame(id, 0.0);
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
        self.visit(|id, node, layer| {
            if !node.commands.is_empty() && region.intersects(&node.painted) {
                draw(Placed {
                    id,
                    origin: node.origin,
                    clip: node.clip,
                    commands: &node.commands,
                    revision: node.revision,
                    opacity: if node.enabled || !self.usable {
                        1.0
                    } else {
                        DISABLED_OPACITY
                    },
                    layer,
                });
            }
        });
    }

    /// Everything, for a renderer that keeps nothing.
    pub fn replay_all(&self, draw: impl FnMut(Placed<'_>)) {
        let mut region = Region::default();
        region.add(self.everything());
        self.replay(&region, draw);
    }

    /// Everything in painting order, with its layer.
    fn visit<'a>(&'a self, mut f: impl FnMut(NodeId, &'a Node, usize)) {
        let layers = self.root.iter().chain(&self.overlays);
        for (layer, start) in layers.enumerate() {
            self.walk(*start, |id, node| f(id, node, layer));
        }
    }

    /// An element and what is in it, without the overlays: parents before children, and children in
    /// order.
    fn walk<'a>(&'a self, start: NodeId, mut f: impl FnMut(NodeId, &'a Node)) {
        let mut pending = vec![start];
        while let Some(id) = pending.pop() {
            if let Some(node) = self.node(id)
                && node.positioned
                && (node.overlay.is_none() || id == start)
            {
                f(id, node);
                pending.extend(node.children.iter().rev());
            }
        }
    }

    /// Whether an element, or something it is in, is not disabled.
    fn is_enabled(&self, id: NodeId) -> bool {
        self.node(id).is_some_and(|n| n.enabled)
    }

    /// The overlay an element is in or is, if any.
    fn overlay_of(&self, id: NodeId) -> Option<(NodeId, Overlay)> {
        let mut at = Some(id);
        while let Some(id) = at {
            let node = self.node(id)?;
            if let Some(overlay) = node.overlay {
                return Some((id, overlay));
            }
            at = node.parent;
        }
        None
    }

    /// The overlays that can be used, the one on top first: a menu with the menus it came from, down to a
    /// dialog. When there are any, nothing else can.
    fn holding(&self) -> Vec<(NodeId, OverlayKind)> {
        let mut out = Vec::new();
        let kind = |id: NodeId| self.node(id).and_then(|n| n.overlay).map(|o| o.kind);
        let top = self
            .overlays
            .iter()
            .rev()
            .find(|id| kind(**id).is_some_and(|k| k != OverlayKind::Hint));
        let mut at = top.copied();
        while let Some((id, overlay)) = at.and_then(|id| self.overlay_of(id)) {
            if overlay.kind != OverlayKind::Hint {
                out.push((id, overlay.kind));
            }
            if overlay.kind == OverlayKind::Modal {
                break;
            }
            at = self.node(id).and_then(|n| n.parent);
        }
        out
    }

    /// Whether an overlay has the pointer and the keyboard, so that a host with more in its window should
    /// not let the rest of it have them.
    pub fn is_held(&self) -> bool {
        !self.holding().is_empty()
    }

    /// Whether an element has the pointer until it is released, as in a drag.
    pub fn has_pointer(&self) -> bool {
        self.capture.is_some()
    }

    /// How many overlays are open.
    pub fn overlay_count(&self) -> usize {
        self.overlays.len()
    }

    /// The accessibility tree. A text that only repeats the name of what it is in, as that of a button,
    /// is left out: it would be read twice.
    pub fn semantics(&self) -> Vec<SemanticNode> {
        let mut nodes: Vec<SemanticNode> = Vec::new();
        // The element that each is in, by its place among `nodes`.
        let mut inside: HashMap<NodeId, usize> = HashMap::new();
        self.visit(|id, node, _| {
            let holder = node.parent.and_then(|p| inside.get(&p).copied());
            let above = holder.and_then(|at| nodes.get(at));
            let widget = node.widget.as_ref();
            let mut info = widget.and_then(|w| untracked(|| w.semantics()));
            // The row already has an identity. Keep its label and all descendant
            // controls without mounting an extra view or adding a tab stop.
            if matches!(
                info.as_ref().map(|s| s.role),
                None | Some(Role::Label | Role::Group)
            ) && let Some(parent) = node.parent.and_then(|p| self.node(p))
                && let Some(owner) = parent.widget.as_ref()
                && let Some(item) = untracked(|| owner.tree_item(node.key))
            {
                let row = info.get_or_insert_with(|| Semantics::new(item.role));
                row.role = item.role;
                row.position = item.position;
                if item.label.is_some() {
                    row.label = item.label;
                }
            }
            let repeated = |s: &Semantics| {
                let same = above.is_some_and(|a| a.semantics.label == s.label);
                s.role == Role::Label && s.label.is_some() && same
            };
            if let Some(semantics) = info.filter(|s| !repeated(s)) {
                let parent = above.map(|a| a.id);
                // Up to the one it is in, which has a node of its own.
                let up = core::iter::successors(node.parent, |p| self.node(*p)?.parent);
                let up = up.take_while(|p| Some(*p) != parent);
                let itself = up.filter_map(|p| self.node(p));
                let itself = itself
                    .filter(|n| n.widget.as_ref().is_some_and(|w| w.is_its_content()))
                    .last();
                let shape = itself.unwrap_or(node);
                inside.insert(id, nodes.len());
                nodes.push(SemanticNode {
                    id,
                    parent,
                    bounds: Rect::from_size(shape.origin, shape.size).intersect(&shape.clip),
                    focused: self.focus == Some(id),
                    focusable: node.enabled && widget.is_some_and(|w| w.focusable()),
                    enabled: node.enabled,
                    semantics,
                });
            } else if let Some(holder) = holder {
                inside.insert(id, holder);
            }
        });
        nodes
    }

    /// The tree as text, one element per line: for diagnosis.
    pub fn dump(&self) -> String {
        use core::fmt::Write as _;
        let mut out = String::new();
        self.visit(|id, node, _| {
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

    /// The topmost element at a point of the window, of those that can be reached: under a menu or a dialog
    /// there is none.
    pub fn hit(&self, point: Point) -> Option<NodeId> {
        let holding = self.holding();
        if holding.is_empty() {
            return self.hit_in(self.root?, point);
        }
        holding
            .into_iter()
            .find_map(|(id, _)| self.hit_in(id, point))
    }

    fn hit_in(&self, start: NodeId, point: Point) -> Option<NodeId> {
        let mut found = None;
        // The last one in painting order is on top.
        self.walk(start, |id, node| {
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

    fn takes_keyboard_on_press(&self, id: NodeId) -> bool {
        let widget = |id| self.node(id)?.widget.as_ref();
        widget(id).is_some_and(|w| {
            w.takes_keyboard_on_press()
                && (w.text_input().is_some()
                    || !self
                        .ancestors(Some(id))
                        .into_iter()
                        .any(|up| widget(up).is_some_and(|w| w.leaves_keyboard())))
        })
    }

    fn is_focusable(&self, id: NodeId) -> bool {
        self.node(id)
            .filter(|n| n.enabled)
            .and_then(|n| n.widget.as_ref())
            .is_some_and(|w| w.focusable())
    }

    /// Whether anything in it, an overlay's too, can have the keyboard.
    pub fn can_have_keyboard(&self) -> bool {
        let mut pending: Vec<NodeId> = self.root.into_iter().collect();
        while let Some(id) = pending.pop() {
            if let Some(node) = self.node(id) {
                if node.enabled && node.widget.as_ref().is_some_and(|w| w.focusable()) {
                    return true;
                }
                pending.extend(node.children.iter().rev());
            }
        }
        false
    }

    /// What can have the keyboard in an element, without the overlays, in order.
    fn focus_order(&self, start: NodeId) -> Vec<NodeId> {
        let mut order = Vec::new();
        self.walk(start, |id, node| {
            if node.enabled && node.widget.as_ref().is_some_and(|w| w.focusable()) {
                order.push(id);
            }
        });
        order
    }

    /// The shape the pointer should have where it is.
    pub fn cursor(&self) -> Cursor {
        let captured = self.capture;
        let over = self.hovered.iter().rev().copied();
        let path: Vec<NodeId> = match captured {
            Some(id) => core::iter::once(id)
                .chain(self.ancestors(captured))
                .collect(),
            None => over.collect(),
        };
        path.into_iter()
            .find_map(|id| self.node(id)?.widget.as_ref()?.cursor())
            .unwrap_or_default()
    }

    /// Returns whether there was a next one. In an overlay there always is: it starts over.
    fn move_focus(&mut self, back: bool) -> bool {
        let held = self.holding().first().map(|(id, _)| *id);
        let order = held
            .or(self.root)
            .map_or_else(Vec::new, |start| self.focus_order(start));
        let at = order.iter().position(|id| Some(*id) == self.focus);
        let next = match (at, back) {
            (Some(i), false) => i.checked_add(1),
            (None, false) => Some(0),
            (Some(i), true) => i.checked_sub(1),
            (None, true) => order.len().checked_sub(1),
        };
        let mut next = next.and_then(|i| order.get(i)).copied();
        if held.is_some() {
            let around = if back { order.last() } else { order.first() };
            next = next.or_else(|| around.copied());
        }
        self.set_focus(next);
        self.reveal(next);
        self.focus.is_some()
    }

    /// To the next element of a menu whose name begins with a letter.
    fn focus_letter(&mut self, menu: NodeId, letter: char) -> bool {
        let named = |id: &NodeId| {
            let widget = self.node(*id).and_then(|n| n.widget.as_ref());
            let label = widget.and_then(|w| untracked(|| w.semantics())?.label);
            let first = label.and_then(|l| l.chars().next());
            first.is_some_and(|c| c.to_lowercase().eq(letter.to_lowercase()))
        };
        let order = self.focus_order(menu);
        let at = order.iter().position(|id| Some(*id) == self.focus);
        let (before, after) = order.split_at(at.map_or(0, |i| i + 1));
        let Some(next) = after.iter().chain(before).copied().find(named) else {
            return false;
        };
        self.set_focus(Some(next));
        self.reveal(Some(next));
        true
    }

    /// Tell what an element is in to bring it into view.
    fn reveal(&mut self, id: Option<NodeId>) {
        if let Some(bounds) = id.and_then(|id| self.bounds(id)) {
            self.reveal_part(id, bounds);
        }
    }

    fn reveal_part(&mut self, id: Option<NodeId>, bounds: Rect) {
        for above in self.ancestors(id) {
            if let Some(origin) = self.node(above).map(|n| n.origin) {
                let place = bounds.translate(Point::ZERO - origin);
                self.send(above, &Event::Reveal(place));
            }
        }
    }

    /// Whether an element is enabled, and no dialog is in front of it.
    fn is_reached(&mut self, id: NodeId) -> bool {
        // A resize may have unmounted the requested row or changed its enabled state.
        self.prepare_input();
        let holding = self.holding();
        let within = self.overlay_of(id).map(|(id, _)| id);
        let reached = holding.is_empty() || holding.iter().any(|(id, _)| Some(*id) == within);
        reached && self.is_enabled(id)
    }

    /// Direct an assistive request to a mounted outline row. Stale ids,
    /// disabled trees and controls behind a modal cannot take focus.
    pub fn tree_action(&mut self, id: NodeId, action: TreeAction) -> bool {
        if !self.is_reached(id) {
            return false;
        }
        let Some(node) = self.node(id) else {
            return false;
        };
        let Some(parent) = node.parent else {
            return false;
        };
        let Some(owner) = self.node(parent).and_then(|n| n.widget.as_ref()) else {
            return false;
        };
        if !untracked(|| owner.tree_action(node.key, action)) {
            return false;
        }
        self.set_focus(Some(parent));
        true
    }

    /// Press an element as an assistive technology does, without a pointer.
    pub fn activate(&mut self, id: NodeId) {
        if !self.is_reached(id) {
            return;
        }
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
        self.prepare_input();
        match event {
            Event::PointerDown { button, .. } | Event::PointerUp { button, .. }
                if self.capture.is_some() && self.capture_button != *button =>
            {
                // A chord must not transfer focus or release the active drag.
                false
            }
            Event::PointerDown { pointer, button } => {
                self.hover(Some(pointer.position));
                self.dismiss_pressed();
                let target = self.hit(pointer.position);
                if pointer.kind == PointerKind::Touch
                    && *button == Button::Primary
                    && self.touch_down(target, pointer.position)
                {
                    return true;
                }
                if self.press_closes(target) {
                    return true;
                }
                // The closest focusable element gets the keyboard, or none does.
                let focus = target
                    .into_iter()
                    .chain(self.ancestors(target))
                    .find(|id| self.is_focusable(*id));
                if focus.is_none_or(|id| self.takes_keyboard_on_press(id)) {
                    self.set_focus(focus);
                }
                self.bubble(target, event)
            }
            Event::PointerMove(pointer) => {
                if self.touch_move(pointer.position) {
                    return true;
                }
                self.hover(Some(pointer.position));
                let target = self.capture.or_else(|| self.hit(pointer.position));
                self.bubble(target, event)
            }
            Event::PointerUp { pointer, .. } => {
                if self.touch_up(true) {
                    self.hover(Some(pointer.position));
                    return true;
                }
                let captured = self.capture.take();
                let target = captured.or_else(|| self.hit(pointer.position));
                let used = self.bubble(target, event);
                self.hover(Some(pointer.position));
                used
            }
            Event::PointerLeave | Event::PointerCancel => {
                self.touch_up(false);
                let captured = self.capture.take();
                let used = captured.is_some_and(|id| self.send(id, &Event::PointerCancel));
                self.hover(None);
                used
            }
            Event::Wheel {
                position,
                delta,
                source,
            } => {
                let target = self.hit(*position);
                let (delta, source) = (*delta, *source);
                self.bubble(target, event)
                    || source != WheelSource::Wheel
                        && !self.outer_scroll
                        && self.bubble(target, &Event::Overscroll { delta, source })
            }
            Event::Key { key, modifiers } => {
                let held = self.holding().first().copied();
                let held_id = held.map(|(id, _)| id);
                let target = self.focus.or(held_id).or(self.root);
                if self.bubble(target, event) {
                    return true;
                }
                match (key, held) {
                    (Key::Tab, _) => self.move_focus(modifiers.shift),
                    (Key::Escape, Some((id, _))) => self.send(id, &Event::Dismiss),
                    (Key::Up | Key::Down, Some((_, OverlayKind::Menu))) => {
                        self.move_focus(*key == Key::Up)
                    }
                    (Key::Character(letter), Some((menu, OverlayKind::Menu)))
                        if !modifiers.control && !modifiers.command && !modifiers.alt =>
                    {
                        self.focus_letter(menu, *letter)
                    }
                    _ => false,
                }
            }
            Event::Text(_) | Event::Ime(_) | Event::Copy | Event::Cut | Event::Paste(_) => {
                self.bubble(self.focus, event)
            }
            Event::PointerEnter
            | Event::Focus(_)
            | Event::SetText(_)
            | Event::Select(_)
            | Event::Dismiss
            | Event::Reveal(_)
            | Event::Overscroll { .. }
            | Event::Catch
            | Event::Fling(_)
            | Event::Frame(_) => false,
        }
    }

    /// Returns whether the finger stopped something, which is all it does then.
    fn touch_down(&mut self, target: Option<NodeId>, at: Point) -> bool {
        let caught = self.first_to_use(target, &Event::Catch);
        self.touch = Some(Touch {
            target: caught.or(target),
            scrolls: caught.is_some(),
            last: at,
            trail: self.now.map(|now| (now, at)).into_iter().collect(),
        });
        caught.is_some()
    }

    /// Returns whether the finger is scrolling.
    fn touch_move(&mut self, at: Point) -> bool {
        let Some(mut touch) = self.touch.take() else {
            return false;
        };
        let moved = at - touch.last;
        if !(at.x.is_finite() && at.y.is_finite()) {
            self.touch = Some(touch);
            return false;
        }
        if let Some(now) = self.now {
            touch.trail.retain(|(then, _)| now - then <= TOUCH_TRAIL);
            touch.trail.push((now, at));
        }
        let mut horizontal = false;
        if !touch.scrolls {
            // Something that follows the pointer, like the thumb of a scroll bar, keeps it.
            let kept = self.capture.is_some() && !self.capture_yields;
            let (across, along) = (moved.x.abs(), moved.y.abs());
            if kept {
                return false;
            }
            if across > TOUCH_SLOP && across > along {
                let mut path = touch.target.into_iter().chain(self.ancestors(touch.target));
                let Some(owner) = path.find(|id| {
                    self.node(*id).is_some_and(|node| {
                        node.enabled
                            && node
                                .widget
                                .as_ref()
                                .is_some_and(|w| w.accepts_horizontal_pan())
                    })
                }) else {
                    return false;
                };
                horizontal = true;
                touch.target = Some(owner);
            } else if along <= TOUCH_SLOP {
                self.touch = Some(touch);
                return false;
            }
        }
        let delta = Point::new(-moved.x, -moved.y);
        let source = WheelSource::Touch;
        let wheel = Event::Wheel {
            position: at,
            delta,
            source,
        };
        let over = Event::Overscroll { delta, source };
        if touch.scrolls {
            if let Some(id) = touch.target
                && !self.send(id, &wheel)
            {
                self.send(id, &over);
            }
        } else {
            let mut found = self.first_to_use(touch.target, &wheel);
            if found.is_none() && !self.outer_scroll {
                found = self.first_to_use(touch.target, &over);
            }
            // Even at an edge with bounce disabled, a pan is no longer a tap.
            if (horizontal || found.is_some())
                && let Some(pressed) = self.capture.take()
            {
                self.send(pressed, &Event::PointerCancel);
            }
            if found.is_none() {
                return false;
            }
            (touch.target, touch.scrolls) = (found, true);
        }
        touch.last = at;
        self.touch = Some(touch);
        true
    }

    /// The finger left, or was taken away. Returns whether it was scrolling.
    fn touch_up(&mut self, flings: bool) -> bool {
        let Some(touch) = self.touch.take().filter(|t| t.scrolls) else {
            return false;
        };
        let now = self.now.unwrap_or_default();
        let lately = |(then, _): &&(f64, Point)| now - then <= TOUCH_TRAIL;
        let first = touch.trail.iter().find(lately);
        let speed = match (first, touch.trail.last()) {
            (Some((from, start)), Some((to, end))) if flings && to - from > 0.001 => {
                let time = (to - from) as f32;
                Point::new((start.x - end.x) / time, (start.y - end.y) / time)
            }
            _ => Point::ZERO,
        };
        if let Some(id) = touch.target {
            self.send(id, &Event::Fling(speed));
        }
        true
    }

    /// Close the menus that a press on `target` is outside of. Returns whether that is all it does.
    fn press_closes(&mut self, target: Option<NodeId>) -> bool {
        let holding = self.holding();
        if holding.is_empty() {
            return false;
        }
        let home = target.and_then(|id| self.overlay_of(id));
        let mut closed = false;
        for (id, kind) in holding {
            if home.is_some_and(|(home, _)| home == id) {
                break;
            }
            if kind == OverlayKind::Menu {
                self.send(id, &Event::Dismiss);
                closed = true;
            }
        }
        // From a menu to the one it came from, the press goes on.
        home.is_none_or(|(_, o)| closed && o.kind != OverlayKind::Menu)
    }

    /// Close what was opened from another entry of the menu `target` is in.
    fn leave_submenus(&mut self, target: Option<NodeId>) {
        let Some((menu, _)) = target.and_then(|id| self.overlay_of(id)) else {
            return;
        };
        let mut path = self.ancestors(target);
        path.extend(target);
        let left: Vec<NodeId> = self
            .overlays
            .iter()
            .copied()
            .filter(|id| {
                let Some(node) = self.node(*id) else {
                    return false;
                };
                let leaves = node
                    .widget
                    .as_ref()
                    .is_some_and(|w| w.leaves_with_pointer());
                let entry = node.parent;
                leaves
                    && entry.is_some_and(|entry| !path.contains(&entry))
                    && self.overlay_of_above(entry) == Some(menu)
            })
            .collect();
        for id in left {
            self.send(id, &Event::Dismiss);
        }
    }

    /// The overlay an element is in, if any.
    fn overlay_of_above(&self, id: Option<NodeId>) -> Option<NodeId> {
        id.and_then(|id| self.overlay_of(id)).map(|(id, _)| id)
    }

    /// What an element is in, the closest first, up to the overlay it is in.
    fn ancestors(&self, id: Option<NodeId>) -> Vec<NodeId> {
        let mut out = Vec::new();
        let above = |id: NodeId| self.node(id).filter(|n| n.overlay.is_none())?.parent;
        let mut at = id.and_then(above);
        while let Some(id) = at {
            out.push(id);
            at = above(id);
        }
        out
    }

    /// Tell what is under the pointer and goes away with a press that there is one.
    fn dismiss_pressed(&mut self) {
        for id in self.hovered.clone() {
            if self
                .node(id)
                .is_some_and(|n| n.widget.as_ref().is_some_and(|w| w.dismisses_on_press()))
            {
                self.send(id, &Event::Dismiss);
            }
        }
    }

    /// Returns whether it is over something else than before.
    fn hover(&mut self, point: Option<Point>) -> bool {
        self.pointer = point;
        let target = point.and_then(|p| self.hit(p));
        let mut now = self.ancestors(target);
        now.reverse();
        now.extend(target);
        now.retain(|id| self.is_enabled(*id));
        if now == self.hovered {
            return false;
        }
        let before = core::mem::replace(&mut self.hovered, now.clone());
        for id in before.iter().rev().filter(|id| !now.contains(id)) {
            self.send(*id, &Event::PointerLeave);
        }
        for id in now.iter().filter(|id| !before.contains(id)) {
            self.send(*id, &Event::PointerEnter);
        }
        self.leave_submenus(target);
        true
    }

    fn bubble(&mut self, target: Option<NodeId>, event: &Event) -> bool {
        self.first_to_use(target, event).is_some()
    }

    fn first_to_use(&mut self, target: Option<NodeId>, event: &Event) -> Option<NodeId> {
        // Listed first: a handler may change the tree.
        let path = target.into_iter().chain(self.ancestors(target));
        let path: Vec<NodeId> = path.collect();
        path.into_iter()
            .find(|id| self.is_enabled(*id) && self.send(*id, event))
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
            capture: None,
            frame: None,
            frame_time: self.frame,
            fingers: self.fingers,
            bounce: self.bounce,
            now: self.now,
            blink: self.blink,
            apple: self.apple,
            fonts: self.fonts,
            measurer: Rc::clone(&self.measurer),
            copied: None,
            drops_composition: false,
            reveal: None,
        };
        let used = untracked(|| widget.event(&mut cx, &event));
        let EventCx {
            layout,
            paint,
            capture,
            frame,
            copied,
            drops_composition,
            reveal,
            ..
        } = cx;
        self.copied = copied.or_else(|| self.copied.take());
        self.drops_composition |= drops_composition;
        if let Some(part) = reveal {
            // Only where it is now matters.
            self.reveals.retain(|(of, _)| *of != id);
            self.reveals.push((id, part));
        }
        if let Some(node) = self.node_mut(id) {
            node.widget = Some(widget);
        }
        if layout {
            self.request_layout(id);
        }
        if paint {
            self.request_paint(id);
        }
        if let Some(yields) = capture {
            if let Event::PointerDown { button, .. } = event {
                self.capture_button = button;
            } else if self.capture.is_none() {
                self.capture_button = Button::Primary;
            }
            (self.capture, self.capture_yields) = (Some(id), yields);
        }
        if let Some(wait) = frame {
            self.request_frame(id, wait);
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

    /// Another number whenever the fonts may have changed.
    pub(crate) fn fonts(&self) -> u64 {
        self.ui.fonts
    }

    /// Lay out a text to edit it.
    pub fn shape_text(
        &mut self,
        text: &str,
        style: TextStyle,
        max_width: f32,
    ) -> Rc<dyn TextLayout> {
        self.ui.work.measured += 1;
        self.ui.measurer.shape(text, style, max_width)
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
    /// Whether it lets go of the pointer for a scroll.
    capture: Option<bool>,
    /// In how many seconds.
    frame: Option<f64>,
    frame_time: f64,
    fingers: bool,
    bounce: bool,
    now: Option<f64>,
    blink: Option<Blink>,
    apple: bool,
    fonts: u64,
    measurer: Rc<dyn TextMeasurer>,
    copied: Option<String>,
    drops_composition: bool,
    reveal: Option<Rect>,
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
        self.capture = Some(false);
    }

    /// Like [`Self::capture_pointer`], but a finger that moves away scrolls what the element is in, and the
    /// element gets [`Event::PointerCancel`].
    pub fn capture_press(&mut self) {
        self.capture = Some(true);
    }

    /// Get an [`Event::Frame`] before the next frame, for something that is on its way. Without a clock it does
    /// not come; see [`Self::frame_time`].
    pub fn request_frame(&mut self) {
        self.frame = Some(0.0);
    }

    /// Get an [`Event::Frame`] in this many seconds, instead of any that this element asked for before.
    pub fn request_frame_in(&mut self, seconds: f64) {
        if seconds.is_finite() {
            self.frame = Some(seconds.max(0.0));
        }
    }

    /// No longer wait for the [`Event::Frame`] this element asked for.
    pub fn forget_frame(&mut self) {
        self.frame = Some(f64::INFINITY);
    }

    /// What time it is in seconds, if the host says.
    pub fn now(&self) -> Option<f64> {
        self.now
    }

    /// How a caret blinks, if it does.
    pub fn blink(&self) -> Option<Blink> {
        self.blink
    }

    pub fn has_apple_keys(&self) -> bool {
        self.apple
    }

    /// Another number whenever the fonts may have changed.
    pub(crate) fn fonts(&self) -> u64 {
        self.fonts
    }

    /// Lay out a text to edit it.
    pub fn shape_text(&self, text: &str, style: TextStyle, max_width: f32) -> Rc<dyn TextLayout> {
        self.measurer.shape(text, style, max_width)
    }

    /// Put this on the clipboard.
    pub fn copy(&mut self, text: impl Into<String>) {
        self.copied = Some(text.into());
    }

    /// Have the input method forget what it is composing.
    pub fn drop_composition(&mut self) {
        self.drops_composition = true;
    }

    /// Have what this element is in bring a part of it into view, once everything has its new place.
    pub fn reveal(&mut self, part: Rect) {
        self.reveal = Some(part);
    }

    /// How long the last frame took in seconds, or 0 if the host does not call [`Ui::tick`].
    pub fn frame_time(&self) -> f64 {
        self.frame_time
    }

    /// Whether there are fingers on the trackpad.
    pub fn has_fingers(&self) -> bool {
        self.fingers
    }

    /// Whether what scrolls may give way past its ends.
    pub fn bounces(&self) -> bool {
        self.bounce && self.frame_time > 0.0
    }
}

#[cfg(test)]
mod display_changes {
    use super::*;
    use crate::{
        event::Pointer,
        scene::FixedMeasurer,
        view::{button, row, text},
    };
    use core::cell::Cell;

    #[test]
    fn the_first_click_can_arrive_before_the_first_paint() {
        let clicked = Rc::new(Cell::new(false));
        let flag = Rc::clone(&clicked);
        let view = button("Apply", move || flag.set(true), |_| text("Apply"));
        let mut ui = Ui::new(view, Size::new(120., 40.), Rc::new(FixedMeasurer));
        let pointer = Pointer::mouse(22., 9.);
        assert!(ui.event(&Event::PointerDown {
            pointer,
            button: Button::Primary,
        }));
        assert!(ui.event(&Event::PointerUp {
            pointer,
            button: Button::Primary,
        }));
        assert!(clicked.get());
        assert_eq!(ui.work(), Work::default());
        assert!(!ui.update().is_empty());
        assert!(ui.work().laid_out > 0);
        assert!(ui.work().painted > 0);
        assert!(ui.update().is_empty());
        assert_eq!(ui.work(), Work::default());
    }

    #[test]
    fn a_secondary_release_cannot_steal_a_press_before_cancellation() {
        let clicked = Rc::new(Cell::new(false));
        let flag = Rc::clone(&clicked);
        let view = button("Apply", move || flag.set(true), |_| text("Apply"));
        let mut ui = Ui::new(view, Size::new(120., 40.), Rc::new(FixedMeasurer));
        let pointer = Pointer::mouse(22., 9.);
        let down = Event::PointerDown {
            pointer,
            button: Button::Primary,
        };
        let up = |button| Event::PointerUp { pointer, button };
        assert!(ui.event(&down));
        let owner = ui.capture;
        assert!(owner.is_some());
        ui.event(&up(Button::Secondary));
        assert_eq!(ui.capture, owner);
        ui.event(&Event::PointerCancel);
        ui.event(&up(Button::Primary));
        assert!(!clicked.get());
        assert!(ui.event(&down));
        assert!(ui.event(&up(Button::Primary)));
        assert!(clicked.get());
    }

    #[test]
    fn resize_during_a_press_keeps_capture_and_updates_the_release_bounds() {
        let picked = Rc::new(Cell::new(""));
        let option = |name: &'static str| {
            let selected = Rc::clone(&picked);
            button(name, move || selected.set(name), |_| text(name)).flex(1.)
        };
        let mut ui = Ui::new(
            row([option("Left"), option("Right")]),
            Size::new(360., 60.),
            Rc::new(FixedMeasurer),
        );
        ui.update();
        let pointer = Pointer::mouse(123., 9.);
        let down = Event::PointerDown {
            pointer,
            button: Button::Primary,
        };
        let up = Event::PointerUp {
            pointer,
            button: Button::Primary,
        };
        assert!(ui.event(&down));
        assert!(ui.capture.is_some());
        ui.update();
        ui.resize(Size::new(168., 60.));
        assert!(ui.event(&up));
        assert!(ui.capture.is_none());
        assert_eq!(picked.get(), "");
        assert!(!ui.update().is_empty());
        assert!(ui.work().laid_out > 0);
        assert_eq!(ui.work().built, 0);
        assert!(ui.event(&down));
        assert!(ui.event(&up));
        assert_eq!(picked.get(), "Right");
        ui.update();
        assert!(ui.update().is_empty());
        assert_eq!(ui.work(), Work::default());
    }

    #[test]
    fn pending_layout_is_visible_to_semantics_without_losing_damage_or_work() {
        let mut ui = Ui::new(
            row([button("Apply", || {}, |_| text("Apply")).flex(1.)]),
            Size::new(360., 60.),
            Rc::new(FixedMeasurer),
        );
        ui.update();
        let last = ui.work();
        let outside = Point::new(270., 9.);
        let button_bounds = |ui: &Ui| {
            ui.semantics()
                .into_iter()
                .find(|node| node.semantics.role == Role::Button)
                .unwrap()
                .bounds
        };
        assert!(button_bounds(&ui).contains(outside));
        ui.resize(Size::new(168., 60.));
        ui.prepare_input();
        assert!(!button_bounds(&ui).contains(outside));
        ui.prepare_input();
        assert_eq!(ui.work(), last);
        assert!(!ui.update().is_empty());
        assert!(ui.work().laid_out > 0);
        assert_eq!(ui.work().built, 0);
        assert!(ui.update().is_empty());
        assert_eq!(ui.work(), Work::default());
    }
}
