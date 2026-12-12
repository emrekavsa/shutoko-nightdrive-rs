//! rain-splashes.js: CSP accRainSplashes — dünyaya sabitlenmiş 32×32 ızgara, her hücre için deterministik taç parçacıkları.
//! Yağmur yönü boyunca RainOcclusion yüksekliği yüzeyi verir; çıktı çizim örnekleri (merkez, boyut, alfa, tohum, uzama).

use crate::rain_puddles::RainPuddles;

pub const CELLS: usize = 32;
pub const SPACING: f64 = 2.0;
pub const RANGE: f64 = 30.0;
pub const CAPACITY: usize = CELLS * CELLS * 21;
pub const LIFE: f64 = 1.0 / 144.0;
pub const GRAVITY: f64 = 9.81;
pub const MIN_SIZE: f64 = 0.004;
pub const MAX_SIZE: f64 = 0.008;
pub const BASE_PIECES: usize = 18;
pub const MAX_PIECES: usize = 21;
const RANGE_FADE: f64 = 4.0;
const MAX_RISE: f64 = 1.25;
const MAX_DROP: f64 = 40.0;
const TAU: f64 = std::f64::consts::PI * 2.0;
/// çizim örneği: (cx, cy, cz, size), (alpha, seed, stretch, 0)
pub const FLOATS_PER_INSTANCE: usize = 8;

fn fract(v: f64) -> f64 {
    v - v.floor()
}
fn unit(v: f64) -> f64 {
    v.max(0.0).min(1.0)
}

/// CSP RAND_INIT: tohum 0,12345, uv = dünya XZ mod 256, frac(sin(seed·dot(uv, (12.9898, 78.233)))·43758.5453)
pub fn splash_random(wx: f64, wz: f64, salt: f64) -> f64 {
    if !wx.is_finite() || !wz.is_finite() {
        return 0.0;
    }
    let (u, v) = (wx % 256.0, wz % 256.0);
    let base = 0.12345 + salt;
    fract((base * (u * 12.9898 + v * 78.233)).sin() * 43758.5453)
}

pub fn ballistic_height(age: f64, velocity: f64) -> f64 {
    velocity * age - 0.5 * GRAVITY * age * age
}

pub struct SplashInput<'a> {
    pub dt: f64,
    /// rainWeatherState.rain (etkin yağmur) ve .water
    pub rain: f64,
    pub weather_water: f64,
    pub eye: [f64; 3],
    /// harita.nativePosition (x, z); native = konum − dünya
    pub native: [f64; 2],
    /// RainOcclusion.heightAt(nx, 0, nz) — dünya hücresinin native karşılığı için
    pub height_at: &'a mut dyn FnMut(f64, f64, f64) -> f64,
    /// roadWater.puddles reservuarları
    pub road_wet: f64,
    pub road_water: f64,
    pub puddles: &'a RainPuddles,
}

pub struct RainSplashes {
    time: f64,
    pub count: usize,
    pub instances: Vec<f32>,
}

impl RainSplashes {
    pub fn new() -> Self {
        Self { time: 0.0, count: 0, instances: vec![0.0; CAPACITY * FLOATS_PER_INSTANCE] }
    }

