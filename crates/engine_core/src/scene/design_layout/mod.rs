use anyhow::Result;

use crate::{
    ecs::EntityId,
    save::visual::{
        Visual,
        design::{Bounds, DesignKind, constrain_resize},
    },
};

use super::{Scene, Sprite, Transform2D};

impl Scene {
    /// Recomputes the layout of a design node and its parent after a visual update.
    pub(crate) fn reflow_design(&mut self, id: EntityId) -> Result<()> {
        let parent = self.node(id)?.parent;
        if let Some(parent) = parent {
            self.layout_children(parent)?;
        }
        self.layout_children(id)
    }

    /// Returns the active wrap width of a node's immediate parent.
    pub(crate) fn parent_wrap_width(&self, id: EntityId) -> Result<Option<f32>> {
        let Some(parent) = self.node(id)?.parent else {
            return Ok(None);
        };
        match self.visual(parent)? {
            Some(Visual::Design(design)) => Ok(design.child_wrap_width()),
            _ => Ok(None),
        }
    }

    /// Prepares direct child text sprites when the container's wrap limit changes.
    pub(crate) fn stage_text_wrap(
        &self,
        id: EntityId,
        previous: Option<f32>,
        current: Option<f32>,
        dir: &std::path::Path,
        assets: &mut crate::assets::Assets,
    ) -> Result<Vec<(EntityId, Sprite)>> {
        let mut sprites = Vec::new();
        if current == previous {
            return Ok(sprites);
        }
        let children = self.node(id)?.children.clone();
        for child in children {
            let entity = self.entity(child)?;
            let visual = self.world.get::<&Visual>(entity).ok();
            if let Some(visual @ Visual::Design(design)) = visual.as_deref()
                && design.kind == DesignKind::Text
                && design.wrap_width(previous) != design.wrap_width(current)
            {
                sprites.push((child, visual.resolve_with_wrap(dir, assets, current)?));
            }
        }
        Ok(sprites)
    }

    /// Applies direct child constraints after a script resizes a design container.
    pub(crate) fn resize_design_children(
        &mut self,
        id: EntityId,
        previous: [f32; 2],
    ) -> Result<()> {
        let Some(Visual::Design(design)) = self.visual(id)? else {
            return Ok(());
        };
        if design.size == previous || !design.kind.is_container() || design.layout.enabled {
            return Ok(());
        }
        let (children, appearance) = {
            let parent = self.node(id)?;
            (
                parent.children.clone(),
                parent.appearance.unwrap_or_default(),
            )
        };
        let previous = Bounds::at_origin(previous, appearance, Transform2D::default());
        let current = Bounds::at_origin(design.size, appearance, Transform2D::default());
        for child in children {
            let state = self.node(child)?;
            if state.spatial.is_some() {
                continue;
            }
            let visual = self.visual(child)?;
            let mut size = self.sprite(child)?.map_or([0.0; 2], |sprite| sprite.size);
            let mut constraints = Default::default();
            if let Some(Visual::Design(design)) = visual {
                constraints = design.constraints;
                if !design.kind.is_renderable() {
                    size = design.size;
                }
            }
            let pose = constrain_resize(
                previous,
                current,
                size,
                state.appearance.unwrap_or_default(),
                constraints,
                state.local,
            );
            drop(state);
            self.set_transform(child, pose)?;
        }
        Ok(())
    }

    /// Positions the direct children of one auto-layout container.
    pub(crate) fn layout_children(&mut self, id: EntityId) -> Result<()> {
        let entity = self.entity(id)?;
        let (layout, parent) = {
            let visual = self.world.get::<&Visual>(entity).ok();
            let Some(Visual::Design(design)) = visual.as_deref() else {
                return Ok(());
            };
            if !design.kind.is_container() || !design.layout.enabled {
                return Ok(());
            }
            let appearance = self.node(id)?.appearance.unwrap_or_default();
            (
                design.layout,
                Bounds::at_origin(design.size, appearance, Transform2D::default()),
            )
        };
        let children = self.node(id)?.children.clone();
        let mut poses = Vec::with_capacity(children.len());
        for child in children {
            let node = self.node(child)?;
            if node.spatial.is_some() {
                continue;
            }
            let visual = self.world.get::<&Visual>(self.entity(child)?).ok();
            let size = match visual.as_deref() {
                Some(Visual::Design(design)) if !design.kind.is_renderable() => design.size,
                _ => self.sprite(child)?.map_or([1.0; 2], |sprite| sprite.size),
            };
            let bounds = Bounds::at_origin(size, node.appearance.unwrap_or_default(), node.local);
            poses.push((child, node.local, bounds));
        }
        let positions = layout.positions(parent, poses.iter().map(|(_, _, bounds)| *bounds));
        for ((child, mut pose, _), position) in poses.iter().copied().zip(positions) {
            pose.position = position;
            self.set_transform(child, pose)?;
        }
        Ok(())
    }
}
