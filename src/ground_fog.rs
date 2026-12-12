//! ground-fog.js (Pure LCS zemin sisi): fast_lane.ai orta çizgisi boyunca 18 m aralıklı billboard'lar; CPU tarafı
//! (billboard üretimi, yoğunluk hedefi, mesafe solması). Çizim `shaders/ground_fog.wgsl`.

fn clamp(v: f64, a: f64, b: f64) -> f64 {
    v.max(a).min(b)
}

#[derive(Clone, Copy)]
pub struct FogKind {
    pub density: f64,
    pub fade: f64,
    pub width: f64,
    pub height: f64,
    pub structure: f64,
    pub scale: f64,
    pub altitude: f64,
}

pub fn fog_kind(name: &str) -> Option<FogKind> {
    let k = |density, fade, width, height, structure, scale, altitude| FogKind { density, fade, width, height, structure, scale, altitude };
    Some(match name {
        "Haze" => k(0.1, 140.0, 1.0, 1.0, 1.0, 1.0, 0.5),
        "Mist" => k(0.2, 50.0, 1.0, 0.8, 1.0, 1.0, 0.75),
        "Fog" => k(2.0, 25.0, 0.9, 0.7, 1.5, 1.0, 1.0),
        "Smoke" => k(0.5, 75.0, 2.0, 2.0, 1.75, 1.75, -1.0),
        "Sand" => k(0.75, 50.0, 3.0, 3.0, 2.0, 1.5, 0.0),
        "Dust" => k(0.25, 100.0, 2.0, 2.0, 1.0, 1.0, 0.0),
        _ => return None,
    })
}

#[derive(Clone, Copy)]
struct Entry {
    center: [f32; 3],
    width: f32,
    height: f32,
    progress: f32,
}

struct Rng(u32);
impl Rng {
    /// ground-fog.js: seed=0x6d2b79f5; mulberry32 benzeri (`1|seed`, `61|seed`)
    fn next(&mut self) -> f64 {
        self.0 = (self.0 ^ (self.0 >> 15)).wrapping_mul(1 | self.0);
        self.0 = self.0.wrapping_add(0x6d2b79f5);
        let t = (self.0 ^ (self.0 >> 7)).wrapping_mul(61 | self.0);
        let t = (t ^ (t >> 14)) as f64;
        // JS: ((t^(t>>>14))>>>0)/4294967296 — burada t zaten (t ^ (t>>14)) u32
        t / 4294967296.0
    }
}

/// importAiLine ayrıştırma: sürüm ≥7, sayı ≥3, 16 bayt başlık, 20 bayt adım; ilk 3 f32 = konum.
pub fn parse_ai_line(bytes: &[u8]) -> Option<Vec<f32>> {
    if bytes.len() < 8 {
        return None;
    }
    let version = i32::from_le_bytes(bytes[0..4].try_into().ok()?);
    let count = u32::from_le_bytes(bytes[4..8].try_into().ok()?) as usize;
    let (start, stride) = (16usize, 20usize);
    if version < 7 || count < 3 || start + count * stride > bytes.len() {
        return None;
    }
    let mut out = Vec::with_capacity(count * 3);
    for i in 0..count {
        for axis in 0..3 {
            let o = start + i * stride + axis * 4;
            out.push(f32::from_le_bytes(bytes[o..o + 4].try_into().ok()?));
        }
    }
    Some(out)
}

