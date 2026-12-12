//! PureCloudField — 1'e 1 Rust portu (referans: shutoko-nightdrive/src/pure-clouds-v2.js).
//! Pure 3.59 LCS `consts.lua`, `weather_clouds.lua`, `weather_clouds_types.lua`, `weather_clouds_pertrack.lua`.
//!
//! JS `Number` hassasiyeti gereken her hesap f64'tür; yalnız instance tamponuna yazarken f32'ye inilir
//! (JS `Float32Array` ataması ile aynı round-to-nearest-even). RNG çağrı sırası referansla aynıdır.
//! Simülasyon ve 32 float'lık instance verisi Rust belleğinde yaşar; JS'e hiçbir şey kopyalanmaz.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

pub const CLOUD_SPAWN_SCALE: f64 = 0.5;
pub const CLOUD_CELL_SIZE: f64 = 2000.0;
pub const CLOUD_CELL_DISTANCE: i32 = 6;
pub const CLOUD_DISTANCE_SHIFT_START: f64 = 4000.0;
pub const CLOUD_DISTANCE_SHIFT_END: f64 = 10000.0;
pub const CLOUD_FADE_NEARBY: f64 = 1000.0;
pub const DYN_CLOUDS_MIN_HEIGHT: f64 = 400.0;
pub const DYN_CLOUDS_MAX_HEIGHT: f64 = 1200.0;
pub const DYN_CLOUDS_DISTANT_HEIGHT: f64 = 250.0;
pub const HOVERING_MIN_HEIGHT: f64 = 1200.0;
pub const HOVERING_MAX_HEIGHT: f64 = 1600.0;
pub const CLOUD_SHAPE_SHIFTING_SPEED: f64 = 0.003;
pub const CLOUD_SHAPE_MOVING_SPEED: f64 = 0.05;
pub const MAX_RENDERED_CLOUDS: usize = 768;
pub const FLOATS_PER_CLOUD: usize = 32;
pub const DEFAULT_SEED: u32 = 20261202;

/// Referanstaki `this.cells.size > 280` eşiği.
const CELL_EVICT_THRESHOLD: usize = 280;

// ---------------------------------------------------------------------------------------------
// JS Math yardımcıları (NaN davranışı dahil)
// ---------------------------------------------------------------------------------------------

/// `Math.min(max, Math.max(min, v))`: NaN yayılır (Rust f64::max/min NaN'i yutar).
fn clamp(v: f64, min: f64, max: f64) -> f64 {
    if v.is_nan() {
        return v;
    }
    v.max(min).min(max)
}
/// `v <= 0 ? 0 : v >= 1 ? 1 : v` (NaN → NaN).
fn saturate(v: f64) -> f64 {
    if v <= 0.0 {
        0.0
    } else if v >= 1.0 {
        1.0
    } else {
        v
    }
}
fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}
fn lerp_inv_sat(v: f64, a: f64, b: f64) -> f64 {
    if a == b {
        0.0
    } else {
        saturate((v - a) / (b - a))
    }
}
fn smoothstep01(t: f64) -> f64 {
    let x = saturate(t);
    x * x * (3.0 - 2.0 * x)
}
/// `Number(x) || 0`
fn num_or0(v: f64) -> f64 {
    if v.is_nan() || v == 0.0 {
        0.0
    } else {
        v
    }
}
/// `x || 1` (0 ve NaN → 1)
fn or1(v: f64) -> f64 {
    if v.is_nan() || v == 0.0 {
        1.0
    } else {
        v
    }
}
/// JS `Math.max` (NaN yayılır).
fn jsmax(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}
fn hypot3(x: f64, y: f64, z: f64) -> f64 {
    x.hypot(y).hypot(z)
}

// ---------------------------------------------------------------------------------------------
// Deterministik rastgele sayı üretimi
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy)]
pub struct Mulberry32 {
    a: u32,
}

impl Mulberry32 {
    pub fn new(seed: u32) -> Self {
        Self { a: seed }
    }
    /// `Math.imul`/`>>> 0` ile aynı mod-2^32 aritmetiği.
    pub fn next(&mut self) -> f64 {
        self.a = self.a.wrapping_add(0x6d2b79f5);
        let a = self.a;
        let mut t = (a ^ (a >> 15)).wrapping_mul(1 | a);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
        ((t ^ (t >> 14)) as f64) / 4294967296.0
    }
}

/// `createLowFrequency2DNoise(0.001, seed)`
pub struct LowFrequencyNoise {
    perm: [u8; 512],
    frequency: f64,
}

impl LowFrequencyNoise {
    pub fn new(frequency: f64, seed: u32) -> Self {
        let mut rng = Mulberry32::new(seed);
        let mut p: [u8; 256] = std::array::from_fn(|i| i as u8);
        for i in (1..=255usize).rev() {
            let j = (rng.next() * (i + 1) as f64).floor() as usize;
            p.swap(i, j);
        }
        let perm = std::array::from_fn(|i| p[i & 255]);
        Self { perm, frequency }
    }
    fn lattice(&self, ix: i32, iz: i32) -> f64 {
        self.perm[((ix & 255) as usize) + self.perm[(iz & 255) as usize] as usize] as f64 / 255.0
    }
    pub fn sample(&self, x: f64, z: f64) -> f64 {
        let fx = x * self.frequency;
        let fz = z * self.frequency;
        let fix = fx.floor();
        let fiz = fz.floor();
        let tx = smoothstep01(fx - fix);
        let tz = smoothstep01(fz - fiz);
        // JS `ix & 255`: ToInt32 sonrası iki'nin tümleyeni. Değerler küçük olduğundan i64→i32 sarma aynıdır.
        let ix = fix as i64 as i32;
        let iz = fiz as i64 as i32;
        let a = self.lattice(ix, iz);
        let b = self.lattice(ix.wrapping_add(1), iz);
        let c = self.lattice(ix, iz.wrapping_add(1));
        let d = self.lattice(ix.wrapping_add(1), iz.wrapping_add(1));
        lerp(lerp(a, b, tx), lerp(c, d, tx), tz)
    }
}

