//! WorldEnvironment'ın Rust uygulamasını tarayıcı kabuğuna açar (JS WorldEnvironment yerine).
//! Hesap: world_env_update.rs + rain_update.rs (referans JS ile 1e-9 doğrulanmış). Canlı kare doğrudan Rust motoruna aktarılır.

use crate::pure_dynamics::DynamicsOptions;
use crate::rain_update::{Probe, RainInput, RainOut, RainUpdate};
use crate::weather_presets::{Presets, WeatherPreset};
use crate::world_env::get_day_cycle;
use crate::world_env_update::*;
use serde_json::{json, Value};
use wasm_bindgen::prelude::*;

fn num(v: &Value, k: &str) -> Option<f64> {
    v.get(k).and_then(|x| x.as_f64())
}
fn flag(v: &Value, k: &str) -> Option<bool> {
    v.get(k).and_then(|x| x.as_bool())
}
fn col(v: &Value) -> Color {
    [v[0].as_f64().unwrap_or(0.0), v[1].as_f64().unwrap_or(0.0), v[2].as_f64().unwrap_or(0.0)]
}
fn arr3(v: Option<&Value>) -> Option<[f64; 3]> {
    let a = v?.as_array()?;
    if a.len() != 3 {
        return None;
    }
    let c = [a[0].as_f64()?, a[1].as_f64()?, a[2].as_f64()?];
    Some(c)
}

fn weather_json(w: &WeatherPreset) -> Value {
    json!({
        "sourceType": w.source_type, "profileId": w.profile_id, "family": w.family, "isPure": w.is_pure,
        "rain": w.rain, "wet": w.wet, "water": w.water, "rainProbability": w.rain_probability, "rainVariance": w.rain_variance,
        "wind": w.wind, "windDirection": w.wind_direction, "humidity": w.humidity, "mist": w.mist, "sun": w.sun, "tempAir": w.temp_air, "tempRoad": w.temp_road,
        "coverage": w.coverage, "clouds": w.clouds, "cloudBright": w.cloud_bright, "star": w.star, "pollution": w.pollution, "nebula": w.nebula,
        "fog": w.fog, "clear": w.clear, "cloudsDensity": w.clouds_density, "saturation": w.saturation, "thunder": w.thunder, "overcast": w.overcast,
        "badness": w.badness, "snow": w.snow, "snowSize": w.snow_size, "snowRainMix": w.snow_rain_mix, "ash": w.ash, "ashSize": w.ash_size,
        "tint": w.tint, "pollutionTint": w.pollution_tint, "ambientMod": w.ambient_mod, "rainFog": w.rain_fog,
    })
}

fn cycle_json(c: &crate::world_env::DayCycle) -> Value {
    json!({
        "timeOfDay": c.time_of_day, "solarElevation": c.solar_elevation, "sunDirection": c.sun_direction, "moonDirection": c.moon_direction,
        "daylight": c.daylight, "sunVisibility": c.sun_visibility, "moonVisibility": c.moon_visibility, "twilight": c.twilight,
    })
}

fn parameters_json(p: &crate::world_env::NightParameters) -> Value {
    json!({
        "P": p.p, "a": p.a, "m": p.m, "l": p.l, "c": p.c, "b": p.b, "gain": p.gain, "agx_mix": p.agx_mix, "agx_mix_exp": p.agx_mix_exp,
        "agx_slope": p.agx_slope, "agx_power": p.agx_power, "agx_sat": p.agx_sat, "agx_sat_dependency": p.agx_sat_dependency, "gamma": p.gamma,
        "contrast": p.contrast, "lumaSaturation": p.luma_saturation, "lumaThreshold": p.luma_threshold, "glareThreshold": p.glare_threshold,
        "cloudBrightness": p.cloud_brightness, "cloudContrast": p.cloud_contrast, "farFogExponent": p.far_fog_exponent, "ambientLevel": p.ambient_level,
    })
}

