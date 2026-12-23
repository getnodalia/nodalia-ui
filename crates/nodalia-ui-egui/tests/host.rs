//! A core interface inside an egui window: it takes part like any widget.

use egui::accesskit::{Action, ActionRequest, NodeId, Role, Toggled, TreeId, TreeUpdate};
use egui::{Context, Event, Key, Modifiers, PointerButton, Pos2, RawInput, pos2, vec2};
use nodalia_ui_core::geometry::Point;
use nodalia_ui_core::overlay::{OverlayKind, Placement};
use nodalia_ui_core::reactive::Signal;
use nodalia_ui_core::scene::{Color, Family, TextStyle};
use nodalia_ui_core::view::{
    FrameStyle, button, column, enabled, frame, list, menu_item, popup, sized, styled_text, text,
    toggle,
};
use nodalia_ui_egui::Host;

struct App {
    ctx: Context,
    host: Host,
    /// Clicks on the egui button before the host.
    clicks: usize,
    before: egui::Id,
    after: egui::Id,
}

impl App {
    fn new(host: Host) -> Self {
        let (ctx, id) = (Context::default(), egui::Id::NULL);
        Self {
            ctx,
            host,
            clicks: 0,
            before: id,
            after: id,
        }
    }

    /// The interface between two egui buttons, at (8, 40).
    fn pass(&mut self, events: Vec<Event>) -> egui::FullOutput {
        let input = RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(300.0, 300.0))),
            events,
            ..RawInput::default()
        };
        let Self {
            ctx,
            host,
            clicks,
            before,
            after,
        } = self;
        let mut output = ctx.run_ui(input, |ui| {
            let mut area = |y: f32, h: f32, add: &mut dyn FnMut(&mut egui::Ui)| {
                let rect = egui::Rect::from_min_size(pos2(8.0, y), vec2(200.0, h));
                ui.scope_builder(egui::UiBuilder::new().max_rect(rect), add);
            };
            area(8.0, 20.0, &mut |ui| {
                let button = ui.button("before");
                *before = button.id;
                *clicks += usize::from(button.clicked());
            });
            area(40.0, 200.0, &mut |ui| {
                host.show(ui, vec2(200.0, 200.0));
            });
            area(250.0, 20.0, &mut |ui| *after = ui.button("after").id);
        });
        // Nothing is drawn here.
        output.textures_delta.clear();
        output
    }

    fn key(&mut self, key: Key, modifiers: Modifiers) {
        let event = |pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        };
        self.pass(vec![Event::ModifiersChanged(modifiers), event(true)]);
        self.pass(vec![event(false)]);
    }

    fn click(&mut self, pos: Pos2) {
        self.pass(vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            self.pass(vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::default(),
            }]);
        }
    }

    fn focused(&self) -> Option<egui::Id> {
        self.ctx.memory(|m| m.focused())
    }
}

/// Where a text is drawn in the window, if it is.
fn drawn(output: &egui::FullOutput, what: &str) -> Option<egui::Rect> {
    output.shapes.iter().rev().find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.text() == what => {
            Some(t.visual_bounding_rect().intersect(s.clip_rect)).filter(|r| r.is_positive())
        }
        _ => None,
    })
}

