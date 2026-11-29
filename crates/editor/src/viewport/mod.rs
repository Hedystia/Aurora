//! Pan, zoom, 3D orbit, sprite previews, picking and Game view presentation.

mod collider;

mod snapping;
mod spatial;

use std::collections::HashMap;

use egui::{
    Color32, Mesh, Pos2, Rect, Response, Sense, TextureHandle, TextureOptions, Ui, Vec2, pos2, vec2,
};
use engine_core::{
    assets::{AssetId, Assets},
    save::CameraSelection,
    scene::{Affine2D, NodeState, SpriteAppearance, Transform2D, spatial::Role},
};
use glam::Vec3;

use crate::{
    Editor,
    node_tree::Drag,
    project::alignment::{Edge, local_translation, visual_bounds},
    strings, theme,
};

pub(super) struct Viewport {
    assets: Assets,
    textures: HashMap<AssetId, TextureHandle>,
    nodes: Vec<NodeState>,
    revision: u64,
    cursor: Option<(usize, f64)>,
    pan: Vec2,
    zoom: f32,
    error: Option<String>,
    game_focus: bool,
    /// Camera, tools, snapping and drag state of the 3D view.
    pub(super) spatial: spatial::State,
    /// Look through the scene's active camera instead of the free-fly view.
    pub(super) camera_preview: bool,
    /// Camera node to look through, overriding the scene's selection while previewing.
    pub(super) preview_camera: Option<usize>,
    two_d_drag: Option<TwoDDrag>,
    editing_text: Option<usize>,
    focus_text_edit: bool,
}

#[derive(Clone)]
struct TwoDDrag {
    index: usize,
    start_transform: Transform2D,
    start_world: Affine2D,
    start_pointer_local: [f32; 2],
    size: [f32; 2],
    scale_corner: Option<usize>,
    scale_handle: Option<[f32; 2]>,
    text_sizes: Option<Vec<u32>>,
    frame: Option<std::sync::Arc<FrameDrag>>,
}

struct FrameDrag {
    size: [f32; 2],
    appearance: SpriteAppearance,
    children: Vec<(usize, Transform2D)>,
}

impl Default for Viewport {
    fn default() -> Self {
        Self {
            assets: Assets::new(None),
            textures: HashMap::new(),
            nodes: Vec::new(),
            revision: 0,
            cursor: None,
            pan: Vec2::ZERO,
            zoom: 1.0,
            error: None,
            game_focus: true,
            spatial: spatial::State::default(),
            camera_preview: false,
            preview_camera: None,
            two_d_drag: None,
            editing_text: None,
            focus_text_edit: false,
        }
    }
}

impl Viewport {
    /// Enters camera view through a specific camera node.
    pub(super) fn look_through_camera(&mut self, index: usize) {
        self.camera_preview = true;
        self.preview_camera = Some(index);
    }
}

/// Scene camera picker. Accepts a Camera 3D node dropped from the node tree.
fn camera_selector(ui: &mut Ui, editor: &mut Editor) {
    let current = editor.project.document.camera;
    let cameras: Vec<(usize, String)> = editor
        .project
        .document
        .nodes
        .iter()
        .enumerate()
        .filter(|(_, node)| {
            node.spatial
                .as_ref()
                .is_some_and(|spatial| spatial.role == Role::Camera)
        })
        .map(|(index, node)| (index, node.name.clone()))
        .collect();
    let caption = match current {
        CameraSelection::Node(index) => cameras
            .iter()
            .find(|(camera, _)| *camera == index)
            .map(|(_, name)| name.clone())
            .unwrap_or_else(|| strings::CAMERA_MISSING.to_owned()),
        _ => strings::NO_CAMERA.to_owned(),
    };
    let none_selected = !matches!(current, CameraSelection::Node(_));
    let mut selected = None;
    let response = egui::ComboBox::from_id_salt("scene-camera")
        .selected_text(caption)
        .show_ui(ui, |ui| {
            if ui
                .selectable_label(none_selected, strings::NO_CAMERA)
                .clicked()
            {
                selected = Some(CameraSelection::Flat);
            }
            for (index, name) in &cameras {
                if ui
                    .selectable_label(current == CameraSelection::Node(*index), name)
                    .clicked()
                {
                    selected = Some(CameraSelection::Node(*index));
                }
            }
        })
        .response;
    let camera_drop = |payload: &Drag| match payload {
        Drag::Node(index) => editor
            .project
            .document
            .nodes
            .get(*index)
            .and_then(|node| node.spatial.as_ref())
            .is_some_and(|spatial| spatial.role == Role::Camera),
        Drag::New(name) => crate::inspector::spatial::PRESETS
            .iter()
            .any(|(label, role)| label == name && *role == Role::Camera),
        _ => false,
    };
    if let Some(payload) = response.dnd_hover_payload::<Drag>() {
        crate::icons::paint_drop_frame(ui.painter(), response.rect, camera_drop(payload.as_ref()));
    }
    if let Some(payload) = response.dnd_release_payload::<Drag>()
        && camera_drop(payload.as_ref())
    {
        match payload.as_ref() {
            Drag::Node(index) => selected = Some(CameraSelection::Node(*index)),
            Drag::New(name) => {
                let index = editor.project.add(name, None);
                crate::viewport::place_new(editor, index);
                selected = Some(CameraSelection::Node(index));
            }
            _ => {}
        }
    }
    if let Some(next) = selected
        && next != current
    {
        editor.project.document.camera = next;
        editor.project.changed();
    }
}

/// View through the preview camera, or the scene's selected camera.
fn camera_view(editor: &Editor, rect: Rect) -> Option<(spatial::View, usize)> {
    let wanted = editor
        .viewport
        .preview_camera
        .or(match editor.project.document.camera {
            CameraSelection::Node(index) => Some(index),
            _ => None,
        });
    let nodes = &editor.viewport.nodes;
    let worlds = engine_core::scene::spatial::matrices(nodes);
    let mut first = None;
    for node in nodes.iter().filter(|node| node.visible) {
        let Some(component) = &node.spatial else {
            continue;
        };
        if component.role != Role::Camera {
            continue;
        }
        let view = spatial::View::from_camera(worlds[&node.id], component.fov, rect);
        if wanted == Some(node.id.value() as usize) {
            return Some((view, node.id.value() as usize));
        }
        if first.is_none() {
            first = Some((view, node.id.value() as usize));
        }
    }
    first
}