fn rain_json(r: &RainOut) -> Value {
    json!({
        "sourceDirection": r.source_direction, "exposure": r.exposure.iter().map(|v| if v.is_nan() { Value::Null } else { json!(v) }).collect::<Vec<_>>(),
        "splash": r.splash, "dropMultiplier": r.drop_multiplier,
        "weatherState": { "rain": r.weather_state.rain, "snow": r.weather_state.snow, "snowSize": r.weather_state.snow_size,
            "snowRainMix": r.weather_state.snow_rain_mix, "ash": r.weather_state.ash, "ashSize": r.weather_state.ash_size },
        "rainStrength": r.rain_strength, "localRain": r.local_rain, "rainExposure": r.rain_exposure, "roadWetExposure": r.road_wet_exposure,
        "wet": r.wet, "water": r.water,
        "driveWater": r.drive_water.map(|d| json!([d.0, d.1, if d.2.is_finite() { json!(d.2) } else { Value::Null }])),
        "audio": { "rain": r.audio.rain, "thunder": r.audio.thunder, "cloudsDensity": r.audio.clouds_density, "exposure": r.audio.exposure, "wetRoad": r.audio.wet_road },
        "hazeIntensity": r.haze_intensity, "hazeDistance": r.haze_distance, "hazeWind": r.haze_wind,
        "windVelocity": r.wind_velocity, "windIncoming": r.wind_incoming,
    })
}

#[wasm_bindgen]
pub struct WorldEnv {
    presets: Presets,
    env: WorldEnvUpdate,
    rain: RainUpdate,
    pp: PpFilterInput,
    frame: Option<(FrameOut, RainOut)>,
    clouds: crate::cloud_field::CloudField,
    car_light: crate::car_lightmap::CarLightmap,
    names: Option<[String; 3]>,
}

#[wasm_bindgen]
impl WorldEnv {
    /// init: {star, pollutionTint:[r,g,b], moonMie:[r,g,b], ambientIntensity, ambientColor:[r,g,b], baseCloudTint:[r,g,b]}
    #[wasm_bindgen(constructor)]
    pub fn new(init_json: &str) -> WorldEnv {
        let init: Value = serde_json::from_str(init_json).unwrap_or(Value::Null);
        let presets = Presets::load();
        let clear = presets.get("clear").expect("clear preset").clone();
        let env = WorldEnvUpdate::new(
            clear,
            &SkyInit {
                star_brightness: num(&init, "star").unwrap_or(0.012),
                pollution_tint: arr3(init.get("pollutionTint")).unwrap_or([0.0; 3]),
                moon_mie: arr3(init.get("moonMie")).unwrap_or([1.0; 3]),
                ambient_intensity: num(&init, "ambientIntensity").unwrap_or(0.4),
                ambient_color: arr3(init.get("ambientColor")).unwrap_or([0.5; 3]),
            },
        );
        let pp = PpFilterInput { base_curve: Vec::new(), base_cloud_tint: arr3(init.get("baseCloudTint")).unwrap_or([1.0; 3]) };
        WorldEnv { presets, env, rain: RainUpdate::new(), pp, frame: None,
            clouds: crate::cloud_field::CloudField::new(crate::cloud_field::DEFAULT_SEED),
            car_light: crate::car_lightmap::CarLightmap::new(), names: None }
    }

    /// setWeather(name, overrides). Bilinmeyen isimde false döner (hedef değişmez).
    pub fn set_weather(&mut self, name: &str, overrides_json: &str) -> bool {
        let Some(preset) = self.presets.get(name).cloned() else { return false };
        let o: Value = if overrides_json.is_empty() { Value::Null } else { serde_json::from_str(overrides_json).unwrap_or(Value::Null) };
        if o.is_null() {
            self.env.set_weather(&preset, None);
            return true;
        }
        let mut ov = WeatherOverrides::default();
        for key in [
            "rain", "wet", "water", "cloudsDensity", "thunder", "rainFog", "coverage", "clouds", "cloudBright", "star", "pollution", "nebula", "fog", "clear",
            "overcast", "badness", "snow", "snowSize", "snowRainMix", "ash", "ashSize", "ambientMod", "saturation", "tempAir", "tempRoad", "wind",
            "windDirection", "snowSizeScale", "ashSizeScale",
        ] {
            if let Some(v) = num(&o, key) {
                ov.numbers.push((key.to_string(), v));
            }
        }
        ov.tint = arr3(o.get("tint"));
        ov.pollution_tint = arr3(o.get("pollutionTint"));
        ov.pure_family = o.get("pureFamily").and_then(|v| v.as_str()).map(|s| s.to_string());
        ov.source_family = o.get("sourceFamily").and_then(|v| v.as_str()).map(|s| s.to_string());
        self.env.set_weather(&preset, Some(&ov));
        true
    }

