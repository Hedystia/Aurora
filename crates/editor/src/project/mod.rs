//! Shared authoring document and index-preserving scene edits.

use std::{
    collections::BTreeSet,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use engine_core::{
    assets::Assets,
    save::{
        CameraSelection, NodeFile, PrefabFile, PropertyValue, SceneFile, SceneKind, ScriptFile,
        SpriteFile, VERSION,
    },
    scene::spatial::{Body, JointFile, JointKind, Role},
};
use serde::{Deserialize, Serialize};

pub(super) mod alignment;
mod jumpy;

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ProjectKind {
    #[default]
    TwoD,
    ThreeD,
    Jumpy,
}

#[derive(Clone)]
pub(super) struct Project {
    pub path: PathBuf,
    pub root: PathBuf,
    pub document: SceneFile,
    pub selected: Option<usize>,
    pub group_selection: BTreeSet<usize>,
    pub dirty: bool,
    pub revision: u64,
    pub prefab: bool,
}

impl Project {
    pub fn open(path: &Path) -> Result<Self> {
        Self::open_document(path, true, None)
    }

    /// Opens a scene or prefab while keeping the current project root and FileSystem.
    pub(super) fn open_in_root(path: &Path, root: &Path) -> Result<Self> {
        Self::open_document(path, false, Some(root))
    }

    fn open_document(path: &Path, allow_new: bool, root_override: Option<&Path>) -> Result<Self> {
        let (root, path) = if path.is_dir() {
            let root = path.canonicalize()?;
            let file = startup_scene(&root);
            (root, file)
        } else if let Some(root) = root_override {
            let path = path.to_path_buf();
            ensure!(path.starts_with(root), "Document escapes the project");
            (root.to_path_buf(), path)
        } else {
            let root = path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new("."))
                .canonicalize()?;
            let file = root.join(path.file_name().context("Scene filename is missing")?);
            (root, file)
        };
        let prefab = is_prefab(&path);
        ensure!(
            prefab || is_scene(&path),
            "Choose a project directory or an Aurora document"
        );
        let document = if prefab {
            let prefab = PrefabFile::load(&path)?;
            SceneFile {
                nodes: prefab.nodes,
                animations: prefab.animations,
                ..empty()
            }
        } else if !allow_new || path.exists() {
            SceneFile::load(&path)?
        } else {
            SceneFile {
                nodes: vec![node(crate::strings::CANVAS, None)],
                ..empty()
            }
        };
        let selected = (!document.nodes.is_empty()).then_some(0);
        Ok(Self {
            path,
            root,
            document,
            selected,
            group_selection: BTreeSet::new(),
            dirty: false,
            revision: 1,
            prefab,
        })
    }

    pub fn open_existing(path: &Path) -> Result<Self> {
        Self::open_document(path, false, None)
    }

    pub fn create(path: &Path, kind: ProjectKind) -> Result<Self> {
        ensure!(path.file_name().is_some(), "Choose a new project folder");
        // Claim the directory exclusively before saving any project files.
        fs::create_dir(path)
            .with_context(|| format!("Creating new project folder {}", path.display()))?;
        let result = (|| {
            let mut project = Self::open(path)?;
            project.document.scene_kind = match kind {
                ProjectKind::ThreeD => SceneKind::ThreeD,
                ProjectKind::TwoD | ProjectKind::Jumpy => SceneKind::TwoD,
            };
            if kind == ProjectKind::ThreeD {
                project.document.nodes = default_scene_nodes(SceneKind::ThreeD, "Node 3D");
                project.document.camera = default_camera(&project.document.nodes);
                project.selected = Some(1);
                project.changed();
            }
            let assets = project.root.join("assets");
            fs::create_dir(&assets)?;
            let mut initialize = || -> Result<()> {
                crate::project_types::refresh(&project.root, None)?;
                if kind == ProjectKind::Jumpy {
                    jumpy::create(&project.root)?;
                    project = Self::open_existing(path)?;
                } else {
                    project.save()?;
                }
                Ok(())
            };
            if let Err(error) = initialize() {
                crate::project_types::clean_incomplete_creation(&project.root);
                let _ = fs::remove_dir(assets);
                return Err(error);
            }
            Ok(project)
        })();
        if result.is_err() {
            let _ = fs::remove_dir(path);
        }
        result
    }

    pub fn changed(&mut self) {
        self.dirty = true;
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn save(&mut self) -> Result<()> {
        if self.prefab {
            PrefabFile {
                version: VERSION,
                nodes: self.document.nodes.clone(),
                animations: self.document.animations.clone(),
                joints: Vec::new(),
            }
            .save(&self.path)?;
        } else {
            self.document.save(&self.path)?;
        }
        self.dirty = false;
        Ok(())
    }

    pub fn add(&mut self, name: &str, parent: Option<usize>) -> usize {
        let id = self.document.nodes.len();
        let parent = if self.prefab {
            parent.or(Some(0))
        } else {
            parent
        };
        self.document.nodes.push(node(name, parent));
        for track in self
            .document
            .animations
            .iter_mut()
            .flat_map(|clip| &mut clip.tracks)
        {
            if track.node >= id {
                track.node += 1;
            }
        }
        self.shift_gameplay(id, 1);
        self.selected = Some(id);
        self.changed();
        if let Some(parent) = parent {
            self.apply_auto_layout(parent);
        }
        id
    }

    /// Adds a fixed joint between the first two spatial bodies in document order.
    pub fn add_joint(&mut self) -> Option<usize> {
        let endpoints: Vec<_> = self
            .document
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, node)| {
                node.spatial
                    .as_ref()
                    .is_some_and(|spatial| spatial.body != Body::None)
            })
            .map(|(index, _)| index)
            .take(2)
            .collect();
        let [a, b] = endpoints.as_slice() else {
            return None;
        };
        let index = self.document.joints.len();
        self.document.joints.push(JointFile {
            a: *a,
            b: *b,
            kind: JointKind::Fixed,
            anchor_a: [0.; 3],
            anchor_b: [0.; 3],
            axis: [0., 1., 0.],
        });
        self.changed();
        Some(index)
    }

    pub fn add_to_selection(&mut self, name: &str) -> usize {
        let parent = self
            .selected
            .filter(|&index| index < self.document.nodes.len())
            .or_else(|| (!self.document.nodes.is_empty()).then_some(0));
        self.add(name, parent)
    }

    pub fn group_siblings(&mut self) -> Result<()> {
        let mut selection = self.group_selection.iter().copied();
        let first = selection.next().context("Select sibling nodes to group")?;
        let parent = self.document.nodes[first].parent;
        ensure!(
            self.group_selection.len() >= 2
                && selection.all(|index| self.document.nodes[index].parent == parent),
            "Select at least two nodes with the same parent"
        );
        let group = self.add("Group", parent);
        for index in std::mem::take(&mut self.group_selection) {
            self.document.nodes[index].parent = Some(group);
        }
        self.reorder(&BTreeSet::new());
        Ok(())
    }

    pub fn reparent(&mut self, id: usize, parent: Option<usize>) -> Result<()> {
        ensure!(id < self.document.nodes.len(), "Unknown node");
        ensure!(!(id == 0 && self.prefab), "Cannot reparent the prefab root");
        let parent = if self.prefab {
            parent.or(Some(0))
        } else {
            parent
        };
        let mut cursor = parent;
        while let Some(index) = cursor {
            ensure!(index != id, "A node cannot be parented to its own subtree");
            cursor = self
                .document
                .nodes
                .get(index)
                .context("Unknown parent")?
                .parent;
        }
        if self.document.nodes[id].parent != parent {
            self.document.nodes[id].parent = parent;
            self.reorder(&BTreeSet::new());
        }
        Ok(())
    }

    pub fn duplicate(&mut self, id: usize) -> Result<()> {
        ensure!(id < self.document.nodes.len(), "Unknown node");
        ensure!(
            !(self.prefab && id == 0),
            "Cannot duplicate the prefab root"
        );
        let members = self.subtree(id);
        let original_len = self.document.nodes.len();
        let mut remap = vec![None; original_len];
        for (offset, &index) in members.iter().enumerate() {
            remap[index] = Some(original_len + offset);
        }
        for index in members {
            let mut copy = self.document.nodes[index].clone();
            if index == id {
                copy.name.push_str(crate::strings::COPY_SUFFIX);
            }
            if let Some(parent) = copy.parent {
                copy.parent = remap[parent].or(Some(parent));
            }
            for script in &mut copy.scripts {
                for value in script.values.values_mut() {
                    if let PropertyValue::Node(target) = value
                        && let Some(mapped) = remap[*target]
                    {
                        *target = mapped;
                    }
                }
            }
            self.document.nodes.push(copy);
        }
        // Animation references to resolved prefab instances live after the inline nodes.
        let added = self.document.nodes.len() - original_len;
        for clip in &mut self.document.animations {
            for track in &mut clip.tracks {
                if track.node >= original_len {
                    track.node += added;
                }
            }
        }
        self.shift_gameplay(original_len, added);
        self.selected = Some(original_len);
        self.changed();
        Ok(())
    }

    pub fn remove(&mut self, id: usize) -> Result<()> {
        self.remove_nodes(std::iter::once(id))
    }

    /// Removes the primary or group selection and their descendants in one edit.
    pub(super) fn remove_selection(&mut self) -> Result<()> {
        let indices = if self.group_selection.is_empty() {
            self.selected.into_iter().collect()
        } else {
            self.group_selection.clone()
        };
        self.remove_nodes(indices)
    }

    /// Validates every requested root before rebuilding scene indices and references.
    fn remove_nodes(&mut self, indices: impl IntoIterator<Item = usize>) -> Result<()> {
        let mut removed = BTreeSet::new();
        for id in indices {
            ensure!(id < self.document.nodes.len(), "Unknown node");
            ensure!(!(self.prefab && id == 0), "Cannot remove the prefab root");
            removed.insert(id);
        }
        if !removed.is_empty() {
            self.include_descendants(&mut removed);
            self.reorder(&removed);
        }
        Ok(())
    }

    fn shift_gameplay(&mut self, inline: usize, added: usize) {
        if let Some(gameplay) = &mut self.document.gameplay {
            for index in gameplay
                .sensors
                .iter_mut()
                .map(|sensor| &mut sensor.node)
                .chain(gameplay.frames.iter_mut().map(|frame| &mut frame.node))
            {
                if *index >= inline {
                    *index += added;
                }
            }
        }
    }

    /// Authored size of a node in design pixels, used by design alignment tools.
    pub(super) fn node_size(node: &NodeFile) -> [f32; 2] {
        if let Some(sprite) = &node.sprite {
            return sprite.size;
        }
        match &node.visual {
            Some(engine_core::save::visual::Visual::Design(design)) => design.layout_size(),
            Some(engine_core::save::visual::Visual::NineSlice { size, .. }) => {
                [size[0] as f32, size[1] as f32]
            }
            Some(engine_core::save::visual::Visual::Atlas { cell, .. }) => {
                [cell[0] as f32, cell[1] as f32]
            }
            Some(engine_core::save::visual::Visual::Noise(texture)) => {
                [texture.size[0] as f32, texture.size[1] as f32]
            }
            _ => [0.0, 0.0],
        }
    }

    /// Returns the authored dimensions of a design visual.
    pub(super) fn design_size(&self, index: usize) -> Option<[f32; 2]> {
        let Some(engine_core::save::visual::Visual::Design(design)) =
            self.document.nodes.get(index)?.visual.as_ref()
        else {
            return None;
        };
        Some(design.size)
    }

    /// Resizes a design visual, updating its children's constraints and layout.
    pub(super) fn resize_design(&mut self, index: usize, size: [f32; 2]) -> bool {
        let Some(engine_core::save::visual::Visual::Design(design)) = self
            .document
            .nodes
            .get_mut(index)
            .and_then(|node| node.visual.as_mut())
        else {
            return false;
        };
        let size = size.map(|value| value.clamp(1.0, 4096.0));
        if design.size == size {
            return false;
        }
        let previous = std::mem::replace(&mut design.size, size);
        self.design_size_changed(index, previous);
        self.changed();
        true
    }

    /// Updates direct child constraints after an authored size edit.
    pub(super) fn design_size_changed(&mut self, index: usize, previous: [f32; 2]) {
        use engine_core::save::visual::{
            Visual,
            design::{Bounds, constrain_resize},
        };

        let parent = &self.document.nodes[index];
        let Some(Visual::Design(design)) = &parent.visual else {
            return;
        };
        if previous != design.size && design.kind.is_container() && !design.layout.enabled {
            let appearance = parent.appearance.unwrap_or_default();
            let previous = Bounds::at_origin(previous, appearance, Default::default());
            let current = Bounds::at_origin(design.size, appearance, Default::default());
            for child in &mut self.document.nodes {
                if child.parent != Some(index) || child.spatial.is_some() {
                    continue;
                }
                let constraints = match &child.visual {
                    Some(Visual::Design(design)) => design.constraints,
                    _ => Default::default(),
                };
                child.transform = constrain_resize(
                    previous,
                    current,
                    Self::node_size(child),
                    child.appearance.unwrap_or_default(),
                    constraints,
                    child.transform,
                );
            }
        }
        self.reflow_design(index);
    }

    /// Refreshes auto layout after editing a design node or a child of a container.
    pub(super) fn reflow_design(&mut self, index: usize) {
        if let Some(parent) = self.document.nodes[index].parent {
            self.apply_auto_layout(parent);
        }
        self.apply_auto_layout(index);
    }

    /// Applies a frame's auto layout to its direct children.
    pub(super) fn apply_auto_layout(&mut self, index: usize) {
        use engine_core::save::visual::{Visual, design::Bounds};

        let Some(parent) = self.document.nodes.get(index) else {
            return;
        };
        let Some(Visual::Design(design)) = &parent.visual else {
            return;
        };
        if !design.layout.enabled || !design.kind.is_container() {
            return;
        }
        let layout = design.layout;
        let wrap = layout.wrap_width(design.size[0]);
        let parent = Bounds::at_origin(
            design.size,
            parent.appearance.unwrap_or_default(),
            Default::default(),
        );
        let mut children = self
            .document
            .nodes
            .iter_mut()
            .filter(|node| node.parent == Some(index) && node.spatial.is_none())
            .collect::<Vec<_>>();
        let bounds = children
            .iter()
            .map(|child| {
                let size = match &child.visual {
                    Some(Visual::Design(design)) => design.layout_size_for_width(wrap),
                    _ => Self::node_size(child),
                };
                Bounds::at_origin(size, child.appearance.unwrap_or_default(), child.transform)
            })
            .collect::<Vec<_>>();
        let mut changed = false;
        for (child, position) in children.iter_mut().zip(layout.positions(parent, bounds)) {
            changed |= child.transform.position != position;
            child.transform.position = position;
        }
        if changed {
            self.changed();
        }
    }

    fn subtree(&self, id: usize) -> BTreeSet<usize> {
        let mut set = BTreeSet::from([id]);
        self.include_descendants(&mut set);
        set
    }

    /// Expands the selected roots in one parent-before-child pass.
    fn include_descendants(&self, set: &mut BTreeSet<usize>) {
        for (index, node) in self.document.nodes.iter().enumerate() {
            if node.parent.is_some_and(|parent| set.contains(&parent)) {
                set.insert(index);
            }
        }
    }

    fn reorder(&mut self, removed: &BTreeSet<usize>) {
        let original = self.document.nodes.len();
        let mut children = vec![Vec::new(); original + 1];
        for (index, node) in self.document.nodes.iter().enumerate() {
            if !removed.contains(&index) {
                children[node.parent.unwrap_or(original)].push(index);
            }
        }
        let mut pending: Vec<_> = children[original].iter().rev().copied().collect();
        let mut order = Vec::new();
        let mut map = vec![None; original];
        while let Some(index) = pending.pop() {
            map[index] = Some(order.len());
            order.push(index);
            pending.extend(children[index].iter().rev().copied());
        }
        let mut old: Vec<_> = std::mem::take(&mut self.document.nodes)
            .into_iter()
            .map(Some)
            .collect();
        self.document.nodes = order
            .into_iter()
            .filter_map(|index| old[index].take())
            .map(|mut node| {
                node.parent = node.parent.and_then(|parent| map[parent]);
                for script in &mut node.scripts {
                    script.values.retain(|_, value| {
                        match value {
                            PropertyValue::Node(index)
                            | PropertyValue::Component { node: index, .. } => {
                                let Some(target) = map[*index] else {
                                    return false;
                                };
                                *index = target;
                            }
                            PropertyValue::Nodes(indices) => {
                                *indices = indices.iter().filter_map(|index| map[*index]).collect();
                            }
                            _ => {}
                        }
                        true
                    });
                }
                node
            })
            .collect();
        // Keep asset instances rooted if their original parent is removed.
        for instance in &mut self.document.instances {
            instance.parent = instance.parent.and_then(|index| map[index]);
        }
        for clip in &mut self.document.animations {
            clip.tracks.retain_mut(|track| {
                if track.node >= original {
                    track.node = self.document.nodes.len() + (track.node - original);
                } else if let Some(index) = map[track.node] {
                    track.node = index;
                } else {
                    return false;
                }
                true
            });
        }
        let new_count = self.document.nodes.len();
        let remap = |index: usize| {
            if index >= original {
                Some(new_count + index - original)
            } else {
                map[index]
            }
        };
        if let CameraSelection::Node(index) = self.document.camera {
            self.document.camera =
                remap(index).map_or(CameraSelection::Auto, CameraSelection::Node);
        }
        self.document.joints.retain_mut(|joint| {
            let (Some(a), Some(b)) = (remap(joint.a), remap(joint.b)) else {
                return false;
            };
            if a == b {
                return false;
            }
            joint.a = a;
            joint.b = b;
            true
        });
        if let Some(gameplay) = &mut self.document.gameplay {
            gameplay.sensors.retain_mut(|sensor| {
                let Some(node) = remap(sensor.node) else {
                    return false;
                };
                sensor.node = node;
                true
            });
            gameplay.frames.retain_mut(|frame| {
                let Some(node) = remap(frame.node) else {
                    return false;
                };
                frame.node = node;
                true
            });
        }
        self.group_selection = self
            .group_selection
            .iter()
            .filter_map(|index| map[*index])
            .collect();
        self.selected = self.selected.and_then(|index| map[index]);
        self.changed();
    }

    pub fn drop_sprite(&mut self, node: Option<usize>, path: &Path) -> Result<()> {
        let path = self.relative(path);
        let mut assets = Assets::new(None);
        let id = assets.import_file(&self.root.join(&path))?;
        let texture = assets.texture(id).context("Texture unavailable")?;
        let size = [texture.width() as f32, texture.height() as f32];
        let index = node.unwrap_or_else(|| self.add(crate::strings::SPRITE_NODE, None));
        let node = self.document.nodes.get_mut(index).context("Unknown node")?;
        anyhow::ensure!(
            node.visual.is_none(),
            "Remove the existing visual before assigning a sprite"
        );
        node.sprite = Some(SpriteFile { png: path, size });
        self.changed();
        Ok(())
    }

    pub fn attach(&mut self, index: usize, path: &Path, component: &str) -> Result<()> {
        let path = self.relative(path);
        let node = self.document.nodes.get_mut(index).context("Unknown node")?;
        ensure!(
            !node
                .scripts
                .iter()
                .any(|script| script.path == path && script.component == component),
            "Component already attached"
        );
        node.scripts.push(ScriptFile {
            path,
            component: component.into(),
            values: Default::default(),
        });
        self.changed();
        Ok(())
    }

    pub fn relative(&self, asset: &Path) -> PathBuf {
        asset
            .strip_prefix(&self.root)
            .unwrap_or(asset)
            .to_path_buf()
    }

    pub fn assets(&self) -> Vec<PathBuf> {
        let mut results = Vec::new();
        for directory in [
            "assets",
            "resources",
            "scenes",
            "prefabs",
            "scripts",
            "animations",
            "audio",
        ] {
            let path = self.root.join(directory);
            if path.is_dir() {
                results.push(path.clone());
                scan(&path, &mut results);
            }
        }
        if let Ok(entries) = fs::read_dir(&self.root) {
            for entry in entries.flatten() {
                let path = entry.path();
                if entry.file_type().is_ok_and(|kind| kind.is_file()) && supported(&path) {
                    results.push(path);
                }
            }
        }
        results.sort();
        results.dedup();
        results
    }
}