/// Moves the camera node itself while looking through it, like Blender's
/// camera view: right-drag turns it, middle-drag and the wheel slide it, and
/// WASD/Q/E fly it.
fn move_camera_view(
    editor: &mut Editor,
    ui: &Ui,
    response: &Response,
    view: &spatial::View,
    index: usize,
) {
    let delta = ui.input(|input| input.pointer.delta());
    let scroll = ui.input(|input| input.smooth_scroll_delta.y);
    let mut translation = Vec3::ZERO;
    let mut rotation = [0.0_f32; 3];
    if response.dragged_by(egui::PointerButton::Secondary) {
        rotation[1] -= delta.x * 0.25;
        rotation[0] -= delta.y * 0.25;
    }
    if response.dragged_by(egui::PointerButton::Middle) {
        translation += (-view.right() * delta.x + view.up() * delta.y) * 0.02;
    }
    if scroll != 0.0 {
        translation += view.forward() * scroll * 0.02;
    }
    let down = |keys: &[egui::Key]| ui.input(|input| keys.iter().any(|key| input.key_down(*key)));
    let step = 0.1_f32;
    if down(&[egui::Key::W]) {
        translation += view.forward() * step;
    }
    if down(&[egui::Key::S]) {
        translation -= view.forward() * step;
    }
    if down(&[egui::Key::D]) {
        translation += view.right() * step;
    }
    if down(&[egui::Key::A]) {
        translation -= view.right() * step;
    }
    if down(&[egui::Key::E]) {
        translation += Vec3::Y * step;
    }
    if down(&[egui::Key::Q]) {
        translation -= Vec3::Y * step;
    }
    if translation == Vec3::ZERO && rotation == [0.0; 3] {
        return;
    }
    let Some(spatial) = editor
        .project
        .document
        .nodes
        .get_mut(index)
        .and_then(|node| node.spatial.as_mut())
    else {
        return;
    };
    for (value, change) in spatial.position.iter_mut().zip(translation.to_array()) {
        *value += change;
    }
    for (value, change) in spatial.rotation.iter_mut().zip(rotation) {
        *value += change;
    }
    editor.project.changed();
}

