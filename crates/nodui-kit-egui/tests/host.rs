//! A core interface inside an egui window: it takes part like any widget.

use egui::accesskit::{
    Action, ActionData, ActionRequest, NodeId, Role, TextPosition, TextSelection, Toggled, TreeId,
    TreeUpdate,
};
use egui::{
    Context, Event, Key, Modifiers, PointerButton, Pos2, RawInput, TouchDeviceId, TouchId,
    TouchPhase, pos2, vec2,
};
use nodui_kit_core::field::{FieldColors, TextField};
use nodui_kit_core::geometry::{Point, Rect, Size};
use nodui_kit_core::overlay::{OverlayKind, Placement};
use nodui_kit_core::reactive::Signal;
use nodui_kit_core::scene::{Color, Family, Painter, Stroke, TextStyle};
use nodui_kit_core::view::{
    FrameStyle, Scroll, SliderStyle, Writing, button, column, enabled, frame, list, menu_item,
    number_field, popup, sized, slider, styled_text, text, toggle,
};
use nodui_kit_egui::Host;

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
        self.pass_with(RawInput {
            events,
            ..RawInput::default()
        })
    }

    fn pass_with(&mut self, mut input: RawInput) -> egui::FullOutput {
        input.screen_rect = Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(300.0, 300.0)));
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

