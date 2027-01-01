//! Text fields through the public interface, with characters that are all 5 wide and rows 12.5 high.

use core::cell::RefCell;
use std::rc::Rc;

use nodui_kit_core::access::Role;
use nodui_kit_core::event::{Button, Event, Ime, Key, Modifiers, Pointer, PointerKind};
use nodui_kit_core::field::TextField;
use nodui_kit_core::geometry::{Point, Size};
use nodui_kit_core::reactive::Signal;
use nodui_kit_core::scene::{Command, FixedMeasurer, TextMeasurer, TextStyle};
use nodui_kit_core::text::{Selection, TextLayout};
use nodui_kit_core::tree::{Blink, Ui};
use nodui_kit_core::view::{Scroll, View, button, column, enabled, scroll, sized, text};

struct Form {
    ui: Ui,
    value: Signal<String>,
    selection: Signal<Selection>,
}

impl Form {
    /// A field at the top of a window that is 100 wide and 50 high, with the keyboard.
    fn new(start: &str, with: impl FnOnce(TextField) -> TextField) -> Self {
        Self::within(start, with, |field| field)
    }

    fn within(
        start: &str,
        with: impl FnOnce(TextField) -> TextField,
        around: impl FnOnce(View) -> View,
    ) -> Self {
        let value = Signal::new(start.to_owned());
        let selection = Signal::new(Selection::at(start.len()));
        let field = TextField::new(value.clone())
            .style(TextStyle::new(10.0))
            .selection(selection.clone());
        let view = around(column([with(field).view()]));
        let mut ui = Ui::new(view, Size::new(100.0, 50.0), Rc::new(FixedMeasurer));
        ui.set_apple_keys(false);
        ui.update();
        let mut form = Self {
            ui,
            value,
            selection,
        };
        form.key(Key::Tab);
        form.ui.update();
        form
    }

    fn press(&mut self, key: Key, modifiers: Modifiers) -> bool {
        self.ui.event(&Event::Key { key, modifiers })
    }

    fn key(&mut self, key: Key) -> bool {
        self.press(key, Modifiers::NONE)
    }

    fn shift(&mut self, key: Key) {
        let modifiers = Modifiers {
            shift: true,
            ..Modifiers::NONE
        };
        self.press(key, modifiers);
    }

    fn command(&mut self, key: Key) -> bool {
        let modifiers = Modifiers {
            command: true,
            ..Modifiers::NONE
        };
        self.press(key, modifiers)
    }

    fn write(&mut self, text: &str) {
        for c in text.chars() {
            self.key(Key::Character(c));
            self.ui.event(&Event::Text(c.to_string()));
        }
    }

    fn mouse(&mut self, x: f32, y: f32, down: bool, shift: bool) {
        let mut pointer = Pointer::mouse(x, y);
        pointer.modifiers.shift = shift;
        let button = Button::Primary;
        self.ui.event(&if down {
            Event::PointerDown { pointer, button }
        } else {
            Event::PointerUp { pointer, button }
        });
    }

    fn click(&mut self, x: f32, y: f32) {
        self.mouse(x, y, true, false);
        self.mouse(x, y, false, false);
    }

    /// The text with `|` where the caret is and `[` where the selection began.
    fn seen(&self) -> String {
        let selection = self.selection.get();
        let mut text = self.value.get();
        let (a, h) = (selection.anchor.index, selection.head.index);
        let mut marks = vec![(h, '|')];
        if a != h {
            marks.push((a, '['));
        }
        marks.sort_by_key(|m| core::cmp::Reverse(m.0));
        for (at, mark) in marks {
            text.insert(at, mark);
        }
        text
    }
}

