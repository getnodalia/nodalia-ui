//! A fixed corner and two clipped bands around a virtual table.

use super::{Constraints, Event, EventCx, Grid, LayoutCx, Point, Size, View, Widget, grid};
use crate::event::{Button, Cursor, PointerKind};
use alloc::rc::Rc;

/// A [`grid`] with a fixed corner, column headings above it and row labels to its left.
///
/// `bands.width` reserves space for row labels. `bands.height` reserves space for
/// column headings. Use zero to hide a band. Sizes outside the finite, positive
/// range are treated as zero. Each builder takes a zero-based index and runs
/// only for items in the body's mounted range, including its small margin.
/// Wheel and touch motion over a heading scroll the table. The corner stays put.
///
/// ```
/// use nodui_kit_core::geometry::Size;
/// use nodui_kit_core::view::{Grid, RowHeights, grid_with_headers, text};
/// let state = Grid::new(RowHeights::new(1_048_576, 20.0), RowHeights::new(16_384, 80.0));
/// let sheet = grid_with_headers(
///     state, Size::new(56.0, 24.0), text("Sheet"),
///     |column| text(format!("C{}", column + 1)),
///     |row| text(format!("{}", row + 1)),
///     |row, column| text(format!("{row}/{column}")),
/// );
/// ```
pub fn grid_with_headers(
    state: Grid,
    bands: Size,
    corner: View,
    column: impl Fn(usize) -> View + 'static,
    row: impl Fn(usize) -> View + 'static,
    cell: impl Fn(usize, usize) -> View + 'static,
) -> View {
    let body = grid(state.clone(), cell);
    wrap(state, bands, corner, column, row, body, None)
}

pub(super) fn wrap(
    state: Grid,
    bands: Size,
    corner: View,
    column: impl Fn(usize) -> View + 'static,
    row: impl Fn(usize) -> View + 'static,
    body: View,
    choose: Option<&Choose>,
) -> View {
    let length = |n: f32| if n.is_finite() { n.max(0.0) } else { 0.0 };
    let bands = Size::new(length(bands.width), length(bands.height));
    if bands == Size::ZERO {
        return body;
    }
    let mut children = vec![body];
    let mut places = Vec::new();
    if bands.height > 0.0 {
        let label: Rc<dyn Fn(usize) -> View> = Rc::new(column);
        for frozen in [false, true] {
            if frozen && state.frozen.1 == 0 {
                continue;
            }
            places.push(Place::Top { frozen });
            children.push(View::new(
                Band {
                    state: state.clone(),
                    across: true,
                    frozen,
                    label: Rc::clone(&label),
                    over: false,
                    drag: None,
                    choose: choose.cloned(),
                    pressed: None,
                },
                Vec::new(),
            ));
        }
    }
    if bands.width > 0.0 {
        let label: Rc<dyn Fn(usize) -> View> = Rc::new(row);
        for frozen in [false, true] {
            if frozen && state.frozen.0 == 0 {
                continue;
            }
            places.push(Place::Side { frozen });
            children.push(View::new(
                Band {
                    state: state.clone(),
                    across: false,
                    frozen,
                    label: Rc::clone(&label),
                    over: false,
                    drag: None,
                    choose: choose.cloned(),
                    pressed: None,
                },
                Vec::new(),
            ));
        }
        if bands.height > 0.0 {
            places.push(Place::Corner);
            children.push(View::new(Corner, vec![corner]));
        }
    }
    View::new(
        Frame {
            state,
            bands,
            places,
        },
        children,
    )
}

/// Where each child after the body goes. A frozen band lies over the scrolled one.
#[derive(Clone, Copy)]
enum Place {
    Top { frozen: bool },
    Side { frozen: bool },
    Corner,
}

struct Frame {
    state: Grid,
    bands: Size,
    places: Vec<Place>,
}