/// egui fades and stops what is in a disabled part of a window; a host in it is a part of that.
#[test]
fn a_host_in_a_disabled_part_of_the_window_is_disabled_and_faded_once() {
    let (ctx, count) = (Context::default(), Signal::new(0));
    let mut host = Host::new(counter("Add", &count));
    let mut pass = |on: bool, events: Vec<Event>| {
        let input = RawInput {
            events,
            ..RawInput::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            ui.add_enabled_ui(on, |ui| {
                host.show(ui, vec2(200.0, 200.0));
            });
        });
        out.textures_delta.clear();
        let shapes = out.shapes.iter().map(|s| &s.shape);
        let mut found = shapes.filter_map(|s| match s {
            egui::Shape::Text(t) if t.galley.text() == "Add" => Some(t.fallback_color),
            _ => None,
        });
        found.next().expect("drawn").a()
    };
    let at = pos2(12.0, 14.0);
    let button = |pressed| Event::PointerButton {
        pos: at,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let mut click = |on| {
        pass(on, vec![Event::PointerMoved(at)]);
        pass(on, vec![button(true)]);
        pass(on, vec![button(false)])
    };
    assert_eq!(click(true), 255);
    assert_eq!(count.get(), 1);
    let faded = egui::Visuals::default().disabled_alpha();
    assert_eq!(click(false), (255.0 * faded).round() as u8);
    assert_eq!(count.get(), 1, "it is disabled");
    click(true);
    assert_eq!(count.get(), 2, "and works again");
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

fn counter(label: &'static str, count: &Signal<i32>) -> nodui_kit_core::view::View {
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
fn escape_ends_a_drag_and_puts_back_what_it_changed() {
    let value = Signal::new(3.0);
    let style = SliderStyle {
        height: 20.0,
        ..SliderStyle::default()
    };
    let view = column([slider("Size", value.clone(), (0.0, 100.0), 0.0, style)]);
    let mut app = App::new(Host::new(view));
    app.pass(vec![]);
    let (from, to) = (pos2(68.0, 50.0), pos2(98.0, 50.0));
    let press = Event::PointerButton {
        pos: from,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    };
    app.pass(vec![Event::PointerMoved(from)]);
    app.pass(vec![press]);
    app.pass(vec![Event::PointerMoved(to)]);
    assert!(value.get() > 3.0);
    app.key(Key::Escape, Modifiers::NONE);
    assert_eq!(value.get(), 3.0);
    app.pass(vec![Event::PointerMoved(from)]);
    assert_eq!(
        value.get(),
        3.0,
        "the button is still down, and moves nothing"
    );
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

impl Wide for nodui_kit_core::view::View {
    fn into_wide(self) -> Self {
        nodui_kit_core::view::sized(Some(200.0), Some(40.0), self)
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
fn a_panel_smaller_than_its_margins_shows_nothing() {
    let ctx = egui::Context::default();
    let mut host = Host::new(column([text("Clip"), text("Clip")]));
    for size in [vec2(42.0, -8.0), vec2(-3.0, 20.0), vec2(-3.0, -8.0)] {
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let shown = host.show(ui, size).rect;
            let named = host.show_as(ui, egui::Id::unique("squeezed"), size).rect;
            for rect in [shown, named] {
                assert_eq!(rect.size(), size.max(egui::Vec2::ZERO));
            }
        });
        output.textures_delta.clear();
    }
}

#[test]
fn a_screen_reader_opens_a_thing_and_hears_that_it_is_chosen() {
    use nodui_kit_core::view::{ItemAction, item};
    let (opened, chosen) = (Signal::new(0), Signal::new(false));
    let count = opened.clone();
    let open = move |action| {
        if let ItemAction::Click { times: 2, .. } = action {
            count.set(count.get() + 1);
        }
    };
    let mut app = App::new(Host::new(item("Clip", chosen.clone(), open, |_| {
        text("Clip")
    })));
    app.ctx.enable_accesskit();
    app.pass(vec![]);
    chosen.set(true);
    let output = app.pass(vec![]).platform_output;
    let update = output.accesskit_update.expect("on");
    let (clip, node) = find(&update, Role::ListItem).next().expect("the clip");
    assert_eq!((node.is_selected(), node.toggled()), (Some(true), None));
    assert!(node.supports_action(Action::Click));
    app.pass(vec![Event::AccessKitActionRequest(ActionRequest {
        action: Action::Click,
        target_tree: TreeId::ROOT,
        target_node: *clip,
        data: None,
    })]);
    assert_eq!(opened.get(), 1);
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
fn a_control_that_takes_the_whole_host_goes_by_its_id() {
    let count = Signal::new(0);
    let mut app = App::new(Host::new(counter("Add", &count)));
    app.ctx.enable_accesskit();
    app.pass(vec![]);
    let tree = app.pass(vec![]).platform_output.accesskit_update;
    let tree = tree.expect("on");
    let (add, _) = find(&tree, Role::Button)
        .find(|(_, n)| n.label() == Some("Add"))
        .expect("the button");
    let groups = find(&tree, Role::Group).filter(|(_, n)| n.children().contains(add));
    assert_eq!(groups.count(), 0, "nothing around it to be read");

    let target_node = *add;
    app.pass(vec![Event::AccessKitActionRequest(ActionRequest {
        action: Action::Click,
        target_tree: TreeId::ROOT,
        target_node,
        data: None,
    })]);
    assert_eq!(count.get(), 1);
}

#[test]
fn the_arrows_go_on_from_a_control_that_does_nothing_with_them() {
    let count = Signal::new(0);
    let mut app = App::new(Host::new(counter("Add", &count)));
    app.pass(vec![]);
    let before = app.before;
    app.ctx.memory_mut(|m| m.request_focus(before));
    for _ in 0..2 {
        app.key(Key::ArrowDown, Modifiers::NONE);
    }
    assert_eq!(app.focused(), Some(app.after));
    for _ in 0..2 {
        app.key(Key::ArrowUp, Modifiers::NONE);
    }
    assert_eq!(app.focused(), Some(app.before));

    let value = Signal::new(0.5);
    let bar = slider(
        "Level",
        value.clone(),
        (0.0, 1.0),
        0.0,
        SliderStyle::default(),
    );
    let mut app = App::new(Host::new(bar));
    app.pass(vec![]);
    let before = app.before;
    app.ctx.memory_mut(|m| m.request_focus(before));
    for _ in 0..3 {
        app.key(Key::ArrowDown, Modifiers::NONE);
    }
    assert!(value.get() < 0.5, "a slider keeps them");
    assert_ne!(app.focused(), Some(app.after));
}

/// egui takes the keyboard from a control with Escape, and only then does the control know of the key.
#[test]
fn escape_is_heard_before_the_keyboard_is_gone() {
    let (value, writing) = (Signal::new(5.0), Writing::default());
    let field = number_field(value.clone()).at_the_end();
    let mut app = App::new(Host::new(field.writing(writing.clone()).view()));
    app.pass(vec![]);
    let before = app.before;
    app.ctx.memory_mut(|m| m.request_focus(before));
    app.key(Key::Tab, Modifiers::NONE);
    app.pass(vec![egui::Event::Text("7".into())]);
    app.pass(vec![]);
    assert!(writing.on.get());
    app.key(Key::Escape, Modifiers::NONE);
    assert!(!writing.on.get());
    assert_eq!(value.get(), 5.0, "Escape forgets what was written");
}

/// A number has a field inside while it is written, which is smaller, and it is still the same control.
#[test]
fn a_number_goes_by_the_id_of_its_host_while_it_is_written_too() {
    let writing = Writing::default();
    let field = number_field(Signal::new(5.0)).writing(writing.clone());
    let mut app = App::new(Host::new(field.view()));
    app.ctx.enable_accesskit();
    app.pass(vec![]);
    let mut named = |role| {
        let tree = app.pass(vec![]).platform_output.accesskit_update;
        let tree = tree.expect("on");
        let ids: Vec<_> = find(&tree, role).map(|(id, _)| *id).collect();
        ids
    };
    let number = named(Role::SpinButton);
    assert_eq!(number.len(), 1);
    writing.on.set(true);
    named(Role::TextInput);
    assert_eq!(named(Role::TextInput), number);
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

#[test]
fn a_finger_on_the_screen_flings_a_list_and_a_trackpad_stretches_it() {
    let bar = Scroll::default();
    let view = list(1_000_usize, 20.0, bar.clone(), |i| text(i.to_string()));
    let mut app = App::new(Host::new(view));
    app.pass(vec![]);
    let finger = |phase, y: f32| {
        let pos = pos2(50.0, y);
        let mut events = vec![Event::Touch {
            device_id: TouchDeviceId(0),
            id: TouchId(0),
            phase,
            pos,
            force: None,
        }];
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::default(),
        };
        events.push(Event::PointerMoved(pos));
        match phase {
            TouchPhase::Start => events.push(button(true)),
            TouchPhase::Move => {}
            TouchPhase::End | TouchPhase::Cancel => {
                events.extend([button(false), Event::PointerGone]);
            }
        }
        events
    };
    app.pass(finger(TouchPhase::Start, 200.0));
    for n in 1..=10 {
        app.pass(finger(TouchPhase::Move, 200.0 - 12.0 * n as f32));
    }
    app.pass(finger(TouchPhase::End, 80.0));
    let left = bar.offset.get();
    assert!((left - 120.0).abs() < 1.0, "{left}");
    let mut frames = 0;
    while app.ctx.has_requested_repaint() && frames < 600 {
        app.pass(vec![]);
        frames += 1;
    }
    assert!(frames < 600, "it goes on asking for frames");
    assert!(bar.offset.get() > left + 200.0, "{}", bar.offset.get());

    bar.scroll_to(0.0);
    app.pass(vec![Event::PointerMoved(pos2(50.0, 100.0))]);
    let fingers = |phase, y| Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, y),
        phase,
        source: egui::MouseWheelSource::Trackpad,
        modifiers: Modifiers::default(),
    };
    app.pass(vec![fingers(TouchPhase::Start, 0.0)]);
    app.pass(vec![fingers(TouchPhase::Move, 60.0)]);
    app.pass(vec![]);
    assert!(bar.stretch.get() < -3.0, "{}", bar.stretch.get());
    app.pass(vec![fingers(TouchPhase::End, 0.0)]);
    for _ in 0..90 {
        app.pass(vec![]);
    }
    assert_eq!((bar.stretch.get(), bar.offset.get()), (0.0, 0.0));
}

/// The same fingers on the same content: a panel must not feel different for having moved to the core.
#[test]
fn a_list_moves_like_a_scroll_area_of_egui() {
    let gesture = |phase, source, y| Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, y),
        phase,
        source,
        modifiers: Modifiers::default(),
    };
    let (trackpad, momentum) = (
        egui::MouseWheelSource::Trackpad,
        egui::MouseWheelSource::Momentum,
    );
    let mut script = vec![
        vec![Event::PointerMoved(pos2(50.0, 100.0))],
        vec![gesture(TouchPhase::Start, trackpad, 0.0)],
    ];
    // Down, back past the start, held there, and let go; then thrown at the start.
    let pulls = [-30.0; 6].into_iter().chain([40.0; 9]).chain([0.0; 5]);
    script.extend(pulls.map(|y| vec![gesture(TouchPhase::Move, trackpad, y)]));
    script.push(vec![gesture(TouchPhase::End, trackpad, 0.0)]);
    script.extend((0..40).map(|_| vec![]));
    script.push(vec![gesture(TouchPhase::Start, trackpad, 0.0)]);
    script.push(vec![gesture(TouchPhase::Move, trackpad, -90.0)]);
    script.push(vec![gesture(TouchPhase::End, trackpad, 0.0)]);
    script.push(vec![gesture(TouchPhase::Start, momentum, 0.0)]);
    script.extend((0..30).map(|n| {
        let speed = 30.0 * 0.9_f32.powi(n);
        vec![gesture(TouchPhase::Move, momentum, speed)]
    }));
    script.push(vec![gesture(TouchPhase::End, momentum, 0.0)]);
    script.extend((0..40).map(|_| vec![]));

    let bar = Scroll::default();
    let view = list(100_usize, 20.0, bar.clone(), |i| text(i.to_string()));
    let mut app = App::new(Host::new(view));
    let ctx = Context::default();
    let mut furthest = 0.0_f32;
    for (n, events) in script.into_iter().enumerate() {
        app.pass(events.clone());
        let input = RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(300.0, 300.0))),
            events,
            ..RawInput::default()
        };
        let mut theirs = 0.0;
        let mut output = ctx.run_ui(input, |ui| {
            let rect = egui::Rect::from_min_size(pos2(8.0, 40.0), vec2(200.0, 200.0));
            ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                let area = egui::ScrollArea::vertical().auto_shrink(false);
                let shown = area.show(ui, |ui| ui.allocate_space(vec2(100.0, 2_000.0)));
                theirs = shown.state.unclamped_offset().y;
            });
        });
        output.textures_delta.clear();
        let ours = (bar.offset.get() + bar.stretch.get()) as f32;
        furthest = furthest.min(ours);
        // Past an end ours does not depend on the frame rate and keeps to the limit of 14 pixels;
        // egui's goes a few further.
        let most = if theirs < 0.0 { 5.0 } else { 0.1 };
        assert!(
            (ours - theirs).abs() < most,
            "frame {n}: {ours}, egui {theirs}"
        );
    }
    assert!(furthest < -5.0 && bar.stretch.get() == 0.0, "{furthest}");
}

