//! A part of an egui window that scrolls, next to a scroll area of egui's.

use egui::{
    Align, Context, Event, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton, Pos2,
    RawInput, Rect, TouchDeviceId, TouchId, TouchPhase, Ui, UiBuilder, Vec2, pos2, vec2,
};
use nodui_kit_core::scene::Color;
use nodui_kit_core::view::ScrollBarStyle;
use nodui_kit_egui::{Pane, Room};

const BAR: ScrollBarStyle = ScrollBarStyle {
    width: 8.0,
    resting: 3.0,
    margin: 0.0,
    track: Color::rgba(0, 0, 0, 0),
    thumb: Color::rgba(200, 0, 0, 255),
    near: Color::rgba(0, 200, 0, 255),
    active: Color::rgba(0, 0, 200, 255),
    radius: 0.0,
    shortest: 20.0,
    time: 0.1,
};

/// The place they are in: 200 wide and high, at (8, 40).
const PLACE: Rect = Rect {
    min: pos2(8.0, 40.0),
    max: pos2(208.0, 240.0),
};

struct App {
    ctx: Context,
    time: f64,
}

impl App {
    fn new() -> Self {
        let ctx = Context::default();
        Self { ctx, time: 0.0 }
    }

    fn pass(&mut self, events: Vec<Event>, mut add: impl FnMut(&mut Ui)) -> egui::FullOutput {
        self.time += 1.0 / 60.0;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(300.0, 300.0))),
            time: Some(self.time),
            events,
            ..RawInput::default()
        };
        let mut output = self.ctx.run_ui(input, |ui| {
            ui.scope_builder(UiBuilder::new().max_rect(PLACE), &mut add);
        });
        output.textures_delta.clear();
        output
    }
}

fn wheel(phase: TouchPhase, source: MouseWheelSource, y: f32) -> Event {
    Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, y),
        phase,
        source,
        modifiers: Modifiers::default(),
    }
}

fn press(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::default(),
    }
}

fn finger(phase: TouchPhase, y: f32) -> Vec<Event> {
    let pos = pos2(50.0, y);
    let mut events = vec![
        Event::Touch {
            device_id: TouchDeviceId(0),
            id: TouchId(0),
            phase,
            pos,
            force: None,
        },
        Event::PointerMoved(pos),
    ];
    match phase {
        TouchPhase::Start => events.push(press(pos, true)),
        TouchPhase::Move => {}
        TouchPhase::End | TouchPhase::Cancel => {
            events.extend([press(pos, false), Event::PointerGone]);
        }
    }
    events
}

/// Forty rows of 50, and where the first one starts.
fn rows(ui: &mut Ui) -> f32 {
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    let top = ui.cursor().top();
    for _ in 0..40 {
        ui.allocate_space(vec2(100.0, 50.0));
    }
    top
}

