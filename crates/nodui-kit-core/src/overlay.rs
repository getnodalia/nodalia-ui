//! What is shown on top of the rest of the interface: menus, dialogs and hints.

use crate::geometry::{Point, Rect, Size};

/// Where an overlay goes, from the element it belongs to.
///
/// One that does not fit on its side goes to the opposite one if there is more room there, and it is
/// moved as far as it takes to be seen whole.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Placement {
    #[default]
    Below,
    Above,
    Right,
    Left,
    /// In the middle of the window, whatever it belongs to.
    Center,
}

/// How an overlay treats what is under it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OverlayKind {
    /// It only shows something: the pointer and the keyboard go on as if it were not there.
    Hint,
    /// It has the keyboard, and a press outside closes it and does nothing else.
    #[default]
    Menu,
    /// It has the keyboard, and nothing outside it can be used until it is closed.
    Modal,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Overlay {
    pub placement: Placement,
    pub kind: OverlayKind,
}

impl Placement {
    /// The corner of an overlay of `size` that belongs to what is at `anchor`, inside `bounds`.
    pub(crate) fn corner(self, anchor: Rect, size: Size, bounds: Rect) -> Point {
        let below = bounds.max.y - anchor.max.y;
        let above = anchor.min.y - bounds.min.y;
        let right = bounds.max.x - anchor.max.x;
        let left = anchor.min.x - bounds.min.x;
        // The far side only when this one is too small and that one is larger.
        let first = |room: f32, other: f32, need: f32| room >= need || room >= other;
        let beneath = || Point::new(anchor.min.x, anchor.max.y);
        let over = || Point::new(anchor.min.x, anchor.min.y - size.height);
        let after = || Point::new(anchor.max.x, anchor.min.y);
        let before = || Point::new(anchor.min.x - size.width, anchor.min.y);
        let at = match self {
            Self::Below if first(below, above, size.height) => beneath(),
            Self::Below => over(),
            Self::Above if first(above, below, size.height) => over(),
            Self::Above => beneath(),
            Self::Right if first(right, left, size.width) => after(),
            Self::Right => before(),
            Self::Left if first(left, right, size.width) => before(),
            Self::Left => after(),
            Self::Center => Point::new(
                bounds.min.x + (bounds.width() - size.width) / 2.0,
                bounds.min.y + (bounds.height() - size.height) / 2.0,
            ),
        };
        // The start wins over the end when there is room for neither. Not `clamp`, which panics then.
        Point::new(
            at.x.min(bounds.max.x - size.width).max(bounds.min.x),
            at.y.min(bounds.max.y - size.height).max(bounds.min.y),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_overlay_goes_where_it_fits() {
        let bounds = Rect::new(0.0, 0.0, 100.0, 100.0);
        let size = Size::new(30.0, 40.0);
        let at = |placement: Placement, x: f32, y: f32| {
            let p = placement.corner(Rect::new(x, y, x + 10.0, y + 10.0), size, bounds);
            (p.x, p.y)
        };
        assert_eq!(at(Placement::Below, 20.0, 10.0), (20.0, 20.0));
        assert_eq!(at(Placement::Below, 20.0, 80.0), (20.0, 40.0), "above");
        assert_eq!(at(Placement::Above, 20.0, 80.0), (20.0, 40.0));
        assert_eq!(at(Placement::Above, 20.0, 10.0), (20.0, 20.0), "below");
        assert_eq!(at(Placement::Below, 90.0, 10.0), (70.0, 20.0), "moved in");
        assert_eq!(at(Placement::Right, 80.0, 10.0), (50.0, 10.0), "left");
        assert_eq!(
            at(Placement::Left, 5.0, 90.0),
            (15.0, 60.0),
            "right, and up"
        );
        assert_eq!(at(Placement::Center, 5.0, 90.0), (35.0, 30.0));
        let large = Placement::Below.corner(bounds, Size::new(500.0, 500.0), bounds);
        assert_eq!((large.x, large.y), (0.0, 0.0), "the start is what is seen");
    }
}