/// One field with the keyboard.
fn writing(name: &str) -> (App, Signal<String>) {
    let value = Signal::new(name.to_owned());
    let field = TextField::new(value.clone()).label("Name");
    let mut app = App::new(Host::new(column([field.view()])));
    app.pass(vec![]);
    app.key(Key::Tab, Modifiers::NONE);
    app.key(Key::Tab, Modifiers::NONE);
    app.key(Key::End, Modifiers::NONE);
    (app, value)
}

#[test]
fn an_input_method_shows_what_it_composes_and_knows_where() {
    let (mut app, value) = writing("one ");
    let ime = |out: egui::FullOutput| out.platform_output.ime.expect("someone writes");
    let before = ime(app.pass(vec![]));
    let compose = |text: &str| {
        Event::Ime(egui::ImeEvent::Preedit {
            text: text.to_owned(),
            active_range_chars: Some(0..1),
        })
    };
    let out = app.pass(vec![compose("かな")]);
    assert!(drawn(&out, "one かな").is_some(), "in its place");
    assert_eq!(value.get(), "one ", "but not written yet");
    let composing = ime(out);
    assert!(composing.cursor_rect.left() > before.cursor_rect.left());
    let around = composing.surrounding_text.available().expect("known");
    assert_eq!((around.text.as_str(), around.cursor), ("one ", 4));

    app.key(Key::Backspace, Modifiers::NONE);
    assert_eq!(value.get(), "one ", "keys are the input method's meanwhile");
    app.pass(vec![Event::Ime(egui::ImeEvent::Commit("仮名".to_owned()))]);
    assert_eq!(value.get(), "one 仮名");
    app.key(Key::Backspace, Modifiers::NONE);
    assert_eq!(value.get(), "one 仮");

    // Elsewhere, there is nothing to write in.
    app.key(Key::Tab, Modifiers::NONE);
    let out = app.pass(vec![]);
    assert!(out.platform_output.ime.is_none());
}

