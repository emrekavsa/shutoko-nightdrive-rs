//! Referans src/pure-weather-dynamics.js (Pure Planner weather_dynamic.lua portu), satır satır.
//! Sayısal eşleşme: tests/fixtures/pure_dynamics.json.

fn clamp(v: f64, a: f64, b: f64) -> f64 {
    v.max(a).min(b)
}
fn saturate(v: f64) -> f64 {
    clamp(v, 0.0, 1.0)
}
fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}
fn lerp_inv_sat(v: f64, a: f64, b: f64) -> f64 {
    saturate((v - a) / (b - a))
}
/// JS Math.sign: 0 → 0, NaN → NaN.
fn signed_pow(v: f64, p: f64) -> f64 {
    let s = if v == 0.0 { 0.0 } else { v.signum() };
    s * v.abs().powf(p)
}
fn temp_interpol(value: f64, base: f64, v1: f64, v2: f64) -> f64 {
    lerp(v1, v2, lerp_inv_sat(value, (base - 40.0).max(0.0), base + 40.0))
}

const NIGHT_LUT: [[f64; 2]; 8] = [[-90.0, 1.0], [-15.0, 1.0], [-9.0, 0.8], [-6.0, 0.5], [0.0, 0.2], [10.0, 0.1], [20.0, 0.0], [90.0, 0.0]];
fn night_factor(angle: f64) -> f64 {
    for i in 1..NIGHT_LUT.len() {
        let [a, av] = NIGHT_LUT[i - 1];
        let [b, bv] = NIGHT_LUT[i];
        if angle <= b {
            return lerp(av, bv, saturate((angle - a) / (b - a)));
        }
    }
    0.0
}
fn day_curve(angle: f64, power: f64) -> f64 {
    let distance = clamp((angle - 90.0).abs(), 0.0, 90.0);
    (distance * std::f64::consts::PI / 180.0).cos().powf(power)
}
fn source_day_intensity(dusk: f64, noon: f64, power: f64, angle: f64) -> f64 {
    lerp(dusk, noon, day_curve(angle, power))
}
fn less_extreme(priority: f64, add: f64) -> f64 {
    lerp(priority + add, priority, saturate((priority * 0.1).abs()))
}

#[derive(Clone, Copy, Debug)]
pub struct DynamicsOptions {
    pub reset_with_weather: bool,
    pub plan_time_dependent: bool,
    pub time_k: f64,
    pub wetness_dry_air_k: f64,
    pub wetness_dry_air_min: f64,
    pub wetness_dry_road_k: f64,
    pub wetness_dry_road_min: f64,
    pub wetness_dry_sun_k: f64,
    pub wetness_rain_k: f64,
    pub wetness_humidity_k: f64,
    pub fog_air_temp: f64,
    pub puddle_dry_k: f64,
    pub puddle_rain_k: f64,
    pub puddle_drain: f64,
}

impl Default for DynamicsOptions {
    fn default() -> Self {
        Self {
            reset_with_weather: true,
            plan_time_dependent: false,
            time_k: 1.0,
            wetness_dry_air_k: 2.0,
            wetness_dry_air_min: 10.0,
            wetness_dry_road_k: 2.0,
            wetness_dry_road_min: 15.0,
            wetness_dry_sun_k: 8.0,
            wetness_rain_k: 7.5,
            wetness_humidity_k: 0.25,
            fog_air_temp: 5.0,
            puddle_dry_k: 1.0,
            puddle_rain_k: 50.0,
            puddle_drain: 5.0,
        }
    }
}

/// Hedef hava durumunun dinamiklerin okuduğu alanları.
#[derive(Clone, Debug)]
pub struct DynamicsTarget {
    pub pure: bool,
    pub key: String,
    pub rain: f64,
    pub wet: f64,
    pub water: f64,
    pub humidity: f64,
    pub mist: f64,
    pub sun: f64,
    pub temp_air: f64,
    pub temp_road: f64,
    pub rain_probability: f64,
    pub rain_variance: f64,
    pub rain_amount_dynamic: bool,
    pub humidity_dynamic: bool,
    pub mist_dynamic: bool,
    pub rain_wetness_dynamic: bool,
    pub rain_water_dynamic: bool,
    pub temp_air_dynamic: bool,
    pub temp_road_dynamic: bool,
}