// ---------------------------------------------------------------------------------------------
// Atlas sprite seçimi
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct AtlasType {
    count: u32,
    start_x: f64,
    start_y: f64,
    size_x: f64,
    size_y: f64,
}

const BLURRY: AtlasType = AtlasType { count: 16, start_x: 0.0, start_y: 0.0 / 8.0, size_x: 2.0 / 16.0, size_y: 1.0 / 8.0 };
const HOVERING: AtlasType = AtlasType { count: 16, start_x: 0.0, start_y: 2.0 / 8.0, size_x: 2.0 / 16.0, size_y: 1.0 / 8.0 };
const SPREAD: AtlasType = AtlasType { count: 6, start_x: 0.0, start_y: 4.0 / 8.0, size_x: 2.0 / 16.0, size_y: 1.0 / 8.0 };
const FLAT: AtlasType = AtlasType { count: 5, start_x: 0.0, start_y: 6.0 / 8.0, size_x: 2.0 / 16.0, size_y: 1.0 / 8.0 };
const BOTTOMS: AtlasType = AtlasType { count: 5, start_x: 0.0, start_y: 7.0 / 8.0, size_x: 1.0 / 16.0, size_y: 1.0 / 8.0 };

struct Sprite {
    index: u32,
    tex_start_x: f64,
    tex_start_y: f64,
    tex_size_x: f64,
    tex_size_y: f64,
    flip: bool,
}

fn pick_atlas_sprite(t: AtlasType, rng: &mut Mulberry32) -> Sprite {
    let index = (t.count - 1).min((rng.next() * t.count as f64).floor() as u32);
    let mut sx = t.start_x;
    let mut sy = t.start_y;
    for _ in 0..index {
        sx += t.size_x;
        if sx >= 1.0 - 1e-6 {
            sx -= 1.0;
            sy += t.size_y;
        }
    }
    let flip = rng.next() > 0.5;
    Sprite { index, tex_start_x: sx, tex_start_y: sy, tex_size_x: t.size_x, tex_size_y: t.size_y, flip }
}

// ---------------------------------------------------------------------------------------------
// Bulut durumu
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Default)]
struct Extras {
    base_proc_map_x: f64,
    base_proc_map_y: f64,
    base_proc_scale_x: f64,
    base_proc_scale_y: f64,
    nearby_cutoff_offset: f64,
    extra_fidelity: f64,
    lower_k: f64,
    opacity: f64,
    random_offset: f64,
}

/// Referanstaki `createBaseCloud` nesnesi. `colorR/G/B` her atamada birlikte (`= c.colorG = c.colorB = v`)
/// yazıldığından tek `color` alanı kayıpsızdır.
#[derive(Clone)]
struct Cloud {
    color: f64,
    proc_map_x: f64,
    proc_map_y: f64,
    proc_scale_x: f64,
    proc_scale_y: f64,
    proc_normal_scale_x: f64,
    proc_normal_scale_y: f64,
    proc_shape_shifting: f64,
    proc_sharpness_mult: f64,
    extra_fidelity: f64,
    opacity: f64,
    cutoff: f64,
    pos_x: f64,
    pos_y: f64,
    pos_z: f64,
    size_x: f64,
    size_y: f64,
    horizontal: bool,
    horizontal_heading: f64,
    side_x: f64,
    side_y: f64,
    side_z: f64,
    up_x: f64,
    up_y: f64,
    up_z: f64,
    noise_offset_x: f64,
    noise_offset_y: f64,
    normal_y_exp: f64,
    top_fog_boost: f64,
    material_kind: f64,
    order_by: f64,
    tex_start_x: f64,
    tex_start_y: f64,
    tex_size_x: f64,
    tex_size_y: f64,
    flip: bool,
    extras: Extras,
}

/// `createBaseCloud(rng)`: rng sırası procMapX, procMapY, procShapeShifting, noiseOffsetX, noiseOffsetY.
fn create_base_cloud(rng: &mut Mulberry32) -> Cloud {
    let proc_map_x = 0.6 + rng.next() * 0.1;
    let proc_map_y = 0.65 + rng.next() * 0.15;
    let proc_shape_shifting = rng.next();
    let noise_offset_x = rng.next();
    let noise_offset_y = rng.next();
    Cloud {
        color: 1.0,
        proc_map_x,
        proc_map_y,
        proc_scale_x: 1.0,
        proc_scale_y: 1.0,
        proc_normal_scale_x: 0.9,
        proc_normal_scale_y: 0.3,
        proc_shape_shifting,
        proc_sharpness_mult: 0.0,
        extra_fidelity: 0.0,
        opacity: 0.9,
        cutoff: 0.0,
        pos_x: 0.0,
        pos_y: 0.0,
        pos_z: 0.0,
        size_x: 100.0,
        size_y: 50.0,
        horizontal: false,
        horizontal_heading: 0.0,
        side_x: 1.0,
        side_y: 0.0,
        side_z: 0.0,
        up_x: 0.0,
        up_y: 1.0,
        up_z: 0.0,
        noise_offset_x,
        noise_offset_y,
        normal_y_exp: 1.0,
        top_fog_boost: 0.0,
        material_kind: 0.0,
        order_by: 0.0,
        tex_start_x: 0.0,
        tex_start_y: 0.0,
        tex_size_x: 0.125,
        tex_size_y: 0.125,
        flip: false,
        extras: Extras::default(),
    }
}