#[test]
fn a_screen_reader_writes_in_a_field() {
    let (mut app, value) = writing("one two");
    app.ctx.enable_accesskit();
    app.pass(vec![]);
    let update = |app: &mut App| {
        let out = app.pass(vec![]);
        out.platform_output.accesskit_update.expect("on")
    };
    let tree = update(&mut app);
    let (field, node) = find(&tree, Role::TextInput).next().expect("the field");
    assert_eq!(
        (node.label(), node.value()),
        (Some("Name"), Some("one two"))
    );
    let caret = node.text_selection().expect("where the caret is").focus;
    assert_eq!(caret.character_index, 7);
    let parents = tree
        .nodes
        .iter()
        .filter(|(_, n)| n.children().contains(field));
    let parents: Vec<_> = parents.map(|(_, n)| n.role()).collect();
    assert_eq!(
        parents,
        [Role::Group],
        "under the panel, not under the window"
    );

    let ask = |app: &mut App, action: Action, data: ActionData| {
        app.pass(vec![Event::AccessKitActionRequest(ActionRequest {
            action,
            target_tree: TreeId::ROOT,
            target_node: *field,
            data: Some(data),
        })]);
    };
    let place = |character_index| TextPosition {
        node: caret.node,
        character_index,
    };
    let two = TextSelection {
        anchor: place(4),
        focus: place(7),
    };
    ask(
        &mut app,
        Action::SetTextSelection,
        ActionData::SetTextSelection(two),
    );
    let tree = update(&mut app);
    let (_, node) = find(&tree, Role::TextInput).next().expect("the field");
    assert_eq!(node.text_selection(), Some(&two));
    let words = |w: &str| ActionData::Value(w.into());
    ask(&mut app, Action::ReplaceSelectedText, words("three"));
    assert_eq!(value.get(), "one three");
    ask(&mut app, Action::SetValue, words("four"));
    assert_eq!(value.get(), "four");
    app.key(Key::Z, Modifiers::CTRL | Modifiers::COMMAND);
    assert_eq!(value.get(), "one three", "and it can be undone");
}

#[test]
fn a_caret_blinks_only_in_the_window_in_use() {
    let (mut app, _) = writing("one");
    let mut wait = |focused| {
        let mut last = core::time::Duration::ZERO;
        // What the first ones ask for is about something else, as the window that got the focus.
        for _ in 0..5 {
            let input = RawInput {
                focused,
                time: Some(100.0),
                ..RawInput::default()
            };
            let out = app.pass_with(input);
            last = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        }
        last
    };
    let blink = wait(true).as_secs_f32();
    assert!((0.2..2.0).contains(&blink), "waits {blink} s");
    assert_eq!(wait(false), core::time::Duration::MAX, "asks for nothing");
}

#[test]
fn letters_nobody_writes_are_for_menus() {
    let chosen = Signal::new(0);
    let open = Signal::new(true);
    let picked = chosen.clone();
    let item = move |name: &'static str, i: i32| {
        let chosen = picked.clone();
        menu_item(name, move || chosen.set(i), move |_| text(name))
    };
    let menu = popup(
        "File",
        open,
        OverlayKind::Menu,
        Placement::Below,
        text("File"),
        move || column([item("Open", 1), item("Save", 2)]),
    );
    let mut app = App::new(Host::new(column([menu])));
    app.pass(vec![]);
    app.pass(vec![]);
    app.pass(vec![Event::Text("s".to_owned())]);
    app.key(Key::Enter, Modifiers::NONE);
    assert_eq!(chosen.get(), 2);
}

