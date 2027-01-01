//! The fields a text is written in, of one line or of many.
//!
//! What is selected in one is also kept where egui keeps it for its own, which is how the rest of the app
//! chooses a whole value, runs Select All from the menu and knows that somebody is writing.

use super::mark::Pressed as _;
use super::{Shelf, color, family};
use core::cell::{Cell, RefCell};
use egui::text::{CCursor, CCursorRange};
use egui::text_edit::TextEditState;
use egui::{
    Color32, FontSelection, Id, Margin, Response, TextBuffer, TextStyle, Ui, Vec2, Widget, vec2,
};
use nodui_kit_core::field::{FieldColors, TextField};
use nodui_kit_core::geometry::Point;
use nodui_kit_core::reactive::Signal;
use nodui_kit_core::scene::{Color, Family, Stroke, TextStyle as Face};
use nodui_kit_core::text::Selection;
use nodui_kit_core::view::{self, FrameStyle, View};
use nodui_kit_egui::Host;
use std::rc::Rc;

/// The least a field is wide, however little room there is.
const NARROW: f32 = 24.0;

/// A field over a text.
pub struct Field<'a> {
    text: &'a mut dyn TextBuffer,
    /// How many lines it has room for; without it, there is only one.
    rows: Option<usize>,
    id: Option<Id>,
    salt: Option<Id>,
    width: Option<f32>,
    least: Vec2,
    font: FontSelection,
    ink: Option<Color32>,
    hint: String,
    limit: usize,
    margin: Option<Margin>,
    bare: bool,
    fixed: bool,
    tab: bool,
}

impl<'a> Field<'a> {
    pub fn line(text: &'a mut dyn TextBuffer) -> Self {
        Self {
            text,
            rows: None,
            id: None,
            salt: None,
            width: None,
            least: Vec2::ZERO,
            font: TextStyle::Body.into(),
            ink: None,
            hint: String::new(),
            limit: usize::MAX,
            margin: None,
            bare: false,
            fixed: false,
            tab: false,
        }
    }

    /// Its text can be chosen and copied, and not changed.
    pub fn read_only(mut self, fixed: bool) -> Self {
        self.fixed = fixed;
        self
    }

    /// Tab does not take the keyboard to what comes next: the app does something else with it.
    pub fn keeps_tab(mut self) -> Self {
        self.tab = true;
        self
    }

    /// Lines without limit, in a field that grows with them from `rows`.
    pub fn lines(text: &'a mut dyn TextBuffer, rows: usize) -> Self {
        Self {
            rows: Some(rows),
            ..Self::line(text)
        }
    }

    pub fn id(mut self, id: Id) -> Self {
        self.id = Some(id);
        self
    }

    /// An id of its own in the place it is in.
    pub fn id_salt(mut self, salt: impl core::hash::Hash + core::fmt::Debug) -> Self {
        self.salt = Some(Id::unique(salt));
        self
    }

    /// With its margins. It is never wider than its place.
    pub fn desired_width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    pub fn min_size(mut self, least: Vec2) -> Self {
        self.least = least;
        self
    }

    pub fn font(mut self, font: impl Into<FontSelection>) -> Self {
        self.font = font.into();
        self
    }

    pub fn text_color(mut self, ink: Color32) -> Self {
        self.ink = Some(ink);
        self
    }

    /// What it says while it is empty.
    pub fn hint_text(mut self, hint: impl Into<String>) -> Self {
        self.hint = hint.into();
        self
    }

    pub fn char_limit(mut self, limit: usize) -> Self {
        self.limit = limit;
        self
    }

    pub fn margin(mut self, margin: impl Into<Margin>) -> Self {
        self.margin = Some(margin.into());
        self
    }

    /// Without a ground of its own or room around the text.
    pub fn bare(mut self) -> Self {
        self.bare = true;
        self
    }
}

/// What a field is built from; another one makes another component.
#[derive(Clone, Copy, PartialEq)]
struct Setup {
    size: f32,
    family: Family,
    rows: Option<usize>,
    limit: usize,
    fixed: bool,
    pad: Point,
}

