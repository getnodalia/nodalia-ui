//! A number that is dragged, stepped with the arrows or written after a click, where a sum is also
//! understood ([`crate::sum`]): `100*2`, or `*2` to double what there was.

use super::field::Writer;
use super::look::Edge;
use super::mark::Pressed as _;
use super::{Shelf, color, family, hot};
use core::cell::RefCell;
use core::ops::RangeInclusive;
use egui::response::Flags;
use egui::{Color32, FontId, Id, Response, Ui, Vec2, Widget, vec2};
use nodui_kit_core::field::FieldColors;
use nodui_kit_core::geometry::Point;
use nodui_kit_core::reactive::Signal;
use nodui_kit_core::scene::{Color, Family, Stroke, TextStyle as Face};
use nodui_kit_core::view::{self, Align, FrameStyle, PressState, Writing};
use nodui_kit_egui::Host;
use std::rc::Rc;

type Format = Rc<dyn Fn(f64) -> String>;
type Parse = Rc<dyn Fn(&str, f64) -> Option<f64>>;

/// A field over a number.
pub struct Number<'a> {
    /// Sets the number, if it is given another, and says which it is.
    value: Box<dyn FnMut(Option<f64>) -> f64 + 'a>,
    speed: f64,
    pub(super) range: (f64, f64),
    /// The least and the most that are shown; without them it shows what its speed changes.
    decimals: (usize, Option<usize>),
    around: (String, String),
    format: Option<Format>,
    parse: Parse,
    id: Option<Id>,
    hot: Option<Hot>,
    /// It counts what is written at the end, and not as it is typed.
    at_the_end: bool,
    /// What is out of its range stays there until somebody changes it.
    lenient: bool,
}

/// A figure in the text of a panel: it counts what is written at the end, and not as it is typed.
#[derive(Clone)]
pub struct Hot {
    pub font: FontId,
    pub ink: Color32,
    /// Its colour under the pointer, with a line under it.
    pub lit: Option<Color32>,
    /// How large it is; without it, as its text.
    pub size: Option<Vec2>,
}

/// What came of a number in a pass.
pub struct Told {
    pub response: Response,
    /// What was written in it, if it is done and means nothing.
    pub refused: Option<String>,
}

impl<'a> Number<'a> {
    pub fn new<N: egui::emath::Numeric>(value: &'a mut N) -> Self {
        let set = move |to: Option<f64>| {
            if let Some(to) = to {
                *value = N::from_f64(to);
            }
            value.to_f64()
        };
        Self {
            value: Box::new(set),
            speed: 1.0,
            range: (N::MIN.to_f64(), N::MAX.to_f64()),
            decimals: (0, N::INTEGRAL.then_some(0)),
            around: Default::default(),
            format: None,
            parse: Rc::new(crate::sum::read),
            id: None,
            hot: None,
            at_the_end: false,
            lenient: false,
        }
    }

    pub fn id(mut self, id: Id) -> Self {
        self.id = Some(id);
        self
    }

    pub fn hot(mut self, hot: Hot) -> Self {
        self.hot = Some(hot);
        self.at_the_end = true;
        self.lenient = true;
        self
    }

    /// What is written counts when it is done, and not as it is typed.
    pub fn at_the_end(mut self) -> Self {
        self.at_the_end = true;
        self
    }

    /// It shows what is out of its range as it is; only what somebody sets goes inside it.
    pub fn lenient(mut self) -> Self {
        self.lenient = true;
        self
    }

    /// What `text` means, where there was `was`.
    pub(super) fn means(&self, text: &str, was: f64) -> Option<f64> {
        (self.parse)(text, was).filter(|v| v.is_finite())
    }

    /// What a point of a drag or an arrow adds.
    pub fn speed(mut self, speed: impl Into<f64>) -> Self {
        self.speed = speed.into();
        self
    }

    pub fn range<N: egui::emath::Numeric>(mut self, range: RangeInclusive<N>) -> Self {
        self.range = (range.start().to_f64(), range.end().to_f64());
        self
    }

    pub fn max_decimals(mut self, decimals: usize) -> Self {
        self.decimals.1 = Some(decimals);
        self
    }

    pub fn fixed_decimals(mut self, decimals: usize) -> Self {
        self.decimals = (decimals, Some(decimals));
        self
    }

    /// What goes before it, which is also its name.
    pub fn prefix(mut self, prefix: impl Into<String>) -> Self {
        self.around.0 = prefix.into();
        self
    }

    pub fn suffix(mut self, suffix: impl Into<String>) -> Self {
        self.around.1 = suffix.into();
        self
    }

