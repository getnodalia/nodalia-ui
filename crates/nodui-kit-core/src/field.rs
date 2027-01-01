//! Text that can be written: one line or many.
//!
//! [`TextField`] holds what every text field does (the caret, the selection, the mouse and the keys,
//! undoing, the clipboard, input methods) and has no look of its own. Where characters are and what a word is
//! comes from the host's [`TextLayout`], so nothing here depends on a script or a direction of writing.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::any::Any;
use core::cell::{Cell, RefCell};
use core::cmp::Ordering;
use core::ops::Range;

use crate::access::{Role, Semantics};
use crate::event::{Button, Cursor, Event, Ime, Key, Modifiers, Pointer, PointerKind};
use crate::geometry::{Constraints, Point, Rect, Size};
use crate::history::{Change, History, Kind};
use crate::reactive::{Memo, Signal, untracked};
use crate::scene::{Color, Command, Painter, Stroke, TextStyle, Wrap};
use crate::text::{Caret, Motion, Selection, TextLayout, floor};
use crate::tree::{EventCx, LayoutCx, TextInput, Widget};
use crate::view::{IntoProp, PressState, Prop, View, empty};

/// Presses closer than this in time and in place are one double click.
const CLICK_TIME: f64 = 0.3;
const CLICK_REACH: f32 = 6.0;

/// How wide a field is where nothing says how wide it may be.
const USUAL_WIDTH: f32 = 240.0;

/// The colours of what a field writes. Its background is whatever [`TextField::view_with`] is given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FieldColors {
    pub text: Color,
    pub hint: Color,
    pub selection: Color,
    /// What the chosen text is written in, where it is not `text`.
    pub selected_text: Option<Color>,
    pub caret: Color,
}

impl Default for FieldColors {
    fn default() -> Self {
        Self {
            text: Color::BLACK,
            hint: Color::rgb(128, 128, 128),
            selection: Color::rgba(0, 120, 215, 80),
            selected_text: None,
            caret: Color::BLACK,
        }
    }
}

/// What an input method is composing, at the caret.
#[derive(Clone, Debug, PartialEq)]
struct Composed {
    text: String,
    active: Option<Range<usize>>,
}

/// What a press selects, and a drag goes on selecting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Unit {
    #[default]
    Character,
    Word,
    Paragraph,
}

struct Drag {
    unit: Unit,
    /// What the press selected, and stays selected whichever way the drag goes.
    anchor: Selection,
    /// What it has selected so far, in which text: once either is another, `anchor` says nothing.
    made: Selection,
    changes: u64,
}

impl Drag {
    fn holds(&self, edit: &Edit) -> bool {
        self.changes == edit.changes.get() && self.made == edit.selected()
    }
}

struct Click {
    time: f64,
    at: Point,
    unit: Unit,
}

/// The layout of what is shown, for as long as that is the same.
struct Shaped {
    text: Rc<String>,
    masked: bool,
    width: f32,
    /// Goes up when the fonts change.
    fonts: u64,
    layout: Rc<dyn TextLayout>,
}

/// What the parts of a field share.
struct Edit {
    value: Signal<String>,
    selection: Signal<Selection>,
    composed: Signal<Option<Composed>>,
    /// What this field put in `value`, to tell when someone else changed it.
    known: RefCell<Rc<String>>,
    /// The selection that went with it, to tell when someone else chose another for a new text.
    chosen: Cell<Selection>,
    /// How many times the text has changed.
    changes: Cell<u64>,
    history: RefCell<History>,
    shaped: RefCell<Option<Shaped>>,
    /// Where on the screen a run of Up and Down began.
    column: Cell<Option<f32>>,
    /// How wide the text may be.
    width: Cell<f32>,
    /// Where the part that is seen begins, in the field.
    corner: Cell<Point>,
    scroll: Cell<f32>,
    focused: Signal<bool>,
    /// The half of the blink the caret is in.
    lit: Signal<bool>,
    by_input_method: Cell<bool>,
    style: TextStyle,
    limit: usize,
    masked: Prop<bool>,
    on_change: Option<Box<dyn Fn(&str)>>,
}

/// What stands for each character of a masked field.
const DOT: char = '•';

fn dots(text: &str) -> String {
    text.chars().map(|_| DOT).collect()
}

/// The place in the dots of a place in the text.
fn hidden(text: &str, index: usize) -> usize {
    text.get(..floor(text, index))
        .unwrap_or(text)
        .chars()
        .count()
        * DOT.len_utf8()
}

/// The place in the text of a place in the dots.
fn revealed(text: &str, index: usize) -> usize {
    let characters = index / DOT.len_utf8();
    text.char_indices()
        .nth(characters)
        .map_or(text.len(), |(at, _)| at)
}

fn hidden_caret(text: &str, caret: Caret) -> Caret {
    Caret {
        index: hidden(text, caret.index),
        ..caret
    }
}

fn revealed_caret(text: &str, caret: Caret) -> Caret {
    Caret {
        index: revealed(text, caret.index),
        ..caret
    }
}

/// The layout of the dots, asked and answered in places of the text they stand for.
struct Masked {
    dots: Rc<dyn TextLayout>,
    text: Rc<String>,
}

impl Masked {
    fn range(&self, range: Range<usize>) -> Range<usize> {
        revealed(&self.text, range.start)..revealed(&self.text, range.end)
    }
}

impl TextLayout for Masked {
    // The host draws the dots as its own layout.
    fn as_any(&self) -> &dyn Any {
        self.dots.as_any()
    }

    fn size(&self) -> Size {
        self.dots.size()
    }

    fn bounds(&self) -> Rect {
        self.dots.bounds()
    }

    fn lines(&self) -> (f32, f32) {
        self.dots.lines()
    }

    fn row_bottoms(&self) -> Vec<f32> {
        self.dots.row_bottoms()
    }

    fn caret_rect(&self, caret: Caret) -> Rect {
        self.dots.caret_rect(hidden_caret(&self.text, caret))
    }

    fn caret_at(&self, point: Point) -> Caret {
        revealed_caret(&self.text, self.dots.caret_at(point))
    }

