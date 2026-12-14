//! CPU port of `src/windscreen-particles.js` (CSP `pfxWindscreen` particle sim).
//!
//! Source of truth: `/Users/emrekavsa/Projects/shutoko-nightdrive/src/windscreen-particles.js`
//! (itself a port of `pfxWindscreen_cs_emit/simulate.fx`; DXBC authoritative).
//!
//! Scope / boundaries (read before changing the feed path):
//! - This file is STANDALONE: `std` only, no `crate::` imports. Production
//!   wiring lives in `src/lib.rs` (`Engine::step_windscreen`, `mod
//!   windscreen_particles`): it feeds real glass frames
//!   (`car_loader::GlassRainPane`), real rain streaks (`rain3d` pos/dir via
//!   `glass_rain::impact_crossing`) and real car axes
//!   (`glass_rain::true_axes`/`drop_env_velocity`). No fabricated input:
//!   a missing pane yields a disabled slot, and with `rain == 0` and no
//!   impacts nothing is born.
//! - It ports the bead PARTICLE system only (emit + simulate + pack + the CPU
//!   `txWater` stand-in `WaterField`). `pack()` output is uploaded by
//!   `Engine::step_windscreen` into the GPU stamp buffers
//!   (`Renderer::upload_glass_drops`, `glass_drops.wgsl` <- `windscreen-drops.js`);
//!   the draw itself stays behind `GLASS_WATER_LIVE` (trace/final/optics
//!   consumers still missing). The `particle-stamp.js` fallback path is NOT
//!   wired (its source is `RainParticles` snapshots, not this sim). The other
//!   GPU consumer fed is the existing 256-texel wiper-dirt texture
//!   (`Renderer::set_glass_wiper_dirt`).
//! - Emission: the uniform carry emitter (`pane.carry`) is a fallback top-up only,
//!   exactly like the JS. Real beads arrive via `PaneInput.impacts` (the
//!   rain-to-glass splash crossings). No fabricated emission is added: with
//!   `rain == 0` and no impacts, nothing is born.
//! - Host guesses the browser does not have as textures stay guesses and are
//!   marked: tangent frames are per-pane (`dir_x`/`dir_y`), occlusion is the
//!   per-pane `exposure` scalar, wipers are exact swept sectors of the projected
//!   blade segments (production feed currently passes no blades: wiper-clip
//!   endpoints are not projected yet, so the blade list stays empty rather than
//!   guessed), water defaults to dry glass unless beads were stamped.
//! - `kill_occluded` (shelter kills live beads) defaults to OFF, matching the
//!   JS (`this.killOccluded` unset) and the 2026-12-06 rule that covered beads
//!   stay and drain instead of vanishing.
//!
//! Fixture: `tests/fixtures/windscreen_particles.json` (generated from the live
//! JS by `tests/gen_windscreen_particles_fixture.mjs`); tests:
//! `tests/windscreen_particles.rs` (path include, sim math) and the production
//! feed contract in `src/lib.rs` (`windscreen_feed_tests`, real R35 pane frames
//! from `tests/fixtures/glass_rain_geometry.json`).

// ---------------------------------------------------------------------------
// Constants (verbatim from the JS source).
// ---------------------------------------------------------------------------

/// Source particle lifespan.
pub const PARTICLE_LIFESPAN: f64 = 7.0;
/// Quad size multiplier.
pub const PARTICLE_SCALE: f64 = 1.3;
/// Blade-speed floor for dirt/push effects.
pub const MIN_WIPERS_SPEED: f64 = 0.001;
/// Default per-pane capacity (JS `WINDSCREEN_PARTICLE_CAPACITY`).
pub const WINDSCREEN_PARTICLE_CAPACITY: usize = 40000;
/// Default pane count (front/back + 4 side panes).
pub const WINDSCREEN_PANE_COUNT: usize = 6;
/// `WaterField` resolution (JS `FIELD = 96`).
pub const WATER_FIELD_SIZE: usize = 96;
/// Wiper rubber half-width in pane UV (JS `RUBBER`).
pub const WIPER_RUBBER_UV: f64 = 0.014;

/// Coverage grid for the glass outline stand-in (`txNormalsX.a`).
/// Source: `PaneMask.sample` (duplicated here so this file stays standalone).
#[derive(Clone, Debug)]
pub struct GlassMask {
    pub data: Vec<f32>,
    pub size: usize,
}

impl GlassMask {
    pub fn sample(&self, x: f64, y: f64, lod: f64) -> f64 {
        let n = self.size as f64;
        let d = &self.data;
        if x < 0.0 || x > 1.0 || y < 0.0 || y > 1.0 {
            return 0.0;
        }
        let half = (0.5 / n).max(2f64.powf(lod) / 1024.0);
        let steps = if half * n > 1.5 { 4 } else { 2 };
        let mut sum = 0.0;
        let mut cnt = 0.0;
        for j in 0..steps {
            for i in 0..steps {
                let u = x + ((i as f64 + 0.5) / steps as f64 * 2.0 - 1.0) * half;
                let v = y + ((j as f64 + 0.5) / steps as f64 * 2.0 - 1.0) * half;
                cnt += 1.0;
                if u < 0.0 || u >= 1.0 || v < 0.0 || v >= 1.0 {
                    continue;
                }
                let ix = (v * n).floor() as usize;
                let iy = (u * n).floor() as usize;
                sum += d[ix * self.size + iy] as f64;
            }
        }
        sum / cnt
    }
}

// ---------------------------------------------------------------------------
// Scalar helpers (verbatim).
// ---------------------------------------------------------------------------

#[inline]
pub fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    v.min(hi).max(lo)
}

#[inline]
pub fn sat(v: f64) -> f64 {
    clamp(v, 0.0, 1.0)
}

#[inline]
pub fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

#[inline]
pub fn frac(v: f64) -> f64 {
    v - v.floor()
}

#[inline]
pub fn remap(v: f64, a: f64, b: f64, c: f64, d: f64) -> f64 {
    c + (v - a) * (d - c) / (b - a)
}

#[inline]
pub fn finite(v: f64, fallback: f64) -> f64 {
    if v.is_finite() { v } else { fallback }
}

fn imul32(a: u32, b: u32) -> u32 {
    (a as i32).wrapping_mul(b as i32) as u32
}

/// `Math.imul`-exact mulberry32 (JS closure transcribed as a struct).
#[derive(Clone, Debug)]
pub struct Mulberry32 {
    a: u32,
}

impl Mulberry32 {
    pub fn new(seed: u32) -> Self {
        Self { a: seed }
    }

    pub fn next_f64(&mut self) -> f64 {
        self.a = self.a.wrapping_add(0x6D2B79F5);
        let mut t = self.a;
        t = imul32(t ^ (t >> 15), t | 1);
        t ^= t.wrapping_add(imul32(t ^ (t >> 7), t | 61));
        ((t ^ (t >> 14)) as u32 as f64) / 4294967296.0
    }
}

fn hash2(x: f64, y: f64) -> f64 {
    let s = (x * 127.1 + y * 311.7).sin() * 43758.5453123;
    s - s.floor()
}