pub(super) fn show(ui: &mut Ui, editor: &mut Editor) {
    {
        let viewport = &mut editor.viewport;
        let cursor = editor
            .animation_display
            .or_else(|| editor.timeline.cursor_for_preview());
        if viewport.revision != editor.project.revision || viewport.cursor != cursor {
            if viewport.revision != editor.project.revision {
                viewport.assets = Assets::new(None);
            }
            match editor.project.document.preview(
                &editor.project.root,
                &mut viewport.assets,
                cursor,
            ) {
                Ok(nodes) => {
                    let live: std::collections::HashSet<_> = nodes
                        .iter()
                        .flat_map(|node| {
                            [
                                node.sprite.map(|sprite| sprite.texture),
                                node.spatial
                                    .as_ref()
                                    .and_then(|spatial| spatial.material_texture()),
                            ]
                            .into_iter()
                            .flatten()
                        })
                        .collect();
                    viewport.textures.retain(|id, _| live.contains(id));
                    for id in live {
                        if let std::collections::hash_map::Entry::Vacant(entry) =
                            viewport.textures.entry(id)
                            && let Some(image) = viewport.assets.texture(id)
                        {
                            let pixels = egui::ColorImage::from_rgba_unmultiplied(
                                [image.width() as usize, image.height() as usize],
                                image.as_raw(),
                            );
                            entry.insert(ui.ctx().load_texture(
                                id.to_string(),
                                pixels,
                                TextureOptions::LINEAR,
                            ));
                        }
                    }
                    viewport.nodes = nodes;
                    viewport.error = None;
                }
                Err(error) => {
                    viewport.nodes.clear();
                    viewport.error = Some(error.to_string());
                }
            }
        }
        viewport.revision = editor.project.revision;
        viewport.cursor = cursor;
    }
    // The view follows the scene's content only; the camera picker selects the
    // game camera and never changes the editor's presentation.
    let three_d = editor
        .viewport
        .nodes
        .iter()
        .any(|node| node.spatial.is_some());
    egui::Frame::new()
        .fill(theme::SHELL)
        .corner_radius(theme::CONTROL_RADIUS)
        .inner_margin(egui::Margin::symmetric(6, 4))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut editor.preview.game_view, false, strings::SCENE);
                ui.selectable_value(&mut editor.preview.game_view, true, strings::GAME_VIEW);
                if editor.preview.game_view {
                    return;
                }
                ui.separator();
                if three_d {
                    spatial::toolbar(ui, &mut editor.viewport.spatial);
                    ui.separator();
                    if ui
                        .button(strings::FRAME_SELECTED)
                        .on_hover_text(strings::FRAME_TIP)
                        .clicked()
                    {
                        spatial::frame_selection(
                            &mut editor.viewport.spatial,
                            &editor.project,
                            &editor.viewport.nodes,
                        );
                    }
                }
                if ui.button(strings::FRAME_VIEW).clicked() {
                    editor.viewport.pan = Vec2::ZERO;
                    editor.viewport.zoom = 1.0;
                    editor.viewport.spatial.reset_camera();
                }
                if let Some(selected) = editor.project.selected {
                    if ui.button(strings::CENTER).clicked() {
                        editor
                            .project
                            .center_selection(&editor.viewport.nodes, false);
                    }
                    if editor.project.document.nodes[selected].parent.is_some()
                        && ui.button(strings::CENTER_IN_PARENT).clicked()
                    {
                        editor
                            .project
                            .center_selection(&editor.viewport.nodes, true);
                    }
                }
                if editor.project.group_selection.len() >= 2 {
                    ui.separator();
                    for (label, horizontal, edge) in [
                        ("Align left", true, Edge::Start),
                        ("Align centre", true, Edge::Center),
                        ("Align right", true, Edge::End),
                        ("Align top", false, Edge::Start),
                        ("Align middle", false, Edge::Center),
                        ("Align bottom", false, Edge::End),
                    ] {
                        if ui.button(label).clicked() {
                            editor.project.align_selection(
                                &editor.viewport.nodes,
                                horizontal,
                                edge,
                            );
                        }
                    }
                    if editor.project.group_selection.len() >= 3 {
                        if ui.button("Distribute H").clicked() {
                            editor
                                .project
                                .distribute_selection(&editor.viewport.nodes, true);
                        }
                        if ui.button("Distribute V").clicked() {
                            editor
                                .project
                                .distribute_selection(&editor.viewport.nodes, false);
                        }
                    }
                }
                if three_d {
                    camera_selector(ui, editor);
                } else {
                    ui.label(
                        egui::RichText::new(format!("{:.0}%", editor.viewport.zoom * 100.0)).weak(),
                    );
                }
            });
        });
    let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, theme::VIEWPORT);
    if !editor.viewport.spatial.flying() && editor.delete_nodes(&response, three_d) {
        editor.viewport.two_d_drag = None;
        editor.viewport.editing_text = None;
        ui.ctx().request_repaint();
        return;
    }
    let drop_hint = response.dnd_hover_payload::<Drag>().map(|payload| {
        (
            editor.drop_allowed(payload.as_ref(), None),
            crate::node_tree::drop_hint(payload.as_ref()),
        )
    });
    if editor.preview.game_view {
        if let Some(texture) = &editor.preview.texture {
            let size = texture.size_vec2();
            let factor = (rect.width() / size.x).min(rect.height() / size.y);
            let target = Rect::from_center_size(rect.center(), size * factor);
            painter.image(texture.id(), target, theme::UV_RECT, Color32::WHITE);
            // A Game view drag maps to the same press, move and release phases
            // a finger or mouse produces in the standalone player.
            if let Some(position) = response
                .interact_pointer_pos()
                .filter(|position| target.contains(*position))
            {
                let normalized = [
                    (position.x - target.left()) / target.width(),
                    (position.y - target.top()) / target.height(),
                ];
                if response.drag_started() {
                    response.request_focus();
                    editor.preview.touch(normalized);
                } else if response.dragged() {
                    editor.preview.pointer_move(normalized);
                } else if response.drag_stopped() {
                    editor.preview.pointer_release(normalized);
                } else if response.clicked() {
                    response.request_focus();
                    editor.preview.touch(normalized);
                    editor.preview.pointer_release(normalized);
                }
            }
            // Real multi-touch devices give the Game view one contact per finger.
            let touches = ui.input(|input| {
                input
                    .events
                    .iter()
                    .filter_map(|event| match event {
                        egui::Event::Touch { id, phase, pos, .. } => Some((*id, *phase, *pos)),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            });
            for (id, phase, position) in touches {
                if phase == egui::TouchPhase::Start && !target.contains(position) {
                    continue;
                }
                let id = (id.0 % u64::from(u16::MAX)) as u16;
                let normalized = [
                    ((position.x - target.left()) / target.width()).clamp(0.0, 1.0),
                    ((position.y - target.top()) / target.height()).clamp(0.0, 1.0),
                ];
                match phase {
                    egui::TouchPhase::Start => editor.preview.touch_point(id, normalized),
                    egui::TouchPhase::Move => editor.preview.touch_move(id, normalized),
                    egui::TouchPhase::End => editor.preview.touch_end(id, normalized),
                    egui::TouchPhase::Cancel => editor.preview.touch_cancel(id),
                }
            }
            let focused = ui.input(|input| input.focused);
            if editor.viewport.game_focus && !focused {
                // The editor window lost focus mid-drag: release every contact.
                editor.preview.cancel_pointers();
            }
            editor.viewport.game_focus = focused;
            if let Some(position) = response
                .hover_pos()
                .filter(|position| target.contains(*position))
            {
                let delta = ui.input(|input| input.smooth_scroll_delta);
                if delta != egui::Vec2::ZERO {
                    editor.preview.wheel(
                        [
                            (position.x - target.left()) / target.width(),
                            (position.y - target.top()) / target.height(),
                        ],
                        [delta.x, delta.y],
                    );
                }
            }
            if response.lost_focus() {
                editor.preview.cancel_pointers();
            }
            if response.has_focus() {
                let keys = ui.input(|input| {
                    input
                        .events
                        .iter()
                        .filter_map(|event| match event {
                            egui::Event::Key {
                                key,
                                physical_key,
                                pressed,
                                repeat: false,
                                ..
                            } => Some((preview_key(physical_key.unwrap_or(*key))?, *pressed)),
                            _ => None,
                        })
                        .collect::<Vec<_>>()
                });
                for (key, pressed) in keys {
                    if pressed {
                        editor.preview.input(key.preview_byte());
                    } else {
                        editor.preview.key_up(key);
                    }
                }
            }
        } else {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                strings::GAME_EMPTY,
                theme::font(),
                theme::TEXT,
            );
        }
        return;
    }

    if editor.viewport.camera_preview && ui.input(|input| input.key_pressed(egui::Key::Escape)) {
        editor.viewport.camera_preview = false;
        editor.viewport.preview_camera = None;
    }
    let mut preview_view = if three_d && editor.viewport.camera_preview {
        camera_view(editor, rect)
    } else {
        None
    };
    if let Some((view, index)) = preview_view {
        move_camera_view(editor, ui, &response, &view, index);
        preview_view = camera_view(editor, rect);
    }
    let viewport = &mut editor.viewport;
    if preview_view.is_some() {
        // Navigation drives the camera node itself through move_camera_view.
    } else if three_d {
        spatial::navigate(ui, &response, &mut viewport.spatial, rect, &viewport.nodes);
        spatial::shortcuts(
            ui,
            &mut viewport.spatial,
            &mut editor.project,
            &viewport.nodes,
        );
    } else {
        if response.dragged_by(egui::PointerButton::Secondary)
            || response.dragged_by(egui::PointerButton::Middle)
        {
            viewport.pan += ui.input(|input| input.pointer.delta());
        }
        if response.hovered() {
            let scroll = ui.input(|input| input.smooth_scroll_delta.y);
            viewport.zoom = (viewport.zoom * (scroll * theme::ZOOM_FACTOR).exp())
                .clamp(theme::MIN_ZOOM, theme::MAX_ZOOM);
        }
    }
    let center = rect.center() + if three_d { Vec2::ZERO } else { viewport.pan };
    let [w, h] = editor
        .project
        .document
        .display
        .unwrap_or_default()
        .resolution;
    let design_size = vec2(w as f32, h as f32);
    let camera = editor.project.document.display.unwrap_or_default().camera();
    let zoom = if three_d { 1.0 } else { viewport.zoom };
    let [sx, sy] = camera
        .scale_for_size([rect.width(), rect.height()])
        .map(|axis| (axis * zoom).max(theme::MIN_SCALE));
    let design_scale = vec2(sx, sy);
    let design = Rect::from_center_size(center, design_size * design_scale);
    let spatial_view = preview_view.map(|(view, _)| view).unwrap_or_else(|| {
        spatial::View::new(viewport.spatial.camera, if three_d { rect } else { design })
    });
    if three_d {
        spatial::backdrop(&painter, &spatial_view);
    } else {
        painter.rect_stroke(
            design,
            0.0,
            (theme::OUTLINE, theme::FRAME),
            egui::StrokeKind::Inside,
        );
        draw_rulers(&painter, rect, center, design_scale);
        painter.arrow(
            center,
            vec2(theme::GIZMO, 0.0),
            (theme::OUTLINE, theme::AXIS_X),
        );
        painter.arrow(
            center,
            vec2(0.0, -theme::GIZMO),
            (theme::OUTLINE, theme::AXIS_Y),
        );
    }
    if let Some((valid, hint)) = drop_hint {
        crate::icons::paint_drop_frame(&painter, design, valid);
        painter.text(
            pos2(rect.center().x, design.bottom() + 16.0),
            egui::Align2::CENTER_TOP,
            hint,
            theme::font(),
            if valid { theme::ACCEPT } else { theme::REJECT },
        );
    }
    let project = |[x, y]: [f32; 2]| center + vec2(x, -y) * design_scale;
    let unproject = |point: Pos2| {
        let delta = (point - center) / design_scale;
        [delta.x, -delta.y]
    };
    let sprite_painter = painter.with_clip_rect(if three_d {
        design.intersect(rect)
    } else {
        rect
    });
    let mut selected_2d_quad = None;
    let mut selected_text_rect = None;
    let mut scale_handles = Vec::new();
    let mut ordered: Vec<_> = viewport.nodes.iter().collect();
    ordered.sort_by_key(|node| node.appearance.map_or(0, |appearance| appearance.layer));
    let primary_started = response.drag_started_by(egui::PointerButton::Primary);
    let pick_position = if primary_started {
        ui.input(|input| input.pointer.press_origin())
    } else if response.clicked() {
        response.interact_pointer_pos()
    } else {
        None
    };
    let overlay = pick_position
        .filter(|pointer| sprite_painter.clip_rect().contains(*pointer))
        .and_then(|pointer| {
            pick_overlay(
                &ordered,
                pointer,
                unproject(pointer),
                project,
                editor.project.document.nodes.len(),
            )
        });
    let outcome = spatial::draw(
        ui,
        &painter,
        spatial_view,
        overlay.is_none().then_some(&response),
        spatial::DrawScene {
            nodes: &viewport.nodes,
            textures: &viewport.textures,
        },
        &mut viewport.spatial,
        &mut editor.project,
    );
    let keep_selection = outcome.keep_selection || ui.input(|input| input.modifiers.alt);
    let picked = overlay.or(outcome.picked);
    for state in ordered {
        let index = state.id.value() as usize;
        if !state.visible {
            continue;
        }
        let appearance = state.appearance.unwrap_or_default();
        let world = |point: [f32; 2]| project(state.world.point(point));
        let origin = world([0.0; 2]);

        if let Some(sprite) = state.sprite {
            let local_quads: Vec<_> = sprite.quads(appearance, state.draw_tick).collect();
            for local_corners in &local_quads {
                let corners = (*local_corners).map(world);
                if let Some(texture) = viewport.textures.get(&sprite.texture) {
                    let mut mesh = Mesh::with_texture(texture.id());
                    let [r, g, b, a] = appearance.color;
                    let alpha = (u16::from(a) * u16::from(appearance.opacity) / 255) as u8;
                    let tint = Color32::from_rgba_unmultiplied(r, g, b, alpha);
                    let vertex = |pos, [u, v]: [f32; 2]| egui::epaint::Vertex {
                        pos,
                        uv: pos2(u, v),
                        color: tint,
                    };
                    if let Some(clip) = &state.clip {
                        let polygon = clip.sprite((*local_corners).map(|p| state.world.point(p)));
                        mesh.vertices.extend(
                            polygon
                                .iter()
                                .map(|point| vertex(project(point.position), point.uv)),
                        );
                        for index in 1..(polygon.len() as u32).saturating_sub(1) {
                            mesh.indices.extend([0, index, index + 1]);
                        }
                    } else {
                        let uv = [[0.0, 0.0], [0.0, 1.0], [1.0, 0.0], [1.0, 1.0]];
                        mesh.vertices
                            .extend(corners.into_iter().zip(uv).map(|(p, uv)| vertex(p, uv)));
                        mesh.indices.extend([0, 1, 2, 2, 1, 3]);
                    }
                    sprite_painter.add(egui::Shape::mesh(mesh));
                }
                if editor.project.selected == Some(index) {
                    for [a, b] in [[0, 1], [1, 3], [3, 2], [2, 0]] {
                        painter.line_segment(
                            [corners[a], corners[b]],
                            (theme::OUTLINE, theme::ACCENT),
                        );
                    }
                }
            }
            if editor.project.selected == Some(index)
                && state.spatial.is_none()
                && let Some(local_corners) = local_quads.first()
            {
                let corners = (*local_corners).map(world);
                selected_2d_quad = Some((index, *local_corners));
                if matches!(
                    editor.project.document.nodes[index].visual,
                    Some(engine_core::save::visual::Visual::Text { .. })
                ) {
                    selected_text_rect = Some((index, bounds(corners).intersect(rect).shrink(1.0)));
                }
                for (corner, position) in corners.into_iter().enumerate() {
                    let handle_response = scale_handle(ui, index, corner, position);
                    if handle_response.hovered() || handle_response.dragged() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeNwSe);
                    }
                    let handle = Rect::from_center_size(position, Vec2::splat(9.0));
                    painter.rect_filled(handle, 1.0, theme::PANEL);
                    painter.rect_stroke(
                        handle,
                        1.0,
                        (theme::OUTLINE, theme::ACCENT),
                        egui::StrokeKind::Inside,
                    );
                    scale_handles.push((index, corner, handle_response));
                }
            }
        }
        if editor.project.selected == Some(index) && state.spatial.is_none() {
            cross(&painter, origin);
        }
    }
    if three_d && preview_view.is_none() {
        spatial::hud(
            &painter,
            &spatial_view,
            &viewport.spatial,
            response.hover_pos(),
        );
        spatial::view_gizmo(ui, rect, &mut viewport.spatial);
    }
    if let Some(index) = editor.project.selected
        && let Some(body) = editor
            .project
            .document
            .nodes
            .get(index)
            .and_then(|node| node.physics2d.as_ref())
        && let Some(node) = viewport
            .nodes
            .iter()
            .find(|node| node.id.value() == index as u64 && node.visible)
    {
        collider::outline(
            &painter,
            |point| project(node.world.point(point)),
            &body.collider,
        );
    }
    if let Some(error) = &viewport.error {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            error,
            theme::font(),
            theme::REJECT,
        );
    }
    if !three_d {
        painter.text(
            rect.left_bottom() + vec2(theme::PAD, -theme::PAD),
            egui::Align2::LEFT_BOTTOM,
            strings::VIEW_HINT,
            theme::font(),
            theme::TEXT,
        );
    }
    let scale_started = scale_handles
        .iter()
        .find(|(_, _, handle)| handle.drag_started_by(egui::PointerButton::Primary));
    if (response.clicked() || primary_started) && !keep_selection {
        editor.project.selected = picked;
        editor.project.group_selection.clear();
    }
    if let Some((index, corner, handle)) = scale_started {
        let local_corners = selected_2d_quad
            .filter(|(selected, _)| selected == index)
            .map(|(_, corners)| corners);
        if let (Some(state), Some(local_corners), Some(pointer)) = (
            viewport
                .nodes
                .iter()
                .find(|state| state.id.value() as usize == *index && state.spatial.is_none()),
            local_corners,
            ui.input(|input| input.pointer.press_origin())
                .or_else(|| handle.interact_pointer_pos()),
        ) {
            let point = local_corners[*corner];
            let signs = [
                if point[0] == 0.0 {
                    if *corner >= 2 { 1.0 } else { -1.0 }
                } else {
                    point[0].signum()
                },
                if point[1] == 0.0 {
                    if corner.is_multiple_of(2) { 1.0 } else { -1.0 }
                } else {
                    point[1].signum()
                },
            ];
            if let Some(pointer_local) = state.world.inverse_point(unproject(pointer)) {
                let size = state.sprite.map_or([1.0; 2], |sprite| sprite.size);
                viewport.two_d_drag = Some(TwoDDrag {
                    index: *index,
                    start_transform: editor.project.document.nodes[*index].transform,
                    start_world: state.world,
                    start_pointer_local: pointer_local,
                    size,
                    scale_corner: Some(*corner),
                    scale_handle: Some(signs),
                    text_sizes: text_sizes(&editor.project.document.nodes[*index].visual),
                    frame: match &editor.project.document.nodes[*index].visual {
                        Some(engine_core::save::visual::Visual::Design(element))
                            if element.kind
                                == engine_core::save::visual::design::DesignKind::Frame =>
                        {
                            Some(std::sync::Arc::new(FrameDrag {
                                size: element.size,
                                appearance: state.appearance.unwrap_or_default(),
                                children: editor
                                    .project
                                    .document
                                    .nodes
                                    .iter()
                                    .enumerate()
                                    .filter(|(_, node)| node.parent == Some(*index))
                                    .map(|(index, node)| (index, node.transform))
                                    .collect(),
                            }))
                        }
                        _ => None,
                    },
                });
                editor.project.selected = Some(*index);
            }
        }
    } else if primary_started && !keep_selection {
        viewport.two_d_drag = None;
        if let Some(pointer) = pick_position {
            let target = editor.project.selected;
            if let Some(index) = target
                && let Some(state) = viewport
                    .nodes
                    .iter()
                    .find(|state| state.id.value() as usize == index && state.spatial.is_none())
                && let Some(pointer_local) = state.world.inverse_point(unproject(pointer))
            {
                let size = state.sprite.map_or([1.0; 2], |sprite| sprite.size);
                viewport.two_d_drag = Some(TwoDDrag {
                    index,
                    start_transform: editor.project.document.nodes[index].transform,
                    start_world: state.world,
                    start_pointer_local: pointer_local,
                    size,
                    scale_corner: None,
                    scale_handle: None,
                    text_sizes: None,
                    frame: None,
                });
                editor.project.selected = Some(index);
            }
        }
    }
    let active_handle = viewport.two_d_drag.as_ref().and_then(|drag| {
        drag.scale_corner.and_then(|corner| {
            scale_handles
                .iter()
                .find(|(index, handle_corner, _)| *index == drag.index && *handle_corner == corner)
                .map(|(_, _, handle)| handle)
        })
    });
    let drag_active = active_handle
        .is_some_and(|handle| handle.dragged_by(egui::PointerButton::Primary))
        || (viewport
            .two_d_drag
            .as_ref()
            .is_some_and(|drag| drag.scale_corner.is_none())
            && response.dragged_by(egui::PointerButton::Primary));
    if drag_active && let Some(drag) = viewport.two_d_drag.clone() {
        let mut transform_changed = false;
        let mut frame_resize = None;
        {
            let node = &mut editor.project.document.nodes[drag.index];
            if let Some(signs) = drag.scale_handle {
                if let Some(pointer) = active_handle.and_then(egui::Response::interact_pointer_pos)
                    && let Some(pointer_local) = drag.start_world.inverse_point(unproject(pointer))
                {
                    let local_delta = [
                        pointer_local[0] - drag.start_pointer_local[0],
                        pointer_local[1] - drag.start_pointer_local[1],
                    ];
                    let uniform = ui.input(|input| input.modifiers.ctrl);
                    if let Some(frame) = &drag.frame
                        && let Some(corner) = drag.scale_corner
                    {
                        frame_resize = resized_frame(
                            frame.size,
                            frame.appearance,
                            corner,
                            local_delta,
                            uniform,
                        );
                    } else {
                        let mut next = scaled_axes(
                            drag.start_transform.scale,
                            signs,
                            local_delta,
                            drag.size,
                            uniform,
                        );
                        let resized_text = drag.text_sizes.as_ref().map(|sizes| {
                            let font_scale =
                                text_font_scale(drag.start_transform.scale, next, sizes);
                            next = next.map(|scale| scale / font_scale);
                            scaled_text_sizes(sizes, font_scale)
                        });
                        let mut text_changed = false;
                        if let (
                            Some(sizes),
                            Some(engine_core::save::visual::Visual::Text { spans, .. }),
                        ) = (resized_text, node.visual.as_mut())
                        {
                            for (span, size) in spans.iter_mut().zip(sizes) {
                                text_changed |= span.size != size;
                                span.size = size;
                            }
                        }
                        transform_changed = node.transform.scale != next || text_changed;
                        node.transform.scale = next;
                    }
                }
            } else if let Some(pointer) = response.interact_pointer_pos()
                && let Some(state) = viewport
                    .nodes
                    .iter()
                    .find(|state| state.id.value() as usize == drag.index)
            {
                let start = project(drag.start_world.point(drag.start_pointer_local));
                let delta = pointer - start;
                let parent = state
                    .parent
                    .and_then(|id| viewport.nodes.iter().find(|node| node.id == id));
                let targets = viewport.nodes.iter().filter_map(|node| {
                    let peer = node.id != state.id && node.parent == state.parent;
                    (node.visible && (peer || Some(node.id) == state.parent))
                        .then(|| visual_bounds(node, node.world, project))
                        .flatten()
                });
                let canvas = parent
                    .is_none_or(|parent| parent.sprite.is_none())
                    .then_some(design);
                let offset = if ui.input(|input| input.modifiers.ctrl) {
                    Vec2::ZERO
                } else {
                    let start_bounds = visual_bounds(state, drag.start_world, project)
                        .unwrap_or_else(|| {
                            Rect::from_center_size(
                                project(drag.start_world.point([0.0; 2])),
                                Vec2::ZERO,
                            )
                        });
                    let (offset, guides) = snapping::snap(
                        start_bounds.translate(delta),
                        canvas.into_iter().chain(targets),
                    );
                    snapping::draw(&painter, rect, guides);
                    offset
                };
                let world_delta = (delta + offset) / design_scale;
                let world_delta = [world_delta.x, -world_delta.y];
                let local_delta = local_translation(parent.map(|parent| parent.world), world_delta);
                if let Some([dx, dy]) = local_delta {
                    let [x, y] = drag.start_transform.position;
                    let next = [x + dx, y + dy];
                    transform_changed = node.transform.position != next;
                    node.transform.position = next;
                }
            }
        }
        if let Some((size, shift)) = frame_resize
            && let Some(frame) = &drag.frame
        {
            let parent = viewport
                .nodes
                .iter()
                .find(|state| state.id.value() as usize == drag.index)
                .and_then(|state| state.parent)
                .and_then(|id| viewport.nodes.iter().find(|node| node.id == id))
                .map(|parent| parent.world);
            let origin = drag.start_world.point([0.0; 2]);
            let moved = drag.start_world.point(shift);
            if let Some([dx, dy]) =
                local_translation(parent, [moved[0] - origin[0], moved[1] - origin[1]])
            {
                let [x, y] = drag.start_transform.position;
                let next = [x + dx, y + dy];
                let position = &mut editor.project.document.nodes[drag.index].transform.position;
                transform_changed = *position != next;
                *position = next;
                if editor
                    .project
                    .design_size(drag.index)
                    .is_some_and(|current| current != size)
                {
                    if let Some(engine_core::save::visual::Visual::Design(design)) =
                        editor.project.document.nodes[drag.index].visual.as_mut()
                    {
                        design.size = frame.size;
                    }
                    for &(index, original) in &frame.children {
                        editor.project.document.nodes[index].transform = original;
                    }
                    transform_changed |= !editor.project.resize_design(drag.index, size);
                }
            }
        }
        if transform_changed {
            editor.project.changed();
        }
    }
    if !ui.input(|input| input.pointer.primary_down())
        || response.drag_stopped_by(egui::PointerButton::Primary)
        || active_handle.is_some_and(|handle| handle.drag_stopped_by(egui::PointerButton::Primary))
    {
        viewport.two_d_drag = None;
    }
    if response.double_clicked()
        && let Some(index) = picked
        && matches!(
            editor.project.document.nodes[index].visual,
            Some(engine_core::save::visual::Visual::Text { .. })
        )
    {
        editor.project.selected = Some(index);
        viewport.editing_text = Some(index);
        viewport.focus_text_edit = true;
    } else if response.clicked()
        && viewport.editing_text.is_some()
        && response.interact_pointer_pos().is_some_and(|position| {
            selected_text_rect.is_none_or(|(_, rect)| !rect.contains(position))
        })
    {
        viewport.editing_text = None;
    }
    if let (Some(index), Some((rect_index, text_rect))) =
        (viewport.editing_text, selected_text_rect)
        && index == rect_index
        && let Some(engine_core::save::visual::Visual::Text { spans, .. }) =
            editor.project.document.nodes[index].visual.as_mut()
        && let Some(span) = spans.first_mut()
    {
        let response = ui.put(
            text_rect,
            egui::TextEdit::multiline(&mut span.text)
                .id_salt(("scene-text-edit", index))
                .font(egui::FontId::proportional(
                    (span.size as f32 * design_scale.y).clamp(10.0, 96.0),
                ))
                .text_color(theme::FOREGROUND)
                .frame(
                    egui::Frame::new()
                        .fill(theme::PANEL)
                        .stroke(egui::Stroke::new(theme::LINE, theme::ACCENT)),
                )
                .desired_width(text_rect.width()),
        );
        if viewport.focus_text_edit {
            response.request_focus();
            viewport.focus_text_edit = false;
        }
        if response.changed() {
            editor.project.changed();
        }
        if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
            viewport.editing_text = None;
        }
    }
    if let Some(payload) = response.dnd_release_payload::<Drag>() {
        let drop = response.interact_pointer_pos().map(unproject);
        let previous_nodes = editor.project.document.nodes.len();
        editor.drop_into(payload.as_ref(), None);
        if editor.project.document.nodes.len() > previous_nodes
            && let (Some(index), Some(position)) = (editor.project.selected, drop)
        {
            if editor.project.document.nodes[index].spatial.is_none() {
                editor.project.document.nodes[index].transform.position = position;
                editor.project.changed();
            } else if three_d {
                spatial::place(
                    &editor.viewport.spatial,
                    &editor.viewport.nodes,
                    &mut editor.project,
                    index,
                    response.interact_pointer_pos(),
                );
            }
        }
    }
}