    fn go(&self, from: Caret, motion: Motion, x: Option<f32>) -> (Caret, Option<f32>) {
        let (to, x) = self.dots.go(hidden_caret(&self.text, from), motion, x);
        (revealed_caret(&self.text, to), x)
    }

    fn word(&self, index: usize) -> Range<usize> {
        self.range(self.dots.word(hidden(&self.text, index)))
    }

    fn paragraph(&self, index: usize) -> Range<usize> {
        self.range(self.dots.paragraph(hidden(&self.text, index)))
    }

    fn rects(&self, range: Range<usize>) -> Vec<Rect> {
        let range = hidden(&self.text, range.start)..hidden(&self.text, range.end);
        self.dots.rects(range)
    }

    fn sides(&self, selection: Selection) -> [Caret; 2] {
        let selection = Selection {
            anchor: hidden_caret(&self.text, selection.anchor),
            head: hidden_caret(&self.text, selection.head),
        };
        self.dots
            .sides(selection)
            .map(|caret| revealed_caret(&self.text, caret))
    }
}

impl Edit {
    fn many_lines(&self) -> bool {
        self.style.wrap == Wrap::Words
    }

    /// Take over a change of `value` that did not come from here, as a step that can be undone.
    fn sync(&self) {
        let value = self.value.shared();
        let before = untracked(|| self.selection.get());
        let chosen = self.chosen.replace(before);
        if Rc::ptr_eq(&self.known.borrow(), &value) {
            return;
        }
        let old = self.known.replace(Rc::clone(&value));
        if old == value {
            return;
        }
        self.changes.set(self.changes.get() + 1);
        let same = |a: char, b: char| a == b;
        let start: usize = (old.chars().zip(value.chars()))
            .take_while(|(a, b)| same(*a, *b))
            .map(|(a, _)| a.len_utf8())
            .sum();
        let (old_rest, new_rest) = (
            old.get(start..).unwrap_or_default(),
            value.get(start..).unwrap_or_default(),
        );
        let end: usize = (old_rest.chars().rev().zip(new_rest.chars().rev()))
            .take_while(|(a, b)| same(*a, *b))
            .map(|(a, _)| a.len_utf8())
            .sum();
        let removed = old_rest.get(..old_rest.len() - end).unwrap_or_default();
        let inserted = new_rest.get(..new_rest.len() - end).unwrap_or_default();
        let follow = |caret: Caret| Caret {
            index: if caret.index <= start {
                caret.index
            } else if caret.index >= start + removed.len() {
                caret.index - removed.len() + inserted.len()
            } else {
                start + inserted.len()
            },
            ..caret
        };
        // Someone may have set both, and then the selection is for the new text.
        let after = if chosen == before {
            Selection {
                anchor: follow(before.anchor),
                head: follow(before.head),
            }
        } else {
            before
        }
        .within(&value);
        let before = chosen;
        self.history.borrow_mut().push(Change {
            at: start,
            removed: removed.to_owned(),
            inserted: inserted.to_owned(),
            before,
            after,
            kind: Kind::Whole,
            time: None,
        });
        self.column.set(None);
        self.select(after);
    }

    fn select(&self, selection: Selection) {
        self.chosen.set(selection);
        self.selection.set(selection);
    }

    /// Where the text begins, in the field.
    fn origin(&self) -> Point {
        self.corner.get() - Point::new(self.scroll.get(), 0.0)
    }

    /// What is selected, as far as the text has it.
    fn selected(&self) -> Selection {
        let selection = self.selection.get();
        self.value.with(|text| selection.within(text))
    }

    /// The text with what is being composed in it.
    fn shown(&self) -> Rc<String> {
        let text = self.value.shared();
        self.composed.with(|composed| match composed {
            Some(composed) => {
                // Read only here, so that a caret that moves does not lay out the text again.
                let head = self.selected().head.index;
                let (before, after) = text.split_at(floor(&text, head));
                Rc::new([before, &composed.text, after].concat())
            }
            None => text,
        })
    }

    /// Where the caret is shown.
    fn shown_caret(&self) -> Caret {
        let head = self.selected().head;
        self.composed.with(|composed| match composed {
            Some(c) => {
                let end = c.active.as_ref().map_or(c.text.len(), |active| active.end);
                Caret::new(head.index + floor(&c.text, end))
            }
            None => head,
        })
    }

    fn shaped(
        &self,
        fonts: u64,
        shape: impl FnOnce(&str, TextStyle, f32) -> Rc<dyn TextLayout>,
    ) -> Rc<dyn TextLayout> {
        let text = self.shown();
        let width = self.width.get();
        let masked = self.masked.get();
        let kept = self.shaped.borrow();
        if let Some(kept) = kept.as_ref()
            && (Rc::ptr_eq(&kept.text, &text) || kept.text == text)
            && kept.width == width
            && kept.fonts == fonts
            && kept.masked == masked
        {
            return Rc::clone(&kept.layout);
        }
        drop(kept);
        let layout: Rc<dyn TextLayout> = if masked {
            Rc::new(Masked {
                dots: shape(&dots(&text), self.style, width),
                text: Rc::clone(&text),
            })
        } else {
            shape(&text, self.style, width)
        };
        self.shaped.replace(Some(Shaped {
            masked,
            text,
            width,
            fonts,
            layout: Rc::clone(&layout),
        }));
        layout
    }

    fn layout(&self, cx: &EventCx) -> Rc<dyn TextLayout> {
        self.shaped(cx.fonts(), |text, style, width| {
            cx.shape_text(text, style, width)
        })
    }

    /// The layout made in this update, for painting.
    fn ready(&self) -> Option<Rc<dyn TextLayout>> {
        let kept = self.shaped.borrow();
        kept.as_ref().map(|kept| Rc::clone(&kept.layout))
    }

    fn write(&self, text: String) {
        self.value.replace(text);
        self.known.replace(untracked(|| self.value.shared()));
        self.changes.set(self.changes.get() + 1);
        if let Some(changed) = &self.on_change {
            changed(&self.known.borrow().clone());
        }
    }

