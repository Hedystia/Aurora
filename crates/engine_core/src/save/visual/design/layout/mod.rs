//! Local bounds and placement for design auto layout.

use crate::scene::{Affine2D, SpriteAppearance, Transform2D};

use super::{AutoLayout, Constraint};

/// Minimum and maximum corners of a visual in its parent's coordinates.
#[derive(Clone, Copy)]
pub struct Bounds {
    /// Left and bottom extents.
    pub min: [f32; 2],
    /// Right and top extents.
    pub max: [f32; 2],
}

impl Bounds {
    /// Computes a visual's extents relative to its origin, respecting anchor and rotation.
    pub fn at_origin(size: [f32; 2], appearance: SpriteAppearance, pose: Transform2D) -> Self {
        let world = Affine2D::IDENTITY.compose(Transform2D {
            position: [0.0; 2],
            ..pose
        });
        let corners = appearance.corners(size).map(|point| world.point(point));
        Self {
            min: std::array::from_fn(|axis| {
                corners
                    .iter()
                    .map(|point| point[axis])
                    .fold(f32::INFINITY, f32::min)
            }),
            max: std::array::from_fn(|axis| {
                corners
                    .iter()
                    .map(|point| point[axis])
                    .fold(f32::NEG_INFINITY, f32::max)
            }),
        }
    }
}

impl AutoLayout {
    /// Returns the inner wrapping width of an active layout.
    pub fn wrap_width(self, width: f32) -> Option<f32> {
        self.enabled
            .then(|| (width - self.padding[0] - self.padding[2]).clamp(1.0, 4096.0))
    }

    /// Positions child origins in stable order, with X right and Y up.
    pub fn positions(
        self,
        parent: Bounds,
        children: impl IntoIterator<Item = Bounds>,
    ) -> impl Iterator<Item = [f32; 2]> {
        let [left, top, right, bottom] = self.padding;
        let start_x = parent.min[0] + left;
        let start_y = parent.max[1] - top;
        let inner_width = parent.max[0] - right - start_x;
        let inner_height = start_y - parent.min[1] - bottom;
        let mut offset = 0.0;
        children.into_iter().map(move |child| {
            let width = child.max[0] - child.min[0];
            let height = child.max[1] - child.min[1];
            let (x, y) = if self.horizontal {
                let position = (offset, (inner_height - height).max(0.0) * self.align);
                offset += width + self.gap;
                position
            } else {
                let position = ((inner_width - width).max(0.0) * self.align, offset);
                offset += height + self.gap;
                position
            };
            [start_x + x - child.min[0], start_y - y - child.max[1]]
        })
    }
}

/// Repositions a child when its parent's visual bounds change.
pub fn constrain_resize(
    old_parent: Bounds,
    new_parent: Bounds,
    size: [f32; 2],
    appearance: SpriteAppearance,
    constraints: [Constraint; 2],
    mut pose: Transform2D,
) -> Transform2D {
    let old_child = Bounds::at_origin(size, appearance, pose);
    for (axis, constraint) in constraints.into_iter().enumerate() {
        let old_span = old_parent.max[axis] - old_parent.min[axis];
        let new_span = new_parent.max[axis] - new_parent.min[axis];
        let span = old_child.max[axis] - old_child.min[axis];
        let factor = match constraint {
            Constraint::Both if span > f32::EPSILON => {
                ((span + new_span - old_span).max(1.0) / span).max(f32::EPSILON)
            }
            Constraint::Scale if old_span > f32::EPSILON => (new_span / old_span).max(f32::EPSILON),
            _ => 1.0,
        };
        pose.scale[axis] *= factor;
    }
    let new_child = Bounds::at_origin(size, appearance, pose);
    for (axis, constraint) in constraints.into_iter().enumerate() {
        let old_mid = (old_parent.min[axis] + old_parent.max[axis]) / 2.0;
        let new_mid = (new_parent.min[axis] + new_parent.max[axis]) / 2.0;
        let child_mid = (old_child.min[axis] + old_child.max[axis]) / 2.0;
        let new_child_mid = (new_child.min[axis] + new_child.max[axis]) / 2.0;
        let start_is_min = axis == 0;
        pose.position[axis] += match constraint {
            Constraint::Start | Constraint::Both if start_is_min => {
                new_parent.min[axis] - old_parent.min[axis] + old_child.min[axis]
                    - new_child.min[axis]
            }
            Constraint::Start | Constraint::Both => {
                new_parent.max[axis] - old_parent.max[axis] + old_child.max[axis]
                    - new_child.max[axis]
            }
            Constraint::End if start_is_min => {
                new_parent.max[axis] - old_parent.max[axis] + old_child.max[axis]
                    - new_child.max[axis]
            }
            Constraint::End => {
                new_parent.min[axis] - old_parent.min[axis] + old_child.min[axis]
                    - new_child.min[axis]
            }
            Constraint::Center => new_mid - old_mid + child_mid - new_child_mid,
            Constraint::Scale => {
                let old_span = old_parent.max[axis] - old_parent.min[axis];
                let new_span = new_parent.max[axis] - new_parent.min[axis];
                let ratio = if old_span > f32::EPSILON {
                    new_span / old_span
                } else {
                    1.0
                };
                let offset = pose.position[axis] + child_mid - old_mid;
                new_mid + offset * ratio - new_child_mid - pose.position[axis]
            }
        };
    }
    pose
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Preserves top and left insets and stretches to preserve the opposite inset.
    #[test]
    fn constraints_keep_insets_over_varied_parent_sizes_and_anchors() {
        let appearance = SpriteAppearance::default();
        let pose = Transform2D {
            position: [0.0, 12.0],
            ..Default::default()
        };
        let child = [16.0, 12.0];
        let mut seed = 8216_u64;
        for _ in 0..512 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let portion = |shift: u32| ((seed >> shift) & 255_u64) as f32;
            let size = [64.0 + portion(32), 64.0 + portion(40)];
            let parent = SpriteAppearance {
                anchor: [portion(48) / 255.0, portion(56) / 255.0],
                ..appearance
            };
            let original = Bounds::at_origin(size, parent, Default::default());
            let larger =
                Bounds::at_origin([size[0] + 56.0, size[1] + 24.0], parent, Default::default());
            let result = constrain_resize(
                original,
                larger,
                child,
                appearance,
                [Constraint::Both, Constraint::Start],
                pose,
            );
            let styled = Bounds::at_origin(child, appearance, result);
            let left_inset = pose.position[0] - child[0] / 2.0 - original.min[0];
            let right_inset = original.max[0] - pose.position[0] - child[0] / 2.0;
            let top_inset = original.max[1] - pose.position[1] - child[1] / 2.0;
            let insets = [
                result.position[0] + styled.min[0] - larger.min[0],
                larger.max[0] - result.position[0] - styled.max[0],
                larger.max[1] - result.position[1] - styled.max[1],
            ];
            for (actual, expected) in insets.into_iter().zip([left_inset, right_inset, top_inset]) {
                assert!((actual - expected).abs() < 0.001);
            }
        }
    }
}