/// Places a node just added from the library in front of the 3D camera.
pub(super) fn place_new(editor: &mut Editor, index: usize) {
    if editor
        .viewport
        .nodes
        .iter()
        .any(|node| node.spatial.is_some())
    {
        spatial::place(
            &editor.viewport.spatial,
            &editor.viewport.nodes,
            &mut editor.project,
            index,
            None,
        );
    }
}

fn scale_handle(ui: &mut Ui, index: usize, corner: usize, position: Pos2) -> egui::Response {
    ui.interact(
        Rect::from_center_size(position, Vec2::splat(20.0)),
        ui.make_persistent_id(("2d-scale-handle", index, corner)),
        Sense::drag(),
    )
}

/// Resizes a frame in design pixels while holding the opposite corner fixed.
fn resized_frame(
    size: [f32; 2],
    appearance: SpriteAppearance,
    corner: usize,
    delta: [f32; 2],
    uniform: bool,
) -> Option<([f32; 2], [f32; 2])> {
    let [skew_x, skew_y] = appearance.skew;
    let determinant = 1.0 - skew_x * skew_y;
    if determinant.abs() <= f32::EPSILON {
        return None;
    }
    let signs = [
        if corner < 2 { -1.0 } else { 1.0 },
        if corner.is_multiple_of(2) { 1.0 } else { -1.0 },
    ];
    let [dx, dy] = delta;
    let delta = [
        (dx - skew_x * dy) / determinant,
        (dy - skew_y * dx) / determinant,
    ];
    let mut next: [f32; 2] = std::array::from_fn(|axis| size[axis] + signs[axis] * delta[axis]);
    if uniform {
        let min = 1.0 / size[0].min(size[1]);
        let max = 4096.0 / size[0].max(size[1]);
        let factor = ((next[0] / size[0] + next[1] / size[1]) * 0.5).clamp(min, max);
        next = size.map(|value| value * factor);
    }
    next = next.map(|value| value.clamp(1.0, 4096.0));
    let opposite = 3 - corner;
    let previous = appearance.corners(size)[opposite];
    let resized = appearance.corners(next)[opposite];
    Some((next, [previous[0] - resized[0], previous[1] - resized[1]]))
}