    /// Put `new` where `range` was, and the caret after it.
    fn replace(&self, cx: &EventCx, range: Range<usize>, new: &str, kind: Kind) {
        let start = range.start;
        self.change(cx, range, new, kind, |new_len| {
            Selection::caret(Caret {
                index: start + new_len,
                // By what was written, or by what is now after what was erased.
                after: new_len == 0,
            })
        });
    }

    fn change(
        &self,
        cx: &EventCx,
        range: Range<usize>,
        new: &str,
        kind: Kind,
        select: impl FnOnce(usize) -> Selection,
    ) {
        let mut text = self.value.with(String::clone);
        let range = floor(&text, range.start)..floor(&text, range.end);
        let Some(removed) = text.get(range.clone()).map(str::to_owned) else {
            return;
        };
        let new = if self.limit == usize::MAX {
            new
        } else {
            let kept = text.chars().count() - removed.chars().count();
            let room = self.limit.saturating_sub(kept);
            let cut = new.char_indices().nth(room).map_or(new.len(), |(i, _)| i);
            new.get(..cut).unwrap_or_default()
        };
        let before = self.selected();
        let after = select(new.len());
        self.column.set(None);
        self.by_input_method.set(false);
        if removed != new {
            text.replace_range(range.clone(), new);
            self.history.borrow_mut().push(Change {
                at: range.start,
                removed,
                inserted: new.to_owned(),
                before,
                after,
                kind,
                time: cx.now(),
            });
            self.write(text);
        }
        self.select(after);
    }

    /// Put something in place of what is selected.
    fn insert(&self, cx: &EventCx, new: &str, kind: Kind) {
        let single;
        let new = if self.many_lines() {
            new
        } else {
            single = new.replace(['\r', '\n'], " ");
            &single
        };
        self.replace(cx, self.selected().range(), new, kind);
    }

    fn step_history(&self, back: bool) {
        let mut text = self.value.with(String::clone);
        let selection = {
            let mut history = self.history.borrow_mut();
            if back {
                history.undo(&mut text)
            } else {
                history.redo(&mut text)
            }
        };
        if let Some(selection) = selection {
            self.column.set(None);
            self.by_input_method.set(false);
            self.write(text);
            self.select(selection);
        }
    }

    /// Stop composing, and tell the input method.
    fn drop_composed(&self, cx: &mut EventCx) {
        if untracked(|| self.composed.with(Option::is_some)) {
            self.composed.set(None);
            cx.drop_composition();
        }
    }
}

/// What a key asks of a text.
enum Order {
    Go(Motion),
    /// To the first when there is something selected, and otherwise like [`Self::Go`].
    Leave(Motion),
    Erase(Motion),
    SelectAll,
    Undo,
    Redo,
}

fn order(key: &Key, modifiers: Modifiers, apple: bool) -> Option<Order> {
    use Order::{Erase, Go, Leave, Redo, SelectAll, Undo};
    let Modifiers {
        shift,
        alt,
        command,
        control,
    } = modifiers;
    // Alt on a Mac and Ctrl elsewhere go by words. Cmd goes to the end of the row.
    let word = if apple {
        alt || control
    } else {
        command || alt
    };
    let far = apple && command;
    Some(match key {
        Key::Left if far => Go(Motion::RowLeft),
        Key::Right if far => Go(Motion::RowRight),
        Key::Left if word => Go(Motion::WordLeft),
        Key::Right if word => Go(Motion::WordRight),
        Key::Left if !shift => Leave(Motion::Left),
        Key::Right if !shift => Leave(Motion::Right),
        Key::Left => Go(Motion::Left),
        Key::Right => Go(Motion::Right),
        Key::Up if command => Go(Motion::Start),
        Key::Down if command => Go(Motion::End),
        Key::Up => Go(Motion::Up),
        Key::Down => Go(Motion::Down),
        Key::Home if command && !apple => Go(Motion::Start),
        Key::End if command && !apple => Go(Motion::End),
        Key::Home => Go(Motion::RowStart),
        Key::End => Go(Motion::RowEnd),
        Key::Backspace if far => Erase(Motion::ParagraphStart),
        Key::Backspace if word => Erase(Motion::WordBack),
        Key::Backspace => Erase(Motion::Erase),
        Key::Delete if far => Erase(Motion::ParagraphEnd),
        Key::Delete if word => Erase(Motion::WordForward),
        Key::Delete => Erase(Motion::Forward),
        Key::Character(c) => match (c.to_ascii_lowercase(), command) {
            ('a', true) if !shift => SelectAll,
            ('z', true) if shift => Redo,
            ('z', true) => Undo,
            ('y', true) if !shift => Redo,
            // What every text of a Mac knows from Emacs.
            ('a', false) if apple && control => Go(Motion::RowStart),
            ('e', false) if apple && control => Go(Motion::RowEnd),
            ('b', false) if apple && control => Go(Motion::Back),
            ('f', false) if apple && control => Go(Motion::Forward),
            ('p', false) if apple && control => Go(Motion::Up),
            ('n', false) if apple && control => Go(Motion::Down),
            ('h', false) if apple && control => Erase(Motion::Erase),
            ('d', false) if apple && control => Erase(Motion::Forward),
            ('k', false) if apple && control => Erase(Motion::ParagraphEnd),
            _ => return None,
        },
        _ => return None,
    })
}

struct Field {
    autofocus: bool,
    edit: Rc<Edit>,
    state: PressState,
    label: Prop<Rc<str>>,
    hint: Prop<Rc<str>>,
    padding: Point,
    rows: usize,
    read_only: Prop<bool>,
    on_submit: Option<Box<dyn Fn()>>,
    on_blur: Option<Box<dyn Fn()>>,
    drag: Option<Drag>,
    click: Option<Click>,
    /// A finger that is down and has not scrolled.
    finger: bool,
    size: Size,
}

impl Field {
    fn can_write(&self) -> bool {
        !untracked(|| self.read_only.get())
    }

    /// The caret in the field, given the layout of what is shown.
    fn caret(&self, layout: &dyn TextLayout) -> Rect {
        let at = layout.caret_rect(self.edit.shown_caret());
        at.translate(self.edit.origin())
    }