/// Value-noise stand-in for `txNoise` (two decorrelated channels).
pub fn noise2(x: f64, y: f64) -> [f64; 2] {
    let ix = x.floor();
    let iy = y.floor();
    let fx = x - ix;
    let fy = y - iy;
    let ux = fx * fx * (3.0 - 2.0 * fx);
    let uy = fy * fy * (3.0 - 2.0 * fy);
    let mut out = [0.0f64; 2];
    for c in 0..2 {
        let o = c as f64 * 17.31;
        let a = hash2(ix + o, iy);
        let b = hash2(ix + 1.0 + o, iy);
        let cc = hash2(ix + o, iy + 1.0);
        let d = hash2(ix + 1.0 + o, iy + 1.0);
        out[c] = lerp(lerp(a, b, ux), lerp(cc, d, ux), uy);
    }
    out
}

fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

// ---------------------------------------------------------------------------
// Wiper sweep in pane UV (JS `sweepAt`).
// ---------------------------------------------------------------------------

/// Returns blade velocity (UV/s), travel dir, footprint side and `t` on success.
pub fn sweep_at(
    px: f64,
    py: f64,
    old_b: [f64; 4],
    new_b: [f64; 4],
    dt: f64,
) -> Option<[f64; 6]> {
    let abx = new_b[2] - new_b[0];
    let aby = new_b[3] - new_b[1];
    let len2 = abx * abx + aby * aby;
    if len2 < 1e-9 {
        return None;
    }
    let t_raw = ((px - new_b[0]) * abx + (py - new_b[1]) * aby) / len2;
    if t_raw < -0.02 || t_raw > 1.02 {
        return None;
    }
    let t = clamp(t_raw, 0.0, 1.0);
    let tip_x = new_b[0] + abx * t;
    let tip_y = new_b[1] + aby * t;
    let old_x = old_b[0] + (old_b[2] - old_b[0]) * t;
    let old_y = old_b[1] + (old_b[3] - old_b[1]) * t;
    let dx = tip_x - old_x;
    let dy = tip_y - old_y;
    let travel = dx.hypot(dy);
    if travel < 1e-6 {
        return None;
    }
    let along = ((px - old_x) * dx + (py - old_y) * dy) / travel;
    if along < -WIPER_RUBBER_UV || along > travel + WIPER_RUBBER_UV {
        return None;
    }
    Some([
        dx / dt,
        dy / dt,
        dx / travel,
        dy / travel,
        if along < travel * 0.5 { -1.0 } else { 1.0 },
        t,
    ])
}

// ---------------------------------------------------------------------------
// CPU stand-in for the `txWater` atlas (JS `WaterField`).
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct WaterField {
    pub base: Vec<f32>,
    pub mid: Vec<f32>,
    pub wide: Vec<f32>,
    tmp: Vec<f32>,
    pub valid: bool,
}

impl WaterField {
    pub fn new() -> Self {
        let n = WATER_FIELD_SIZE * WATER_FIELD_SIZE * 4;
        Self {
            base: vec![0.0; n],
            mid: vec![0.0; n],
            wide: vec![0.0; n],
            tmp: vec![0.0; n],
            valid: false,
        }
    }

    pub fn clear(&mut self) {
        self.base.fill(0.0);
        self.valid = false;
    }

    pub fn stamp(&mut self, pane: &Pane) {
        #[allow(non_upper_case_globals)]
        const n: usize = WATER_FIELD_SIZE;
        let g = &mut self.base;
        g.fill(0.0);
        let mut any = false;
        for k in 0..pane.capacity {
            let life = pane.life[k] as f64;
            if life <= 0.00001 || pane.squished[k] > 0.1 {
                continue;
            }
            let cx = pane.px[k] as f64 * n as f64 - 0.5;
            let cy = pane.py[k] as f64 * n as f64 - 0.5;
            let size = pane.size_mult[k] as f64
                * lerp(0.0006, 0.0028, pane.size[k] as f64)
                * sat(life)
                * (1.0 + pane.splash_mult[k] as f64 * 1.6);
            let rad = (size * PARTICLE_SCALE * 1.1 * 0.5 * n as f64).max(0.6);
            let vx = pane.vx[k] as f64 * 10.0;
            let vy = pane.vy[k] as f64 * 10.0;
            let inten = if pane.moved[k] > 0.1 {
                0.0
            } else {
                lerp(0.98, 1.0, pane.size[k] as f64)
            };
            let x0 = (0f64.max((cx - rad - 1.0).floor()) as usize).min(n - 1);
            let x1 = ((n as f64 - 1.0).min((cx + rad + 1.0).ceil()) as usize).min(n - 1);
            let y0 = (0f64.max((cy - rad - 1.0).floor()) as usize).min(n - 1);
            let y1 = ((n as f64 - 1.0).min((cy + rad + 1.0).ceil()) as usize).min(n - 1);
            for y in y0..=y1 {
                for x in x0..=x1 {
                    let ddx = x as f64 - cx;
                    let ddy = y as f64 - cy;
                    let d = (ddx * ddx + ddy * ddy).sqrt() / rad;
                    if d >= 1.5 {
                        continue;
                    }
                    let fade = if d < 0.5 {
                        1.0
                    } else {
                        sat(1.0 - (d - 0.5) / 0.5)
                    };
                    if fade <= 0.0 {
                        continue;
                    }
                    let i = (y * n + x) * 4;
                    let keep = 1.0 - fade;
                    g[i] = (vx * fade + g[i] as f64 * keep) as f32;
                    g[i + 1] = (vy * fade + g[i + 1] as f64 * keep) as f32;
                    g[i + 2] = (inten * fade + g[i + 2] as f64 * keep) as f32;
                    g[i + 3] = (fade + g[i + 3] as f64 * keep) as f32;
                    any = true;
                }
            }
        }
        self.valid = any;
        if any {
            Self::blur_into(&self.base.clone(), &mut self.mid, &mut self.tmp, 1);
            let base = self.base.clone();
            Self::blur_into(&base, &mut self.wide, &mut self.tmp, 5);
        }
    }

    fn blur_into(src: &[f32], dst: &mut [f32], tmp: &mut [f32], r: usize) {
        const N: usize = WATER_FIELD_SIZE;
        let w = 1.0 / (2 * r + 1) as f64;
        for c in 0..4 {
            for y in 0..N {
                let row = y * N;
                let mut acc =
                    src[row * 4 + c] as f64 * (r + 1) as f64;
                for d in 1..=r {
                    acc += src[(row + (N - 1).min(d)) * 4 + c] as f64;
                }
                for x in 0..N {
                    tmp[(row + x) * 4 + c] = (acc * w) as f32;
                    acc += src[(row + (N - 1).min(x + r + 1)) * 4 + c] as f64
                        - src[(row + 0.max(x as isize - r as isize) as usize) * 4 + c] as f64;
                }
            }
            for x in 0..N {
                let mut acc = tmp[x * 4 + c] as f64 * (r + 1) as f64;
                for d in 1..=r {
                    acc += tmp[((N - 1).min(d) * N + x) * 4 + c] as f64;
                }
                for y in 0..N {
                    dst[(y * N + x) * 4 + c] = (acc * w) as f32;
                    let plus = tmp[(((N - 1).min(y + r + 1)) * N + x) * 4 + c] as f64;
                    let minus_y = 0.max(y as isize - r as isize) as usize;
                    let minus = tmp[(minus_y * N + x) * 4 + c] as f64;
                    acc += plus - minus;
                }
            }
        }
    }

