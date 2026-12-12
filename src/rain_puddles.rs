//! rain-puddles.js (CPU tarafı): 256 m'lik pencerede pişirilen su haritasının okunması ve `rainCalculate`.
//! Harita kaynakları RoadWater varsayılanıdır (proceduralPuddle, relief 0,5, line 0); pencere yerel (native) konuma oturur.

pub const TILE_SIZE: f64 = 256.0;
pub const MAP_SIZE: usize = 512;
const NZN_FLOOR: f64 = 1.001 / 255.0;
const ROWS_PER_FRAME: usize = 64;

fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    if v < lo { lo } else if v > hi { hi } else { v }
}
fn saturate(v: f64) -> f64 {
    clamp(v, 0.0, 1.0)
}
fn finite(v: f64, fallback: f64) -> f64 {
    if v.is_finite() { v } else { fallback }
}
fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}
/// HLSL remap (doymasız)
fn remap(x: f64, a: f64, b: f64, c: f64, d: f64) -> f64 {
    let from = finite(a, 0.0);
    let span = finite(b, 1.0) - from;
    if span == 0.0 {
        return finite(c, 0.0);
    }
    finite(c, 0.0) + (finite(d, 0.0) - finite(c, 0.0)) * ((finite(x, 0.0) - from) / span)
}
fn lerp_inv_sat(x: f64, a: f64, b: f64) -> f64 {
    saturate(remap(x, a, b, 0.0, 1.0))
}

fn js_round(v: f64) -> f64 {
    (v + 0.5).floor()
}
fn encode_nzn(value: f64) -> f64 {
    clamp(js_round(lerp(NZN_FLOOR, 1.0, saturate(finite(value, 0.0))) * 255.0), 1.0, 255.0)
}
fn decode_nzn(byte: f64) -> f64 {
    let b = clamp(finite(byte, 0.0), 0.0, 255.0);
    if b == 0.0 {
        return 0.0;
    }
    saturate((b / 255.0 - NZN_FLOOR) / (1.0 - NZN_FLOOR))
}
fn quantize(value: f64) -> f64 {
    decode_nzn(encode_nzn(value))
}

/// Üç sinüslü havza (dünya uzayı), seyrek havuzlar için smoothstep.
pub fn procedural_puddle(x: f64, z: f64) -> f64 {
    let (px, pz) = (finite(x, 0.0), finite(z, 0.0));
    let basin = 0.52 * (px * 0.29 + pz * 0.12).sin() + 0.31 * (pz * 0.37 - px * 0.16).sin() + 0.17 * (px * 0.62 - pz * 0.41).sin();
    let t = saturate((basin - 0.36) / (0.81 - 0.36));
    t * t * (3.0 - 2.0 * t)
}

fn puddle_threshold(scene_water: f64) -> f64 {
    let water = saturate(finite(scene_water, 0.0));
    lerp((1.0 - water).powf(8.0), (1.0 - water).powf(2.0), water)
}

fn relief_exponent(relief: f64, scene_wet: f64) -> f64 {
    lerp(1.15, 0.85, lerp(0.5, saturate(finite(relief, 0.5)), saturate(finite(scene_wet, 0.0) * 10.0)))
}

pub struct RainState {
    pub damp: f64,
    pub wetness: f64,
    pub water: f64,
}