/// The same gestures on both: where their contents are is the same in every pass.
#[test]
fn it_moves_like_a_scroll_area_of_egui() {
    let (trackpad, momentum) = (MouseWheelSource::Trackpad, MouseWheelSource::Momentum);
    let (start, step, end) = (TouchPhase::Start, TouchPhase::Move, TouchPhase::End);
    let mut script = vec![vec![Event::PointerMoved(pos2(50.0, 100.0))]];
    script.extend([-60.0, -90.0].map(|y| vec![wheel(step, MouseWheelSource::Wheel, y)]));
    script.extend((0..30).map(|_| vec![]));
    script.push(vec![wheel(start, trackpad, 0.0)]);
    let pulls = [30.0; 9].into_iter().chain([0.0; 5]).chain([-60.0; 8]);
    script.extend(pulls.map(|y| vec![wheel(step, trackpad, y)]));
    script.push(vec![wheel(end, trackpad, 0.0)]);
    script.push(vec![wheel(start, momentum, 0.0)]);
    script.extend((0..30).map(|n| vec![wheel(step, momentum, -30.0 * 0.9_f32.powi(n))]));
    script.push(vec![wheel(end, momentum, 0.0)]);
    script.extend((0..30).map(|_| vec![]));
    // It is known that there are fingers from the first one on.
    script.extend([start, end].map(|phase| finger(phase, 120.0)));
    let drag = script.len();
    script.push(finger(start, 120.0));
    script.extend((1..=7).map(|n| finger(step, 120.0 + 12.0 * n as f32)));
    // It is still moving when it leaves.
    script.push([finger(step, 216.0), finger(end, 216.0)].concat());
    script.extend((0..240).map(|_| vec![]));

    let (mut ours, mut theirs) = (App::new(), App::new());
    let mut pane = Pane::new(BAR);
    let (mut least, mut most) = (0.0_f32, 0.0_f32);
    let (mut before, mut rest) = (0.0, (0.0, 0.0));
    for (n, events) in script.into_iter().enumerate() {
        let (mut a, mut b) = (0.0, 0.0);
        ours.pass(events.clone(), |ui| {
            a = pane.show(ui, "p", Room::default(), rows).inner;
        });
        theirs.pass(events, |ui| {
            b = egui::ScrollArea::vertical().show(ui, rows).inner;
        });
        // Past an end egui goes a little further, and is as much ahead when it comes back.
        let near = if b > PLACE.top() { 5.0 } else { 3.0 };
        // How fast a finger left is measured another way. It goes on, and comes to rest.
        if n <= drag + 8 {
            assert!((a - b).abs() <= near, "pass {n}: {a}, egui {b}");
        }
        rest = (rest.1, a);
        (least, most) = (least.min(a), most.max(a));
        match n.checked_sub(drag) {
            Some(0) => before = a,
            Some(8) => assert!(a > before + 80.0, "a finger took it to {a} from {before}"),
            _ => {}
        }
    }
    assert!(rest.0 == rest.1 && rest.1 > before + 200.0, "{rest:?}");
    assert!(most > PLACE.top() + 5.0 && least < -400.0, "{least} {most}");
}

#[test]
fn it_takes_the_room_a_scroll_area_of_egui_takes() {
    for scrolls in [[false, true], [true, false], [true, true]] {
        takes_the_same_room(scrolls);
    }
}

fn takes_the_same_room(scrolls: [bool; 2]) {
    for content in [vec2(60.0, 30.0), vec2(150.0, 900.0), vec2(320.0, 120.0)] {
        for shrinks in [[true, true], [false, true], [true, false], [false, false]] {
            for most in [f32::INFINITY, 90.0] {
                let (mut ours, mut theirs) = (App::new(), App::new());
                let mut pane = Pane::new(BAR);
                let room = Room {
                    most,
                    shrinks,
                    scrolls,
                    ..Room::default()
                };
                let (mut a, mut b) = (Rect::NOTHING, Rect::NOTHING);
                for _ in 0..3 {
                    ours.pass(vec![], |ui| {
                        pane.show(ui, "p", room, |ui| ui.allocate_space(content));
                        a = ui.min_rect();
                    });
                    theirs.pass(vec![], |ui| {
                        egui::ScrollArea::new(scrolls)
                            .auto_shrink(shrinks)
                            .max_height(most)
                            .show(ui, |ui| ui.allocate_space(content));
                        b = ui.min_rect();
                    });
                }
                assert_eq!(a, b, "{scrolls:?} {content:?} {shrinks:?} {most}");
            }
        }
    }
}

/// Where the thumb is and its colour.
fn thumb(output: &egui::FullOutput) -> Option<(Rect, egui::Color32)> {
    let mut rects = output.shapes.iter().filter_map(|s| match &s.shape {
        egui::Shape::Rect(r) if r.fill.a() > 0 && r.rect.right() == PLACE.right() => Some(r),
        _ => None,
    });
    rects.next_back().map(|r| (r.rect, r.fill))
}