#[derive(Clone, Debug, Default)]
pub struct DynamicsState {
    initialized: bool,
    key: String,
    seed: u32,
    rain: f64,
    rain_target: f64,
    wet: f64,
    temp_wet: f64,
    wetting: f64,
    water: f64,
    humidity: f64,
    generated_humidity: f64,
    mist: f64,
    generated_fog: f64,
    average_humidity: f64,
    average_fog: f64,
    rain_clock: f64,
    variance_clock: f64,
    variance: f64,
    variance_target: f64,
    temp_inf_air: f64,
    temp_inf_road: f64,
    temp_air: Option<f64>,
    temp_road: Option<f64>,
    average_temp_air: f64,
    average_temp_road: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct DynamicsOutput {
    pub rain: f64,
    pub wet: f64,
    pub water: f64,
    pub humidity: f64,
    pub mist: f64,
    pub temp_air: f64,
    pub temp_road: f64,
}

fn seed_for(key: &str) -> u32 {
    let mut seed: u32 = 2166136261;
    for ch in key.encode_utf16() {
        seed ^= ch as u32;
        seed = seed.wrapping_mul(16777619);
    }
    if seed == 0 { 1 } else { seed }
}

fn random(state: &mut DynamicsState) -> f64 {
    let mut x = state.seed;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    state.seed = x;
    state.seed as f64 / 4294967296.0
}

fn reset_state(state: &mut DynamicsState, target: &DynamicsTarget, key: &str) {
    state.key = key.to_string();
    state.seed = seed_for(key);
    state.rain = target.rain;
    state.rain_target = state.rain;
    state.wet = target.wet;
    state.temp_wet = state.wet;
    state.wetting = 0.0;
    state.water = target.water;
    state.humidity = target.humidity;
    state.generated_humidity = state.humidity;
    state.mist = target.mist;
    state.generated_fog = state.mist;
    state.average_humidity = state.humidity;
    state.average_fog = state.mist;
    state.rain_clock = 60.0;
    state.variance_clock = 10.0;
    state.variance = 0.0;
    state.variance_target = 0.0;
    let ta = state.temp_air.filter(|v| v.is_finite()).unwrap_or(10.0);
    let tr = state.temp_road.filter(|v| v.is_finite()).unwrap_or(10.0);
    state.temp_air = Some(ta);
    state.temp_road = Some(tr);
    state.average_temp_air = ta;
    state.average_temp_road = tr;
}

/// updatePureWeatherDynamics. Pure LCS değilse None (çağıran hedefi olduğu gibi kullanır).
pub fn update_pure_weather_dynamics(
    state: &mut DynamicsState,
    weather: &DynamicsTarget,
    dt: f64,
    opts: &DynamicsOptions,
    time_multiplier: f64,
    sun_angle_degrees: f64,
) -> Option<DynamicsOutput> {
    if !weather.pure {
        return None;
    }
    let key = weather.key.as_str();
    if !state.initialized || (opts.reset_with_weather && state.key != key) {
        reset_state(state, weather, key);
        state.initialized = true;
    }
    let step = clamp(dt, 0.0, 0.1);
    let time_k = 0.001 * opts.time_k.max(0.0) * if opts.plan_time_dependent { time_multiplier.max(0.0) } else { 1.0 };
    state.rain_clock += step;
    state.variance_clock += step;
    if state.rain_clock > 60.0 {
        state.rain_clock = 0.0;
        let trigger = saturate(0.5 + random(state) * 0.5).powf(1.34);
        let probability = saturate(weather.rain_probability);
        let max_rain = weather.rain.max(0.0);
        state.rain_target = if trigger > 1.0 - probability {
            (if max_rain < 0.001 { probability * 0.1 } else { max_rain }) * (0.75 + random(state) * 0.25)
        } else {
            0.0
        };
    }
    if state.variance_clock > 10.0 {
        state.variance_clock = 0.0;
        state.variance_target = random(state);
    }
    let rain_step = saturate((4.0 / 60.0) * step);
    let variance_step = saturate((1.0 / 10.0) * step);
    state.rain = state.rain * (1.0 - rain_step) + state.rain_target * rain_step;
    state.variance = state.variance * (1.0 - variance_step) + state.variance_target * variance_step;
    let variance = saturate(weather.rain_variance);
    let rain = if weather.rain_amount_dynamic { state.rain * lerp(1.0, 0.5 + 0.5 * state.variance, variance) } else { weather.rain };

    let humidity_target = saturate(weather.humidity);
    let mist_target = saturate(weather.mist);
    if !weather.humidity_dynamic {
        state.humidity = humidity_target;
    }
    if !weather.mist_dynamic {
        state.mist = mist_target;
    }
    if !weather.rain_wetness_dynamic {
        state.wet = weather.wet;
    }
    if !weather.rain_water_dynamic {
        state.water = weather.water;
    }
    let manual_step = saturate(step);
    state.generated_humidity = state.generated_humidity * (1.0 - manual_step) + state.humidity * manual_step;
    state.generated_fog = state.generated_fog * (1.0 - manual_step) + state.mist * manual_step;
    state.average_humidity = humidity_target;
    state.average_fog = mist_target;
    let humidity = state.humidity;
    let angle = clamp(sun_angle_degrees, -90.0, 90.0);
    let night = night_factor(angle);
    let sun_raw = weather.sun;
    let sun = saturate(if sun_raw > 2.0 { sun_raw / 100.0 } else { sun_raw }) * (1.0 - state.mist).powf(0.67);
    let air_offset_raw = weather.temp_air;
    let road_offset_raw = weather.temp_road;
    let sun_influence_air = saturate(source_day_intensity(0.0, 1.35, 1.5, angle) - 0.25);
    let sun_influence_road = saturate(source_day_intensity(0.0, 1.25, 1.5, angle));
    let air_offset = lerp(air_offset_raw.min(0.0), air_offset_raw, sun_influence_air);
    let road_offset = lerp(road_offset_raw.min(0.0), road_offset_raw, sun_influence_road);
    let mut air_night = air_offset.max(0.0);
    let mut road_night = road_offset.max(0.0);
    air_night = lerp(air_offset.abs(), air_night.max(5.0), saturate(sun)) * night;
    road_night = lerp(road_offset.abs(), road_night.max(5.0), saturate(sun)) * night;
    let air_inf_target = (-5.0 * state.rain.max(0.0).powf(0.2) - 5.0 * state.wet.max(0.0).powf(0.1)) * 0.5;
    let temp_air = state.temp_air.unwrap_or(10.0);
    let temp_road = state.temp_road.unwrap_or(10.0);
    let water_temp_diff = (temp_road - temp_air) * 3.0;
    let road_inf_target = (-water_temp_diff * state.rain.max(0.0).powf(0.4)).min(-water_temp_diff * state.wet.max(0.0).powf(0.1));
    state.temp_inf_air += (air_inf_target - state.temp_inf_air) * saturate(0.1 * step);
    state.temp_inf_road += (road_inf_target - state.temp_inf_road) * saturate(0.2 * step);
    let air_mix = air_offset * (1.0 - 0.5 * night) + less_extreme(-air_night, state.temp_inf_air);
    let road_mix = road_offset * (1.0 - 0.5 * night) + less_extreme(-road_night, state.temp_inf_road)
        - (state.average_temp_road - state.average_temp_air) * night.max(sun * (1.0 - sun_influence_road));
    let air = clamp(state.average_temp_air + air_mix, 0.0, 45.0);
    let road = clamp(state.average_temp_road + road_mix, 0.0, 80.0);
    state.temp_air = Some(air);
    state.temp_road = Some(road);
    let drying_air = opts.wetness_dry_air_k * signed_pow(temp_interpol(air, opts.wetness_dry_air_min, -1.0, 2.0), 2.0);
    let drying_road = opts.wetness_dry_road_k * signed_pow(temp_interpol(road, opts.wetness_dry_road_min, -1.0, 6.0), 2.0);
    let drying_sun = opts.wetness_dry_sun_k * sun;
    let drying_force = (drying_air + drying_road + drying_sun).max(0.0);
    let drying_environment = (drying_air + drying_sun).max(0.0);
    let damper = (state.rain.max(0.0).powf(1.0) - state.temp_wet).max(0.0);
    state.wetting = -0.034 * drying_force
        + 10.0 * opts.wetness_rain_k * ((state.wetting.max(0.0) + 0.1).powf(0.1) * damper).max(0.0)
        + 10.0 * opts.wetness_humidity_k * (humidity - 0.4) * temp_interpol(air, opts.wetness_dry_air_min, 1.0, -1.0) * damper;
    state.temp_wet += state.wetting * step * time_k;
    let puddle_drain = opts.puddle_drain * temp_interpol(road, opts.wetness_dry_road_min, 0.0, 3.0);
    if state.wetting > 0.0 {
        state.water = saturate(state.water + step * time_k * (opts.puddle_rain_k * state.rain * ((state.wet - 0.0085) * 50.0) - puddle_drain));
    } else if state.wetting < 0.0 {
        state.water = clamp(state.water + 0.1 * step * time_k * (opts.puddle_dry_k - puddle_drain), 0.0, 1.0);
    }
    let final_wet = state.temp_wet.max(0.0);
    let damp = 100.0 * time_k * step * 1.0f64.min((1.0 - 100.0 * state.wet).abs() + 0.05);
    state.wet = saturate(state.wet * (1.0 - damp) + final_wet * damp);

    let fast = -state.wetting - 0.01;
    let mut fast_humidity = fast;
    let mut fast_mist = fast;
    if fast < 0.0 {
        fast_humidity = (fast_humidity * (1.0 - state.wet.powi(3)) * (1.0 - humidity) * lerp_inv_sat(state.generated_humidity, 85.0, 0.0)).abs();
        fast_mist = (fast_mist * (1.0 - state.wet.powi(3)) * 0.2 * (1.0 - state.mist) * lerp_inv_sat(state.generated_humidity, 85.0, 0.0)).abs();
    }
    let humidity_raise = (fast_humidity * (drying_environment - 0.13).max(0.0).powi(3) * state.wet * (1.0 - humidity)).max(0.0);
    let humidity_fall = 10.0 * (humidity - state.average_humidity.min(state.average_humidity * 2.0 - 0.3));
    state.generated_humidity = humidity + (humidity_raise - humidity_fall) * step * time_k;
    state.humidity = clamp(state.generated_humidity, 0.0, 1.0);
    let fog_raise = ((fast_mist * state.wet * ((state.humidity * 2.0).max(0.0).powi(2) - 2.0) * (1.0 - state.mist) * (temp_interpol(air, 0.0, -1.0, 1.0).abs() + 0.5) * 10.0).max(0.0)
        + temp_interpol(air, opts.fog_air_temp, 4.0, -12.0).max(0.0) * state.humidity.powi(2))
        * 3.0
        * (state.mist - state.average_fog).abs().sqrt();
    let fog_fall = 5.0 * (state.mist - state.average_fog.min(state.average_fog * 2.0 - 0.3));
    state.generated_fog = saturate(state.generated_fog + (fog_raise - fog_fall) * step * time_k);
    state.mist = if state.generated_fog < 0.001 { 0.0 } else { state.generated_fog };
    Some(DynamicsOutput {
        rain,
        wet: if weather.rain_wetness_dynamic { state.wet } else { weather.wet },
        water: if weather.rain_water_dynamic { state.water } else { weather.water },
        humidity: if weather.humidity_dynamic { state.humidity } else { humidity_target },
        mist: if weather.mist_dynamic { state.mist } else { mist_target },
        temp_air: if weather.temp_air_dynamic { air } else { weather.temp_air },
        temp_road: if weather.temp_road_dynamic { road } else { weather.temp_road },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn close(a: f64, b: f64, what: &str, i: usize) {
        let tol = 1e-9 * (1.0 + b.abs());
        assert!((a - b).abs() <= tol, "step {i} {what}: rust {a} != js {b}");
    }

    #[test]
    fn dynamics_match_reference() {
        let f: Value = serde_json::from_str(include_str!("../tests/fixtures/pure_dynamics.json")).unwrap();
        let mut state = DynamicsState::default();
        let opts = DynamicsOptions::default();
        let targets: Vec<DynamicsTarget> = f["targets"].as_array().unwrap().iter().map(|t| {
            let g = |k: &str| t[k].as_f64().unwrap();
            let b = |k: &str| t[k].as_bool().unwrap();
            DynamicsTarget {
                pure: true,
                key: t["key"].as_str().unwrap().to_string(),
                rain: g("rain"), wet: g("wet"), water: g("water"), humidity: g("humidity"), mist: g("mist"), sun: g("sun"),
                temp_air: g("tempAir"), temp_road: g("tempRoad"), rain_probability: g("rainProbability"), rain_variance: g("rainVariance"),
                rain_amount_dynamic: b("rainAmountDynamic"), humidity_dynamic: b("humidityDynamic"), mist_dynamic: b("mistDynamic"),
                rain_wetness_dynamic: b("rainWetnessDynamic"), rain_water_dynamic: b("rainWaterDynamic"),
                temp_air_dynamic: b("tempAirDynamic"), temp_road_dynamic: b("tempRoadDynamic"),
            }
        }).collect();
        for (i, s) in f["steps"].as_array().unwrap().iter().enumerate() {
            let v = |k: usize| s[k].as_f64().unwrap();
            let o = update_pure_weather_dynamics(&mut state, &targets[s[0].as_u64().unwrap() as usize], v(1), &opts, 1.0, v(2)).unwrap();
            close(o.rain, v(3), "rain", i);
            close(o.wet, v(4), "wet", i);
            close(o.water, v(5), "water", i);
            close(o.humidity, v(6), "humidity", i);
            close(o.mist, v(7), "mist", i);
            close(o.temp_air, v(8), "tempAir", i);
            close(o.temp_road, v(9), "tempRoad", i);
        }
    }
}
