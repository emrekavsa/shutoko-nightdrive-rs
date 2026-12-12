//! Referans src/day-cycle.js ve src/pure-runtime.js (WorldEnvironment'in girdileri), satır satır.
//! Sayısal eşleşme: tests/fixtures/world_env.json (referans JS çıktısı) ile `cargo test`.

use crate::world_env_data::PURE_EXPOSURE_LUT;

pub const MINUTES_PER_DAY: f64 = 24.0 * 60.0;
pub const DEFAULT_TIME_OF_DAY: f64 = 19.0 * 60.0 + 10.0;
const SOLAR_AZIMUTH_OFFSET: f64 = -2.184;
const SUN_PEAK_ELEVATION: f64 = 55.0 * std::f64::consts::PI / 180.0;

fn clamp(v: f64, a: f64, b: f64) -> f64 {
    v.max(a).min(b)
}

fn smoothstep(min: f64, max: f64, value: f64) -> f64 {
    let t = clamp((value - min) / (max - min), 0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// JS `((Math.round(x) % N) + N) % N` (Math.round: yarım değerler +∞'a yuvarlanır).
pub fn normalize_time_of_day(value: f64) -> f64 {
    if !value.is_finite() {
        return DEFAULT_TIME_OF_DAY;
    }
    let rounded = (value + 0.5).floor();
    ((rounded % MINUTES_PER_DAY) + MINUTES_PER_DAY) % MINUTES_PER_DAY
}

#[derive(Clone, Copy, Debug)]
pub struct DayCycle {
    pub time_of_day: f64,
    pub solar_elevation: f64,
    pub sun_direction: [f64; 3],
    pub moon_direction: [f64; 3],
    pub daylight: f64,
    pub sun_visibility: f64,
    pub moon_visibility: f64,
    pub twilight: f64,
}

pub fn get_day_cycle(value: f64) -> DayCycle {
    let time_of_day = normalize_time_of_day(value);
    let phase = (time_of_day / MINUTES_PER_DAY - 0.25) * std::f64::consts::PI * 2.0;
    let solar_elevation = phase.sin();
    let true_elevation = solar_elevation.asin();
    let shown_elevation = if true_elevation > 1e-9 { true_elevation * (SUN_PEAK_ELEVATION / (std::f64::consts::PI / 2.0)) } else { true_elevation };
    let horizontal = if true_elevation > 1e-9 { shown_elevation.cos() } else { (1.0 - solar_elevation.powi(2)).max(0.0).sqrt() };
    let azimuth = phase + SOLAR_AZIMUTH_OFFSET;
    let sun_direction = [
        azimuth.cos() * horizontal,
        if true_elevation > 1e-9 { shown_elevation.sin() } else { solar_elevation },
        azimuth.sin() * horizontal,
    ];
    let orbit_horizontal = (1.0 - solar_elevation.powi(2)).max(0.0).sqrt();
    let moon_direction = [-azimuth.cos() * orbit_horizontal, -solar_elevation, -azimuth.sin() * orbit_horizontal];
    DayCycle {
        time_of_day,
        solar_elevation,
        sun_direction,
        moon_direction,
        daylight: smoothstep(-0.16, 0.16, solar_elevation),
        sun_visibility: smoothstep(-0.08, 0.12, solar_elevation),
        moon_visibility: smoothstep(-0.08, 0.12, -solar_elevation),
        twilight: 1.0 - smoothstep(0.02, 0.42, solar_elevation.abs()),
    }
}

/// pure-runtime.js exposureLut: 7 sütun (satırın ilk elemanı anahtar).
pub fn exposure_lut(value: f64) -> [f64; 7] {
    let rows = &PURE_EXPOSURE_LUT;
    let tail = |r: &[f64; 8]| -> [f64; 7] { [r[1], r[2], r[3], r[4], r[5], r[6], r[7]] };
    if value <= rows[0][0] {
        return tail(&rows[0]);
    }
    for i in 1..rows.len() {
        if value <= rows[i][0] {
            let (a, b) = (&rows[i - 1], &rows[i]);
            let t = (value - a[0]) / (b[0] - a[0]);
            let mut out = [0.0; 7];
            for j in 0..7 {
                out[j] = a[j + 1] + (b[j + 1] - a[j + 1]) * t;
            }
            return out;
        }
    }
    tail(&rows[rows.len() - 1])
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NightParameters {
    pub p: f64,
    pub a: f64,
    pub m: f64,
    pub l: f64,
    pub c: f64,
    pub b: f64,
    pub gain: f64,
    pub agx_mix: f64,
    pub agx_mix_exp: f64,
    pub agx_slope: f64,
    pub agx_power: f64,
    pub agx_sat: f64,
    pub agx_sat_dependency: f64,
    pub gamma: f64,
    pub contrast: f64,
    pub luma_saturation: f64,
    pub luma_threshold: f64,
    pub glare_threshold: f64,
    pub cloud_brightness: f64,
    pub cloud_contrast: f64,
    pub far_fog_exponent: f64,
    pub ambient_level: f64,
}

pub fn pure_night_parameters(exposure: f64, interior: bool, tunnel: f64) -> NightParameters {
    let lut = exposure_lut(exposure);
    let (l1, l3, l4, l6, l7) = (lut[0], lut[2], lut[3], lut[5], lut[6]);
    let s = 0.5f64.powf(1.5);
    NightParameters {
        p: 1.035,
        a: 1.6 - 0.2 * l7,
        m: 0.105,
        l: (0.4 + 0.15 * l7).min(0.895),
        c: 1.0 + l6 * if interior { 0.4 } else { 0.8 },
        b: if interior { 0.0 } else { -0.0015 * l6 },
        gain: 1.0 + (-0.2875 - 0.05 * l4) * (0.7 + 0.3 * l6) - 0.235 * s * l4,
        agx_mix: 0.85,
        agx_mix_exp: 0.4,
        agx_slope: 1.21 + 0.05 * (1.0 - l6 * l6) + (0.05 * s * l4 + 0.15 * l1 * s) * 0.875,
        agx_power: 6.468,
        agx_sat: 0.962,
        agx_sat_dependency: 1.0,
        gamma: (1.75 - 0.45 * l7) * (1.0 + s * (0.3 * l4.sqrt() + 0.2 * l1)),
        contrast: 1.0 + 0.015 * s * l4,
        luma_saturation: 0.5 + (0.5 + 0.3 * (s * l4).powi(2)) * l4,
        luma_threshold: (0.1 + 0.1 * l3) * (1.0 - l4) + (1.0 - 0.6 * s * l4) * l4,
        glare_threshold: 3.0 - 1.0f64.max(2.0 * (1.0 - l3)),
        cloud_brightness: 1.0 - 0.25 * (s * l4).powi(2),
        cloud_contrast: 1.0 - 0.5 * (s * l4).powi(2),
        far_fog_exponent: 1.0 - 0.3 * s * (1.0 - tunnel),
        ambient_level: 1.5,
    }
}

#[derive(Clone, Copy, Debug)]
pub struct HybridState {
    pub maximum_exposure: f64,
    pub static_mix: f64,
}

pub struct HybridInput {
    pub raw_yebis_exposure: f64,
    pub yebis_exposure: f64,
    pub cbe_exposure: f64,
    pub ambient_luminance: f64,
    pub tunnel: f64,
    pub track_tunnel_helper: f64,
}

pub fn pure_hybrid_step(state: &mut HybridState, input: &HybridInput, dt: f64) -> f64 {
    let desired_maximum = 0.2 + 0.15 * clamp(input.raw_yebis_exposure - 0.5, 0.0, 1.0);
    state.maximum_exposure += (desired_maximum - state.maximum_exposure) * dt;
    let desired_static = clamp(1.0 - input.ambient_luminance * 0.1, 0.0, 1.0).powi(4);
    let speed = if state.static_mix < desired_static { 4.375 } else { 2.0 };
    state.static_mix = state.static_mix * (1.0 - speed * dt).max(0.01) + desired_static * speed * dt.min(0.99);
    state.static_mix = (input.tunnel * 0.75 * input.track_tunnel_helper).max(state.static_mix);
    let analyzed = 0.5 * input.yebis_exposure + 0.5 * input.cbe_exposure;
    let mix = clamp(state.static_mix, 0.0, 1.0);
    (analyzed * (1.0 - mix) + state.maximum_exposure * mix).min(0.35)
}

#[derive(Clone, Copy, Debug)]
pub struct CubeSensor {
    pub average: f64,
    pub minimum: f64,
    pub maximum: f64,
}

pub struct CbeTarget {
    pub value: f64,
    pub maximum: f64,
}

pub fn pure_cbe_target(sensor: &CubeSensor, last_exposure: f64, up_visibility: f64) -> CbeTarget {
    let calibration = |v: f64| (v.max(0.0) * 8.0 / 10.0).sqrt() * 3.0;
    let mut average = calibration(sensor.average);
    let mut minimum = calibration(sensor.minimum);
    let mut maximum = calibration(sensor.maximum);
    maximum = maximum.powf(0.9);
    average += (maximum - average) * 0.5 * clamp(1.0 - 2.0 * up_visibility, 0.0, 1.0);
    average = average.powf(0.9);
    minimum = minimum.powf(0.9);
    average = (maximum + (average - maximum) * 1.0f64.min((average * 10.0).powf(0.25))).max(1.0f64.min(average * 5.0));
    let exponent = 0.4 * (1.0 + (1.0 - clamp(11.112 * (last_exposure - 0.01), 0.0, 1.0)));
    let mut value = 0.4 / (0.5 / 0.35f64).max((average * 0.5).max(0.0).powf(exponent) * (4.0 + clamp(2.5 * (minimum - 0.1), 0.0, 1.0)));
    value *= 1.0 + 0.34 * (1.0 - clamp(0.8 * minimum, 0.0, 1.0)) * clamp(2.0 * (average - 0.1), 0.0, 1.0);
    CbeTarget { value: clamp(value * 0.82, 0.0415, 0.35), maximum }
}

#[derive(Clone, Copy, Debug)]
pub struct ExposureEnvironment {
    pub ambient_luminance: f64,
    pub up_visibility: f64,
    pub tunnel: f64,
    pub interior: bool,
}

pub struct NightExposure {
    pub value: f64,
    pub target: f64,
    measured: Option<f64>,
    cube: Option<CubeSensor>,
    hybrid: HybridState,
    yebis: f64,
    cbe: f64,
    ae_max: f64,
    pub environment: ExposureEnvironment,
}

impl NightExposure {
    pub fn new() -> Self {
        Self {
            value: 0.2,
            target: 0.2,
            measured: None,
            cube: None,
            hybrid: HybridState { maximum_exposure: 0.2, static_mix: 1.0 },
            yebis: 0.2,
            cbe: 0.2,
            ae_max: 0.35,
            environment: ExposureEnvironment { ambient_luminance: 0.0, up_visibility: 1.0, tunnel: 0.0, interior: true },
        }
    }

    pub fn measure(&mut self, luma: f64) {
        if luma.is_finite() && luma > 0.0 {
            self.measured = Some(luma);
        }
    }

    pub fn measure_cube(&mut self, average: f64, minimum: f64, maximum: f64) {
        if average.is_finite() && minimum.is_finite() && maximum.is_finite() && average > 0.0 {
            self.cube = Some(CubeSensor { average, minimum, maximum });
        }
    }

    pub fn update(&mut self, dt: f64) -> f64 {
        let dt = clamp(dt, 0.0, 0.05);
        let env = self.environment;
        let raw_yebis = match self.measured {
            None => 0.2,
            Some(m) => (0.018 / m).max(0.001),
        };
        let cbe_result = match self.cube {
            Some(c) => pure_cbe_target(&c, self.value, env.up_visibility),
            None => CbeTarget { value: 0.2, maximum: 1.0 },
        };
        let cbe_rate = if cbe_result.value > self.cbe { (if self.cbe > 0.5 { 0.025 } else { 0.1 }) * 4.375 } else { 2.75 };
        self.cbe += (cbe_result.value - self.cbe) * 1.0f64.min(dt * cbe_rate);
        self.ae_max += (self.hybrid.maximum_exposure.max(0.5 / 0.25f64.max(cbe_result.maximum * 5.0)) - self.ae_max) * dt;
        let yebis_target = clamp(raw_yebis, 0.0275, 0.0275f64.max(self.ae_max));
        let yebis_rate = if yebis_target > self.yebis { 4.375 } else { 2.75 };
        self.yebis += (yebis_target - self.yebis) * 1.0f64.min(dt * yebis_rate);
        let cbe_exposure = clamp(self.cbe * 1.4 * if env.interior { 1.175 } else { 1.0 }, 0.0415, 0.35);
        self.value = pure_hybrid_step(
            &mut self.hybrid,
            &HybridInput {
                raw_yebis_exposure: raw_yebis,
                yebis_exposure: self.yebis,
                cbe_exposure,
                ambient_luminance: env.ambient_luminance,
                tunnel: env.tunnel,
                track_tunnel_helper: 0.0,
            },
            dt,
        );
        self.target = self.hybrid.maximum_exposure;
        self.value
    }

    pub fn hdr_scale(&self) -> f64 {
        self.value * (0.95 / 0.2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn fixture() -> Value {
        serde_json::from_str(include_str!("../tests/fixtures/world_env.json")).unwrap()
    }

    fn close(a: f64, b: f64, what: &str) {
        let tol = 1e-9 * (1.0 + b.abs());
        assert!((a - b).abs() <= tol, "{what}: rust {a} != js {b}");
    }

    #[test]
    fn day_cycle_matches_reference() {
        for c in fixture()["cycles"].as_array().unwrap() {
            let m = c["m"].as_f64().unwrap();
            let r = get_day_cycle(m);
            close(r.solar_elevation, c["solarElevation"].as_f64().unwrap(), "solarElevation");
            for i in 0..3 {
                close(r.sun_direction[i], c["sunDirection"][i].as_f64().unwrap(), "sun");
                close(r.moon_direction[i], c["moonDirection"][i].as_f64().unwrap(), "moon");
            }
            close(r.daylight, c["daylight"].as_f64().unwrap(), "daylight");
            close(r.sun_visibility, c["sunVisibility"].as_f64().unwrap(), "sunVis");
            close(r.moon_visibility, c["moonVisibility"].as_f64().unwrap(), "moonVis");
            close(r.twilight, c["twilight"].as_f64().unwrap(), "twilight");
        }
    }

    #[test]
    fn night_parameters_match_reference() {
        for c in fixture()["params"].as_array().unwrap() {
            let e = c["e"].as_f64().unwrap();
            let p = pure_night_parameters(e, c["interior"].as_bool().unwrap(), c["tunnel"].as_f64().unwrap());
            let lut = exposure_lut(e);
            for j in 0..7 {
                close(lut[j], c["lut"][j].as_f64().unwrap(), "lut");
            }
            let j = &c["p"];
            for (k, v) in [
                ("P", p.p), ("a", p.a), ("m", p.m), ("l", p.l), ("c", p.c), ("b", p.b), ("gain", p.gain), ("agx_mix", p.agx_mix),
                ("agx_mix_exp", p.agx_mix_exp), ("agx_slope", p.agx_slope), ("agx_power", p.agx_power), ("agx_sat", p.agx_sat),
                ("agx_sat_dependency", p.agx_sat_dependency), ("gamma", p.gamma), ("contrast", p.contrast),
                ("lumaSaturation", p.luma_saturation), ("lumaThreshold", p.luma_threshold), ("glareThreshold", p.glare_threshold),
                ("cloudBrightness", p.cloud_brightness), ("cloudContrast", p.cloud_contrast), ("farFogExponent", p.far_fog_exponent),
                ("ambientLevel", p.ambient_level),
            ] {
                close(v, j[k].as_f64().unwrap(), k);
            }
        }
    }

    #[test]
    fn night_exposure_trajectory_matches_reference() {
        let f = fixture();
        let mut ne = NightExposure::new();
        ne.environment = ExposureEnvironment { ambient_luminance: 0.05, up_visibility: 1.0, tunnel: 0.0, interior: true };
        for (i, expected) in f["traj"].as_array().unwrap().iter().enumerate() {
            if i % 50 == 0 {
                ne.measure(0.03 + 0.01 * (i as f64).sin());
                ne.measure_cube(0.02 + 0.01 * (i % 3) as f64, 0.005, 0.08);
            }
            close(ne.update(1.0 / 60.0), expected.as_f64().unwrap(), "exposure");
        }
    }
}