    /// Show the caret from now, and have what the field is in show it too.
    fn moved(&self, cx: &mut EventCx) {
        self.edit.lit.set(true);
        self.blink(cx);
        let part = self.caret(&*self.edit.layout(cx));
        // Sideways it is the field that scrolls.
        let (left, right) = (0.0, cx.size().width);
        cx.reveal(Rect::new(left, part.min.y, right, part.max.y));
    }

    fn blink(&self, cx: &mut EventCx) {
        if let Some(blink) = cx.blink()
            && untracked(|| self.edit.focused.get())
        {
            let on = untracked(|| self.edit.lit.get());
            cx.request_frame_in(if on { blink.on } else { blink.off });
        } else {
            cx.forget_frame();
        }
    }

    fn unit_at(layout: &dyn TextLayout, unit: Unit, caret: Caret) -> Selection {
        let range = match unit {
            Unit::Character => return Selection::caret(caret),
            Unit::Word => layout.word(caret.index),
            Unit::Paragraph => layout.paragraph(caret.index),
        };
        if range.is_empty() {
            return Selection::caret(caret);
        }
        Selection::new(range.start, range.end)
    }

    /// From what the press selected to what is at `caret`, whole.
    fn extend(layout: &dyn TextLayout, unit: Unit, from: Selection, caret: Caret) -> Selection {
        let there = match unit {
            Unit::Character => Selection::caret(caret),
            _ => Self::unit_at(layout, unit, caret),
        };
        let anchor = from.range();
        let (start, end) = if there.head.index < there.anchor.index {
            (there.head, there.anchor)
        } else {
            (there.anchor, there.head)
        };
        if anchor.is_empty() {
            Selection {
                anchor: from.anchor,
                head: if caret.index < anchor.start {
                    start
                } else {
                    end
                },
            }
        } else if caret.index < anchor.start {
            Selection {
                anchor: Caret::new(anchor.end),
                head: start,
            }
        } else if caret.index > anchor.end {
            Selection {
                anchor: Caret::new(anchor.start),
                head: end,
            }
        } else {
            Selection::new(anchor.start, anchor.end)
        }
    }

    fn press(&mut self, cx: &mut EventCx, pointer: &Pointer) {
        let edit = Rc::clone(&self.edit);
        edit.drop_composed(cx);
        let layout = edit.layout(cx);
        let caret = layout.caret_at(pointer.position - edit.origin());
        let now = cx.now().unwrap_or(f64::NEG_INFINITY);
        let again = self.click.as_ref().filter(|c| {
            let moved = pointer.position - c.at;
            now - c.time <= CLICK_TIME
                && moved.x.abs() <= CLICK_REACH
                && moved.y.abs() <= CLICK_REACH
        });
        let unit = match again.map(|c| c.unit) {
            None | Some(Unit::Paragraph) => Unit::Character,
            Some(Unit::Character) => Unit::Word,
            Some(Unit::Word) => Unit::Paragraph,
        };
        self.click = Some(Click {
            time: now,
            at: pointer.position,
            unit,
        });
        let before = edit.selected();
        let (unit, anchor) = if pointer.modifiers.shift {
            // The word that was double clicked stays whole.
            let kept = (self.drag.take())
                .filter(|d| !d.anchor.is_empty() && d.holds(&edit))
                .map(|d| d.anchor);
            (
                unit,
                kept.unwrap_or_else(|| Selection::caret(before.anchor)),
            )
        } else {
            (unit, Self::unit_at(&*layout, unit, caret))
        };
        let made = Self::extend(&*layout, unit, anchor, caret);
        self.drag = Some(Drag {
            unit,
            anchor,
            made,
            changes: edit.changes.get(),
        });
        edit.column.set(None);
        edit.select(made);
        self.moved(cx);
    }

    fn key(&self, cx: &mut EventCx, key: &Key, modifiers: Modifiers) -> bool {
        let edit = &self.edit;
        if untracked(|| edit.composed.with(Option::is_some)) {
            // Keys are the input method's while it composes; those it leaves would act on the text around it.
            return true;
        }
        if *key == Key::Enter {
            if edit.many_lines() && self.can_write() {
                edit.insert(cx, "\n", Kind::Typed);
                self.moved(cx);
                return true;
            }
            return self.on_submit.as_ref().is_some_and(|submit| {
                submit();
                true
            });
        }
        // What it writes comes as a text, and nothing else may take it for a press.
        let plain = !modifiers.command && !modifiers.control;
        if plain && matches!(key, Key::Space | Key::Character(_)) {
            return true;
        }
        let Some(order) = order(key, modifiers, cx.has_apple_keys()) else {
            return false;
        };
        let before = edit.selected();
        let layout = edit.layout(cx);
        let go = |motion| layout.go(before.head, motion, edit.column.get());
        match order {
            Order::Leave(motion) if !before.is_empty() => {
                let [left, right] = layout.sides(before);
                let to = if motion == Motion::Left { left } else { right };
                edit.column.set(None);
                edit.select(Selection::caret(to));
            }
            // In one line they are for whatever the field is in, such as the list it searches.
            Order::Go(Motion::Up | Motion::Down) if !edit.many_lines() => return false,
            Order::Go(motion) | Order::Leave(motion) => {
                let (head, column) = go(motion);
                edit.column.set(column);
                edit.select(Selection {
                    anchor: if modifiers.shift { before.anchor } else { head },
                    head,
                });
            }
            Order::SelectAll => {
                edit.column.set(None);
                let end = edit.value.with(String::len);
                edit.select(Selection::new(0, end));
            }
            Order::Erase(_) | Order::Undo | Order::Redo if !self.can_write() => return true,
            Order::Erase(motion) => {
                let range = if before.is_empty() {
                    let (mut to, _) = go(motion);
                    if to.index == before.head.index {
                        // At the start or the end of its line already: the end of line goes.
                        to = match motion {
                            Motion::ParagraphStart => go(Motion::Erase).0,
                            Motion::ParagraphEnd => go(Motion::Forward).0,
                            _ => to,
                        };
                    }
                    Selection {
                        anchor: before.head,
                        head: to,
                    }
                    .range()
                } else {
                    before.range()
                };
                edit.replace(cx, range, "", Kind::Erased);
            }
            Order::Undo => edit.step_history(true),
            Order::Redo => edit.step_history(false),
        }
        self.moved(cx);
        true
    }