fn scan(path: &Path, results: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(path) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if kind.is_dir() && !entry.file_name().to_string_lossy().starts_with('.') {
            results.push(path.clone());
            scan(&path, results);
        }
        if kind.is_file() && supported(&path) {
            results.push(path);
        }
    }
}

pub(super) fn extension(path: &Path) -> &str {
    path.extension()
        .and_then(|part| part.to_str())
        .unwrap_or("")
}

pub(super) fn is_scene(path: &Path) -> bool {
    matches!(extension(path), "scene" | "aurora-scene")
}

pub(super) fn is_prefab(path: &Path) -> bool {
    matches!(extension(path), "prefab" | "aurora-prefab")
}

pub(super) fn is_audio(path: &Path) -> bool {
    matches!(extension(path), "wav" | "mp3" | "ogg" | "flac")
}

pub(super) fn is_frame(path: &Path) -> bool {
    extension(path) == "png"
}

/// Per-project editing state. `last_scene` is restored before `default_scene`.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct ProjectSession {
    pub version: u32,
    pub default_scene: String,
    pub last_scene: String,
}

fn session_path(root: &Path) -> PathBuf {
    root.join(".aurora/project-session.json")
}

pub(super) fn load_session(root: &Path) -> ProjectSession {
    let mut session: ProjectSession = fs::read(session_path(root))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    if session.version == 0 {
        session.version = 1;
    }
    session
}