#[test]
fn a_field_without_the_keyboard_waits_for_nothing() {
    let (mut app, _) = writing("one");
    assert!(app.host.core().next_frame().is_some());
    app.key(Key::Tab, Modifiers::NONE);
    app.pass(vec![]);
    assert_eq!(app.host.core().next_frame(), None);
}

#[test]
fn a_field_that_asks_for_the_keyboard_has_it_with_everything_chosen_when_it_appears() {
    let ctx = Context::default();
    let value = Signal::new(String::from("100"));
    let mut host = Host::new(
        TextField::new(value.clone())
            .autofocus()
            .view_with(|_| sized(Some(100.0), Some(20.0), nodui_kit_core::view::empty())),
    );
    let mut pass = |events: Vec<Event>| {
        let input = RawInput {
            events,
            ..RawInput::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            host.show(ui, egui::vec2(100.0, 20.0));
        });
        output.textures_delta.clear();
    };
    pass(Vec::new());
    pass(Vec::new());
    pass(vec![Event::Text("7".into())]);
    assert_eq!(value.get(), "7");
}

#[test]
fn what_is_painted_clipped_is_cut_and_what_follows_is_not() {
    let ctx = Context::default();
    let red = Color::rgb(255, 0, 0);
    let mut host = Host::new(nodui_kit_core::view::canvas(
        "cut",
        Size::new(100.0, 100.0),
        move |painter, _| {
            painter.clipped(Rect::new(0.0, 0.0, 40.0, 40.0), |painter| {
                painter.clipped(Rect::new(20.0, 10.0, 90.0, 90.0), |painter| {
                    painter.fill(Rect::new(0.0, 0.0, 100.0, 100.0), 0.0, red);
                });
            });
            painter.fill(Rect::new(0.0, 0.0, 100.0, 100.0), 0.0, Color::BLACK);
        },
    ));
    let mut origin = Pos2::ZERO;
    let mut output = ctx.run_ui(RawInput::default(), |ui| {
        origin = host.show(ui, egui::vec2(100.0, 100.0)).rect.min;
    });
    output.textures_delta.clear();
    let clip_of = |fill: egui::Color32| {
        output.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Rect(r) if r.fill == fill => Some(s.clip_rect),
            _ => None,
        })
    };
    let at = |x: f32, y: f32| origin + egui::vec2(x, y);
    assert_eq!(
        clip_of(egui::Color32::RED),
        Some(egui::Rect::from_min_max(at(20.0, 10.0), at(40.0, 40.0)))
    );
    assert_eq!(
        clip_of(egui::Color32::BLACK).map(|c| c.max),
        Some(at(100.0, 100.0))
    );
}

#[test]
fn a_border_stays_inside_what_it_frames() {
    let ctx = Context::default();
    let style = FrameStyle {
        stroke: Stroke {
            width: 2.0,
            color: Color::rgb(255, 0, 0),
        },
        ..FrameStyle::default()
    };
    // Against all four edges of the room there is, where what sticks out is cut.
    let mut host = Host::new(sized(
        Some(100.0),
        Some(20.0),
        frame(Point::ZERO, style, nodui_kit_core::view::empty()),
    ));
    let mut output = ctx.run_ui(RawInput::default(), |ui| {
        host.show(ui, egui::vec2(100.0, 20.0));
    });
    output.textures_delta.clear();
    let (shape, clip) = output
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Rect(r) if r.stroke.color == egui::Color32::RED => {
                Some((s.shape.visual_bounding_rect(), s.clip_rect))
            }
            _ => None,
        })
        .expect("the frame is drawn");
    assert!(clip.contains_rect(shape), "{shape:?} is cut by {clip:?}");
}

#[test]
fn chosen_text_of_a_field_can_have_a_colour_of_its_own() {
    let ctx = Context::default();
    let colors = FieldColors {
        selected_text: Some(Color::rgb(0, 255, 0)),
        ..FieldColors::default()
    };
    let mut host = Host::new(
        TextField::new(Signal::new(String::from("Sheet1")))
            .autofocus()
            .colors(colors)
            .view_with(|_| sized(Some(100.0), Some(20.0), nodui_kit_core::view::empty())),
    );
    let mut pass = || {
        let mut output = ctx.run_ui(RawInput::default(), |ui| {
            host.show(ui, egui::vec2(100.0, 20.0));
        });
        output.textures_delta.clear();
        output
    };
    pass();
    let output = pass();
    let texts: Vec<_> = output
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == "Sheet1" => {
                Some((t.fallback_color, t.galley.rect.width(), s.clip_rect))
            }
            _ => None,
        })
        .collect();
    let green: Vec<_> = texts
        .iter()
        .filter(|t| t.0 == egui::Color32::GREEN)
        .collect();
    let [(_, width, over)] = green[..] else {
        panic!("one green copy, not {texts:?}");
    };
    assert!((over.width() - width).abs() < 1.0, "{over:?} for {width}");
    // The plain copies do not reach under it, which would darken its edges.
    for (colour, _, clip) in &texts {
        if *colour != egui::Color32::GREEN {
            assert!(
                !clip.shrink(0.5).intersects(*over),
                "{clip:?} under {over:?}"
            );
        }
    }
}