fn scaled_axes(
    initial: [f32; 2],
    signs: [f32; 2],
    local_delta: [f32; 2],
    size: [f32; 2],
    uniform: bool,
) -> [f32; 2] {
    let uniform_factor = 1.0
        + (0..2)
            .map(|axis| signs[axis] * local_delta[axis] / size[axis].abs().max(1.0))
            .sum::<f32>()
            / 2.0;
    std::array::from_fn(|axis| {
        let factor = if uniform {
            uniform_factor
        } else {
            1.0 + signs[axis] * local_delta[axis] / size[axis].abs().max(1.0)
        };
        let direction = if initial[axis] < 0.0 { -1.0 } else { 1.0 };
        direction * (initial[axis].abs() * factor).clamp(theme::MIN_SCALE, 1e5)
    })
}

fn text_sizes(visual: &Option<engine_core::save::visual::Visual>) -> Option<Vec<u32>> {
    match visual {
        Some(engine_core::save::visual::Visual::Text { spans, .. }) => {
            Some(spans.iter().map(|span| span.size).collect())
        }
        _ => None,
    }
}

fn text_font_scale(initial: [f32; 2], target: [f32; 2], sizes: &[u32]) -> f32 {
    let Some(max_size) = sizes.iter().copied().max() else {
        return 1.0;
    };
    let min_scale = sizes
        .iter()
        .map(|size| 1.0 / *size as f32)
        .fold(0.0, f32::max);
    let max_scale = sizes
        .iter()
        .map(|size| 256.0 / *size as f32)
        .fold(f32::INFINITY, f32::min);
    let requested = (0..2)
        .map(|axis| target[axis].abs() / initial[axis].abs().max(theme::MIN_SCALE))
        .fold(0.0, f32::max);
    requested.clamp(min_scale, max_scale.min(256.0 / max_size as f32))
}

