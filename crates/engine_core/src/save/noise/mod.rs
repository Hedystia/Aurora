//! Deterministic procedural noise used by 2D visuals and 3D materials.
//!
//! Noise is generated from integer hashes, so the same document always
//! produces the same pixels without storing a random seed table. A baked PNG
//! can override generation once the editor exports it into the project.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use image::{Pixel, Rgba, RgbaImage};
use serde::{Deserialize, Serialize};

use crate::assets::Assets;

/// Maximum number of ordered overlays in a noise texture.
pub const MAX_LAYERS: usize = 8;

/// Fractal value-noise texture parameters.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Noise {
    /// Output dimensions in pixels.
    pub size: [u32; 2],
    /// Noise cells across 100 pixels.
    pub frequency: f32,
    /// Number of fractal octaves.
    pub octaves: u8,
    /// Deterministic seed.
    pub seed: u32,
    /// Amplitude multiplier per octave.
    pub roughness: f32,
    /// Color at noise zero.
    pub low: [u8; 4],
    /// Color at noise one.
    pub high: [u8; 4],
    /// Project-relative baked PNG, when one has been exported.
    pub baked: Option<PathBuf>,
    /// Ordered overlays, composited from first to last.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub layers: Vec<NoiseLayer>,
}

impl Default for Noise {
    fn default() -> Self {
        Self {
            size: [128, 128],
            frequency: 4.0,
            octaves: 4,
            seed: 1,
            roughness: 0.5,
            low: [32, 32, 40, 255],
            high: [220, 220, 235, 255],
            baked: None,
            layers: Vec::new(),
        }
    }
}

/// A fractal gradient-noise color ramp or UV-aligned PNG overlay.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct NoiseLayer {
    /// Noise cells across 100 pixels.
    pub frequency: f32,
    /// Number of fractal octaves.
    pub octaves: u8,
    /// Deterministic seed.
    pub seed: u32,
    /// Gain of consecutive octaves.
    pub roughness: f32,
    /// Frequency multiplier of consecutive octaves.
    pub lacunarity: f32,
    /// Coordinate warp amount.
    pub distortion: f32,
    /// Color at noise zero for procedural layers.
    pub low: [u8; 4],
    /// Color at noise one for procedural layers.
    pub high: [u8; 4],
    /// Uniform multiplier of straight alpha.
    pub opacity: f32,
    /// PNG to sample instead of the color ramp.
    pub texture: Option<PathBuf>,
    /// Multiply alpha by the noise factor.
    pub mask: bool,
}

impl Default for NoiseLayer {
    fn default() -> Self {
        Self {
            frequency: 4.0,
            octaves: 4,
            seed: 2,
            roughness: 0.5,
            lacunarity: 2.0,
            distortion: 0.0,
            low: [32, 32, 40, 255],
            high: [220, 220, 235, 255],
            opacity: 1.0,
            texture: None,
            mask: false,
        }
    }
}