impl Cloud {
    /// `Object.assign(cloud, pickAtlasSprite(...))`
    fn assign_sprite(&mut self, s: &Sprite) {
        self.tex_start_x = s.tex_start_x;
        self.tex_start_y = s.tex_start_y;
        self.tex_size_x = s.tex_size_x;
        self.tex_size_y = s.tex_size_y;
        self.flip = s.flip;
    }
    fn set_proc_normal_share(&mut self, global_share: f64, total_intensity: f64) {
        self.proc_normal_scale_x = (1.0 - global_share) * total_intensity;
        self.proc_normal_scale_y = global_share * total_intensity;
    }
    /// `heading → side/up` (yatay bulutlar)
    fn set_heading_axes(&mut self) {
        let hr = (self.horizontal_heading * std::f64::consts::PI) / 180.0;
        self.side_x = hr.cos();
        self.side_y = 0.0;
        self.side_z = -hr.sin();
        self.up_x = hr.sin();
        self.up_y = 0.0;
        self.up_z = hr.cos();
    }
}

/// `setCloudPos` parametreleri; `None` = referansta `undefined` (`??` varsayılanı, height için rng).
#[derive(Default)]
struct PosParams {
    height: Option<f64>,
    size: Option<f64>,
    aspect_ratio: Option<f64>,
    distance: Option<f64>,
    pos: Option<(f64, f64)>,
    horizontal: bool,
    proc_scale: Option<f64>,
}

fn set_cloud_pos(cloud: &mut Cloud, p: &PosParams, rng: &mut Mulberry32) {
    let height = match p.height {
        Some(h) => h,
        None => 100.0 + rng.next() * 200.0,
    };
    let size_mult = p.size.unwrap_or(1.0);
    let aspect_ratio = p.aspect_ratio.unwrap_or(0.5);
    let distance_mult = p.distance.unwrap_or(10.0);
    let (px, pz) = match p.pos {
        None => {
            let a = rng.next() * std::f64::consts::PI * 2.0;
            (a.cos(), a.sin())
        }
        Some((x, z)) => {
            let len = or1(x.hypot(z));
            (x / len, z / len)
        }
    };
    let scale_rand = 1.0 + 0.5 * rng.next();
    cloud.size_x = 100.0 * size_mult * scale_rand * distance_mult;
    cloud.size_y = 100.0 * aspect_ratio * size_mult * scale_rand * distance_mult;
    cloud.pos_x = 400.0 * px * distance_mult;
    cloud.pos_y = height * distance_mult;
    cloud.pos_z = 400.0 * pz * distance_mult;
    cloud.horizontal = p.horizontal;
    let ps = p.proc_scale.unwrap_or(1.0) * size_mult;
    cloud.proc_scale_x = 1.0 * ps;
    cloud.proc_scale_y = (if cloud.horizontal { 1.0 } else { 1.2 }) * aspect_ratio * ps;
}

fn init_dynamic_cloud(cloud: &mut Cloud, world_x: f64, world_y: f64, world_z: f64, rng: &mut Mulberry32) {
    let type_random = rng.next();
    let fidelity_random = rng.next();
    let size_random = rng.next();
    let tex = if type_random > 0.95 {
        pick_atlas_sprite(HOVERING, rng)
    } else if type_random > 0.9 {
        pick_atlas_sprite(SPREAD, rng)
    } else {
        pick_atlas_sprite(BLURRY, rng)
    };
    cloud.assign_sprite(&tex);
    cloud.proc_map_x = 0.6;
    cloud.proc_map_y = 0.9;
    cloud.proc_sharpness_mult = lerp(0.0, 0.5, fidelity_random);
    cloud.extra_fidelity = lerp(0.7, 0.3, fidelity_random);
    cloud.set_proc_normal_share(lerp(1.0, 0.7, fidelity_random), 1.5);
    let cloud_size = lerp(2.0, 5.0, size_random) * CLOUD_SPAWN_SCALE;
    set_cloud_pos(
        cloud,
        &PosParams {
            pos: Some((world_x, world_z)),
            size: Some(cloud_size),
            proc_scale: Some(lerp(1.6, 1.2, fidelity_random) / cloud_size),
            ..Default::default()
        },
        rng,
    );
    cloud.material_kind = 0.0;
    cloud.extras.base_proc_map_x = cloud.proc_map_x;
    cloud.extras.base_proc_map_y = cloud.proc_map_y;
    cloud.extras.base_proc_scale_x = cloud.proc_scale_x;
    cloud.extras.base_proc_scale_y = cloud.proc_scale_y;
    cloud.extras.nearby_cutoff_offset = lerp(-0.3, 0.3, rng.next());
    cloud.extras.extra_fidelity = cloud.extra_fidelity;
    cloud.extras.lower_k = lerp_inv_sat(world_y, DYN_CLOUDS_MAX_HEIGHT, DYN_CLOUDS_MIN_HEIGHT);
}

fn init_bottom_cloud(cloud: &mut Cloud, main: &Cloud, rng: &mut Mulberry32) {
    cloud.assign_sprite(&pick_atlas_sprite(BOTTOMS, rng));
    cloud.horizontal = true;
    cloud.horizontal_heading = rng.next() * 360.0;
    cloud.proc_scale_x = 0.8;
    cloud.proc_scale_y = 0.8;
    cloud.proc_map_x = main.proc_map_x * 0.8;
    cloud.proc_map_y = main.proc_map_y;
    cloud.proc_sharpness_mult = main.proc_sharpness_mult;
    cloud.extra_fidelity = main.extra_fidelity;
    let size = (main.size_x + main.size_y) * 0.5;
    cloud.size_x = size;
    cloud.size_y = size;
    cloud.set_proc_normal_share(0.2, 1.8);
    cloud.material_kind = 1.0;
}

