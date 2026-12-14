//! Side/rear glass rain math — self-contained port, no renderer/GPU/THREE dependency.
//!
//! Sources (read-only, JS is reference for v1; native KN5/ini rulings win on conflict):
//! - `src/glass-pane-mask.js`: `rasterPaneMask` + `PaneMask.sample` (ported verbatim below).
//! - `src/glass-water-shaders.js`: `WATER_RECTS` atlas layout (six panes in one 2048² target).
//! - `src/rain-particles.js`: `PANE_NAMES` order.
//! - `src/glass-rain.js` `GlassRain.update`: per-pane rain/exposure gating
//!   (`paneRain`), shelter smoothing (`coverExposure`), wetness tau (16 s wetting,
//!   `240/(1+|speed|/8)` drying), 12 s `dryRemaining`, `wet` flag, wiper angle,
//!   inertial `paneAccel` projection (side panes resolve mostly longitudinal),
//!   window-open visibility gating for side panes.
//! - `src/glass-water.js`: `_paneAspect` / `_paneGScale` helpers.
//!
//! What this intentionally does NOT contain (owned by the input/WASM worker):
//! GPU water/trace targets, the `WindscreenParticles` CPU sim itself
//! (`windscreen-particles.js`), its atlas draw passes (`windscreen-drops.js`
//! instanced quads / `particle-stamp.js` fallback), wiper blade endpoint
//! ownership beyond [`project_blade_uv`], render-target wiring.
//! Front-windshield coverage already lives in
//! `src/shaders/windscreen_sim.wgsl` (front-only 512² sim).
//!
//! Real droplet input owned here (pure math, no GPU): [`impact_crossing`] +
//! [`impact_radius_mm`] (rain-to-glass crossings from `glass-water.js`
//! `_collectRainImpacts`), [`drop_env_velocity`] (host airflow/gravity vector
//! from `_stepWindscreenDrops`), [`source_gscale`] (car-wide RainFX scale from
//! `_sourceGScale`). The CPU particle sim (`windscreen_particles.rs`) is fed
//! from these by `Engine::step_windscreen`; the atlas draw passes
//! (`windscreen-drops.js` / `particle-stamp.js`) and the trace/final/optics
//! consumers are still missing, so the GPU gate (`GLASS_WATER_LIVE`) stays off.
//!
//! Geometry ownership (this file, pure math, no THREE/GPU):
//! [`Mat4`] (column-major, THREE layout) + [`mat4_normal_matrix`],
//! [`mesh_components`] (`glass-rain.js` `components`), [`classify_fixed_component`]
//! + [`is_dedicated_front`] (`fixedGroup`), [`make_pane_frame`] + [`pane_uv`]
//! (`makePane`), [`project_blade_uv`] (`projectBlade`),
//! [`true_axes`] (`_updateTrueAxes`), [`native_uv_from_tangent`] (TANGENT.xy).
//!
//! Integration interface (for the worker that wires this up; this file needs no
//! `lib.rs` change until then):
//! 1. Build each side/rear pane outline once:
//!    `raster_pane_mask(Some(&indices), &uv, vcount, Some(&ids), PANE_MASK_SIZE)`.
//!    `uv` is the pane bounding-box UV per vertex (as `GlassRain` repacks it).
//! 2. Per frame, feed `GlassRain.update` scalars through [`pane_rain`],
//!    [`smooth_cover_exposure`], [`wetness_step`], [`dry_remaining_step`],
//!    [`rain_state_step`], [`pane_accel_project`].
//! 3. Gate side-pane overlay draws with [`pane_overlay_visible`] (window open
//!    ≥ 0.995 hides that pane's overlay, matching `glass-rain.js` mesh visibility).
//! 4. Map metric drop motion into pane UV with [`pane_aspect`], and scale emission
//!    density across pane sizes with [`pane_gscale`].
//! 5. Build pane frames once per glass node: transform local positions with
//!    [`Mat4::apply_to_point`] (`matrix = inverse(root) * sourceWorld`),
//!    split with [`mesh_components`], name with [`classify_fixed_component`]
//!    (or [`is_dedicated_front`]), then [`make_pane_frame`] + [`pane_uv`] for the
//!    bounding UV. Keep TANGENT.xy via [`native_uv_from_tangent`].
//! 6. Wiper/blade UV with [`project_blade_uv`]; gravity axes with [`true_axes`].
//!
//! Fixture: `tests/fixtures/glass_rain.json` (values generated from the live JS
//! functions above); `tests/fixtures/glass_rain_geometry.json` (frames generated
//! by the live `GlassRain` class on the real R35 GLB + verbatim copies of the
//! non-exported helpers for synthetic probes);
//! tests: `tests/glass_rain.rs`, `tests/glass_rain_geometry.rs`
//! (both use `#[path]` so this file stays unwired until the worker integrates it).

use std::collections::HashSet;

/// Atlas order shared by `WATER_RECTS`, `RainParticles` and the Rust side.
/// Source: `src/rain-particles.js` `PANE_NAMES`.
pub const PANE_NAMES: [&str; 6] = [
    "front",
    "back",
    "driver",
    "passenger",
    "driver-quarter",
    "passenger-quarter",
];

