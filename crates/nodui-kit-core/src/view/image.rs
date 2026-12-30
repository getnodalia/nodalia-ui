//! A picture that the app already has in memory, such as a thumbnail or a frame of video.

use alloc::rc::Rc;

use super::{IntoProp, Prop, View};
use crate::access::{Role, Semantics};
use crate::geometry::{Constraints, Point, Rect, Size};
use crate::scene::{Bitmap, Command, Painter};
use crate::tree::{LayoutCx, Widget};

struct Image {
    label: Rc<str>,
    bitmap: Prop<Rc<Bitmap>>,
    radius: f32,
}

impl Widget for Image {
    fn layout(&mut self, _cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        let fit = |max: f32, min: f32| if max.is_finite() { max } else { min };
        Size::new(
            fit(constraints.max.width, constraints.min.width),
            fit(constraints.max.height, constraints.min.height),
        )
    }

    fn paint(&self, painter: &mut Painter, size: Size) {
        painter.push(Command::Image {
            rect: Rect::from_size(Point::ZERO, size),
            bitmap: self.bitmap.get(),
            radius: self.radius,
        });
    }

    fn semantics(&self) -> Option<Semantics> {
        Some(Semantics::new(Role::Image).label(&*self.label))
    }
}

/// `bitmap` over all the room there is, cut at the edges to keep its proportions, with round corners.
///
/// The host keeps what it makes of a bitmap for as long as the same one is shown, so give a new one only when
/// the picture changes. `label` says what it shows, for those who cannot see it.
pub fn image<M>(label: &str, bitmap: impl IntoProp<Rc<Bitmap>, M>, radius: f32) -> View {
    let widget = Image {
        label: label.into(),
        bitmap: bitmap.into_prop(),
        radius,
    };
    View::new(widget, alloc::vec::Vec::new())
}
