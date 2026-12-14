use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3, Vec4};
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Deserialize, Clone, Debug)]
pub struct ManifestSpawn {
    pub name: String,
    pub position: [f32; 3],
    pub heading: f32,
}

#[derive(Deserialize, Clone, Debug)]
pub struct ManifestMaterial {
    #[serde(default)]
    pub name: String,
    #[serde(default = "default_color")]
    pub color: [f32; 4],
    #[serde(default)]
    pub transparent: bool,
    #[serde(rename = "alphaTest", default)]
    pub alpha_test: f32,
    #[serde(rename = "doubleSided", default)]
    pub double_sided: bool,
    #[serde(default = "default_roughness")]
    pub roughness: f32,
    #[serde(rename = "emissiveFactor", default)]
    pub emissive_factor: [f32; 3],
    #[serde(rename = "emissiveMap", default)]
    pub emissive_map: Option<String>,
    #[serde(rename = "emissiveMapLinear", default)]
    pub emissive_map_linear: bool,
    #[serde(rename = "emissiveCondition", default)]
    pub emissive_condition: Option<String>,
    #[serde(rename = "normalMap", default)]
    pub normal_map: Option<String>,
    #[serde(rename = "normalStrength", default = "default_normal_strength")]
    pub normal_strength: f32,
    #[serde(rename = "detailMap", default)]
    pub detail_map: Option<String>,
    #[serde(rename = "detailScale", default = "default_detail_scale")]
    pub detail_scale: [f32; 2],
    #[serde(default)]
    pub map: Option<String>,
    #[serde(default)]
    pub shader: String,
    #[serde(rename = "detailNormalMap", default)]
    pub detail_normal_map: Option<String>,
}

fn default_normal_strength() -> f32 {
    1.0
}
fn default_detail_scale() -> [f32; 2] {
    [1.0, 1.0]
}

fn default_color() -> [f32; 4] {
    [1.0, 1.0, 1.0, 1.0]
}
fn default_roughness() -> f32 {
    0.75
}

#[derive(Deserialize, Clone, Debug)]
pub struct ManifestLight {
    pub position: [f32; 3],
    pub color: [f32; 3],
    #[serde(default = "default_brightness")]
    pub brightness: f32,
    #[serde(default = "default_range")]
    pub range: f32,
    #[serde(default)]
    pub condition: String,
    #[serde(default)]
    pub direction: Option<[f32; 3]>,
    #[serde(rename = "outerAngle", default)]
    pub outer_angle: Option<f32>,
    #[serde(rename = "innerAngle", default)]
    pub inner_angle: Option<f32>,
}

fn default_brightness() -> f32 {
    10.0
}
fn default_range() -> f32 {
    25.0
}