    /// browserOverrides (eksik alan → referansın `?? 1` / `!== false` varsayılanı)
    pub fn set_overrides(&mut self, json_str: &str) {
        let o: Value = serde_json::from_str(json_str).unwrap_or(Value::Null);
        let d = BrowserOverrides::default();
        self.env.overrides = BrowserOverrides {
            ambient: num(&o, "ambient").unwrap_or(d.ambient),
            sun: num(&o, "sun").unwrap_or(d.sun),
            fog: num(&o, "fog").unwrap_or(d.fog),
            cloud_density: num(&o, "cloudDensity").unwrap_or(d.cloud_density),
            cloud_brightness: num(&o, "cloudBrightness").unwrap_or(d.cloud_brightness),
            stars: num(&o, "stars").unwrap_or(d.stars),
            tunnel_sunlight_dimmer: flag(&o, "tunnelSunlightDimmer") != Some(false),
            tunnel_ambient_dimmer: flag(&o, "tunnelAmbientDimmer") != Some(false),
            tunnel_fog_dimmer: flag(&o, "tunnelFogDimmer") != Some(false),
            emissive_adaption: flag(&o, "emissiveAdaption") != Some(false),
            cloud_shadow_strength: num(&o, "cloudShadowStrength").unwrap_or(d.cloud_shadow_strength),
        };
    }

    /// browserWeatherData (pure-apps weatherProfile + parçacık ayarları)
    pub fn set_browser(&mut self, json_str: &str) {
        let o: Value = serde_json::from_str(json_str).unwrap_or(Value::Null);
        self.env.browser = BrowserWeather {
            wind: num(&o, "wind"), wind_direction: num(&o, "windDirection"), rain: num(&o, "rain"), wet: num(&o, "wet"), water: num(&o, "water"),
            humidity: num(&o, "humidity"), mist: num(&o, "mist"), sun: num(&o, "sun"), temp_air: num(&o, "tempAir"), temp_road: num(&o, "tempRoad"),
            rain_probability: num(&o, "rainProbability"), rain_variance: num(&o, "rainVariance"),
            rain_amount_dynamic: flag(&o, "rainAmountDynamic"), humidity_dynamic: flag(&o, "humidityDynamic"), mist_dynamic: flag(&o, "mistDynamic"),
            rain_wetness_dynamic: flag(&o, "rainWetnessDynamic"), rain_water_dynamic: flag(&o, "rainWaterDynamic"),
            temp_air_dynamic: flag(&o, "tempAirDynamic"), temp_road_dynamic: flag(&o, "tempRoadDynamic"),
            snow_size_scale: num(&o, "snowSizeScale"), ash_size_scale: num(&o, "ashSizeScale"), use_weather_particles: flag(&o, "useWeatherParticles"),
        };
    }

    /// browserDynamics: `{...PURE_DYNAMICS_DEFAULTS, ...settings}`
    pub fn set_dynamics(&mut self, json_str: &str) {
        let o: Value = serde_json::from_str(json_str).unwrap_or(Value::Null);
        let mut d = DynamicsOptions::default();
        macro_rules! n { ($k:expr, $f:ident) => { if let Some(v) = num(&o, $k) { d.$f = v; } }; }
        n!("timeK", time_k); n!("wetnessDryAirK", wetness_dry_air_k); n!("wetnessDryAirMin", wetness_dry_air_min);
        n!("wetnessDryRoadK", wetness_dry_road_k); n!("wetnessDryRoadMin", wetness_dry_road_min); n!("wetnessDrySunK", wetness_dry_sun_k);
        n!("wetnessRainK", wetness_rain_k); n!("wetnessHumidityK", wetness_humidity_k); n!("fogAirTemp", fog_air_temp);
        n!("puddleDryK", puddle_dry_k); n!("puddleRainK", puddle_rain_k); n!("puddleDrain", puddle_drain);
        if let Some(v) = flag(&o, "resetWithWeather") { d.reset_with_weather = v; }
        if let Some(v) = flag(&o, "planTimeDependent") { d.plan_time_dependent = v; }
        self.env.dynamics_options = d;
    }