pub(super) fn save_session(root: &Path, session: &ProjectSession) -> Result<()> {
    let directory = root.join(".aurora");
    fs::create_dir_all(&directory)?;
    let mut file = tempfile::NamedTempFile::new_in(&directory)?;
    file.write_all(&serde_json::to_vec_pretty(session)?)?;
    file.write_all(b"\n")?;
    file.persist(session_path(root))?;
    Ok(())
}

pub(super) fn valid_scene_ref(root: &Path, reference: &str) -> Option<PathBuf> {
    if reference.is_empty() || Path::new(reference).is_absolute() {
        return None;
    }
    let path = root.join(reference);
    if !is_scene(&path)
        || !path.starts_with(root)
        || reference.split(['/', '\\']).any(|part| part == "..")
        || !path.is_file()
    {
        return None;
    }
    Some(path)
}

fn startup_scene(root: &Path) -> PathBuf {
    let session = load_session(root);
    valid_scene_ref(root, &session.last_scene)
        .or_else(|| valid_scene_ref(root, &session.default_scene))
        .unwrap_or_else(|| main_scene(root))
}

/// Project-relative paths of every scene, sorted for stable play order.
pub(super) fn scene_references(root: &Path) -> Vec<String> {
    fn visit(directory: &Path, root: &Path, results: &mut Vec<String>) {
        let Ok(entries) = fs::read_dir(directory) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if !path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with('.'))
                {
                    visit(&path, root, results);
                }
            } else if is_scene(&path)
                && let Ok(relative) = path.strip_prefix(root)
            {
                results.push(relative.to_string_lossy().into_owned());
            }
        }
    }
    let mut results = Vec::new();
    visit(root, root, &mut results);
    results.sort();
    results
}