    /// What a text means, given the number there was before it was written.
    pub fn parse(mut self, parse: impl Fn(&str, f64) -> Option<f64> + 'static) -> Self {
        self.parse = Rc::new(parse);
        self
    }

    /// How it is shown; what a text means stays as it was.
    pub fn shows(mut self, format: impl Fn(f64) -> String + 'static) -> Self {
        self.format = Some(Rc::new(format));
        self
    }

    /// How it is shown and what a text means, given the number there was before it was written.
    pub fn reads(
        mut self,
        format: impl Fn(f64) -> String + 'static,
        parse: impl Fn(&str, f64) -> Option<f64> + 'static,
    ) -> Self {
        self.format = Some(Rc::new(format));
        self.parse = Rc::new(parse);
        self
    }
}

/// What it is built from; another one makes another component.
#[derive(Clone, PartialEq)]
struct Setup {
    size: f32,
    family: Family,
    speed: f64,
    range: (f64, f64),
    decimals: (usize, usize),
    around: (String, String),
    separator: char,
    colors: FieldColors,
    hot: bool,
    at_the_end: bool,
    lit: Option<Color>,
    /// The line under it, when it is lit.
    line: Option<Color>,
    /// It starts at the left of a place larger than it.
    placed: bool,
}

/// The ground at rest, with the pointer on it and pressed.
#[derive(Clone, PartialEq)]
struct Look {
    fill: [Color; 3],
    edge: Edge,
    /// Those it has with the keyboard.
    written: (Color, Stroke),
    radius: f32,
}

struct Kept {
    setup: Setup,
    host: Host,
    look: Signal<Look>,
    value: Signal<f64>,
    writing: Writing,
    writer: Writer,
    /// The last change of a drag came with its end, which is still to be told.
    ending: bool,
    /// What it says, which can change with what is around it and the number be the same.
    said: Signal<String>,
    /// They change with what is around it.
    reads: Rc<RefCell<(Option<Format>, Parse)>>,
}

impl Kept {
    fn new(setup: Setup, look: Look, value: f64, reads: (Option<Format>, Parse)) -> Self {
        let (look, value, writing, said) = (
            Signal::new(look),
            Signal::new(value),
            Writing::default(),
            Signal::new(String::new()),
        );
        let formats = reads.0.is_some();
        let reads = Rc::new(RefCell::new(reads));
        let (parse, separator) = (Rc::clone(&reads), setup.separator);
        let mut field = view::number_field(value.clone())
            .speed(setup.speed)
            .range(setup.range.0, setup.range.1)
            .max_decimals(setup.decimals.1)
            .min_decimals(setup.decimals.0)
            .around(&setup.around.0, &setup.around.1)
            .decimal_separator(separator)
            .style(Face::new(setup.size).family(setup.family))
            .colors(setup.colors)
            .writing(writing.clone())
            .parse(move |text, was| {
                let text = if separator == '.' {
                    text.to_owned()
                } else {
                    text.replace(separator, ".")
                };
                let parse = Rc::clone(&parse.borrow().1);
                parse(&text, was)
            });
        if setup.at_the_end {
            field = field.at_the_end();
        }
        if setup.hot {
            let align = if setup.placed {
                Align::Start
            } else {
                Align::Center
            };
            field = field
                .sideways()
                .paces(hot::PACES.0, hot::PACES.1)
                .align(align)
                .padding(if setup.placed {
                    2.0 * hot::PADDING
                } else {
                    hot::PADDING
                });
        }
        if let Some(lit) = setup.lit {
            field = field.lit(lit);
        }
        if formats {
            let (format, said) = (Rc::clone(&reads), said.clone());
            field = field.format(move |v| {
                said.with(|_| ());
                let format = format.borrow().0.clone();
                format.map_or_else(|| v.to_string(), |f| f(v))
            });
        }
        let ground = look.clone();
        let line = setup.line;
        let field = field.view_with(move |state: PressState| {
            let over = line.map_or_else(view::empty, |color| {
                hot::Underline {
                    state: state.clone(),
                    color,
                }
                .view()
            });
            let style = move || {
                let lit = state.focused.get();
                ground.with(|l| {
                    let (fill, stroke) = if lit {
                        l.written
                    } else {
                        (state.of(l.fill), l.edge.of(&state))
                    };
                    FrameStyle {
                        fill,
                        stroke,
                        radius: l.radius,
                    }
                })
            };
            view::frame(Point::ZERO, style, over)
        });
        Self {
            setup,
            host: Host::new(view::leave_keyboard(field)),
            look,
            value,
            writing,
            writer: Writer::default(),
            ending: false,
            said,
            reads,
        }
    }