/// Six glass panes packed into one water target.
/// Source: `src/glass-water-shaders.js` `WATER_RECTS` (`[x, y, w, h]`, UV origin).
/// Front/back own the top/bottom-left quarters; each side pane owns an eighth.
pub const WATER_RECTS: [(&str, [f64; 4]); 6] = [
    ("front", [0.0, 0.0, 0.5, 0.5]),
    ("back", [0.0, 0.5, 0.5, 0.5]),
    ("driver", [0.5, 0.0, 0.25, 0.25]),
    ("passenger", [0.75, 0.0, 0.25, 0.25]),
    ("driver-quarter", [0.5, 0.25, 0.25, 0.25]),
    ("passenger-quarter", [0.75, 0.25, 0.25, 0.25]),
];

/// Default mask resolution. Source: `glass-pane-mask.js` `PANE_MASK_SIZE`.
pub const PANE_MASK_SIZE: usize = 128;
/// Source atlas resolution per pane used for the mip-lod falloff.
/// Source: `glass-pane-mask.js` `MASK_TEXELS`.
pub const MASK_TEXELS: f64 = 1024.0;

/// Glass coverage mask for one pane in pane UV. Stand-in for `txNormalsX.a`.
/// Source: `src/glass-pane-mask.js` `PaneMask`.
#[derive(Clone, Debug)]
pub struct PaneMask {
    pub data: Vec<f32>,
    pub size: usize,
}