pub(super) fn main_scene(directory: &Path) -> PathBuf {
    let preferred = directory.join("main.scene");
    let legacy = directory.join("main.aurora-scene");
    if !preferred.exists() && legacy.is_file() {
        legacy
    } else {
        preferred
    }
}

pub(super) fn is_main_scene(path: &Path) -> bool {
    path.ends_with("main.scene") || path.ends_with("main.aurora-scene")
}

pub(super) fn supported(path: &Path) -> bool {
    is_scene(path)
        || is_prefab(path)
        || matches!(
            extension(path),
            "png" | "ts" | "wav" | "mp3" | "ttf" | "otf"
        )
}

fn node(name: &str, parent: Option<usize>) -> NodeFile {
    NodeFile {
        name: name.into(),
        parent,
        transform: Default::default(),
        spatial: crate::inspector::spatial::preset(name),
        visual: crate::inspector::visual::preset(name),
        sprite: None,
        appearance: None,
        physics2d: None,
        scripts: Vec::new(),
    }
}

/// Selects the first camera in a starter scene, or automatic selection when there is none.
pub(super) fn default_camera(nodes: &[NodeFile]) -> CameraSelection {
    nodes
        .iter()
        .position(|node| {
            node.spatial
                .as_ref()
                .is_some_and(|spatial| spatial.role == Role::Camera)
        })
        .map_or(CameraSelection::Auto, CameraSelection::Node)
}