fn make_billboards(points: &[f32], anchor: [f64; 3]) -> Vec<Entry> {
    let source: Vec<[f64; 3]> = points.chunks(3).filter(|c| c.len() == 3).map(|c| [c[0] as f64 - anchor[0], c[1] as f64 - anchor[1], c[2] as f64 - anchor[2]]).collect();
    let mut length = 0.0;
    let mut distances = vec![0.0];
    for i in 1..source.len() {
        let (a, b) = (source[i - 1], source[i]);
        length += ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2) + (b[2] - a[2]).powi(2)).sqrt();
        distances.push(length);
    }
    if source.len() > 3 {
        let (first, last) = (source[0], *source.last().unwrap());
        let gap = ((last[0] - first[0]).powi(2) + (last[1] - first[1]).powi(2) + (last[2] - first[2]).powi(2)).sqrt();
        if gap < 75.0 {
            length += gap;
        }
    }
    if !(length > 100.0) {
        return Vec::new();
    }
    let step = 18.0;
    let count = ((length / step).floor() as usize).max(1);
    let mut rng = Rng(0x6d2b79f5);
    let mut segment = 0usize;
    let last_d = *distances.last().unwrap();
    let mut sample = |d: f64| -> [f64; 3] {
        if d > last_d {
            let (a, b) = (*source.last().unwrap(), source[0]);
            let span = length - last_d;
            let t = if span > 0.0 { clamp((d - last_d) / span, 0.0, 1.0) } else { 0.0 };
            return [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t];
        }
        while segment + 2 < distances.len() && distances[segment + 1] < d {
            segment += 1;
        }
        let (a, b) = (source[segment], source[segment + 1]);
        let span = distances[segment + 1] - distances[segment];
        let t = if span > 0.0 { clamp((d - distances[segment]) / span, 0.0, 1.0) } else { 0.0 };
        [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
    };
    let mut entries = Vec::new();
    let mut make = |p: [f64; 3], tangent: [f64; 2], offset: f64, width: f64, height: f64, progress: f64, rng: &mut Rng| {
        let (side_x, side_z) = (-tangent[1], tangent[0]);
        let jitter = (rng.next() - 0.5) * 5.0;
        let w = width * (0.75 + rng.next() * 0.25);
        entries.push(Entry {
            center: [(p[0] + side_x * (offset + jitter)) as f32, (p[1] + height * 0.375) as f32, (p[2] + side_z * (offset + jitter)) as f32],
            width: w as f32,
            height: height as f32,
            progress: progress as f32,
        });
    };
    for i in 0..count {
        let d = i as f64 * step;
        let p = sample(d);
        let ahead = sample(length.min(d + 4.0));
        let mut tangent = [ahead[0] - p[0], ahead[2] - p[2]];
        let flat = tangent[0].hypot(tangent[1]);
        let flat = if flat == 0.0 { 1.0 } else { flat };
        tangent[0] /= flat;
        tangent[1] /= flat;
        let progress = d / length;
        // JS argüman sırası: offset, width, height ← random() çağrı sırası soldan sağa
        let o = (rng.next() - 0.5) * 6.0;
        let w = 15.0 + rng.next() * 5.0;
        let h = 5.0 + rng.next() * 2.0;
        make(p, tangent, o, w, h, progress / 0.01, &mut rng);
        for side in [-1.0f64, 1.0] {
            for _ in 0..2 {
                let o = side * (28.0 + rng.next() * 19.0);
                let w = 20.0 + rng.next() * 5.0;
                let h = 8.0 + rng.next() * 3.0;
                make(p, tangent, o, w, h, progress / 0.01, &mut rng);
            }
        }
    }
    entries
}

pub struct GroundFogUpdate<'a> {
    pub is_pure: bool,
    pub kind_names: &'a [&'a str],
    pub humidity: f64,
    pub mist: f64,
    pub wind: f64,
    pub dt: f64,
    pub fog_color: [f32; 3],
    /// harita yerel uzayında kamera (player - cam xz, cam y)
    pub camera_local: [f32; 3],
    pub now: f64,
}

pub struct GroundFog {
    entries: Vec<Entry>,
    pub density: f64,
    offset: f64,
    next_update: f64,
    scale_mod: f64,
    structure: f64,
    pub active: bool,
    camera_local: [f32; 3],
    pub color: [f32; 3],
    /// çizim verisi: entry başına 8 f32 = (cx, cy, cz, width), (height, progress, fade, 0)
    pub instances: Vec<f32>,
    pub dirty: bool,
    pub wants_volume: bool,
}

impl GroundFog {
    pub fn new(points: &[f32], anchor: [f64; 3]) -> Self {
        let entries = make_billboards(points, anchor);
        let mut instances = vec![0.0f32; entries.len() * 8];
        for (i, e) in entries.iter().enumerate() {
            instances[i * 8..i * 8 + 3].copy_from_slice(&e.center);
            instances[i * 8 + 5] = e.progress;
        }
        Self {
            entries, density: 0.0, offset: 0.0, next_update: 0.0, scale_mod: 1.0, structure: 1.0, active: false,
            camera_local: [0.0; 3], color: [1.0; 3], instances, dirty: true, wants_volume: false,
        }
    }

    pub fn count(&self) -> usize {
        self.entries.len()
    }

    pub fn camera_local(&self) -> [f32; 3] {
        self.camera_local
    }

    /// u = (density, scale .15, scaleMod, structure, offset)
    pub fn params(&self) -> [f32; 5] {
        [self.density as f32, 0.15, self.scale_mod as f32, self.structure as f32, self.offset as f32]
    }