impl PaneMask {
    /// Coverage of a mip level: a box of `2^lod` source texels around the point.
    /// Source: `PaneMask.sample` — out-of-range taps count toward the divisor but
    /// add no coverage (edges dilute), out-of-glass returns 0.
    pub fn sample(&self, x: f64, y: f64, lod: f64) -> f64 {
        let n = self.size as f64;
        let d = &self.data;
        if x < 0.0 || x > 1.0 || y < 0.0 || y > 1.0 {
            return 0.0;
        }
        let half = (0.5 / n).max(2f64.powf(lod) / MASK_TEXELS);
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

/// Rasterise the actual glass triangles instead of guessing from the pane bounding
/// box, so trapezoid windscreens and curved quarter glass keep their real outline.
/// Source: `src/glass-pane-mask.js` `rasterPaneMask` (conservative: a texel counts
/// when its centre or any corner touches the triangle; a triangle counts only when
/// all three vertices belong to `ids`).
pub fn raster_pane_mask(
    index: Option<&[u32]>,
    uv: &[f32],
    vertex_count: usize,
    ids: Option<&HashSet<usize>>,
    size: usize,
) -> PaneMask {
    let mut data = vec![0f32; size * size];
    let has = |v: usize| ids.map(|s| s.contains(&v)).unwrap_or(true);
    let mut tri = |a: usize, b: usize, c: usize| {
        if !(has(a) && has(b) && has(c)) {
            return;
        }
        let ax = uv[a * 2] as f64 * size as f64;
        let ay = uv[a * 2 + 1] as f64 * size as f64;
        let bx = uv[b * 2] as f64 * size as f64;
        let by = uv[b * 2 + 1] as f64 * size as f64;
        let cx = uv[c * 2] as f64 * size as f64;
        let cy = uv[c * 2 + 1] as f64 * size as f64;
        let area = (bx - ax) * (cy - ay) - (by - ay) * (cx - ax);
        if area.abs() < 1e-9 {
            return;
        }
        let x0 = (0f64.max((ax.min(bx).min(cx)).floor())) as usize;
        let x1 = ((size as f64 - 1.0).min(ax.max(bx).max(cx).ceil())) as usize;
        let y0 = (0f64.max((ay.min(by).min(cy)).floor())) as usize;
        let y1 = ((size as f64 - 1.0).min(ay.max(by).max(cy).ceil())) as usize;
        for y in y0..=y1 {
            for x in x0..=x1 {
                let mut hit = false;
                for (ox, oy) in [(0.5, 0.5), (0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
                    let px = x as f64 + ox;
                    let py = y as f64 + oy;
                    let w0 = ((bx - px) * (cy - py) - (by - py) * (cx - px)) / area;
                    let w1 = ((cx - px) * (ay - py) - (cy - py) * (ax - px)) / area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0 {
                        hit = true;
                        break;
                    }
                }
                if hit {
                    data[y * size + x] = 1.0;
                }
            }
        }
    };
    match index {
        Some(idx) => {
            let mut i = 0;
            while i + 2 < idx.len() {
                tri(idx[i] as usize, idx[i + 1] as usize, idx[i + 2] as usize);
                i += 3;
            }
        }
        None => {
            let mut i = 0;
            while i + 2 < vertex_count {
                tri(i, i + 1, i + 2);
                i += 3;
            }
        }
    }
    PaneMask { data, size }
}

fn clamp01(v: f64) -> f64 {
    v.max(0.0).min(1.0)
}

/// Per-pane persistent-water input. Source: `glass-rain.js` update —
/// `level = rainAmount * sat(1.6 * k) * 4` host term folded into the `1.6 * exposure`
/// gate; facing is applied once per emission attempt by the particle sim, never here.
/// `drop_multiplier` is `Number(rainSource.dropMultiplier ?? 1)` clamped to 0..1.
pub fn pane_rain(rain: f64, exposure: f64, splash: f64, drop_multiplier: f64) -> f64 {
    let rain = clamp01(rain);
    let gated = rain * (1.6 * exposure).max(0.0).min(1.0) + splash;
    (gated * drop_multiplier.max(0.0).min(1.0)).min(1.0)
}

/// Roof/bridge shelter smoothing. Source: `coverExposure += (sheltered - coverExposure)
/// * (1 - exp(-min(dt, .1) * 6))`. `sheltered` is the best per-pane exposure.
pub fn smooth_cover_exposure(prev: f64, sheltered: f64, dt: f64) -> f64 {
    prev + (sheltered - prev) * (1.0 - (-dt.min(0.1) * 6.0).exp())
}

/// Glass water amount: slow fill (~16 s), airflow-assisted drying
/// (`240 / (1 + |speed| / 8)`). Source: `glass-rain.js` `tauWet` + `wetness` update.
/// Existing water does NOT vanish under cover — it only dries slowly.
pub fn wetness_step(wetness: f64, rain: f64, speed_mps: f64, step: f64) -> f64 {
    let target = clamp01(rain);
    let tau = if target > wetness {
        16.0
    } else {
        240.0 / (1.0 + speed_mps.abs() / 8.0)
    };
    wetness + (target - wetness) * (1.0 - (-step / tau).exp())
}

/// Screen-drop arm timer. Source: `if (incoming > .02) dryRemaining = 12; else
/// dryRemaining = max(0, dryRemaining - step)`.
pub fn dry_remaining_step(prev: f64, incoming: f64, step: f64) -> f64 {
    if incoming > 0.02 {
        12.0
    } else {
        (prev - step).max(0.0)
    }
}

/// Smoothed global rain state feeding the water pass.
/// Source: `state.rain += (min(1, rain * 1.15) - state.rain) * (1 - exp(-step *
/// (rain > state.rain ? 2 : .8)))`.
pub fn rain_state_step(prev: f64, rain: f64, step: f64) -> f64 {
    let rate = if rain > prev { 2.0 } else { 0.8 };
    prev + (clamp01(rain * 1.15) - prev) * (1.0 - (-step * rate).exp())
}

/// Wiper angle for the current blade phase. Source: `sin(phase * 2π) * .55`.
pub fn wiper_angle(phase: f64) -> f64 {
    (phase * std::f64::consts::PI * 2.0).sin() * 0.55
}

/// Inertial clamp. Source: `glass-water.js` `clampAccel` (±25 so the hardest
/// braking never throws a bead off the pane).
pub fn clamp_accel(v: f64) -> f64 {
    v.max(-25.0).min(25.0)
}

/// Project car inertia into one pane's frame: `[accel·horizontal, accel·vertical]`
/// where `accelWorld = across * lateral + forward * longitudinal`.
/// Source: `glass-rain.js` `state.paneAccel`. Side panes resolve mostly to the
/// longitudinal (front/back) component; callers pass the already-clamped terms.
pub fn pane_accel_project(
    accel_world: [f64; 3],
    horizontal: [f64; 3],
    vertical: [f64; 3],
) -> [f64; 2] {
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    [dot(accel_world, horizontal), dot(accel_world, vertical)]
}

/// Glass overlay draw rule. Source: `glass-rain.js` update tail —
/// `mesh.visible = wet && panes.some(pane => !pane.side || windows[side] < .995)`.
/// Side panes hide their overlay when that window is fully open; front/back/rear
/// (`side == None`) draw whenever wet.
pub fn pane_overlay_visible(wet: bool, side: Option<&str>, window_open: f64) -> bool {
    if !wet {
        return false;
    }
    match side {
        None => true,
        Some(_) => window_open < 0.995,
    }
}

/// Aspect mapping metric drop motion into the pane's UV box (`kx * ky == 1`).
/// Source: `glass-water.js` `_paneAspect`. Degenerate sizes fall back to `[1, 1]`.
pub fn pane_aspect(physical: [f64; 2]) -> [f64; 2] {
    let (x, y) = (physical[0], physical[1]);
    if !(x > 1e-4) || !(y > 1e-4) {
        return [1.0, 1.0];
    }
    let l = (x * y).sqrt();
    [l / x, l / y]
}

/// Per-pane emission scale from the car-wide RainFX "resulting scale".
/// Source: `glass-water.js` `_paneGScale` — front glass keeps the car value,
/// other panes scale by `sqrt(frontArea) / sqrt(paneArea)`; an explicit override
/// (`dropGScale`) or degenerate sizes keep `base`.
pub fn pane_gscale(
    base: f64,
    front_physical: Option<[f64; 2]>,
    pane_physical: Option<[f64; 2]>,
    override_scale: Option<f64>,
) -> f64 {
    if let Some(o) = override_scale {
        return o;
    }
    let (front, pane) = match (front_physical, pane_physical) {
        (Some(f), Some(p)) => (f, p),
        _ => return base,
    };
    if !(front[0] > 1e-4) || !(front[1] > 1e-4) || !(pane[0] > 1e-4) || !(pane[1] > 1e-4) {
        return base;
    }
    base * (front[0] * front[1]).sqrt() / (pane[0] * pane[1]).sqrt()
}

// ---------------------------------------------------------------------------
// Pane geometry: node frames, connected components, classification, makePane.
// Pure f64 math, no THREE/GPU. Op order mirrors three.js r187 so fixtures
// generated from the live JS match bit-nearly.
// Source: `src/glass-rain.js` (`components`, `makePane`, `fixedGroup`,
// `projectBlade`, `_updateTrueAxes`, `add`).
// ---------------------------------------------------------------------------

/// Column-major 4x4 matrix in THREE layout (`elements`).
/// `matrix` in `glass-rain.js` `add` is `inverse(rootWorld) * sourceWorld`;
/// points are car-space, directions are model-space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mat4 {
    pub e: [f64; 16],
}

impl Mat4 {
    pub fn identity() -> Self {
        let mut e = [0.0f64; 16];
        e[0] = 1.0;
        e[5] = 1.0;
        e[10] = 1.0;
        e[15] = 1.0;
        Self { e }
    }

    pub fn from_elements(e: [f64; 16]) -> Self {
        Self { e }
    }

    /// Source: `Vector3.applyMatrix4` (affine path with perspective divide).
    pub fn apply_to_point(&self, p: [f64; 3]) -> [f64; 3] {
        let e = &self.e;
        let w = 1.0 / (e[3] * p[0] + e[7] * p[1] + e[11] * p[2] + e[15]);
        [
            (e[0] * p[0] + e[4] * p[1] + e[8] * p[2] + e[12]) * w,
            (e[1] * p[0] + e[5] * p[1] + e[9] * p[2] + e[13]) * w,
            (e[2] * p[0] + e[6] * p[1] + e[10] * p[2] + e[14]) * w,
        ]
    }

    /// Source: `Vector3.transformDirection` (upper 3x3 + normalize).
    pub fn transform_direction(&self, d: [f64; 3]) -> [f64; 3] {
        let e = &self.e;
        normalize3([
            e[0] * d[0] + e[4] * d[1] + e[8] * d[2],
            e[1] * d[0] + e[5] * d[1] + e[9] * d[2],
            e[2] * d[0] + e[6] * d[1] + e[10] * d[2],
        ])
    }

    /// Source: `Matrix4.invert` (gl-matrix analytic solution, three r187).
    /// A zero determinant yields the zero matrix, like THREE.
    pub fn invert(&self) -> Mat4 {
        let te = &self.e;
        let n11 = te[0];
        let n21 = te[1];
        let n31 = te[2];
        let n41 = te[3];
        let n12 = te[4];
        let n22 = te[5];
        let n32 = te[6];
        let n42 = te[7];
        let n13 = te[8];
        let n23 = te[9];
        let n33 = te[10];
        let n43 = te[11];
        let n14 = te[12];
        let n24 = te[13];
        let n34 = te[14];
        let n44 = te[15];

        let t1 = n11 * n22 - n21 * n12;
        let t2 = n11 * n32 - n31 * n12;
        let t3 = n11 * n42 - n41 * n12;
        let t4 = n21 * n32 - n31 * n22;
        let t5 = n21 * n42 - n41 * n22;
        let t6 = n31 * n42 - n41 * n32;
        let t7 = n13 * n24 - n23 * n14;
        let t8 = n13 * n34 - n33 * n14;
        let t9 = n13 * n44 - n43 * n14;
        let t10 = n23 * n34 - n33 * n24;
        let t11 = n23 * n44 - n43 * n24;
        let t12 = n33 * n44 - n43 * n34;

        let det = t1 * t12 - t2 * t11 + t3 * t10 + t4 * t9 - t5 * t8 + t6 * t7;
        if det == 0.0 {
            return Mat4 { e: [0.0; 16] };
        }
        let det_inv = 1.0 / det;
        Mat4 {
            e: [
                (n22 * t12 - n32 * t11 + n42 * t10) * det_inv,
                (n31 * t11 - n21 * t12 - n41 * t10) * det_inv,
                (n24 * t6 - n34 * t5 + n44 * t4) * det_inv,
                (n33 * t5 - n23 * t6 - n43 * t4) * det_inv,
                (n32 * t9 - n12 * t12 - n42 * t8) * det_inv,
                (n11 * t12 - n31 * t9 + n41 * t8) * det_inv,
                (n34 * t3 - n14 * t6 - n44 * t2) * det_inv,
                (n13 * t6 - n33 * t3 + n43 * t2) * det_inv,
                (n12 * t11 - n22 * t9 + n42 * t7) * det_inv,
                (n21 * t9 - n11 * t11 - n41 * t7) * det_inv,
                (n14 * t5 - n24 * t3 + n44 * t1) * det_inv,
                (n23 * t3 - n13 * t5 - n43 * t1) * det_inv,
                (n22 * t8 - n12 * t10 - n32 * t7) * det_inv,
                (n11 * t10 - n21 * t8 + n31 * t7) * det_inv,
                (n24 * t2 - n14 * t4 - n34 * t1) * det_inv,
                (n13 * t4 - n23 * t2 + n33 * t1) * det_inv,
            ],
        }
    }

    /// Source: `Matrix3.getNormalMatrix` = upper 3x3, invert, transpose.
    /// Column-major 3x3, like `Matrix3.elements`.
    pub fn normal_matrix(&self) -> [f64; 9] {
        let e = &self.e;
        let m = [
            e[0], e[1], e[2], e[4], e[5], e[6], e[8], e[9], e[10],
        ];
        transpose3(mat3_invert(m))
    }
}

/// Source: `Matrix3.invert` (three r187). Zero determinant -> zero matrix.
fn mat3_invert(te: [f64; 9]) -> [f64; 9] {
    let n11 = te[0];
    let n21 = te[1];
    let n31 = te[2];
    let n12 = te[3];
    let n22 = te[4];
    let n32 = te[5];
    let n13 = te[6];
    let n23 = te[7];
    let n33 = te[8];

    let t11 = n33 * n22 - n32 * n23;
    let t12 = n32 * n13 - n33 * n12;
    let t13 = n23 * n12 - n22 * n13;

    let det = n11 * t11 + n21 * t12 + n31 * t13;
    if det == 0.0 {
        return [0.0; 9];
    }
    let det_inv = 1.0 / det;
    [
        t11 * det_inv,
        (n31 * n23 - n33 * n21) * det_inv,
        (n32 * n21 - n31 * n22) * det_inv,
        t12 * det_inv,
        (n33 * n11 - n31 * n13) * det_inv,
        (n31 * n12 - n32 * n11) * det_inv,
        t13 * det_inv,
        (n21 * n13 - n23 * n11) * det_inv,
        (n22 * n11 - n21 * n12) * det_inv,
    ]
}

fn transpose3(m: [f64; 9]) -> [f64; 9] {
    [
        m[0], m[3], m[6], m[1], m[4], m[7], m[2], m[5], m[8],
    ]
}

/// Source: `Vector3.applyMatrix3` with a column-major 3x3.
pub fn apply_normal_matrix(nm: &[f64; 9], n: [f64; 3]) -> [f64; 3] {
    [
        nm[0] * n[0] + nm[3] * n[1] + nm[6] * n[2],
        nm[1] * n[0] + nm[4] * n[1] + nm[7] * n[2],
        nm[2] * n[0] + nm[5] * n[1] + nm[8] * n[2],
    ]
}

fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn length_sq3(v: [f64; 3]) -> f64 {
    dot3(v, v)
}

/// Source: `Vector3.normalize` = divide by `length() || 1`.
fn normalize3(v: [f64; 3]) -> [f64; 3] {
    let len = length_sq3(v).sqrt();
    let s = 1.0 / if len == 0.0 { 1.0 } else { len };
    [v[0] * s, v[1] * s, v[2] * s]
}

/// Source: `Math.sign` (1 / -1 / 0; `-0` collapses to `0`, no NaN inputs here).
fn js_sign(x: f64) -> f64 {
    if x > 0.0 {
        1.0
    } else if x < 0.0 {
        -1.0
    } else {
        0.0
    }
}

/// Source: `Math.round` for the position-quantised union-find key.
fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// Connected vertex groups of one glass mesh. Source: `glass-rain.js`
/// `components`: vertices sharing a quantised (`* 10000`, `Math.round`)
/// position join, then every index triangle joins its corners.
/// Groups come out in first-seen order, like the JS `Map`.
pub fn mesh_components(
    positions: &[[f64; 3]],
    index: Option<&[u32]>,
) -> Vec<Vec<usize>> {
    let n = positions.len();
    let mut parents: Vec<usize> = (0..n).collect();
    fn find(parents: &mut [usize], mut i: usize) -> usize {
        while parents[i] != i {
            parents[i] = parents[parents[i]];
            i = parents[i];
        }
        i
    }
    let mut by_position: std::collections::HashMap<(i64, i64, i64), usize> =
        std::collections::HashMap::new();
    for i in 0..n {
        let key = (
            js_round(positions[i][0] * 10000.0) as i64,
            js_round(positions[i][1] * 10000.0) as i64,
            js_round(positions[i][2] * 10000.0) as i64,
        );
        if let Some(&j) = by_position.get(&key) {
            let (ri, rj) = (find(&mut parents, i), find(&mut parents, j));
            parents[ri] = rj;
        } else {
            by_position.insert(key, i);
        }
    }
    match index {
        Some(idx) => {
            let mut k = 0;
            while k + 2 < idx.len() {
                let (a, b, c) = (idx[k] as usize, idx[k + 1] as usize, idx[k + 2] as usize);
                let (ra, rb) = (find(&mut parents, a), find(&mut parents, b));
                parents[ra] = rb;
                let (ra, rc) = (find(&mut parents, a), find(&mut parents, c));
                parents[ra] = rc;
                k += 3;
            }
        }
        None => {
            let mut k = 0;
            while k + 2 < n {
                let (ra, rb) = (find(&mut parents, k), find(&mut parents, k + 1));
                parents[ra] = rb;
                let (ra, rc) = (find(&mut parents, k), find(&mut parents, k + 2));
                parents[ra] = rc;
                k += 3;
            }
        }
    }
    let mut groups: std::collections::HashMap<usize, Vec<usize>> =
        std::collections::HashMap::new();
    let mut order: Vec<usize> = Vec::new();
    for i in 0..n {
        let r = find(&mut parents, i);
        if !groups.contains_key(&r) {
            order.push(r);
        }
        groups.entry(r).or_default().push(i);
    }
    order
        .into_iter()
        .map(|r| groups.remove(&r).unwrap())
        .collect()
}

/// Fixed-glazing component names. Source: `glass-rain.js` `fixedGroup`
/// (centres are LOCAL geometry positions, before the node transform).
/// Returns `front`, `back`, `driver-quarter` or `passenger-quarter`.
pub fn classify_fixed_component(center: [f64; 3], imported: bool) -> &'static str {
    if if imported {
        center[2] < 0.0
    } else {
        center[2] > 0.0
    } {
        return "front";
    }
    if center[0].abs() < 0.35 && if imported {
        center[2] > 0.0
    } else {
        center[2] <= 0.0
    } {
        return "back";
    }
    if center[0] < 0.0 {
        "driver-quarter"
    } else {
        "passenger-quarter"
    }
}

/// Dedicated exterior-windshield shortcut. Source: `glass-rain.js` `fixedGroup`:
/// the imported R35 `windscreen_ok_ext` object stays whole (splitting it at
/// seams would lose the front pane the wiper projection needs).
pub fn is_dedicated_front(source_name: &str, imported: bool) -> bool {
    imported && source_name == "windscreen_ok_ext"
}

/// One glass pane frame. Source: `glass-rain.js` `makePane` (return value).
/// `horizontal`/`vertical` are the FINAL frame axes (re-orthogonalised for
/// side panes); `min`/`physical_size` are the bounding box of the projected
/// points; per-vertex UV comes from [`pane_uv`].
#[derive(Clone, Debug)]
pub struct PaneFrame {
    pub name: String,
    pub side: Option<String>,
    pub ids: Vec<usize>,
    pub center: [f64; 3],
    pub normal: [f64; 3],
    pub horizontal: [f64; 3],
    pub vertical: [f64; 3],
    pub physical_size: [f64; 2],
    pub min: [f64; 2],
}

/// Source: `glass-rain.js` `makePane`. `points` are car-space (already run
/// through `matrix`); `normals` are LOCAL geometry normals transformed here by
/// `normal_matrix` (the `getNormalMatrix(matrix)` of the same matrix).
/// `horizontal_in`/`vertical_in` are the profile axes (`axes.across` +
/// `direction(...)` for front/back, the `(0,0,±1)/(0,1,0)` side profile
/// otherwise); side panes re-derive an orthonormal frame from them.
#[allow(clippy::too_many_arguments)]
pub fn make_pane_frame(
    points: &[[f64; 3]],
    ids: &[usize],
    name: &str,
    side: Option<&str>,
    side_pane: bool,
    horizontal_in: [f64; 3],
    vertical_in: [f64; 3],
    normals: Option<&[[f64; 3]]>,
    normal_matrix: &[f64; 9],
) -> PaneFrame {
    let mut outward = normalize3(cross3(horizontal_in, vertical_in));
    if name == "back" || name.starts_with("passenger") {
        outward = [-outward[0], -outward[1], -outward[2]];
    }
    let mut center = [0.0f64; 3];
    let mut normal = [0.0f64; 3];
    for &id in ids {
        let p = points[id];
        center[0] += p[0];
        center[1] += p[1];
        center[2] += p[2];
        if let Some(ns) = normals {
            let t = apply_normal_matrix(normal_matrix, ns[id]);
            normal[0] += t[0];
            normal[1] += t[1];
            normal[2] += t[2];
        }
    }
    let n = ids.len() as f64;
    center = [center[0] / n, center[1] / n, center[2] / n];
    if side_pane {
        outward = [js_sign(center[0]), 0.0, 0.0];
    }
    if length_sq3(normal) < 0.000001 {
        normal = outward;
    } else if dot3(normal, outward) < 0.0 {
        normal = [-normal[0], -normal[1], -normal[2]];
    }
    normal = normalize3(normal);
    let (horizontal, vertical);
    if side_pane {
        // Keep U horizontal, V uphill along the glass, and the emission normal
        // outward on both sides.
        let forward = horizontal_in;
        let mut h = normalize3(cross3(vertical_in, normal));
        if dot3(h, forward) < 0.0 {
            h = [-h[0], -h[1], -h[2]];
        }
        let model_up = vertical_in;
        let mut v = normalize3(cross3(normal, h));
        if dot3(v, model_up) < 0.0 {
            v = [-v[0], -v[1], -v[2]];
        }
        horizontal = h;
        vertical = v;
    } else {
        horizontal = horizontal_in;
        vertical = vertical_in;
    }
    let mut min = [f64::INFINITY, f64::INFINITY];
    let mut max = [f64::NEG_INFINITY, f64::NEG_INFINITY];
    for &id in ids {
        let p = points[id];
        let px = dot3(p, horizontal);
        let py = -dot3(p, vertical);
        if px < min[0] {
            min[0] = px;
        }
        if py < min[1] {
            min[1] = py;
        }
        if px > max[0] {
            max[0] = px;
        }
        if py > max[1] {
            max[1] = py;
        }
    }
    let physical_size = [
        (max[0] - min[0]).max(0.0001),
        (max[1] - min[1]).max(0.0001),
    ];
    PaneFrame {
        name: name.to_string(),
        side: side.map(|s| s.to_string()),
        ids: ids.to_vec(),
        center,
        normal,
        horizontal,
        vertical,
        physical_size,
        min,
    }
}

/// Bounding-box UV of one car-space point in a pane frame.
/// Source: the `uv.setXY` loop at the end of `makePane`
/// (`u = (p·h - min.x)/size.x`, `v = 1 - (-p·v - min.y)/size.y`).
pub fn pane_uv(point: [f64; 3], frame: &PaneFrame) -> [f64; 2] {
    [
        (dot3(point, frame.horizontal) - frame.min[0]) / frame.physical_size[0],
        1.0 - ((-dot3(point, frame.vertical)) - frame.min[1]) / frame.physical_size[1],
    ]
}

/// Wiper-blade projection into pane UV. Source: `glass-rain.js`
/// `projectBlade` (without the mesh lookups: the caller passes the blade
/// endpoint already in car space; matrix application is [`Mat4`]).
pub fn project_blade_uv(car_point: [f64; 3], frame: &PaneFrame) -> [f64; 2] {
    pane_uv(car_point, frame)
}

/// Wiper rubber-blade endpoints in the blade mesh's local space.
/// Source: `glass-rain.js` `GlassRain` constructor (`bladeNames` → `firstMesh`
/// → `computeBoundingBox` → longest axis; `a`/`b` share the box centre and
/// differ only on that axis). `axis` is `b'x'`, `b'y'` or `b'z'`; ties keep
/// the JS `['x','y','z']` order (strict `>` walk).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BladeEndpoints {
    pub a: [f64; 3],
    pub b: [f64; 3],
    pub axis: u8,
}

