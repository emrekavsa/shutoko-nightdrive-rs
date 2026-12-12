//! ExtraFX "car bounced light" CPU tarafı — `vendor/src/car-lightmap.js` (CarLightmap) portu.
//!
//! Oyun yolunda kullanılan kısım: `carBounceRig` → `carRigKey` → hız sınırlı `bakeCarLightmap` (64×64 RGBA32F).
//! main.js yalnız `update()`, `ready` ve `data`'yı okur; `sample()/tap()/carRimAverage` çağrılmadığından
//! (ve çıktısı hiçbir yere gitmediğinden) taşınmadı. Veri doğrudan renderer dokusuna yazılır.

pub const SIZE: usize = 64;
pub const CAR_LIGHT_BAKE_INTERVAL: f64 = 0.25;
const CAR_ALBEDO_BOOST: f64 = 2.0 / 0.45;
const CAR_ALBEDO_GAMMA: f64 = 2.2;
const CAR_LAMBERT_POWER: f64 = 4.0;

const DEFAULT_ALBEDO: [f64; 3] = [0.42, 0.44, 0.48];
const DEFAULT_AMBIENT: [f64; 3] = [0.055, 0.06, 0.08];
const DEFAULT_GROUND_BOUNCE: [f64; 3] = [0.09, 0.085, 0.075];
const DEFAULT_SUN_DIRECTION: [f64; 3] = [0.0, 1.0, 0.0];
const DEFAULT_SUN_COLOR: [f64; 3] = [1.0, 0.96, 0.9];

fn finite(v: f64, fallback: f64) -> f64 {
    if v.is_finite() { v } else { fallback }
}
fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    if v < lo { lo } else if v > hi { hi } else { v }
}
fn clamp01(v: f64) -> f64 {
    clamp(finite(v, 0.0), 0.0, 1.0)
}
fn read_color(v: [f64; 3], fallback: [f64; 3]) -> [f64; 3] {
    [finite(v[0], fallback[0]), finite(v[1], fallback[1]), finite(v[2], fallback[2])]
}
fn read_direction(v: [f64; 3], fallback: [f64; 3]) -> [f64; 3] {
    if !v.iter().all(|x| x.is_finite()) {
        return normalize_or(fallback, fallback);
    }
    normalize_or(v, fallback)
}
fn normalize_or(v: [f64; 3], fallback: [f64; 3]) -> [f64; 3] {
    let len = v[0].hypot(v[1]).hypot(v[2]);
    if !(len > 1e-9) {
        return fallback;
    }
    [v[0] / len, v[1] / len, v[2] / len]
}

/// Referanstaki `weather` nesnesinden `carBounceRig`'in gerçekten okuduğu alanlar (main.js'in kurduğu şekil).
#[derive(Clone, Copy)]
pub struct CarWeather {
    pub night: f64,
    pub wet: f64,
    pub rain: f64,
    pub sun_direction: [f64; 3],
    pub sun_color: [f64; 3],
    pub sun_intensity: f64,
    pub ambient_color: [f64; 3],
    pub ambient_intensity: f64,
}

struct Rig {
    albedo: [f64; 3],
    sun_direction: [f64; 3],
    sun_color: [f64; 3],
    sun_intensity: f64,
    ambient: [f64; 3],
    ground_bounce: [f64; 3],
    shadow: f64,
    ao: f64,
    night: f64,
    wet: f64,
    intensity: f64,
}

fn car_bounce_rig(w: &CarWeather) -> Rig {
    let night = clamp01(finite(w.night, 1.0));
    let wet = clamp01(finite(w.wet, 0.0));
    let rain = clamp01(finite(w.rain, 0.0));
    let amb_k = finite(w.ambient_intensity, 1.0).max(0.0);
    let ambient_color = read_color(w.ambient_color, DEFAULT_AMBIENT);
    let bounce_k = 1.0 - 0.5 * wet.max(rain * 0.5);
    Rig {
        albedo: DEFAULT_ALBEDO,
        sun_direction: read_direction(w.sun_direction, DEFAULT_SUN_DIRECTION),
        sun_color: read_color(w.sun_color, DEFAULT_SUN_COLOR),
        sun_intensity: finite(w.sun_intensity, 1.0).max(0.0),
        ambient: ambient_color.map(|c| c * amb_k),
        ground_bounce: DEFAULT_GROUND_BOUNCE.map(|c| c * bounce_k),
        shadow: clamp01(1.0),
        ao: clamp01(0.85),
        night,
        wet,
        intensity: 1.0f64.max(0.0) * night,
    }
}

