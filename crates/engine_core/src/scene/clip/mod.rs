//! Convex masks shared by sprite rendering and hit testing.

use glam::Vec2;

/// A textured point of a clipped sprite polygon.
#[derive(Clone, Copy)]
pub struct SpriteVertex {
    /// Point in scene world coordinates.
    pub position: [f32; 2],
    /// Normalized texture coordinates.
    pub uv: [f32; 2],
}

/// Intersection of the clipping frames above a node, in world coordinates.
#[derive(Debug)]
pub struct Clip(Vec<Vec2>);

impl Clip {
    /// Creates a frame mask and intersects it with its inherited mask.
    pub(super) fn frame(corners: [[f32; 2]; 4], inherited: Option<&Self>) -> Self {
        let mut polygon = [0, 1, 3, 2].map(|index| Vec2::from_array(corners[index]));
        let area = (polygon[1] - polygon[0]).perp_dot(polygon[3] - polygon[0]);
        if !area.is_finite() || area.abs() <= f32::EPSILON {
            return Self(Vec::new());
        }
        if area < 0.0 {
            polygon.reverse();
        }
        let mut polygon = match inherited {
            Some(mask) => mask.intersect(polygon.to_vec(), |point| point, Vec2::lerp),
            None => polygon.to_vec(),
        };
        if let Some(origin) = polygon.first().copied() {
            let area: f32 = polygon
                .windows(2)
                .map(|edge| (edge[0] - origin).perp_dot(edge[1] - origin))
                .sum();
            if !area.is_finite() || area <= f32::EPSILON {
                polygon.clear();
            }
        }
        Self(polygon)
    }

    /// Tests a world point against every inherited clipping frame.
    pub fn contains(&self, point: [f32; 2]) -> bool {
        self.0.len() >= 3
            && self
                .edges()
                .all(|(a, b)| (b - a).perp_dot(Vec2::from_array(point) - a) >= 0.0)
    }

    /// Clips a sprite quad and interpolates its UVs along the new edges.
    pub fn sprite(&self, corners: [[f32; 2]; 4]) -> Vec<SpriteVertex> {
        let uv = [[0.0, 0.0], [0.0, 1.0], [1.0, 0.0], [1.0, 1.0]];
        let polygon = [0, 1, 3, 2]
            .map(|index| SpriteVertex {
                position: corners[index],
                uv: uv[index],
            })
            .to_vec();
        self.intersect(
            polygon,
            |vertex| Vec2::from_array(vertex.position),
            |a, b, t| SpriteVertex {
                position: Vec2::from_array(a.position)
                    .lerp(Vec2::from_array(b.position), t)
                    .to_array(),
                uv: Vec2::from_array(a.uv)
                    .lerp(Vec2::from_array(b.uv), t)
                    .to_array(),
            },
        )
    }

    /// Iterates counterclockwise mask edges.
    fn edges(&self) -> impl Iterator<Item = (Vec2, Vec2)> + '_ {
        self.0
            .iter()
            .copied()
            .zip(self.0.iter().copied().cycle().skip(1))
    }

    /// Clips a convex polygon while retaining its vertices' interpolated attributes.
    fn intersect<T: Copy>(
        &self,
        mut subject: Vec<T>,
        position: impl Fn(T) -> Vec2,
        interpolate: impl Fn(T, T, f32) -> T,
    ) -> Vec<T> {
        if self.0.len() < 3 {
            return Vec::new();
        }
        let mut output = Vec::new();
        for (a, b) in self.edges() {
            let Some(mut previous) = subject.last().copied() else {
                break;
            };
            let edge = b - a;
            let distance = |vertex| {
                let offset = position(vertex) - a;
                let distance = edge.perp_dot(offset);
                let roundoff =
                    f32::EPSILON * ((edge.x * offset.y).abs() + (edge.y * offset.x).abs());
                if distance.abs() <= roundoff {
                    0.0
                } else {
                    distance
                }
            };
            let mut previous_distance = distance(previous);
            for current in subject.drain(..) {
                let current_distance = distance(current);
                if (previous_distance < 0.0 && current_distance > 0.0)
                    || (previous_distance > 0.0 && current_distance < 0.0)
                {
                    let t = previous_distance / (previous_distance - current_distance);
                    output.push(interpolate(previous, current, t));
                }
                if current_distance >= 0.0 {
                    output.push(current);
                }
                previous = current;
                previous_distance = current_distance;
            }
            std::mem::swap(&mut subject, &mut output);
        }
        let same_point = |a, b| {
            let a = position(a);
            let b = position(b);
            let tolerance = a.abs().max(b.abs()).max(Vec2::ONE) * (4.0 * f32::EPSILON);
            (a - b).abs().cmple(tolerance).all()
        };
        subject.dedup_by(|a, b| same_point(*a, *b));
        if subject.len() > 1
            && subject
                .first()
                .zip(subject.last())
                .is_some_and(|(&a, &b)| same_point(a, b))
        {
            subject.pop();
        }
        subject
    }
}