fn scaled_text_sizes(sizes: &[u32], factor: f32) -> Vec<u32> {
    sizes
        .iter()
        .map(|size| ((*size as f32 * factor).round() as u32).clamp(1, 256))
        .collect()
}

/// Returns the frontmost selectable 2D visual at the press position.
fn pick_overlay(
    ordered: &[&NodeState],
    pointer: Pos2,
    design_point: [f32; 2],
    project: impl Fn([f32; 2]) -> Pos2,
    authored_count: usize,
) -> Option<usize> {
    let mut origin_hit = None;
    for node in ordered.iter().rev() {
        let index = node.id.value() as usize;
        if !node.visible
            || node.spatial.is_some()
            || index >= authored_count
            || node
                .clip
                .as_ref()
                .is_some_and(|clip| !clip.contains(design_point))
        {
            continue;
        }
        if node.hits_sprite(design_point, node.draw_tick) {
            return Some(index);
        }
        if origin_hit.is_none() && project(node.world.point([0.0; 2])).distance(pointer) <= 8.0 {
            origin_hit = Some(index);
        }
    }
    origin_hit
}

fn bounds(corners: [Pos2; 4]) -> Rect {
    corners.into_iter().fold(Rect::NOTHING, |bounds, point| {
        Rect::from_min_max(bounds.min.min(point), bounds.max.max(point))
    })
}

