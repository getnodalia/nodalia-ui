//! A rectangle filled through several colours, which egui has no shape for.

use core::f32::consts::FRAC_PI_2;

use egui::{Color32, Mesh, Pos2, Rect, Shape, pos2};
use nodui_kit_core::scene::Color;

use super::to_color;

/// Columns in the round end of a rectangle.
const CORNER: usize = 10;

/// `feather` is the width of a pixel, over which the edge fades as in the shapes of egui.
pub(super) fn shape(
    rect: Rect,
    radius: f32,
    colors: &[Color],
    opacity: f32,
    feather: f32,
) -> Shape {
    let (Some(first), true) = (colors.first(), rect.is_positive() && rect.is_finite()) else {
        return Shape::Noop;
    };
    let radius = radius.clamp(0.0, rect.size().min_elem() / 2.0);
    let last = (colors.len() - 1) as f32;
    let color = |x: f32| {
        let place = ((x - rect.left()) / rect.width()).clamp(0.0, 1.0) * last;
        let at = place as usize;
        let from = colors.get(at).unwrap_or(first);
        let to = colors.get(at + 1).unwrap_or(from);
        to_color(from.mix(*to, place - at as f32)).gamma_multiply(opacity)
    };

    // Where the outline is above the middle, from one side to the other, and which way it faces there.
    let mut outline = Vec::new();
    let turn = |step: usize| (FRAC_PI_2 * step as f32 / CORNER as f32).sin_cos();
    for step in 0..=CORNER {
        let (up, side) = turn(step);
        outline.push((rect.left() + radius, -side, up));
    }
    for stop in 1..colors.len() {
        let x = rect.left() + rect.width() * stop as f32 / last;
        if x > rect.left() + radius && x < rect.right() - radius {
            outline.push((x, 0.0, 1.0));
        }
    }
    for step in (0..=CORNER).rev() {
        let (up, side) = turn(step);
        outline.push((rect.right() - radius, side, up));
    }

    let straight = rect.height() / 2.0 - radius;
    let middle = rect.center().y;
    let half = feather / 2.0;
    let mut mesh = Mesh::default();
    for (column, (x, side, up)) in outline.into_iter().enumerate() {
        let point = |reach: f32, down: f32| -> Pos2 {
            pos2(x + side * reach, middle + down * (straight + up * reach))
        };
        let color = color(x + side * radius);
        mesh.colored_vertex(point(radius + half, -1.0), Color32::TRANSPARENT);
        mesh.colored_vertex(point(radius - half, -1.0), color);
        mesh.colored_vertex(point(radius - half, 1.0), color);
        mesh.colored_vertex(point(radius + half, 1.0), Color32::TRANSPARENT);
        if let Some(before) = column.checked_sub(1) {
            let (a, b) = (4 * before as u32, 4 * column as u32);
            for row in 0..3 {
                mesh.add_triangle(a + row, b + row, a + row + 1);
                mesh.add_triangle(b + row, b + row + 1, a + row + 1);
            }
        }
    }
    Shape::mesh(mesh)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn color(r: u8, b: u8) -> Color {
        Color { r, g: 0, b, a: 255 }
    }

    fn mesh(rect: Rect, colors: &[Color]) -> Option<Mesh> {
        match shape(rect, 10.0, colors, 1.0, 1.0) {
            Shape::Mesh(mesh) => Some((*mesh).clone()),
            _ => None,
        }
    }

    #[test]
    fn a_ramp_goes_through_its_colours_inside_its_rectangle() {
        let rect = Rect::from_min_max(pos2(10.0, 0.0), pos2(110.0, 20.0));
        let colors = [color(255, 0), color(0, 0), color(0, 255)];
        let mesh = mesh(rect, &colors).expect("a mesh");
        assert!(mesh.is_valid());
        assert!(rect.expand(0.6).contains_rect(mesh.calc_bounds()));
        let at = |x: f32| {
            let near = |v: &&egui::epaint::Vertex| (v.pos.x - x).abs() < 0.6 && v.color.a() == 255;
            mesh.vertices.iter().find(near).map(|v| v.color)
        };
        assert_eq!(at(60.0), Some(Color32::from_rgb(0, 0, 0)), "the middle one");
        assert!(at(10.5).is_some_and(|c| c.r() > 240 && c.b() == 0));
        assert!(at(109.5).is_some_and(|c| c.b() > 240 && c.r() == 0));
    }

    #[test]
    fn a_ramp_of_nothing_or_in_no_room_draws_nothing() {
        let rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 20.0));
        assert!(mesh(rect, &[]).is_none());
        assert!(mesh(Rect::NOTHING, &[color(1, 1)]).is_none());
        assert!(mesh(rect, &[color(9, 9)]).is_some_and(|m| m.is_valid()));
    }
}
