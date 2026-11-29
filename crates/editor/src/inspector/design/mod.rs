//! Figma-style Inspector sections for design elements.

use egui::{DragValue, Ui};
use engine_core::{
    assets::Assets,
    save::{
        NodeFile,
        noise::{MAX_LAYERS, Noise, NoiseLayer},
        visual::{
            Visual,
            design::{Constraint, DesignKind, Fill, TextAlign},
        },
    },
    scene::SpriteAppearance,
};

use crate::{assets_browser, strings};

fn section(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui) -> bool) -> bool {
    let mut changed = false;
    ui.collapsing(title, |ui| {
        changed = add(ui);
    });
    changed
}

fn field(ui: &mut Ui, value: &mut f32, prefix: &str, range: std::ops::RangeInclusive<f32>) -> bool {
    ui.add(DragValue::new(value).prefix(prefix).range(range).speed(0.5))
        .changed()
}

fn color(ui: &mut Ui, label: &str, value: &mut [u8; 4]) -> bool {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.color_edit_button_srgba_unmultiplied(value).changed()
    })
    .inner
}

fn constraint(ui: &mut Ui, label: &str, value: &mut Constraint) -> bool {
    let mut changed = false;
    egui::ComboBox::from_id_salt(label)
        .selected_text(format!("{label}: {value:?}"))
        .show_ui(ui, |ui| {
            for choice in [
                Constraint::Start,
                Constraint::End,
                Constraint::Center,
                Constraint::Both,
                Constraint::Scale,
            ] {
                changed |= ui
                    .selectable_value(value, choice, format!("{choice:?}"))
                    .changed();
            }
        });
    changed
}

/// Fill controls shared by design elements and standalone noise visuals.
pub(super) fn fill_ui(ui: &mut Ui, fill: &mut Fill, root: &std::path::Path) -> bool {
    let mode = match fill {
        Fill::Solid(_) => "Solid",
        Fill::Linear { .. } => "Gradient",
        Fill::Noise(_) => "Noise",
    };
    let mut next = mode;
    egui::ComboBox::from_id_salt("fill-mode")
        .selected_text(mode)
        .show_ui(ui, |ui| {
            for choice in ["Solid", "Gradient", "Noise"] {
                ui.selectable_value(&mut next, choice, choice);
            }
        });
    if next != mode {
        let start = match fill {
            Fill::Solid(color) => *color,
            Fill::Linear { start, .. } => *start,
            Fill::Noise(noise) => noise.low,
        };
        *fill = match next {
            "Gradient" => Fill::Linear {
                start,
                end: [255, 255, 255, 255],
                angle: 0.0,
            },
            "Noise" => Fill::Noise(Noise::default()),
            _ => Fill::Solid(start),
        };
        return true;
    }
    match fill {
        Fill::Solid(value) => color(ui, "Color", value),
        Fill::Linear { start, end, angle } => {
            let mut changed = color(ui, "From", start) | color(ui, "To", end);
            changed |= field(ui, angle, "Angle ", -360.0..=360.0);
            changed
        }
        Fill::Noise(noise) => noise_ui(ui, noise, root),
    }
}

/// Edits the base noise and its ordered color or texture overlays.
pub(super) fn noise_ui(ui: &mut Ui, noise: &mut Noise, root: &std::path::Path) -> bool {
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        for (label, value) in ["Width ", "Height "].into_iter().zip(&mut noise.size) {
            changed |= ui
                .add(DragValue::new(value).prefix(label).range(1..=4096))
                .changed();
        }
    });
    changed |= section(ui, "Base noise", |ui| {
        fractal_ui(
            ui,
            &mut noise.frequency,
            &mut noise.octaves,
            &mut noise.seed,
            &mut noise.roughness,
        ) | color(ui, "Low", &mut noise.low)
            | color(ui, "High", &mut noise.high)
    });
    let mut swap = None;
    let mut remove = None;
    let layer_count = noise.layers.len();
    for (index, layer) in noise.layers.iter_mut().enumerate() {
        let body = ui
            .push_id(index, |ui| {
                let response = ui.collapsing(format!("Layer {}", index + 1), |ui| {
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(index > 0, egui::Button::new("Move up"))
                            .clicked()
                        {
                            swap = Some((index, index - 1));
                        }
                        if ui
                            .add_enabled(index + 1 < layer_count, egui::Button::new("Move down"))
                            .clicked()
                        {
                            swap = Some((index, index + 1));
                        }
                        if ui.small_button("Remove").clicked() {
                            remove = Some(index);
                        }
                    });
                    layer_ui(ui, layer, root)
                });
                response.body_returned
            })
            .inner;
        changed |= body.unwrap_or(false);
    }
    if let Some((from, to)) = swap {
        noise.layers.swap(from, to);
        changed = true;
    }
    if let Some(index) = remove {
        noise.layers.remove(index);
        changed = true;
    }
    if ui
        .add_enabled(layer_count < MAX_LAYERS, egui::Button::new("Add layer"))
        .clicked()
    {
        noise.layers.push(NoiseLayer {
            seed: noise.seed.wrapping_add(noise.layers.len() as u32 + 1),
            mask: true,
            ..NoiseLayer::default()
        });
        changed = true;
    }
    if changed {
        noise.baked = None;
    }
    if let Some(path) = &noise.baked {
        ui.label(path.display().to_string());
        if ui.small_button(strings::CLEAR).clicked() {
            noise.baked = None;
            changed = true;
        }
    }
    let status_id = ui.id().with("noise-bake-status");
    if ui.button(strings::BAKE).clicked() {
        let result = noise
            .render_with_assets(root, &mut Assets::new(None))
            .and_then(|image| assets_browser::save_generated(root, "noise", &image));
        let error = match result {
            Ok(path) => {
                noise.baked = Some(path.strip_prefix(root).unwrap_or(&path).to_path_buf());
                changed = true;
                None
            }
            Err(error) => Some(format!("Bake failed. {error:#}")),
        };
        ui.data_mut(|data| data.insert_temp(status_id, error));
    }
    if let Some(message) = ui
        .data(|data| data.get_temp::<Option<String>>(status_id))
        .flatten()
    {
        ui.label(message);
    }
    changed
}