    fn ime(&self, cx: &mut EventCx, ime: &Ime) {
        let edit = &self.edit;
        let composing = untracked(|| edit.composed.with(Option::is_some));
        // Some say this when nothing is composed, and it may not touch what is selected.
        let nothing =
            matches!(ime, Ime::Compose { text, .. } | Ime::Commit(text) if text.is_empty());
        let end_of_line = |text: &str| matches!(text, "\n" | "\r");
        if nothing && !composing {
            return;
        }
        match ime {
            Ime::Compose { text, .. } | Ime::Commit(text) if end_of_line(text) => return,
            Ime::Compose { text, active } => {
                if !edit.selected().is_empty() {
                    edit.insert(cx, "", Kind::Whole);
                }
                let fits = |r: &Range<usize>| text.get(r.clone()).is_some();
                edit.composed.set((!text.is_empty()).then(|| Composed {
                    text: text.clone(),
                    active: active.clone().filter(fits),
                }));
            }
            Ime::Commit(text) => {
                edit.composed.set(None);
                if !text.is_empty() {
                    edit.insert(cx, text, Kind::Typed);
                    edit.by_input_method.set(true);
                }
            }
            Ime::DeleteAround { before, after } => {
                let old = edit.selected();
                let range = old.range();
                let text = edit.value.shared();
                // A character of which it asks only a part stays.
                let from = range.start.saturating_sub(*before);
                let start = (from..range.start).find(|i| text.is_char_boundary(*i));
                let start = start.unwrap_or(range.start);
                let end = floor(&text, range.end.saturating_add(*after));
                let kept = text.get(range.clone()).unwrap_or_default();
                let shift = |c: Caret| Caret {
                    index: c.index.saturating_sub(range.start - start),
                    ..c
                };
                edit.change(cx, start..end, kept, Kind::Whole, |_| Selection {
                    anchor: shift(old.anchor),
                    head: shift(old.head),
                });
                edit.by_input_method.set(true);
            }
        }
        self.moved(cx);
    }

    fn copy(&self, cx: &mut EventCx) -> bool {
        if untracked(|| self.edit.masked.get()) {
            return false;
        }
        let range = self.edit.selected().range();
        let text = self
            .edit
            .value
            .with(|v| v.get(range).unwrap_or_default().to_owned());
        let some = !text.is_empty();
        if some {
            cx.copy(text);
        }
        some
    }
}

impl Widget for Field {
    fn takes_focus(&self) -> bool {
        self.autofocus
    }

    fn layout(&mut self, cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        let edit = &self.edit;
        let room = constraints.shrink(self.padding.x, self.padding.y);
        let width = if room.max.width.is_finite() {
            room.max.width
        } else {
            USUAL_WIDTH.max(room.min.width)
        };
        let inside = Constraints {
            min: Size::new(width, 0.0),
            max: Size::new(width, f32::INFINITY),
        };
        let text = cx.layout_child(1, inside);
        let row = edit
            .ready()
            .map_or(0.0, |l| l.caret_rect(Caret::default()).height());
        let height = text.height.max(row * self.rows as f32);
        let whole = Size::new(width + 2.0 * self.padding.x, height + 2.0 * self.padding.y);
        let size = constraints.constrain(whole);
        // One line is in the middle of a field that is higher than it.
        let extra = if edit.many_lines() {
            0.0
        } else {
            (size.height - whole.height) / 2.0
        };
        let corner = Point::new(self.padding.x, self.padding.y + extra);
        cx.place_child(1, corner);
        edit.corner.set(corner);
        cx.layout_child(0, Constraints::tight(size));
        cx.place_child(0, Point::ZERO);
        self.size = size;
        size
    }

