//! A button that opens a menu: one in a menu opens the next beside it, when the pointer gets there,
//! with a press or with the right arrow.

use super::Button;
use super::button::padding;
use crate::look::{Way, chevron};
use egui::containers::menu::{MenuConfig, MenuState, SubMenu, is_in_menu};
use egui::response::Flags;
use egui::{
    InnerResponse, PointerButton, Popup, Response, Ui, UiKind, UiStackInfo, WidgetText, pos2,
};

/// The side of the sign that says there is another menu.
const SIGN: f32 = 10.0;

pub(super) fn show<R>(
    ui: &mut Ui,
    name: WidgetText,
    contents: impl FnOnce(&mut Ui) -> R,
) -> InnerResponse<Option<R>> {
    if is_in_menu(ui) {
        return next(ui, name, contents);
    }
    let popup = ui.next_auto_id().with("popup");
    let response = lit(ui, Popup::is_id_open(ui.ctx(), popup), Button::new(name));
    let around = MenuConfig::find(ui);
    // its own, for that of a bar says that what is in it is one
    let config = MenuConfig::new()
        .close_behavior(around.close_behavior)
        .style(around.style);
    let menu = Popup::menu(&response)
        .close_behavior(config.close_behavior)
        .style(config.style.clone());
    let info = UiStackInfo::new(UiKind::Menu).with_tag_value(MenuConfig::MENU_CONFIG_TAG, config);
    let inner = menu.info(info).show(contents);
    InnerResponse::new(inner.map(|i| i.inner), response)
}

fn next<R>(
    ui: &mut Ui,
    name: WidgetText,
    contents: impl FnOnce(&mut Ui) -> R,
) -> InnerResponse<Option<R>> {
    let menu = SubMenu::id_from_widget_id(ui.next_auto_id());
    let open = MenuState::from_ui(ui, |state, _| state.open_item == Some(menu));
    let mut response = lit(ui, open, Button::new(name).sign_room(SIGN));
    // A slow press is one of the pointer too: taken for a press of the keyboard, it would close the menu.
    if response.contains_pointer() && !response.clicked_by(PointerButton::Primary) {
        response.flags.remove(Flags::FAKE_PRIMARY_CLICKED);
    }
    let middle = pos2(
        response.rect.right() - padding(ui).x - SIGN / 2.0,
        response.rect.center().y,
    );
    let ink = ui
        .style()
        .interact_selectable(&response, false)
        .text_color();
    chevron(ui.painter(), middle, SIGN, Way::Right, ink);
    let inner = SubMenu::new().show(ui, &response, contents);
    InnerResponse::new(inner.map(|i| i.inner), response)
}

/// The button, which looks as with the pointer on it while its menu is open.
fn lit(ui: &mut Ui, open: bool, button: Button) -> Response {
    let rest = ui.visuals().widgets.inactive;
    if open {
        ui.visuals_mut().widgets.inactive = ui.visuals().widgets.open;
    }
    let response = ui.add(button);
    ui.visuals_mut().widgets.inactive = rest;
    response
}

#[cfg(test)]
mod tests {
    use super::super::Controls as _;
    use egui::{Key, Modifiers};
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable as _;

    fn harness() -> Harness<'static, &'static str> {
        Harness::builder()
            .with_size(egui::vec2(500.0, 300.0))
            .build_ui_state(
                |ui, chosen: &mut &'static str| {
                    ui.menu("File", |ui| {
                        ui.menu("Export", |ui| {
                            if ui.press("Picture").clicked() {
                                *chosen = "picture";
                            }
                        });
                        if ui.press("Close").clicked() {
                            *chosen = "close";
                        }
                    });
                },
                "",
            )
    }

    #[test]
    fn a_press_opens_it_and_the_one_inside_opens_beside_it_under_the_pointer() {
        let mut h = harness();
        assert!(h.query_by_label("Export").is_none());
        h.get_by_label("File").click();
        h.run();
        let export = h.get_by_label("Export").rect();
        h.hover_at(export.center());
        h.run();
        let picture = h.get_by_label("Picture").rect();
        assert!(picture.left() > export.right(), "{picture} beside {export}");
        h.get_by_label("Picture").click();
        h.run();
        assert_eq!(*h.state(), "picture");
        assert!(h.query_by_label("Export").is_none(), "all of it closes");
    }

    #[test]
    fn the_keyboard_goes_in_and_out_of_it() {
        let mut h = harness();
        h.get_by_label("File").click();
        h.run();
        h.key_press_modifiers(Modifiers::NONE, Key::ArrowDown);
        h.run();
        assert!(h.get_by_label("Export").is_focused());
        h.key_press(Key::ArrowRight);
        h.run();
        assert!(h.get_by_label("Picture").is_focused());
        h.key_press(Key::ArrowLeft);
        h.run();
        assert!(h.get_by_label("Export").is_focused());
    }
}