/// Source: `glass-rain.js` blade setup (`box.getCenter`, `box.min/max`,
/// longest-axis pick). `min`/`max` are the local-space bounding box.
pub fn blade_endpoints_from_bbox(min: [f64; 3], max: [f64; 3]) -> BladeEndpoints {
    let size = [
        max[0] - min[0],
        max[1] - min[1],
        max[2] - min[2],
    ];
    let mut axis = 0usize;
    for i in 1..3 {
        if size[i] > size[axis] {
            axis = i;
        }
    }
    let center = [
        (min[0] + max[0]) * 0.5,
        (min[1] + max[1]) * 0.5,
        (min[2] + max[2]) * 0.5,
    ];
    let mut a = center;
    let mut b = center;
    a[axis] = min[axis];
    b[axis] = max[axis];
    BladeEndpoints {
        a,
        b,
        axis: b"x"[axis],
    }
}

/// Blade endpoint in car space. Source: `glass-rain.js` `projectBlade` first
/// half (`point.applyMatrix4(blade.mesh.matrixWorld).applyMatrix4(this.matrix)`
/// where `this.matrix = inverse(root) * sourceWorld` equals the car-space
/// mesh world when the scene root is the car root). The second half is
/// [`project_blade_uv`].
pub fn blade_car_point(mesh_world: &Mat4, local: [f64; 3]) -> [f64; 3] {
    mesh_world.apply_to_point(local)
}