/// `carRigKey`: her değer `Math.round(v * 2000) / 2000` ile yuvarlanır; anahtar eşitliği = yuvarlanmış değer eşitliği.
fn rig_key(r: &Rig) -> [f64; 22] {
    let rd = |v: f64| ((finite(v, 0.0) * 2000.0 + 0.5).floor()) / 2000.0; // JS Math.round: yarımlar +∞'a
    let mut k = [0.0; 22];
    let mut i = 0;
    let mut push = |v: f64| {
        k[i] = rd(v);
        i += 1;
    };
    for v in r.albedo { push(v); }
    for v in r.ambient { push(v); }
    for v in r.ground_bounce { push(v); }
    push(r.shadow);
    push(r.ao);
    push(r.intensity);
    push(r.night);
    push(r.wet);
    for v in r.sun_direction { push(v); }
    for v in r.sun_color { push(v); }
    push(r.sun_intensity);
    k
}

fn dome_direction(u: f64, v: f64) -> [f64; 3] {
    let px = finite(u, 0.5) * 2.0 - 1.0;
    let py = finite(v, 0.5) * 2.0 - 1.0;
    let r = px.hypot(py);
    if !(r > 1e-9) {
        return [0.0, 1.0, 0.0];
    }
    let y = clamp(1.0 - 2.0 * r, -1.0, 1.0);
    let horizontal = (1.0 - y * y).max(0.0).sqrt();
    [-px / r * horizontal, y, -py / r * horizontal]
}

fn bake(rig: &Rig, out: &mut [f32]) {
    let n = SIZE;
    let albedo = rig.albedo.map(|c| (finite(c, 0.0) * CAR_ALBEDO_BOOST).max(0.0).powf(CAR_ALBEDO_GAMMA));
    let (shadow, ao) = (clamp01(rig.shadow), clamp01(rig.ao));
    for y in 0..n {
        for x in 0..n {
            let dir = dome_direction((x as f64 + 0.5) / n as f64, (y as f64 + 0.5) / n as f64);
            let rim = clamp01(1.0 - dir[1]);
            let sky = clamp01(0.5 + 0.5 * dir[1]);
            let down = clamp01(-dir[1]);
            let sky_ambient = 0.35 + 0.65 * sky;
            let mut c = [0.0; 3];
            for k in 0..3 {
                c[k] = rig.ambient[k] * sky_ambient + rig.ground_bounce[k] * down;
            }
            let sun_lambert = clamp01(dir[0] * rig.sun_direction[0] + dir[1] * rig.sun_direction[1] + dir[2] * rig.sun_direction[2])
                .powf(CAR_LAMBERT_POWER) * rig.sun_intensity * shadow;
            for k in 0..3 {
                c[k] += rig.sun_color[k] * sun_lambert;
                c[k] *= albedo[k] * ao;
            }
            let i = (y * n + x) * 4;
            for k in 0..3 {
                out[i + k] = (finite(c[k] * rim, 0.0).max(0.0)) as f32;
            }
            out[i + 3] = 1.0;
        }
    }
}

pub struct CarLightmap {
    data: Box<[f32]>,
    key: Option<[f64; 22]>,
    acc: f64,
    baked: bool,
    has_car: bool,
}

impl CarLightmap {
    pub fn new() -> Self {
        Self { data: vec![0.0; SIZE * SIZE * 4].into_boxed_slice(), key: None, acc: 0.0, baked: false, has_car: false }
    }
    pub fn ready(&self) -> bool {
        self.baked && self.has_car
    }
    pub fn data(&self) -> &[f32] {
        &self.data
    }

    /// `CarLightmap.update(dt, car, weather)`; araç her zaman var. Dönüş: bu karede yeniden pişirildi mi (doku yükle).
    pub fn update(&mut self, dt: f64, weather: &CarWeather) -> bool {
        let step = finite(dt, 0.0).max(0.0);
        self.has_car = true;
        let rig = car_bounce_rig(weather);
        let key = rig_key(&rig);
        let first = !self.baked;
        let changed = first || self.key != Some(key);
        self.acc += step;
        if changed && (first || self.acc >= CAR_LIGHT_BAKE_INTERVAL) {
            bake(&rig, &mut self.data);
            self.baked = true;
            self.key = Some(key);
            self.acc = 0.0;
            return true;
        }
        false
    }
}