fn init_hovering_cloud(cloud: &mut Cloud, world_x: f64, world_z: f64, rng: &mut Mulberry32) {
    let is_spread = rng.next() > 0.3;
    if is_spread {
        cloud.assign_sprite(&pick_atlas_sprite(SPREAD, rng));
        cloud.proc_map_x = 0.4;
        cloud.proc_map_y = 1.0;
        cloud.proc_sharpness_mult = 0.0;
        cloud.extra_fidelity = 1.0;
        cloud.set_proc_normal_share(0.2, 1.0);
        let size = lerp(4.0, 6.0, rng.next()) * CLOUD_SPAWN_SCALE;
        set_cloud_pos(
            cloud,
            &PosParams {
                pos: Some((world_x, world_z)),
                horizontal: true,
                size: Some(size),
                proc_scale: Some(0.1 / CLOUD_SPAWN_SCALE),
                aspect_ratio: Some(0.33),
                ..Default::default()
            },
            rng,
        );
        cloud.proc_scale_y *= 4.0;
        cloud.opacity = lerp(0.15, 0.35, rng.next());
        cloud.material_kind = 3.0;
    } else {
        cloud.assign_sprite(&pick_atlas_sprite(HOVERING, rng));
        let r = rng.next() * 0.15;
        cloud.proc_map_x = 0.5 + r;
        cloud.proc_map_y = 0.9 + r;
        cloud.proc_sharpness_mult = 0.0;
        cloud.extra_fidelity = 0.6;
        cloud.set_proc_normal_share(0.2, 2.0);
        let size = lerp(8.0, 12.0, rng.next()) * CLOUD_SPAWN_SCALE;
        set_cloud_pos(
            cloud,
            &PosParams {
                pos: Some((world_x, world_z)),
                horizontal: true,
                size: Some(size),
                proc_scale: Some(0.2 / CLOUD_SPAWN_SCALE),
                ..Default::default()
            },
            rng,
        );
        cloud.opacity *= 0.5;
        cloud.material_kind = 2.0;
    }
    cloud.horizontal_heading = -1.0;
    cloud.extras.extra_fidelity = cloud.extra_fidelity;
}

fn init_low_horizon_cloud(cloud: &mut Cloud, dir_x: f64, dir_z: f64, distance_frac: f64, rng: &mut Mulberry32) {
    let tex = pick_atlas_sprite(FLAT, rng);
    cloud.assign_sprite(&tex);
    let height_fixes = [0.0, 4.0, -10.0];
    cloud.proc_map_x = 0.65;
    cloud.proc_map_y = 0.95;
    cloud.proc_sharpness_mult = rng.next() * 0.5;
    cloud.extra_fidelity = 1.2;
    cloud.opacity = 0.8;
    cloud.order_by = 1e12 + distance_frac * 1e10;
    cloud.extras.opacity = cloud.opacity;
    cloud.extras.extra_fidelity = cloud.extra_fidelity;
    cloud.extras.random_offset = dir_x.atan2(dir_z);
    cloud.extras.base_proc_map_x = cloud.proc_map_x;
    cloud.extras.base_proc_map_y = cloud.proc_map_y;
    cloud.set_proc_normal_share(0.2, 2.0);
    let base_height = 22.0 - 5.0 * distance_frac + height_fixes.get(tex.index as usize).copied().unwrap_or(0.0);
    set_cloud_pos(
        cloud,
        &PosParams {
            pos: Some((dir_x, dir_z)),
            height: Some(base_height),
            distance: Some(50.0 + distance_frac),
            size: Some(1.3),
            aspect_ratio: Some(0.3),
            ..Default::default()
        },
        rng,
    );
    cloud.material_kind = 0.0;
}

fn transition_heading_angle(current: f64, target: f64, wind_speed: f64, dt: f64) -> f64 {
    if current == -1.0 {
        return target;
    }
    let mut delta = target - current;
    if delta > 180.0 {
        delta -= 360.0;
    } else if delta < -180.0 {
        delta += 360.0;
    }
    current + delta * dt.min(0.1) * lerp_inv_sat(wind_speed, 0.002, 0.009) * 0.02
}

// ---------------------------------------------------------------------------------------------
// Hücreler
// ---------------------------------------------------------------------------------------------

struct Entry {
    cloud: Cloud,
    base_x: f64,
    base_y: f64,
    base_z: f64,
    base_opacity: f64,
    visibility_offset: f64,
    weather_threshold0: f64,
    weather_threshold1: f64,
    flat_cloud: Option<Box<Cloud>>,
}

struct Cell {
    center_x: f64,
    center_z: f64,
    /// Her girdinin paylaştığı hücre RNG'si (`e.rng`): bottom bulutlar tembel yaratılırken kullanılır.
    rng: Mulberry32,
    dynamic: Vec<Entry>,
    hovering: Vec<Entry>,
    last_used: u64,
}

#[derive(Default)]
struct CellHasher(u64);
impl Hasher for CellHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0.rotate_left(5) ^ b as u64).wrapping_mul(0x517c_c1b7_2722_0a95);
        }
    }
    fn write_i32(&mut self, v: i32) {
        self.0 = (self.0.rotate_left(5) ^ v as u32 as u64).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}
type CellMap = HashMap<(i32, i32), usize, BuildHasherDefault<CellHasher>>;

/// Sıralanacak bulutun kaynağı (JS'te nesne referansı).
#[derive(Clone, Copy)]
enum Src {
    Hovering(u32, u8),
    Dynamic(u32, u8),
    Flat(u32, u8),
    Static(u32),
}

#[derive(Clone, Copy)]
struct Active {
    order_by: f64,
    seq: u32,
    src: Src,
}

/// `PureCloudField.update(dt, params)` girdileri (JS `params` nesnesi).
#[derive(Clone, Copy, Debug)]
pub struct CloudParams {
    pub clouds: f64,
    pub clouds_density: f64,
    pub humidity: f64,
    pub clear: f64,
    pub overcast: f64,
    pub fog: f64,
    pub sun_dir_y: f64,
    pub wind_kph: f64,
    pub wind_direction: f64,
    pub camera_x: f64,
    pub camera_y: f64,
    pub camera_z: f64,
    pub clouds_mult: f64,
}

pub struct CloudField {
    seed: u32,
    cloud_noise: LowFrequencyNoise,
    cells: CellMap,
    slab: Vec<Cell>,
    free: Vec<usize>,
    wind_offset_x: f64,
    wind_offset_z: f64,
    night_early_smooth_k: f64,
    time_accumulator: f64,
    instance_data: Box<[f32]>,
    active: Vec<Active>,
    static_clouds: Vec<Cloud>,
    count: usize,
    stamp: u64,
}

