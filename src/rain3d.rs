//! Referans src/rain3d.js (CSP accRainDrops_cs_generation) + src/rain-occlusion.js `RainOcclusion`.
//! Durumsuz hücre ızgarası: her karede 32x32 aday, hash kapısı, sarmalanmış kutu, yakın/frustum/kapanma elemesi.
//! Koordinatlar referansın sahne çerçevesinde (araç merkezli kayan orijin) — Rust dünya çerçevesiyle aynı.
use glam::{Mat4, Vec3, Vec4};

const GRID: usize = 32;
const MAX: usize = GRID * GRID;
const DROP_RADIUS: f64 = 0.0016;
const POSITION_DRIFT: f64 = 15.0;
const FADE_OFFSET: f64 = 4.0;
const FADE_SLOPE: f64 = 0.25;
const NEAR_START: f64 = 0.8;
const NEAR_SLOPE: f64 = 2.5;
const OCCLUSION_ABOVE: f64 = 0.01;
const OCCLUSION_BELOW: f64 = -0.13;
const FRUSTUM_EPSILON: f64 = -0.5;
const HASH_A: f64 = 12.9898;
const HASH_B: f64 = 78.233;
const HASH_SCALE: f64 = 0.12345;
const HASH_MULT: f64 = 43758.5469;
const HASH_OFFSETS: [f64; 4] = [1.12345, 2.12345, 4.12345, 5.12345];
const JITTER_A: f64 = 1397.0;
const JITTER_B: f64 = 3971.0;

const BOX_WIDTH: f64 = 40.0;
const BOX_DEPTH: f64 = 32.0;
const BOX_HEIGHT: f64 = 24.0;
const VERTICAL_OFFSET: f64 = 6.0;
const DISTANCE_FADE_MULT: f64 = 0.5;

fn fract(v: f64) -> f64 {
    v - v.floor()
}
fn unit(v: f64) -> f64 {
    v.clamp(0.0, 1.0)
}
fn wrap_box(value: f64, min: f64, size: f64) -> f64 {
    min + fract((value - min) / size) * size
}
fn rain_hash4(cell_x: f64) -> [f64; 4] {
    [
        fract((cell_x * HASH_OFFSETS[0]).sin() * HASH_MULT),
        fract((cell_x * HASH_OFFSETS[1]).sin() * HASH_MULT),
        fract((cell_x * HASH_OFFSETS[2]).sin() * HASH_MULT),
        fract((cell_x * HASH_OFFSETS[3]).sin() * HASH_MULT),
    ]
}
fn rain_gate(cell_x: f64, cell_z: f64, seed: f64) -> f64 {
    let x = cell_x + seed * 0.6180339887498949;
    let z = cell_z + seed;
    fract(((x * HASH_A + z * HASH_B) * HASH_SCALE).sin() * HASH_MULT)
}

/// csp-rain.js rainVelocity / incomingRain
#[derive(Clone, Copy)]
pub struct RainWind {
    pub velocity: [f64; 3],
}
impl RainWind {
    pub fn new() -> Self {
        Self { velocity: [1.5, -19.0, 0.8] }
    }
    fn incoming(&self) -> [f64; 3] {
        let v = self.velocity;
        let s = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        [v[0] / s, -v[1] / s, v[2] / s]
    }
}

/// rain-occlusion.js: yağış yörüngesi boyunca en yüksek engelin önbelleği (yerel pist uzayı).
pub struct RainOcclusion {
    gx: Vec<i32>,
    gz: Vec<i32>,
    heights: Vec<f32>,
    top: f64,
    rain_dir: [f64; 3],
    slope: [f64; 2],
    remaining: u32,
    epoch: u32,
}
const OCC_CELL: f64 = 2.0;
const OCC_GRID: i32 = 64;
const OCC_RAY: f64 = 40.0;
const OCC_COLUMNS: u32 = 32;

impl RainOcclusion {
    pub fn new() -> Self {
        Self {
            gx: vec![0; (OCC_GRID * OCC_GRID) as usize],
            gz: vec![0; (OCC_GRID * OCC_GRID) as usize],
            heights: vec![f32::NAN; (OCC_GRID * OCC_GRID) as usize],
            top: f64::NAN,
            rain_dir: [0.0; 3],
            slope: [0.0; 2],
            remaining: 0,
            epoch: u32::MAX,
        }
    }