impl Widget for Frame {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        let size = self.state.size(constraints, self.bands);
        let x = self.bands.width.min(size.width);
        let y = self.bands.height.min(size.height);
        let width = size.width - x;
        let height = size.height - y;
        let mut index = 0;
        let mut place = |left, top, w, h| {
            cx.layout_child(index, Constraints::tight(Size::new(w, h)));
            cx.place_child(index, Point::new(left, top));
            index += 1;
        };
        // The body establishes the actual viewport before the bands read either axis.
        place(x, y, width, height);
        let (across, down) = self.state.covered();
        let across = (across as f32).min(width);
        let down = (down as f32).min(height);
        for slot in &self.places {
            match *slot {
                Place::Top { frozen: false } => place(x + across, 0.0, width - across, y),
                Place::Top { frozen: true } => place(x, 0.0, across, y),
                Place::Side { frozen: false } => place(0.0, y + down, x, height - down),
                Place::Side { frozen: true } => place(0.0, y, x, down),
                Place::Corner => place(0.0, 0.0, x, y),
            }
        }
        size
    }
}

struct Corner;

impl Widget for Corner {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        cx.layout_child(0, constraints);
        cx.place_child(0, Point::ZERO);
        constraints.max
    }

    fn clips(&self) -> bool {
        true
    }
}

/// How close to the edge between two headings the pointer has to be to take it.
const EDGE: f32 = 4.0;
/// The smallest a row or a column can be dragged to.
pub(super) const LEAST_SIZE: f64 = 8.0;

/// What a press on a heading does: whether it is one of a column, which one, and whether it extends
/// what was chosen.
pub(super) type Choose = Rc<dyn Fn(bool, usize, bool)>;

struct Band {
    state: Grid,
    across: bool,
    frozen: bool,
    label: Rc<dyn Fn(usize) -> View>,
    /// The pointer is on an edge that can be dragged.
    over: bool,
    drag: Option<Drag>,
    choose: Option<Choose>,
    /// The heading under a pointer that is down.
    pressed: Option<usize>,
}

#[derive(Clone, Copy)]
struct Drag {
    index: usize,
    length: f32,
    from: f32,
}

impl Band {
    /// The item under `at`.
    fn item(&self, at: Point) -> Option<usize> {
        let sizes = if self.across {
            &self.state.columns
        } else {
            &self.state.rows
        };
        let at = self.offset() + f64::from(self.along(at).max(0.0));
        let index = sizes.row_at(at);
        (index < sizes.len()).then_some(index)
    }

    /// Whether the event was one of choosing whole columns or rows.
    fn choosing(&mut self, cx: &mut EventCx, event: &Event) -> bool {
        let Some(choose) = &self.choose else {
            return false;
        };
        match event {
            Event::PointerDown {
                pointer,
                button: Button::Primary,
            } => {
                let Some(index) = self.item(pointer.position) else {
                    return false;
                };
                self.pressed = Some(index);
                cx.capture_press();
                // A finger may yet scroll: it chooses when it is lifted.
                if pointer.kind != PointerKind::Touch {
                    choose(self.across, index, pointer.modifiers.shift);
                }
            }
            Event::PointerMove(pointer) if self.pressed.is_some() => {
                let under = self.item(pointer.position);
                if let Some(index) = under.filter(|index| Some(*index) != self.pressed) {
                    self.pressed = Some(index);
                    if pointer.kind != PointerKind::Touch {
                        choose(self.across, index, true);
                    }
                }
            }
            Event::PointerUp {
                pointer,
                button: Button::Primary,
            } => {
                let Some(index) = self.pressed.take() else {
                    return false;
                };
                if pointer.kind == PointerKind::Touch && self.item(pointer.position) == Some(index)
                {
                    choose(self.across, index, pointer.modifiers.shift);
                }
            }
            Event::PointerCancel => return self.pressed.take().is_some(),
            _ => return false,
        }
        true
    }

    /// What this band scrolls by: nothing for a frozen one.
    fn offset(&self) -> f64 {
        let (across, down) = self.state.covered();
        match (self.across, self.frozen) {
            (_, true) => 0.0,
            (true, false) => across + self.state.x.shown(),
            (false, false) => down + self.state.y.shown(),
        }
    }

    fn along(&self, at: Point) -> f32 {
        if self.across { at.x } else { at.y }
    }