/// Edits parameters used by the base and overlay fractals.
fn fractal_ui(
    ui: &mut Ui,
    frequency: &mut f32,
    octaves: &mut u8,
    seed: &mut u32,
    roughness: &mut f32,
) -> bool {
    ui.horizontal_wrapped(|ui| {
        field(ui, frequency, "Scale ", 0.01..=100.0)
            | ui.add(DragValue::new(octaves).prefix("Octaves ").range(1..=8))
                .changed()
            | ui.add(DragValue::new(seed).prefix("Seed ").range(0..=u32::MAX))
                .changed()
            | field(ui, roughness, "Roughness ", 0.01..=1.0)
    })
    .inner
}

/// Edits sources, masking and appearance of one composited overlay.
fn layer_ui(ui: &mut Ui, layer: &mut NoiseLayer, root: &std::path::Path) -> bool {
    let mut changed = false;
    if let Some(path) = super::asset_drop(ui, strings::DROP_PNG, &["png"], root) {
        layer.texture = Some(path);
        changed = true;
    }
    if let Some(path) = &layer.texture {
        ui.label(path.display().to_string());
        if ui.small_button("Use colors").clicked() {
            layer.texture = None;
            changed = true;
        }
    }
    changed |= ui.checkbox(&mut layer.mask, "Noise mask").changed();
    changed |= ui
        .add(egui::Slider::new(&mut layer.opacity, 0.0..=1.0).text("Opacity"))
        .changed();
    if layer.texture.is_none() {
        changed |= color(ui, "Low", &mut layer.low);
        changed |= color(ui, "High", &mut layer.high);
    }
    if layer.texture.is_none() || layer.mask {
        changed |= fractal_ui(
            ui,
            &mut layer.frequency,
            &mut layer.octaves,
            &mut layer.seed,
            &mut layer.roughness,
        );
        changed |= ui
            .horizontal_wrapped(|ui| {
                field(ui, &mut layer.lacunarity, "Lacunarity ", 1.0..=4.0)
                    | field(ui, &mut layer.distortion, "Distortion ", 0.0..=10.0)
            })
            .inner;
    }
    changed
}