impl Noise {
    /// Checks document settings independently of external resources.
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.size.iter().all(|value| (1..=4096).contains(value)),
            "Noise dimensions must be 1 to 4096 pixels"
        );
        validate_fractal(self.frequency, self.octaves, self.roughness)?;
        ensure!(
            self.layers.len() <= MAX_LAYERS,
            "Noise supports up to {MAX_LAYERS} overlays"
        );
        let mut work = u64::from(self.octaves);
        for layer in &self.layers {
            validate_fractal(layer.frequency, layer.octaves, layer.roughness)?;
            ensure!(
                (1.0..=4.0).contains(&layer.lacunarity),
                "Invalid noise lacunarity"
            );
            ensure!(
                (0.0..=10.0).contains(&layer.distortion),
                "Invalid noise distortion"
            );
            ensure!(
                (0.0..=1.0).contains(&layer.opacity),
                "Invalid noise opacity"
            );
            if let Some(path) = &layer.texture {
                ensure!(
                    !path.as_os_str().is_empty()
                        && path
                            .components()
                            .all(|part| matches!(part, std::path::Component::Normal(_))),
                    "Noise layer textures need a document-relative path"
                );
            }
            if layer.opacity > 0.0 && (layer.texture.is_none() || layer.mask) {
                work += u64::from(layer.octaves) + if layer.distortion > 0.0 { 2 } else { 0 };
            }
        }
        let pixels = u64::from(self.size[0]) * u64::from(self.size[1]);
        ensure!(
            pixels * work <= 4096 * 4096 * 8,
            "Noise size and layer detail exceed the rendering budget"
        );
        Ok(())
    }

    /// Gives staging and packaging access to all authored PNG references.
    pub(crate) fn assets_mut(&mut self) -> impl Iterator<Item = &mut PathBuf> {
        self.baked.iter_mut().chain(
            self.layers
                .iter_mut()
                .filter_map(|layer| layer.texture.as_mut()),
        )
    }

    /// Resolves a baked PNG or generates the current layered texture.
    pub(crate) fn resolve(&self, dir: &Path, assets: &mut Assets) -> Result<RgbaImage> {
        self.validate()?;
        if let Some(path) = &self.baked {
            let id = assets.import_file(&dir.join(path))?;
            return assets
                .texture(id)
                .cloned()
                .context("Missing baked noise texture");
        }
        self.render_with_assets(dir, assets)
    }

    /// Generates current settings from project assets, ignoring any earlier bake.
    pub fn render_with_assets(&self, dir: &Path, assets: &mut Assets) -> Result<RgbaImage> {
        self.validate()?;
        let ids = self
            .layers
            .iter()
            .map(|layer| {
                layer
                    .texture
                    .as_ref()
                    .filter(|_| layer.opacity > 0.0)
                    .map(|path| assets.import_file(&dir.join(path)))
                    .transpose()
            })
            .collect::<Result<Vec<_>>>()?;
        let layers = self
            .layers
            .iter()
            .zip(ids)
            .filter(|(layer, _)| layer.opacity > 0.0)
            .map(|(layer, id)| (layer, id.and_then(|id| assets.texture(id))));
        Ok(self.render_layers(layers))
    }

    /// Generates current settings without external layer textures.
    pub fn render(&self) -> Result<RgbaImage> {
        self.validate()?;
        ensure!(
            self.layers
                .iter()
                .all(|layer| layer.opacity == 0.0 || layer.texture.is_none()),
            "Noise layers with PNG sources require an asset directory"
        );
        Ok(self.render_layers(
            self.layers
                .iter()
                .filter(|layer| layer.opacity > 0.0)
                .map(|layer| (layer, None)),
        ))
    }

    /// Composites prepared layers over the backward-compatible base raster.
    fn render_layers<'a>(
        &self,
        layers: impl Iterator<Item = (&'a NoiseLayer, Option<&'a RgbaImage>)>,
    ) -> RgbaImage {
        let [width, height] = self.size;
        let mut image = RgbaImage::from_fn(width, height, |x, y| {
            let sample = self.sample(
                x as f32 * self.frequency / 100.0,
                y as f32 * self.frequency / 100.0,
            );
            ramp(self.low, self.high, (sample * 0.5 + 0.5).clamp(0.0, 1.0))
        });
        for (layer, texture) in layers {
            for (x, y, pixel) in image.enumerate_pixels_mut() {
                let t = if texture.is_none() || layer.mask {
                    layer.factor(x, y)
                } else {
                    1.0
                };
                let mut source = match texture {
                    Some(texture) => *texture
                        .get_pixel(x * texture.width() / width, y * texture.height() / height),
                    None => ramp(layer.low, layer.high, t),
                };
                let mask = if layer.mask { t } else { 1.0 };
                source[3] = (f32::from(source[3]) * layer.opacity * mask).round() as u8;
                pixel.blend(&source);
            }
        }
        image
    }

    /// Fractal value noise in roughly -1..1.
    fn sample(&self, x: f32, y: f32) -> f32 {
        let mut sum = 0.0_f32;
        let mut amplitude = 1.0_f32;
        let mut frequency = 1.0_f32;
        for _ in 0..self.octaves {
            sum += (value_noise(x * frequency, y * frequency, self.seed) * 2.0 - 1.0) * amplitude;
            frequency *= 2.0;
            amplitude *= self.roughness;
        }
        sum
    }
}

