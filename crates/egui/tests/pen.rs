//! Pens: the state between passes, and the path of a stroke with the pressure of each point.

use egui::{
    Context, Event, InputState, Modifiers, Pen, PenTool, PointerButton, PointerPathKind,
    PointerPathPoint, Pos2, RawInput, TouchDeviceId, TouchId, TouchPhase, pos2, vec2,
};

fn pass<R>(ctx: &Context, events: Vec<Event>, read: impl Fn(&InputState) -> R) -> R {
    let input = RawInput {
        events,
        ..Default::default()
    };
    let mut result = None;
    let mut output = ctx.run_ui(input, |ui| result = Some(ui.input(&read)));
    output.textures_delta.clear();
    result.expect("the pass ran")
}

fn path(ctx: &Context, events: Vec<Event>) -> Vec<PointerPathPoint> {
    pass(ctx, events, |i| i.pointer_path())
}

fn pen(pressure: f32) -> Event {
    Event::Pen(Some(Pen {
        in_contact: pressure > 0.0,
        pressure: Some(pressure),
        tilt: Some(vec2(10.0, 0.0)),
        ..Default::default()
    }))
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

fn summary(path: &[PointerPathPoint]) -> Vec<(f32, Option<f32>)> {
    path.iter()
        .map(|point| (point.pos.x, point.pressure()))
        .collect()
}

#[test]
fn every_point_of_a_stroke_has_the_pressure_of_its_moment() {
    let ctx = Context::default();
    let stroke = path(
        &ctx,
        vec![
            pen(0.0),
            Event::PointerMoved(pos2(1.0, 0.0)),
            pen(0.2),
            button(pos2(1.0, 0.0), true),
            pen(0.5),
            Event::PointerMoved(pos2(2.0, 0.0)),
            Event::MouseMoved(vec2(1.0, 0.0)),
            pen(0.9),
            Event::PointerMoved(pos2(3.0, 0.0)),
        ],
    );
    assert_eq!(
        summary(&stroke),
        [
            (1.0, Some(0.0)),
            (1.0, Some(0.2)),
            (2.0, Some(0.5)),
            (3.0, Some(0.9))
        ]
    );
    assert_eq!(
        stroke[1].kind,
        PointerPathKind::Pressed(PointerButton::Primary)
    );

    // The next pass goes on from there: a motion without a new sample keeps the pen's state.
    let next = path(
        &ctx,
        vec![
            Event::PointerMoved(pos2(4.0, 0.0)),
            pen(0.0),
            button(pos2(4.0, 0.0), false),
        ],
    );
    assert_eq!(summary(&next), [(4.0, Some(0.9)), (4.0, Some(0.0))]);
}

#[test]
fn a_pressure_that_changes_in_place_is_a_point() {
    let ctx = Context::default();
    path(&ctx, vec![pen(0.1), Event::PointerMoved(pos2(7.0, 0.0))]);
    let pressed_harder = path(&ctx, vec![pen(0.4), pen(0.8)]);
    assert_eq!(
        summary(&pressed_harder),
        [(7.0, Some(0.4)), (7.0, Some(0.8))]
    );
    assert!(path(&ctx, vec![]).is_empty());
}

#[test]
fn the_pen_stays_until_it_leaves_or_a_mouse_takes_over() {
    let ctx = Context::default();
    let eraser = Pen {
        tool: PenTool::Eraser,
        ..Default::default()
    };
    let read = |i: &InputState| i.pen();
    let moved = Event::PointerMoved(pos2(1.0, 1.0));
    assert_eq!(pass(&ctx, vec![], read), None);
    let events = vec![Event::Pen(Some(eraser)), moved.clone()];
    assert_eq!(pass(&ctx, events, read), Some(eraser));
    assert_eq!(pass(&ctx, vec![], read), Some(eraser));
    assert!(path(&ctx, vec![moved.clone()])[0].is_eraser());
    assert_eq!(pass(&ctx, vec![Event::PointerGone], read), None);

    let events = vec![Event::Pen(Some(eraser)), moved.clone()];
    pass(&ctx, events, read);
    let mouse = path(&ctx, vec![Event::Pen(None), moved]);
    assert_eq!((mouse.len(), mouse[0].pressure()), (1, None));
}

#[test]
fn a_touch_that_tells_its_force_has_pressure() {
    let ctx = Context::default();
    let touch = |phase, force| Event::Touch {
        device_id: TouchDeviceId(1),
        id: TouchId(1),
        phase,
        pos: pos2(1.0, 0.0),
        force,
    };
    let stroke = path(
        &ctx,
        vec![
            touch(TouchPhase::Start, Some(0.3)),
            button(pos2(1.0, 0.0), true),
            touch(TouchPhase::Move, Some(0.6)),
            Event::PointerMoved(pos2(2.0, 0.0)),
        ],
    );
    assert_eq!(summary(&stroke), [(1.0, Some(0.3)), (2.0, Some(0.6))]);
    // Zero is how a screen that can't tell says so.
    let finger = path(
        &ctx,
        vec![
            touch(TouchPhase::Move, Some(0.0)),
            Event::PointerMoved(pos2(3.0, 0.0)),
        ],
    );
    assert_eq!(finger[0].pressure(), None);
}

#[test]
fn a_broken_pressure_is_not_passed_on() {
    let ctx = Context::default();
    let stroke = path(
        &ctx,
        vec![
            pen(f32::NAN),
            Event::PointerMoved(pos2(1.0, 0.0)),
            pen(7.0),
            Event::PointerMoved(pos2(2.0, 0.0)),
        ],
    );
    assert_eq!(summary(&stroke), [(1.0, None), (2.0, Some(1.0))]);
}

#[test]
fn the_start_of_a_drag_is_kept_until_it_is_known_to_be_one() {
    let ctx = Context::default();
    let press = |i: &InputState| i.pointer_press_path().to_vec();
    let at = |x| Event::PointerMoved(pos2(x, 0.0));
    pass(&ctx, vec![pen(0.0), at(1.0)], press);
    pass(&ctx, vec![pen(0.1), button(pos2(1.0, 0.0), true)], press);
    pass(&ctx, vec![pen(0.2), at(2.0), pen(0.3), at(3.0)], press);
    let begun = pass(&ctx, vec![pen(0.4), at(9.0)], press);
    assert_eq!(
        summary(&begun),
        [
            (1.0, Some(0.1)),
            (2.0, Some(0.2)),
            (3.0, Some(0.3)),
            (9.0, Some(0.4))
        ]
    );
    // It ends with the release, and the next press starts over.
    let events = vec![pen(0.0), button(pos2(9.0, 0.0), false), at(10.0)];
    assert_eq!(pass(&ctx, events, press).len(), 5);
    assert_eq!(pass(&ctx, vec![at(11.0)], press).len(), 5);
    let events = vec![pen(0.7), button(pos2(11.0, 0.0), true)];
    assert_eq!(summary(&pass(&ctx, events, press)), [(11.0, Some(0.7))]);
}

#[test]
fn tilt_as_altitude_and_azimuth() {
    let angles = |x, y| {
        let pen = Pen {
            tilt: Some(vec2(x, y)),
            ..Default::default()
        };
        let (altitude, azimuth) = pen.altitude_azimuth().unwrap();
        (altitude.round(), azimuth.round())
    };
    assert_eq!(angles(0.0, 0.0), (90.0, 0.0));
    assert_eq!(angles(30.0, 0.0), (60.0, 0.0));
    assert_eq!(angles(0.0, 30.0), (60.0, 90.0));
    assert_eq!(angles(-45.0, 0.0), (45.0, 180.0));
    // tan(35.26°) = 1/√2 on both axes: 45° from the vertical, toward the upper right.
    assert_eq!(angles(35.264, -35.264), (45.0, 315.0));
    assert_eq!(angles(90.0, 0.0).0, 0.0);
    assert_eq!(Pen::default().altitude_azimuth(), None);
}
