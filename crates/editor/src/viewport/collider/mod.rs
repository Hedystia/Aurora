//! Authored 2D collider outlines in the scene viewport.

use egui::{Color32, Painter, Pos2, Stroke};
use engine_core::physics2d::Collider2D;

/// Projects the collider through the same view mapping as scene content.
pub(super) fn outline(
    painter: &Painter,
    project: impl Fn([f32; 2]) -> Pos2,
    collider: &Collider2D,
) {
    let local_points = match collider {
        Collider2D::Box { size } => vec![
            [-size[0] * 0.5, -size[1] * 0.5],
            [size[0] * 0.5, -size[1] * 0.5],
            [size[0] * 0.5, size[1] * 0.5],
            [-size[0] * 0.5, size[1] * 0.5],
        ],
        Collider2D::Circle { radius } => (0..48)
            .map(|step| {
                let angle = std::f32::consts::TAU * step as f32 / 48.0;
                [radius * angle.cos(), radius * angle.sin()]
            })
            .collect(),
        Collider2D::Polygon { points } => points.clone(),
    };
    let points = local_points.into_iter().map(project).collect();
    painter.add(egui::Shape::closed_line(
        points,
        Stroke::new(1.5, Color32::from_rgb(240, 182, 91)),
    ));
}