    pub fn begin_frame(&mut self, wind: &RainWind, collision_epoch: u32, camera_height: f64) {
        let d = wind.incoming();
        let changed = (self.rain_dir[0] - d[0]).abs() > 1e-4 || (self.rain_dir[1] - d[1]).abs() > 1e-4 || (self.rain_dir[2] - d[2]).abs() > 1e-4;
        let delta = self.top - camera_height;
        if collision_epoch != self.epoch || changed || !(delta >= 27.0 && delta <= 35.0) {
            self.top = (camera_height / 4.0).floor() * 4.0 + 32.0;
            self.heights.iter_mut().for_each(|h| *h = f32::NAN);
            self.epoch = collision_epoch;
        }
        self.rain_dir = d;
        self.slope = [d[0] / d[1], d[2] / d[1]];
        self.remaining = OCC_COLUMNS;
    }

    /// Yerel pist uzayında (x, y, z) için engel yüksekliği; sınırsız = -inf, bilinmiyor = -inf.
    pub fn height_at(&mut self, x: f64, y: f64, z: f64, ray: &dyn Fn(Vec3, Vec3, f32) -> f32) -> f64 {
        let gx = ((x - y * self.slope[0]) / OCC_CELL).floor() as i32;
        let gz = ((z - y * self.slope[1]) / OCC_CELL).floor() as i32;
        let slot = ((gx & (OCC_GRID - 1)) * OCC_GRID + (gz & (OCC_GRID - 1))) as usize;
        if self.gx[slot] == gx && self.gz[slot] == gz && !self.heights[slot].is_nan() {
            return self.heights[slot] as f64;
        }
        if self.remaining == 0 {
            return f64::NEG_INFINITY;
        }
        self.remaining -= 1;
        let x0 = (gx as f64 + 0.5) * OCC_CELL;
        let z0 = (gz as f64 + 0.5) * OCC_CELL;
        let rd = self.rain_dir;
        let top = self.top;
        let down = ray(
            Vec3::new((x0 + top * self.slope[0]) as f32, top as f32, (z0 + top * self.slope[1]) as f32),
            Vec3::new(-rd[0] as f32, -rd[1] as f32, -rd[2] as f32),
            OCC_RAY as f32,
        ) as f64;
        let surface = if down.is_finite() { top - down * rd[1] } else { f64::NEG_INFINITY };
        let bottom = (top - OCC_RAY * rd[1]).max(surface + 0.02);
        let up = ray(
            Vec3::new((x0 + bottom * self.slope[0]) as f32, bottom as f32, (z0 + bottom * self.slope[1]) as f32),
            Vec3::new(rd[0] as f32, rd[1] as f32, rd[2] as f32),
            ((top - bottom) / rd[1]) as f32,
        ) as f64;
        let height = if up.is_finite() { bottom + up * rd[1] } else { surface };
        self.gx[slot] = gx;
        self.gz[slot] = gz;
        self.heights[slot] = height as f32;
        height
    }
}

pub struct Rain3d {
    gate: Vec<f64>,
    height: Vec<f64>,
    dir_x: Vec<f64>,
    dir_z: Vec<f64>,
    jitter_x: Vec<f64>,
    jitter_z: Vec<f64>,
    step: f64,
    time: f64,
    last_camera: [f64; 3],
    has_last_camera: bool,
    pub count: u32,
    pub stretching: f32,
    /// iPos (xyz + boyut), iDir (hız xyz + tutma) — sahne çerçevesinde
    pub pos: Vec<[f32; 4]>,
    pub dir: Vec<[f32; 4]>,
    pub occlusion: RainOcclusion,
}

pub struct Rain3dFrame<'a> {
    pub dt: f64,
    pub camera: Vec3,
    pub forward: Vec3,
    pub view_proj: Mat4,
    pub rain: f64,
    /// oyuncunun yerel pist konumu (origin)
    pub origin: [f64; 2],
    pub wind: RainWind,
    pub collision_epoch: u32,
    /// dünya → araç yerel matrisi (kabin tavan kalkanı); None = yok
    pub shelter: Option<Mat4>,
    pub ray: &'a dyn Fn(Vec3, Vec3, f32) -> f32,
}