/// What a canvas draws, as egui gets it.
fn painted(draw: impl Fn(&mut Painter) + 'static) -> Vec<egui::Shape> {
    let ctx = Context::default();
    let mut host = Host::new(nodui_kit_core::view::canvas(
        "drawing",
        Size::new(100.0, 100.0),
        move |painter, _| draw(painter),
    ));
    let mut output = ctx.run_ui(RawInput::default(), |ui| {
        host.show(ui, egui::vec2(100.0, 100.0));
    });
    output.textures_delta.clear();
    output.shapes.into_iter().map(|s| s.shape).collect()
}

#[test]
fn a_shape_of_straight_sides_can_be_filled() {
    let shapes = painted(|p| {
        let corners = [
            Point::new(0.0, 0.0),
            Point::new(10.0, 0.0),
            Point::new(0.0, 10.0),
        ];
        p.polygon(corners, Color::rgb(255, 0, 0));
    });
    assert!(shapes.iter().any(|s| matches!(
        s,
        egui::Shape::Path(path) if path.closed && path.fill == egui::Color32::RED && path.points.len() == 3
    )));
}

#[test]
fn a_fill_can_go_from_one_colour_to_another() {
    let shapes = painted(|p| {
        let rect = Rect::new(0.0, 0.0, 40.0, 10.0);
        p.gradient(rect, Color::rgb(255, 0, 0), Color::rgb(0, 0, 255));
    });
    let mesh = shapes.iter().find_map(|s| match s {
        egui::Shape::Mesh(mesh) => Some(mesh),
        _ => None,
    });
    let mesh = mesh.expect("a mesh");
    let left = mesh
        .vertices
        .iter()
        .map(|v| v.pos.x)
        .fold(f32::MAX, f32::min);
    for vertex in &mesh.vertices {
        let want = if vertex.pos.x == left {
            egui::Color32::RED
        } else {
            egui::Color32::BLUE
        };
        assert_eq!(vertex.color, want);
    }
}

#[test]
fn a_text_can_be_turned() {
    let shapes = painted(|p| {
        let rect = Rect::new(10.0, 50.0, 80.0, 70.0);
        p.turned_text(
            rect,
            -1.0,
            "up",
            TextStyle::new(12.0).one_line(),
            Color::BLACK,
        );
    });
    assert!(shapes.iter().any(|s| matches!(
        s,
        egui::Shape::Text(t) if t.galley.text() == "up" && t.angle == -1.0
    )));
}

#[test]
fn a_text_can_be_measured_while_drawing() {
    let shapes = painted(|p| {
        let style = TextStyle::new(12.0).one_line();
        let size = p.measure("a wide heading", style, f32::INFINITY);
        p.fill(
            Rect::new(0.0, 0.0, size.width, size.height),
            0.0,
            Color::rgb(255, 0, 0),
        );
        p.text(
            Rect::new(0.0, 40.0, 100.0, 60.0),
            "a wide heading",
            style,
            Color::BLACK,
        );
    });
    let filled = shapes.iter().find_map(|s| match s {
        egui::Shape::Rect(r) if r.fill == egui::Color32::RED => Some(r.rect.size()),
        _ => None,
    });
    let written = shapes.iter().find_map(|s| match s {
        egui::Shape::Text(t) => Some(t.galley.size()),
        _ => None,
    });
    assert_eq!(filled, written);
}

#[test]
fn a_program_can_draw_with_the_kit_over_what_it_borrows() {
    let heading = String::from("borrowed, not moved");
    let ctx = egui::Context::default();
    let mut sketch = nodui_kit_egui::Sketch::default();
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        sketch.paint(ui.painter(), |p| {
            let style = TextStyle::new(12.0).one_line();
            let size = p.measure(&heading, style, f32::INFINITY);
            p.clipped(Rect::new(0.0, 0.0, 20.0, 20.0), |p| {
                p.fill(
                    Rect::new(0.0, 0.0, size.width, size.height),
                    0.0,
                    Color::rgb(255, 0, 0),
                );
            });
            p.text(
                Rect::new(0.0, 40.0, 200.0, 60.0),
                heading.as_str(),
                style,
                Color::BLACK,
            );
        });
    });
    out.textures_delta.clear();
    let red = out
        .shapes
        .iter()
        .find(|c| matches!(&c.shape, egui::Shape::Rect(r) if r.fill == egui::Color32::RED))
        .expect("the fill was drawn");
    assert_eq!(red.clip_rect.max, egui::pos2(20.0, 20.0));
    assert!(
        red.shape.visual_bounding_rect().width() > 20.0,
        "measured, not nothing"
    );
    assert!(
        out.shapes
            .iter()
            .any(|c| matches!(&c.shape, egui::Shape::Text(t) if t.galley.text() == heading))
    );
}