#[test]
fn it_is_written_erased_and_undone() {
    let mut form = Form::new("", |f| f);
    form.write("one two");
    assert_eq!(form.seen(), "one two|");
    form.key(Key::Backspace);
    form.key(Key::Backspace);
    assert_eq!(form.seen(), "one t|");
    form.key(Key::Home);
    form.key(Key::Delete);
    assert_eq!(form.seen(), "|ne t");
    form.command(Key::Character('z'));
    assert_eq!(form.seen(), "|one t");
    form.command(Key::Character('z'));
    assert_eq!(form.seen(), "one two|");
    form.command(Key::Character('z'));
    assert_eq!(form.seen(), "one |");
    form.command(Key::Character('y'));
    assert_eq!(form.seen(), "one two|");
    form.write("!");
    form.command(Key::Character('y'));
    assert_eq!(form.seen(), "one two!|", "a change forgets what was undone");
}

#[test]
fn the_keyboard_selects_and_leaves_a_selection_by_its_side() {
    let mut form = Form::new("one two", |f| f);
    form.shift(Key::Left);
    form.shift(Key::Left);
    assert_eq!(form.seen(), "one t|wo[");
    form.key(Key::Right);
    assert_eq!(form.seen(), "one two|");
    form.command(Key::Left);
    assert_eq!(form.seen(), "one |two");
    form.command(Key::Character('a'));
    assert_eq!(form.seen(), "[one two|");
    form.key(Key::Left);
    assert_eq!(form.seen(), "|one two");
    form.command(Key::Delete);
    assert_eq!(form.seen(), "| two");
}

#[test]
fn a_mac_has_its_own_keys() {
    let mut form = Form::new("one two", |f| f);
    form.ui.set_apple_keys(true);
    let alt = Modifiers {
        alt: true,
        ..Modifiers::NONE
    };
    let control = Modifiers {
        control: true,
        ..Modifiers::NONE
    };
    form.press(Key::Left, alt);
    assert_eq!(form.seen(), "one |two");
    form.command(Key::Left);
    assert_eq!(form.seen(), "|one two");
    form.press(Key::Character('e'), control);
    assert_eq!(form.seen(), "one two|");
    form.command(Key::Backspace);
    assert_eq!(form.seen(), "|");
}

#[test]
fn the_mouse_selects_by_characters_words_and_paragraphs() {
    let mut form = Form::new("one two six", |f| f);
    form.ui.tick(1.0);
    form.mouse(21.0, 5.0, true, false);
    assert_eq!(form.seen(), "one |two six");
    form.ui
        .event(&Event::PointerMove(Pointer::mouse(300.0, 5.0)));
    assert_eq!(form.seen(), "one [two six|");
    form.mouse(300.0, 5.0, false, false);

    form.ui.tick(2.0);
    form.click(26.0, 5.0);
    form.ui.tick(2.1);
    form.mouse(26.0, 5.0, true, false);
    assert_eq!(form.seen(), "one [two| six");
    form.ui.event(&Event::PointerMove(Pointer::mouse(6.0, 5.0)));
    assert_eq!(form.seen(), "|one two[ six", "the word stays, whole");
    form.mouse(6.0, 5.0, false, false);

    form.ui.tick(3.0);
    for i in 0..3 {
        form.ui.tick(3.0 + 0.1 * f64::from(i));
        form.click(26.0, 5.0);
    }
    assert_eq!(form.seen(), "[one two six|");

    form.ui.tick(9.0);
    form.click(6.0, 5.0);
    form.ui.tick(10.0);
    form.mouse(36.0, 5.0, true, true);
    assert_eq!(form.seen(), "o[ne two| six");

    // What a double click selected no longer counts once the text is another.
    form.ui.tick(20.0);
    form.click(26.0, 5.0);
    form.ui.tick(20.1);
    form.click(26.0, 5.0);
    assert_eq!(form.seen(), "one [two| six");
    form.ui.tick(21.0);
    form.mouse(6.0, 5.0, true, true);
    assert_eq!(form.seen(), "o|ne two[ six", "the word stays, whole");
    form.mouse(6.0, 5.0, false, true);
    form.command(Key::Character('a'));
    form.write("é");
    form.command(Key::Character('a'));
    form.ui.tick(30.0);
    form.mouse(1.0, 5.0, true, true);
    assert_eq!(form.seen(), "|é");
}