impl CloudField {
    pub fn new(seed: u32) -> Self {
        let mut field = CloudField {
            seed,
            cloud_noise: LowFrequencyNoise::new(0.001, seed ^ 0x5a5a5a5a),
            cells: CellMap::default(),
            slab: Vec::with_capacity(CELL_EVICT_THRESHOLD + 200),
            free: Vec::new(),
            wind_offset_x: 0.0,
            wind_offset_z: 0.0,
            night_early_smooth_k: -1.0,
            time_accumulator: 0.0,
            instance_data: vec![0.0f32; MAX_RENDERED_CLOUDS * FLOATS_PER_CLOUD].into_boxed_slice(),
            active: Vec::with_capacity(2048),
            static_clouds: Vec::new(),
            count: 0,
            stamp: 0,
        };
        field.init_static_clouds(Mulberry32::new(seed));
        field
    }

    pub fn count(&self) -> usize {
        self.count
    }
    /// Yalnız ilk `count * FLOATS_PER_CLOUD` float geçerlidir.
    pub fn instance_data(&self) -> &[f32] {
        &self.instance_data[..self.count * FLOATS_PER_CLOUD]
    }
    pub fn cell_count(&self) -> usize {
        self.cells.len()
    }
    pub fn static_cloud_count(&self) -> usize {
        self.static_clouds.len()
    }

    fn init_static_clouds(&mut self, mut rng: Mulberry32) {
        for j in 1..=35 {
            let angle = (std::f64::consts::PI * 2.0 * (j as f64 + rng.next())) / 35.0;
            let mut dir_x = angle.sin();
            let mut dir_z = angle.cos();
            let count = (rng.next() * 2.5 + 1.0).floor() as i32;
            for i in 1..=count {
                let mut c = create_base_cloud(&mut rng);
                init_low_horizon_cloud(&mut c, dir_x, dir_z, 1.0 - i as f64 / count as f64, &mut rng);
                let side_len = or1((-c.pos_z).hypot(c.pos_x));
                c.side_x = -c.pos_z / side_len;
                c.side_y = 0.0;
                c.side_z = c.pos_x / side_len;
                self.static_clouds.push(c);
                let ra = rng.next() * std::f64::consts::PI * 2.0;
                dir_x += ra.cos() * 0.2;
                dir_z += ra.sin() * 0.2;
                let d_len = or1(dir_x.hypot(dir_z));
                dir_x /= d_len;
                dir_z /= d_len;
            }
        }
    }

    fn get_or_create_cell(&mut self, ix: i32, iz: i32) -> usize {
        if let Some(&slot) = self.cells.get(&(ix, iz)) {
            return slot;
        }
        let cell_seed = self.seed
            ^ (ix.wrapping_add(10007)).wrapping_mul(73856093) as u32
            ^ (iz.wrapping_add(10009)).wrapping_mul(19349663) as u32;
        let mut rng = Mulberry32::new(cell_seed);
        let point_ax = ix as f64 * CLOUD_CELL_SIZE;
        let point_az = iz as f64 * CLOUD_CELL_SIZE;
        let center_x = point_ax + CLOUD_CELL_SIZE * 0.5;
        let center_z = point_az + CLOUD_CELL_SIZE * 0.5;

        let mut dynamic = Vec::with_capacity(8);
        let mut hovering_v = Vec::with_capacity(2);
        for i in 0..10 {
            let hovering = i >= 8;
            let wx = lerp(point_ax, point_ax + CLOUD_CELL_SIZE, rng.next());
            let wy = if hovering {
                lerp(HOVERING_MIN_HEIGHT, HOVERING_MAX_HEIGHT, rng.next())
            } else {
                lerp(DYN_CLOUDS_MIN_HEIGHT, DYN_CLOUDS_MAX_HEIGHT, rng.next())
            };
            let wz = lerp(point_az, point_az + CLOUD_CELL_SIZE, rng.next());
            let mut cloud = create_base_cloud(&mut rng);
            if hovering {
                init_hovering_cloud(&mut cloud, wx, wz, &mut rng);
            } else {
                init_dynamic_cloud(&mut cloud, wx, wy, wz, &mut rng);
            }
            // Offset threshold slightly above 0.025 so Clear (clouds=0.01) stays essentially cloud-free
            let wt = 0.03 + self.cloud_noise.sample(wx, wz) * if hovering { 0.4 } else { 0.92 };
            let base_opacity = cloud.opacity;
            let visibility_offset = 1.0 + if hovering { 0.5 } else { rng.next() };
            let entry = Entry {
                cloud,
                base_x: wx,
                base_y: wy,
                base_z: wz,
                base_opacity,
                visibility_offset,
                weather_threshold0: wt,
                weather_threshold1: 0.05 + wt,
                flat_cloud: None,
            };
            if hovering {
                hovering_v.push(entry);
            } else {
                dynamic.push(entry);
            }
        }
        let cell = Cell { center_x, center_z, rng, dynamic, hovering: hovering_v, last_used: 0 };
        let slot = if let Some(slot) = self.free.pop() {
            self.slab[slot] = cell;
            slot
        } else {
            self.slab.push(cell);
            self.slab.len() - 1
        };
        self.cells.insert((ix, iz), slot);
        slot
    }

