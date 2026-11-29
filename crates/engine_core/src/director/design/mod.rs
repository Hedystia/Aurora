use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use serde_json::{Map, Value};

use crate::{
    ecs::EntityId,
    save::{
        parent_dir,
        visual::{Visual, design::Design},
    },
    scene::SpriteAppearance,
};

use super::Director;

impl Director {
    /// Replaces a visual after successfully resolving its authored content and assets.
    pub(super) fn replace_visual(&mut self, node: EntityId, visual: Visual) -> Result<()> {
        self.apply_visual(node, visual, None, None)
    }

    /// Stages the replacement texture, then updates authored properties and layout together.
    fn apply_visual(
        &mut self,
        node: EntityId,
        visual: Visual,
        appearance: Option<SpriteAppearance>,
        previous: Option<&Design>,
    ) -> Result<()> {
        let directory = parent_dir(self.scene_path()).to_path_buf();
        let scene = &mut self.loaded.scene;
        let sprite = visual.resolve_with_wrap(
            &directory,
            &mut self.assets,
            scene.parent_wrap_width(node)?,
        )?;
        let next = match &visual {
            Visual::Design(design) => Some(design),
            _ => None,
        };
        let child_sprites = scene.stage_text_wrap(
            node,
            previous.and_then(Design::child_wrap_width),
            next.and_then(Design::child_wrap_width),
            &directory,
            &mut self.assets,
        )?;
        let old_size = previous
            .zip(next)
            .filter(|(old, new)| {
                old.kind.is_container() && new.kind.is_container() && old.size != new.size
            })
            .map(|(old, _)| old.size);

        scene.set_visual(node, Some(visual))?;
        scene.set_sprite(node, sprite)?;
        if let Some(appearance) = appearance {
            scene.set_appearance(node, Some(appearance))?;
        }
        for (child, sprite) in child_sprites {
            scene.set_sprite(child, sprite)?;
        }
        if let Some(old_size) = old_size {
            scene.resize_design_children(node, old_size)?;
        }
        scene.reflow_design(node)
    }

    /// Applies one complete UTF-8 JSON patch to an existing or empty design node.
    pub(crate) fn patch_design(&mut self, node: EntityId, bytes: &[u8]) -> Result<()> {
        let mut patch: Map<String, Value> =
            serde_json::from_slice(bytes).context("Invalid script design patch")?;
        let scene = &self.loaded.scene;
        let prior = scene.visual(node)?;
        let previous = match prior {
            Some(Visual::Design(design)) => design,
            None if patch.contains_key("element") && scene.sprite(node)?.is_none() => {
                let kind = serde_json::from_value(patch["element"].clone())
                    .context("Invalid design element kind")?;
                Design::for_kind(kind)
            }
            _ => anyhow::bail!("Target node must have a Design visual or be empty"),
        };
        let appearance = patch
            .remove("appearance")
            .map(|value| update_appearance(scene.appearance(node)?.unwrap_or_default(), value))
            .transpose()?;
        if patch.is_empty() {
            if let Some(appearance) = appearance {
                self.loaded.scene.set_appearance(node, Some(appearance))?;
                self.loaded.scene.reflow_design(node)?;
            }
            return Ok(());
        }
        let design: Design = replace_fields(&previous, patch)?;
        design.validate()?;
        validate_assets(
            parent_dir(self.scene_path()),
            previous.clone(),
            design.clone(),
        )?;
        self.apply_visual(node, Visual::Design(design), appearance, Some(&previous))
    }
}

/// Validates the appearance override against the existing value.
fn update_appearance(previous: SpriteAppearance, patch: Value) -> Result<SpriteAppearance> {
    let patch = serde_json::from_value(patch).context("Invalid design appearance")?;
    let appearance: SpriteAppearance = replace_fields(&previous, patch)?;
    ensure!(
        appearance
            .anchor
            .into_iter()
            .chain(appearance.skew)
            .all(f32::is_finite),
        "Invalid sprite appearance"
    );
    Ok(appearance)
}