/// Source pane centre back in the source node's local space.
/// Source: `add` (`pane.sourceCenter = pane.center.clone().applyMatrix4(fromCar)`
/// with `fromCar = matrix.clone().invert()`).
pub fn pane_source_center(frame: &PaneFrame, from_car: &Mat4) -> [f64; 3] {
    from_car.apply_to_point(frame.center)
}

/// Gravity/inertia axes in car space. Source: `glass-rain.js`
/// `_updateTrueAxes`: up is world +Y in the car frame; forward is the front
/// pane normal flattened onto the ground (the fixed-node `axes` are rotated
/// on the imported R35, so they would send beads UP the glass).
/// Returns `(up, forward, across)`.
pub fn true_axes(
    root_inverse: &Mat4,
    front_normal: Option<[f64; 3]>,
    fallback_forward: [f64; 3],
) -> ([f64; 3], [f64; 3], [f64; 3]) {
    let up = root_inverse.transform_direction([0.0, 1.0, 0.0]);
    let reference = front_normal.unwrap_or(fallback_forward);
    let mut forward = [
        reference[0] - up[0] * dot3(reference, up),
        reference[1] - up[1] * dot3(reference, up),
        reference[2] - up[2] * dot3(reference, up),
    ];
    if length_sq3(forward) < 1e-8 {
        forward = fallback_forward;
    }
    forward = normalize3(forward);
    let across = normalize3(cross3(forward, up));
    (up, forward, across)
}