    pub fn update(&mut self, i: &mut SplashInput) -> usize {
        let step = i.dt.max(0.0).min(0.25);
        self.time += step;
        let density = unit(if i.rain.is_finite() { i.rain } else { 0.0 });
        let wet = unit(if i.weather_water.is_finite() { i.weather_water } else { density });
        if !(density > 0.0) {
            self.count = 0;
            return 0;
        }
        let (eye_x, eye_y, eye_z) = (i.eye[0], i.eye[1], i.eye[2]);
        let window = CELLS as f64 * SPACING;
        let origin_x = (eye_x / SPACING).floor() * SPACING - window / 2.0;
        let origin_z = (eye_z / SPACING).floor() * SPACING - window / 2.0;
        let range_sq = RANGE * RANGE;
        let span = MAX_SIZE - MIN_SIZE;
        let mut count = 0usize;
        'outer: for iz in 0..CELLS {
            let cell_z = origin_z + (iz as f64 + 0.5) * SPACING;
            for ix in 0..CELLS {
                let cell_x = origin_x + (ix as f64 + 0.5) * SPACING;
                let (dx, dz) = (cell_x - eye_x, cell_z - eye_z);
                let distance_sq = dx * dx + dz * dz;
                if distance_sq > range_sq {
                    continue;
                }
                let edge = unit((RANGE - distance_sq.sqrt()) / RANGE_FADE);
                let distance_alpha = edge * edge * (3.0 - 2.0 * edge);
                let gate = splash_random(cell_x, cell_z, 0.0);
                if gate >= density {
                    continue;
                }
                // RoadWater.sample: puddle haritası hazırsa rainCalculate, değilse skalar yedek (×1,6)
                let water = match i.puddles.sample(cell_x, cell_z, i.rain, i.road_wet, i.road_water) {
                    Some(s) => unit(s.water * 1.6),
                    None => unit(wet * 1.6),
                };
                if water < 0.9 {
                    continue;
                }
                let surface = (i.height_at)(i.native[0] - cell_x, 0.0, i.native[1] - cell_z);
                if !surface.is_finite() {
                    continue;
                }
                if surface > eye_y + MAX_RISE || surface < eye_y - MAX_DROP {
                    continue;
                }
                let high_water = water > 0.95;
                let source_rain = unit(i.rain);
                let has_bubble = high_water && source_rain > 0.1 && splash_random(cell_x, cell_z, 2.0) <= 0.25;
                let source_pieces = (if high_water { 20 } else { BASE_PIECES }) + has_bubble as usize;
                let pieces = source_pieces.max(BASE_PIECES).min(MAX_PIECES);
                let bubble_index: i64 = if has_bubble { pieces as i64 - 1 } else { -1 };
                let jitter_limit = (SPACING * 0.5 - MAX_SIZE).max(0.0);
                let jitter_x = (fract(gate * 1397.0) * 2.0 - 1.0) * jitter_limit;
                let jitter_z = (fract(gate * 3971.0) * 2.0 - 1.0) * jitter_limit;
                for k in 0..pieces {
                    if count >= CAPACITY {
                        break 'outer;
                    }
                    let salt = 2.0 + k as f64 * 8.0;
                    let bubble = k as i64 == bubble_index;
                    let angle = (TAU / BASE_PIECES as f64) * (k as f64 + splash_random(cell_x, cell_z, salt));
                    let size = if bubble { 0.0075 + splash_random(cell_x, cell_z, salt + 1.0) * 0.0075 } else { MIN_SIZE + splash_random(cell_x, cell_z, salt + 1.0) * span };
                    let phase = fract(self.time / LIFE + splash_random(cell_x, cell_z, salt + 2.0));
                    let age = phase * LIFE;
                    let velocity = if bubble { 0.0 } else { (0.35 + splash_random(cell_x, cell_z, salt + 3.0) * 0.85) * (0.6 + 0.7 * water) };
                    let stretch = 1.0 + 0.2 * splash_random(cell_x, cell_z, salt + 4.0);
                    let spread = size * (0.35 + 0.65 * splash_random(cell_x, cell_z, salt + 5.0));
                    let arc = ballistic_height(age, velocity);
                    let x = cell_x + jitter_x + angle.cos() * spread;
                    let z = cell_z + jitter_z + angle.sin() * spread;
                    let y = surface + size + arc;
                    let alpha = (1.0 - phase) * (0.55 + 0.45 * water) * distance_alpha;
                    let seed = splash_random(cell_x, cell_z, salt + 6.0);
                    let o = count * FLOATS_PER_INSTANCE;
                    self.instances[o] = x as f32;
                    self.instances[o + 1] = y as f32;
                    self.instances[o + 2] = z as f32;
                    self.instances[o + 3] = size as f32;
                    self.instances[o + 4] = alpha as f32;
                    self.instances[o + 5] = seed as f32;
                    self.instances[o + 6] = stretch as f32;
                    count += 1;
                }
            }
        }
        self.count = count;
        count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn random_is_position_keyed_and_bounded() {
        let a = splash_random(10.5, -3.25, 4.0);
        assert_eq!(a, splash_random(10.5, -3.25, 4.0));
        assert!((0.0..1.0).contains(&a));
        assert_ne!(a, splash_random(10.5, -3.25, 5.0));
    }

    #[test]
    fn random_matches_reference_js() {
        let cases = [(10.5, -3.25, 4.0, 0.48542549655394396), (1234.75, -98.5, 10.0, 0.34554398383625085), (-300.125, 512.5, 34.0, 0.11580409302041517), (0.25, 0.75, 2.0, 0.2484438033607148)];
        for (x, z, salt, want) in cases {
            assert!((splash_random(x, z, salt) - want).abs() < 1e-9, "{x} {z} {salt}");
        }
    }

    #[test]
    fn arc_rises_then_falls() {
        assert!(ballistic_height(0.001, 1.0) > 0.0);
        assert_eq!(ballistic_height(0.0, 1.0), 0.0);
    }

    #[test]
    fn flooded_road_produces_crowns_and_dry_none() {
        let mut p = RainPuddles::new();
        for _ in 0..9 {
            p.update(0.0, 0.0);
        }
        let mut s = RainSplashes::new();
        let mut h = |_x: f64, _y: f64, _z: f64| 0.0;
        let wet = s.update(&mut SplashInput { dt: 0.016, rain: 1.0, weather_water: 1.0, eye: [0.0, 1.1, 0.0], native: [0.0, 0.0], height_at: &mut h, road_wet: 1.0, road_water: 1.0, puddles: &p });
        assert!(wet > 0, "{wet}");
        let mut h2 = |_x: f64, _y: f64, _z: f64| 0.0;
        let dry = s.update(&mut SplashInput { dt: 0.016, rain: 0.0, weather_water: 0.0, eye: [0.0, 1.1, 0.0], native: [0.0, 0.0], height_at: &mut h2, road_wet: 0.0, road_water: 0.0, puddles: &p });
        assert_eq!(dry, 0);
    }
}