    /// setTimeOfDay → dayCycle (JSON)
    pub fn set_time_of_day(&mut self, minutes: f64) -> String {
        let c = self.env.set_time_of_day(minutes);
        cycle_json(&c).to_string()
    }

    pub fn day_cycle(&self) -> String {
        cycle_json(&self.env.cycle).to_string()
    }

    /// Hava: bilinmeyen/ana isim için dayCycle'dan bağımsız başlangıç (test/hata ayıklama).
    pub fn cycle_at(&self, minutes: f64) -> String {
        cycle_json(&get_day_cycle(minutes)).to_string()
    }

    // Run after the browser probe callbacks have released their Engine borrows.
    pub fn apply_frame(&self, engine: &mut crate::Engine, dt: f64, mode: u8, now_ms: f64,
        moon_r: f64, moon_g: f64, moon_b: f64, boost_x: f64, boost_y: f64, boost_z: f64,
        offset_x: f64, offset_y: f64, horizon: f64) -> Result<f64, JsValue> {
        let (o, rain) = self.frame.as_ref().ok_or_else(|| JsValue::from_str("Missing weather frame"))?;
        let cycle = &self.env.cycle;
        let sky = &o.sky;
        let rgb = |v: Color| v.map(|x| x as f32);
        let scaled = |v: Color, k: f64| v.map(|x| (x * k) as f32);
        engine.set_time_of_day(cycle.time_of_day as u16, cycle.daylight as f32,
            cycle.moon_visibility as f32, &rgb(cycle.sun_direction), &rgb(cycle.moon_direction),
            &rgb(sky.top), &rgb(sky.bottom), &rgb(sky.pollution_tint), &rgb(o.sun_color),
            cycle.sun_visibility as f32)?;
        engine.set_world_lights(&scaled(o.ambient_color, o.ambient_intensity),
            &scaled(o.ambient_ground_color, o.ambient_intensity),
            &scaled([moon_r, moon_g, moon_b], o.moon_intensity),
            &scaled(o.sun_color, o.sun_intensity))?;
        engine.set_sky_stars(sky.star_brightness as f32, sky.nebula_amount as f32);
        let mask = [boost_x, boost_y, boost_z, offset_x, offset_y, horizon];
        engine.set_sky_clouds(&crate::cloud_lighting::sky_uniforms(o, &mask));
        let [r, g, b] = rgb(o.fog_color);
        engine.set_fog(r, g, b, o.fog_density as f32);
        let exposure = &self.env.exposure.environment;
        engine.set_exposure_env(exposure.ambient_luminance as f32, exposure.up_visibility as f32);

        let wet = rain.wet.clamp(0.0, 1.0) as f32;
        let water = rain.water.clamp(0.0, 1.0) as f32;
        let phase = engine.update_wipers(dt, mode, rain.local_rain.clamp(0.0, 1.0), wet, water);
        engine.set_road_water(wet, water, dt as f32);
        let w = &self.env.weather;
        let wind = self.env.browser.wind.unwrap_or(w.wind);
        let angle = self.env.browser.wind_direction.unwrap_or(w.wind_direction).to_radians();
        let rw = &rain.weather_state;
        engine.set_weather_particles(rw.snow, rw.snow_size, rw.ash, rw.ash_size,
            angle.sin(), angle.cos(), wind.clamp(0.0, 200.0) / 3.6,
            1.0 - self.env.roof, now_ms, o.fog_density);
        engine.set_splash_weather(rw.rain, w.water);
        let fog = &mut engine.fog_weather;
        fog.is_pure = w.is_pure;
        fog.humidity = w.humidity;
        fog.mist = w.mist;
        fog.wind = wind;
        fog.color = [r, g, b];
        let kinds = [w.profile_id.as_str(), w.source_type.as_str()];
        let names = kinds.into_iter().filter(|s| !s.is_empty());
        if !fog.kinds.iter().map(String::as_str).eq(names.clone()) {
            fog.kinds = names.map(str::to_owned).collect();
        }
        engine.set_rain3d_input(rain.rain_strength as f32, rain.wind_velocity[0] as f32,
            rain.wind_velocity[2] as f32);
        // Cam boncuk simi: barınak sonrası gerçek kare yağmuru + pozu beslenir
        // (beslenene kadar sim kuru/boş kalır, uydurma emisyon yok).
        engine.set_windscreen_weather(rain.local_rain, rain.rain_exposure);
        let [x, y, z] = rgb(rain.haze_wind);
        engine.set_rain_haze(rain.haze_intensity as f32, rain.haze_distance as f32, x, y, z);
        Ok(phase)
    }