/// The edges are those at rest, with the pointer on it and with the keyboard.
#[derive(Clone, PartialEq)]
struct Look {
    colors: FieldColors,
    hint: Rc<str>,
    fill: Color,
    edge: [Stroke; 3],
    radius: f32,
}

struct Kept {
    setup: Setup,
    host: Host,
    look: Signal<Look>,
    text: Signal<String>,
    selection: Signal<Selection>,
    writer: Writer,
    sent: Rc<Cell<bool>>,
}

impl Kept {
    fn new(setup: Setup, look: Look, text: &str) -> Self {
        let (look, text) = (Signal::new(look), Signal::new(text.to_owned()));
        let selection = Signal::new(Selection::at(text.with(String::len)));
        let sent = Rc::new(Cell::new(false));
        let host = Host::new(build(setup, &look, &text, &selection, &sent));
        Self {
            setup,
            host,
            look,
            text,
            selection,
            writer: Writer::default(),
            sent,
        }
    }
}

/// Keeps what is selected in a text also where egui keeps it for its own.
#[derive(Default)]
pub(super) struct Writer {
    /// What egui was last told, in characters.
    told: Option<(usize, usize)>,
}

impl Writer {
    /// Takes the selection that something else in the app gave the field.
    pub fn take(
        &self,
        ctx: &egui::Context,
        id: Id,
        text: &Signal<String>,
        selection: &Signal<Selection>,
    ) {
        let asked = TextEditState::load(ctx, id).and_then(|s| s.cursor.char_range());
        let asked = asked.map(|r| (r.secondary.index.0, r.primary.index.0));
        if asked != self.told
            && let Some((anchor, head)) = asked
        {
            let byte =
                |at: usize| text.with(|t| t.char_indices().nth(at).map_or(t.len(), |(i, _)| i));
            selection.set(Selection::new(byte(anchor), byte(head)));
        }
    }

    pub fn tell(
        &mut self,
        ctx: &egui::Context,
        id: Id,
        text: &Signal<String>,
        selection: &Signal<Selection>,
    ) {
        let (anchor, head) = selection.with(|s| (s.anchor.index, s.head.index));
        let count =
            |to: usize| text.with(|t| t.char_indices().take_while(|(i, _)| *i < to).count());
        let now = (count(anchor), count(head));
        let mut state = TextEditState::load(ctx, id).unwrap_or_default();
        state.cursor.set_char_range(Some(CCursorRange {
            secondary: CCursor::new(now.0),
            ..CCursorRange::one(CCursor::new(now.1))
        }));
        state.store(ctx, id);
        self.told = Some(now);
    }

    /// Nobody writes there any more.
    pub fn forget(ctx: &egui::Context, id: Id) {
        ctx.data_mut(|d| d.remove::<TextEditState>(id));
    }
}

fn build(
    setup: Setup,
    look: &Signal<Look>,
    text: &Signal<String>,
    selection: &Signal<Selection>,
    sent: &Rc<Cell<bool>>,
) -> View {
    let (colors, hint, ground, sent) = (look.clone(), look.clone(), look.clone(), Rc::clone(sent));
    let mut field = TextField::new(text.clone())
        .selection(selection.clone())
        .style(Face::new(setup.size).family(setup.family))
        .colors(move || colors.with(|l| l.colors))
        .hint(move || hint.with(|l| Rc::clone(&l.hint)))
        .padding(setup.pad)
        .limit(setup.limit)
        .read_only(setup.fixed)
        .caret_width(1.5)
        .on_submit(move || sent.set(true));
    if let Some(rows) = setup.rows {
        field = field.many_lines(rows);
    }
    field.view_with(move |state| {
        let style = move || {
            ground.with(|l| FrameStyle {
                fill: l.fill,
                stroke: state.of(l.edge),
                radius: l.radius,
            })
        };
        view::frame(Point::ZERO, style, view::empty())
    })
}

thread_local! {
    static FIELDS: RefCell<Shelf<Kept>> = RefCell::default();
}