#[test]
fn a_straight_line_is_snapped_to_the_pixels_as_egui_snaps_its_own() {
    let shapes = painted(|p| {
        let stroke = nodui_kit_core::scene::Stroke {
            width: 1.0,
            color: Color::rgb(255, 0, 0),
        };
        p.line([Point::new(2.3, 0.0), Point::new(2.3, 50.0)], stroke);
    });
    assert!(
        shapes
            .iter()
            .any(|s| matches!(s, egui::Shape::LineSegment { stroke, .. } if stroke.color == egui::Color32::RED)),
        "a segment, which the tessellator lines up with the pixels"
    );
}

#[test]
fn a_dot_is_drawn_round() {
    let shapes = painted(|p| p.circle(Point::new(5.0, 5.0), 0.5, Color::rgb(255, 0, 0)));
    assert!(shapes.iter().any(|s| matches!(
        s,
        egui::Shape::Circle(c) if c.radius == 0.5 && c.fill == egui::Color32::RED
    )));
}

#[test]
fn a_ring_and_a_border_are_drawn_as_egui_draws_them() {
    let red = nodui_kit_core::scene::Stroke {
        width: 1.0,
        color: Color::rgb(255, 0, 0),
    };
    let shapes = painted(move |p| {
        p.ring(Point::new(20.0, 20.0), 6.0, red);
        p.border(Rect::new(40.0, 10.0, 60.0, 30.0), 2.0, red);
    });
    assert!(shapes.iter().any(|s| matches!(
        s,
        egui::Shape::Circle(c) if c.radius == 6.0 && c.stroke.color == egui::Color32::RED
    )));
    assert!(shapes.iter().any(|s| matches!(
        s,
        egui::Shape::Rect(r) if r.stroke_kind == egui::StrokeKind::Inside && r.fill == egui::Color32::TRANSPARENT
    )));
}

#[test]
fn a_paragraph_is_laid_out_in_a_named_face_and_drawn_where_it_is_put() {
    use nodui_kit_core::scene::{Align, Direction, Paragraph};
    let shapes = painted(|p| {
        let laid = p.lay(&Paragraph {
            text: "abc",
            size: 14.0,
            face: "a face egui does not have",
            wrap_width: f32::INFINITY,
            align: Align::End,
            direction: Direction::RightToLeft,
        });
        let (top, bottom) = laid.lines();
        assert!(
            top >= -1.0 && bottom > top,
            "{top} {bottom} {:?}",
            laid.bounds()
        );
        // Aligned at its end, it lies to the left of its origin.
        assert!(laid.bounds().min.x < 0.0);
        p.laid(Point::new(50.0, 10.0), 0.5, laid, Color::rgb(255, 0, 0));
    });
    assert!(shapes.iter().any(|s| matches!(
        s,
        egui::Shape::Text(t) if t.pos == egui::pos2(50.0, 10.0)
            && t.angle == 0.5
            && t.fallback_color == egui::Color32::RED
            && t.galley.job.halign == egui::Align::RIGHT
    )));
}

#[test]
fn a_path_and_triangles_are_drawn_as_they_are_given() {
    use nodui_kit_core::scene::Stroke;
    let shapes = painted(|p| {
        let corners = [
            Point::new(0.5, 0.5),
            Point::new(10.0, 0.5),
            Point::new(5.0, 8.0),
        ];
        let stroke = Stroke {
            width: 1.0,
            color: Color::rgb(255, 0, 0),
        };
        p.path(&corners[..2], false, Color::TRANSPARENT, stroke);
        p.triangles(corners, [[0, 1, 2], [0, 1, 7]], Color::rgb(0, 0, 255));
    });
    // Two points stay a path: a straight line of its own would be moved onto whole pixels.
    assert!(shapes.iter().any(|s| matches!(
        s,
        egui::Shape::Path(path) if !path.closed && path.points[0] == egui::pos2(0.5, 0.5)
    )));
    // A corner that is not there takes its triangle with it.
    assert!(shapes.iter().any(|s| matches!(
        s,
        egui::Shape::Mesh(mesh) if mesh.indices == [0, 1, 2] && mesh.vertices.len() == 3
    )));
}

#[test]
fn spans_keep_their_own_colours_and_can_be_drawn_over_in_one() {
    use nodui_kit_core::scene::{Align, Direction, Span};
    let shapes = painted(|p| {
        let span = |text, color, underline| Span {
            text,
            size: 14.0,
            face: "",
            color,
            underline,
            strike: false,
        };
        let laid = p.lay_spans(
            &[
                span("red ", Color::rgb(255, 0, 0), false),
                span("blue", Color::rgb(0, 0, 255), true),
            ],
            f32::INFINITY,
            Align::Center,
            Direction::Auto,
        );
        p.recoloured(
            Point::new(5.0, 6.0),
            std::rc::Rc::clone(&laid),
            Color::rgb(0, 255, 0),
        );
        p.laid(Point::new(5.0, 30.0), 0.0, laid, Color::BLACK);
    });
    let texts: Vec<_> = shapes
        .iter()
        .filter_map(|s| match s {
            egui::Shape::Text(t) => Some(t),
            _ => None,
        })
        .collect();
    assert_eq!(texts.len(), 2);
    assert_eq!(texts[0].override_text_color, Some(egui::Color32::GREEN));
    assert_eq!(texts[1].override_text_color, None);
    let sections = &texts[1].galley.job.sections;
    assert_eq!(sections[0].format.color, egui::Color32::RED);
    assert_eq!(sections[1].format.underline.width, 1.0);
    assert_eq!(texts[1].galley.job.halign, egui::Align::Center);
}