    pub fn update(&mut self, u: &GroundFogUpdate) {
        let kind = if u.is_pure { u.kind_names.iter().find_map(|n| fog_kind(n).map(|k| (*n, k))) } else { None };
        let preset = kind.map(|(_, k)| k).unwrap_or(FogKind { density: 0.0, fade: 150.0, width: 1.0, height: 1.0, structure: 1.0, scale: 0.0, altitude: 0.0 });
        let humidity = clamp(u.humidity, 0.0, 1.0);
        let mist = clamp(u.mist, 0.0, 1.0);
        let world_mist = 0.5 * (mist.powf(1.25) * (2.0 * humidity * humidity)).powf(0.75);
        let altitude_mix = clamp(preset.altitude * 2.0, 0.0, 1.0);
        let altitude_factor = 1.0 + (clamp(world_mist * world_mist * 2.0, 0.0, 1.0) - 1.0) * altitude_mix;
        let target = if u.is_pure { preset.density.max(2.0 * world_mist) * altitude_factor * (1.41 / 2.0f64.sqrt()) } else { 0.0 };
        if target > 0.001 {
            self.wants_volume = true;
        }
        let blend = 1.0 - (-u.dt.clamp(0.0, 0.1) * 2.5).exp();
        self.density += (target - self.density) * blend;
        self.active = u.is_pure && self.density > 0.001;
        if !self.active {
            return;
        }
        self.scale_mod = if preset.scale == 0.0 { 1.0 } else { preset.scale };
        self.structure = preset.structure;
        self.color = u.fog_color;
        if u.now < self.next_update {
            return;
        }
        self.next_update = u.now + 0.1;
        self.camera_local = u.camera_local;
        self.offset = (self.offset + u.wind * u.dt.max(0.0) * 0.00001) % 1.0;
        let fade_out = preset.fade.min(150.0 - 130.0 * clamp(world_mist, 0.0, 1.0));
        let maximum = 200.0;
        for (i, e) in self.entries.iter().enumerate() {
            let dx = (u.camera_local[0] - e.center[0]) as f64;
            let dy = (u.camera_local[1] - e.center[1]) as f64;
            let dz = (u.camera_local[2] - e.center[2]) as f64;
            let distance = (dx * dx + dy * dy + dz * dz).sqrt();
            let visible = distance < maximum && self.density > 0.001;
            let distance_fade = clamp((distance - 5.0) / fade_out.max(10.0), 0.0, 1.0);
            let opacity = if visible { distance_fade * clamp(1.0 - distance / maximum, 0.0, 1.0) } else { 0.0 };
            let o = i * 8;
            self.instances[o + 3] = if visible { (e.width as f64 * preset.width) as f32 } else { 0.0 };
            self.instances[o + 4] = if visible { (e.height as f64 * preset.height) as f32 } else { 0.0 };
            self.instances[o + 6] = opacity as f32;
        }
        self.dirty = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn billboards_follow_reference_layout() {
        // 400 m'lik düz hat: count = floor(400/18) = 22, her adımda 5 billboard
        let mut pts = Vec::new();
        for i in 0..=40 {
            pts.extend_from_slice(&[i as f32 * 10.0, 3.0, 0.0]);
        }
        let g = GroundFog::new(&pts, [0.0; 3]);
        assert_eq!(g.count(), 22 * 5);
        for e in &g.entries {
            assert!(e.width > 0.0 && e.height > 0.0 && e.progress >= 0.0);
        }
        // orta şerit billboard yüksekliği 5..7, merkez y = 3 + h·0.375
        let e0 = g.entries[0];
        assert!((e0.center[1] - (3.0 + e0.height * 0.375)).abs() < 1e-5);
    }

    #[test]
    fn density_follows_pure_fog() {
        let pts: Vec<f32> = (0..=40).flat_map(|i| [i as f32 * 10.0, 0.0, 0.0]).collect();
        let mut g = GroundFog::new(&pts, [0.0; 3]);
        for k in 0..200 {
            g.update(&GroundFogUpdate { is_pure: true, kind_names: &["Fog"], humidity: 0.9, mist: 0.8, wind: 0.0, dt: 0.016, fog_color: [0.5; 3], camera_local: [100.0, 2.0, 5.0], now: k as f64 * 0.016 });
        }
        assert!(g.active && g.density > 1.0, "{}", g.density);
        assert!(g.instances.iter().skip(6).step_by(8).any(|v| *v > 0.0));
        for k in 0..300 {
            g.update(&GroundFogUpdate { is_pure: false, kind_names: &[], humidity: 0.0, mist: 0.0, wind: 0.0, dt: 0.1, fog_color: [0.5; 3], camera_local: [100.0, 2.0, 5.0], now: 100.0 + k as f64 });
        }
        assert!(!g.active);
    }
}