#[test]
fn a_menu_covers_the_rest_of_the_window_and_keeps_the_keyboard() {
    let (open, count) = (Signal::new(false), Signal::new(0));
    let show = open.clone();
    // It opens from the bottom of the host, over the egui button that is after it.
    let view = column([
        sized(None, Some(180.0), text("space")),
        popup(
            "File",
            open.clone(),
            OverlayKind::Menu,
            Placement::Below,
            button("Open", move || show.set(true), |_| text("Open")),
            {
                let (count, open) = (count.clone(), open.clone());
                move || {
                    let (count, open) = (count.clone(), open.clone());
                    let press = move || {
                        count.update(|n| *n += 1);
                        open.set(false);
                    };
                    let item = menu_item("Save", press, |_| text("Save"));
                    column([item, sized(Some(80.0), Some(50.0), text("rest"))])
                }
            },
        ),
    ]);
    let mut app = App::new(Host::new(view));
    app.ctx.enable_accesskit();
    app.pass(vec![]);
    app.pass(vec![]);
    let open_at = pos2(12.0, 40.0 + 185.0);
    app.click(open_at);
    assert!(open.get());
    let out = app.pass(vec![]);
    let save = drawn(&out, "Save").expect("on the window, though outside the host");
    let host = app.focused().expect("the host has the keyboard");
    let update = out.platform_output.accesskit_update.expect("on");
    assert!(find(&update, Role::Menu).next().is_some());
    assert_eq!(find(&update, Role::MenuItem).count(), 1);

    // The egui button is under the menu, and does not get this.
    app.pass(vec![]);
    app.click(save.center());
    assert_eq!((count.get(), open.get()), (1, false));
    app.pass(vec![]);

    // Over another widget, a press only closes the menu.
    app.click(open_at);
    app.pass(vec![]);
    app.pass(vec![]);
    assert!(open.get());
    app.click(pos2(12.0, 14.0));
    assert!(!open.get());
    app.pass(vec![]);
    assert_eq!((app.focused(), app.clicks), (Some(host), 0));

    // With the keyboard alone.
    app.key(Key::Enter, Modifiers::NONE);
    app.pass(vec![]);
    assert!(open.get());
    app.key(Key::Escape, Modifiers::NONE);
    assert!(!open.get());
    app.key(Key::Enter, Modifiers::NONE);
    app.key(Key::Enter, Modifiers::NONE);
    assert_eq!(count.get(), 2);
    app.pass(vec![]);
    app.pass(vec![]);
    app.click(pos2(12.0, 14.0));
    assert_eq!(app.clicks, 1, "the window is free again");
}

#[test]
fn a_dialog_opened_from_outside_takes_the_keyboard() {
    let (open, count) = (Signal::new(false), Signal::new(0));
    let view = popup(
        "Quit?",
        open.clone(),
        OverlayKind::Modal,
        Placement::Center,
        text("page"),
        {
            let count = count.clone();
            move || counter("Yes", &count)
        },
    );
    let mut app = App::new(Host::new(view));
    app.pass(vec![]);
    app.ctx.memory_mut(|m| m.request_focus(app.before));
    app.pass(vec![]);
    open.set(true);
    app.pass(vec![]);
    assert_ne!(app.focused(), Some(app.before));
    app.pass(vec![]);
    app.key(Key::Enter, Modifiers::NONE);
    assert_eq!(count.get(), 1);
    app.key(Key::Tab, Modifiers::NONE);
    app.key(Key::Enter, Modifiers::NONE);
    assert_eq!(count.get(), 2, "Tab stays in the dialog");
    app.click(pos2(12.0, 14.0));
    assert_eq!((open.get(), app.clicks), (true, 0));
}

#[test]
fn what_is_disabled_is_drawn_faded_and_the_pointer_says_what_is_pressed() {
    let (on, count) = (Signal::new(true), Signal::new(0));
    let mut app = App::new(Host::new(enabled(on.clone(), counter("Add", &count))));
    let color = |out: &egui::FullOutput| {
        let shapes = out.shapes.iter().map(|s| &s.shape);
        let mut found = shapes.filter_map(|s| match s {
            egui::Shape::Text(t) if t.galley.text() == "Add" => Some(t.fallback_color),
            _ => None,
        });
        found.next().expect("drawn")
    };
    app.pass(vec![]);
    let at = pos2(12.0, 45.0);
    app.pass(vec![Event::PointerMoved(at)]);
    let out = app.pass(vec![]);
    let hand = egui::CursorIcon::PointingHand;
    assert_eq!(color(&out), egui::Color32::BLACK);
    assert_eq!(out.platform_output.cursor_icon, hand);
    on.set(false);
    let out = app.pass(vec![]);
    assert!(color(&out).a() < 128);
    assert_ne!(out.platform_output.cursor_icon, hand);
    app.click(at);
    assert_eq!(count.get(), 0);
}