    /// Its changes come between the start and the end of the drag of `response`, as whoever holds
    /// something for as long as a drag lasts expects.
    fn follow_drag(&mut self, response: &mut Response, was: f64) {
        let flags = &mut response.flags;
        if core::mem::take(&mut self.ending) {
            flags.insert(Flags::DRAG_STOPPED);
        } else if self.value.get() != was && flags.contains(Flags::DRAG_STOPPED) {
            flags.remove(Flags::DRAG_STOPPED);
            flags.insert(Flags::DRAGGED);
            self.ending = true;
            response.ctx.request_repaint();
        } else if flags.contains(Flags::IS_POINTER_BUTTON_DOWN_ON)
            && !flags.contains(Flags::DRAGGED)
        {
            // not a drag yet for egui; it comes with its first change
            self.value.set(was);
        }
    }

    /// What it says now.
    fn text(&self, value: f64) -> String {
        if self.writing.on.get() {
            return self.writing.text.get();
        }
        let (before, after) = &self.setup.around;
        let text = match &self.reads.borrow().0 {
            Some(format) => format(value),
            None => egui::emath::format_with_decimals_in_range(
                value,
                self.setup.decimals.0..=self.setup.decimals.1,
            ),
        };
        format!("{before}{text}{after}")
    }
}

thread_local! {
    static NUMBERS: RefCell<Shelf<Kept>> = RefCell::default();
}

impl Number<'_> {
    fn setup(&self, ui: &Ui, font: &FontId) -> Setup {
        let style = ui.visuals();
        // a drag moves by whole points
        let changes = (1.0 / self.speed.abs().max(1e-9))
            .log10()
            .ceil()
            .clamp(0.0, 12.0) as usize;
        let most = self.decimals.1.unwrap_or(changes + 2).max(self.decimals.0);
        let text = self.hot.as_ref().map_or_else(
            || {
                style
                    .override_text_color
                    .unwrap_or_else(|| style.widgets.inactive.text_color())
            },
            |h| h.ink,
        );
        Setup {
            size: font.size,
            family: family(&font.family),
            speed: self.speed,
            range: self.range,
            decimals: (changes.clamp(self.decimals.0, most), most),
            around: self.around.clone(),
            separator: ui.ctx().options(|o| o.decimal_separator),
            colors: FieldColors {
                text: color(text),
                hint: color(style.weak_text_color()),
                selection: color(style.selection.bg_fill),
                selected_text: Some(color(style.selection.stroke.color)),
                caret: color(style.text_cursor.stroke.color),
            },
            hot: self.hot.is_some(),
            at_the_end: self.at_the_end,
            lit: self.hot.as_ref().and_then(|h| h.lit).map(color),
            line: self
                .hot
                .as_ref()
                .and_then(|h| h.lit)
                .map(|c| color(c.gamma_multiply(0.6))),
            placed: self.hot.as_ref().is_some_and(|h| h.size.is_some()),
        }
    }
}