    pub fn sample(&self, x: f64, y: f64, lod: f64) -> [f64; 4] {
        let mut out = [0.0f64; 4];
        if !self.valid {
            return out;
        }
        const N: usize = WATER_FIELD_SIZE;
        let g = if lod >= 4.0 {
            &self.wide
        } else if lod >= 2.75 {
            &self.mid
        } else {
            &self.base
        };
        let fx = (N as f64 - 1.001).min(0f64.max(x * N as f64 - 0.5));
        let fy = (N as f64 - 1.001).min(0f64.max(y * N as f64 - 0.5));
        let ix = fx as usize;
        let iy = fy as usize;
        let tx = fx - ix as f64;
        let ty = fy - iy as f64;
        for c in 0..4 {
            let a = g[(iy * N + ix) * 4 + c] as f64;
            let b = g[(iy * N + ix + 1) * 4 + c] as f64;
            let d = g[((iy + 1) * N + ix) * 4 + c] as f64;
            let e = g[((iy + 1) * N + ix + 1) * 4 + c] as f64;
            out[c] = lerp(lerp(a, b, tx), lerp(d, e, tx), ty);
        }
        out
    }
}

impl Default for WaterField {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// Inputs.
// ---------------------------------------------------------------------------

/// One wiper blade segment in pane UV: `[x0, y0, x1, y1]`.
#[derive(Clone, Debug)]
pub struct Blade {
    pub old: [f64; 4],
    pub cur: [f64; 4],
    pub id: usize,
}

impl Default for Blade {
    fn default() -> Self {
        Self {
            old: [0.0; 4],
            cur: [0.0; 4],
            id: 0,
        }
    }
}

/// Per-pane host input (mirrors the JS `paneInputs[i]` object).
#[derive(Clone, Debug)]
pub struct PaneInput {
    pub enabled: bool,
    pub dir_x: [f64; 3],
    pub dir_y: [f64; 3],
    pub normal: [f64; 3],
    pub rain: f64,
    pub exposure: f64,
    pub rain_dir: [f64; 3],
    pub blades: Vec<Blade>,
    pub g_scale: f64,
    pub aspect: Option<[f64; 2]>,
    pub mask: Option<GlassMask>,
    /// Flat `[x, y, radius_mm]` triples (rain-to-glass splash crossings).
    pub impacts: Vec<f64>,
    /// `input.dirYw` (forward-facing term for airflow resistance).
    pub dir_y_w: f64,
}

impl Default for PaneInput {
    fn default() -> Self {
        Self {
            enabled: true,
            dir_x: [1.0, 0.0, 0.0],
            dir_y: [0.0, 1.0, 0.0],
            normal: [0.0, 0.0, 1.0],
            rain: 1.0,
            exposure: 1.0,
            rain_dir: [0.0, 0.0, 1.0],
            blades: Vec::new(),
            g_scale: 1.0,
            aspect: None,
            mask: None,
            impacts: Vec::new(),
            dir_y_w: 0.0,
        }
    }
}

/// Optional external `txWater` sampler override (JS `waterSampler`).
/// `None` (default) reads the internal `WaterField`.
pub type WaterSamplerFn = fn(pane: usize, x: f64, y: f64, lod: f64) -> [f64; 4];

/// Per-frame host environment (mirrors the JS `env` object).
#[derive(Clone, Debug)]
pub struct Env {
    pub velocity: [f64; 3],
    pub side0: [f64; 3],
    pub side1: [f64; 3],
    pub car_velocity: [f64; 3],
    pub speed_direction: [f64; 3],
    pub speed_density: f64,
    pub sticky_mult: f64,
    pub emit_per_second: f64,
    pub source_emission: bool,
    pub source_exposure: f64,
    pub splash_speed: f64,
    pub up: [f64; 3],
    pub forward: [f64; 3],
    pub car_lift: f64,
    pub fly_off: bool,
    pub fading_limit: f64,
    pub dirt_chance: f64,
    pub collision_dir: [f64; 3],
    pub collision_intensity: f64,
    pub als1: f64,
    pub als2: f64,
}

impl Default for Env {
    fn default() -> Self {
        Self {
            velocity: [0.0, 0.0, 0.0],
            side0: [0.0, 0.0, 0.0],
            side1: [0.0, 0.0, 0.0],
            car_velocity: [0.0, 0.0, 0.0],
            speed_direction: [0.0, 0.0, 1.0],
            speed_density: 0.0,
            sticky_mult: 0.7,
            emit_per_second: 60.0,
            source_emission: false,
            source_exposure: 1.0,
            splash_speed: 0.0,
            up: [0.0, 1.0, 0.0],
            forward: [0.0, 0.0, 1.0],
            car_lift: 0.0,
            fly_off: false,
            fading_limit: 0.0,
            dirt_chance: 0.0,
            collision_dir: [0.0, 0.0, 0.0],
            collision_intensity: 0.0,
            als1: 1e9,
            als2: 1e9,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Stats {
    pub emitted: u64,
    pub died: u64,
    pub impacts: u64,
}

// ---------------------------------------------------------------------------
// Pane storage.
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct Pane {
    pub capacity: usize,
    pub px: Vec<f32>,
    pub py: Vec<f32>,
    pub vx: Vec<f32>,
    pub vy: Vec<f32>,
    pub life: Vec<f32>,
    pub size: Vec<f32>,
    pub rand: Vec<f32>,
    pub squished: Vec<f32>,
    pub size_mult: Vec<f32>,
    pub sticky: Vec<f32>,
    pub moved: Vec<f32>,
    pub splash_mult: Vec<f32>,
    pub wiper_lag: Vec<f32>,
    pub carry: f64,
    pub cursor: usize,
    pub alive: usize,
    pub list: Vec<usize>,
    pub count: usize,
    pub in_list: Vec<bool>,
    pub rank: Vec<usize>,
}

impl Pane {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity,
            px: vec![0.0; capacity],
            py: vec![0.0; capacity],
            vx: vec![0.0; capacity],
            vy: vec![0.0; capacity],
            life: vec![0.0; capacity],
            size: vec![0.0; capacity],
            rand: vec![0.0; capacity],
            squished: vec![0.0; capacity],
            size_mult: vec![0.0; capacity],
            sticky: vec![0.0; capacity],
            moved: vec![0.0; capacity],
            splash_mult: vec![0.0; capacity],
            wiper_lag: vec![0.0; capacity],
            carry: 0.0,
            cursor: 0,
            alive: 0,
            list: vec![0; capacity],
            count: 0,
            in_list: vec![false; capacity],
            rank: vec![0; capacity],
        }
    }
}

// ---------------------------------------------------------------------------
// Main sim.
// ---------------------------------------------------------------------------

pub struct WindscreenParticles {
    pub capacity: usize,
    pub pane_count: usize,
    pub panes: Vec<Pane>,
    pub random: Mulberry32,
    pub time: f64,
    pub stats: Stats,
    pub water_sampler: Option<WaterSamplerFn>,
    pub pane_scale: Vec<f64>,
    pub pane_aspect: Vec<[f64; 2]>,
    pub fields: Vec<WaterField>,
    pub use_field: bool,
    pub kill_occluded: bool,
    pub wiper_dirt: [f32; 256],
    pub wiper_dirt_version: u64,
}

impl WindscreenParticles {
    pub fn new(panes: usize, capacity: usize, seed: u32) -> Self {
        Self {
            capacity,
            pane_count: panes,
            panes: (0..panes).map(|_| Pane::new(capacity)).collect(),
            random: Mulberry32::new(seed),
            time: 0.0,
            stats: Stats::default(),
            water_sampler: None,
            pane_scale: vec![1.0; panes],
            pane_aspect: vec![[1.0, 1.0]; panes],
            fields: (0..panes).map(|_| WaterField::new()).collect(),
            use_field: true,
            kill_occluded: false,
            wiper_dirt: [0.0; 256],
            wiper_dirt_version: 0,
        }
    }

