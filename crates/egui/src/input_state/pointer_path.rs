use emath::Pos2;

use crate::{Event, Pen, PointerButton, PointerPathKind, PointerPathPoint, TouchPhase};

/// The path of the primary button's last press. See [`crate::InputState::pointer_press_path`].
#[derive(Clone, Debug, Default)]
pub(super) struct PressPath {
    points: Vec<PointerPathPoint>,
    held: bool,
}

impl PressPath {
    /// Far more than the time it takes to tell a drag from a click.
    const MAX_POINTS: usize = 4096;

    pub(super) fn points(&self) -> &[PointerPathPoint] {
        &self.points
    }

    pub(super) fn add(&mut self, point: PointerPathPoint) {
        if point.kind == PointerPathKind::Pressed(PointerButton::Primary) {
            self.points.clear();
            self.held = true;
        }
        if self.held && self.points.len() < Self::MAX_POINTS {
            self.points.push(point);
        }
        if point.kind == PointerPathKind::Released(PointerButton::Primary) {
            self.held = false;
        }
    }
}

/// What the pointer was when a pass started: what the first events of the pass add to.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct PointerPathState {
    pub(super) pen: Option<Pen>,
    pos: Option<Pos2>,
    touch_force: Option<f32>,
}

impl PointerPathState {
    /// Go through `events`, giving each report of the pointer to `visit`.
    pub(super) fn follow(&mut self, events: &[Event], mut visit: impl FnMut(PointerPathPoint)) {
        // A pen sample comes just before the motion or the button it belongs to. One that comes
        // alone is a point too: the pressure changed without moving.
        let mut alone = false;
        for event in events {
            match event {
                Event::Pen(pen) => {
                    if alone {
                        self.point(PointerPathKind::Moved, &mut visit);
                    }
                    self.pen = *pen;
                    alone = pen.is_some();
                }
                Event::Touch { force, phase, .. } => {
                    self.touch_force = match phase {
                        TouchPhase::Start | TouchPhase::Move => force.filter(|force| *force > 0.0),
                        TouchPhase::End | TouchPhase::Cancel => None,
                    };
                }
                Event::PointerMoved(pos) => {
                    alone = false;
                    self.pos = Some(*pos);
                    self.point(PointerPathKind::Moved, &mut visit);
                }
                Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    ..
                } => {
                    alone = false;
                    self.pos = Some(*pos);
                    let kind = if *pressed {
                        PointerPathKind::Pressed(*button)
                    } else {
                        PointerPathKind::Released(*button)
                    };
                    self.point(kind, &mut visit);
                }
                Event::PointerGone => *self = Self::default(),
                _ => {}
            }
        }
        if alone {
            self.point(PointerPathKind::Moved, &mut visit);
        }
    }

    fn point(&self, kind: PointerPathKind, visit: &mut impl FnMut(PointerPathPoint)) {
        if let Some(pos) = self.pos {
            visit(PointerPathPoint {
                pos,
                kind,
                pen: self.pen,
                touch_force: self.touch_force,
            });
        }
    }
}