#[test]
fn a_line_that_does_not_fit_ends_in_an_ellipsis_and_faces_have_names() {
    let mut fonts = egui::FontDefinitions::default();
    let mono = fonts.families[&egui::FontFamily::Monospace].clone();
    let named = egui::FontFamily::Name("code".into());
    fonts.families.insert(named, mono);
    let line = |what: &'static str, family| {
        let style = TextStyle::new(14.0).family(family).one_line();
        let line = styled_text(what, style, Color::BLACK);
        sized(Some(60.0), None, line)
    };
    let mut app = App::new(Host::new(column([
        line("a very long name\nin two lines", Family::Body),
        line("iiii", Family::Named("code")),
        line("iiiii", Family::Monospace),
        line("short", Family::Named("nobody has this one")),
    ])));
    app.ctx.set_fonts(fonts);
    let out = app.pass(vec![]);
    let texts: Vec<_> = out
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.pos.x < 60.0 && t.pos.y > 39.0 && t.pos.y < 200.0 => Some(t),
            _ => None,
        })
        .collect();
    assert_eq!(texts.len(), 4);
    let first = &texts[0].galley;
    assert!(first.elided && first.rows.len() == 1 && first.size().x <= 60.5);
    let advance = |i: usize, n: f32| texts[i].galley.size().x / n;
    assert!(
        (advance(1, 4.0) - advance(2, 5.0)).abs() < 0.5,
        "the same face"
    );
    assert!(!texts[3].galley.elided);
}

fn counter(label: &'static str, count: &Signal<i32>) -> nodalia_ui_core::view::View {
    let count = count.clone();
    button(
        label,
        move || count.update(|n| *n += 1),
        move |_| text(label),
    )
}

#[test]
fn a_change_wakes_egui_and_an_idle_pass_does_nothing() {
    let name = Signal::new("one".to_owned());
    let mut app = App::new(Host::new(column([text("still"), text(name.clone())])));
    for _ in 0..4 {
        app.pass(vec![]);
    }
    assert_eq!(app.host.work(), Default::default());
    assert!(!app.ctx.has_requested_repaint());
    name.set("two".to_owned());
    assert!(app.ctx.has_requested_repaint());
    app.pass(vec![]);
    assert_eq!(app.host.work().painted, 1);
}

#[test]
fn it_is_clicked_where_it_is_shown() {
    let count = Signal::new(0);
    let mut app = App::new(Host::new(column([text("title"), counter("Add", &count)])));
    app.pass(vec![]);
    let node = app.host.core().semantics();
    let button = node
        .iter()
        .find(|n| n.semantics.label.as_deref() == Some("Add"));
    let b = button.expect("a button").bounds;
    let at = pos2(8.0 + b.min.x + 2.0, 40.0 + b.min.y + 2.0);
    app.click(at);
    assert_eq!(count.get(), 1);
    app.click(at + vec2(0.0, 60.0));
    app.click(pos2(20.0, 260.0));
    assert_eq!(count.get(), 1, "neither beside it nor on an egui widget");
}

#[test]
fn a_window_on_top_keeps_its_clicks() {
    let count = Signal::new(0);
    let mut host = Host::new(counter("Add", &count).into_wide());
    let ctx = Context::default();
    let mut pass = |events: Vec<Event>| {
        let input = RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(300.0, 300.0))),
            events,
            ..RawInput::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            host.show(ui, vec2(200.0, 200.0));
            egui::Area::new(egui::Id::unique("over"))
                .fixed_pos(pos2(0.0, 0.0))
                .show(ui.ctx(), |ui| {
                    ui.allocate_response(vec2(60.0, 60.0), egui::Sense::click())
                });
        });
        output.textures_delta.clear();
    };
    pass(vec![]);
    pass(vec![]);
    for (at, expected) in [(pos2(30.0, 15.0), 0), (pos2(100.0, 15.0), 1)] {
        pass(vec![Event::PointerMoved(at)]);
        for pressed in [true, false] {
            pass(vec![Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::default(),
            }]);
        }
        assert_eq!(count.get(), expected);
    }
}

/// As wide as the panel, to have room under and beside a window on top.
trait Wide {
    fn into_wide(self) -> Self;
}

impl Wide for nodalia_ui_core::view::View {
    fn into_wide(self) -> Self {
        nodalia_ui_core::view::sized(Some(200.0), Some(40.0), self)
    }
}