#[test]
fn part_of_a_picture_of_the_hosts_is_stretched_over_a_rectangle() {
    let texture = egui::TextureId::User(7);
    let shapes = painted(move |p| {
        p.picture(
            Rect::new(0.0, 0.0, 40.0, 10.0),
            nodui_kit_egui::picture_of(texture),
            Rect::new(0.25, 0.0, 0.75, 1.0),
        );
    });
    // Exactly what egui's own `Painter::image` draws: a mesh, not a rectangle with a soft edge.
    let mesh = shapes.iter().find_map(|s| match s {
        egui::Shape::Mesh(mesh) if mesh.texture_id == texture => Some(mesh),
        _ => None,
    });
    let egui::Shape::Mesh(want) = egui::Shape::image(
        texture,
        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(40.0, 10.0)),
        egui::Rect::from_min_max(egui::pos2(0.25, 0.0), egui::pos2(0.75, 1.0)),
        egui::Color32::WHITE,
    ) else {
        panic!("egui draws a picture as a mesh")
    };
    assert_eq!(mesh.expect("a picture"), &want);
}

#[test]
fn a_shadow_is_the_one_egui_casts() {
    let shapes = painted(|p| {
        p.shadow(
            Rect::new(10.0, 10.0, 50.0, 40.0),
            6.0,
            Point::new(0.0, 4.0),
            16.0,
            0.0,
            Color::rgba(0, 0, 0, 60),
        );
    });
    let want = egui::epaint::Shadow {
        offset: [0, 4],
        blur: 16,
        spread: 0,
        color: egui::Color32::from_rgba_unmultiplied(0, 0, 0, 60),
    }
    .as_shape(
        egui::Rect::from_min_max(egui::pos2(10.0, 10.0), egui::pos2(50.0, 40.0)),
        6,
    );
    assert!(
        shapes.contains(&egui::Shape::Rect(want.clone())),
        "{want:?} not in {shapes:?}"
    );
}

#[test]
fn a_host_shown_under_a_given_id_keeps_the_keyboard_when_the_layout_around_it_changes() {
    let ctx = Context::default();
    let value = Signal::new(String::new());
    let field = TextField::new(value.clone()).autofocus().label("Name");
    let mut host = Host::new(
        field.view_with(|_| sized(Some(100.0), Some(20.0), nodui_kit_core::view::empty())),
    );
    let id = egui::Id::unique("the box");
    let mut pass = |nested: bool, events: Vec<Event>| {
        let input = RawInput {
            events,
            ..RawInput::default()
        };
        let mut shown = egui::Id::NULL;
        let mut output = ctx.run_ui(input, |ui| {
            if nested {
                ui.label("something above");
                ui.horizontal(|ui| shown = host.show_as(ui, id, vec2(100.0, 20.0)).id);
            } else {
                shown = host.show_as(ui, id, vec2(100.0, 20.0)).id;
            }
        });
        output.textures_delta.clear();
        shown
    };
    assert_eq!(pass(false, Vec::new()), id);
    pass(false, Vec::new());
    pass(false, vec![Event::Text("a".into())]);
    assert_eq!(pass(true, vec![Event::Text("b".into())]), id);
    assert_eq!(value.get(), "ab");
}

#[test]
fn a_host_says_how_tall_its_interface_wants_to_be() {
    let mut host = Host::new(column([
        sized(None, Some(30.0), text("one")),
        styled_text(
            "a sentence long enough to need several lines at this width",
            TextStyle::new(14.0),
            Color::BLACK,
        ),
    ]));
    let ctx = Context::default();
    let mut heights = (0.0, 0.0);
    let mut output = ctx.run_ui(RawInput::default(), |ui| {
        heights = (
            host.natural_height(ui, 600.0),
            host.natural_height(ui, 60.0),
        );
        host.show(ui, vec2(60.0, heights.1));
    });
    output.textures_delta.clear();
    assert!(heights.0 > 30.0 && heights.0 < heights.1, "{heights:?}");
}

/// A window in the background gets what a program sends it, and has no keyboard in between.
#[test]
fn a_field_keeps_its_place_while_the_window_is_in_the_background() {
    let (mut app, value) = writing("one two");
    app.key(Key::ArrowLeft, Modifiers::NONE);
    let away = || RawInput {
        focused: false,
        ..RawInput::default()
    };
    app.pass_with(away());
    app.pass_with(away());
    app.key(Key::Backspace, Modifiers::NONE);
    assert_eq!(value.get(), "one to");
}
