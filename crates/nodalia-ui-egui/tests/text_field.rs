//! The core's text field against egui's: the same events in both, with every script, and after each of them
//! the same text, the same selection and the caret in the same place.

use egui::os::OperatingSystem;
use egui::text::CCursorRange;
use egui::{
    Context, Event, ImeEvent, Key, Modifiers, OutputCommand, PointerButton, Pos2, pos2, vec2,
};
use nodalia_ui_core::reactive::Signal;
use nodalia_ui_core::scene::TextStyle;
use nodalia_ui_core::text::Selection;
use nodalia_ui_egui::Host;

const CORNER: Pos2 = pos2(20.0, 10.0);

/// What can be seen of a field from outside.
#[derive(Clone, Debug, PartialEq)]
struct Seen {
    text: String,
    /// In characters, from where it began to where the caret is.
    selection: (usize, usize),
    caret: Option<Pos2>,
    /// What the input method is told is around the caret, and where in it.
    around: Option<(String, usize, usize)>,
    copied: Option<String>,
}

struct Theirs {
    ctx: Context,
    text: String,
    many_lines: bool,
    width: f32,
    height: f32,
    /// A line that is longer than the field.
    scrolls: bool,
}

fn seen(output: &egui::FullOutput, text: String, selection: (usize, usize)) -> Seen {
    let ime = output.platform_output.ime.as_ref();
    let around = ime.and_then(|i| i.surrounding_text.available());
    // To a hundredth, for what adds up in another order.
    let round = |p: Pos2| pos2((p.x * 100.0).round(), (p.y * 100.0).round());
    Seen {
        text,
        selection,
        caret: ime.map(|i| round(i.cursor_rect.center())),
        around: around.map(|a| (a.text.clone(), a.anchor, a.cursor)),
        copied: output
            .platform_output
            .commands
            .iter()
            .find_map(|c| match c {
                OutputCommand::CopyText(text) => Some(text.clone()),
                _ => None,
            }),
    }
}

impl Theirs {
    fn show(&mut self, input: egui::RawInput) -> (egui::FullOutput, CCursorRange) {
        let mut range = None;
        let mut output = self.ctx.run_ui(input, |ui| {
            let rect = egui::Rect::from_min_size(CORNER, vec2(self.width, 200.0));
            let builder = egui::UiBuilder::new().max_rect(rect);
            ui.scope_builder(builder, |ui| {
                let edit = if self.many_lines {
                    egui::TextEdit::multiline(&mut self.text)
                } else {
                    egui::TextEdit::singleline(&mut self.text)
                };
                let output = edit
                    .font(egui::FontId::proportional(14.0))
                    .frame(egui::Frame::NONE)
                    .desired_width(self.width)
                    .desired_rows(1)
                    .show(ui);
                if !output.response.has_focus() {
                    output.response.request_focus();
                }
                self.height = output.galley.size().y;
                self.scrolls = !self.many_lines && output.galley.size().x > self.width - 1.0;
                range = output.state.cursor.char_range();
            });
        });
        output.textures_delta.clear();
        (output, range.unwrap_or_default())
    }

    fn pass(&mut self, input: egui::RawInput) -> Seen {
        let (output, range) = self.show(input);
        let selection = (range.secondary.index.0, range.primary.index.0);
        seen(&output, self.text.clone(), selection)
    }
}

struct Ours {
    ctx: Context,
    host: Host,
    text: Signal<String>,
    selection: Signal<Selection>,
    width: f32,
}

impl Ours {
    fn show(&mut self, input: egui::RawInput) -> egui::FullOutput {
        let mut output = self.ctx.run_ui(input, |ui| {
            let rect = egui::Rect::from_min_size(CORNER, vec2(self.width, 200.0));
            let builder = egui::UiBuilder::new().max_rect(rect);
            ui.scope_builder(builder, |ui| {
                let response = self.host.show(ui, vec2(self.width, 200.0));
                if !response.has_focus() {
                    response.request_focus();
                }
            });
        });
        output.textures_delta.clear();
        output
    }

    fn pass(&mut self, input: egui::RawInput) -> Seen {
        let output = self.show(input);
        let text = self.text.get();
        let selection = self.selection.get();
        let count = |end: usize| text.get(..end).map_or(usize::MAX, |t| t.chars().count());
        let selection = (count(selection.anchor.index), count(selection.head.index));
        seen(&output, text, selection)
    }
}