impl Rain3d {
    pub fn new() -> Self {
        let step = BOX_WIDTH / GRID as f64;
        let mut s = Self {
            gate: vec![0.0; MAX],
            height: vec![0.0; MAX],
            dir_x: vec![0.0; MAX],
            dir_z: vec![0.0; MAX],
            jitter_x: vec![0.0; MAX],
            jitter_z: vec![0.0; MAX],
            step,
            time: 0.0,
            last_camera: [0.0; 3],
            has_last_camera: false,
            count: 0,
            stretching: 3.0,
            pos: vec![[0.0; 4]; MAX],
            dir: vec![[0.0; 4]; MAX],
            occlusion: RainOcclusion::new(),
        };
        for z in 0..GRID {
            for x in 0..GRID {
                let i = z * GRID + x;
                let r = rain_hash4((x as f64 + z as f64 / GRID as f64) * step);
                s.height[i] = r[0] + 0.1 * r[1];
                let (dx, dy, dz) = (r[2] - 0.5, -5.0f64, r[3] - 0.5);
                let inv = 1.0 / (dx * dx + dy * dy + dz * dz).sqrt();
                s.dir_x[i] = dx * inv;
                s.dir_z[i] = dz * inv;
                s.jitter_x[i] = (fract(r[0] * JITTER_A) - 0.5) * step;
                s.jitter_z[i] = (fract(r[0] * JITTER_B) - 0.5) * step;
                s.gate[i] = rain_gate(x as f64 * step, z as f64 * step, 0.0);
            }
        }
        s
    }

    fn in_frustum(planes: &[Vec4; 4], x: f64, y: f64, z: f64) -> bool {
        for p in planes {
            if p.x as f64 * x + p.y as f64 * y + p.z as f64 * z + p.w as f64 <= FRUSTUM_EPSILON {
                return false;
            }
        }
        true
    }

