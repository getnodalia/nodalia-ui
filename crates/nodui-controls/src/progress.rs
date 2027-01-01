//! How much of something long is done.

use crate::Look;
use egui::{Rect, Sense, Ui, WidgetInfo, vec2};

const HEIGHT: f32 = 6.0;

/// A capsule at `rect`, filled as far as `done` (0 to 1): the colours of what is left and of what is done.
pub fn paint_progress(painter: &egui::Painter, rect: Rect, done: f32, colors: [egui::Color32; 2]) {
    let radius = rect.height() / 2.0;
    painter.rect_filled(rect, radius, colors[0]);
    if done > 0.0 {
        // never narrower than it is high, or it would not be round
        let filled = vec2((rect.width() * done).max(rect.height()), rect.height());
        painter.rect_filled(Rect::from_min_size(rect.min, filled), radius, colors[1]);
    }
}

/// A capsule as wide as there is room, filled as far as `done`, from none (0) to all of it (1).
pub fn progress(ui: &mut Ui, look: impl Into<Look>, done: f32) -> egui::Response {
    let look = look.into();
    let done = if done.is_finite() {
        done.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT), Sense::hover());
    paint_progress(ui.painter(), rect, done, [look.hover, look.accent]);
    response.widget_info(|| {
        let mut info = WidgetInfo::new(egui::Role::ProgressIndicator);
        info.value = Some(f64::from(done * 100.0).round());
        info
    });
    response
}