    /// `PureCloudField.update()`; döndürdüğü değer render edilecek bulut sayısıdır.
    pub fn update(&mut self, dt: f64, params: &CloudParams) -> usize {
        let step = clamp(num_or0(dt), 0.0, 0.1);
        self.time_accumulator += step;
        let cc_clouds_raw = clamp(num_or0(params.clouds), 0.0, 1.0);
        let humidity = clamp(num_or0(params.humidity), 0.0, 1.0);
        let clouds_mult = clamp(params.clouds_mult, 0.0, 1.0);
        let cc_clouds = if cc_clouds_raw <= 0.02 {
            cc_clouds_raw * clouds_mult
        } else {
            lerp(humidity * 0.02, 1.0, cc_clouds_raw * clouds_mult)
        };
        let cc_density = clamp(num_or0(params.clouds_density), 0.0, 1.0);
        let clear = clamp(params.clear, 0.0, 1.0);
        let overcast = clamp(num_or0(params.overcast), 0.0, 1.0);
        let final_fog = clamp(num_or0(params.fog), 0.0, 1.0);
        let sun_dir_y = clamp(num_or0(params.sun_dir_y), -1.0, 1.0);
        let sun_angle_deg = (sun_dir_y.asin() * 180.0) / std::f64::consts::PI;
        let night_k = saturate(1.0 - 4.0 * (sun_dir_y + 0.2));
        let night_early_k = smoothstep01(lerp_inv_sat(sun_dir_y, 0.3, -0.05));
        self.night_early_smooth_k = if self.night_early_smooth_k < 0.0 {
            night_early_k
        } else {
            lerp(night_early_k, self.night_early_smooth_k, 0.99f64.powf(step * 60.0))
        };

        let wind_angle_rad = (num_or0(params.wind_direction) * std::f64::consts::PI) / 180.0;
        let wind_dir_x = wind_angle_rad.sin();
        let wind_dir_z = wind_angle_rad.cos();
        let base_wind_speed = clamp(num_or0(params.wind_kph), 0.0, 200.0) / 3.6;
        let wind_jitter = (self.time_accumulator * 0.031).sin() * 0.6 + (self.time_accumulator * 0.017).cos() * 0.4;
        let wind_speed = jsmax(0.5, base_wind_speed * 4.0 + wind_jitter * 4.0);
        let wind_angle_deg = (wind_dir_z.atan2(-wind_dir_x) * 180.0) / std::f64::consts::PI;

        let cam_world_x = num_or0(params.camera_x) + self.wind_offset_x;
        let cam_world_y = num_or0(params.camera_y);
        let cam_world_z = num_or0(params.camera_z) + self.wind_offset_z;
        self.wind_offset_x += wind_dir_x * wind_speed * step;
        self.wind_offset_z += wind_dir_z * wind_speed * step;

        self.active.clear();

        if cc_clouds <= 0.025 {
            self.count = 0;
            return 0;
        }

        let cell_distance = jsmax(2.0, (CLOUD_CELL_DISTANCE as f64 * (1.0 - final_fog * 0.3)).ceil()) as i32;
        let center_ix = (cam_world_x / CLOUD_CELL_SIZE).floor() as i32;
        let center_iz = (cam_world_z / CLOUD_CELL_SIZE).floor() as i32;
        self.stamp += 1;
        let stamp = self.stamp;

        let wind_delta = wind_speed * step * CLOUD_SHAPE_MOVING_SPEED;
        let shape_shifting_delta = step * CLOUD_SHAPE_SHIFTING_SPEED;
        let fade_nearby_inv = 500.0 / CLOUD_FADE_NEARBY;
        let extra_thick = lerp_inv_sat(clear, 1.0, 0.5);
        let cloud_dark = jsmax((1.0 - clear) * 0.2, cc_density);
        let clouds_height = lerp(1.0, 0.5, cc_density);
        let map_y_mult = lerp(1.0, 1.2, night_early_k);
        let proc_scale_mult = lerp(1.0, 0.8, self.night_early_smooth_k);
        let dist_denom = lerp(
            4.0,
            0.5,
            jsmax(jsmax(0.0, cc_clouds * (1.0 - clear) - cc_density).powf(8.0), night_k * 0.8),
        ) * cell_distance as f64
            * CLOUD_CELL_SIZE;
        let dist_mult = 1.0 / jsmax(1.0, dist_denom);
        let overcast_boost_term =
            lerp_inv_sat(sun_angle_deg, -6.0, 12.0) * jsmax(0.0, overcast - cc_density.sqrt());

        let mut seq: u32 = 0;
        let mut push = |active: &mut Vec<Active>, order_by: f64, src: Src| {
            active.push(Active { order_by, seq, src });
            seq += 1;
        };

        for dx in -cell_distance..=cell_distance {
            for dz in -cell_distance..=cell_distance {
                let slot = self.get_or_create_cell(center_ix + dx, center_iz + dz);
                let cell = &mut self.slab[slot];
                cell.last_used = stamp;
                let cell_dist = (cell.center_x - cam_world_x).hypot(cell.center_z - cam_world_z);
                let distance_k = smoothstep01(
                    lerp_inv_sat(cell_dist, CLOUD_DISTANCE_SHIFT_END, CLOUD_DISTANCE_SHIFT_START).powf(0.8),
                );

                for (i, e) in cell.hovering.iter_mut().enumerate() {
                    let c = &mut e.cloud;
                    c.pos_x = e.base_x - cam_world_x;
                    c.pos_y = e.base_y - cam_world_y;
                    c.pos_z = e.base_z - cam_world_z;
                    let d = c.pos_x.hypot(c.pos_z);
                    let vis = 1.0
                        - saturate((e.visibility_offset * d * 5.0) / (cell_distance as f64 * CLOUD_CELL_SIZE) - 4.0);
                    let mut op = e.base_opacity * vis * (1.0 - 0.2 * cc_clouds) * clouds_mult;
                    if op > 0.001 {
                        let weather_cutoff =
                            1.0 - lerp_inv_sat(cc_clouds, e.weather_threshold0, e.weather_threshold1);
                        op *= (0.5 + 0.5 * cc_clouds) * (1.0 - weather_cutoff);
                        if op > 0.002 && weather_cutoff < 0.999 {
                            c.opacity = op;
                            c.cutoff = weather_cutoff;
                            c.extra_fidelity = lerp(c.extras.extra_fidelity, -2.0, night_early_k);
                            c.horizontal_heading =
                                transition_heading_angle(c.horizontal_heading, wind_angle_deg, wind_speed, step);
                            c.set_heading_axes();
                            let up_dot = wind_dir_x * c.up_x + wind_dir_z * c.up_z;
                            let side_dot = wind_dir_x * c.side_x + wind_dir_z * c.side_z;
                            let wd_c = (0.15 * wind_speed * step * CLOUD_SHAPE_MOVING_SPEED) / jsmax(1.0, c.size_x);
                            c.noise_offset_x -= wd_c * side_dot;
                            c.noise_offset_y -= wd_c * up_dot;
                            c.color = 1.0;
                            c.normal_y_exp = 1.0;
                            c.top_fog_boost = 0.0;
                            c.order_by = d * d + c.pos_y * c.pos_y + 1e9;
                            push(&mut self.active, c.order_by, Src::Hovering(slot as u32, i as u8));
                        }
                    }
                }

                let cell_rng = &mut cell.rng;
                for (i, e) in cell.dynamic.iter_mut().enumerate() {
                    let c = &mut e.cloud;
                    c.pos_x = e.base_x - cam_world_x;
                    let raw_y = e.base_y * clouds_height - cam_world_y;
                    c.pos_z = e.base_z - cam_world_z;
                    let hor_dist = c.pos_x.hypot(c.pos_z);
                    let full_dist = or1(hor_dist.hypot(raw_y));
                    c.opacity = lerp_inv_sat(
                        hor_dist,
                        (CLOUD_CELL_DISTANCE as f64 + 0.5) * CLOUD_CELL_SIZE,
                        (CLOUD_CELL_DISTANCE as f64 - 0.5) * CLOUD_CELL_SIZE,
                    ) * e.base_opacity
                        * saturate(1.0 - full_dist * dist_mult)
                        * saturate(full_dist / 200.0 - 1.0);

                    if c.opacity <= 0.001 {
                        continue;
                    }

                    let looking_from_below = saturate(raw_y / full_dist);
                    c.normal_y_exp = 1.0 + 2.0 * looking_from_below;
                    c.top_fog_boost = 0.2 * looking_from_below;

                    let wind_delta_c = wind_delta / jsmax(1.0, c.size_x);
                    let nearby_cutoff =
                        2.0 + c.extras.nearby_cutoff_offset - (hor_dist / jsmax(1.0, raw_y)) * fade_nearby_inv;
                    let weather_cutoff = 1.0 - lerp_inv_sat(cc_clouds, e.weather_threshold0, e.weather_threshold1);
                    c.cutoff = jsmax(saturate(nearby_cutoff), weather_cutoff);
                    c.pos_y = lerp(DYN_CLOUDS_DISTANT_HEIGHT + c.size_y * 0.4, raw_y + c.size_y * 0.8, distance_k);
                    c.order_by = full_dist;

                    if c.cutoff < 0.999 {
                        c.extra_fidelity = lerp(c.extras.extra_fidelity, -2.0, night_early_k);
                        c.proc_map_x =
                            lerp(c.extras.base_proc_map_x, c.extras.base_proc_map_x * 0.5, extra_thick) / map_y_mult;
                        c.proc_map_y = c.extras.base_proc_map_y;
                        c.proc_scale_x = c.extras.base_proc_scale_x * proc_scale_mult;
                        c.proc_scale_y = c.extras.base_proc_scale_y * proc_scale_mult;
                        let inv_hor = 1.0 / jsmax(1.0, hor_dist);
                        let fwd = wind_dir_x * c.pos_x * inv_hor + wind_dir_z * c.pos_z * inv_hor;
                        let side = wind_dir_x * c.pos_z * inv_hor - wind_dir_z * c.pos_x * inv_hor;
                        c.noise_offset_x += wind_delta_c * side * c.proc_scale_x;
                        c.proc_shape_shifting += (shape_shifting_delta + wind_delta_c * fwd * 0.5) * c.proc_scale_x;
                        let shade = lerp(1.0, 0.5, cloud_dark * c.extras.lower_k) * (1.0 + 4.0 * overcast_boost_term);
                        c.color = shade;
                        push(&mut self.active, c.order_by, Src::Dynamic(slot as u32, i as u8));
                    }

                    let flat_cutoff = jsmax(1.0 - saturate(0.5 + nearby_cutoff), weather_cutoff);
                    if flat_cutoff < 0.999 {
                        let f = e.flat_cloud.get_or_insert_with(|| {
                            let mut f = create_base_cloud(cell_rng);
                            init_bottom_cloud(&mut f, c, cell_rng);
                            f.set_heading_axes();
                            Box::new(f)
                        });
                        f.cutoff = flat_cutoff;
                        f.opacity = c.opacity;
                        f.pos_x = c.pos_x;
                        f.pos_y = c.pos_y - c.size_y * 0.22;
                        f.pos_z = c.pos_z;
                        f.proc_map_x = c.proc_map_x * 0.8;
                        f.proc_map_y = c.proc_map_y;
                        let up_dot = wind_dir_x * f.up_x + wind_dir_z * f.up_z;
                        let side_dot = wind_dir_x * f.side_x + wind_dir_z * f.side_z;
                        f.noise_offset_x -= wind_delta_c * side_dot;
                        f.noise_offset_y -= wind_delta_c * up_dot;
                        f.proc_shape_shifting += (shape_shifting_delta + wind_delta_c * 0.5) * 0.5;
                        let bottom_shade =
                            lerp(1.0, 0.5, cloud_dark * c.extras.lower_k) * (1.0 + 5.0 * overcast_boost_term);
                        f.color = bottom_shade;
                        f.normal_y_exp = 1.5;
                        f.top_fog_boost = 0.0;
                        f.order_by = full_dist + 10.0;
                        push(&mut self.active, f.order_by, Src::Flat(slot as u32, i as u8));
                    }
                }
            }
        }

        let mut static_cutoff = jsmax(saturate(1.0 - cc_clouds * 1.5), lerp_inv_sat(cc_clouds, 0.6, 0.9)).powi(2);
        static_cutoff = lerp(static_cutoff, 1.0, night_k);
        if static_cutoff < 0.99 {
            let dt_local = step.min(0.05);
            let proc_map_lerp = jsmax(0.0, cc_clouds - 0.5);
            let wind_speed_norm = saturate(wind_speed / 100.0);
            for (i, c) in self.static_clouds.iter_mut().enumerate() {
                let with_wind = c.side_x * wind_dir_x + c.side_z * wind_dir_z;
                c.noise_offset_x += (0.2 + wind_speed_norm) * 0.002 * dt_local * with_wind;
                c.proc_shape_shifting += (1.0 + wind_speed_norm * (1.0 - with_wind)) * 0.002 * dt_local;
                c.extras.random_offset += step * 0.1;
                c.cutoff = static_cutoff
                    + c.extras.random_offset.sin() * 0.2
                    + (-c.extras.random_offset * 0.271).sin() * 0.1;
                c.opacity = c.extras.opacity * clouds_mult;
                c.proc_map_y = lerp(c.extras.base_proc_map_y, c.extras.base_proc_map_x, proc_map_lerp);
                c.color = 1.0;
                c.normal_y_exp = 1.0;
                c.top_fog_boost = 0.0;
                if c.cutoff < 0.999 && c.opacity > 0.002 {
                    push(&mut self.active, c.order_by, Src::Static(i as u32));
                }
            }
        }

        // `active.sort((a, b) => b.orderBy - a.orderBy)`: V8 sort kararlıdır; eşitlikte ekleme sırası (seq)
        // korunur, böylece ayırıcı anahtarla kararsız (ayırma-yok) sıralama aynı sonucu verir.
        self.active.sort_unstable_by(|a, b| {
            b.order_by.partial_cmp(&a.order_by).unwrap_or(std::cmp::Ordering::Equal).then(a.seq.cmp(&b.seq))
        });
        let count = self.active.len().min(MAX_RENDERED_CLOUDS);
        let start_idx = self.active.len() - count;

        for i in 0..count {
            let src = self.active[start_idx + i].src;
            let c: &Cloud = match src {
                Src::Hovering(s, k) => &self.slab[s as usize].hovering[k as usize].cloud,
                Src::Dynamic(s, k) => &self.slab[s as usize].dynamic[k as usize].cloud,
                Src::Flat(s, k) => self.slab[s as usize].dynamic[k as usize].flat_cloud.as_deref().expect("flat cloud"),
                Src::Static(k) => &self.static_clouds[k as usize],
            };
            write_instance(&mut self.instance_data[i * FLOATS_PER_CLOUD..(i + 1) * FLOATS_PER_CLOUD], c);
        }
        self.count = count;

        // JS bu temizliği sıralamadan önce yapar; hücre durumunu yalnız bir sonraki kare gözlemlediğinden
        // (etkin liste slab indeksleri kullandığı için) burada, yazımdan sonra yapmak eşdeğerdir.
        if self.cells.len() > CELL_EVICT_THRESHOLD {
            let slab = &self.slab;
            let free = &mut self.free;
            self.cells.retain(|_, slot| {
                let keep = slab[*slot].last_used == stamp;
                if !keep {
                    free.push(*slot);
                }
                keep
            });
        }
        count
    }
}