fn preview_key(key: egui::Key) -> Option<engine_core::input::Key> {
    use engine_core::input::Key;
    Some(match key {
        egui::Key::Space => Key::Space,
        egui::Key::ArrowUp => Key::ArrowUp,
        egui::Key::Backspace => Key::Backspace,
        egui::Key::Enter => Key::Enter,
        egui::Key::Escape => Key::Escape,
        egui::Key::ArrowLeft => Key::ArrowLeft,
        egui::Key::ArrowRight => Key::ArrowRight,
        egui::Key::ArrowDown => Key::ArrowDown,
        egui::Key::Num0 => Key::Digit0,
        egui::Key::Num1 => Key::Digit1,
        egui::Key::Num2 => Key::Digit2,
        egui::Key::Num3 => Key::Digit3,
        egui::Key::Num4 => Key::Digit4,
        egui::Key::Num5 => Key::Digit5,
        egui::Key::Num6 => Key::Digit6,
        egui::Key::Num7 => Key::Digit7,
        egui::Key::Num8 => Key::Digit8,
        egui::Key::Num9 => Key::Digit9,
        egui::Key::A => Key::A,
        egui::Key::B => Key::B,
        egui::Key::C => Key::C,
        egui::Key::D => Key::D,
        egui::Key::E => Key::E,
        egui::Key::F => Key::F,
        egui::Key::G => Key::G,
        egui::Key::H => Key::H,
        egui::Key::I => Key::I,
        egui::Key::J => Key::J,
        egui::Key::K => Key::K,
        egui::Key::L => Key::L,
        egui::Key::M => Key::M,
        egui::Key::N => Key::N,
        egui::Key::O => Key::O,
        egui::Key::P => Key::P,
        egui::Key::Q => Key::Q,
        egui::Key::R => Key::R,
        egui::Key::S => Key::S,
        egui::Key::T => Key::T,
        egui::Key::U => Key::U,
        egui::Key::V => Key::V,
        egui::Key::W => Key::W,
        egui::Key::X => Key::X,
        egui::Key::Y => Key::Y,
        egui::Key::Z => Key::Z,
        _ => return None,
    })
}