    /// `RustPureCloudsV2.update` + `apply_clouds`: PureCloudField simülasyonu ve 32 float'lık instance verisi Rust
    /// belleğinde kalır; renderer'a doğrudan bu bellekten yazılır (JS'e instanceData geçmez).
    /// `eye_*` kamera dünya konumu, `pos_*` native araç konumu (yoksa 0).
    pub fn update_clouds(&mut self, engine: &mut crate::Engine, dt: f64, eye_x: f64, eye_y: f64, eye_z: f64, pos_x: f64, pos_z: f64) {
        let e = &self.env;
        let w = &e.weather;
        let params = crate::cloud_field::CloudParams {
            clouds: (w.clouds * e.overrides.cloud_density).clamp(0.0, 1.0),
            clouds_density: w.clouds_density,
            humidity: w.humidity,
            clear: w.clear,
            overcast: w.overcast,
            fog: w.fog,
            sun_dir_y: e.cycle.sun_direction[1],
            wind_kph: e.wind_kph(),
            wind_direction: e.wind_degrees(),
            camera_x: eye_x - pos_x,
            camera_y: eye_y,
            camera_z: eye_z - pos_z,
            clouds_mult: (2.0 - eye_y.max(0.0) / 2000.0).clamp(0.0, 1.0),
        };
        let count = self.clouds.update(dt, &params);
        if let Some((frame, _)) = &self.frame {
            let uniforms = crate::cloud_lighting::uniforms(&self.env, frame);
            engine.set_clouds_v2(count as u32, &uniforms, self.clouds.instance_data());
        }
    }

    /// main.js CarLightmap bloğu: hava/ışık değerleri Rust çerçevesinden okunur, doku doğrudan renderer'a yazılır.
    pub fn update_car_lightmap(&mut self, engine: &mut crate::Engine, dt: f64, yaw: f64) {
        let Some((frame, _)) = &self.frame else { return };
        let e = &self.env;
        let w = &e.weather;
        let weather = crate::car_lightmap::CarWeather {
            night: 1.0 - e.cycle.daylight,
            wet: w.wet,
            rain: w.rain,
            sun_direction: e.cycle.sun_direction,
            sun_color: frame.sun_color,
            sun_intensity: frame.sun_intensity,
            ambient_color: frame.ambient_color,
            ambient_intensity: frame.ambient_intensity,
        };
        let baked = self.car_light.update(dt, &weather);
        let yaw = if yaw.is_finite() { yaw } else { 0.0 };
        engine.set_car_lightmap_from(self.car_light.ready() && w.rain > 0.02, yaw as f32, baked.then(|| self.car_light.data()));
    }

    pub fn cloud_uniforms(&self) -> Vec<f32> {
        self.frame.as_ref().map(|(frame, _)| crate::cloud_lighting::uniforms(&self.env, frame).to_vec()).unwrap_or_default()
    }

