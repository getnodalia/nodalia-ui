//! Things of the same kind side by side, such as the pictures of a gallery.

use alloc::vec::Vec;

use super::View;
use crate::geometry::{Constraints, Point, Size};
use crate::tree::{LayoutCx, Widget};

/// How [`tiles`] shares the width out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tiles {
    /// No tile is narrower than this, unless there is no room for one.
    pub narrowest: f32,
    /// Between the tiles, on both axes.
    pub gap: f32,
    /// How many there are side by side at most.
    pub most: usize,
}

impl Tiles {
    /// (columns, the width of each) in `width`.
    fn columns(self, width: f32) -> (usize, f32) {
        let (gap, narrowest) = (self.gap.max(0.0), self.narrowest.max(1.0));
        let fit = ((width + gap) / (narrowest + gap)).floor();
        let columns = (fit.max(1.0) as usize).min(self.most.max(1));
        let share = (width - gap * (columns - 1) as f32) / columns as f32;
        (columns, share.max(0.0))
    }
}

impl Widget for Tiles {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        let width = if constraints.max.width.is_finite() {
            constraints.max.width
        } else {
            self.narrowest.max(constraints.min.width)
        };
        let (columns, share) = self.columns(width);
        let limits = Constraints {
            min: Size::new(share, 0.0),
            max: Size::new(share, f32::INFINITY),
        };
        let (gap, count) = (self.gap.max(0.0), cx.child_count());
        let (mut top, mut first) = (0.0, 0);
        while first < count {
            let next = (first + columns).min(count);
            let mut tallest = 0.0_f32;
            for i in first..next {
                tallest = tallest.max(cx.layout_child(i, limits).height);
                cx.place_child(i, Point::new((i - first) as f32 * (share + gap), top));
            }
            top += tallest + if next < count { gap } else { 0.0 };
            first = next;
        }
        constraints.constrain(Size::new(width, top))
    }
}

/// `children` in rows, in as many columns of the same width as fit, each as tall as it wants to be at that
/// width. It lays all of them out: for hundreds, a [`super::grid`] costs less.
pub fn tiles(tiles: Tiles, children: impl IntoIterator<Item = View>) -> View {
    View::new(tiles, children.into_iter().collect())
}

struct Proportion {
    width_over_height: f32,
}

impl Widget for Proportion {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        let ratio = self.width_over_height;
        let (width, height) = (constraints.max.width, constraints.max.height);
        let wanted = if width.is_finite() && width / ratio <= height {
            Size::new(width, width / ratio)
        } else if height.is_finite() {
            Size::new(height * ratio, height)
        } else {
            constraints.min
        };
        let size = constraints.constrain(wanted);
        cx.layout_child(0, Constraints::tight(size));
        cx.place_child(0, Point::ZERO);
        size
    }
}

/// `child` as large as it can be with a width of `width_over_height` times its height, such as 16.0 / 9.0. What
/// is not a number above zero is taken as a square.
pub fn proportion(width_over_height: f32, child: View) -> View {
    let usable = width_over_height.is_finite() && width_over_height > 0.0;
    let widget = Proportion {
        width_over_height: if usable { width_over_height } else { 1.0 },
    };
    View::new(widget, Vec::from([child]))
}