/// custom/include/rain.hlsl rainCalculate(), terim terim.
pub fn rain_calculate(scene_rain: f64, scene_wet: f64, scene_water: f64, ao_value: f64, puddle_value: f64, relief_value: f64, racing_line: f64) -> RainState {
    let rain = saturate(finite(scene_rain, 0.0));
    let line = clamp(finite(racing_line, 0.0), -1.0, 1.0);
    let ao = saturate(finite(ao_value, 0.0));
    let exponent = relief_exponent(relief_value, scene_wet);
    let mut wet = saturate(finite(scene_wet, 0.0)).powf(exponent);
    let water = saturate(finite(scene_water, 0.0)).powf(exponent);
    let wet_offset = -line;
    wet = saturate(wet + wet_offset * lerp(0.005, 1.0, remap(wet, 0.012, 1.2, 0.0, 1.0)));
    let puddle = saturate(finite(puddle_value, 0.0) + wet_offset * 0.03);
    let offset = puddle_threshold(water);
    let force = (puddle - offset) * 2.5 - 0.1 * water;
    let tiny = puddle * 40.0 / (1.0 + puddle * 40.0);
    let gen_puddleness = lerp(tiny, 1.0, lerp(0.3, 0.5, wet));
    let failed_to_channel = lerp(tiny * 0.25, 1.0, rain * rain);
    let thickness = (gen_puddleness * 0.5 + failed_to_channel * 0.4) * wet;
    let mut damp = lerp(saturate(wet * 100.0) * lerp(1.0, 1.2, tiny), 1.0, remap(thickness, 0.0, 0.1, 0.0, 1.0));
    let mut wetness = remap(thickness, 0.0, 0.5, 0.0, 1.0);
    let mut water_out = remap(thickness, 0.5, 1.0, 0.0, 1.0);
    damp = damp.max(force * 20.0 + lerp(2.0, 0.5, water) * saturate(water * 20.0));
    wetness = wetness.max(force * 20.0 + lerp(0.0, -1.0, water));
    water_out = water_out.max(force);
    damp = saturate(damp) * lerp_inv_sat(ao, 0.1, 0.2);
    wetness = saturate(wetness) * lerp_inv_sat(ao, 0.2, 0.5).powf(8.0);
    water_out = saturate(water_out) * lerp_inv_sat(ao, 0.1, 0.5);
    RainState { damp, wetness, water: water_out }
}

/// RainPuddles: pencere (256 m ızgarası), satır satır pişirme ve okuma.
pub struct GpuBake {
    pub reset: bool,
    pub start: usize,
    pub rows: Option<Vec<u8>>,
    pub ready: bool,
    pub origin: (f64, f64),
}

pub struct RainPuddles {
    origin_x: f64,
    origin_z: f64,
    row: usize,
    baked: bool,
}

impl RainPuddles {
    pub fn new() -> Self {
        Self { origin_x: 0.0, origin_z: 0.0, row: 0, baked: false }
    }

    pub fn ready(&self) -> bool {
        self.baked
    }

    pub fn origin(&self) -> (f64, f64) {
        (self.origin_x, self.origin_z)
    }

    /// Pişirme baytları: bakeRows (R = puddle, G = relief 0,5, B = line 0 → encodeSigned(0), A = 255)
    fn bake_bytes(&self, y0: usize, y1: usize) -> Vec<u8> {
        let mut out = Vec::with_capacity((y1 - y0) * MAP_SIZE * 4);
        let neutral = encode_nzn(0.5) as u8;
        for y in y0..y1 {
            let wz = self.origin_z + (y as f64 + 0.5) * TILE_SIZE / MAP_SIZE as f64;
            for x in 0..MAP_SIZE {
                let wx = self.origin_x + (x as f64 + 0.5) * TILE_SIZE / MAP_SIZE as f64;
                out.extend_from_slice(&[encode_nzn(procedural_puddle(wx, wz)) as u8, neutral, neutral, 255]);
            }
        }
        out
    }

    /// fillNeutral: puddle 0, relief 0,5, line 0 (tüm doku)
    pub fn neutral_bytes() -> Vec<u8> {
        let mut out = Vec::with_capacity(MAP_SIZE * MAP_SIZE * 4);
        let neutral = encode_nzn(0.5) as u8;
        for _ in 0..MAP_SIZE * MAP_SIZE {
            out.extend_from_slice(&[encode_nzn(0.0) as u8, neutral, neutral, 255]);
        }
        out
    }

    /// setWindow + update içindeki bakeRows (kare başına 64 satır); GPU'ya yazılacak değişiklikleri döndürür.
    pub fn update_gpu(&mut self, native_x: f64, native_z: f64) -> GpuBake {
        let (before_origin, before_baked, before_row) = ((self.origin_x, self.origin_z), self.baked, self.row);
        self.update(native_x, native_z);
        let reset = (self.origin_x, self.origin_z) != before_origin;
        let start = if reset { 0 } else { before_row };
        let rows = if before_baked && !reset {
            None
        } else {
            // update() sonrası: satır sayacı ilerledi; tamamlandıysa row sıfırlandı
            let end = if self.baked { MAP_SIZE } else { self.row };
            let end = if end <= start { return GpuBake { reset, start, rows: None, ready: self.baked, origin: self.origin() } } else { end };
            Some(self.bake_bytes(start, end))
        };
        GpuBake { reset, start, rows, ready: self.baked, origin: self.origin() }
    }