    /// The item whose far edge is under `at`, and its size.
    fn edge(&self, at: Point) -> Option<(usize, f32)> {
        if !self.state.resizable {
            return None;
        }
        let (sizes, frozen) = if self.across {
            (&self.state.columns, self.state.frozen.1)
        } else {
            (&self.state.rows, self.state.frozen.0)
        };
        let at = self.along(at);
        // The edge of the last frozen item is where the scrolled band starts.
        if !self.frozen && frozen > 0 && at <= EDGE {
            return Some((frozen - 1, sizes.geometry(frozen - 1).1));
        }
        let offset = self.offset();
        let under = sizes.row_at(offset + f64::from(at));
        [under.checked_sub(1), Some(under)]
            .into_iter()
            .flatten()
            .filter(|index| *index < sizes.len())
            .find_map(|index| {
                let (start, length) = sizes.geometry(index);
                let end = (start - offset) as f32 + length;
                ((end - at).abs() <= EDGE).then_some((index, length))
            })
    }

    fn resize(&self, index: usize, length: f64) {
        let sizes = if self.across {
            &self.state.columns
        } else {
            &self.state.rows
        };
        sizes.set(index, length.max(LEAST_SIZE) as f32);
    }

    /// Whether the event was one of taking an edge and dragging it.
    fn resizing(&mut self, cx: &mut EventCx, event: &Event) -> bool {
        match event {
            Event::PointerDown {
                pointer,
                button: Button::Primary,
            } => {
                let Some((index, length)) = self.edge(pointer.position) else {
                    return false;
                };
                self.drag = Some(Drag {
                    index,
                    length,
                    from: self.along(pointer.position),
                });
                cx.capture_pointer();
            }
            Event::PointerMove(pointer) => {
                let Some(drag) = self.drag else {
                    self.over = self.edge(pointer.position).is_some();
                    return self.over;
                };
                let moved = self.along(pointer.position) - drag.from;
                self.resize(drag.index, f64::from(drag.length + moved));
            }
            Event::PointerUp {
                button: Button::Primary,
                ..
            } if self.drag.is_some() => self.drag = None,
            Event::PointerCancel => {
                let Some(drag) = self.drag.take() else {
                    return false;
                };
                self.over = false;
                self.resize(drag.index, f64::from(drag.length));
            }
            Event::PointerLeave => {
                self.over = false;
                return false;
            }
            _ => return false,
        }
        true
    }
}

impl Widget for Band {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        let state = &self.state;
        let size = constraints.max;
        if size.width == 0.0
            || size.height == 0.0
            || state.x.view.get() == 0.0
            || state.y.view.get() == 0.0
            || state.rows.is_empty()
            || state.columns.is_empty()
        {
            cx.set_children(&[], |_| super::super::empty());
            return size;
        }
        let (across, down) = state.covered();
        let (rows, columns) = state.ranges();
        let (range, sizes, offset) = match (self.across, self.frozen) {
            (true, false) => (columns, &state.columns, across + state.x.shown()),
            (true, true) => (0..state.frozen.1, &state.columns, 0.0),
            (false, false) => (rows, &state.rows, down + state.y.shown()),
            (false, true) => (0..state.frozen.0, &state.rows, 0.0),
        };
        let keys: Vec<_> = range.clone().map(|index| index as u64).collect();
        cx.set_children(&keys, |key| (self.label)(key as usize));
        for (child, index) in range.enumerate() {
            let (start, length) = sizes.geometry(index);
            let start = (start - offset) as f32;
            let (origin, child_size) = if self.across {
                (Point::new(start, 0.0), Size::new(length, size.height))
            } else {
                (Point::new(0.0, start), Size::new(size.width, length))
            };
            cx.layout_child(child, Constraints::tight(child_size));
            cx.place_child(child, origin);
        }
        size
    }

    fn event(&mut self, cx: &mut EventCx, event: &Event) -> bool {
        if self.resizing(cx, event) || self.choosing(cx, event) {
            return true;
        }
        // Revealing an interactive heading must never move the other axis.
        if matches!(event, Event::Reveal(_)) {
            return if self.across {
                self.state.x.axis_event(cx, event, 0.0, true)
            } else {
                self.state.y.event(cx, event, 0.0)
            };
        }
        self.state.input(cx, event)
    }

    fn cursor(&self) -> Option<Cursor> {
        (self.over || self.drag.is_some()).then_some(if self.across {
            Cursor::ResizeHorizontal
        } else {
            Cursor::ResizeVertical
        })
    }

    fn accepts_horizontal_pan(&self) -> bool {
        self.state.x.end() > 0.0
    }

    fn clips(&self) -> bool {
        true
    }
}
