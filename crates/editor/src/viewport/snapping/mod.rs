use egui::{Pos2, Rect, Vec2, vec2};

const SNAP_DISTANCE: f32 = 6.0;

/// Finds the nearest matching edge or center on each axis within six screen points.
pub(super) fn snap(
    moving: Rect,
    targets: impl IntoIterator<Item = Rect>,
) -> (Vec2, [Option<f32>; 2]) {
    let mut distance = [SNAP_DISTANCE; 2];
    let mut offset = Vec2::ZERO;
    let mut guides = [None; 2];
    for target in targets {
        for axis in 0..2 {
            let moving = lines(moving, axis);
            let targets = lines(target, axis);
            for (source, target) in [
                (moving[1], targets[1]),
                (moving[0], targets[0]),
                (moving[2], targets[2]),
                (moving[0], targets[2]),
                (moving[2], targets[0]),
            ] {
                let delta = target - source;
                if delta.abs() < distance[axis] {
                    distance[axis] = delta.abs();
                    offset[axis] = delta;
                    guides[axis] = Some(target);
                }
            }
        }
    }
    (offset, guides)
}

/// Gives the two edges and midpoint of a rectangle on the requested axis.
fn lines(rect: Rect, axis: usize) -> [f32; 3] {
    [rect.min[axis], rect.center()[axis], rect.max[axis]]
}

/// Paints the active snap guides across the viewport.
pub(super) fn draw(painter: &egui::Painter, rect: Rect, guides: [Option<f32>; 2]) {
    for (axis, line) in guides.into_iter().enumerate() {
        if let Some(line) = line {
            let offset = if axis == 0 {
                vec2(line - rect.left(), 0.0)
            } else {
                vec2(0.0, line - rect.top())
            };
            let start = rect.min + offset;
            let end = if axis == 0 {
                Pos2::new(start.x, rect.bottom())
            } else {
                Pos2::new(rect.right(), start.y)
            };
            painter.line_segment([start, end], (crate::theme::OUTLINE, crate::theme::ACCENT));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The closest candidate wins per axis and distant lines are ignored.
    #[test]
    fn snaps_center_and_nearest_sibling_edge_independently() {
        let moving = Rect::from_min_size(egui::pos2(41.0, 24.0), vec2(16.0, 14.0));
        let canvas = Rect::from_min_size(Pos2::ZERO, vec2(100.0, 100.0));
        let sibling = Rect::from_min_size(egui::pos2(75.0, 40.0), vec2(15.0, 20.0));
        assert_eq!(
            snap(moving, [canvas, sibling]),
            (vec2(1.0, 2.0), [Some(50.0), Some(40.0)])
        );
        assert_eq!(snap(moving, [canvas]), (vec2(1.0, 0.0), [Some(50.0), None]));
    }
}
