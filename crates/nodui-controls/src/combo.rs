//! A button that says what is chosen and opens the list to choose another.

use super::button::{Look, Setup, room, show, words};
use super::{color, family};
use crate::look::{Way, chevron};
use egui::{Color32, Id, InnerResponse, Popup, TextWrapMode, Ui, WidgetText, vec2};
use std::rc::Rc;

/// A list to choose one thing from.
pub struct Combo {
    salt: Id,
    chosen: WidgetText,
    width: Option<f32>,
    height: Option<f32>,
    cut: bool,
}

impl Combo {
    /// One whose id is its own in the place it goes in.
    pub fn new(salt: impl core::hash::Hash + core::fmt::Debug) -> Self {
        Self {
            salt: Id::unique(salt),
            chosen: WidgetText::default(),
            width: None,
            height: None,
            cut: false,
        }
    }

    pub fn selected_text(mut self, chosen: impl Into<WidgetText>) -> Self {
        self.chosen = chosen.into();
        self
    }

    /// The least it is wide.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// The most that its list is high.
    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(height);
        self
    }

    /// No wider than `width`, whatever it says.
    pub fn truncate(mut self) -> Self {
        self.cut = true;
        self
    }

    /// Shows it and, while it is open, a list with `contents`. A press on one of them closes it.
    pub fn show_ui<R>(
        self,
        ui: &mut Ui,
        contents: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<Option<R>> {
        let id = ui.make_persistent_id(self.salt);
        let popup = id.with("popup");
        let open = Popup::is_id_open(ui.ctx(), popup);
        let (name, font, ink) = words(ui, self.chosen);
        let (style, spacing) = (ui.visuals(), ui.spacing());
        let text = ui
            .painter()
            .layout_no_wrap(name.to_string(), font.clone(), Color32::PLACEHOLDER)
            .size();
        let (pad, sign) = (spacing.button_padding, spacing.icon_width);
        let end = sign + spacing.icon_spacing;
        let least = self.width.unwrap_or(spacing.combo_width);
        let full = (text.x + end + 2.0 * pad.x).max(least);
        let most = if self.cut { least } else { room(ui).max(least) };
        let size = vec2(
            full.min(most),
            (text.y + 2.0 * pad.y).max(spacing.interact_size.y),
        );

        let rest = if open {
            &style.widgets.open
        } else {
            &style.widgets.inactive
        };
        let states = [
            rest,
            if open { rest } else { &style.widgets.hovered },
            &style.widgets.active,
        ];
        let look = Look {
            name: Rc::clone(&name),
            beside: "".into(),
            ink: states.map(|s| {
                color(
                    ink.or(style.override_text_color)
                        .unwrap_or_else(|| s.text_color()),
                )
            }),
            faint: color(style.weak_text_color()),
            fill: states.map(|s| color(s.weak_bg_fill)),
            edge: super::look::Edge::new(style, true),
            radius: f32::from(style.widgets.inactive.corner_radius.nw),
        };
        let setup = Setup {
            size: font.size,
            family: family(&font.family),
            pad: pad.x,
            cut: true,
            middle: false,
            toggles: false,
            start: 0.0,
            end,
        };
        let open_ink = open.then_some(rest.fg_stroke.color);
        let response = show(ui, id, size, setup, look, false);
        let middle = egui::pos2(
            response.rect.right() - pad.x - sign / 2.0,
            response.rect.center().y,
        );
        let ink = open_ink.unwrap_or_else(|| ui.style().interact(&response).fg_stroke.color);
        chevron(ui.painter(), middle, 11.0, Way::Down, ink);
        if ui.ctx().has_accesskit_node(id) {
            ui.ctx().accesskit_node_builder(id, |node| {
                node.set_role(egui::accesskit::Role::ComboBox);
                node.clear_label();
                node.set_value(&*name);
            });
        }

        let height = self.height.unwrap_or_else(|| ui.spacing().combo_height);
        let list = Popup::menu(&response)
            .id(popup)
            .width(response.rect.width())
            .show(|ui| {
                // as wide as the button, and its words under those of the button
                let frame = egui::Frame::popup(ui.style()).total_margin().sum().x;
                ui.set_min_width((response.rect.width() - frame).max(0.0));
                ui.spacing_mut().button_padding.x = (pad.x - frame / 2.0).max(0.0);
                let list = super::Area::vertical().max_height(height);
                let list = list.show(ui, |ui| {
                    // as wide as what is in it, which may be more than the button
                    ui.style_mut().wrap_mode = Some(TextWrapMode::Extend);
                    contents(ui)
                });
                list.inner
            });
        if list.is_some() {
            ui.ctx().accesskit_node_builder(popup, |node| {
                node.set_role(egui::accesskit::Role::ListBox);
            });
        }
        InnerResponse {
            inner: list.map(|l| l.inner),
            response,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::Controls as _;
    use super::Combo;
    use egui::accesskit::Role;
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT as _, Queryable as _};

    #[test]
    fn it_opens_a_list_and_says_what_was_chosen_there() {
        let mut h = Harness::builder()
            .with_size(egui::vec2(300.0, 200.0))
            .build_ui_state(
                |ui, chosen: &mut &str| {
                    let r = Combo::new("shape")
                        .selected_text(*chosen)
                        .width(120.0)
                        .show_ui(ui, |ui| {
                            for shape in ["Circle", "Square"] {
                                ui.choose(chosen, shape, shape);
                            }
                        });
                    crate::named(r.response, "Shape");
                },
                "Circle",
            );
        let shape = h.get_by_role_and_label(Role::ComboBox, "Shape");
        assert_eq!(
            (
                shape.accesskit_node().value().as_deref(),
                shape.rect().width()
            ),
            (Some("Circle"), 120.0)
        );
        assert!(h.query_by_label("Square").is_none());
        shape.click();
        h.run();
        let (item, field) = (
            h.get_by_label("Square").rect(),
            h.get_by_role_and_label(Role::ComboBox, "Shape").rect(),
        );
        assert!(
            item.width() > field.width() - 20.0
                && item.left() >= field.left()
                && item.right() <= field.right(),
            "{item:?} under {field:?}"
        );
        h.get_by_label("Square").click();
        h.run();
        assert_eq!(*h.state(), "Square");
        assert!(
            h.query_by_label("Square").is_none(),
            "a choice closes the list"
        );
        assert_eq!(
            h.get_by_role_and_label(Role::ComboBox, "Shape")
                .accesskit_node()
                .value()
                .as_deref(),
            Some("Square")
        );
    }

    #[test]
    fn a_long_choice_is_cut_only_where_it_is_asked_to() {
        let wide = |cut: bool| {
            let mut h = Harness::builder()
                .with_size(egui::vec2(600.0, 100.0))
                .build_ui(move |ui| {
                    let combo = Combo::new("font")
                        .selected_text("A font with a name that goes on and on")
                        .width(90.0);
                    let combo = if cut { combo.truncate() } else { combo };
                    crate::named(combo.show_ui(ui, |_| ()).response, "Font");
                });
            h.run();
            h.get_by_label("Font").rect().width()
        };
        assert_eq!(wide(true), 90.0);
        assert!(wide(false) > 200.0);
    }
}