    fn event(&mut self, cx: &mut EventCx, event: &Event) -> bool {
        self.edit.sync();
        match event {
            Event::PointerDown { pointer, button } => {
                match button {
                    Button::Primary if pointer.kind == PointerKind::Touch => {
                        self.finger = true;
                        cx.capture_press();
                    }
                    Button::Primary => {
                        self.state.pressed.set(true);
                        cx.capture_pointer();
                        self.press(cx, pointer);
                    }
                    Button::Secondary => {
                        // A menu for it is about what is selected, or about where the press was.
                        let layout = self.edit.layout(cx);
                        let at = layout.caret_at(pointer.position - self.edit.origin());
                        let range = self.edit.selected().range();
                        if !(range.start..=range.end).contains(&at.index) || range.is_empty() {
                            self.edit.drop_composed(cx);
                            self.edit.select(Selection::caret(at));
                            self.moved(cx);
                        }
                        return false;
                    }
                    Button::Middle => return false,
                }
                true
            }
            Event::PointerMove(pointer) => {
                if untracked(|| self.state.pressed.get())
                    && let Some(drag) = &mut self.drag
                {
                    // A drag is not the first half of a double click.
                    let near = |c: &Click| {
                        let moved = pointer.position - c.at;
                        moved.x.abs() <= CLICK_REACH && moved.y.abs() <= CLICK_REACH
                    };
                    self.click = self.click.take().filter(near);
                    let edit = &self.edit;
                    let layout = edit.layout(cx);
                    let caret = layout.caret_at(pointer.position - edit.origin());
                    if !drag.holds(edit) {
                        // Something else wrote or selected meanwhile: go on from where that left the anchor.
                        drag.anchor = Selection::caret(edit.selected().anchor);
                        drag.changes = edit.changes.get();
                    }
                    let to = Self::extend(&*layout, drag.unit, drag.anchor, caret);
                    drag.made = to;
                    if to != edit.selected() {
                        edit.select(to);
                        self.moved(cx);
                    }
                }
                true
            }
            Event::PointerUp {
                pointer,
                button: Button::Primary,
            } => {
                if core::mem::take(&mut self.finger) {
                    self.press(cx, pointer);
                }
                self.state.pressed.set(false);
                true
            }
            Event::PointerCancel => {
                self.finger = false;
                self.state.pressed.set(false);
                true
            }
            Event::PointerEnter | Event::PointerLeave => {
                self.state.hovered.set(*event == Event::PointerEnter);
                true
            }
            Event::Focus(focused) => {
                self.edit.focused.set(*focused);
                if *focused {
                    self.edit.lit.set(true);
                } else {
                    self.edit.composed.set(None);
                }
                self.blink(cx);
                if !*focused && let Some(left) = &self.on_blur {
                    left();
                }
                true
            }
            Event::Frame(_) => {
                let edit = &self.edit;
                let on = cx.blink().is_none() || !untracked(|| edit.lit.get());
                edit.lit.set(on);
                self.blink(cx);
                true
            }
            Event::Key { key, modifiers } => self.key(cx, key, *modifiers),
            Event::Text(text) => {
                if self.can_write() && !text.is_empty() && !matches!(text.as_str(), "\n" | "\r") {
                    self.edit.drop_composed(cx);
                    self.edit.insert(cx, text, Kind::Typed);
                    self.moved(cx);
                }
                true
            }
            Event::Ime(ime) => {
                if self.can_write() {
                    self.ime(cx, ime);
                }
                true
            }
            Event::Copy => self.copy(cx),
            Event::Cut => {
                if self.copy(cx) && self.can_write() {
                    self.edit.insert(cx, "", Kind::Whole);
                    self.moved(cx);
                }
                true
            }
            Event::Paste(text) => {
                if self.can_write() && !text.is_empty() {
                    self.edit.drop_composed(cx);
                    self.edit.insert(cx, text, Kind::Whole);
                    self.moved(cx);
                }
                true
            }
            Event::SetText(text) => {
                if self.can_write() {
                    self.edit.drop_composed(cx);
                    self.edit
                        .selection
                        .set(Selection::new(0, self.edit.value.with(String::len)));
                    self.edit.insert(cx, text, Kind::Whole);
                    self.moved(cx);
                }
                true
            }
            Event::Select(selection) => {
                self.edit.drop_composed(cx);
                self.edit.column.set(None);
                let masked = untracked(|| self.edit.masked.get());
                let to = self.edit.value.with(|text| {
                    // Of a masked field, others know only the dots.
                    let selection = if masked {
                        Selection {
                            anchor: revealed_caret(text, selection.anchor),
                            head: revealed_caret(text, selection.head),
                        }
                    } else {
                        *selection
                    };
                    selection.within(text)
                });
                self.edit.select(to);
                self.moved(cx);
                true
            }
            _ => false,
        }
    }

    fn semantics(&self) -> Option<Semantics> {
        let mut semantics = Semantics::new(if self.edit.many_lines() {
            Role::TextArea
        } else if self.edit.masked.get() {
            Role::PasswordField
        } else {
            Role::TextField
        });
        let label = Some(self.label.get()).filter(|l| !l.is_empty());
        let label = label.or_else(|| Some(self.hint.get()).filter(|h| !h.is_empty()));
        semantics.label = label.map(|l| l.to_string());
        let value = self.edit.value.get();
        semantics.value = Some(if self.edit.masked.get() {
            dots(&value)
        } else {
            value
        });
        semantics.read_only = self.read_only.get();
        Some(semantics)
    }

    fn focusable(&self) -> bool {
        true
    }

    fn cursor(&self) -> Option<Cursor> {
        Some(Cursor::Text)
    }

    fn text_input(&self) -> Option<TextInput> {
        let layout = self.edit.ready()?;
        let selection = self.edit.selected();
        let shown = self.edit.shown_caret();
        let composing = self.edit.composed.with(Option::is_some);
        let caret = self.caret(&*layout);
        let mut text = self.edit.value.shared();
        let mut layout = layout;
        let mut chosen = selection;
        let mut shown_selection = if composing {
            Selection::caret(shown)
        } else {
            selection
        };
        if self.edit.masked.get() {
            // What the host is told is the dots and places in them.
            let within = |s: Selection, of: &str| Selection {
                anchor: hidden_caret(of, s.anchor),
                head: hidden_caret(of, s.head),
            };
            chosen = within(chosen, &text);
            shown_selection = within(shown_selection, &self.edit.shown());
            text = Rc::new(dots(&text));
            if let Some(masked) = layout.as_any().downcast_ref::<Masked>() {
                layout = Rc::clone(&masked.dots);
            }
        }
        Some(TextInput {
            id: None,
            bounds: Rect::from_size(Point::ZERO, self.size),
            origin: self.edit.origin(),
            caret,
            text,
            selection: chosen,
            layout,
            shown_selection,
            read_only: self.read_only.get(),
            by_input_method: self.edit.by_input_method.get(),
        })
    }
}

/// The part of a field that is seen. It scrolls sideways to where the caret is.
struct Window {
    edit: Rc<Edit>,
    caret_width: f32,
}

impl Widget for Window {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        let edit = &self.edit;
        edit.value.with(|_| ());
        edit.sync();
        let width = constraints.max.width;
        let view = (width - self.caret_width).max(1.0);
        edit.width.set(if edit.many_lines() {
            view
        } else {
            f32::INFINITY
        });
        let text = cx.layout_child(0, Constraints::loose(constraints.max));
        let mut scroll = 0.0;
        if !edit.many_lines()
            && let Some(layout) = edit.ready()
        {
            let caret = layout.caret_rect(edit.shown_caret()).min.x;
            scroll = edit.scroll.get().min(caret).max(caret - view);
            scroll = scroll.clamp(0.0, (layout.size().width - view).max(0.0));
        }
        edit.scroll.set(scroll);
        let before = Point::new(-scroll, 0.0);
        cx.place_child(0, before);
        cx.layout_child(1, Constraints::tight(text));
        cx.place_child(1, before);
        Size::new(width, text.height)
    }

    fn clips(&self) -> bool {
        true
    }
}

/// The text and what is behind it.
struct Written {
    edit: Rc<Edit>,
    hint: Prop<Rc<str>>,
    /// The hint of a field of many lines while it shows: as many as it needs.
    hinted: Option<Rc<dyn TextLayout>>,
    colors: Rc<Prop<FieldColors>>,
    /// Apart, so that a caret that moves with nothing selected paints only itself.
    selected: Memo<Range<usize>>,
}

