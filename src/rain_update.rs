//! Referans src/world-environment.js: WorldEnvironment.updateRain, src/rain-occlusion.js GlassRainCover ve
//! rain-haze.js'in sayısal kısmı. Işın sorguları geri çağrıyla (Probe) yapılır; sıra JS ile aynıdır.
//! Sayısal eşleşme: tests/fixtures/rain_update.json.

use crate::csp_rain::{csp_rain_haze_intensity, csp_rain_strength, fog, pure_rain_haze_intensity, pure_snow_rain_state, RainWind, SnowRainInput};
use crate::weather_presets::WeatherPreset;
use crate::world_env_update::BrowserWeather;

fn clamp(v: f64, a: f64, b: f64) -> f64 {
    v.max(a).min(b)
}
fn nan0(v: f64) -> f64 {
    if v.is_nan() { 0.0 } else { v }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ProbeKind {
    /// core.track_ray_distance: (ox,oy,oz,dx,dy,dz,max); sonlu mesafe → true
    RainEyeTrack,
    RoadTrack,
    /// map.renderRayBlocked(origin, direction, 38) === true
    CoverSlantRender,
    CoverVerticalRender,
    GlassRender { slot: usize, slant: bool },
    GlassTrack { slot: usize, slant: bool },
}

#[derive(Clone, Copy, Debug)]
pub struct Probe {
    pub kind: ProbeKind,
    pub args: [f64; 7],
}

pub struct RainInput<'a> {
    pub dt: f64,
    pub time: f64,
    pub position: Option<[f64; 3]>,
    pub speed: f64,
    pub eye: [f64; 3],
    pub browser: BrowserWeather,
    pub core_ray: bool,
    pub render_ray: bool,
    pub glass_id: u64,
    pub glass_panes: usize,
    /// Her cam bölmesinin dünya konumu (pane.source.localToWorld(sourceCenter)); uzunluk glass_panes.
    pub glass_origins: &'a [[f64; 3]],
    pub contacts: Option<[f64; 16]>,
    pub probe: &'a mut dyn FnMut(Probe) -> bool,
}

#[derive(Clone, Debug, Default)]
pub struct RainWeatherState {
    pub rain: f64,
    pub snow: f64,
    pub snow_size: f64,
    pub snow_rain_mix: f64,
    pub ash: f64,
    pub ash_size: f64,
}

#[derive(Clone, Debug, Default)]
pub struct RainAudio {
    pub rain: f64,
    pub thunder: f64,
    pub clouds_density: f64,
    pub exposure: f64,
    pub wet_road: f64,
}

#[derive(Clone, Debug, Default)]
pub struct RainOut {
    pub source_direction: [f64; 3],
    pub exposure: Vec<f64>,
    pub splash: f64,
    pub drop_multiplier: f64,
    pub weather_state: RainWeatherState,
    pub rain_strength: f64,
    pub local_rain: f64,
    pub rain_exposure: f64,
    pub road_wet_exposure: f64,
    pub wet: f64,
    pub water: f64,
    /// core.drive_water(wet*wetRoad, depth*wetRoad, speed)
    pub drive_water: Option<(f64, f64, f64)>,
    pub audio: RainAudio,
    pub haze_intensity: f64,
    pub haze_distance: f64,
    pub haze_wind: [f64; 3],
    pub wind_velocity: [f64; 3],
    pub wind_incoming: [f64; 3],
}

pub struct RainUpdate {
    pub wind: RainWind,
    pub rain_exposure: f64,
    last_position: Option<[f64; 3]>,
    next_rain_probe: f64,
    rain_exposed: Option<bool>,
    road_exposed: Option<bool>,
    last_cover_probe: Option<f64>,
    cover_turn: bool,
    cover_slant: Option<bool>,
    cover_vertical: Option<bool>,
    road_wet_exposure: Option<f64>,
    had_wet_road: bool,
    haze_wind: [f64; 3],
    // GlassRainCover
    glass_id: Option<u64>,
    glass_cover: Vec<(Option<bool>, Option<bool>)>,
    glass_index: usize,
    glass_next_probe: f64,
    exposure: Vec<f64>,
}