    pub fn update_live(&mut self, input: &[f64], probe: &js_sys::Function,
        output: &js_sys::Float64Array) -> Result<bool, JsValue> {
        self.run_update(input, probe);
        let (o, r) = self.frame.as_ref().ok_or_else(|| JsValue::from_str("Missing weather frame"))?;
        let e = &self.env;
        let (w, c, p, a, s) = (&e.weather, &e.cycle, &o.parameters, &e.exposure.environment, &o.sky);
        let strike = o.lightning_strike.unwrap_or_default();
        // Numeric layout paired with web/world-frame.js. No JSON in the frame loop.
        let values = [
            w.is_pure as u8 as f64, w.rain, w.wet, w.water,
            w.rain_probability, w.rain_variance, w.wind, w.wind_direction,
            w.humidity, w.mist, w.sun, w.temp_air,
            w.temp_road, w.coverage, w.clouds, w.cloud_bright,
            w.star, w.pollution, w.nebula, w.fog,
            w.clear, w.clouds_density, w.saturation, w.thunder,
            w.overcast, w.badness, w.snow, w.snow_size,
            w.snow_rain_mix, w.ash, w.ash_size, w.tint[0],
            w.tint[1], w.tint[2], w.pollution_tint[0], w.pollution_tint[1],
            w.pollution_tint[2], w.ambient_mod, w.rain_fog, c.time_of_day,
            c.solar_elevation, c.sun_direction[0], c.sun_direction[1], c.sun_direction[2],
            c.moon_direction[0], c.moon_direction[1], c.moon_direction[2], c.daylight,
            c.sun_visibility, c.moon_visibility, c.twilight, p.p,
            p.a, p.m, p.l, p.c,
            p.b, p.gain, p.agx_mix, p.agx_mix_exp,
            p.agx_slope, p.agx_power, p.agx_sat, p.agx_sat_dependency,
            p.gamma, p.contrast, p.luma_saturation, p.luma_threshold,
            p.glare_threshold, p.cloud_brightness, p.cloud_contrast, p.far_fog_exponent,
            p.ambient_level, o.exposure, o.hdr_scale, e.exposure.target,
            a.ambient_luminance, a.up_visibility, a.tunnel, a.interior as u8 as f64,
            e.roof, e.slow_visibility, e.camera_visibility, e.look_visibility,
            e.indirect, e.rain_exposure, o.ambient_intensity, o.ambient_color[0],
            o.ambient_color[1], o.ambient_color[2], o.ambient_ground_color[0], o.ambient_ground_color[1],
            o.ambient_ground_color[2], o.moon_intensity, o.sun_intensity, o.sun_color[0],
            o.sun_color[1], o.sun_color[2], o.sun_position[0], o.sun_position[1],
            o.sun_position[2], o.sun_opacity, o.sun_visible as u8 as f64, o.moon_opacity,
            o.moon_disc_opacity, o.moon_visible as u8 as f64, o.fog_density, o.fog_color[0],
            o.fog_color[1], o.fog_color[2], s.thunder_flash, s.thunder_direction[0],
            s.thunder_direction[1], s.thunder_direction[2], s.thunder_color[0], s.thunder_color[1],
            s.thunder_color[2], s.cloud_drift[0], s.cloud_drift[1], s.cloud_wind_offset[0],
            s.cloud_wind_offset[1], s.matrix0[0], s.matrix0[1], s.matrix0[2],
            s.matrix0[3], s.matrix1[0], s.matrix1[1], s.matrix1[2],
            s.matrix1[3], s.alt_matrix0[0], s.alt_matrix0[1], s.alt_matrix0[2],
            s.alt_matrix0[3], s.alt_matrix1[0], s.alt_matrix1[1], s.alt_matrix1[2],
            s.alt_matrix1[3], s.cloud_wind_mix, s.cloud_coverage, s.cloud_overcast,
            s.cloud_thickness[0], s.cloud_thickness[1], s.cloud_thickness[2], s.cloud_mask_shift[0],
            s.cloud_mask_shift[1], s.cloud_mask_shift[2], s.cloud_ambient_color[0], s.cloud_ambient_color[1],
            s.cloud_ambient_color[2], s.cloud_sun_color[0], s.cloud_sun_color[1], s.cloud_sun_color[2],
            s.cloud_sun_direction[0], s.cloud_sun_direction[1], s.cloud_sun_direction[2], s.top[0],
            s.top[1], s.top[2], s.bottom[0], s.bottom[1],
            s.bottom[2], s.moon_mie_color[0], s.moon_mie_color[1], s.moon_mie_color[2],
            s.cloud_contrast, s.cloud_tint[0], s.cloud_tint[1], s.cloud_tint[2],
            s.star_brightness, s.pollution_tint[0], s.pollution_tint[1], s.pollution_tint[2],
            s.nebula_amount, r.rain_strength, r.local_rain, r.road_wet_exposure,
            r.audio.rain, r.audio.thunder, r.audio.clouds_density, r.audio.exposure,
            r.audio.wet_road, o.lightning_strike.is_some() as u8 as f64, strike.0[0], strike.0[1],
            strike.0[2], strike.1[0], strike.1[1], strike.1[2],
        ];
        if output.length() as usize != values.len() {
            return Err(JsValue::from_str("World frame layout mismatch"));
        }
        output.copy_from(&values);
        let names = [&w.source_type, &w.profile_id, &w.family];
        let changed = self.names.as_ref().map_or(true, |old| old.each_ref() != names);
        if changed { self.names = Some(names.map(Clone::clone)); }
        Ok(changed)
    }