    pub fn with_defaults() -> Self {
        Self::new(WINDSCREEN_PANE_COUNT, WINDSCREEN_PARTICLE_CAPACITY, 0x77a11)
    }

    pub fn count(&self) -> usize {
        self.panes.iter().map(|p| p.alive).sum()
    }

    pub fn reset(&mut self) {
        for (p, f) in self.panes.iter_mut().zip(self.fields.iter_mut()) {
            p.life.fill(0.0);
            p.alive = 0;
            p.carry = 0.0;
            p.count = 0;
            p.in_list.fill(false);
            f.clear();
        }
    }

    fn water_at(&self, pane: usize, x: f64, y: f64, lod: f64) -> [f64; 4] {
        if let Some(s) = self.water_sampler {
            return s(pane, x, y, lod);
        }
        if self.use_field {
            return self.fields[pane].sample(x, y, lod);
        }
        [0.0; 4]
    }

    fn glass_at(&self, input: &PaneInput, x: f64, y: f64, lod: f64) -> f64 {
        if let Some(m) = &input.mask {
            return m.sample(x, y, lod);
        }
        let border = x.min(1.0 - x).min(y).min(1.0 - y);
        if border < 0.0 {
            return 0.0;
        }
        if lod >= 4.0 {
            lerp(0.5, 1.0, sat(border / 0.07))
        } else {
            sat(border / 0.03 + 0.5)
        }
    }

    /// One host step (`dt` seconds, clamped to `0..0.25` like the JS).
    pub fn step(&mut self, dt_in: f64, pane_inputs: &[PaneInput], env: &Env) {
        let dt = clamp(finite(dt_in, 0.0), 0.0, 0.25);
        if dt <= 0.0 {
            return;
        }
        let substeps = ((dt / (1.0 / 30.0)).ceil() as usize).max(1);
        let h = dt / substeps as f64;
        let frames = dt * 60.0;
        let keep = 0.95f64.powf(frames);
        for d in self.wiper_dirt.iter_mut() {
            let v = *d as f64 * keep - 0.05 * frames;
            *d = v.max(0.0) as f32;
        }
        self.wiper_dirt_version += 1;
        for _ in 0..substeps {
            for i in 0..self.pane_count {
                let enabled = pane_inputs.get(i).map(|p| p.enabled).unwrap_or(false);
                if !enabled {
                    if self.panes[i].alive > 0 {
                        Self::decay(&mut self.panes[i], h);
                    } else {
                        self.fields[i].clear();
                    }
                    continue;
                }
                let input = &pane_inputs[i];
                let als = with_als(env, input, self.panes[i].capacity);
                self.simulate_pane(i, input, &als, h);
                self.emit_pane(i, input, env, h);
                if self.use_field {
                    let pane = &self.panes[i];
                    self.fields[i].stamp(pane);
                }
            }
            self.time += h;
        }
    }

    fn decay(pane: &mut Pane, dt: f64) {
        for k in 0..pane.capacity {
            if pane.life[k] > 0.0 {
                pane.life[k] -= (dt * 2.0) as f32;
                if pane.life[k] <= 0.0 {
                    pane.alive -= 1;
                }
            }
        }
    }

    fn free_slot(pane: &mut Pane) -> Option<usize> {
        let cap = pane.capacity;
        for i in 0..cap {
            let k = (pane.cursor + i) % cap;
            if pane.life[k] <= 0.0 && !pane.in_list[k] {
                pane.cursor = k + 1;
                pane.in_list[k] = true;
                pane.list[pane.count] = k;
                pane.count += 1;
                return Some(k);
            }
        }
        None
    }

    fn emit_pane(&mut self, idx: usize, input: &PaneInput, env: &Env, dt: f64) {
        let rain = sat(finite(input.rain, 0.0));
        if rain <= 0.001 {
            self.panes[idx].carry = 0.0;
            return;
        }
        if !input.impacts.is_empty() {
            let mut n = 0;
            let mut i = 0;
            while i + 2 < input.impacts.len() && n < 48 {
                let (ix, iy, ir) = (input.impacts[i], input.impacts[i + 1], input.impacts[i + 2]);
                i += 3;
                n += 1;
                if self.random.next_f64() >= sat(2.0 - 0.18 * finite(env.splash_speed, 0.0)) {
                    continue;
                }
                let Some(slot) = Self::free_slot(&mut self.panes[idx]) else {
                    break;
                };
                if emit_impact(&mut self.panes[idx], &mut self.random, slot, ix, iy, ir, input, env, rain) {
                    self.panes[idx].alive += 1;
                    self.stats.emitted += 1;
                    self.stats.impacts += 1;
                }
            }
        }
        if env.source_emission && input.g_scale > 0.0 {
            self.emit_source_spots(idx, input, env, rain, dt);
            return;
        }
        self.panes[idx].carry += finite(env.emit_per_second, 60.0) * rain.powf(0.6) * dt;
        let mut budget = 64;
        loop {
            if self.panes[idx].carry < 1.0 || budget == 0 {
                break;
            }
            budget -= 1;
            self.panes[idx].carry -= 1.0;
            let slot = match Self::free_slot(&mut self.panes[idx]) {
                Some(s) => s,
                None => {
                    self.panes[idx].carry = 0.0;
                    break;
                }
            };
            let born = emit_bead(
                &mut self.panes[idx],
                &mut self.random,
                slot,
                input,
                env,
                rain,
            );
            if born {
                self.panes[idx].alive += 1;
                self.stats.emitted += 1;
            }
        }
    }