#[test]
fn a_finger_puts_the_caret_when_it_leaves() {
    let mut form = Form::new("one two", |f| f);
    let finger = |x: f32| Pointer {
        kind: PointerKind::Touch,
        ..Pointer::mouse(x, 5.0)
    };
    let button = Button::Primary;
    form.ui.event(&Event::PointerDown {
        pointer: finger(16.0),
        button,
    });
    assert_eq!(form.seen(), "one two|");
    form.ui.event(&Event::PointerUp {
        pointer: finger(16.0),
        button,
    });
    assert_eq!(form.seen(), "one| two");
}

#[test]
fn the_clipboard() {
    let mut form = Form::new("one two", |f| f);
    assert!(!form.ui.event(&Event::Copy), "nothing is selected");
    assert_eq!(form.ui.take_copied(), None);
    form.command(Key::Character('a'));
    form.ui.event(&Event::Copy);
    assert_eq!(form.ui.take_copied().as_deref(), Some("one two"));
    form.ui.event(&Event::Cut);
    assert_eq!(form.ui.take_copied().as_deref(), Some("one two"));
    assert_eq!(form.seen(), "|");
    form.ui.event(&Event::Paste("a\nb".into()));
    assert_eq!(form.seen(), "a b|", "one line stays one");
}

#[test]
fn an_input_method_composes_without_touching_the_value() {
    let mut form = Form::new("ab", |f| f);
    form.key(Key::Left);
    let compose = |text: &str| {
        Event::Ime(Ime::Compose {
            text: text.into(),
            active: None,
        })
    };
    form.ui.event(&compose("にほ"));
    form.ui.update();
    assert_eq!(form.value.get(), "ab");
    let input = form.ui.text_input().unwrap();
    assert_eq!(input.caret.min.x, 15.0, "after what is composed");
    assert_eq!(&*input.text, "ab");
    form.key(Key::Backspace);
    assert_eq!(form.value.get(), "ab", "its keys are not for the field");

    form.ui.event(&Event::Ime(Ime::Commit("日本".into())));
    assert_eq!(form.seen(), "a日本|b");
    assert!(form.ui.text_input().unwrap().by_input_method);
    form.command(Key::Character('z'));
    assert_eq!(form.seen(), "a|b");

    // An empty composition out of nowhere leaves the selection alone.
    form.command(Key::Character('a'));
    form.ui.event(&compose(""));
    assert_eq!(form.seen(), "[ab|");

    // A click ends it, and says so.
    form.ui.event(&compose("x"));
    assert_eq!(form.seen(), "|");
    form.click(1.0, 5.0);
    assert!(form.ui.take_drops_composition());
    form.ui.update();
    assert_eq!(form.ui.text_input().unwrap().caret.min.x, 0.0);
}

#[test]
fn an_input_method_erases_around_the_selection() {
    let mut form = Form::new("añb", |f| f);
    form.key(Key::Left);
    let around = |before, after| Event::Ime(Ime::DeleteAround { before, after });
    form.ui.event(&around(2, 1));
    assert_eq!(form.seen(), "a|");
    form.ui.event(&around(usize::MAX, usize::MAX));
    assert_eq!(form.seen(), "|");
    form.command(Key::Character('z'));
    form.command(Key::Character('z'));
    assert_eq!(form.seen(), "añ|b");
}

#[test]
fn one_line_scrolls_to_its_caret() {
    let mut form = Form::new("", |f| f);
    form.write("abcdefghijklmnopqrstuvwxyz");
    form.ui.update();
    let input = form.ui.text_input().unwrap();
    assert_eq!(input.caret.min.x, 98.0, "with room for the caret");
    assert_eq!(input.origin.x, 98.0 - 130.0);
    form.key(Key::Home);
    form.ui.update();
    assert_eq!(form.ui.text_input().unwrap().caret.min.x, 0.0);
}