impl Field<'_> {
    fn look(&self, ui: &Ui) -> Look {
        let style = ui.visuals();
        let rest = &style.widgets.inactive;
        let edge = |s: egui::Stroke| {
            if self.bare {
                Stroke::default()
            } else {
                Stroke {
                    width: s.width,
                    color: color(s.color),
                }
            }
        };
        Look {
            colors: FieldColors {
                text: color(
                    self.ink
                        .or(style.override_text_color)
                        .unwrap_or_else(|| rest.text_color()),
                ),
                hint: color(style.weak_text_color()),
                selection: color(style.selection.bg_fill),
                selected_text: Some(color(style.selection.stroke.color)),
                caret: color(style.text_cursor.stroke.color),
            },
            hint: Rc::from(self.hint.as_str()),
            fill: color(if self.bare {
                Color32::TRANSPARENT
            } else {
                style.text_edit_bg_color()
            }),
            edge: [
                rest.bg_stroke,
                style.widgets.hovered.bg_stroke,
                style.selection.stroke,
            ]
            .map(edge),
            radius: f32::from(rest.corner_radius.nw),
        }
    }
}

/// The field of `id`, made if it is not there yet, with what it says now.
fn kept<'k>(
    all: &'k mut Shelf<Kept>,
    ctx: &egui::Context,
    id: Id,
    setup: Setup,
    look: &Look,
    text: &str,
) -> &'k mut Kept {
    let kept = all.get(
        ctx,
        id,
        |k| k.setup == setup,
        || Kept::new(setup, look.clone(), text),
    );
    kept.look.set(look.clone());
    if kept.text.with(|t| t != text) {
        kept.text.set(text.to_owned());
    }
    kept
}

impl Widget for Field<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let id = self
            .id
            .or_else(|| self.salt.map(|salt| ui.make_persistent_id(salt)))
            .unwrap_or_else(|| ui.next_auto_id());
        let look = self.look(ui);
        let font = self.font.resolve(ui.style());
        let row = ui.fonts_mut(|f| f.row_height(&font));
        let margin = if self.bare {
            Margin::ZERO
        } else {
            self.margin
                .unwrap_or_else(|| ui.spacing().button_padding.into())
        };
        let width = self
            .width
            .unwrap_or_else(|| ui.spacing().text_edit_width)
            .max(self.least.x);
        let width = width
            .min(ui.available_width().max(NARROW))
            .max(self.least.x);
        // one in something the panel draws is no higher than that
        // one drawn inside something has the height of its place, not that of a button
        let least = self.least.y.max(if self.bare && self.rows.is_none() {
            0.0
        } else {
            ui.spacing().interact_size.y
        });
        let (sides, above) = (f32::from(margin.left), f32::from(margin.top));
        let setup = |above: f32| Setup {
            size: font.size,
            family: family(&font.family),
            rows: self.rows,
            limit: self.limit,
            fixed: self.fixed,
            pad: Point::new(sides, above),
        };
        // in a place with no room left it has next to none, and not less
        let width = width.max(2.0 * sides + 1.0);
        FIELDS.with_borrow_mut(|all| {
            let ctx = ui.ctx().clone();
            let (rect, setup) = if self.rows.is_some() {
                let height = kept(all, &ctx, id, setup(above), &look, self.text.as_str())
                    .host
                    .natural_height(ui, width);
                (
                    ui.allocate_space(vec2(width, height.max(least))).1,
                    setup(above),
                )
            } else {
                // in the middle of its height, which may be that of its place
                let (_, rect) = ui.allocate_space(vec2(width, (row + 2.0 * above).max(least)));
                (rect, setup(((rect.height() - row) / 2.0).max(0.0)))
            };
            let kept = kept(all, &ctx, id, setup, &look, self.text.as_str());
            kept.sent.set(false);
            kept.host.keep_tab(self.tab);
            kept.host.keep_arrows(true);
            kept.writer.take(ui.ctx(), id, &kept.text, &kept.selection);
            let before = kept.selection.get();
            let mut place = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(rect)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            let mut response = kept.host.show_as(&mut place, id, rect.size());
            if kept.text.with(|t| t != self.text.as_str()) {
                kept.text.with(|t| self.text.replace_with(t));
                // what the text does not take is not written
                if kept.text.with(|t| t != self.text.as_str()) {
                    kept.text.set(self.text.as_str().to_owned());
                }
                response.mark_changed();
                ui.ctx().request_repaint();
            }
            if kept.sent.get() {
                ui.memory_mut(|m| m.surrender_focus(id));
            }
            if (response.changed() || kept.selection.get() != before)
                && let Some(input) = kept.host.core().text_input()
            {
                let (from, to) = (input.caret.min, input.caret.max);
                let caret =
                    egui::Rect::from_min_max(egui::pos2(from.x, from.y), egui::pos2(to.x, to.y));
                ui.scroll_to_rect(
                    caret
                        .translate(rect.min.to_vec2())
                        .expand2(vec2(0.0, above)),
                    None,
                );
            }
            kept.writer.tell(ui.ctx(), id, &kept.text, &kept.selection);
            // its name is what it is called around it, not what it suggests
            if !self.hint.is_empty() && ui.ctx().has_accesskit_node(id) {
                ui.ctx().accesskit_node_builder(id, |node| {
                    node.clear_label();
                    node.set_placeholder(self.hint);
                });
            }
            response
        })
    }
}