#[test]
fn its_bar_is_dragged_and_what_is_in_it_is_pressed() {
    let mut app = App::new();
    let mut pane = Pane::new(BAR);
    let mut clicks = 0;
    let mut pass = |events| {
        let output = app.pass(events, |ui| {
            let room = Room {
                shrinks: [false, false],
                ..Room::default()
            };
            pane.show(ui, "p", room, |ui| {
                let button = ui.add_sized([180.0, 40.0], egui::Button::new("here"));
                clicks += usize::from(button.clicked());
                rows(ui);
            });
        });
        (thumb(&output), pane.scroll().offset.get(), clicks)
    };
    pass(vec![]);
    pass(vec![Event::PointerMoved(pos2(50.0, 60.0))]);
    pass(vec![press(pos2(50.0, 60.0), true)]);
    assert_eq!(pass(vec![press(pos2(50.0, 60.0), false)]).2, 1);

    let on = pos2(204.0, 45.0);
    pass(vec![Event::PointerMoved(on)]);
    for _ in 0..12 {
        pass(vec![]);
    }
    let (bar, offset, _) = pass(vec![]);
    let (bar, color) = bar.expect("a bar");
    assert_eq!((bar.width(), bar.top(), offset), (8.0, 40.0, 0.0));
    assert_eq!(color, egui::Color32::from_rgb(0, 0, 200));
    pass(vec![press(on, true)]);
    let down = on + vec2(-60.0, 50.0);
    pass(vec![Event::PointerMoved(down)]);
    let (bar, offset, _) = pass(vec![press(down, false)]);
    assert!(offset > 400.0, "{offset}");
    assert!((bar.expect("a bar").0.top() - 90.0).abs() < 0.5);
    assert_eq!(pass(vec![]).2, 1, "a drag of the bar presses nothing");
}

#[test]
fn what_its_contents_ask_for_comes_into_view_little_by_little() {
    let (mut app, mut pane) = (App::new(), Pane::new(BAR));
    let mut pass = |to: Option<(f32, Option<Align>)>| {
        let mut at = Rect::NOTHING;
        app.pass(vec![], |ui| {
            pane.show(ui, "p", Room::default(), |ui| {
                let top = rows(ui);
                let row = |y| Rect::from_min_size(pos2(8.0, top + y), vec2(100.0, 50.0));
                if let Some((y, align)) = to {
                    ui.scroll_to_rect(row(y), align);
                }
                at = row(1_000.0);
            });
        });
        at.top()
    };
    let start = pass(None);
    assert_eq!(pass(Some((1_000.0, Some(Align::Center)))), start);
    let half = (0..6).map(|_| pass(None)).last().expect("a pass");
    assert!(half < start - 50.0 && half > 200.0, "{half}");
    let there = (0..30).map(|_| pass(None)).last().expect("a pass");
    assert_eq!(there, PLACE.center().y - 25.0);
    // In view, it stays.
    pass(Some((1_000.0, None)));
    let still = (0..30).map(|_| pass(None)).last().expect("a pass");
    assert_eq!(still, there);
}

#[test]
fn one_inside_another_scrolls_first_and_keeps_what_it_is_asked_for() {
    let (mut app, mut inner, mut outer) = (App::new(), Pane::new(BAR), Pane::new(BAR));
    let mut pass = |events, ask: bool| {
        app.pass(events, |ui| {
            outer.show(ui, "outer", Room::default(), |ui| {
                let room = Room {
                    most: 100.0,
                    ..Room::default()
                };
                inner.show(ui, "inner", room, |ui| {
                    let top = ui.cursor().top();
                    ui.allocate_space(vec2(150.0, 160.0));
                    if ask {
                        let row = Rect::from_min_size(pos2(8.0, top + 130.0), vec2(9.0, 30.0));
                        ui.scroll_to_rect(row, None);
                    }
                });
                rows(ui);
            });
        });
        (inner.scroll().offset.get(), outer.scroll().offset.get())
    };
    let wheel = |y| wheel(TouchPhase::Move, MouseWheelSource::Wheel, y);
    pass(vec![Event::PointerMoved(pos2(50.0, 80.0))], false);
    pass(vec![wheel(-30.0)], false);
    let after = (0..30).map(|_| pass(vec![], false)).last();
    assert_eq!(after.map(|(a, b)| (a.round(), b)), Some((30.0, 0.0)));
    pass(vec![], true);
    let after = (0..40).map(|_| pass(vec![], false)).last();
    assert_eq!(after, Some((60.0, 0.0)));
    // At its end the one around goes on.
    pass(vec![wheel(-30.0)], false);
    let after = (0..30).map(|_| pass(vec![], false)).last();
    assert_eq!(after.map(|(a, b)| (a, b.round())), Some((60.0, 30.0)));
}