#[test]
fn many_lines_go_up_and_down_and_keep_the_caret_in_view() {
    let at = Scroll::default();
    let offset = at.clone();
    let mut form = Form::within(
        "",
        |f| f.many_lines(2),
        move |field| column([sized(None, Some(25.0), scroll(at, field))]),
    );
    form.write("abcdef");
    form.key(Key::Enter);
    form.write("gh");
    form.key(Key::Enter);
    form.write("ijklmn");
    form.ui.update();
    assert_eq!(offset.offset.get(), 12.5, "three rows, and two are seen");
    form.key(Key::Up);
    assert_eq!(form.seen(), "abcdef\ngh|\nijklmn");
    form.key(Key::Up);
    assert_eq!(form.seen(), "abcdef|\ngh\nijklmn", "back to its column");
    form.ui.update();
    assert_eq!(offset.offset.get(), 0.0);
}

#[test]
fn one_line_leaves_enter_and_the_arrows_to_what_it_is_in() {
    let sent = Signal::new(0);
    let count = sent.clone();
    let mut form = Form::new("a", |f| f.on_submit(move || count.update(|c| *c += 1)));
    assert!(form.key(Key::Enter));
    assert_eq!(sent.get(), 1);
    assert!(!form.key(Key::Up));
    assert!(!form.key(Key::Escape));
    assert!(!form.command(Key::Character('s')), "a shortcut of the app");
    let mut plain = Form::new("a", |f| f);
    assert!(!plain.key(Key::Enter));
}

#[test]
fn limits_and_reading_only() {
    let mut form = Form::new("ab", |f| f.limit(4));
    form.ui.event(&Event::Paste("cñef".into()));
    assert_eq!(form.seen(), "abcñ|");
    form.write("x");
    assert_eq!(form.seen(), "abcñ|");

    let mut form = Form::new("ab", |f| f.read_only(true));
    form.write("x");
    form.key(Key::Backspace);
    form.ui.event(&Event::Paste("c".into()));
    form.command(Key::Character('a'));
    form.ui.event(&Event::Cut);
    assert_eq!(form.seen(), "[ab|");
    assert_eq!(form.ui.take_copied().as_deref(), Some("ab"));
}

#[test]
fn what_the_app_sets_can_be_undone_and_keeps_the_caret_in_its_place() {
    let mut form = Form::new("one two", |f| f);
    form.command(Key::Left);
    form.value.set("ONE! two".into());
    form.ui.update();
    assert_eq!(form.seen(), "ONE! |two");
    form.command(Key::Character('z'));
    assert_eq!(form.seen(), "one |two");
    // A selection the text does not have is cut to it.
    form.selection.set(Selection::new(2, 900));
    form.write("x");
    assert_eq!(form.seen(), "onx|");
}

#[test]
fn a_caret_that_moves_or_blinks_paints_only_itself() {
    let mut form = Form::new("one two", |f| f);
    form.ui.tick(0.0);
    form.ui.set_blink(Some(Blink { on: 0.5, off: 0.25 }));
    form.key(Key::Left);
    form.ui.update();
    form.key(Key::Left);
    let damage = form.ui.update();
    let work = form.ui.work();
    assert_eq!((work.painted, work.measured), (1, 0));
    assert_eq!(damage.rects().len(), 2, "where it was and where it is");

    assert_eq!(form.ui.next_frame(), Some(0.5));
    assert!(!form.ui.wants_frame(), "nothing moves until then");
    let carets = |ui: &Ui| {
        let mut count = 0;
        ui.replay_all(|p| {
            let caret =
                |c: &&Command| matches!(c, Command::Rect { rect, .. } if rect.width() == 2.0);
            count += p.commands.iter().filter(caret).count();
        });
        count
    };
    form.ui.tick(0.5);
    form.ui.update();
    let work = form.ui.work();
    assert_eq!((work.painted, work.laid_out), (1, 0));
    assert_eq!(carets(&form.ui), 0);
    form.ui.tick(0.7);
    assert_eq!(carets(&form.ui), 0);
    form.ui.tick(0.75);
    form.ui.update();
    assert_eq!(carets(&form.ui), 1);

    form.ui.tick(1.25);
    form.ui.set_blink(None);
    form.ui.update();
    assert_eq!(carets(&form.ui), 1, "a still caret is seen");
    assert_eq!(form.ui.next_frame(), None);
}