fn ruler_step(scale: f32) -> f32 {
    let units = (theme::RULER_SPACING / scale).max(1.0);
    let magnitude = 10.0_f32.powf(units.log10().floor());
    [1.0, 2.0, 5.0, 10.0]
        .into_iter()
        .map(|factor| factor * magnitude)
        .find(|&step| step >= units)
        .unwrap_or(10.0 * magnitude)
}

/// Draws a grid and reference ticks using each axis's display scale.
fn draw_rulers(painter: &egui::Painter, rect: Rect, center: Pos2, scale: Vec2) {
    for axis in 0..2 {
        let step = ruler_step(scale[axis]);
        let spacing = step * scale[axis];
        let origin = center[axis];
        let start = ((rect.min[axis] - origin) / spacing).ceil() as i32;
        let end = ((rect.max[axis] - origin) / spacing).floor() as i32;
        for tick in start..=end {
            let coordinate = origin + tick as f32 * spacing;
            let mut from = rect.min;
            let mut to = rect.max;
            from[axis] = coordinate;
            to[axis] = coordinate;
            painter.line_segment([from, to], (theme::LINE, theme::GRID));
            let (guard, align, direction) = if axis == 0 {
                (theme::RULER_CORNER, egui::Align2::LEFT_TOP, 1.0)
            } else {
                (theme::PAD * 2.0, egui::Align2::LEFT_CENTER, -1.0)
            };
            if coordinate - rect.min[axis] >= guard {
                painter.text(
                    from + vec2(theme::PAD, 0.0),
                    align,
                    (tick as f32 * step * direction) as i64,
                    theme::font(),
                    theme::TEXT,
                );
            }
        }
    }
}

fn cross(painter: &egui::Painter, center: Pos2) {
    let size = theme::CROSS;
    painter.line_segment(
        [center - vec2(size, 0.0), center + vec2(size, 0.0)],
        (theme::OUTLINE, theme::ANCHOR),
    );
    painter.line_segment(
        [center - vec2(0.0, size), center + vec2(0.0, size)],
        (theme::OUTLINE, theme::ANCHOR),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A skewed and asymmetric frame keeps the far corner fixed while growing.
    #[test]
    fn frame_resize_keeps_opposite_corner_fixed() -> anyhow::Result<()> {
        let appearance = SpriteAppearance {
            anchor: [0.25, 0.75],
            skew: [0.5, 0.0],
            ..Default::default()
        };
        let size = [100.0, 60.0];
        let (next, shift) = resized_frame(size, appearance, 2, [24.0, 8.0], false)
            .ok_or_else(|| anyhow::anyhow!("Expected an invertible frame"))?;
        assert_eq!(next, [120.0, 68.0]);
        let old = appearance.corners(size)[1];
        let new = appearance.corners(next)[1];
        assert_eq!([new[0] + shift[0], new[1] + shift[1]], old);
        Ok(())
    }

    #[test]
    fn ruler_keeps_labels_apart_at_every_zoom() {
        for scale in [0.0003, 0.01, 0.06, 0.1, 1.0, 4.0, 32.0] {
            assert!(ruler_step(scale) * scale >= theme::RULER_SPACING - f32::EPSILON);
        }
    }

    #[test]
    fn corner_drag_scales_only_toward_the_dragged_sides() {
        assert_eq!(
            scaled_axes([1.0, 1.0], [1.0, 1.0], [25.0, 0.0], [100.0, 100.0], false),
            [1.25, 1.0]
        );
        assert_eq!(
            scaled_axes([2.0, 2.0], [-1.0, 1.0], [25.0, 50.0], [100.0, 100.0], false),
            [1.5, 3.0]
        );
        assert_eq!(
            scaled_axes(
                [1.0, 1.0],
                [-1.0, -1.0],
                [200.0, 200.0],
                [100.0, 100.0],
                false
            ),
            [theme::MIN_SCALE; 2]
        );
        assert_eq!(
            scaled_axes([1.0, 1.0], [1.0, 1.0], [25.0, 50.0], [100.0, 100.0], true),
            [1.375, 1.375]
        );
    }

    #[test]
    fn ctrl_can_toggle_uniform_scaling_during_a_drag() {
        let initial = [1.0, 1.0];
        let signs = [1.0, 1.0];
        let delta = [25.0, 50.0];
        let size = [100.0, 100.0];
        assert_eq!(scaled_axes(initial, signs, delta, size, false), [1.25, 1.5]);
        assert_eq!(
            scaled_axes(initial, signs, delta, size, true),
            [1.375, 1.375]
        );
    }

    #[test]
    fn text_resize_increases_raster_font_size_and_compensates_node_scale() {
        let sizes = [24, 32];
        let font_scale = text_font_scale([1.0, 1.0], [2.0, 1.5], &sizes);
        assert_eq!(font_scale, 2.0);
        assert_eq!(scaled_text_sizes(&sizes, font_scale), [48, 64]);
        assert_eq!([2.0 / font_scale, 1.5 / font_scale], [1.0, 0.75]);

        let shrink_scale = text_font_scale([1.0, 1.0], [0.5, 0.5], &sizes);
        assert_eq!(shrink_scale, 0.5);
        assert_eq!(scaled_text_sizes(&sizes, shrink_scale), [12, 16]);
    }

    #[test]
    fn scale_handle_registers_and_tracks_primary_pointer_drags() {
        let context = egui::Context::default();
        let mut started = false;
        let mut dragged = false;
        let mut run_frame = |events| {
            let _ = context.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(100.0, 100.0))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let response = scale_handle(ui, 0, 0, pos2(50.0, 50.0));
                    started |= response.drag_started_by(egui::PointerButton::Primary);
                    dragged |= response.dragged_by(egui::PointerButton::Primary);
                },
            );
        };
        run_frame(vec![egui::Event::PointerMoved(pos2(50.0, 50.0))]);
        run_frame(vec![egui::Event::PointerButton {
            pos: pos2(50.0, 50.0),
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::default(),
        }]);
        run_frame(vec![egui::Event::PointerMoved(pos2(60.0, 60.0))]);
        assert!(started);
        assert!(dragged);
    }
}