    pub fn weather_names(&self) -> Vec<String> {
        let w = &self.env.weather;
        vec![w.source_type.clone(), w.profile_id.clone(), w.family.clone()]
    }

    /// Kare güncellemesi. `input` düzeni:
    /// [dt, time, interior, mapPresent, posPresent, x, y, z, speed, eyeX, eyeY, eyeZ, lookX, lookY, lookZ, routeTunnel, coreRay, renderRay]
    /// `probe(kind, a0..a6)`: kind 0 = track_ray_distance (mesafe veya Infinity), 1 = renderRayBlocked (bool), 2 = akustik bölge (a0..a2 = konum → sayı).
    pub fn update(&mut self, input: &[f64], probe: &js_sys::Function) -> String {
        self.run_update(input, probe);
        self.frame_json()
    }

    pub fn frame_json(&self) -> String {
        let Some((o, rain)) = self.frame.as_ref() else { return "{}".into() };
        let s = &o.sky;
        let rain_v = rain_json(rain);
        json!({
            "weather": weather_json(&self.env.weather),
            "cycle": cycle_json(&self.env.cycle),
            "exposure": { "value": o.exposure, "hdrScale": o.hdr_scale, "target": self.env.exposure.target,
                "environment": { "ambientLuminance": self.env.exposure.environment.ambient_luminance, "upVisibility": self.env.exposure.environment.up_visibility,
                    "tunnel": self.env.exposure.environment.tunnel, "interior": self.env.exposure.environment.interior } },
            "roof": self.env.roof, "roofTarget": self.env.roof_target, "slowVisibility": self.env.slow_visibility, "cameraVisibility": self.env.camera_visibility,
            "lookVisibility": self.env.look_visibility, "indirect": self.env.indirect, "rainExposure": self.env.rain_exposure,
            "parameters": parameters_json(&o.parameters),
            "ambient": { "intensity": o.ambient_intensity, "color": o.ambient_color, "ground": o.ambient_ground_color },
            "moonIntensity": o.moon_intensity,
            "sun": { "intensity": o.sun_intensity, "color": o.sun_color, "position": o.sun_position, "opacity": o.sun_opacity, "visible": o.sun_visible },
            "moon": { "opacity": o.moon_opacity, "discOpacity": o.moon_disc_opacity, "visible": o.moon_visible },
            "fog": { "density": o.fog_density, "color": o.fog_color },
            "emissiveOverlay": o.emissive_overlay,
            "lightning": o.lightning_strike.map(|(d, c)| json!({ "direction": d, "color": c })),
            "sky": {
                "thunderFlash": s.thunder_flash, "thunderDirection": s.thunder_direction, "thunderColor": s.thunder_color,
                "cloudDrift": s.cloud_drift, "cloudWindOffset": s.cloud_wind_offset,
                "m0": s.matrix0, "m1": s.matrix1, "a0": s.alt_matrix0, "a1": s.alt_matrix1, "cloudWindMix": s.cloud_wind_mix,
                "cloudCoverage": s.cloud_coverage, "cloudOvercast": s.cloud_overcast, "cloudThickness": s.cloud_thickness, "cloudMaskShift": s.cloud_mask_shift,
                "cloudAmbientColor": s.cloud_ambient_color, "cloudSunColor": s.cloud_sun_color, "cloudSunDirection": s.cloud_sun_direction,
                "top": s.top, "bottom": s.bottom, "moonMieColor": s.moon_mie_color, "cloudContrast": s.cloud_contrast, "cloudTint": s.cloud_tint,
                "starBrightness": s.star_brightness, "pollutionTint": s.pollution_tint, "nebulaAmount": s.nebula_amount,
            },
            "weatherTint": self.env.weather.tint, "weatherPollutionTint": self.env.weather.pollution_tint,
            "rain": rain_v,
        })
        .to_string()
    }
}