/// Draws the Figma-like Design panel for the selected node.
pub(super) fn show(
    ui: &mut Ui,
    node: &mut NodeFile,
    appearance: &mut SpriteAppearance,
    root: &std::path::Path,
) -> bool {
    let (design, transform) = match (&mut node.visual, &mut node.transform) {
        (Some(Visual::Design(design)), transform) => (design, transform),
        _ => return false,
    };
    let mut changed = false;
    let kind = design.kind;

    changed |= section(ui, strings::POSITION_AND_SIZE, |ui| {
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            changed |= field(ui, &mut transform.position[0], "X ", -4096.0..=4096.0);
            changed |= field(ui, &mut transform.position[1], "Y ", -4096.0..=4096.0);
        });
        ui.horizontal_wrapped(|ui| {
            changed |= field(ui, &mut design.size[0], "W ", 1.0..=4096.0);
            changed |= field(ui, &mut design.size[1], "H ", 1.0..=4096.0);
        });
        ui.horizontal_wrapped(|ui| {
            changed |= field(
                ui,
                &mut transform.rotation,
                strings::ROTATION,
                -360.0..=360.0,
            );
            if matches!(kind, DesignKind::Rectangle | DesignKind::Frame) {
                changed |= field(ui, &mut design.corner, "R ", 0.0..=2048.0);
            }
        });
        changed
    });

    changed |= section(ui, strings::CONSTRAINTS, |ui| {
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            changed |= constraint(ui, "H", &mut design.constraints[0]);
            changed |= constraint(ui, "V", &mut design.constraints[1]);
        });
        changed
    });

    if design.kind.is_container() {
        changed |= section(ui, strings::AUTO_LAYOUT, |ui| {
            let mut changed = false;
            changed |= ui.checkbox(&mut design.layout.enabled, "Enabled").changed();
            if design.layout.enabled {
                changed |= ui
                    .checkbox(&mut design.layout.horizontal, "Horizontal")
                    .changed();
                ui.horizontal_wrapped(|ui| {
                    changed |= field(ui, &mut design.layout.gap, "Gap ", 0.0..=4096.0);
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label("Padding L T R B");
                    for value in &mut design.layout.padding {
                        changed |= field(ui, value, "", -512.0..=512.0);
                    }
                });
                changed |= field(ui, &mut design.layout.align, "Align ", 0.0..=1.0);
            }
            changed |= ui
                .checkbox(&mut design.clips_content, "Clip content")
                .changed();
            changed
        });
    }

    if kind == DesignKind::Text {
        changed |= section(ui, strings::TEXT, |ui| {
            let mut changed = ui.text_edit_singleline(&mut design.text).changed();
            changed |= ui
                .add(
                    DragValue::new(&mut design.font_size)
                        .range(1..=256)
                        .prefix("Size "),
                )
                .changed();
            egui::ComboBox::from_id_salt("design-text-align")
                .selected_text(format!("{:?}", design.text_align))
                .show_ui(ui, |ui| {
                    for (choice, label) in [
                        (TextAlign::Start, "Start"),
                        (TextAlign::Center, "Center"),
                        (TextAlign::End, "End"),
                    ] {
                        changed |= ui
                            .selectable_value(&mut design.text_align, choice, label)
                            .changed();
                    }
                });
            changed |= color(ui, "Color", &mut design.text_color);
            changed |= ui
                .checkbox(&mut design.text_auto_height, "Auto height")
                .changed();
            changed |= ui
                .add_enabled(
                    !design.text_auto_height,
                    egui::Checkbox::new(&mut design.text_auto_fit, "Shrink text to fit"),
                )
                .changed();
            changed |= field(ui, &mut design.text_wrap, "Wrap ", 0.0..=4096.0);
            changed
        });
    }

    if matches!(kind, DesignKind::Image) {
        changed |= section(ui, strings::IMAGE, |ui| {
            let mut changed = false;
            if let Some(path) = super::asset_drop(ui, strings::DROP_PNG, &["png"], root) {
                design.png = Some(path);
                changed = true;
            }
            if design.png.is_some() && ui.small_button(strings::CLEAR).clicked() {
                design.png = None;
                changed = true;
            }
            changed
        });
    }

    changed |= section(ui, strings::FILL, |ui| fill_ui(ui, &mut design.fill, root));

    changed |= section(ui, strings::STROKE, |ui| {
        let mut enabled = design.stroke.color[3] > 0 || design.stroke.width > 0.0;
        let mut changed = ui.checkbox(&mut enabled, "Enabled").changed();
        if enabled {
            if design.stroke.color[3] == 0 {
                design.stroke.color = [255, 255, 255, 255];
                changed = true;
            }
            if design.stroke.width <= 0.0 {
                design.stroke.width = 1.0;
                changed = true;
            }
            changed |= color(ui, "Color", &mut design.stroke.color);
            changed |= field(ui, &mut design.stroke.width, "Width ", 0.0..=256.0);
        } else if design.stroke.color[3] > 0 || design.stroke.width > 0.0 {
            design.stroke = Default::default();
            changed = true;
        }
        changed
    });

    changed |= section(ui, strings::EFFECTS, |ui| {
        let mut changed = false;
        let mut shadow = design.shadow.is_some();
        changed |= ui.checkbox(&mut shadow, "Drop shadow").changed();
        if shadow && design.shadow.is_none() {
            design.shadow = Some(Default::default());
            changed = true;
        }
        if !shadow && design.shadow.is_some() {
            design.shadow = None;
            changed = true;
        }
        if let Some(effect) = &mut design.shadow {
            changed |= color(ui, "Color", &mut effect.color);
            ui.horizontal_wrapped(|ui| {
                for value in &mut effect.offset {
                    changed |= field(ui, value, "", -512.0..=512.0);
                }
            });
            changed |= field(ui, &mut effect.blur, "Blur ", 0.0..=256.0);
        }
        changed |= field(ui, &mut design.blur, "Layer blur ", 0.0..=256.0);
        changed
    });

    changed |= section(ui, strings::APPEARANCE, |ui| {
        let mut changed = ui
            .add(
                DragValue::new(&mut appearance.opacity)
                    .range(0..=255)
                    .prefix("Opacity "),
            )
            .changed();
        changed |= ui
            .add(DragValue::new(&mut appearance.layer).prefix("Layer "))
            .changed();
        changed
    });

    changed
}