#[test]
fn writing_lays_out_the_text_once() {
    let mut form = Form::within(
        "one two",
        |f| f,
        |field| {
            let others = (0..50).map(|i| text(format!("{i}")));
            column(core::iter::once(field).chain(others))
        },
    );
    form.write("x");
    form.ui.update();
    let work = form.ui.work();
    assert!(work.painted <= 2, "{work:?}");
    assert!(work.laid_out <= 5, "{work:?}");
    // The layout that was made for the event is the one that is shown.
    assert_eq!(work.measured, 0);
}

#[test]
fn a_screen_reader_reads_and_sets_it() {
    let mut form = Form::new("one", |f| f.label("Name"));
    let field = |ui: &Ui| {
        let mut all = ui.semantics().into_iter();
        all.find(|n| n.semantics.role == Role::TextField).unwrap()
    };
    let node = field(&form.ui);
    assert_eq!(node.semantics.label.as_deref(), Some("Name"));
    assert_eq!(node.semantics.value.as_deref(), Some("one"));
    assert!(node.focused && node.focusable);
    assert!(form.ui.tell(node.id, &Event::SetText("two".into())));
    assert!(form.ui.tell(node.id, &Event::Select(Selection::new(0, 2))));
    assert_eq!(form.seen(), "[tw|o");
}

#[test]
fn it_loses_the_keyboard_and_keeps_its_place() {
    let on = Signal::new(true);
    let when = on.clone();
    let mut form = Form::within(
        "one",
        |f| f,
        move |field| {
            let button = button("b", || {}, |_| text("b"));
            enabled(when, column([field, button]))
        },
    );
    form.key(Key::Home);
    form.key(Key::Tab);
    form.ui.update();
    assert!(form.ui.text_input().is_none());
    form.write("x");
    assert_eq!(form.seen(), "|one", "nobody writes in it");
    form.ui.event(&Event::PointerDown {
        pointer: Pointer {
            position: Point::new(1.0, 5.0),
            ..Pointer::mouse(0.0, 0.0)
        },
        button: Button::Primary,
    });
    on.set(false);
    form.ui.update();
    form.write("x");
    assert_eq!(form.seen(), "|one", "it is disabled");
}

/// Says what it was asked to lay out.
#[derive(Default)]
struct Spy(Rc<RefCell<Vec<String>>>);

impl TextMeasurer for Spy {
    fn measure(&self, text: &str, style: TextStyle, max_width: f32) -> Size {
        FixedMeasurer.measure(text, style, max_width)
    }

    fn shape(&self, text: &str, style: TextStyle, max_width: f32) -> Rc<dyn TextLayout> {
        self.0.borrow_mut().push(text.to_owned());
        FixedMeasurer.shape(text, style, max_width)
    }
}

