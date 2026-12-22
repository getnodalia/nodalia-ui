use egui::{
    Color32, Frame, PointerButton, PointerPathKind, Pos2, Rect, Sense, Stroke, Ui, Window, emath,
    vec2,
};

#[cfg_attr(feature = "serde", derive(serde::Deserialize, serde::Serialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct Painting {
    /// In 0-1 normalized coordinates, each with the pressure from 0 to 1.
    lines: Vec<Vec<(Pos2, f32)>>,
    stroke: Stroke,
    #[cfg_attr(feature = "serde", serde(skip))]
    drawing: bool,
}

impl Default for Painting {
    fn default() -> Self {
        Self {
            lines: Default::default(),
            stroke: Stroke::new(1.0, Color32::from_rgb(25, 200, 100)),
            drawing: false,
        }
    }
}

impl Painting {
    pub fn ui_control(&mut self, ui: &mut egui::Ui) -> egui::Response {
        ui.horizontal(|ui| {
            ui.label("Stroke:");
            ui.add(&mut self.stroke);
            ui.separator();
            if ui.button("Clear Painting").clicked() {
                self.lines.clear();
            }
        })
        .response
    }

    pub fn ui_content(&mut self, ui: &mut Ui) -> egui::Response {
        let (mut response, painter) =
            ui.allocate_painter(ui.available_size_before_wrap(), Sense::drag());

        let to_screen = emath::RectTransform::from_to(
            Rect::from_min_size(Pos2::ZERO, response.rect.square_proportions()),
            response.rect,
        );
        let from_screen = to_screen.inverse();

        if response.interact_pointer_pos().is_some() {
            // Not only the last position: a pen reports several of them per frame.
            for point in ui.input(|i| i.pointer_path()) {
                match point.kind {
                    PointerPathKind::Pressed(PointerButton::Primary) => {
                        self.drawing = true;
                        self.lines.push(vec![]);
                    }
                    PointerPathKind::Released(PointerButton::Primary) => self.drawing = false,
                    _ => {}
                }
                if !self.drawing {
                    continue;
                }
                if point.is_eraser() {
                    self.lines.retain(|line| {
                        line.iter()
                            .all(|(pos, _)| (to_screen * *pos).distance(point.pos) > 8.0)
                    });
                } else {
                    let sample = (from_screen * point.pos, point.pressure().unwrap_or(1.0));
                    if self.lines.is_empty() {
                        self.lines.push(vec![]);
                    }
                    if let Some(line) = self.lines.last_mut()
                        && line.last() != Some(&sample)
                    {
                        line.push(sample);
                    }
                }
                response.mark_changed();
            }
        } else {
            self.drawing = false;
        }

        for line in self.lines.iter().filter(|line| line.len() >= 2) {
            let points = line.iter().map(|(pos, _)| to_screen * *pos);
            if line.iter().all(|(_, pressure)| *pressure == 1.0) {
                painter.add(egui::Shape::line(points.collect(), self.stroke));
                continue;
            }
            let points: Vec<_> = points.zip(line.iter().map(|(_, p)| *p)).collect();
            for ((from, a), (to, b)) in points.iter().zip(points.iter().skip(1)) {
                let width = self.stroke.width * (a + b) / 2.0;
                painter.line_segment([*from, *to], (width, self.stroke.color));
                painter.circle_filled(*to, width / 2.0, self.stroke.color);
            }
        }

        response
    }
}

impl crate::Demo for Painting {
    fn name(&self) -> &'static str {
        "🖊️ Painting"
    }

    fn show(&mut self, ui: &mut egui::Ui, open: &mut bool) {
        use crate::View as _;
        Window::new(self.name())
            .open(open)
            .default_size(vec2(512.0, 512.0))
            .vscroll(false)
            .constrain_to(ui.available_rect_before_wrap())
            .show(ui, |ui| self.ui(ui));
    }
}

impl crate::View for Painting {
    fn ui(&mut self, ui: &mut Ui) {
        ui.vertical_centered(|ui| {
            ui.add(crate::egui_github_link_file!());
        });
        self.ui_control(ui);
        ui.label("Paint with your mouse/touch!");
        Frame::canvas(ui.style()).show(ui, |ui| {
            self.ui_content(ui);
        });
    }
}