impl NoiseLayer {
    /// Evaluates normalized gradient noise at a pixel.
    fn factor(&self, x: u32, y: u32) -> f32 {
        let mut x = x as f32 * self.frequency / 100.0;
        let mut y = y as f32 * self.frequency / 100.0;
        if self.distortion > 0.0 {
            let dx = gradient_noise(x, y, self.seed.wrapping_add(1));
            let dy = gradient_noise(x, y, self.seed.wrapping_add(2));
            x += self.distortion * dx;
            y += self.distortion * dy;
        }
        let mut sum = 0.0;
        let mut weight = 0.0;
        let mut amplitude = 1.0;
        for _ in 0..self.octaves {
            sum += gradient_noise(x, y, self.seed) * amplitude;
            weight += amplitude;
            amplitude *= self.roughness;
            x *= self.lacunarity;
            y *= self.lacunarity;
        }
        (0.5 + 0.5 * sum / weight).clamp(0.0, 1.0)
    }
}

/// Checks the common fractal parameters on the base and overlays.
fn validate_fractal(frequency: f32, octaves: u8, roughness: f32) -> Result<()> {
    ensure!(
        (0.01..=100.0).contains(&frequency),
        "Noise frequency must be 0.01 to 100"
    );
    ensure!((1..=8).contains(&octaves), "Noise octaves must be 1 to 8");
    ensure!(
        (0.01..=1.0).contains(&roughness),
        "Noise roughness must be 0.01 to 1"
    );
    Ok(())
}

/// Interpolates straight-alpha color endpoints at a normalized factor.
fn ramp(low: [u8; 4], high: [u8; 4], t: f32) -> Rgba<u8> {
    Rgba(std::array::from_fn(|channel| {
        (low[channel] as f32 * (1.0 - t) + high[channel] as f32 * t) as u8
    }))
}

/// Evaluates two-dimensional Perlin-style gradient noise with quintic interpolation.
fn gradient_noise(x: f32, y: f32, seed: u32) -> f32 {
    const DIAGONAL: f32 = std::f32::consts::FRAC_1_SQRT_2;
    const GRADIENTS: [[f32; 2]; 8] = [
        [1.0, 0.0],
        [-1.0, 0.0],
        [0.0, 1.0],
        [0.0, -1.0],
        [DIAGONAL, DIAGONAL],
        [-DIAGONAL, DIAGONAL],
        [DIAGONAL, -DIAGONAL],
        [-DIAGONAL, -DIAGONAL],
    ];
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let fx = x - ix as f32;
    let fy = y - iy as f32;
    let smooth = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let corner = |dx, dy| {
        let [gx, gy] = GRADIENTS[(hash(ix + dx, iy + dy, seed) & 7) as usize];
        gx * (fx - dx as f32) + gy * (fy - dy as f32)
    };
    let sx = smooth(fx);
    let sy = smooth(fy);
    let top = corner(0, 0) * (1.0 - sx) + corner(1, 0) * sx;
    let bottom = corner(0, 1) * (1.0 - sx) + corner(1, 1) * sx;
    (top * (1.0 - sy) + bottom * sy) * std::f32::consts::SQRT_2
}

/// Hashes lattice coordinates and a seed into reproducible bits.
fn hash(x: i32, y: i32, seed: u32) -> u32 {
    let mut value = (x as u32).wrapping_mul(0x9E37_79B9)
        ^ (y as u32).wrapping_mul(0x85EB_CA6B)
        ^ seed.wrapping_mul(0xC2B2_AE3D);
    value ^= value >> 16;
    value = value.wrapping_mul(0x7FEB_352D);
    value ^= value >> 15;
    value
}

