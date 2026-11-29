use egui::{Pos2, Rect, pos2, vec2};
use engine_core::scene::{Affine2D, NodeState};

use super::Project;

#[derive(Clone, Copy)]
pub(crate) enum Edge {
    Start,
    Center,
    End,
}

impl Edge {
    /// Returns the edge or midpoint coordinate on the requested axis.
    fn coordinate(self, rect: Rect, axis: usize) -> f32 {
        match self {
            Self::Start => rect.min[axis],
            Self::Center => rect.center()[axis],
            Self::End => rect.max[axis],
        }
    }
}

impl Project {
    /// Centers the visual within the parent or at the design origin.
    pub(crate) fn center_selection(&mut self, states: &[NodeState], in_parent: bool) {
        let Some(index) = self.selected else {
            return;
        };
        let node = &mut self.document.nodes[index];
        if in_parent && node.parent.is_none() {
            return;
        }
        if let Some(spatial) = &mut node.spatial {
            spatial.position = [0.0; 3];
            node.transform.position = [0.0; 2];
            self.changed();
            return;
        }
        let parent = node.parent.and_then(|index| find(states, index));
        let target = if in_parent {
            parent.map_or(Pos2::ZERO, |state| design_bounds(state).center())
        } else {
            Pos2::ZERO
        };
        if let Some(state) = find(states, index) {
            let delta = target - design_bounds(state).center();
            if self.translate(index, parent, [delta.x, -delta.y]) {
                self.changed();
            }
        }
    }

    /// Aligns measured visual edges in design coordinates across parent transforms.
    pub(crate) fn align_selection(&mut self, states: &[NodeState], horizontal: bool, edge: Edge) {
        let nodes = self.alignment_nodes(states);
        if nodes.len() < 2 {
            return;
        }
        let axis = usize::from(!horizontal);
        let combined = nodes
            .iter()
            .map(|(_, rect)| *rect)
            .fold(Rect::NOTHING, Rect::union);
        let target = edge.coordinate(combined, axis);
        self.translate_axis(
            states,
            axis,
            nodes
                .into_iter()
                .map(|(index, rect)| (index, target - edge.coordinate(rect, axis))),
        );
    }

    /// Distributes visual gaps evenly, keeping the first and last outer edges fixed.
    pub(crate) fn distribute_selection(&mut self, states: &[NodeState], horizontal: bool) {
        let mut nodes = self.alignment_nodes(states);
        if nodes.len() < 3 {
            return;
        }
        let axis = usize::from(!horizontal);
        nodes.sort_by(|(_, a), (_, b)| a.center()[axis].total_cmp(&b.center()[axis]));
        let first = nodes[0].1.min[axis];
        let last = nodes[nodes.len() - 1].1.max[axis];
        let content: f32 = nodes.iter().map(|(_, rect)| rect.size()[axis]).sum();
        let gap = (last - first - content) / (nodes.len() - 1) as f32;
        let mut cursor = first;
        self.translate_axis(
            states,
            axis,
            nodes.into_iter().map(|(index, rect)| {
                let delta = cursor - rect.min[axis];
                cursor += rect.size()[axis] + gap;
                (index, delta)
            }),
        );
    }

    /// Measures the selected 2D nodes and excludes descendants of selected ancestors.
    fn alignment_nodes(&self, states: &[NodeState]) -> Vec<(usize, Rect)> {
        self.group_selection
            .iter()
            .filter_map(|&index| {
                let state = find(states, index).filter(|state| state.spatial.is_none())?;
                let mut parent = self.document.nodes[index].parent;
                while let Some(index) = parent {
                    if self.group_selection.contains(&index) {
                        return None;
                    }
                    parent = self.document.nodes[index].parent;
                }
                Some((index, design_bounds(state)))
            })
            .collect()
    }

    /// Applies design-space displacements and records a single revision.
    fn translate_axis(
        &mut self,
        states: &[NodeState],
        axis: usize,
        deltas: impl IntoIterator<Item = (usize, f32)>,
    ) {
        let mut changed = false;
        for (index, delta) in deltas {
            let parent = self.document.nodes[index]
                .parent
                .and_then(|parent| find(states, parent));
            let world = if axis == 0 {
                [delta, 0.0]
            } else {
                [0.0, -delta]
            };
            changed |= self.translate(index, parent, world);
        }
        if changed {
            self.changed();
        }
    }

    /// Applies a world-space displacement to an authored local transform.
    fn translate(&mut self, index: usize, parent: Option<&NodeState>, delta: [f32; 2]) -> bool {
        let Some([dx, dy]) = local_translation(parent.map(|state| state.world), delta) else {
            return false;
        };
        let position = &mut self.document.nodes[index].transform.position;
        let next = [position[0] + dx, position[1] + dy];
        let changed = *position != next;
        *position = next;
        changed
    }
}

/// Looks up the resolved preview state by its authored scene index.
fn find(states: &[NodeState], index: usize) -> Option<&NodeState> {
    states
        .iter()
        .find(|state| state.id.value() as usize == index)
}

/// Expresses the resolved visual bounds with the design UI's downward Y axis.
fn design_bounds(state: &NodeState) -> Rect {
    let project = |[x, y]: [f32; 2]| pos2(x, -y);
    visual_bounds(state, state.world, project).unwrap_or_else(|| {
        Rect::from_center_size(project(state.world.point([0.0; 2])), vec2(0.0, 0.0))
    })
}

/// Projects the visual geometry, including its anchor, scale, and rotation.
pub(crate) fn visual_bounds(
    state: &NodeState,
    world: Affine2D,
    project: impl Fn([f32; 2]) -> Pos2,
) -> Option<Rect> {
    let sprite = state.sprite?;
    let corners = state.appearance.unwrap_or_default().corners(sprite.size);
    let mut bounds = Rect::NOTHING;
    for point in corners {
        bounds.extend_with(project(world.point(point)));
    }
    Some(bounds)
}

/// Converts a world displacement into the parent basis when it is invertible.
pub(crate) fn local_translation(parent: Option<Affine2D>, delta: [f32; 2]) -> Option<[f32; 2]> {
    parent.map_or(Some(delta), |parent| {
        let origin = parent.inverse_point([0.0; 2])?;
        let moved = parent.inverse_point(delta)?;
        Some([moved[0] - origin[0], moved[1] - origin[1]])
    })
}