impl RainUpdate {
    pub fn new() -> Self {
        Self {
            wind: RainWind::new(),
            rain_exposure: 1.0,
            last_position: None,
            next_rain_probe: 0.0,
            rain_exposed: None,
            road_exposed: None,
            last_cover_probe: None,
            cover_turn: false,
            cover_slant: None,
            cover_vertical: None,
            road_wet_exposure: None,
            had_wet_road: false,
            haze_wind: [0.0; 3],
            glass_id: None,
            glass_cover: Vec::new(),
            glass_index: 0,
            glass_next_probe: 0.0,
            exposure: Vec::new(),
        }
    }

    pub fn update(&mut self, w: &WeatherPreset, inp: &mut RainInput) -> RainOut {
        let dt = inp.dt;
        let time = inp.time;
        let wind_kph = clamp(nan0(inp.browser.wind.unwrap_or(w.wind)), 0.0, 200.0);
        let wind_degrees = nan0(inp.browser.wind_direction.unwrap_or(w.wind_direction));
        self.wind.set(wind_kph, wind_degrees);
        let rv = self.wind.velocity;
        let inc = self.wind.incoming;

        let (dx, dz) = match (inp.position, self.last_position) {
            (Some(p), Some(l)) => (l[0] - p[0], l[2] - p[2]),
            _ => (0.0, 0.0),
        };
        let moving = dt > 0.0 && dx.hypot(dz) < 120.0 * dt;
        let (vx, vz) = if moving { (dx / dt, dz / dt) } else { (0.0, 0.0) };
        self.last_position = inp.position;
        let d = [vx - rv[0], -rv[1], vz - rv[2]];
        let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        let l = if l == 0.0 { 1.0 } else { l };
        let source_direction = [d[0] / l, d[1] / l, d[2] / l];

        let particles_enabled = inp.browser.use_weather_particles != Some(false);
        let planner_wind = inp.browser.wind.unwrap_or(w.wind);
        let temperature = {
            let t = w.temp_air;
            if nan0(w.rain) > 0.0 { t.max(10.0) } else { t }
        };
        let snow = if w.is_pure {
            let s = pure_snow_rain_state(&SnowRainInput {
                rain: w.rain, snow: w.snow, snow_size: w.snow_size, snow_rain_mix: w.snow_rain_mix, ash: w.ash, ash_size: w.ash_size,
                temperature, wind_kph: planner_wind, size_scale: inp.browser.snow_size_scale.or(w.snow_size_scale).unwrap_or(1.0),
                ash_size_scale: inp.browser.ash_size_scale.or(w.ash_size_scale).unwrap_or(1.0), enabled: particles_enabled,
            });
            (s.amount, s.size, s.mix, s.ash, s.ash_size, s.rain, s.windscreen_drops)
        } else {
            (
                if particles_enabled { clamp(nan0(w.snow), 0.0, 1.0) } else { 0.0 },
                if particles_enabled { nan0(w.snow_size).max(0.0) } else { 0.0 },
                0.0,
                if particles_enabled { nan0(w.ash).max(0.0) } else { 0.0 },
                if particles_enabled { nan0(w.ash_size).max(0.0) } else { 0.0 },
                nan0(w.rain).max(0.0),
                1.0,
            )
        };
        let effective_rain = snow.5;
        let drop_multiplier = snow.6;
        let weather_state = RainWeatherState { rain: effective_rain, snow: snow.0, snow_size: snow.1, snow_rain_mix: snow.2, ash: snow.3, ash_size: snow.4 };

        if effective_rain > 0.001 && time >= self.next_rain_probe {
            self.next_rain_probe = time + 0.1;
            let eye = inp.eye;
            let (rain_exposed, road_exposed) = match inp.position {
                Some(p) if inp.core_ray => {
                    let a = (inp.probe)(Probe { kind: ProbeKind::RainEyeTrack, args: [p[0] - eye[0], eye[1], p[2] - eye[2], inc[0], inc[1], inc[2], 14.0] });
                    let b = (inp.probe)(Probe { kind: ProbeKind::RoadTrack, args: [p[0], p[1] + 0.75, p[2], inc[0], inc[1], inc[2], 38.0] });
                    (!a, !b)
                }
                _ => (true, true),
            };
            self.rain_exposed = Some(rain_exposed);
            self.road_exposed = Some(road_exposed);
            let stale = time - self.last_cover_probe.unwrap_or(-9.0) > 0.35;
            self.last_cover_probe = Some(time);
            self.cover_turn = !self.cover_turn;
            if stale || self.cover_turn {
                let blocked = inp.render_ray && (inp.probe)(Probe { kind: ProbeKind::CoverSlantRender, args: [eye[0], eye[1], eye[2], source_direction[0], source_direction[1], source_direction[2], 38.0] });
                self.cover_slant = Some(blocked);
            }
            if stale || !self.cover_turn {
                let blocked = inp.render_ray && (inp.probe)(Probe { kind: ProbeKind::CoverVerticalRender, args: [eye[0], eye[1], eye[2], 0.0, 1.0, 0.0, 38.0] });
                self.cover_vertical = Some(blocked);
            }
            if self.cover_slant == Some(true) || self.cover_vertical == Some(true) {
                self.rain_exposed = Some(false);
                self.road_exposed = Some(false);
            }
        }
        self.glass_cover_update(time, effective_rain, inp, inc);

        let exposed = self.rain_exposed != Some(false);
        let blend = 1.0 - (-dt * 14.0).exp();
        self.rain_exposure += (if exposed { 1.0 } else { 0.0 } - self.rain_exposure) * blend;
        let rain_strength = effective_rain;

        // rainHaze.update
        let speed_ms = nan0(inp.browser.wind.unwrap_or(f64::NAN)).max(0.0) / 3.6;
        let direction = nan0(inp.browser.wind_direction.unwrap_or(f64::NAN)) * std::f64::consts::PI / 180.0;
        let (hw_x, hw_z) = (direction.sin() * speed_ms, direction.cos() * speed_ms);
        self.haze_wind[0] = (self.haze_wind[0] - hw_x * dt) % (100.0 / 0.075);
        self.haze_wind[1] = (self.haze_wind[1] + 15.0 * dt) % (200.0 / 0.075);
        self.haze_wind[2] = (self.haze_wind[2] - hw_z * dt) % (100.0 / 0.075);
        let fw = fog::Weather { fog: w.fog, pure_lcs: w.is_pure, pollution: w.pollution, humidity: w.humidity, mist: w.mist, clear: w.clear, badness: w.badness };
        let final_fog = fog::pure_lcs_fog(&fw);
        let haze_intensity = if w.is_pure {
            pure_rain_haze_intensity(effective_rain, inp.browser.wind.unwrap_or(w.wind), 1.0)
        } else {
            csp_rain_haze_intensity(effective_rain, final_fog, w.thunder)
        };
        let haze_distance = 1.0 / (120.0 - 60.0 * haze_intensity.min(1.0));

        let local_rain = csp_rain_strength(effective_rain) * self.rain_exposure;
        let wet = clamp(nan0(w.wet), 0.0, 1.0);
        let depth = clamp(nan0(w.water), 0.0, 1.0);
        let prev = self.road_wet_exposure.unwrap_or(1.0);
        let target = if self.road_exposed == Some(false) { 0.0 } else { 1.0 };
        let wet_road = prev + (target - prev) * (1.0 - (-dt * 10.0).exp());
        self.road_wet_exposure = Some(wet_road);
        let drive_water = if wet > 0.001 || self.had_wet_road { Some((wet * wet_road, depth * wet_road, inp.speed)) } else { None };
        self.had_wet_road = wet > 0.001;
        let audio = RainAudio { rain: effective_rain, thunder: w.thunder, clouds_density: w.clouds_density, exposure: self.rain_exposure, wet_road: wet * wet_road };
        let tyre_water = match inp.contacts {
            Some(c) => c[0].max(c[5]).max(c[10]).max(c[15]),
            None => 0.0,
        };
        let speed = if inp.speed.is_finite() { inp.speed.abs() } else { 0.0 };
        let splash = 1.0f64.min(1.0f64.min(speed / 25.0) * tyre_water * 0.12);

        RainOut {
            source_direction,
            exposure: self.exposure.clone(),
            splash,
            drop_multiplier,
            weather_state,
            rain_strength,
            local_rain,
            rain_exposure: self.rain_exposure,
            road_wet_exposure: wet_road,
            wet,
            water: depth,
            drive_water,
            audio,
            haze_intensity,
            haze_distance,
            haze_wind: self.haze_wind,
            wind_velocity: self.wind.velocity,
            wind_incoming: self.wind.incoming,
        }
    }