/// Native splash-projection input. Source: `glass-rain.js` `add`:
/// `accRainWindscreen_splashesProjection_vs` reads its alternate projection
/// from `TANGENT.xy` (`vsLoadAltTex`), while `uv` is repacked for the pane
/// atlas. This keeps that native input explicit so replacing the display UV
/// cannot destroy it.
pub fn native_uv_from_tangent(tangent_xy: &[[f64; 2]]) -> Vec<[f64; 2]> {
    tangent_xy.to_vec()
}

// ---------------------------------------------------------------------------
// Real droplet input (pure math; source: `src/glass-water.js`).
//
// The live `GlassWater` feeds its pfxWindscreen sim from the 3D rain itself:
// `_collectRainImpacts` crosses every rain streak against the six pane planes
// (outside-to-inside only) and `_stepWindscreenDrops` builds the per-pane
// tangent frames + host airflow vector. The uniform random emitter
// (`pane.carry` in `windscreen-particles.js`) is a fallback top-up only and is
// NOT ported here: no fabricated emission. The `WindscreenParticles` CPU sim,
// the atlas draw passes (`windscreen-drops.js` / `particle-stamp.js`) and the
// trace/final/optics consumers are still missing, so the GPU gate
// (`GLASS_WATER_LIVE`) stays off; these helpers are the wired-ready input math.
// ---------------------------------------------------------------------------