impl WorldEnv {
    fn run_update(&mut self, input: &[f64], probe: &js_sys::Function) {
        self.frame = None;
        if input.len() < 18 {
            return;
        }
        let dt = input[0];
        let time = input[1];
        let interior = input[2] != 0.0;
        let map_present = input[3] != 0.0;
        let pos_present = input[4] != 0.0;
        let pos = [input[5], input[6], input[7]];
        let speed = input[8];
        let eye = [input[9], input[10], input[11]];
        let look = [input[12], input[13], input[14]];
        let route_tunnel = input[15] != 0.0;
        let core_ray = input[16] != 0.0;
        let render_ray = input[17] != 0.0;

        let call_ray = |kind: f64, a: [f64; 7]| -> JsValue {
            let args = js_sys::Array::new();
            args.push(&JsValue::from_f64(kind));
            for v in a {
                args.push(&JsValue::from_f64(v));
            }
            probe.apply(&JsValue::NULL, &args).unwrap_or(JsValue::NULL)
        };
        let track = |a: [f64; 7]| -> f64 { call_ray(0.0, a).as_f64().unwrap_or(f64::INFINITY) };

        let browser = self.env.browser;
        let mut rain_out: Option<RainOut> = None;
        let rain_state = &mut self.rain;
        let mut rng = || js_sys::Math::random();
        let mut roof_cb = || {
            let region = call_ray(2.0, [pos[0], pos[1], pos[2], 0.0, 0.0, 0.0, 0.0]).as_f64().unwrap_or(0.0);
            compute_roof_probe(pos, eye, look, core_ray, region, &mut |a| track(a))
        };
        let step_weather = dt.max(0.0).min(0.1);
        let mut rain_cb = |w: &WeatherPreset| -> f64 {
            let mut p = |pr: Probe| -> bool {
                let kind = match pr.kind {
                    crate::rain_update::ProbeKind::RainEyeTrack | crate::rain_update::ProbeKind::RoadTrack | crate::rain_update::ProbeKind::GlassTrack { .. } => 0.0,
                    _ => 1.0,
                };
                let r = call_ray(kind, pr.args);
                if kind == 0.0 { r.as_f64().map(|d| d.is_finite()).unwrap_or(false) } else { r.as_bool().unwrap_or(false) }
            };
            let mut ri = RainInput {
                dt: step_weather, time, position: if pos_present { Some(pos) } else { None }, speed, eye, browser, core_ray, render_ray,
                glass_id: 0, glass_panes: 0, glass_origins: &[], contacts: None, probe: &mut p,
            };
            let out = rain_state.update(w, &mut ri);
            let e = out.rain_exposure;
            rain_out = Some(out);
            e
        };
        let mut input_s = UpdateInput {
            dt, time, interior, map_present, native_position_present: pos_present, route_tunnel,
            roof_probe: Some(&mut roof_cb), rain: &mut rain_cb, native_y: if pos_present { Some(pos[1]) } else { None },
            lamp_sum: None, pp_filter: Some(self.pp.clone()), rng: &mut rng,
        };
        let o = self.env.update(&mut input_s);
        self.frame = rain_out.map(|rain| (o, rain));
    }
}