impl Widget for Written {
    fn layout(&mut self, cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        let edit = &self.edit;
        let layout = edit.shaped(cx.fonts(), |text, style, width| {
            cx.shape_text(text, style, width)
        });
        let size = layout.size();
        self.hinted = (edit.many_lines() && edit.shown().is_empty())
            .then(|| cx.shape_text(&self.hint.get(), edit.style, constraints.max.width));
        let hint = self.hinted.as_ref().map_or(0.0, |hint| hint.size().height);
        Size::new(size.width.max(constraints.max.width), size.height.max(hint))
    }

    fn paint(&self, painter: &mut Painter, size: Size) {
        let edit = &self.edit;
        let colors = self.colors.get();
        let shown = edit.shown();
        let Some(layout) = edit.ready() else {
            return;
        };
        if shown.is_empty() {
            if let Some(hint) = &self.hinted {
                painter.push(Command::Shaped {
                    at: Point::ZERO,
                    layout: Rc::clone(hint),
                    color: colors.hint,
                });
            } else {
                let rect = Rect::from_size(Point::ZERO, size);
                painter.text(rect, self.hint.get(), edit.style, colors.hint);
            }
        }
        for rect in layout.rects(self.selected.get()) {
            painter.fill(rect, 0.0, colors.selection);
        }
        let chosen = self.selected.get();
        write(painter, &layout, colors, chosen);
        let Some(composed) = edit.composed.get() else {
            return;
        };
        let start = edit.selected().head.index;
        let mut underline = |range: Range<usize>, width: f32| {
            for rect in layout.rects(start + range.start..start + range.end) {
                let y = rect.max.y - width / 2.0;
                let line = [Point::new(rect.min.x, y), Point::new(rect.max.x, y)];
                let color = colors.text;
                painter.line(line, Stroke { width, color });
            }
        };
        underline(0..composed.text.len(), 1.0);
        if let Some(active) = composed.active {
            underline(active, 2.0);
        }
    }
}

/// The text, with what is chosen of it in its own colour where it has one.
///
/// The two never cover each other: one letter drawn over another of a second colour gets darker edges.
fn write(
    painter: &mut Painter,
    layout: &Rc<dyn TextLayout>,
    colors: FieldColors,
    chosen: Range<usize>,
) {
    let shaped = |color| Command::Shaped {
        at: Point::ZERO,
        layout: Rc::clone(layout),
        color,
    };
    let mut rects = match colors.selected_text {
        Some(_) => layout.rects(chosen),
        None => Vec::new(),
    };
    let Some(selected_text) = colors.selected_text.filter(|_| !rects.is_empty()) else {
        painter.push(shaped(colors.text));
        return;
    };
    // Further than any text reaches.
    const FAR: f32 = 1.0e6;
    rects.sort_by(|a, b| {
        (a.min.y, a.min.x)
            .partial_cmp(&(b.min.y, b.min.x))
            .unwrap_or(Ordering::Equal)
    });
    let plain = |painter: &mut Painter, to: Rect| {
        if to.max.x > to.min.x && to.max.y > to.min.y {
            painter.clipped(to, |painter| painter.push(shaped(colors.text)));
        }
    };
    let mut above = -FAR;
    for row in rects.chunk_by(|a, b| a.min.y == b.min.y) {
        let Some(first) = row.first() else { continue };
        plain(painter, Rect::new(-FAR, above, FAR, first.min.y));
        let mut left = -FAR;
        for rect in row {
            plain(
                painter,
                Rect::new(left, first.min.y, rect.min.x, first.max.y),
            );
            left = rect.max.x;
        }
        plain(painter, Rect::new(left, first.min.y, FAR, first.max.y));
        above = first.max.y;
    }
    plain(painter, Rect::new(-FAR, above, FAR, FAR));
    for rect in rects {
        painter.clipped(rect, |painter| painter.push(shaped(selected_text)));
    }
}

struct CaretMark {
    edit: Rc<Edit>,
    colors: Rc<Prop<FieldColors>>,
    width: f32,
}

impl Widget for CaretMark {
    fn layout(&mut self, _cx: &mut LayoutCx<'_>, constraints: Constraints) -> Size {
        constraints.min
    }

    fn paint(&self, painter: &mut Painter, _size: Size) {
        let edit = &self.edit;
        if !edit.focused.get() || !edit.lit.get() {
            return;
        }
        // Its place depends on the text too, also when its index does not change.
        edit.shown();
        if let Some(layout) = edit.ready() {
            let at = layout.caret_rect(edit.shown_caret());
            let rect = Rect::new(at.min.x, at.min.y, at.min.x + self.width, at.max.y);
            painter.fill(rect, 0.0, self.colors.get().caret);
        }
    }
}

/// A text that can be written, over a signal. Whoever sets the signal changes the text, and the field can
/// take that back like anything else.
///
/// ```
/// use nodui_kit_core::{field::TextField, reactive::Signal};
///
/// let name = Signal::new(String::new());
/// let view = TextField::new(name.clone()).label("Name").hint("As in your papers").view();
/// ```
pub struct TextField {
    value: Signal<String>,
    selection: Option<Signal<Selection>>,
    label: Prop<Rc<str>>,
    hint: Prop<Rc<str>>,
    style: TextStyle,
    colors: Prop<FieldColors>,
    caret_width: f32,
    padding: Point,
    rows: usize,
    limit: usize,
    read_only: Prop<bool>,
    masked: Prop<bool>,
    on_submit: Option<Box<dyn Fn()>>,
    autofocus: bool,
    on_change: Option<Box<dyn Fn(&str)>>,
    on_blur: Option<Box<dyn Fn()>>,
}

impl TextField {
    /// One line over `value`.
    pub fn new(value: Signal<String>) -> Self {
        Self {
            value,
            selection: None,
            label: Prop::Fixed("".into()),
            hint: Prop::Fixed("".into()),
            style: TextStyle::default().one_line(),
            colors: Prop::Fixed(FieldColors::default()),
            caret_width: 2.0,
            padding: Point::ZERO,
            rows: 1,
            limit: usize::MAX,
            read_only: Prop::Fixed(false),
            masked: Prop::Fixed(false),
            on_submit: None,
            on_change: None,
            on_blur: None,
            autofocus: false,
        }
    }