#[test]
fn a_masked_field_shows_dots_and_gives_nothing_away() {
    let mut form = Form::new("a1ñ", |field| field.masked(true));
    let spy = Spy::default();
    let laid = Rc::clone(&spy.0);
    let view = TextField::new(Signal::new("a1ñ".to_owned()))
        .masked(true)
        .view();
    let mut ui = Ui::new(view, Size::new(100.0, 50.0), Rc::new(spy));
    ui.update();
    assert_eq!(laid.borrow().as_slice(), ["•••"]);
    let node = (form.ui.semantics().into_iter())
        .find(|n| n.semantics.role == Role::PasswordField)
        .unwrap();
    assert_eq!(node.semantics.value.as_deref(), Some("•••"));
    form.command(Key::Character('a'));
    assert!(!form.ui.event(&Event::Copy), "a password is not copied");
    form.ui.event(&Event::Cut);
    assert_eq!(form.ui.take_copied(), None);
    assert_eq!(form.value.get(), "a1ñ", "nor cut away");
}

#[test]
fn a_masked_field_is_written_and_pointed_at_by_character() {
    let mut form = Form::new("ñé", |field| field.masked(true));
    // Every dot is 5 wide, whatever the letter under it takes.
    form.click(5.0, 6.0);
    assert_eq!(form.seen(), "ñ|é");
    form.write("x");
    assert_eq!(form.seen(), "ñx|é");
    form.key(Key::Backspace);
    form.key(Key::Right);
    assert_eq!(form.seen(), "ñé|");
}

/// Whoever puts another text there can say what is selected in it.
#[test]
fn a_selection_set_with_a_new_text_is_for_that_text() {
    let mut form = Form::new("13.5", |field| field);
    form.selection.set(Selection::new(0, 4));
    form.ui.update();
    form.value.set("3.5".to_owned());
    form.selection.set(Selection::new(0, 3));
    form.write("40");
    assert_eq!(form.value.get(), "40", "all of it was selected");

    // One that nobody chose goes on where it was in the text.
    let mut form = Form::new("one two", |field| field);
    form.key(Key::Left);
    form.value.set("two".to_owned());
    form.write("s");
    assert_eq!(form.value.get(), "twso");
}

/// Whoever shows a field asks how high it wants to be, and may give it more.
#[test]
fn a_press_below_the_text_of_a_high_field_is_on_the_field() {
    let value = Signal::new(String::new());
    let field = TextField::new(value.clone())
        .style(TextStyle::new(10.0))
        .many_lines(1);
    let mut ui = Ui::new(field.view(), Size::new(100.0, 50.0), Rc::new(FixedMeasurer));
    ui.update();
    assert!(ui.natural_height(100.0) < 30.0);
    // As a host does before it says what happened.
    ui.prepare_input();
    let (pointer, button) = (Pointer::mouse(50.0, 40.0), Button::Primary);
    ui.event(&Event::PointerDown { pointer, button });
    ui.event(&Event::PointerUp { pointer, button });
    ui.event(&Event::Text("a".to_owned()));
    assert_eq!(value.get(), "a");
}

#[test]
fn the_hint_of_many_lines_is_as_many_as_it_needs() {
    let hint = "what is left to do and who does it";
    let mut form = Form::new("", |field| field.many_lines(1).hint(hint));
    let shown = |ui: &Ui| {
        let mut heights = Vec::new();
        ui.replay_all(|placed| {
            for command in placed.commands {
                if let Command::Shaped { layout, .. } = command {
                    heights.push(layout.size());
                }
            }
        });
        heights
    };
    let lines = shown(&form.ui);
    assert_eq!(
        lines.len(),
        2,
        "the text, which is empty, and the hint: {lines:?}"
    );
    let tall = lines.iter().map(|size| size.height).fold(0.0, f32::max);
    assert!(
        tall >= 2.0 * 12.5,
        "the hint goes on in another line: {lines:?}"
    );
    assert!(
        lines.iter().all(|size| size.width <= 100.0),
        "and is not cut: {lines:?}"
    );

    form.ui.event(&Event::Text("a".into()));
    form.ui.update();
    let lines = shown(&form.ui);
    assert!(
        lines.iter().all(|size| size.height < 13.0),
        "it goes with the first letter: {lines:?}"
    );
}