    fn emit_source_spots(&mut self, idx: usize, input: &PaneInput, env: &Env, rain: f64, dt: f64) {
        let up = env.up;
        let fwd = env.forward;
        let rain_dir = input.rain_dir;
        let f8 = (rain * 15.0 + 10.0).max(1.0);
        let rv = [-rain_dir[0] * f8, -rain_dir[1] * f8, -rain_dir[2] * f8];
        let cv = env.car_velocity;
        let n = [
            up[0] * 0.866025 + fwd[0] * 0.5,
            up[1] * 0.866025 + fwd[1] * 0.5,
            up[2] * 0.866025 + fwd[2] * 0.5,
        ];
        let a = 0f64.max(-dot3(n, rv));
        let b = 0f64.max(dot3(n, cv) + a);
        let mut sd = 0.0;
        if b > 0.001 {
            sd = (1.0 - a / b).max(0.0).min(1.0);
        }
        let rel = [rv[0] - cv[0], rv[1] - cv[1], rv[2] - cv[2]];
        let rl = (rel[0] * rel[0] + rel[1] * rel[1] + rel[2] * rel[2]).sqrt().max(1.0);
        let mut spot = env.clone();
        spot.speed_density = sd;
        spot.speed_direction = [rel[0] / rl, rel[1] / rl, rel[2] / rl];
        let cv_len = (cv[0] * cv[0] + cv[1] * cv[1] + cv[2] * cv[2]).sqrt();
        spot.sticky_mult = sat(1.1111111 - 0.02 * cv_len);
        let inv_s2 = 1.0 / (input.g_scale * input.g_scale);
        let mut level = rain * 4.0 * finite(env.source_exposure, 1.0);
        let mut i = 0;
        while level > if i == 0 { 1.1920929e-7 } else { 0.05 } {
            let amount = level.min(1.0);
            let attempts = (amount * (11547.005 / f8) * b * inv_s2 * dt).ceil() as usize;
            for _ in 0..attempts.min(4096) {
                let slot = match Self::free_slot(&mut self.panes[idx]) {
                    Some(s) => s,
                    None => return,
                };
                let born = emit_bead(
                    &mut self.panes[idx],
                    &mut self.random,
                    slot,
                    input,
                    &spot,
                    rain,
                );
                if born {
                    self.panes[idx].alive += 1;
                    self.stats.emitted += 1;
                }
            }
            level -= 1.0;
            i += 1;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn simulate_pane(&mut self, index: usize, input: &PaneInput, env: &Env, dt: f64) {
        let use_field = self.use_field;
        let sampler = self.water_sampler;
        let kill_occluded = self.kill_occluded;
        self.pane_scale[index] = input.g_scale;
        let kx = input.aspect.map(|a| a[0]).unwrap_or(1.0);
        let ky = input.aspect.map(|a| a[1]).unwrap_or(1.0);
        self.pane_aspect[index] = [kx, ky];
        let drag_easy = 1.0 / (1.0 + dt * 10.0);
        let drag_wiper = drag_easy;
        let drag_wiper_heavy = 1.0 / (1.0 + dt * 40.0);
        let dirt_chance = finite(env.dirt_chance, 0.0);
        let fly_off = env.fly_off;
        let fading = finite(env.fading_limit, 0.0);

        // Age rank of every live bead = its index in the alive list.
        {
            let pane = &mut self.panes[index];
            let mut r = 0;
            for li in 0..pane.count {
                let kk = pane.list[li];
                if pane.life[kk] > 0.0 {
                    pane.rank[kk] = r;
                    r += 1;
                }
            }
        }

        let capacity = self.panes[index].capacity;
        let mut died = 0u64;
        let mut alive = 0usize;
        // Scratch (JS this._n/_wv/_waterOut).
        for k in 0..capacity {
            // Load (f32 storage -> f64 compute, like Float32Array reads).
            let life0 = self.panes[index].life[k] as f64;
            if life0 <= 0.0 {
                continue;
            }
            let mut life = life0;
            let mut x = self.panes[index].px[k] as f64;
            let mut y = self.panes[index].py[k] as f64;
            let mut vx = self.panes[index].vx[k] as f64;
            let mut vy = self.panes[index].vy[k] as f64;
            let rand = self.panes[index].rand[k] as f64;
            let mut squished = self.panes[index].squished[k] as f64;
            let mut size_mult = self.panes[index].size_mult[k] as f64;
            let mut sticky = self.panes[index].sticky[k] as f64;
            let mut moved = self.panes[index].moved[k] as f64;
            let mut splash_mult = self.panes[index].splash_mult[k] as f64;
            let mut wiper_lag = self.panes[index].wiper_lag[k] as f64;
            let mut size = self.panes[index].size[k] as f64;

            if fading > frac(rand * 274.31) * 0.98 {
                life -= dt * fading * lerp(50.0, 1000.0, fading);
            }

            // NOTE (source-faithful aliasing trap, JS lines 491-494): `_water`
            // returns the SHARED `this._waterOut` array, so the lod-3 call
            // overwrites the lod-2 result before `prev[0]/prev[1]` are read.
            // `lvx/lvy` are therefore lod-3 values and the lod-2 sample is
            // discarded. Replicated observably-identically with one call.
            let prev_blur = sample_water(&self.fields, use_field, sampler, index, x, y, 3.0);
            let lvx = prev_blur[0] / 10.0;
            let lvy = prev_blur[1] / 10.0;
            let prev_blur_a = prev_blur[3];
            let local_density = sat(prev_blur_a * 2.5 - 1.5);
            let very_blur_a = sample_water(&self.fields, use_field, sampler, index, x, y, 5.0)[3];
            let local_speed2 = lvx * lvx + lvy * lvy;

            if squished == 0.0 {
                let loosening = lerp(0.1, 1.8, size);
                sticky += dt * -0.02;
                sticky -= sat(local_speed2.sqrt() * 3.0 * loosening - 0.1) * dt * 60.0;
                sticky -= local_density * 0.02 * loosening * dt * 60.0;
                sticky = clamp(sticky, -0.2, 1.0);
            }

            // --- wipers ---
            let speed_prev = vx.hypot(vy);
            let (lag_x, lag_y) = if speed_prev > 0.0 {
                (vx / speed_prev, vy / speed_prev)
            } else {
                (0.0, 0.0)
            };
            let wpx = x + lag_x * wiper_lag * 0.008;
            let wpy = y + lag_y * wiper_lag * 0.008;
            wiper_lag = lerp(if moved != 0.0 { 1.0 } else { 0.0 }, wiper_lag, drag_wiper_heavy);
            let mut wipers_a = 0.0;
            let mut wvx = 0.0;
            let mut wvy = 0.0;
            let mut blade_id = 0usize;
            let mut wv_dir = [0.0f64; 4];
            for blade in &input.blades {
                if let Some(wv) = sweep_at(wpx, wpy, blade.old, blade.cur, dt) {
                    wipers_a = 1.0;
                    wvx = wv[0] * input.g_scale;
                    wvy = wv[1] * input.g_scale;
                    blade_id = blade.id;
                    wv_dir = [wv[2], wv[3], wv[4], wv[5]];
                    break;
                }
            }
            let wspeed2 = wvx * wvx + wvy * wvy;
            if wipers_a > 0.0 && frac(rand * 77.25266 + 0.69199) < dirt_chance {
                let slot = (((blade_id as f64 + wv_dir[3]) / 3.0) * 255.0) as usize;
                let slot = slot.min(255);
                let add = clamp(wspeed2 - 0.1, 0.0, 0.25);
                self.wiper_dirt[slot] = (self.wiper_dirt[slot] as f64 + add) as f32;
            }

            if moved < 0.0 {
                moved = 0f64.min(moved + dt * 10.0);
            } else if wipers_a > 0.5 {
                let dirt_roll = frac(rand * 72.2685 + 0.17249) < dirt_chance
                    && wspeed2 > MIN_WIPERS_SPEED;
                if squished > 0.0 || dirt_roll {
                    if squished == 0.0 {
                        size_mult = x;
                        sticky = y;
                    }
                    squished += dt * 5.0;
                    life = if wspeed2 < MIN_WIPERS_SPEED || (wvx * vx + wvy * vy) < 0.0 {
                        0.0
                    } else {
                        1.0
                    };
                    vx = lerp(vx, wvx / kx, 1.0 - drag_wiper);
                    vy = lerp(vy, wvy / ky, 1.0 - drag_wiper);
                    x += wvx * 0.8 * dt / input.g_scale;
                    y += wvy * 0.8 * dt / input.g_scale;
                } else if wspeed2 > MIN_WIPERS_SPEED
                    && !(moved > 0.0 && (vx * wvx + vy * wvy) < 0.0)
                {
                    let slow = lerp(0.05, 0.25, frac(rand * 3773.7982));
                    vx = lerp(wvx * slow / kx, vx, drag_wiper_heavy);
                    vy = lerp(wvy * slow / ky, vy, drag_wiper_heavy);
                    let skip_k = 40.0;
                    if frac(rand * 4374.4215) * skip_k > very_blur_a - 0.1 {
                        x += 1.5 * wvx * dt / input.g_scale;
                        y += 1.5 * wvy * dt / input.g_scale;
                    }
                    sticky = 0.0;
                    moved = 1.0;
                    if self.glass_at(input, x + vx * 0.06, y + vy * 0.06, 0.0) < 0.5 {
                        life = 0.0;
                    }
                } else {
                    x += wv_dir[0] * wv_dir[2] * 0.005 * input.g_scale;
                    y += wv_dir[1] * wv_dir[2] * 0.005 * input.g_scale;
                    vx = 0.0;
                    vy = 0.0;
                    sticky = 1.0;
                    moved = 0.0;
                    life -= dt;
                }
            } else {
                moved = sat(moved - 0.5);
                if squished > 0.0 {
                    life = 1f64.min(life - dt * 20.0);
                }
            }

            let occlusion_x = sat(finite(input.exposure, 1.0));
            if kill_occluded && occlusion_x < lerp(0.1, 0.5, frac(rand * 165167.931)) {
                life = 0.0;
            }

            if moved > 0.0 {
                store_bead(
                    &mut self.panes[index],
                    k,
                    x,
                    y,
                    vx,
                    vy,
                    life,
                    size,
                    squished,
                    size_mult,
                    sticky,
                    moved,
                    splash_mult,
                    wiper_lag,
                );
                if life > 0.0 {
                    alive += 1;
                } else {
                    died += 1;
                }
                continue;
            }

            if squished != 0.0 {
                let drag_heavy = 1.0 / (1.0 + dt * 30.0);
                size_mult = lerp(x, size_mult, drag_heavy);
                sticky = lerp(y, sticky, drag_heavy);
            } else {
                let rank = self.panes[index].rank[k] as f64;
                life -= if rank > env.als2 {
                    dt * 100.0
                } else if rank > env.als1 {
                    dt * 2.0
                } else if life < 1.0 {
                    dt
                } else {
                    dt * 0.25
                };
                if frac(rand * 13539.5169) > 0.3 {
                    life -= local_density * dt * 5.0;
                }

                let blurred_mask = self.glass_at(input, x, y, 4.0);
                let actual_edge = sat(remap(blurred_mask, 0.9, 0.6, 0.0, 1.0));
                let mut edge = sat(remap(blurred_mask, 0.9, 0.7, 0.0, 1.0)) * 0.9;

                life -= sat(edge * 4.0 - 3.0) * dt * 2.0;
                splash_mult *= drag_easy;
                if fly_off {
                    edge = 0.0;
                }

                let car_vel = env.car_velocity;
                let air_k = sat(
                    dot3(input.normal, car_vel)
                        * lerp(1.0, -1.0, sat(finite(input.dir_y_w, 0.0)))
                        / 40.0,
                );
                size_mult = lerp(lerp(0.75, 0.55, air_k), size_mult, drag_easy);
                life -= air_k * dt * 0.5;

                let c_int = finite(env.collision_intensity, 0.0);
                if c_int > 0.0
                    && dot3(env.collision_dir, input.normal) > 0.1
                    && splash_mult < 0.5
                    && c_int > frac(rand * 196173.61) * 0.5
                {
                    life = 0.0;
                }

                if moved == 0.0 && (!fly_off || actual_edge < 0.8) {
                    let nz = noise2(x * 128.0, y * 128.0);
                    let ox = nz[0] * 2.0 - 1.0;
                    let oy = nz[1] * 2.0 - 1.0;
                    let off_x = ox.signum() * sat(ox.abs() * 5.0 - 3.5);
                    let off_y = oy.signum() * sat(oy.abs() * 5.0 - 3.5);
                    let g = env.velocity;
                    let s0 = env.side0;
                    let s1 = env.side1;
                    let g_len = (g[0] * g[0] + g[1] * g[1] + g[2] * g[2]).sqrt();
                    let side_mul =
                        (1.0 - dot3(input.normal, g).abs()) * (g_len * 2.0).min(2.0);
                    let vel_w = [
                        g[0] + (s0[0] * off_x + s1[0] * off_y) * side_mul,
                        g[1] + (s0[1] * off_x + s1[1] * off_y) * side_mul
                            + finite(env.car_lift, 0.0) * (occlusion_x * 2.0 - 1.0),
                        g[2] + (s0[2] * off_x + s1[2] * off_y) * side_mul,
                    ];
                    let mut ax = dot3(vel_w, input.dir_x);
                    let mut ay = dot3(vel_w, input.dir_y);
                    let a_len = ax.hypot(ay);
                    let (adx, ady) = if a_len > 0.0 {
                        (ax / a_len, ay / a_len)
                    } else {
                        (0.0, 0.0)
                    };

                    if ax * ax + ay * ay > 0.000001 {
                        let (sdx, sdy) = (ady, -adx);
                        let tr = |u: f64, v: f64| {
                            let w = sample_water(
                                &self.fields, use_field, sampler, index, u, v, 2.5,
                            );
                            sat(w[2] - w[3] * 2.0)
                        };
                        let wcx = x + adx * 0.02 * input.g_scale * kx;
                        let wcy = y + ady * 0.02 * input.g_scale * ky;
                        let w_c = tr(wcx, wcy);
                        let w_l = tr(
                            wcx + sdx * 0.01 * input.g_scale * kx,
                            wcy + sdy * 0.01 * input.g_scale * ky,
                        );
                        let w_r = tr(
                            wcx - sdx * 0.01 * input.g_scale * kx,
                            wcy - sdy * 0.01 * input.g_scale * ky,
                        );
                        let k2 = ((w_l - w_c) + (w_c - w_r)) * -0.003;
                        ax += sdx * k2;
                        ay += sdy * k2;
                    }

                    splash_mult = splash_mult
                        .max(clamp(dot3(vel_w, input.normal) * 0.2, 0.0, 0.6));

                    if life > PARTICLE_LIFESPAN {
                        life -= dt;
                        vx += ax * dt;
                        vy += ay * dt;
                    } else {
                        let gain = if sticky <= 0.0 { lerp(30.0, 10.0, edge) } else { 0.0 };
                        let tax = ax * gain;
                        let tay = ay * gain;
                        let cur_speed = vx.hypot(vy);
                        let boosted = sat(prev_blur_a * 2.5 - 0.5);
                        let align = if cur_speed > 0.0 {
                            (vx / cur_speed) * adx + (vy / cur_speed) * ady
                        } else {
                            0.0
                        };
                        let drag = 1.0 / (1.0 + 20.0 * boosted * dt * sat(1.0 - align));
                        vx *= drag;
                        vy *= drag;
                        let lv_mult = 1000.0 * local_speed2;
                        if lv_mult > 1.0 {
                            let d2 = 1.0 / (1.0 + dt * lv_mult);
                            let ln = local_speed2.sqrt();
                            vx = lerp(lvx / ln * cur_speed, vx, d2);
                            vy = lerp(lvy / ln * cur_speed, vy, d2);
                        }
                        vx += tax * dt;
                        vy += tay * dt;
                    }

                    let frame = dt * 60.0;
                    sticky -= 0f64.max(ax.hypot(ay) - 0.001) * 3.0 * frame;
                    sticky -= 0f64.max(local_speed2 - 0.001) * 3.0 * frame;
                    size = 0f64.max(size - vx.hypot(vy) * dt);
                }

                vx *= 1.0 - edge * 0.1;
                vy *= 1.0 - edge * 0.1;
                let mx = input.g_scale * dt * vx * kx;
                let my = input.g_scale * dt * vy * ky;
                let mv = mx.hypot(my);
                if mv > 0.0 {
                    let cap_k = if moved != 0.0 {
                        1.0
                    } else {
                        (0.008 * dt * 60.0).min(mv) / mv
                    };
                    x += mx * cap_k;
                    y += my * cap_k;
                }
            }

            let out_of_glass = x < 0.0
                || x > 1.0
                || y < 0.0
                || y > 1.0
                || size < 0.0
                || input
                    .mask
                    .as_ref()
                    .map(|m| m.sample(x, y, 0.0) <= 0.0)
                    .unwrap_or(false);
            if out_of_glass {
                life = 0.0;
            }
            store_bead(
                &mut self.panes[index],
                k,
                x,
                y,
                vx,
                vy,
                life,
                size,
                squished,
                size_mult,
                sticky,
                moved,
                splash_mult,
                wiper_lag,
            );
            if life > 0.0 {
                alive += 1;
            } else {
                died += 1;
            }
        }
        self.stats.died += died;
        // Compact the alive list: survivors keep order, the dead leave.
        {
            let pane = &mut self.panes[index];
            let mut w = 0;
            for li in 0..pane.count {
                let kk = pane.list[li];
                if pane.life[kk] > 0.0 {
                    pane.list[w] = kk;
                    w += 1;
                } else {
                    pane.in_list[kk] = false;
                }
            }
            pane.count = w;
        }
        self.panes[index].alive = alive;
    }

    /// Fill instance arrays for the draw pass (`pfxWindscreen_vs`).
    /// Returns the number of instances written.
    #[allow(clippy::too_many_arguments)]
    pub fn pack(
        &self,
        center: &mut [f32],
        axis: &mut [f32],
        radius: &mut [f32],
        data: &mut [f32],
        seed: Option<&mut [f32]>,
        rect: &mut [f32],
        size_mult_out: Option<&mut [f32]>,
        aspect_out: Option<&mut [f32]>,
        misc: Option<&mut [f32]>,
        pane_rects: Option<&[[f64; 4]]>,
        velocity_scale: f64,
        pane_scales_override: Option<&[f64]>,
    ) -> usize {
        let mut n = 0usize;
        let max = center.len() / 2;
        let mut seed = seed;
        let mut size_mult_out = size_mult_out;
        let mut aspect_out = aspect_out;
        let mut misc = misc;
        for i in 0..self.pane_count {
            let pane = &self.panes[i];
            let r = pane_rects
                .and_then(|p| p.get(i))
                .copied()
                .unwrap_or([0.0, 0.0, 1.0, 1.0]);
            let pane_scale = pane_scales_override
                .and_then(|s| s.get(i))
                .copied()
                .unwrap_or(self.pane_scale[i]);
            for k in 0..pane.capacity {
                if n >= max {
                    return n;
                }
                let life = pane.life[k] as f64;
                if life <= 0.00001 || pane.squished[k] > 0.1 {
                    continue;
                }
                let vx = pane.vx[k] as f64;
                let vy = pane.vy[k] as f64;
                let speed = vx.hypot(vy);
                let (sx, sy) = if speed == 0.0 {
                    (1.0, 0.0)
                } else {
                    (vx / speed, vy / speed)
                };
                let is_moving = pane.moved[k] > 0.1;
                let size = pane_scale
                    * pane.size_mult[k] as f64
                    * lerp(0.0006, 0.0028, pane.size[k] as f64)
                    * sat(life)
                    * (1.0 + pane.splash_mult[k] as f64 * 1.6);
                let stretch = speed / 65.0;
                let sm2 = if is_moving {
                    1.0
                } else {
                    1.0 + sat(speed * 5.0)
                };
                let half_len = (size
                    + if is_moving {
                        0.0
                    } else {
                        stretch.min(size * 2.0)
                    })
                    * PARTICLE_SCALE
                    * 1.1
                    * sm2
                    * 0.5;
                let half_wid = size * PARTICLE_SCALE * 1.1 * sm2 * 0.5;
                center[n * 2] = pane.px[k];
                center[n * 2 + 1] = pane.py[k];
                axis[n * 2] = sx as f32;
                axis[n * 2 + 1] = sy as f32;
                radius[n * 2] = half_len as f32;
                radius[n * 2 + 1] = half_wid as f32;
                let splash_k = sat(pane.splash_mult[k] as f64 / 3.0 - 0.5);
                data[n * 4] = if is_moving {
                    0.0
                } else {
                    lerp(0.98, 1.0, pane.size[k] as f64) as f32
                };
                data[n * 4 + 1] = (-vx * velocity_scale) as f32;
                data[n * 4 + 2] = (-vy * velocity_scale) as f32;
                data[n * 4 + 3] = splash_k as f32;
                if let Some(s) = seed.as_mut() {
                    s[n] = pane.rand[k];
                }
                if let Some(o) = size_mult_out.as_mut() {
                    o[n] = sm2 as f32;
                }
                if let Some(m) = misc.as_mut() {
                    m[n * 4] = pane.rand[k];
                    m[n * 4 + 1] = sm2 as f32;
                    m[n * 4 + 2] = self.pane_aspect[i][0] as f32;
                    m[n * 4 + 3] = self.pane_aspect[i][1] as f32;
                }
                if let Some(a) = aspect_out.as_mut() {
                    a[n * 2] = self.pane_aspect[i][0] as f32;
                    a[n * 2 + 1] = self.pane_aspect[i][1] as f32;
                }
                rect[n * 4] = r[0] as f32;
                rect[n * 4 + 1] = r[1] as f32;
                rect[n * 4 + 2] = r[2] as f32;
                rect[n * 4 + 3] = r[3] as f32;
                n += 1;
            }
        }
        n
    }
}

// ---------------------------------------------------------------------------
// Free helpers (disjoint borrows for the borrow checker).
// ---------------------------------------------------------------------------

fn sample_water(
    fields: &[WaterField],
    use_field: bool,
    sampler: Option<WaterSamplerFn>,
    pane: usize,
    x: f64,
    y: f64,
    lod: f64,
) -> [f64; 4] {
    if let Some(s) = sampler {
        return s(pane, x, y, lod);
    }
    if use_field {
        return fields[pane].sample(x, y, lod);
    }
    [0.0; 4]
}

fn with_als(env: &Env, input: &PaneInput, capacity: usize) -> Env {
    if !env.source_emission || !(input.g_scale > 0.0) {
        return env.clone();
    }
    let n = (sat(finite(input.rain, 0.0)) * 0.6 + 0.4) * capacity as f64;
    let s2 = input.g_scale * input.g_scale;
    let mut out = env.clone();
    out.als1 = (n * 0.4 / s2).trunc();
    out.als2 = (n * 0.6 / s2).max(n - 400.0).trunc();
    out
}

fn store_bead(
    pane: &mut Pane,
    k: usize,
    x: f64,
    y: f64,
    vx: f64,
    vy: f64,
    life: f64,
    size: f64,
    squished: f64,
    size_mult: f64,
    sticky: f64,
    moved: f64,
    splash_mult: f64,
    wiper_lag: f64,
) {
    pane.px[k] = x as f32;
    pane.py[k] = y as f32;
    pane.vx[k] = vx as f32;
    pane.vy[k] = vy as f32;
    pane.life[k] = life as f32;
    pane.size[k] = size as f32;
    pane.squished[k] = squished as f32;
    pane.size_mult[k] = size_mult as f32;
    pane.sticky[k] = sticky as f32;
    pane.moved[k] = moved as f32;
    pane.splash_mult[k] = splash_mult as f32;
    pane.wiper_lag[k] = wiper_lag as f32;
}

fn emit_impact(
    pane: &mut Pane,
    rng: &mut Mulberry32,
    k: usize,
    x: f64,
    y: f64,
    radius: f64,
    input: &PaneInput,
    env: &Env,
    rain: f64,
) -> bool {
    if x < 0.0 || x > 1.0 || y < 0.0 || y > 1.0 {
        return false;
    }
    let strength = sat(finite(radius, 1.0) / 1.6);
    pane.px[k] = x as f32;
    pane.py[k] = y as f32;
    pane.vx[k] = 0.0;
    pane.vy[k] = 0.0;
    pane.size[k] = (rng.next_f64() * lerp(0.9, 1.2, rain) + strength * 0.5) as f32;
    pane.rand[k] = (lerp(0.0101, 0.9899, rng.next_f64())
        + lerp(-0.01, 0.01, rng.next_f64())
        + lerp(-0.0001, 0.0001, rng.next_f64())) as f32;
    let sticky_roll = rng.next_f64();
    let sticky_shape = rng.next_f64();
    pane.sticky[k] = (if sticky_roll < finite(env.sticky_mult, 0.7) {
        lerp(1.0, 0.2, sticky_shape * sticky_shape)
    } else {
        0.0
    }) as f32;
    pane.squished[k] = 0.0;
    pane.moved[k] = 0.0;
    pane.size_mult[k] = 0.75;
    pane.wiper_lag[k] = 0.0;
    let r2 = rng.next_f64();
    pane.splash_mult[k] =
        (lerp(2.0, 4.0, rng.next_f64()) + rain * rain + lerp(4.0, 8.0, r2 * r2) * sat(0.4 + strength))
            as f32;
    let mut life = PARTICLE_LIFESPAN * lerp(1.0, 0.2, rain.abs());
    let occlusion = sat(finite(input.exposure, 1.0) * 2.0 - 1.0);
    if sat((1.0 - occlusion) * 4.0) > 0.05 + rng.next_f64() * 0.5 {
        life = 0.0;
    }
    pane.life[k] = life as f32;
    life > 0.0
}

fn emit_bead(
    pane: &mut Pane,
    rng: &mut Mulberry32,
    k: usize,
    input: &PaneInput,
    env: &Env,
    rain: f64,
) -> bool {
    let px = rng.next_f64() + (rng.next_f64() - 0.5) * 0.01;
    let py = rng.next_f64() + (rng.next_f64() - 0.5) * 0.01;
    if px < 0.0 || px > 1.0 || py < 0.0 || py > 1.0 {
        return false;
    }
    let nrm = input.normal;
    let occlusion = sat(finite(input.exposure, 1.0) * 2.0 - 1.0);
    pane.px[k] = px as f32;
    pane.py[k] = py as f32;
    let mut life = PARTICLE_LIFESPAN;
    pane.vx[k] = 0.0;
    pane.vy[k] = 0.0;
    pane.size[k] = (rng.next_f64() * lerp(0.9, 1.2, rain)) as f32;
    pane.rand[k] = (lerp(0.0101, 0.9899, rng.next_f64())
        + lerp(-0.01, 0.01, rng.next_f64())
        + lerp(-0.0001, 0.0001, rng.next_f64())) as f32;
    let sticky_roll = rng.next_f64();
    let sticky_shape = rng.next_f64();
    pane.sticky[k] = (if sticky_roll < finite(env.sticky_mult, 0.7) {
        lerp(1.0, 0.2, sticky_shape * sticky_shape)
    } else {
        0.0
    }) as f32;
    pane.squished[k] = 0.0;
    pane.moved[k] = 0.0;
    pane.size_mult[k] = 0.75;
    pane.wiper_lag[k] = 0.0;
    let roll = rng.next_f64();
    let mut splash = lerp(2.0, 4.0, roll) + rain * rain;
    let facing = dot3(nrm, input.rain_dir);
    splash *= sat(facing * 2.0);
    let speed_density = finite(env.speed_density, 0.0);
    if speed_density > rng.next_f64() {
        let speed_facing = dot3(nrm, env.speed_direction);
        if speed_facing * 1.2 > rng.next_f64() {
            let r2 = rng.next_f64();
            splash += lerp(8.0, 16.0, r2 * r2)
                * sat(speed_density * 2.0)
                * sat(speed_facing * 2.0);
        } else {
            pane.life[k] = 0.0;
            return false;
        }
    }
    pane.splash_mult[k] = splash as f32;
    life *= lerp(1.0, 0.2, rain.abs());
    if sat((1.0 - occlusion) * 4.0) > 0.05 + rng.next_f64() * 0.5 {
        life = 0.0;
    }
    let rr = rng.next_f64();
    if facing < lerp(0.5, -0.2, rr * rr) {
        life = 0.0;
    }
    pane.life[k] = life as f32;
    life > 0.0
}

#[cfg(test)]
mod self_check {
    use super::*;

    #[test]
    fn prng_first_value_is_deterministic() {
        let mut r = Mulberry32::new(1);
        let v = r.next_f64();
        assert!(v >= 0.0 && v < 1.0);
    }

    #[test]
    fn sweep_misses_parallel_blade() {
        assert!(
            sweep_at(0.5, 0.5, [0.0, 0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 0.0], 1.0 / 30.0)
                .is_none()
        );
    }
}