impl Number<'_> {
    fn look(&self, ui: &Ui) -> Look {
        let style = ui.visuals();
        let edge = style.selection.stroke;
        let rest = [
            &style.widgets.inactive,
            &style.widgets.hovered,
            &style.widgets.active,
        ];
        Look {
            fill: rest.map(|s| {
                color(if self.hot.is_some() {
                    Color32::TRANSPARENT
                } else {
                    s.weak_bg_fill
                })
            }),
            edge: Edge::new(style, self.hot.is_none()),
            written: (
                color(style.text_edit_bg_color()),
                Stroke {
                    width: edge.width,
                    color: color(edge.color),
                },
            ),
            radius: f32::from(style.widgets.inactive.corner_radius.nw),
        }
    }

    /// How large it is around `text`.
    fn size(&self, ui: &Ui, text: Vec2, writes: bool) -> Vec2 {
        match &self.hot {
            Some(Hot {
                size: Some(size), ..
            }) => *size,
            // as high written as not, or the rows under it would move
            Some(_) => {
                vec2(if writes { text.x + 12.0 } else { text.x }, text.y)
                    + Vec2::splat(2.0 * hot::PADDING)
            }
            None => {
                (text.ceil() + 2.0 * ui.spacing().button_padding).max(ui.spacing().interact_size)
            }
        }
    }

    pub fn show(mut self, ui: &mut Ui) -> Told {
        let id = self.id.unwrap_or_else(|| ui.next_auto_id());
        let font = self.hot.as_ref().map_or_else(
            || ui.style().drag_value_text_style.resolve(ui.style()),
            |h| h.font.clone(),
        );
        let (setup, look) = (self.setup(ui, &font), self.look(ui));
        let was = (self.value)(None);
        let value = if self.lenient {
            was
        } else {
            was.max(self.range.0).min(self.range.1)
        };
        let reads = (self.format.clone(), Rc::clone(&self.parse));
        NUMBERS.with_borrow_mut(|all| {
            let kept = all.get(
                ui.ctx(),
                id,
                |k| k.setup == setup,
                || Kept::new(setup.clone(), look.clone(), value, reads.clone()),
            );
            kept.look.set(look);
            kept.reads.replace(reads);
            if kept.value.get() != value {
                kept.value.set(value);
            }
            let writes = kept.writing.on.get();
            if writes {
                kept.writer
                    .take(ui.ctx(), id, &kept.writing.text, &kept.writing.selection);
                if self.hot.is_some() && ui.memory(|m| m.has_focus(id)) {
                    hot::arrows(ui, &kept.writing, &kept.value, &self);
                }
            }
            let said = kept.text(value);
            if !writes && kept.said.with(|s| *s != said) {
                kept.said.set(said.clone());
            }
            let text = ui
                .painter()
                .layout_no_wrap(said, font.clone(), Color32::PLACEHOLDER)
                .size();
            let size = self.size(ui, text, writes);
            let mut response = kept.host.show_as(ui, id, size);
            let mut refused = None;
            if kept.writing.on.get() {
                kept.writer
                    .tell(ui.ctx(), id, &kept.writing.text, &kept.writing.selection);
            } else {
                Writer::forget(ui.ctx(), id);
                if writes {
                    ui.memory_mut(|m| m.surrender_focus(id));
                    refused =
                        Some(kept.writing.text.get()).filter(|t| self.means(t, was).is_none());
                }
            }
            if self.hot.is_some() && !writes {
                kept.follow_drag(&mut response, value);
            }
            let now = kept.value.get();
            if now != value || (!self.lenient && now != was) {
                (self.value)(Some(now));
                response.mark_changed();
                ui.ctx().request_repaint();
            }
            super::carries(ui.ctx(), id, now, self.range);
            let name = self.around.0.trim();
            if !name.is_empty() && ui.ctx().has_accesskit_node(id) {
                ui.ctx()
                    .accesskit_node_builder(id, |node| node.set_label(name));
            }
            Told { response, refused }
        })
    }
}

impl Widget for Number<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        self.show(ui).response
    }
}