struct Random(u64);

impl Random {
    fn next(&mut self) -> usize {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize
    }

    fn below(&mut self, end: usize) -> usize {
        self.next() % end
    }

    fn of<T: Clone>(&mut self, all: &[T]) -> T {
        all[self.below(all.len())].clone()
    }
}

const TEXTS: &[&str] = &[
    "a",
    "b",
    " ",
    "one",
    "two words",
    ".",
    "x_1",
    "www.a.es",
    "ñ",
    "e\u{301}",
    "\t",
    "א",
    "אבג",
    "שלום עולם",
    "בְּ",
    "(",
    ")",
    "12",
    "3.5%",
    "ا",
    "مرحبا",
    "السلام عليكم",
    "لا",
    "\u{651}",
    "日",
    "日本語",
    "漢字かな。",
    "한국어",
    "👍",
    "👨\u{200D}👩\u{200D}👧",
    "🇪🇸",
    "1\u{FE0F}\u{20E3}",
    "❤️",
    "कि",
    "กี่",
];

struct Pair {
    theirs: Theirs,
    ours: Ours,
    apple: bool,
    many_lines: bool,
    time: f64,
    log: Vec<String>,
}

impl Pair {
    fn new(start: &str, many_lines: bool, apple: bool, width: f32) -> Self {
        let ctx = || {
            let ctx = Context::default();
            ctx.set_os(if apple {
                OperatingSystem::Mac
            } else {
                OperatingSystem::Windows
            });
            ctx
        };
        let text = Signal::new(start.to_owned());
        let selection = Signal::new(Selection::at(start.len()));
        let field = nodalia_ui_core::field::TextField::new(text.clone())
            .style(TextStyle::new(14.0))
            .caret_width(0.0)
            .selection(selection.clone());
        let field = if many_lines {
            field.many_lines(1)
        } else {
            field
        };
        let view = nodalia_ui_core::view::column([field.view()]);
        let mut pair = Self {
            theirs: Theirs {
                ctx: ctx(),
                text: start.to_owned(),
                many_lines,
                width,
                height: 0.0,
                scrolls: false,
            },
            ours: Ours {
                ctx: ctx(),
                host: Host::new(view),
                text,
                selection,
                width,
            },
            apple,
            many_lines,
            time: 1.0,
            log: vec![format!("{start:?} many_lines={many_lines} apple={apple}")],
        };
        // They ask for the keyboard in the first pass, and there is nothing to compare before that.
        for _ in 0..2 {
            pair.time += 0.01;
            let input = pair.input(Vec::new());
            pair.theirs.show(input.clone());
            pair.ours.show(input);
        }
        pair.key(Key::End, pair.command());
        pair
    }

