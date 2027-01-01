# nodui-controls

The controls of an app, made on the core of Nodui ([`nodui-kit-core`](../nodui-kit-core)) and shown inside egui panels:
buttons, check boxes, fields, numbers, lists to choose from, menus, sliders, dials, colours, dialogs and places that scroll.

```rust
use nodui_controls::{Controls as _, Field, Number};

fn panel(ui: &mut egui::Ui, name: &mut String, size: &mut f32, on: &mut bool) {
    ui.add(Field::line(name).hint_text("Name"));
    ui.add(Number::new(size).suffix(" px"));
    ui.check(on, "Visible");
    if ui.press("Apply").clicked() { /* … */ }
}
```

They follow the `egui::Style` of the app. What that has no word for (the accent, the disc that closes a dialog, the
words in the app's language) is told once with `Look::set`.

Made for Toma, Nodalia's video editor, and used by the other apps of Nodalia.