#[cfg(test)]
mod tests {
    use super::Number;
    use egui::accesskit::Role;
    use egui::{Key, Modifiers, vec2};
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT as _, Queryable as _};

    fn harness<T: 'static>(
        start: T,
        add: impl Fn(&mut egui::Ui, &mut T) -> egui::Response + 'static,
    ) -> Harness<'static, T> {
        Harness::builder().with_step_dt(1.0 / 60.0).build_ui_state(
            move |ui, value| {
                crate::named(add(ui, value), "Size");
            },
            start,
        )
    }

    fn shown<T>(h: &Harness<'_, T>) -> Option<String> {
        h.get_by_role_and_label(Role::SpinButton, "Size")
            .accesskit_node()
            .value()
    }

    #[test]
    fn a_click_writes_it_and_a_sum_counts_from_what_there_was() {
        let mut h = harness(10.0, |ui, v: &mut f64| {
            ui.add(Number::new(v).range(0.0..=300.0).suffix(" px"))
        });
        assert_eq!(shown(&h).as_deref(), Some("10 px"));
        let node = h.get_by_label("Size").accesskit_node();
        assert_eq!(
            (node.numeric_value(), node.max_numeric_value()),
            (Some(10.0), Some(300.0))
        );
        h.get_by_label("Size").click();
        h.run();
        assert!(
            h.ctx.text_edit_focused(),
            "the keys of the app wait while somebody writes"
        );
        h.event(egui::Event::Text("*25".into()));
        h.run();
        h.key_press(Key::Enter);
        h.run();
        assert_eq!(*h.state(), 250.0);
        assert!(!h.ctx.text_edit_focused());
        assert_eq!(shown(&h).as_deref(), Some("250 px"));
    }

    /// What is drawn, which is not what it tells a screen reader.
    fn drawn<T>(h: &Harness<'_, T>) -> Vec<String> {
        let texts = h.output().shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
            _ => None,
        });
        texts.collect()
    }

    /// The timecodes of the monitors stayed at the first time they had shown.
    #[test]
    fn another_number_or_another_way_to_say_it_is_drawn() {
        let mut h = harness((792, ':'), |ui, (v, sign): &mut (i64, char)| {
            let sign = *sign;
            ui.add(Number::new(v).reads(move |v| format!("{v:04}{sign}"), |_, _| None))
        });
        h.run();
        assert_eq!(drawn(&h), ["0792:"]);
        h.state_mut().0 = 102;
        h.run();
        assert_eq!(drawn(&h), ["0102:"]);
        h.state_mut().1 = ';';
        h.run();
        assert_eq!(drawn(&h), ["0102;"]);
    }

    #[test]
    fn a_drag_changes_it_and_leaves_the_keyboard_where_it_was() {
        let mut h = harness(10, |ui, v: &mut u32| {
            ui.add(Number::new(v).range(0..=40).speed(0.5))
        });
        let from = h.get_by_label("Size").rect().center();
        h.drag_at(from);
        h.step();
        h.hover_at(from + vec2(20.0, 0.0));
        h.step();
        assert_eq!(*h.state(), 20);
        h.hover_at(from + vec2(500.0, 0.0));
        h.step();
        h.drop_at(from + vec2(500.0, 0.0));
        h.run();
        assert_eq!((*h.state(), h.ctx.memory(|m| m.focused())), (40, None));
    }

    #[test]
    fn the_arrows_step_it_while_it_is_written() {
        let mut h = harness(1.5, |ui, v: &mut f64| {
            ui.add(Number::new(v).speed(0.1).max_decimals(2))
        });
        h.get_by_label("Size").click();
        h.run();
        h.key_press_modifiers(Modifiers::NONE, Key::ArrowUp);
        h.run();
        assert_eq!(*h.state(), 1.6);
    }

    #[test]
    fn what_it_shows_can_be_written_over_with_a_plain_number() {
        let auto = |v: f64| {
            if v == 0.0 {
                "Auto".to_owned()
            } else {
                v.to_string()
            }
        };
        let mut h = harness(0, move |ui, v: &mut i64| ui.add(Number::new(v).shows(auto)));
        h.run();
        assert_eq!(shown(&h).as_deref(), Some("Auto"));
        h.get_by_label("Size").click();
        h.run();
        h.event(egui::Event::Text("12".into()));
        h.key_press(Key::Enter);
        h.run();
        assert_eq!((*h.state(), shown(&h).as_deref()), (12, Some("12")));
    }

    #[test]
    fn to_show_what_is_out_of_its_range_changes_nothing_if_it_is_lenient() {
        let mut h = harness(900, |ui, v: &mut i64| {
            ui.add(Number::new(v).range(0..=600).lenient())
        });
        h.run();
        assert_eq!((*h.state(), shown(&h).as_deref()), (900, Some("900")));
        h.get_by_label("Size").click();
        h.run();
        h.event(egui::Event::Text("800".into()));
        h.key_press(Key::Enter);
        h.run();
        assert_eq!(*h.state(), 600);
    }

    #[test]
    fn what_is_written_can_wait_until_it_is_done() {
        let mut h = harness(10, |ui, v: &mut i64| {
            ui.add(Number::new(v).range(0..=600).at_the_end())
        });
        h.get_by_label("Size").click();
        h.run();
        h.event(egui::Event::Text("200".into()));
        h.run();
        assert_eq!(*h.state(), 10);
        h.key_press(Key::Enter);
        h.run();
        assert_eq!(*h.state(), 200);
    }

    #[test]
    fn it_holds_what_is_out_of_its_range_and_reads_in_its_own_way() {
        let minutes = |ui: &mut egui::Ui, v: &mut i64| {
            let parse = |text: &str, _: f64| {
                let (m, s) = text.split_once(':')?;
                Some(m.parse::<f64>().ok()? * 60.0 + s.parse::<f64>().ok()?)
            };
            ui.add(
                Number::new(v)
                    .range(0..=600)
                    .reads(|v| format!("{}:{:02}", v as i64 / 60, v as i64 % 60), parse),
            )
        };
        let mut h = harness(900, minutes);
        h.run();
        assert_eq!((*h.state(), shown(&h).as_deref()), (600, Some("10:00")));
        h.get_by_label("Size").click();
        h.run();
        h.event(egui::Event::Text("1:30".into()));
        h.run();
        assert_eq!(*h.state(), 90);
    }
}