    /// Take the keyboard when it appears, with everything chosen so that typing replaces it.
    pub fn autofocus(mut self) -> Self {
        self.autofocus = true;
        self
    }

    /// Lines without limit, wrapped at the width of the field, which is at least `rows` high and as high as
    /// its text. In a [`scroll`](crate::view::scroll), the caret stays in view.
    pub fn many_lines(mut self, rows: usize) -> Self {
        self.rows = rows.clamp(1, 10_000);
        self.style.wrap = Wrap::Words;
        self
    }

    /// Its name for those who cannot see it. Without one, it is the hint.
    pub fn label<M>(mut self, label: impl IntoProp<Rc<str>, M>) -> Self {
        self.label = label.into_prop();
        self
    }

    /// Shown while there is nothing written.
    pub fn hint<M>(mut self, hint: impl IntoProp<Rc<str>, M>) -> Self {
        self.hint = hint.into_prop();
        self
    }

    /// The size and the face. How it wraps is not the style's to say here.
    pub fn style(mut self, style: TextStyle) -> Self {
        self.style = TextStyle {
            wrap: self.style.wrap,
            ..style
        };
        self
    }

    pub fn colors<M>(mut self, colors: impl IntoProp<FieldColors, M>) -> Self {
        self.colors = colors.into_prop();
        self
    }

    pub fn caret_width(mut self, width: f32) -> Self {
        self.caret_width = if width.is_finite() {
            width.max(0.0)
        } else {
            0.0
        };
        self
    }

    /// Space around the text, on each side of each axis. A press there is a press on the text.
    pub fn padding(mut self, padding: Point) -> Self {
        self.padding = Point::new(padding.x.max(0.0), padding.y.max(0.0));
        self
    }

    /// Characters that fit. What is written past them is dropped.
    pub fn limit(mut self, characters: usize) -> Self {
        self.limit = characters;
        self
    }

    /// Whether it can only be read, selected and copied.
    pub fn read_only<M>(mut self, when: impl IntoProp<bool, M>) -> Self {
        self.read_only = when.into_prop();
        self
    }

    /// Show a dot for each character, as for a password. What it holds can't be copied or cut, and
    /// those who can't see it are told only the dots.
    pub fn masked<M>(mut self, when: impl IntoProp<bool, M>) -> Self {
        self.masked = when.into_prop();
        self
    }

    /// Follow and set what is selected with this signal.
    pub fn selection(mut self, selection: Signal<Selection>) -> Self {
        self.selection = Some(selection);
        self
    }

    /// What Enter does in one line.
    pub fn on_submit(mut self, submit: impl Fn() + 'static) -> Self {
        self.on_submit = Some(Box::new(submit));
        self
    }

    /// Told the text each time it is changed here, not when the signal is set from outside.
    pub fn on_change(mut self, changed: impl Fn(&str) + 'static) -> Self {
        self.on_change = Some(Box::new(changed));
        self
    }

    /// Told when the field loses the keyboard.
    pub fn on_blur(mut self, left: impl Fn() + 'static) -> Self {
        self.on_blur = Some(Box::new(left));
        self
    }

    pub fn view(self) -> View {
        self.view_with(|_| empty())
    }

    /// The field with `look` behind it, as large as the field, drawn from its state.
    pub fn view_with(self, look: impl FnOnce(PressState) -> View) -> View {
        let length = untracked(|| self.value.with(String::len));
        let focused = Signal::new(false);
        let selection = self
            .selection
            .unwrap_or_else(|| Signal::new(Selection::at(length)));
        if self.autofocus {
            selection.set(Selection::new(0, length));
        }
        let edit = Rc::new(Edit {
            known: RefCell::new(untracked(|| self.value.shared())),
            chosen: Cell::new(untracked(|| selection.get())),
            changes: Cell::new(0),
            value: self.value,
            selection,
            composed: Signal::new(None),
            history: RefCell::default(),
            shaped: RefCell::default(),
            column: Cell::new(None),
            width: Cell::new(f32::INFINITY),
            corner: Cell::new(Point::ZERO),
            scroll: Cell::new(0.0),
            focused: focused.clone(),
            lit: Signal::new(true),
            by_input_method: Cell::new(false),
            style: self.style,
            limit: self.limit,
            masked: self.masked,
            on_change: self.on_change,
        });
        let state = PressState {
            hovered: Signal::new(false),
            pressed: Signal::new(false),
            marked: focused.clone(),
            focused,
        };
        let colors = Rc::new(self.colors);
        // The same for the reader and for the paint.
        let hint = Rc::new(self.hint);
        let shown_hint = Rc::clone(&hint);
        let written = Written {
            hint: Prop::Live(Box::new(move || shown_hint.get())),
            hinted: None,
            colors: Rc::clone(&colors),
            selected: Memo::new({
                let edit = Rc::clone(&edit);
                move || {
                    let range = edit.selected().range();
                    // Without the keyboard, what is selected is kept but not shown.
                    if range.is_empty() || !edit.focused.get() {
                        0..0
                    } else {
                        range
                    }
                }
            }),
            edit: Rc::clone(&edit),
        };
        let caret = CaretMark {
            edit: Rc::clone(&edit),
            colors,
            width: self.caret_width,
        };
        let window = Window {
            edit: Rc::clone(&edit),
            caret_width: self.caret_width,
        };
        let parts = vec![View::new(written, vec![]), View::new(caret, vec![])];
        let widget = Field {
            edit,
            state: state.clone(),
            label: self.label,
            hint: Prop::Live(Box::new(move || hint.get())),
            padding: self.padding,
            rows: self.rows,
            read_only: self.read_only,
            on_submit: self.on_submit,
            on_blur: self.on_blur,
            autofocus: self.autofocus,
            drag: None,
            click: None,
            finger: false,
            size: Size::ZERO,
        };
        View::new(widget, vec![look(state), View::new(window, parts)])
    }
}