/// Evaluates the legacy interpolated lattice values.
fn value_noise(x: f32, y: f32, seed: u32) -> f32 {
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let fx = x - ix as f32;
    let fy = y - iy as f32;
    let sx = fx * fx * (3.0 - 2.0 * fx);
    let sy = fy * fy * (3.0 - 2.0 * fy);
    let corner = |dx, dy| hash(ix + dx, iy + dy, seed) as f32 / u32::MAX as f32;
    let top = corner(0, 0) * (1.0 - sx) + corner(1, 0) * sx;
    let bottom = corner(0, 1) * (1.0 - sx) + corner(1, 1) * sx;
    top * (1.0 - sy) + bottom * sy
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_is_deterministic_and_bounded() -> Result<()> {
        let noise = Noise {
            size: [16, 16],
            ..Noise::default()
        };
        let first = noise.render()?;
        let second = noise.render()?;
        assert_eq!(first.as_raw(), second.as_raw());
        assert!(
            first
                .as_raw()
                .chunks(4)
                .map(|pixel| pixel[0])
                .collect::<std::collections::BTreeSet<_>>()
                .len()
                > 1
        );
        Ok(())
    }

    /// Checks old documents keep their seeded base, and zero-opacity overlays are neutral.
    #[test]
    fn legacy_noise_and_invisible_layers_preserve_pixels() -> Result<()> {
        let mut noise: Noise = serde_json::from_str(r#"{"size":[12,12],"seed":17}"#)?;
        assert!(noise.layers.is_empty());
        let base = noise.render()?;
        noise.layers.push(NoiseLayer {
            opacity: 0.0,
            texture: Some("unavailable.png".into()),
            ..NoiseLayer::default()
        });
        assert_eq!(noise.render()?, base);
        Ok(())
    }

    /// Checks normalized noise and deterministic rendering across varied layer settings.
    #[test]
    fn gradient_noise_is_normalized_across_seeded_layers() -> Result<()> {
        let mut seed = 0x41b5_390f_u32;
        for index in 0..96 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let layer = NoiseLayer {
                seed,
                frequency: (seed % 10_000 + 1) as f32 / 100.0,
                octaves: (index % 8 + 1) as u8,
                roughness: ((seed >> 8) % 100 + 1) as f32 / 100.0,
                lacunarity: 1.0 + ((seed >> 16) % 31) as f32 / 10.0,
                distortion: ((seed >> 24) % 101) as f32 / 10.0,
                ..NoiseLayer::default()
            };
            for y in [0, 1, 389, 4095] {
                for x in [0, 3, 127, 4095] {
                    assert!((0.0..=1.0).contains(&layer.factor(x, y)), "seed {seed}");
                }
            }
            let noise = Noise {
                size: [8, 3],
                layers: vec![layer],
                ..Noise::default()
            };
            assert_eq!(noise.render()?, noise.render()?, "seed {seed}");
        }
        Ok(())
    }

    /// Checks that PNG layers align by UV and preserve transparency when composited.
    #[test]
    fn png_layers_composite_in_paint_order() -> Result<()> {
        let root = tempfile::tempdir()?;
        let mut assets = Assets::new(None);
        let base = RgbaImage::from_pixel(1, 1, Rgba([50, 100, 150, 255]));
        base.save(root.path().join("base.png"))?;
        let overlay = RgbaImage::from_fn(2, 1, |x, _| {
            if x == 0 {
                Rgba([0, 0, 0, 0])
            } else {
                Rgba([255, 22, 7, 255])
            }
        });
        overlay.save(root.path().join("overlay.png"))?;
        let mut noise = Noise {
            size: [4, 1],
            layers: ["base.png", "overlay.png"]
                .map(|path| NoiseLayer {
                    texture: Some(path.into()),
                    ..NoiseLayer::default()
                })
                .to_vec(),
            ..Noise::default()
        };
        let result = noise.render_with_assets(root.path(), &mut assets)?;
        assert_eq!(result.get_pixel(1, 0), base.get_pixel(0, 0));
        assert_eq!(result.get_pixel(2, 0), overlay.get_pixel(1, 0));
        noise.layers.swap(0, 1);
        let reversed = noise.render_with_assets(root.path(), &mut assets)?;
        assert!(reversed.pixels().all(|pixel| pixel == base.get_pixel(0, 0)));
        noise.layers[1].texture = Some("../base.png".into());
        assert!(noise.validate().is_err());
        Ok(())
    }

    /// Checks that worst-case procedural stacks cannot exceed the raster work limit.
    #[test]
    fn bounds_raster_work_and_layer_count() {
        let mut noise = Noise {
            size: [4096, 4096],
            octaves: 8,
            layers: vec![NoiseLayer::default()],
            ..Noise::default()
        };
        assert!(noise.validate().is_err());
        noise.layers[0].opacity = 0.0;
        assert!(noise.validate().is_ok());
        noise.layers.resize(MAX_LAYERS + 1, NoiseLayer::default());
        assert!(noise.validate().is_err());
    }

    #[test]
    fn invalid_noise_parameters_are_rejected() {
        let noise = Noise {
            octaves: 0,
            ..Noise::default()
        };
        assert!(noise.validate().is_err());
        let noise = Noise {
            frequency: 0.0,
            ..Noise::default()
        };
        assert!(noise.validate().is_err());
    }
}