/// Replaces named properties in a serializable value while preserving the rest.
fn replace_fields<T>(previous: &T, patch: Map<String, Value>) -> Result<T>
where
    T: serde::Serialize + serde::de::DeserializeOwned,
{
    let mut replacement = serde_json::to_value(previous)?;
    let fields = replacement
        .as_object_mut()
        .context("Invalid design properties")?;
    fields.extend(patch);
    serde_json::from_value(replacement).context("Invalid design properties")
}

/// Keeps new runtime image references within the scene directory.
fn validate_assets(directory: &Path, previous: Design, updated: Design) -> Result<()> {
    let existing = asset_paths(previous);
    let updated = asset_paths(updated);
    let new = updated.iter().filter(|path| !existing.contains(path));
    let mut root = None;
    for path in new {
        ensure!(
            path.is_relative(),
            "Design assets require a scene-relative path"
        );
        if root.is_none() {
            root = Some(directory.canonicalize()?);
        }
        let target = directory
            .join(path)
            .canonicalize()
            .with_context(|| format!("Could not open design asset {}", path.display()))?;
        ensure!(
            root.as_ref().is_some_and(|root| target.starts_with(root)) && target.is_file(),
            "Design asset must be a file inside the scene directory"
        );
    }
    Ok(())
}

/// Returns asset paths using the same traversal as export and preview staging.
fn asset_paths(design: Design) -> Vec<PathBuf> {
    Visual::Design(design)
        .assets_mut()
        .map(std::mem::take)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::save::VERSION;

    /// Exercises script edits against the same loaded scene as Play.
    #[test]
    fn design_patch_creates_and_updates_visuals_without_losing_authored_fields() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("design.scene");
        let document = r#"{
            "version": __VERSION__,
            "nodes": [
                {"name": "Canvas", "visual": {"kind": "design", "element": "frame",
                    "layout": {"enabled": true, "gap": 4.0}}},
                {"name": "Caption", "parent": 0},
                {"name": "Badge", "parent": 0, "visual": {"kind": "design", "size": [10, 12]}}
            ]
        }"#;
        std::fs::write(&path, document.replace("__VERSION__", &VERSION.to_string()))?;
        let mut director = Director::new(vec![path], None)?;
        let caption = director.node(1).context("Missing caption")?;
        let badge = director.node(2).context("Missing badge")?;
        let old_badge_y = director.scene().transform(badge)?.position[1];
        director.patch_design(
            caption,
            br#"{"element":"text","size":[60,10],"font_size":16,
            "text":"Welcome back","text_auto_height":true,"text_auto_fit":false,
            "appearance":{"opacity":180,"anchor":[0.0,0.0]}}"#,
        )?;
        let sprite = director
            .scene()
            .sprite(caption)?
            .context("Missing text sprite")?;
        assert!(sprite.size[1] > 10.0);
        assert!(director.scene().transform(badge)?.position[1] < old_badge_y);
        let appearance = director
            .scene()
            .appearance(caption)?
            .context("Missing appearance")?;
        assert_eq!(appearance.opacity, 180);
        assert_eq!(appearance.anchor, [0.0, 0.0]);

        director.patch_design(caption, br#"{"appearance":{"layer":8}}"#)?;
        let current = director
            .scene()
            .appearance(caption)?
            .context("Missing appearance")?;
        assert_eq!(current.layer, 8);
        assert_eq!(current.opacity, 180);
        assert_eq!(
            director
                .scene()
                .sprite(caption)?
                .context("Missing text sprite")?
                .texture,
            sprite.texture
        );

        assert!(
            director
                .patch_design(caption, br#"{"size":[0,10]}"#)
                .is_err()
        );
        assert!(
            director
                .patch_design(caption, br#"{"appearance":{"unknown":1}}"#)
                .is_err()
        );
        assert!(
            director
                .patch_design(caption, br#"{"element":"image","png":"missing.png"}"#)
                .is_err()
        );
        assert_eq!(
            director
                .scene()
                .sprite(caption)?
                .context("Missing text sprite")?
                .texture,
            sprite.texture
        );
        assert_eq!(
            director
                .scene()
                .appearance(caption)?
                .context("Missing appearance")?
                .layer,
            8
        );
        Ok(())
    }
}