/// Metres per simulation texel. Source: `_stepWindscreenDrops`
/// (`NMGEN_TEXEL_M = 1.5083317/512 = 0.002946 m/texel`: the 512-wide normals
/// target spans the car-wide `gScale` of 1.5083317 m, `nmgen gValue.x = 1`).
pub const NMGEN_TEXEL_M: f64 = 1.5083317 / 512.0;
/// Gravity term. Source: `FUN_1812d23e0` via `_stepWindscreenDrops`:
/// `(row.g*0.10194)*FORCE_GFORCES(0.8)*X` with `X = 1` folds to `0.72`.
pub const DROP_GRAVITY: f64 = 0.72;
/// Wind term. Source: same function, `FORCE_WIND(0.0005)*|t|*t`
/// (`t` = relative air speed, m/s).
pub const DROP_WIND: f64 = 0.0005;
/// Host speed clamp. Source: `Math.min(70, Math.abs(...speed))`.
pub const DROP_MAX_SPEED_MPS: f64 = 70.0;
/// Bead radius band. Source: `_collectRainImpacts`
/// (`Math.max(.4, Math.min(1.6, radius*1000))`, millimetres).
pub const IMPACT_RADIUS_MIN_MM: f64 = 0.4;
pub const IMPACT_RADIUS_MAX_MM: f64 = 1.6;