    /// GlassRainCover.update (bir karede bir cam bölmesi)
    fn glass_cover_update(&mut self, time: f64, rain: f64, inp: &mut RainInput, inc: [f64; 3]) {
        let count = inp.glass_panes;
        if self.glass_id != Some(inp.glass_id) || rain <= 0.001 {
            self.glass_id = Some(inp.glass_id);
            self.glass_cover.clear();
            self.glass_index = 0;
            self.glass_next_probe = time;
            self.exposure.clear();
        }
        if rain <= 0.001 || count == 0 || time < self.glass_next_probe {
            return;
        }
        self.glass_next_probe = time + 1.0 / 60.0;
        let slot = self.glass_index % count;
        let slant = self.glass_index < count;
        self.glass_index = (self.glass_index + 1) % (count * 2);
        let direction = if slant { [-inc[0], inc[1], -inc[2]] } else { [0.0, 1.0, 0.0] };
        let origin = inp.glass_origins[slot];
        let mut covered = inp.render_ray && (inp.probe)(Probe { kind: ProbeKind::GlassRender { slot, slant }, args: [origin[0], origin[1], origin[2], direction[0], direction[1], direction[2], 38.0] });
        if !covered {
            if let (Some(p), true) = (inp.position, inp.core_ray) {
                covered = (inp.probe)(Probe {
                    kind: ProbeKind::GlassTrack { slot, slant },
                    args: [p[0] - origin[0], origin[1], p[2] - origin[2], -direction[0], direction[1], -direction[2], 38.0],
                });
            }
        }
        while self.glass_cover.len() <= slot {
            self.glass_cover.push((None, None));
        }
        let cell = &mut self.glass_cover[slot];
        if slant {
            cell.0 = Some(covered);
        } else {
            cell.1 = Some(covered);
        }
        let v = if cell.0 != Some(true) && cell.1 != Some(true) { 1.0 } else { 0.0 };
        while self.exposure.len() <= slot {
            self.exposure.push(f64::NAN);
        }
        self.exposure[slot] = v;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::weather_presets::Presets;
    use serde_json::Value;

    fn n(v: &Value) -> f64 {
        v.as_f64().unwrap()
    }
    fn near(a: f64, b: f64, what: &str, i: usize) {
        assert!((a - b).abs() <= 1e-9 * (1.0 + b.abs()), "kare {i} {what}: rust {a} != js {b}");
    }
    fn kind_name(k: ProbeKind) -> String {
        match k {
            ProbeKind::RainEyeTrack => "rainEye".into(),
            ProbeKind::RoadTrack => "road".into(),
            ProbeKind::CoverSlantRender => "coverSlant".into(),
            ProbeKind::CoverVerticalRender => "coverVertical".into(),
            ProbeKind::GlassRender { slot, slant } => format!("glassRender:{slot}:{}", slant as u8),
            ProbeKind::GlassTrack { slot, slant } => format!("glassTrack:{slot}:{}", slant as u8),
        }
    }

    #[test]
    fn update_rain_matches_reference() {
        let f: Value = serde_json::from_str(include_str!("../tests/fixtures/rain_update.json")).unwrap();
        let presets = Presets::load();
        let mut ru = RainUpdate::new();
        let panes = f["panes"].as_u64().unwrap() as usize;
        let mut probed = 0usize;
        for (i, fr) in f["frames"].as_array().unwrap().iter().enumerate() {
            let mut w = presets.get(fr["weather"].as_str().unwrap()).unwrap().clone();
            let set = |k: &str| fr["w"][k].as_f64().unwrap();
            w.rain = set("rain"); w.wet = set("wet"); w.water = set("water"); w.temp_air = set("tempAir"); w.snow = set("snow"); w.snow_size = set("snowSize");
            w.snow_rain_mix = set("snowRainMix"); w.ash = set("ash"); w.ash_size = set("ashSize"); w.wind = set("wind"); w.wind_direction = set("windDirection");
            w.humidity = set("humidity"); w.mist = set("mist"); w.fog = set("fog"); w.clear = set("clear"); w.pollution = set("pollution"); w.badness = set("badness");
            w.thunder = set("thunder"); w.clouds_density = set("cloudsDensity");
            w.is_pure = fr["isPure"].as_bool().unwrap();
            let rec = fr["probes"].as_array().unwrap();
            let mut idx = 0usize;
            let mut cb = |p: Probe| -> bool {
                let r = &rec[idx];
                assert_eq!(r[0].as_str().unwrap(), kind_name(p.kind), "kare {i} sorgu #{idx} türü");
                for k in 0..7 {
                    near(p.args[k], n(&r[2][k]), "probe arg", i);
                }
                idx += 1;
                r[1].as_bool().unwrap()
            };
            let pos = if fr["pos"].is_null() { None } else { Some([n(&fr["pos"][0]), n(&fr["pos"][1]), n(&fr["pos"][2])]) };
            let contacts = if fr["contacts"].is_null() {
                None
            } else {
                let mut c = [0.0; 16];
                for k in 0..16 {
                    c[k] = n(&fr["contacts"][k]);
                }
                Some(c)
            };
            let origins = vec![[n(&fr["eye"][0]), n(&fr["eye"][1]), n(&fr["eye"][2])]; panes];
            let mut input = RainInput {
                dt: n(&fr["dt"]), time: n(&fr["time"]), position: pos, speed: if fr["speedNaN"].as_bool().unwrap() { f64::NAN } else { n(&fr["speed"]) },
                eye: [n(&fr["eye"][0]), n(&fr["eye"][1]), n(&fr["eye"][2])],
                browser: BrowserWeather { wind: fr["bwind"].as_f64(), wind_direction: fr["bdir"].as_f64(), use_weather_particles: fr["usePart"].as_bool(), ..Default::default() },
                core_ray: fr["coreRay"].as_bool().unwrap(), render_ray: fr["renderRay"].as_bool().unwrap(),
                glass_id: 1, glass_panes: panes, glass_origins: &origins, contacts, probe: &mut cb,
            };
            let o = ru.update(&w, &mut input);
            probed += idx;
            assert_eq!(idx, rec.len(), "kare {i}: sorgu sayısı");
            let e = &fr["out"];
            for k in 0..3 {
                near(o.source_direction[k], n(&e["dir"][k]), "dir", i);
                near(o.wind_velocity[k], n(&e["vel"][k]), "vel", i);
                near(o.wind_incoming[k], n(&e["inc"][k]), "inc", i);
                near(o.haze_wind[k], n(&e["hazeWind"][k]), "hazeWind", i);
            }
            near(o.splash, n(&e["splash"]), "splash", i);
            near(o.drop_multiplier, n(&e["drop"]), "drop", i);
            near(o.weather_state.rain, n(&e["rs"]["rain"]), "rs.rain", i);
            near(o.weather_state.snow, n(&e["rs"]["snow"]), "rs.snow", i);
            near(o.weather_state.snow_size, n(&e["rs"]["snowSize"]), "rs.snowSize", i);
            near(o.weather_state.snow_rain_mix, n(&e["rs"]["snowRainMix"]), "rs.mix", i);
            near(o.weather_state.ash, n(&e["rs"]["ash"]), "rs.ash", i);
            near(o.weather_state.ash_size, n(&e["rs"]["ashSize"]), "rs.ashSize", i);
            near(o.rain_strength, n(&e["rainStrength"]), "rainStrength", i);
            near(o.local_rain, n(&e["localRain"]), "localRain", i);
            near(o.rain_exposure, n(&e["rainExposure"]), "rainExposure", i);
            near(o.road_wet_exposure, n(&e["roadWet"]), "roadWet", i);
            near(o.wet, n(&e["wet"]), "wet", i);
            near(o.water, n(&e["water"]), "water", i);
            match (&o.drive_water, e["drive"].is_null()) {
                (None, true) => {}
                (Some(d), false) => {
                    near(d.0, n(&e["drive"][0]), "drive0", i);
                    near(d.1, n(&e["drive"][1]), "drive1", i);
                    if fr["speedNaN"].as_bool().unwrap() { assert!(d.2.is_nan(), "kare {i}: drive hızı NaN olmalı"); } else { near(d.2, n(&e["drive"][2]), "drive2", i); }
                }
                _ => panic!("kare {i}: drive_water varlığı"),
            }
            near(o.audio.wet_road, n(&e["audio"]["wetRoad"]), "audio.wetRoad", i);
            near(o.audio.exposure, n(&e["audio"]["exposure"]), "audio.exposure", i);
            near(o.haze_intensity, n(&e["haze"]), "haze", i);
            near(o.haze_distance, n(&e["hazeDist"]), "hazeDist", i);
            let ex = e["glassExposure"].as_array().unwrap();
            assert_eq!(o.exposure.len(), ex.len(), "kare {i}: exposure uzunluğu");
            for (k, v) in ex.iter().enumerate() {
                if v.is_null() {
                    assert!(o.exposure[k].is_nan(), "kare {i} exposure[{k}] boş olmalı");
                } else {
                    near(o.exposure[k], n(v), "glassExposure", i);
                }
            }
        }
        assert!(probed > 100, "yeterli ışın sorgusu yapılmadı: {probed}");
    }
}