    /// setWindow + update içindeki bakeRows (kare başına 64 satır)
    pub fn update(&mut self, native_x: f64, native_z: f64) {
        let ox = (native_x / TILE_SIZE).floor() * TILE_SIZE;
        let oz = (native_z / TILE_SIZE).floor() * TILE_SIZE;
        if ox != self.origin_x || oz != self.origin_z {
            self.origin_x = ox;
            self.origin_z = oz;
            self.baked = false;
            self.row = 0;
        }
        if !self.baked {
            let end = (self.row + ROWS_PER_FRAME).min(MAP_SIZE);
            self.row = end;
            if end >= MAP_SIZE {
                self.baked = true;
                self.row = 0;
            }
        }
    }

    /// (puddle, relief, line); pişmemiş satır/pencere dışı = kuru örnek
    fn read(&self, x: f64, z: f64) -> (f64, f64, f64) {
        let u = (x - self.origin_x) / TILE_SIZE;
        let v = (z - self.origin_z) / TILE_SIZE;
        if !(u >= 0.0 && u < 1.0 && v >= 0.0 && v < 1.0) {
            return (0.0, 0.5, 0.0);
        }
        let px = ((u * MAP_SIZE as f64).floor() as usize).min(MAP_SIZE - 1);
        let py = ((v * MAP_SIZE as f64).floor() as usize).min(MAP_SIZE - 1);
        if !self.baked && py >= self.row {
            // fillNeutral: puddle 0, relief 0,5, line 0
            return (quantize(0.0), quantize(0.5), 0.0);
        }
        let cx = self.origin_x + (px as f64 + 0.5) * TILE_SIZE / MAP_SIZE as f64;
        let cz = self.origin_z + (py as f64 + 0.5) * TILE_SIZE / MAP_SIZE as f64;
        (quantize(procedural_puddle(cx, cz)), quantize(0.5), 0.0)
    }

    /// RoadWater.sample (harita hazırsa): puddle haritası + rainCalculate. None = hazır değil (yedek dal).
    pub fn sample(&self, x: f64, z: f64, rain: f64, wet: f64, water: f64) -> Option<RainState> {
        if !self.baked {
            return None;
        }
        let (puddle, relief, line) = self.read(x, z);
        let puddle = saturate(puddle * 1.0);
        Some(rain_calculate(rain, wet, water, 1.0, puddle, relief, line))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_reference_js_values() {
        assert!((procedural_puddle(0.0, 55.899999999999956) - 0.7098585417265955).abs() < 1e-12);
        let cases = [
            ([0.5, 0.4, 0.45, 1.0, 0.5, 0.5, 0.0], 0.8531740835400389, 0.0, 1.0),
            ([0.2, 0.1, 0.3, 0.9, 0.2, 0.3, 0.1], 0.0, 0.09037383387437224, 1.0),
        ];
        for (a, water, wetness, damp) in cases {
            let s = rain_calculate(a[0], a[1], a[2], a[3], a[4], a[5], a[6]);
            assert!((s.water - water).abs() < 1e-9, "{} vs {}", s.water, water);
            if wetness > 0.0 {
                assert!((s.wetness - wetness).abs() < 1e-9, "{}", s.wetness);
            }
            assert!((s.damp - damp).abs() < 1e-9);
        }
    }

    #[test]
    fn dry_scene_gives_no_water() {
        let s = rain_calculate(0.0, 0.0, 0.0, 1.0, 0.5, 0.5, 0.0);
        assert!(s.water < 1e-9 && s.wetness < 1e-9);
    }

    #[test]
    fn saturated_scene_floods_puddle() {
        let s = rain_calculate(1.0, 1.0, 1.0, 1.0, 0.9, 0.5, 0.0);
        assert!(s.water > 0.9, "{}", s.water);
    }

    #[test]
    fn bake_finishes_in_eight_frames_and_window_snaps() {
        let mut p = RainPuddles::new();
        p.update(300.0, 10.0);
        assert!(!p.ready());
        for _ in 0..8 {
            p.update(300.0, 10.0);
        }
        assert!(p.ready());
        p.update(300.0, 10.0);
        assert!(p.ready());
        p.update(600.0, 10.0);
        assert!(!p.ready());
    }
}