#[test]
fn tab_comes_in_goes_through_and_goes_out_on_both_sides() {
    let (a, b) = (Signal::new(0), Signal::new(0));
    let mut app = App::new(Host::new(column([counter("A", &a), counter("B", &b)])));
    app.pass(vec![]);
    let inside = |app: &App| {
        let nodes = app.host.core().semantics();
        let n = nodes.into_iter().find(|n| n.focused)?;
        n.semantics.label
    };
    let mut seen = Vec::new();
    for _ in 0..4 {
        app.key(Key::Tab, Modifiers::NONE);
        seen.push((
            inside(&app),
            app.focused() == Some(app.before),
            app.focused() == Some(app.after),
        ));
    }
    let named = |s: &str| (Some(s.to_owned()), false, false);
    let (before, after) = ((None, true, false), (None, false, true));
    assert_eq!(seen, [before.clone(), named("A"), named("B"), after]);
    seen.clear();
    for _ in 0..3 {
        app.key(Key::Tab, Modifiers::SHIFT);
        app.pass(vec![]);
        seen.push((
            inside(&app),
            app.focused() == Some(app.before),
            app.focused() == Some(app.after),
        ));
    }
    assert_eq!(seen, [named("B"), named("A"), before]);
    app.key(Key::Tab, Modifiers::NONE);
    app.key(Key::Enter, Modifiers::NONE);
    app.key(Key::Space, Modifiers::NONE);
    assert_eq!((a.get(), b.get()), (2, 0));
}

fn find(update: &TreeUpdate, role: Role) -> impl Iterator<Item = &(NodeId, egui::accesskit::Node)> {
    update.nodes.iter().filter(move |(_, n)| n.role() == role)
}

#[test]
fn a_screen_reader_finds_and_works_it() {
    let (count, on) = (Signal::new(0), Signal::new(false));
    let mut app = App::new(Host::new(column([
        text("Units"),
        counter("Add", &count),
        toggle("Grid", on.clone(), |_, _| text("Grid")),
    ])));
    app.ctx.enable_accesskit();
    app.pass(vec![]);
    let tree = |app: &mut App| {
        app.pass(vec![])
            .platform_output
            .accesskit_update
            .expect("on")
    };
    let update = tree(&mut app);
    assert!(find(&update, Role::Label).any(|(_, n)| n.value() == Some("Units")));
    let (add, _) = find(&update, Role::Button)
        .find(|(_, n)| n.label() == Some("Add"))
        .expect("the button");
    let (grid, node) = find(&update, Role::CheckBox).next().expect("the box");
    assert_eq!(
        (node.label(), node.toggled()),
        (Some("Grid"), Some(Toggled::False))
    );
    let parents = update
        .nodes
        .iter()
        .filter(|(_, n)| n.children().contains(add));
    let parents: Vec<_> = parents.map(|(_, n)| n.role()).collect();
    assert_eq!(
        parents,
        [Role::Group],
        "under the panel, not under the window"
    );

    for target_node in [*add, *grid] {
        app.pass(vec![Event::AccessKitActionRequest(ActionRequest {
            action: Action::Click,
            target_tree: TreeId::ROOT,
            target_node,
            data: None,
        })]);
    }
    assert_eq!((count.get(), on.get()), (1, true));
    let update = tree(&mut app);
    let (_, node) = find(&update, Role::CheckBox).next().expect("the box");
    assert_eq!(node.toggled(), Some(Toggled::True));
}

#[test]
fn the_wheel_scrolls_a_list_that_can_move() {
    let offset = Signal::new(0.0);
    let view = list(1_000_usize, 20.0, offset.clone(), |i| text(i.to_string()));
    let mut app = App::new(Host::new(view));
    app.pass(vec![Event::PointerMoved(pos2(50.0, 100.0))]);
    app.pass(vec![Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, -60.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: Modifiers::default(),
    }]);
    for _ in 0..60 {
        app.pass(vec![]);
    }
    assert!((offset.get() - 60.0).abs() < 1.0, "{}", offset.get());
}

#[test]
fn text_is_laid_out_again_when_the_scale_changes() {
    let look = FrameStyle {
        fill: Color::WHITE,
        ..FrameStyle::default()
    };
    let mut app = App::new(Host::new(frame(Point::new(4.0, 4.0), look, text("scale"))));
    app.pass(vec![]);
    app.pass(vec![]);
    assert_eq!(app.host.work(), Default::default());
    app.ctx.set_zoom_factor(2.0);
    app.pass(vec![]);
    app.pass(vec![]);
    let output = app.pass(vec![]);
    // The glyphs are the ones for this scale, not the old ones drawn twice as large.
    let scales: Vec<f32> = output
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == "scale" => Some(t.galley.pixels_per_point),
            _ => None,
        })
        .collect();
    assert_eq!(scales, [2.0]);
}