#[test]
fn at_rest_it_asks_for_nothing_and_a_disabled_one_does_not_move() {
    let (mut app, mut pane) = (App::new(), Pane::new(BAR));
    let mut pass = |events, on: bool| {
        app.pass(events, |ui| {
            ui.add_enabled_ui(on, |ui| pane.show(ui, "p", Room::default(), rows));
        });
        (app.ctx.has_requested_repaint(), pane.scroll().offset.get())
    };
    let wheel = || vec![wheel(TouchPhase::Move, MouseWheelSource::Wheel, -60.0)];
    pass(vec![Event::PointerMoved(pos2(50.0, 80.0))], false);
    pass(wheel(), false);
    let after = (0..60).map(|_| pass(vec![], false)).last();
    assert_eq!(after, Some((false, 0.0)));
    pass(wheel(), true);
    let after = (0..60).map(|_| pass(vec![], true)).last();
    assert_eq!(
        after.map(|(more, at)| (more, at.round())),
        Some((false, 60.0))
    );
}

#[test]
fn another_goes_on_where_it_was() {
    let (mut app, mut pane) = (App::new(), Pane::new(BAR));
    let mut top = 0.0;
    for _ in 0..2 {
        app.pass(vec![], |ui| {
            top = pane.show(ui, "p", Room::default(), rows).inner;
        });
        pane.scroll().scroll_to(700.0);
    }
    assert_eq!(top, PLACE.top() - 700.0);
    let mut pane = Pane::at(BAR, pane.place());
    app.pass(vec![], |ui| {
        top = pane.show(ui, "p", Room::default(), rows).inner;
    });
    assert_eq!(top, PLACE.top() - 700.0);
}

/// Something larger than its place both ways, and where it starts.
fn sheet(ui: &mut Ui) -> Pos2 {
    ui.allocate_space(vec2(700.0, 900.0)).1.min
}

fn both() -> Room {
    Room {
        scrolls: [true, true],
        ..Room::default()
    }
}

#[test]
fn it_goes_both_ways_like_a_scroll_area_of_egui() {
    let roll = |source, x, y| {
        let Event::MouseWheel {
            unit,
            phase,
            modifiers,
            ..
        } = wheel(TouchPhase::Move, source, 0.0)
        else {
            unreachable!("a wheel")
        };
        let delta = vec2(x, y);
        vec![Event::MouseWheel {
            unit,
            delta,
            phase,
            source,
            modifiers,
        }]
    };
    let (trackpad, notched) = (MouseWheelSource::Trackpad, MouseWheelSource::Wheel);
    let mut script = vec![vec![Event::PointerMoved(pos2(50.0, 100.0))]];
    script.push(roll(notched, -50.0, 0.0));
    script.extend((0..20).map(|_| vec![]));
    script.push(roll(notched, 0.0, -50.0));
    script.extend((0..20).map(|_| vec![]));
    script.extend((0..8).map(|_| roll(trackpad, -20.0, -12.0)));
    script.extend((0..3).map(|_| roll(trackpad, 11.0, 0.0)));
    script.extend((0..30).map(|_| vec![]));

    let (mut ours, mut theirs) = (App::new(), App::new());
    let mut pane = Pane::new(BAR);
    let mut last = Pos2::ZERO;
    for (n, events) in script.into_iter().enumerate() {
        let (mut a, mut b) = (Pos2::ZERO, Pos2::ZERO);
        ours.pass(events.clone(), |ui| {
            a = pane.show(ui, "p", both(), sheet).inner;
        });
        theirs.pass(events, |ui| {
            b = egui::ScrollArea::both().show(ui, sheet).inner;
        });
        assert!((a - b).abs().max_elem() <= 3.0, "pass {n}: {a}, egui {b}");
        last = a;
    }
    assert!(last.x < PLACE.left() - 150.0 && last.y < PLACE.top() - 120.0);
}