impl super::NodeState {
    /// Tests the visible portion of the rendered sprite geometry at a world point.
    pub fn hits_sprite(&self, point: [f32; 2], tick: u64) -> bool {
        self.visible
            && self.clip.as_ref().is_none_or(|clip| clip.contains(point))
            && self.sprite.is_some_and(|sprite| {
                sprite
                    .quads(self.appearance.unwrap_or_default(), tick)
                    .any(|quad| contains_quad(quad.map(|corner| self.world.point(corner)), point))
            })
    }
}

/// Tests a textured affine quad using its four oriented edges.
fn contains_quad(corners: [[f32; 2]; 4], point: [f32; 2]) -> bool {
    let [a, b, c, d] = corners.map(Vec2::from_array);
    let area = (b - a).perp_dot(c - a);
    if !area.is_finite() || area == 0.0 {
        return false;
    }
    let point = Vec2::from_array(point);
    [(a, b), (b, d), (d, c), (c, a)]
        .into_iter()
        .all(|(from, to)| {
            let side = (to - from).perp_dot(point - from);
            if area > 0.0 { side >= 0.0 } else { side <= 0.0 }
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Picking follows the affine outline and rejects degenerate quads.
    #[test]
    fn quad_picking_uses_drawn_corners() {
        let diamond = [[0.0, -1.0], [-1.0, 0.0], [1.0, 0.0], [0.0, 1.0]];
        assert!(contains_quad(diamond, [0.0; 2]));
        assert!(!contains_quad(diamond, [0.9; 2]));
        assert!(!contains_quad([[0.0; 2]; 4], [0.0; 2]));
        assert!(contains_quad(diamond.map(|[x, y]| [-x, y]), [0.0; 2]));
    }

    #[test]
    fn nested_rotated_frame_clips_positions_and_uvs() {
        let rect = [[-1.0, 1.0], [-1.0, -1.0], [1.0, 1.0], [1.0, -1.0]];
        let outer = Clip::frame(rect, None);
        let inner = Clip::frame(
            [[0.0, 2.0], [-2.0, 0.0], [2.0, 0.0], [0.0, -2.0]],
            Some(&outer),
        );
        assert!(inner.contains([0.9, 0.9]));
        assert!(!inner.contains([1.1, 0.0]));
        let diamond = Clip::frame(
            [[0.0, 1.5], [-1.5, 0.0], [1.5, 0.0], [0.0, -1.5]],
            Some(&outer),
        );
        assert!(!diamond.contains([0.9, 0.9]));
        let polygon = diamond.sprite(rect);
        assert_eq!(polygon.len(), 8);
        for v in polygon {
            let expected = Vec2::new(2.0 * v.uv[0] - 1.0, 1.0 - 2.0 * v.uv[1]);
            assert!(Vec2::from_array(v.position).abs_diff_eq(expected, 1e-6));
        }
    }

    #[test]
    fn disjoint_or_degenerate_ancestor_rejects_children() {
        let rect = [[-1.0, 1.0], [-1.0, -1.0], [1.0, 1.0], [1.0, -1.0]];
        let outer = Clip::frame(rect, None);
        let disjoint = Clip::frame(rect.map(|[x, y]| [x + 4.0, y]), Some(&outer));
        assert!(!disjoint.contains([0.0; 2]));
        assert!(disjoint.sprite(rect).is_empty());
        let touching = Clip::frame(rect.map(|[x, y]| [x + 2.0, y]), Some(&outer));
        assert!(!touching.contains([1.0, 0.0]));
        assert!(touching.sprite(rect).is_empty());
        assert!(Clip::frame([[0.0; 2]; 4], None).sprite(rect).is_empty());
    }
}