/// Host airflow/gravity vector in car space. Source: `_stepWindscreenDrops`
/// (`V.velocity = down*0.72*texel - forward*speed²*0.0005*texel`,
/// `down = -up`, `speed` clamped to ±70 m/s). `up`/`forward` are the true axes
/// from [`true_axes`]; side vectors (`side0`/`side1`) stay caller-side.
pub fn drop_env_velocity(up: [f64; 3], forward: [f64; 3], speed_mps: f64) -> [f64; 3] {
    let speed = speed_mps.abs().min(DROP_MAX_SPEED_MPS);
    let g = DROP_GRAVITY * NMGEN_TEXEL_M;
    let w = speed * speed * DROP_WIND * NMGEN_TEXEL_M;
    [
        -up[0] * g - forward[0] * w,
        -up[1] * g - forward[1] * w,
        -up[2] * g - forward[2] * w,
    ]
}

/// Car-wide RainFX "resulting scale". Source: `_sourceGScale`
/// (`dwrite.dll 0x180e038bf`: `1.5083317 * sqrt(UV area / world area)`,
/// summed over every glass triangle; defaults to 1 when degenerate).
/// Area accumulation over the GLB triangles stays caller-side; this is the
/// closed-form tail so no value is invented.
pub fn source_gscale(world_area: f64, uv_area: f64) -> f64 {
    if !(world_area > 1e-6) || !(uv_area > 1e-9) {
        return 1.0;
    }
    1.5083317 * (uv_area / world_area).sqrt()
}

/// Bead radius in millimetres. Source: `_collectRainImpacts`
/// (`Math.max(.4, Math.min(1.6, radius*1000))`); NaN propagates like JS.
pub fn impact_radius_mm(radius_m: f64) -> f64 {
    let v = radius_m * 1000.0;
    if v.is_nan() {
        return f64::NAN;
    }
    v.max(IMPACT_RADIUS_MIN_MM).min(IMPACT_RADIUS_MAX_MM)
}

/// One rain-streak crossing against a pane plane in car space.
/// Source: `_collectRainImpacts` `stampCrossing` (outside-to-inside only:
/// `startDistance > .001`, `endDistance <= 0`; `t = start/max(start-end, 1e-8)`;
/// `coord = (hit·h, -hit·v)`; `x = (coord.x-min.x)/size.x`,
/// `y = 1-(coord.y-min.y)/size.y`; drop outside `0..1` is skipped).
/// Returns `[x, y, radius_mm]` in pane UV. Caller owns what JS owns outside
/// this function: `start`/`end` are the streak segment already mapped into car
/// space (`applyMatrix4(impactRootInverse)`), `step = min(.1, dt)` shortens the
/// segment, per-pane gating is `pane_rain(...) > .001`, name→`PANE_NAMES` index
/// mapping, and the 192-impacts-per-pane buffer cap.
#[allow(clippy::too_many_arguments)]
pub fn impact_crossing(
    center: [f64; 3],
    normal: [f64; 3],
    horizontal: [f64; 3],
    vertical: [f64; 3],
    min: [f64; 2],
    physical_size: [f64; 2],
    start: [f64; 3],
    end: [f64; 3],
    radius_m: f64,
) -> Option<[f64; 3]> {
    let start_distance = (start[0] - center[0]) * normal[0]
        + (start[1] - center[1]) * normal[1]
        + (start[2] - center[2]) * normal[2];
    let end_distance = (end[0] - center[0]) * normal[0]
        + (end[1] - center[1]) * normal[1]
        + (end[2] - center[2]) * normal[2];
    if !(start_distance > 0.001) || !(end_distance <= 0.0) {
        return None;
    }
    let t = start_distance / (start_distance - end_distance).max(1e-8);
    let hit = [
        start[0] + (end[0] - start[0]) * t,
        start[1] + (end[1] - start[1]) * t,
        start[2] + (end[2] - start[2]) * t,
    ];
    let cx = hit[0] * horizontal[0] + hit[1] * horizontal[1] + hit[2] * horizontal[2];
    let cy = -(hit[0] * vertical[0] + hit[1] * vertical[1] + hit[2] * vertical[2]);
    if !(physical_size[0] > 1e-4) || !(physical_size[1] > 1e-4) {
        return None;
    }
    let x = (cx - min[0]) / physical_size[0];
    let y = 1.0 - (cy - min[1]) / physical_size[1];
    if !(x >= 0.0) || !(x <= 1.0) || !(y >= 0.0) || !(y <= 1.0) {
        return None;
    }
    Some([x, y, impact_radius_mm(radius_m)])
}