    /// rain3d.js update(): gate/frustum/occlusion sonrası `count` ve `pos`/`dir` dolar.
    pub fn update(&mut self, f: Rain3dFrame) {
        self.count = 0;
        let elapsed = if f.dt.is_finite() && f.dt > 0.0 { f.dt.min(0.1) } else { 0.0 };
        self.time += elapsed;
        let rain = unit(f.rain);
        let density = 0.25 + 0.75 * rain;
        self.stretching = (3.0 + 12.0 * rain) as f32;
        let cam = [f.camera.x as f64, f.camera.y as f64, f.camera.z as f64];
        let track = [cam[0] - f.origin[0], cam[1], cam[2] - f.origin[1]];
        let mut vel = [0.0f64; 3];
        if self.has_last_camera && elapsed > 0.0 {
            vel = [(track[0] - self.last_camera[0]) / elapsed, (track[1] - self.last_camera[1]) / elapsed, (track[2] - self.last_camera[2]) / elapsed];
            if (vel[0] * vel[0] + vel[1] * vel[1] + vel[2] * vel[2]).sqrt() > 100.0 {
                vel = [0.0; 3];
            }
        }
        self.last_camera = track;
        self.has_last_camera = true;
        if rain <= 0.001 {
            return;
        }
        self.occlusion.begin_frame(&f.wind, f.collision_epoch, cam[1]);

        let (half_w, half_d, half_h) = (BOX_WIDTH * 0.5, BOX_DEPTH * 0.5, BOX_HEIGHT * 0.5);
        let fwd = [f.forward.x as f64, f.forward.y as f64, f.forward.z as f64];
        let center = [cam[0] + fwd[0] * half_d, cam[1] + VERTICAL_OFFSET, cam[2] + fwd[2] * half_d];
        let (min_x, min_y, min_z) = (center[0] - half_w, center[1] - half_h, center[2] - half_d);

        // Three Frustum.setFromProjectionMatrix: yalnız 4 yan düzlem (sol, sağ, alt, üst), normalize
        let m = f.view_proj;
        let (r0, r1, r3) = (m.row(0), m.row(1), m.row(3));
        let mut planes = [r3 + r0, r3 - r0, r3 + r1, r3 - r1];
        for p in planes.iter_mut() {
            let l = (p.x * p.x + p.y * p.y + p.z * p.z).sqrt();
            *p /= l;
        }

        let fall_speed = -(f.wind.velocity[1]);
        let fall = self.time * fall_speed;
        let camera_scale = 1.0 / 30.0;
        let size = DROP_RADIUS;
        let can_clip_height = true;
        let sm = f.shelter.map(|m| m.to_cols_array());
        let (origin_x, origin_z) = (f.origin[0], f.origin[1]);
        let mut drawn = 0usize;

        for i in 0..MAX {
            if self.gate[i] > density {
                continue;
            }
            let wind_x = f.wind.velocity[0] + self.dir_x[i] * POSITION_DRIFT;
            let wind_z = f.wind.velocity[2] + self.dir_z[i] * POSITION_DRIFT;
            let x = wrap_box(origin_x + (i % GRID) as f64 * self.step + self.jitter_x[i] + wind_x * self.time, min_x, BOX_WIDTH);
            let z = wrap_box(origin_z + (i / GRID) as f64 * (BOX_DEPTH / GRID as f64) + self.jitter_z[i] + wind_z * self.time, min_z, BOX_DEPTH);
            let y = wrap_box(self.height[i] * BOX_HEIGHT - fall, min_y, BOX_HEIGHT);

            let d_box = ((x - center[0]).powi(2) + (y - center[1]).powi(2) + (z - center[2]).powi(2)).sqrt();
            let mut keep = unit(FADE_OFFSET - FADE_SLOPE * d_box * DISTANCE_FADE_MULT);
            let d_cam = ((x - cam[0]).powi(2) + (y - cam[1]).powi(2) + (z - cam[2]).powi(2)).sqrt();
            let near_k = unit(NEAR_SLOPE * (d_cam - NEAR_START));
            let rejected_near = near_k == 0.0;
            if !rejected_near {
                keep *= near_k;
            }
            if keep == 0.0 {
                continue;
            }
            if !Self::in_frustum(&planes, x, y, z) {
                continue;
            }
            if can_clip_height {
                let cover = self.occlusion.height_at(origin_x - x, y, origin_z - z, f.ray);
                if cover.is_finite() {
                    let threshold = if cam[1] < y { OCCLUSION_ABOVE } else { OCCLUSION_BELOW };
                    if y - cover < threshold {
                        continue;
                    }
                }
            }
            if let Some(s) = &sm {
                let lx = s[0] as f64 * x + s[4] as f64 * y + s[8] as f64 * z + s[12] as f64;
                let ly = s[1] as f64 * x + s[5] as f64 * y + s[9] as f64 * z + s[13] as f64;
                let lz = s[2] as f64 * x + s[6] as f64 * y + s[10] as f64 * z + s[14] as f64;
                if ly < 1.3 && ly > -0.2 {
                    let wx = wind_x - vel[0] * camera_scale;
                    let wy = -fall_speed - vel[1] * camera_scale;
                    let wz = wind_z - vel[2] * camera_scale;
                    let dx = s[0] as f64 * wx + s[4] as f64 * wy + s[8] as f64 * wz;
                    let dy = s[1] as f64 * wx + s[5] as f64 * wy + s[9] as f64 * wz;
                    let dz = s[2] as f64 * wx + s[6] as f64 * wy + s[10] as f64 * wz;
                    if dy < -1e-6 {
                        let t = (1.3 - ly) / dy;
                        let (rx, rz) = (lx + dx * t, lz + dz * t);
                        if rx.abs() < 0.78 && rz > -0.45 && rz < 1.25 {
                            continue;
                        }
                    }
                }
            }
            let fx = wind_x - vel[0] * camera_scale;
            let fy = -fall_speed - vel[1] * camera_scale;
            let fz = wind_z - vel[2] * camera_scale;
            let flen = (fx * fx + fy * fy + fz * fz).sqrt();
            if !(flen > 1e-6) || !x.is_finite() || !y.is_finite() || !z.is_finite() || !keep.is_finite() {
                continue;
            }
            if rejected_near {
                continue; // cam yüzeyi etkileri (glassImpact) pencere simülasyonuna ait
            }
            self.pos[drawn] = [x as f32, y as f32, z as f32, (size * (0.45 + self.height[i])) as f32];
            self.dir[drawn] = [fx as f32, fy as f32, fz as f32, keep as f32];
            drawn += 1;
        }
        self.count = drawn as u32;
    }
}
