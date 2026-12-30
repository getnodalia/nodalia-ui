//! A fixed corner and two clipped bands around a virtual table.

use super::{Constraints, Event, EventCx, Grid, LayoutCx, Point, Size, View, Widget, grid};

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
    wrap(state, bands, corner, column, row, body)
}

pub(super) fn wrap(
    state: Grid,
    bands: Size,
    corner: View,
    column: impl Fn(usize) -> View + 'static,
    row: impl Fn(usize) -> View + 'static,
    body: View,
) -> View {
    let length = |n: f32| if n.is_finite() { n.max(0.0) } else { 0.0 };
    let bands = Size::new(length(bands.width), length(bands.height));
    if bands == Size::ZERO {
        return body;
    }
    let mut children = vec![body];
    if bands.height > 0.0 {
        children.push(View::new(
            Band {
                state: state.clone(),
                across: true,
                label: column,
            },
            Vec::new(),
        ));
    }
    if bands.width > 0.0 {
        children.push(View::new(
            Band {
                state: state.clone(),
                across: false,
                label: row,
            },
            Vec::new(),
        ));
        if bands.height > 0.0 {
            children.push(View::new(Corner, vec![corner]));
        }
    }
    View::new(Frame { state, bands }, children)
}

struct Frame {
    state: Grid,
    bands: Size,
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
        if self.bands.height > 0.0 {
            place(x, 0.0, width, y);
        }
        if self.bands.width > 0.0 {
            place(0.0, y, x, height);
            if self.bands.height > 0.0 {
                place(0.0, 0.0, x, y);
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

struct Band<F> {
    state: Grid,
    across: bool,
    label: F,
}

impl<F: Fn(usize) -> View + 'static> Widget for Band<F> {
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
        let (range, sizes, offset) = if self.across {
            (state.ranges().1, &state.columns, state.x.shown())
        } else {
            (
                super::visible(&state.rows, &state.y, super::MOST_ROWS),
                &state.rows,
                state.y.shown(),
            )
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

    fn accepts_horizontal_pan(&self) -> bool {
        self.state.x.end() > 0.0
    }

    fn clips(&self) -> bool {
        true
    }
}