#[test]
fn its_bar_at_the_bottom_is_dragged_and_the_corner_is_of_neither() {
    let (mut app, mut pane) = (App::new(), Pane::new(BAR));
    let mut pass = |events| {
        let output = app.pass(events, |ui| {
            pane.show(ui, "p", both(), sheet);
        });
        let rects = output.shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Rect(r) if r.fill.a() > 0 => Some(r.rect),
            _ => None,
        });
        let bars = rects.collect::<Vec<_>>();
        let offset = |s: &nodui_kit_core::view::Scroll| s.offset.get();
        (bars, offset(pane.scroll_across()), offset(pane.scroll()))
    };
    pass(vec![]);
    let (bars, ..) = pass(vec![]);
    let corner = PLACE.max - vec2(8.0, 8.0);
    assert_eq!(bars.len(), 2, "{bars:?}");
    for bar in bars {
        let (right, bottom) = (bar.right() == PLACE.right(), bar.bottom() == PLACE.bottom());
        assert!(right && bar.bottom() <= corner.y || bottom && bar.right() <= corner.x);
    }
    let on = pos2(20.0, 236.0);
    pass(vec![Event::PointerMoved(on)]);
    pass(vec![press(on, true)]);
    let (_, across, down) = pass(vec![Event::PointerMoved(on + vec2(60.0, -50.0))]);
    assert!(across > 150.0 && down == 0.0, "{across} {down}");
    pass(vec![press(on + vec2(60.0, -50.0), false)]);
}

#[test]
fn one_from_side_to_side_leaves_the_wheel_to_the_one_around_it() {
    let (mut app, mut inner, mut outer) = (App::new(), Pane::new(BAR), Pane::new(BAR));
    let mut pass = |events, ask: bool| {
        app.pass(events, |ui| {
            outer.show(ui, "outer", Room::default(), |ui| {
                let room = Room {
                    scrolls: [true, false],
                    ..Room::default()
                };
                inner.show(ui, "inner", room, |ui| {
                    let (_, all) = ui.allocate_space(vec2(900.0, 120.0));
                    if ask {
                        let end = Rect::from_min_max(pos2(all.right() - 20.0, all.top()), all.max);
                        ui.scroll_to_rect(end, None);
                    }
                });
                rows(ui);
            });
        });
        let (x, y) = (inner.scroll_across(), outer.scroll());
        (x.offset.get(), inner.scroll().offset.get(), y.offset.get())
    };
    pass(vec![Event::PointerMoved(pos2(50.0, 80.0))], false);
    let down = wheel(TouchPhase::Move, MouseWheelSource::Wheel, -30.0);
    pass(vec![down], false);
    let after = (0..30).map(|_| pass(vec![], false)).last().expect("a pass");
    assert_eq!((after.0, after.1, after.2.round()), (0.0, 0.0, 30.0));
    pass(vec![], true);
    let after = (0..60).map(|_| pass(vec![], false)).last().expect("a pass");
    assert_eq!((after.0, after.1), (700.0, 0.0));
}

#[test]
fn a_finger_moves_it_from_side_to_side() {
    let (mut app, mut pane) = (App::new(), Pane::new(BAR));
    let room = Room {
        scrolls: [true, false],
        ..Room::default()
    };
    let mut pass = |events| {
        app.pass(events, |ui| {
            pane.show(ui, "p", room, |ui| ui.allocate_space(vec2(900.0, 60.0)));
        });
        pane.scroll_across().offset.get()
    };
    let at = |phase, x| {
        let mut events = finger(phase, 60.0);
        for event in &mut events {
            if let Event::Touch { pos, .. }
            | Event::PointerMoved(pos)
            | Event::PointerButton { pos, .. } = event
            {
                pos.x = x;
            }
        }
        events
    };
    // It is known that there are fingers from the first one on.
    for phase in [TouchPhase::Start, TouchPhase::End] {
        pass(at(phase, 180.0));
    }
    pass(at(TouchPhase::Start, 180.0));
    for n in 1..=8 {
        pass(at(TouchPhase::Move, 180.0 - 12.0 * n as f32));
    }
    let there = pass(at(TouchPhase::End, 84.0));
    assert!(there > 70.0, "{there}");
}

#[test]
fn what_just_fits_in_a_place_between_pixels_has_no_bar() {
    let place = Rect::from_min_max(pos2(12.0, 104.0), pos2(222.1, 290.8));
    let (mut app, mut pane) = (App::new(), Pane::new(BAR));
    app.pass(Vec::new(), |ui| {
        let mut ui = ui.new_child(UiBuilder::new().max_rect(place));
        ui.set_clip_rect(place);
        let whole = ui.available_size();
        pane.show(&mut ui, "pane", both(), |ui| {
            ui.allocate_exact_size(whole, egui::Sense::hover())
        });
    });
    for scroll in [pane.scroll_across(), pane.scroll()] {
        let (content, view) = (scroll.content.get(), scroll.view.get());
        assert!(content <= view, "{content} in {view}");
    }
}