    fn input(&self, events: Vec<Event>) -> egui::RawInput {
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0))),
            time: Some(self.time),
            events,
            focused: true,
            ..Default::default()
        }
    }

    fn pass(&mut self, events: Vec<Event>) {
        self.time += 0.01;
        self.log.push(format!("{events:?}"));
        let theirs = self.theirs.pass(self.input(events.clone()));
        let ours = self.ours.pass(self.input(events));
        assert_eq!(
            ours,
            theirs,
            "ours and theirs, after {}",
            self.log.join("\n")
        );
    }

    fn key(&mut self, key: Key, modifiers: Modifiers) {
        self.pass(vec![Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }]);
    }

    /// With something selected, erasing the line in egui takes the rest of the line as well. What Macs do, and
    /// ours, is to erase what is selected.
    fn selects(&self) -> bool {
        !self.ours.selection.get().is_empty()
    }

    fn command(&self) -> Modifiers {
        if self.apple {
            Modifiers::MAC_CMD | Modifiers::COMMAND
        } else {
            Modifiers::CTRL | Modifiers::COMMAND
        }
    }

    fn button(&mut self, pos: Pos2, pressed: bool, modifiers: Modifiers) {
        self.pass(vec![
            Event::ModifiersChanged(modifiers),
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers,
            },
        ]);
    }

    fn step(&mut self, random: &mut Random) {
        // Far enough for two presses not to be a double click.
        self.time += 1.0;
        let shift = if random.below(2) == 0 {
            Modifiers::SHIFT
        } else {
            Modifiers::NONE
        };
        match random.below(20) {
            0..=6 => {
                let text = random.of(TEXTS).to_owned();
                self.pass(vec![Event::Text(text)]);
            }
            7..=11 => {
                let mut keys = vec![
                    Key::ArrowLeft,
                    Key::ArrowRight,
                    Key::ArrowLeft,
                    Key::ArrowRight,
                    Key::Home,
                    Key::End,
                ];
                if self.many_lines {
                    keys.extend([Key::ArrowUp, Key::ArrowDown, Key::ArrowUp, Key::ArrowDown]);
                }
                let key = random.of(&keys);
                let with = random.of(&[
                    Modifiers::NONE,
                    Modifiers::NONE,
                    Modifiers::ALT,
                    self.command(),
                ]);
                self.key(key, with | shift);
            }
            12 | 13 => {
                let key = random.of(&[Key::Backspace, Key::Backspace, Key::Delete]);
                let with = random.of(&[
                    Modifiers::NONE,
                    Modifiers::NONE,
                    Modifiers::ALT,
                    self.command(),
                ]);
                let with = if self.apple && self.selects() {
                    Modifiers::NONE
                } else {
                    with
                };
                self.key(key, with);
            }
            14 if self.many_lines => self.key(Key::Enter, Modifiers::NONE),
            14 | 15 => {
                let event = random.of(&[
                    Event::Copy,
                    Event::Cut,
                    Event::Paste("uno\ndos אב".into()),
                    Event::Paste("日本".into()),
                ]);
                self.pass(vec![event]);
            }
            16 => {
                let all = random.below(4) == 0;
                if all {
                    self.key(Key::A, self.command());
                } else if self.apple && !self.selects() {
                    let key = random.of(&[Key::A, Key::E, Key::B, Key::F, Key::H, Key::K]);
                    self.key(key, Modifiers::CTRL);
                }
            }
            // Theirs scrolls to where a press put the caret one pass late, and then takes what came under the pointer.
            17 | 18 if self.theirs.scrolls => self.key(Key::Home, self.command()),
            17 | 18 => {
                let place = |random: &mut Random| {
                    let (x, y) = (random.below(160) as f32, random.below(60) as f32);
                    CORNER + vec2(x + 0.3, if self.many_lines { y } else { 8.0 })
                };
                let (mut from, to) = (place(random), place(random));
                // One that is outside takes the keyboard from egui's.
                from.x = from.x.min(CORNER.x + self.ours.width - 1.0);
                from.y = from.y.min(CORNER.y + self.theirs.height - 1.0);
                // A shorter one is still a click to egui.
                let drags = random.below(2) == 0 && from.distance(to) > 8.0;
                let several_lines = self.theirs.text.contains('\n');
                // At the end of a line theirs takes the newline for a word, or for part of the one before.
                let presses = if several_lines {
                    1
                } else {
                    random.of(&[1, 1, 2])
                };
                for _ in 0..presses {
                    self.button(from, true, shift);
                    if drags {
                        self.pass(vec![Event::PointerMoved(to)]);
                    }
                    self.button(if drags { to } else { from }, false, shift);
                }
                self.pass(vec![
                    Event::ModifiersChanged(Modifiers::NONE),
                    Event::PointerGone,
                ]);
            }
            _ => {
                if random.below(3) == 0 {
                    let (before_bytes, after_bytes) = (random.below(6), random.below(6));
                    self.pass(vec![Event::Ime(ImeEvent::DeleteSurroundingBytes {
                        before_bytes,
                        after_bytes,
                    })]);
                }
                self.pass(vec![Event::Ime(ImeEvent::Commit(random.of(TEXTS).into()))]);
            }
        }
    }
}

#[test]
fn it_does_what_the_text_field_of_egui_does() {
    let runs = std::env::var("RUNS").ok().and_then(|r| r.parse().ok());
    for seed in 0..runs.unwrap_or(150_u64) {
        let mut random = Random((seed + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let start = random.of(&["", "one two\nthree", "אבג abc\nמילה", "日本語 text"]);
        let many_lines = random.below(2) == 0;
        let start = if many_lines {
            start
        } else {
            start.lines().next().unwrap_or("")
        };
        let width = random.of(&[60.0, 120.0, 180.0]);
        let mut pair = Pair::new(start, many_lines, random.below(2) == 0, width);
        for _ in 0..60 {
            pair.step(&mut random);
        }
    }
}
