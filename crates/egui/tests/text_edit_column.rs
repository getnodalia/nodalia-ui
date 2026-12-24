//! Up and down keep to the column they started from, and the mouse starts another one.

use egui::{Context, Event, Id, Key, Modifiers, Pos2, RawInput, TextEdit, pos2};

const TEXT: &str = "iiiiiiiiii\ni\niiiiiiiiii";

struct Field {
    ctx: Context,
    text: String,
    time: f64,
    corner: Pos2,
    /// Of the middle of each place in the first row.
    columns: Vec<f32>,
    row: f32,
}

impl Field {
    fn new() -> Self {
        let mut this = Self {
            ctx: Context::default(),
            text: TEXT.to_owned(),
            time: 0.0,
            corner: Pos2::ZERO,
            columns: Vec::new(),
            row: 0.0,
        };
        this.frame(vec![]);
        this.frame(vec![]);
        this
    }

    /// Where the caret is after the events, in chars.
    fn frame(&mut self, events: Vec<Event>) -> usize {
        self.time += 1.0;
        let input = RawInput {
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let id = Id::unique("column");
        let mut caret = 0;
        self.ctx
            .run_ui(input, |ui| {
                ui.memory_mut(|memory| memory.request_focus(id));
                let output = TextEdit::multiline(&mut self.text).id(id).show(ui);
                self.corner = output.galley_pos;
                self.row = output.galley.rows[0].height();
                self.columns = (0..=10)
                    .map(|i| output.galley.pos_from_cursor(egui::text::CCursor::new(i)))
                    .map(|rect| rect.center().x)
                    .collect();
                let range = output.state.cursor.char_range().unwrap_or_default();
                caret = range.primary.index.0;
            })
            .textures_delta
            .clear();
        caret
    }

    fn key(&mut self, key: Key) -> usize {
        self.frame(vec![Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }])
    }

    fn press(&mut self, column: usize, row: f32, pressed: bool, modifiers: Modifiers) -> usize {
        let pos = self.corner + pos2(self.columns[column], self.row * (row + 0.5)).to_vec2();
        self.frame(vec![
            Event::ModifiersChanged(modifiers),
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers,
            },
        ])
    }

    /// Down from the eighth place of the first row, to the end of the short one.
    fn go_down(&mut self) {
        self.press(8, 0.0, true, Modifiers::NONE);
        assert_eq!(
            self.press(8, 0.0, false, Modifiers::NONE),
            8,
            "the place that was pressed"
        );
        assert_eq!(self.key(Key::ArrowDown), 12, "end of the short line");
    }
}

#[test]
fn a_shift_click_starts_another_column() {
    let mut field = Field::new();
    field.go_down();
    assert_eq!(field.press(2, 0.0, true, Modifiers::SHIFT), 2);
    field.press(2, 0.0, false, Modifiers::SHIFT);
    field.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    field.key(Key::ArrowDown);
    assert_eq!(field.key(Key::ArrowDown), 13 + 2);
}

#[test]
fn a_drag_starts_another_column() {
    let mut field = Field::new();
    field.go_down();
    field.press(0, 1.0, true, Modifiers::SHIFT);
    // What a drag leaves is where it ends.
    let to = field.corner + pos2(field.columns[9], field.row * 0.5).to_vec2();
    assert_eq!(field.frame(vec![Event::PointerMoved(to)]), 9);
    field.press(9, 0.0, false, Modifiers::NONE);
    field.key(Key::ArrowDown);
    assert_eq!(field.key(Key::ArrowDown), 13 + 9);
}

#[test]
fn up_and_down_still_keep_to_theirs() {
    let mut field = Field::new();
    field.go_down();
    assert_eq!(field.key(Key::ArrowDown), 13 + 8);
}