#[derive(Deserialize, Clone, Debug)]
pub struct ManifestTile {
    pub cell: [i32; 2],
    pub bounds: [f32; 6],
    pub render: Option<String>,
    pub collision: Option<String>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct MapManifest {
    #[serde(rename = "defaultSpawn", default)]
    pub default_spawn: String,
    #[serde(default)]
    pub spawns: Vec<ManifestSpawn>,
    #[serde(default)]
    // Keep all source properties until equivalent material IDs are resolved.
    pub materials: Vec<serde_json::Value>,
    #[serde(default)]
    pub lights: Vec<ManifestLight>,
    #[serde(default)]
    pub tiles: HashMap<String, ManifestTile>,
    #[serde(rename = "textureDimensions", default)]
    pub texture_dimensions: HashMap<String, Vec<u32>>,
    #[serde(rename = "textureLods", default)]
    pub texture_lods: HashMap<String, HashMap<String, String>>,
}

impl MapManifest {
    /// Applies the 2048 texture LOD cap to material texture slots so `Renderer`
    /// looks up the exact same paths that `MapStream` decodes and uploads.
    pub fn apply_texture_lods(&mut self) {
        const TEXTURE_CAP: u32 = 2048;
        const SLOTS: [&str; 9] = [
            "map",
            "normalMap",
            "roughnessMap",
            "metalnessMap",
            "aoMap",
            "detailMap",
            "emissiveMap",
            "alphaMap",
            "detailNormalMap",
        ];
        for mat in &mut self.materials {
            let Some(obj) = mat.as_object_mut() else { continue };
            for slot in SLOTS {
                let Some(path) = obj.get(slot).and_then(|v| v.as_str()) else { continue };
                let Some(size) = self.texture_dimensions.get(path) else { continue };
                if size.iter().copied().max().unwrap_or(0) > TEXTURE_CAP {
                    if let Some(lod) = self
                        .texture_lods
                        .get(path)
                        .and_then(|l| l.get(&TEXTURE_CAP.to_string()))
                    {
                        obj.insert(slot.to_string(), serde_json::Value::String(lod.clone()));
                    }
                }
            }
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
pub struct GpuLight {
    pub pos_range: [f32; 4],   // xyz = world pos (floating origin), w = range
    pub color_power: [f32; 4], // rgb = color, w = intensity
}

pub struct Frustum {
    planes: [Vec4; 6],
}

impl Frustum {
    pub fn from_view_proj(m: Mat4) -> Self {
        let r0 = m.row(0);
        let r1 = m.row(1);
        let r2 = m.row(2);
        let r3 = m.row(3);
        let mut planes = [
            r3 + r0, // left
            r3 - r0, // right
            r3 + r1, // bottom
            r3 - r1, // top
            r2,      // near (WebGPU 0..1 depth)
            r3 - r2, // far
        ];
        for p in &mut planes {
            let len = p.truncate().length();
            if len > 0.0 {
                *p /= len;
            }
        }
        Self { planes }
    }

    pub fn intersects_sphere(&self, center: Vec3, radius: f32) -> bool {
        let point = center.extend(1.0);
        self.planes.iter().all(|plane| plane.dot(point) >= -radius)
    }

    pub fn intersects_aabb(&self, min: Vec3, max: Vec3) -> bool {
        for p in &self.planes {
            let px = if p.x >= 0.0 { max.x } else { min.x };
            let py = if p.y >= 0.0 { max.y } else { min.y };
            let pz = if p.z >= 0.0 { max.z } else { min.z };
            if p.x * px + p.y * py + p.z * pz + p.w < 0.0 {
                return false;
            }
        }
        true
    }
}

// Rain spray and telemetry only. Surface lighting uses the full static light grid.
pub const MAX_NEARBY_LIGHTS: usize = 512;

pub struct LightIndex {
    cell_size: f32,
    cells: HashMap<(i32, i32), Vec<usize>>,
    pub lights: Vec<ManifestLight>,
}

impl LightIndex {
    pub fn build(lights: Vec<ManifestLight>) -> Self {
        let cell_size = 64.0;
        let mut cells: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
        for (i, l) in lights.iter().enumerate() {
            let cx = (l.position[0] / cell_size).floor() as i32;
            let cz = (l.position[2] / cell_size).floor() as i32;
            cells.entry((cx, cz)).or_default().push(i);
        }
        Self { cell_size, cells, lights }
    }

    pub fn gather_nearby(&self, native_pos: Vec3, night: f32, out_lights: &mut Vec<GpuLight>) {
        out_lights.clear();
        let cx = (native_pos.x / self.cell_size).floor() as i32;
        let cz = (native_pos.z / self.cell_size).floor() as i32;
        let half_extent = 288.0;
        let mut candidates: Vec<(f32, &ManifestLight)> = Vec::with_capacity(384);
        for dz in -5..=5 {
            for dx in -5..=5 {
                if let Some(indices) = self.cells.get(&(cx + dx, cz + dz)) {
                    for &idx in indices {
                        let l = &self.lights[idx];
                        if night <= 0.0 && l.condition != "ALWAYS_ON" {
                            continue;
                        }
                        let ddx = l.position[0] - native_pos.x;
                        let ddy = l.position[1] - native_pos.y;
                        let ddz = l.position[2] - native_pos.z;
                        let d2 = ddx * ddx + ddy * ddy + ddz * ddz;
                        if d2 < half_extent * half_extent {
                            candidates.push((d2, l));
                        }
                    }
                }
            }
        }
        candidates.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        candidates.truncate(MAX_NEARBY_LIGHTS);
        for (_, l) in candidates {
            let wx = -l.position[0] + native_pos.x;
            let wy = l.position[1];
            let wz = -l.position[2] + native_pos.z;
            let r = l.range.clamp(5.0, 150.0);
            // Realistic streetlamp brightness (SRP lights range ~50..5000)
            let scale = if l.condition == "ALWAYS_ON" { 1.0 } else { night };
            let power = (125.0 * l.brightness).min(180.0) * scale;
            out_lights.push(GpuLight {
                pos_range: [wx, wy, wz, r],
                color_power: [l.color[0], l.color[1], l.color[2], power],
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::MapManifest;

    #[test]
    fn apply_texture_lods_rewrites_over_2048_slots() {
        let json = r#"{
            "materials": [{
                "name": "mat_signs_tatsumi",
                "map": "textures/sign_big.dds",
                "emissiveMap": "textures/sign_em.dds",
                "normalMap": "textures/sign_small.dds"
            }],
            "textureDimensions": {
                "textures/sign_big.dds": [5120, 5120],
                "textures/sign_em.dds": [3072, 3072],
                "textures/sign_small.dds": [1024, 1024]
            },
            "textureLods": {
                "textures/sign_big.dds": { "2048": "textures/sign_big-2048.dds" },
                "textures/sign_em.dds": { "2048": "textures/sign_em-2048.dds" },
                "textures/sign_small.dds": { "2048": "textures/sign_small-2048.dds" }
            }
        }"#;
        let mut manifest: MapManifest = serde_json::from_str(json).unwrap();
        manifest.apply_texture_lods();
        let mat = manifest.materials[0].as_object().unwrap();
        assert_eq!(mat["map"], "textures/sign_big-2048.dds");
        assert_eq!(mat["emissiveMap"], "textures/sign_em-2048.dds");
        assert_eq!(mat["normalMap"], "textures/sign_small.dds");
    }
}
