//! The field a cell is written in.

use super::selection::GridEditor;
use crate::geometry::{Constraints, Point, Size};
use crate::scene::Color;
use crate::tree::{LayoutCx, Widget};
use crate::view::{FrameStyle, View, frame};

/// Keys of the editor carry this bit, apart from those of rows and merges.
pub(super) const KEY: u64 = 1 << 62;

pub(super) fn key(row: usize, column: usize) -> u64 {
    KEY | ((row as u64) << 32) | column as u64
}

pub(super) fn view(editor: &GridEditor) -> View {
    let field = crate::field::TextField::new(editor.draft());
    let body = match editor.look() {
        Some(look) => look(field),
        None => frame(
            Point::new(2.0, 0.0),
            FrameStyle {
                fill: Color::WHITE,
                ..FrameStyle::default()
            },
            field.view(),
        ),
    };
    View::new(Editor, alloc::vec![body])
}

/// Takes the keyboard when it appears and gives it back when it goes.
struct Editor;

impl Widget for Editor {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        cx.layout_child(0, constraints);
        cx.place_child(0, Point::ZERO);
        constraints.max
    }

    fn takes_focus(&self) -> bool {
        true
    }

    fn clips(&self) -> bool {
        true
    }
}