/// 8 × vec4 instance düzeni (`pure-clouds-v2.js` satır 757–795).
fn write_instance(out: &mut [f32], c: &Cloud) {
    let (rx, ry, rz, ux, uy, uz);
    if c.horizontal {
        rx = c.side_x;
        ry = c.side_y;
        rz = c.side_z;
        ux = c.up_x;
        uy = c.up_y;
        uz = c.up_z;
    } else {
        let len = or1(hypot3(c.pos_x, c.pos_y, c.pos_z));
        let dx = c.pos_x / len;
        let dy = c.pos_y / len;
        let dz = c.pos_z / len;
        let mut rxx = -dz;
        let ryy = 0.0;
        let mut rzz = dx;
        let r_len = rxx.hypot(rzz);
        if r_len > 1e-5 {
            rxx /= r_len;
            rzz /= r_len;
        } else {
            rxx = 1.0;
            rzz = 0.0;
        }
        let mut uxx = ryy * dz - rzz * dy;
        let mut uyy = rzz * dx - rxx * dz;
        let mut uzz = rxx * dy - ryy * dx;
        let u_len = or1(hypot3(uxx, uyy, uzz));
        uxx /= u_len;
        uyy /= u_len;
        uzz /= u_len;
        rx = rxx;
        ry = ryy;
        rz = rzz;
        ux = uxx;
        uy = uyy;
        uz = uzz;
    }
    let v: [f64; FLOATS_PER_CLOUD] = [
        c.pos_x,
        c.pos_y,
        c.pos_z,
        saturate(c.cutoff),
        rx,
        ry,
        rz,
        c.size_x * if c.horizontal { 0.55 } else { 0.72 },
        ux,
        uy,
        uz,
        c.size_y * 0.5,
        c.tex_start_x,
        c.tex_start_y,
        if c.flip { -c.tex_size_x } else { c.tex_size_x },
        c.tex_size_y,
        c.noise_offset_x,
        c.noise_offset_y,
        c.proc_scale_x,
        c.proc_scale_y,
        c.proc_map_x,
        c.proc_map_y,
        c.proc_sharpness_mult,
        c.proc_shape_shifting,
        c.color,
        c.color,
        c.color,
        saturate(c.opacity),
        c.proc_normal_scale_x,
        c.proc_normal_scale_y,
        c.normal_y_exp,
        if c.horizontal { -(1.0 + c.material_kind) } else { 1.0 + c.top_fog_boost },
    ];
    for (dst, src) in out.iter_mut().zip(v) {
        *dst = src as f32;
    }
}