#[cfg(test)]
mod tests {
    use super::Field;
    use egui::{Id, Key, TextBuffer};
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT as _, Queryable as _};

    type Written = (String, usize);

    fn harness(start: &str) -> Harness<'static, Written> {
        Harness::builder().with_step_dt(1.0 / 60.0).build_ui_state(
            |ui, (text, sent): &mut Written| {
                let r = ui.add(
                    Field::line(text)
                        .id(Id::unique("name"))
                        .hint_text("Untitled"),
                );
                let r = crate::named(r, "Name");
                *sent += usize::from(r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)));
            },
            (start.to_owned(), 0),
        )
    }

    #[test]
    fn what_is_written_reaches_the_text_and_enter_ends_it() {
        let mut h = harness("");
        let node = h.get_by_label("Name");
        assert_eq!(
            node.accesskit_node().placeholder(),
            Some("Untitled"),
            "the hint is not its name"
        );
        node.click();
        h.run();
        assert!(
            h.ctx.text_edit_focused(),
            "the app knows that somebody writes"
        );
        h.event(egui::Event::Text("Take 1".into()));
        h.key_press(Key::Enter);
        h.run();
        assert_eq!(*h.state(), ("Take 1".to_owned(), 1));
        assert!(!h.ctx.text_edit_focused());
    }

    #[test]
    fn what_is_typed_right_after_the_app_gives_it_the_keyboard_is_written() {
        let mut h = harness("Take 1");
        let id = Id::unique("name");
        let all =
            egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(6));
        let mut state = egui::text_edit::TextEditState::default();
        state.cursor.set_char_range(Some(all));
        state.store(&h.ctx, id);
        h.ctx.memory_mut(|m| m.request_focus(id));
        h.event(egui::Event::Text("B".into()));
        h.step();
        assert_eq!(h.state().0, "B");
        assert!(h.output().platform_output.ime.is_some());
    }

    #[test]
    fn the_arrows_that_mean_nothing_in_a_line_leave_the_keyboard_in_it() {
        let mut h = Harness::new_ui_state(
            |ui, text: &mut String| {
                let _above = ui.button("Above");
                crate::named(ui.add(Field::line(text).id(Id::unique("name"))), "Name");
                let _below = ui.button("Below");
            },
            "Take".to_owned(),
        );
        h.get_by_label("Name").click();
        h.run();
        for key in [Key::ArrowUp, Key::ArrowDown] {
            h.key_press(key);
            h.run();
            assert!(h.get_by_label("Name").is_focused(), "{key:?}");
        }
    }

    /// The pass in which a dialog opens only measures it, and nothing in it can be used in that one.
    #[test]
    fn it_keeps_the_keyboard_it_got_as_its_dialog_opened() {
        let ctx = egui::Context::default();
        let mut text = String::new();
        let compose = |text: &str| egui::ImeEvent::Preedit {
            text: text.into(),
            active_range_chars: None,
        };
        let mut pass = |ime: Option<egui::ImeEvent>| {
            let opens = ime.is_none();
            let events = ime.map(egui::Event::Ime);
            let input = egui::RawInput {
                events: events.into_iter().collect(),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                egui::Modal::new(Id::unique("dialog")).show(ui.ctx(), |ui| {
                    let r = ui.add(Field::line(&mut text));
                    if opens {
                        r.request_focus();
                    }
                });
            });
            out.textures_delta.clear();
            out.platform_output.ime.is_some()
        };
        pass(None);
        assert!(pass(Some(compose("n"))));
        assert!(pass(Some(compose("ni"))));
        assert!(pass(Some(egui::ImeEvent::Commit("你".into()))));
        assert_eq!(text, "你");
    }

    #[test]
    fn with_no_room_it_has_next_to_none() {
        let mut h = Harness::new_ui_state(
            |ui, text: &mut String| {
                let r = ui.add(
                    Field::line(text)
                        .id(Id::unique("narrow"))
                        .desired_width(-24.0),
                );
                assert!(crate::named(r, "Name").rect.width() < 24.0);
            },
            String::new(),
        );
        h.run();
    }

    #[test]
    fn a_selection_that_the_app_makes_is_what_the_next_key_replaces() {
        let mut h = harness("Take 1");
        h.get_by_label("Name").click();
        h.run();
        let id = Id::unique("name");
        let mut state = egui::text_edit::TextEditState::load(&h.ctx, id).unwrap();
        let all =
            egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(6));
        state.cursor.set_char_range(Some(all));
        state.store(&h.ctx, id);
        h.event(egui::Event::Text("B".into()));
        h.run();
        assert_eq!(h.state().0, "B");
    }

    #[test]
    fn tab_stays_in_one_that_keeps_it_and_a_fixed_one_does_not_change() {
        let shown = |keeps: bool, fixed: bool| {
            let mut h = Harness::new_ui_state(
                move |ui, text: &mut (String, String)| {
                    let field = Field::line(&mut text.0)
                        .id_salt((keeps, fixed))
                        .read_only(fixed);
                    let field = if keeps { field.keeps_tab() } else { field };
                    crate::named(ui.add(field), "First");
                    crate::named(ui.add(Field::line(&mut text.1)), "Second");
                },
                ("a".to_owned(), String::new()),
            );
            h.get_by_label("First").click();
            h.run();
            h.event(egui::Event::Text("b".into()));
            h.key_press(Key::Tab);
            h.run();
            let at = h.get_by_label("Second").accesskit_node().is_focused();
            (h.state().0.clone(), at)
        };
        assert_eq!(shown(false, false), ("ab".to_owned(), true));
        assert_eq!(shown(true, false), ("ab".to_owned(), false));
        assert_eq!(shown(false, true), ("a".to_owned(), true));
    }

    /// Takes digits and nothing else.
    struct Digits(String);

    impl TextBuffer for Digits {
        fn is_mutable(&self) -> bool {
            true
        }
        fn as_str(&self) -> &str {
            &self.0
        }
        fn insert_text(&mut self, text: &str, at: egui::text::CharIndex) -> usize {
            let digits: String = text.chars().filter(char::is_ascii_digit).collect();
            self.0.insert_text(&digits, at)
        }
        fn delete_char_range(&mut self, range: core::ops::Range<egui::text::CharIndex>) {
            self.0.delete_char_range(range);
        }
        fn type_id(&self) -> core::any::TypeId {
            core::any::TypeId::of::<Self>()
        }
    }

    #[test]
    fn it_shows_only_what_the_text_takes() {
        let mut h = Harness::new_ui_state(
            |ui, text: &mut Digits| {
                let r = ui.add(Field::line(text));
                crate::named(r, "Time");
            },
            Digits(String::new()),
        );
        h.get_by_label("Time").click();
        h.run();
        h.event(egui::Event::Text("1a2".into()));
        h.run();
        assert_eq!(h.state().0, "12");
        assert_eq!(
            h.get_by_label("Time").accesskit_node().value().as_deref(),
            Some("12")
        );
    }
}