pub(super) fn default_scene_nodes(kind: SceneKind, root_name: &str) -> Vec<NodeFile> {
    let mut root = node(root_name, None);
    match kind {
        SceneKind::TwoD => vec![root],
        SceneKind::ThreeD => {
            root.spatial = crate::inspector::spatial::preset("Node 3D");
            vec![
                root,
                node("Cube 3D", Some(0)),
                node("Camera 3D", Some(0)),
                node("Directional Light", Some(0)),
            ]
        }
    }
}

fn empty() -> SceneFile {
    SceneFile {
        version: VERSION,
        camera: CameraSelection::Auto,
        scene_kind: SceneKind::TwoD,
        nodes: Vec::new(),
        instances: Vec::new(),
        script_prefabs: Vec::new(),
        animations: Vec::new(),
        autoplay: None,
        gameplay: None,
        display: None,
        joints: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine_core::animation::{Clip, Interpolation, Key, Property, Track, Wrap};

    #[test]
    fn scene_references_list_project_scenes_in_stable_order() -> Result<()> {
        let scratch = tempfile::tempdir()?;
        let root = scratch.path().canonicalize()?;
        let levels = root.join("levels");
        fs::create_dir(&levels)?;
        fs::write(root.join("main.scene"), r#"{"version":1,"nodes":[]}"#)?;
        fs::write(levels.join("Two.scene"), r#"{"version":1,"nodes":[]}"#)?;
        fs::write(root.join("notes.txt"), "ignored")?;
        assert_eq!(
            scene_references(&root),
            vec!["levels/Two.scene".to_owned(), "main.scene".to_owned()]
        );
        Ok(())
    }

    #[test]
    fn starter_scenes_select_their_camera() {
        let two_d = default_scene_nodes(SceneKind::TwoD, "Canvas");
        assert_eq!(default_camera(&two_d), CameraSelection::Auto);
        let three_d = default_scene_nodes(SceneKind::ThreeD, "Node 3D");
        assert_eq!(default_camera(&three_d), CameraSelection::Node(2));
    }

    #[test]
    fn auto_layout_and_alignment_arrange_design_children() -> Result<()> {
        let mut project = Project {
            path: PathBuf::new(),
            root: PathBuf::new(),
            document: empty(),
            selected: None,
            group_selection: BTreeSet::new(),
            dirty: false,
            revision: 0,
            prefab: false,
        };
        let frame = project.document.nodes.len();
        project.document.nodes.push(NodeFile {
            name: "Frame".into(),
            parent: None,
            transform: Default::default(),
            spatial: None,
            visual: Some(engine_core::save::visual::Visual::Design(
                engine_core::save::visual::design::Design {
                    size: [200.0, 100.0],
                    layout: engine_core::save::visual::design::AutoLayout {
                        enabled: true,
                        horizontal: true,
                        gap: 10.0,
                        padding: [8.0, 8.0, 8.0, 8.0],
                        align: 0.0,
                    },
                    ..Default::default()
                },
            )),
            sprite: None,
            appearance: None,
            physics2d: None,
            scripts: Vec::new(),
        });
        for index in 0..2 {
            project.document.nodes.push(NodeFile {
                name: format!("Child {index}"),
                parent: Some(frame),
                transform: Default::default(),
                spatial: None,
                visual: Some(engine_core::save::visual::Visual::Design(
                    engine_core::save::visual::design::Design {
                        size: [40.0, 20.0],
                        ..Default::default()
                    },
                )),
                sprite: None,
                appearance: None,
                physics2d: None,
                scripts: Vec::new(),
            });
        }
        project.apply_auto_layout(frame);
        assert_eq!(
            project.document.nodes[frame + 1].transform.position[0],
            -72.0
        );
        assert_eq!(
            project.document.nodes[frame + 2].transform.position[0],
            -22.0
        );

        project.group_selection.insert(frame + 1);
        project.group_selection.insert(frame + 2);
        let states = project
            .document
            .preview(&project.root, &mut Assets::new(None), None)?;
        project.align_selection(&states, true, alignment::Edge::Center);
        assert_eq!(
            project.document.nodes[frame + 1].transform.position[0],
            project.document.nodes[frame + 2].transform.position[0]
        );
        Ok(())
    }

    #[test]
    fn scenes_opened_inside_the_project_keep_the_project_root() -> Result<()> {
        let scratch = tempfile::tempdir()?;
        let root = scratch.path().canonicalize()?;
        let folder = root.join("levels");
        fs::create_dir(&folder)?;
        fs::write(folder.join("Two.scene"), r#"{"version":1,"nodes":[]}"#)?;
        let project = Project::open_in_root(&folder.join("Two.scene"), &root)?;
        assert_eq!(project.root, root);
        assert_eq!(project.path, folder.join("Two.scene"));
        assert!(Project::open_in_root(&folder.join("Missing.scene"), &root).is_err());
        Ok(())
    }

    #[test]
    fn session_scene_overrides_default_and_falls_back_to_main() -> Result<()> {
        let scratch = tempfile::tempdir()?;
        let root = scratch.path().canonicalize()?;
        for name in ["main.scene", "level.scene", "other.scene"] {
            fs::write(root.join(name), r#"{"version":1,"nodes":[]}"#)?;
        }
        let mut session = ProjectSession {
            version: 1,
            default_scene: "level.scene".into(),
            last_scene: String::new(),
        };
        save_session(&root, &session)?;
        assert_eq!(Project::open(&root)?.path, root.join("level.scene"));

        session.last_scene = "other.scene".into();
        save_session(&root, &session)?;
        assert_eq!(Project::open(&root)?.path, root.join("other.scene"));

        session.last_scene = "../escape.scene".into();
        save_session(&root, &session)?;
        assert_eq!(Project::open(&root)?.path, root.join("level.scene"));
        Ok(())
    }

    #[test]
    fn grouping_preserves_sibling_poses_and_references() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut project = Project::open(directory.path())?;
        let left = project.add("Left", Some(0));
        let right = project.add("Right", Some(0));
        let grandchild = project.add("Grandchild", Some(left));
        project.group_selection.extend([right, grandchild]);
        assert!(project.group_siblings().is_err());
        assert_eq!(project.document.nodes.len(), 4);
        project.document.nodes[left].transform.position = [-12.0, 3.0];
        project.attach(left, &directory.path().join("Mover.ts"), "Mover")?;
        project.document.nodes[left].scripts[0].values.insert(
            "targets".into(),
            PropertyValue::Nodes(vec![right, grandchild]),
        );
        project.group_selection = BTreeSet::from([left, right]);
        project.group_siblings()?;
        project.save()?;
        let reopened = Project::open(&project.path)?;
        let nodes = &reopened.document.nodes;
        assert_eq!(nodes[1].name, "Group");
        assert_eq!(nodes[2].parent, Some(1));
        assert_eq!(nodes[4].parent, Some(1));
        assert_eq!(nodes[2].transform.position, [-12.0, 3.0]);
        assert!(
            matches!(&nodes[2].scripts[0].values["targets"], PropertyValue::Nodes(targets) if targets == &[4,3])
        );
        Ok(())
    }

    /// Group deletion removes overlapping subtrees and rebases surviving references.
    #[test]
    fn delete_selection_rebases_surviving_references() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut project = Project::open(directory.path())?;
        let frame = project.add("Frame", Some(0));
        let child = project.add("Child", Some(frame));
        let sibling = project.add("Sibling", Some(0));
        let survivor = project.add("Survivor", Some(0));
        project.attach(0, &directory.path().join("Targets.ts"), "Targets")?;
        project.document.nodes[0].scripts[0].values.insert(
            "nodes".into(),
            PropertyValue::Nodes(vec![child, sibling, survivor]),
        );
        project.group_selection = BTreeSet::from([frame, child, sibling]);
        let revision = project.revision;
        project.remove_selection()?;
        assert_eq!(project.revision, revision + 1);
        assert_eq!(project.document.nodes.len(), 2);
        assert_eq!(project.document.nodes[1].name, "Survivor");
        assert!(matches!(
            &project.document.nodes[0].scripts[0].values["nodes"],
            PropertyValue::Nodes(indices) if indices == &[1]
        ));
        Ok(())
    }

    #[test]
    fn adding_from_a_node_palette_uses_the_selected_node_or_scene_root() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut project = Project::open(directory.path())?;
        let root = project.add_to_selection("Sprite");
        assert_eq!(project.document.nodes[root].parent, Some(0));

        let child = project.add_to_selection("Text");
        assert_eq!(project.document.nodes[child].parent, Some(root));

        project.selected = None;
        let fallback = project.add_to_selection("Empty Node");
        assert_eq!(project.document.nodes[fallback].parent, Some(0));
        Ok(())
    }

    #[test]
    fn scene_save_round_trips_joints_and_node_removal_rebases_them() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut project = Project::open(directory.path())?;
        let mut bodies = Vec::new();
        for _ in 0..3 {
            let node = project.add("Cube 3D", Some(0));
            project.document.nodes[node]
                .spatial
                .as_mut()
                .context("cube has a spatial component")?
                .body = Body::Fixed;
            bodies.push(node);
        }
        assert_eq!(project.add_joint(), Some(0));
        project.document.joints[0].kind = JointKind::Hinge;
        project.document.joints.push(JointFile {
            a: bodies[1],
            b: bodies[2],
            kind: JointKind::Slider,
            anchor_a: [0.; 3],
            anchor_b: [1., 0., 0.],
            axis: [1., 0., 0.],
        });
        project.save()?;
        assert!(!project.dirty);

        let mut reopened = Project::open(&project.path)?;
        assert_eq!(reopened.document.joints.len(), 2);
        assert_eq!(reopened.document.joints[0].kind, JointKind::Hinge);
        reopened.remove(bodies[0])?;
        assert_eq!(reopened.document.joints.len(), 1);
        assert_eq!(reopened.document.joints[0].a, bodies[1] - 1);
        assert_eq!(reopened.document.joints[0].b, bodies[2] - 1);
        assert_eq!(reopened.document.joints[0].kind, JointKind::Slider);
        reopened.save()?;
        Ok(())
    }

    #[test]
    fn hierarchy_edits_preserve_attachments_and_animation_bindings() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut project = Project::open(directory.path())?;
        let parent = project.add("Parent", Some(0));
        let child = project.add("Child", Some(parent));
        let destination = project.add("Destination", Some(0));
        project.attach(parent, &directory.path().join("Mover.ts"), "Mover")?;
        project.document.nodes[parent].scripts[0]
            .values
            .insert("target".into(), PropertyValue::Node(child));
        project.document.animations.push(Clip {
            name: "Track".into(),
            sample_rate: 60,
            duration: 30,
            speed: 1.0,
            wrap: Wrap::Once,
            tracks: vec![Track {
                node: child,
                property: Property::X,
                interpolation: Interpolation::Linear,
                keys: vec![Key {
                    frame: 0,
                    value: 3.0,
                    tangents: None,
                }],
            }],
            events: Vec::new(),
        });
        assert!(project.reparent(parent, Some(child)).is_err());
        project.reparent(parent, Some(destination))?;
        assert_eq!(project.document.nodes[2].parent, Some(1));
        assert_eq!(project.document.nodes[3].parent, Some(2));
        assert_eq!(project.document.animations[0].tracks[0].node, 3);
        assert!(matches!(
            project.document.nodes[2].scripts[0].values["target"],
            PropertyValue::Node(3)
        ));
        project.duplicate(2)?;
        assert!(matches!(
            project.document.nodes[4].scripts[0].values["target"],
            PropertyValue::Node(5)
        ));
        project.remove(3)?;
        assert!(project.document.nodes[2].scripts[0].values.is_empty());
        assert!(project.document.animations[0].tracks.is_empty());
        project.save()?;
        assert!(!project.dirty);
        assert_eq!(Project::open(&project.path)?.document.nodes.len(), 5);
        Ok(())
    }
}
