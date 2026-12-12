//! Referans src/world-environment.js: WorldEnvironment.update() (updateRain hariç), updateThunder ve setTimeOfDay.
//! Saf hesap: sahne nesneleri yerine giriş/çıkış yapıları. Sayısal eşleşme: tests/fixtures/world_update.json.

use crate::csp_rain::fog;
use crate::pure_dynamics::{update_pure_weather_dynamics, DynamicsOptions, DynamicsState, DynamicsTarget};
use crate::weather_presets::WeatherPreset;
use crate::world_env::{get_day_cycle, normalize_time_of_day, pure_night_parameters, DayCycle, NightExposure, NightParameters, DEFAULT_TIME_OF_DAY};

pub type Color = [f64; 3];

pub const NIGHT_AMBIENT_CUT: f64 = 0.5;
pub const NIGHT_MOON_CUT: f64 = 0.4;
pub const NIGHT_OPEN_FOG: f64 = 0.0007;
pub const NIGHT_TUNNEL_FOG: f64 = 0.0028;

fn clamp(v: f64, a: f64, b: f64) -> f64 {
    v.max(a).min(b)
}

/// THREE.Color.setHex: sRGB → doğrusal çalışma uzayı (ColorManagement açık).
fn hex(h: u32) -> Color {
    let f = |c: u32| {
        let v = c as f64 / 255.0;
        if v < 0.04045 { v * 0.0773993808 } else { (v * 0.9478672986 + 0.0521327014).powf(2.4) }
    };
    [f((h >> 16) & 255), f((h >> 8) & 255), f(h & 255)]
}
fn lerp_c(a: &mut Color, b: &Color, t: f64) {
    for i in 0..3 {
        a[i] += (b[i] - a[i]) * t;
    }
}
fn mul_c(a: &mut Color, b: &Color) {
    for i in 0..3 {
        a[i] *= b[i];
    }
}
fn scale_c(a: &mut Color, k: f64) {
    for c in a.iter_mut() {
        *c *= k;
    }
}
fn euclid_mod(n: f64, m: f64) -> f64 {
    ((n % m) + m) % m
}
fn normalize3(v: [f64; 3]) -> [f64; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    let l = if l == 0.0 { 1.0 } else { l };
    [v[0] / l, v[1] / l, v[2] / l]
}

/// parameters[key] erişimi (JS adları).
fn param_mut<'a>(p: &'a mut NightParameters, key: &str) -> Option<&'a mut f64> {
    Some(match key {
        "P" => &mut p.p,
        "a" => &mut p.a,
        "m" => &mut p.m,
        "l" => &mut p.l,
        "c" => &mut p.c,
        "b" => &mut p.b,
        "gain" => &mut p.gain,
        "agx_mix" => &mut p.agx_mix,
        "agx_mix_exp" => &mut p.agx_mix_exp,
        "agx_slope" => &mut p.agx_slope,
        "agx_power" => &mut p.agx_power,
        "agx_sat" => &mut p.agx_sat,
        "agx_sat_dependency" => &mut p.agx_sat_dependency,
        "gamma" => &mut p.gamma,
        "contrast" => &mut p.contrast,
        "lumaSaturation" => &mut p.luma_saturation,
        "lumaThreshold" => &mut p.luma_threshold,
        "glareThreshold" => &mut p.glare_threshold,
        "cloudBrightness" => &mut p.cloud_brightness,
        "cloudContrast" => &mut p.cloud_contrast,
        "farFogExponent" => &mut p.far_fog_exponent,
        "ambientLevel" => &mut p.ambient_level,
        _ => return None,
    })
}

/// w[key] += (t[key]-w[key]) * k  (Number.isFinite kuralları dahil).
fn blend_num(w: &mut f64, t: f64, k: f64) {
    if !t.is_finite() {
        *w = t;
        return;
    }
    if !w.is_finite() {
        *w = t;
    }
    *w += (t - *w) * k;
}

fn blend_weather(w: &mut WeatherPreset, t: &WeatherPreset, k: f64) {
    macro_rules! b {
        ($($f:ident),*) => { $( blend_num(&mut w.$f, t.$f, k); )* };
    }
    b!(rain, wet, water, rain_probability, rain_variance, wind, humidity, mist, sun, temp_air, temp_road, coverage, clouds, cloud_bright, star,
       pollution, nebula, fog, clear, clouds_density, saturation, thunder, overcast, badness, snow, snow_size, snow_rain_mix, ash, ash_size,
       ambient_mod, rain_fog, wind_direction);
    for i in 0..3 {
        blend_num(&mut w.tint[i], t.tint[i], k);
        blend_num(&mut w.pollution_tint[i], t.pollution_tint[i], k);
    }
    w.source_type = t.source_type.clone();
    w.family = t.family.clone();
    w.profile_id = t.profile_id.clone();
    // Referans: Object.keys(t) yalnız hedefte olan anahtarları kopyalar; `pure` yalnız Pure preset'lerde var, bu yüzden
    // w.pure bir kez Pure olduysa (ilk preset Clear Pure'dur) hiç silinmez. is_pure bu yapışkan davranışı taşır.
    w.is_pure = w.is_pure || t.is_pure;
    if let Some(v) = t.snow_size_scale {
        w.snow_size_scale = Some(match w.snow_size_scale { Some(c) => { let mut c = c; blend_num(&mut c, v, k); c } None => v });
    }
    if let Some(v) = t.ash_size_scale {
        w.ash_size_scale = Some(match w.ash_size_scale { Some(c) => { let mut c = c; blend_num(&mut c, v, k); c } None => v });
    }
}

#[derive(Clone, Copy, Debug)]
pub struct BrowserOverrides {
    pub ambient: f64,
    pub sun: f64,
    pub fog: f64,
    pub cloud_density: f64,
    pub cloud_brightness: f64,
    pub stars: f64,
    pub tunnel_sunlight_dimmer: bool,
    pub tunnel_ambient_dimmer: bool,
    pub tunnel_fog_dimmer: bool,
    pub emissive_adaption: bool,
    pub cloud_shadow_strength: f64,
}

impl Default for BrowserOverrides {
    fn default() -> Self {
        Self {
            ambient: 1.0, sun: 1.0, fog: 1.0, cloud_density: 1.0, cloud_brightness: 1.0, stars: 1.0,
            tunnel_sunlight_dimmer: true, tunnel_ambient_dimmer: true, tunnel_fog_dimmer: true, emissive_adaption: true,
            cloud_shadow_strength: 1.0,
        }
    }
}

/// browserWeatherData (pure-apps'in weatherProfile'ı) içinden update()/updateRain()'in okuduğu alanlar.
/// Dinamikler hedefi `{...t, ...browserWeatherData}` olarak okur; buradaki Some alanlar hedefin üstüne yazar.
#[derive(Clone, Copy, Debug, Default)]
pub struct BrowserWeather {
    pub wind: Option<f64>,
    pub wind_direction: Option<f64>,
    pub rain: Option<f64>,
    pub wet: Option<f64>,
    pub water: Option<f64>,
    pub humidity: Option<f64>,
    pub mist: Option<f64>,
    pub sun: Option<f64>,
    pub temp_air: Option<f64>,
    pub temp_road: Option<f64>,
    pub rain_probability: Option<f64>,
    pub rain_variance: Option<f64>,
    pub rain_amount_dynamic: Option<bool>,
    pub humidity_dynamic: Option<bool>,
    pub mist_dynamic: Option<bool>,
    pub rain_wetness_dynamic: Option<bool>,
    pub rain_water_dynamic: Option<bool>,
    pub temp_air_dynamic: Option<bool>,
    pub temp_road_dynamic: Option<bool>,
    pub snow_size_scale: Option<f64>,
    pub ash_size_scale: Option<f64>,
    pub use_weather_particles: Option<bool>,
}

/// setWeather ikinci argümanı (pure-apps weatherProfile) — yalnız izinli anahtarlar.
#[derive(Clone, Debug, Default)]
pub struct WeatherOverrides {
    pub numbers: Vec<(String, f64)>,
    pub tint: Option<[f64; 3]>,
    pub pollution_tint: Option<[f64; 3]>,
    /// overrides.pure?.family
    pub pure_family: Option<String>,
    /// overrides.sourceProfile?.family
    pub source_family: Option<String>,
}

/// Sky uniform'larının ilk değerleri (baseStar / basePollution / baseMoonMie bunlardan yakalanır).
#[derive(Clone, Debug)]
pub struct SkyInit {
    pub star_brightness: f64,
    pub pollution_tint: Color,
    pub moon_mie: Color,
    pub ambient_intensity: f64,
    pub ambient_color: Color,
}

/// ppFilter varsa: profile.curve ve baseCloudTint.
#[derive(Clone, Debug)]
pub struct PpFilterInput {
    pub base_curve: Vec<(String, f64)>,
    pub base_cloud_tint: Color,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct RoofProbe {
    /// Σ max(.25, 1 - hit/28) (3 ışın), çarpışma yoksa 0.
    pub covered: f64,
    /// Σ (hit sonlu ? min(1, hit/35) : 1) / 3; track_ray_distance yoksa None.
    pub look_visibility: Option<f64>,
    /// map.audioEnvironment bölgesi: tünel/otopark ise amount*.75, değilse 0.
    pub region: f64,
}

/// Çatı/görüş ışınları (update() içindeki `nextRoof` bloğu). `ray(ox,oy,oz,dx,dy,dz,max)` → mesafe (yoksa sonsuz).
/// region: map.audioEnvironment(pos) tünel/otopark ise amount*.75, değilse 0.
pub fn compute_roof_probe(
    pos: [f64; 3],
    eye: [f64; 3],
    look_dir: [f64; 3],
    core_ray: bool,
    region: f64,
    ray: &mut dyn FnMut([f64; 7]) -> f64,
) -> RoofProbe {
    let mut covered = 0.0;
    let mut look_visibility = None;
    if core_ray {
        for x in [-1.5, 0.0, 1.5] {
            let hit = ray([pos[0] + x, pos[1] + 0.8, pos[2], 0.0, 1.0, 0.0, 28.0]);
            if hit.is_finite() {
                covered += (1.0 - hit / 28.0).max(0.25);
            }
        }
        let mut open = 0.0;
        for angle in [-0.45f64, 0.0, 0.45] {
            let (s, c) = angle.sin_cos();
            let mut d = [look_dir[0] * c + look_dir[2] * s, look_dir[1], -look_dir[0] * s + look_dir[2] * c];
            d[1] += 0.2;
            let d = normalize3(d);
            let hit = ray([pos[0] - eye[0], eye[1], pos[2] - eye[2], -d[0], d[1], -d[2], 35.0]);
            open += if hit.is_finite() { (hit / 35.0).min(1.0) } else { 1.0 };
        }
        look_visibility = Some(open / 3.0);
    }
    RoofProbe { covered, look_visibility, region }
}

pub struct UpdateInput<'a> {
    pub dt: f64,
    /// performance.now()/1000
    pub time: f64,
    pub interior: bool,
    pub map_present: bool,
    pub native_position_present: bool,
    /// map yokken isTunnel(p.s)
    pub route_tunnel: bool,
    /// Çatı ışınları: yalnız `roof_probe_due` iken çağrılır (JS: time>=nextRoof && map && nativePosition).
    pub roof_probe: Option<&'a mut dyn FnMut() -> RoofProbe>,
    /// dinamikler → updateThunder'dan sonra updateRain: hava durumunu alır, rain_exposure döndürür
    pub rain: &'a mut dyn FnMut(&WeatherPreset) -> f64,
    /// p.nativePosition.y (updateThunder spaceLook)
    pub native_y: Option<f64>,
    /// map yokken lambaların (enerji, Σrenk·ağırlık)
    pub lamp_sum: Option<(f64, Color)>,
    pub pp_filter: Option<PpFilterInput>,
    pub rng: &'a mut dyn FnMut() -> f64,
}

#[derive(Clone, Debug, Default)]
pub struct SkyOut {
    pub thunder_flash: f64,
    pub thunder_direction: [f64; 3],
    pub thunder_color: Color,
    pub cloud_drift: [f64; 2],
    pub cloud_wind_offset: [f64; 2],
    pub matrix0: [f64; 4],
    pub matrix1: [f64; 4],
    pub alt_matrix0: [f64; 4],
    pub alt_matrix1: [f64; 4],
    pub cloud_wind_mix: f64,
    pub cloud_coverage: f64,
    pub cloud_overcast: f64,
    pub cloud_thickness: [f64; 3],
    pub cloud_mask_shift: [f64; 3],
    pub cloud_ambient_color: Color,
    pub cloud_sun_color: Color,
    pub cloud_sun_direction: [f64; 3],
    pub top: Color,
    pub bottom: Color,
    pub moon_mie_color: Color,
    pub cloud_contrast: f64,
    pub cloud_tint: Color,
    pub star_brightness: f64,
    pub pollution_tint: Color,
    pub nebula_amount: f64,
}

#[derive(Clone, Debug, Default)]
pub struct FrameOut {
    pub ambient_intensity: f64,
    pub ambient_color: Color,
    pub ambient_ground_color: Color,
    pub moon_intensity: f64,
    pub sun_intensity: f64,
    pub sun_color: Color,
    /// sunlight.position = yön × 200
    pub sun_position: [f64; 3],
    pub sun_opacity: f64,
    pub moon_opacity: f64,
    pub moon_disc_opacity: f64,
    pub sun_visible: bool,
    pub moon_visible: bool,
    pub fog_density: f64,
    pub fog_color: Color,
    pub emissive_overlay: f64,
    pub exposure: f64,
    pub hdr_scale: f64,
    pub parameters: NightParameters,
    /// thunderDirection.y < .4 iken cspLightning.strike(yön, renk)
    pub lightning_strike: Option<([f64; 3], Color)>,
    pub sky: SkyOut,
}

pub struct WorldEnvUpdate {
    pub overrides: BrowserOverrides,
    pub browser: BrowserWeather,
    pub dynamics_options: DynamicsOptions,
    pub weather: WeatherPreset,
    pub weather_target: WeatherPreset,
    pub exposure: NightExposure,
    pub cycle: DayCycle,
    pub time_of_day: f64,
    pub roof: f64,
    pub roof_target: f64,
    pub next_roof: f64,
    pub indirect: f64,
    pub look_visibility: f64,
    pub camera_visibility: f64,
    pub slow_visibility: f64,
    pub rain_exposure: f64,
    thunder_active_for: f64,
    thunder_flash: f64,
    thunder_flash_added: bool,
    thunder_direction: [f64; 3],
    thunder_color: Color,
    dynamics: DynamicsState,
    cloud_drift: [f64; 2],
    cloud_wind_offset: [f64; 2],
    // sky uniform'ları çerçeveler arası kalıcı olanlar
    ambient_intensity: f64,
    ambient_color: Color,
    sky_pollution_tint: Color,
    base_star: f64,
    base_pollution: Color,
    base_moon_mie: Color,
}

impl WorldEnvUpdate {
    pub fn new(clear: WeatherPreset, init: &SkyInit) -> Self {
        let mut s = Self {
            overrides: BrowserOverrides::default(),
            browser: BrowserWeather::default(),
            dynamics_options: DynamicsOptions::default(),
            weather: clear.clone(),
            weather_target: clear,
            exposure: NightExposure::new(),
            cycle: get_day_cycle(DEFAULT_TIME_OF_DAY),
            time_of_day: DEFAULT_TIME_OF_DAY,
            roof: 0.0,
            roof_target: 0.0,
            next_roof: 0.0,
            indirect: 0.0,
            look_visibility: 1.0,
            camera_visibility: 1.0,
            slow_visibility: 1.0,
            rain_exposure: 1.0,
            thunder_active_for: 0.0,
            thunder_flash: 0.0,
            thunder_flash_added: false,
            thunder_direction: [0.0, 1.0, 0.0],
            thunder_color: [0.3, 0.3, 0.5],
            dynamics: DynamicsState::default(),
            cloud_drift: [0.0; 2],
            cloud_wind_offset: [0.0; 2],
            ambient_intensity: init.ambient_intensity,
            ambient_color: init.ambient_color,
            sky_pollution_tint: init.pollution_tint,
            base_star: init.star_brightness,
            base_pollution: init.pollution_tint,
            base_moon_mie: init.moon_mie,
        };
        s.set_time_of_day(DEFAULT_TIME_OF_DAY);
        s
    }

    pub fn set_weather_target(&mut self, preset: &WeatherPreset) {
        self.weather_target = preset.clone();
    }

    /// setWeather(name, overrides): hedef = {...preset}; sonra izinli anahtarlar üstüne yazılır.
    pub fn set_weather(&mut self, preset: &WeatherPreset, overrides: Option<&WeatherOverrides>) {
        let mut t = preset.clone();
        if let Some(o) = overrides {
            for (key, v) in &o.numbers {
                if !v.is_finite() {
                    continue;
                }
                let v = *v;
                match key.as_str() {
                    "rain" => t.rain = v, "wet" => t.wet = v, "water" => t.water = v, "cloudsDensity" => t.clouds_density = v,
                    "thunder" => t.thunder = v, "rainFog" => t.rain_fog = v, "coverage" => t.coverage = v, "clouds" => t.clouds = v,
                    "cloudBright" => t.cloud_bright = v, "star" => t.star = v, "pollution" => t.pollution = v, "nebula" => t.nebula = v,
                    "fog" => t.fog = v, "clear" => t.clear = v, "overcast" => t.overcast = v, "badness" => t.badness = v, "snow" => t.snow = v,
                    "snowSize" => t.snow_size = v, "snowRainMix" => t.snow_rain_mix = v, "ash" => t.ash = v, "ashSize" => t.ash_size = v,
                    "ambientMod" => t.ambient_mod = v, "saturation" => t.saturation = v, "tempAir" => t.temp_air = v, "tempRoad" => t.temp_road = v,
                    "wind" => t.wind = v, "windDirection" => t.wind_direction = v,
                    "snowSizeScale" => t.snow_size_scale = Some(v), "ashSizeScale" => t.ash_size_scale = Some(v),
                    _ => {}
                }
            }
            if let Some(c) = o.tint {
                t.tint = c;
            }
            if let Some(c) = o.pollution_tint {
                t.pollution_tint = c;
            }
            let pure_family_is_pure = match &o.pure_family {
                Some(f) => f == "Pure LCS",
                None => preset.is_pure,
            };
            let source_family_is_pure = match &o.source_family {
                Some(f) => f == "Pure LCS",
                None => preset.family == "Pure LCS",
            };
            t.is_pure = pure_family_is_pure || source_family_is_pure;
        }
        self.weather_target = t;
    }

    pub fn set_time_of_day(&mut self, value: f64) -> DayCycle {
        self.time_of_day = normalize_time_of_day(value);
        self.cycle = get_day_cycle(self.time_of_day);
        self.cycle
    }

    pub fn roof_probe_due(&self, time: f64, map_present: bool, native_position_present: bool) -> bool {
        time >= self.next_roof && map_present && native_position_present
    }

    pub fn wind_kph(&self) -> f64 {
        clamp(self.browser.wind.unwrap_or(self.weather.wind).pipe_nan0(), 0.0, 200.0)
    }
    pub fn wind_degrees(&self) -> f64 {
        self.browser.wind_direction.unwrap_or(self.weather.wind_direction).pipe_nan0()
    }

    /// updateThunder
    fn update_thunder(&mut self, dt: f64, native_y: Option<f64>, rng: &mut dyn FnMut() -> f64) -> Option<([f64; 3], Color)> {
        if dt == 0.0 {
            return None;
        }
        let w = &self.weather;
        let chance = clamp(w.thunder.pipe_nan0() * w.clouds.pipe_nan0(), 0.0, 1.0);
        let space_look = clamp(native_y.unwrap_or(0.0).pipe_nan0() / 50000.0 - 1.0, 0.0, 1.0);
        if rng() > (1.03 - 0.06 * chance) && space_look == 0.0 {
            self.thunder_active_for = 0.1 + rng() * 0.3;
        }
        let mut show_flash = false;
        if self.thunder_active_for > 0.0 {
            self.thunder_active_for -= dt;
            show_flash = rng() > 0.95;
        }
        let mut strike = None;
        if show_flash && !self.thunder_flash_added {
            let angle = self.wind_degrees() * std::f64::consts::PI / 180.0;
            let (wind_x, wind_y) = (angle.sin(), angle.cos());
            let a = rng() - 0.5 - 0.1 * wind_x;
            let b = rng().powi(2);
            let c = rng() - 0.5 - 0.1 * wind_y;
            self.thunder_direction = normalize3([a, b, c]);
            let k = 1.0 + rng();
            self.thunder_color = [0.3 * k, 0.3 * k, 0.5 * k];
            self.thunder_flash_added = true;
            self.thunder_flash = 1.0;
            if self.thunder_direction[1] < 0.4 {
                strike = Some((self.thunder_direction, self.thunder_color));
            }
        } else if !show_flash && self.thunder_flash_added {
            self.thunder_flash_added = false;
            self.thunder_flash = 0.0;
        }
        strike
    }

    pub fn update(&mut self, inp: &mut UpdateInput) -> FrameOut {
        let time = inp.time;
        let dt = inp.dt;
        let step_weather = clamp(dt, 0.0, 0.1);
        let cycle = self.cycle;
        let blend_weather_k = 1.0 - 0.95f64.powf(60.0 * step_weather);
        let target = self.weather_target.clone();
        blend_weather(&mut self.weather, &target, blend_weather_k);

        let sun_angle = clamp(cycle.sun_direction[1], -1.0, 1.0).asin() * 180.0 / std::f64::consts::PI;
        let b = self.browser;
        let dt_target = DynamicsTarget {
            pure: target.is_pure,
            key: target.source_type.clone(),
            rain: b.rain.unwrap_or(target.rain), wet: b.wet.unwrap_or(target.wet), water: b.water.unwrap_or(target.water),
            humidity: b.humidity.unwrap_or(target.humidity), mist: b.mist.unwrap_or(target.mist), sun: b.sun.unwrap_or(target.sun),
            temp_air: b.temp_air.unwrap_or(target.temp_air), temp_road: b.temp_road.unwrap_or(target.temp_road),
            rain_probability: b.rain_probability.unwrap_or(target.rain_probability), rain_variance: b.rain_variance.unwrap_or(target.rain_variance),
            rain_amount_dynamic: b.rain_amount_dynamic.unwrap_or(true), humidity_dynamic: b.humidity_dynamic.unwrap_or(true),
            mist_dynamic: b.mist_dynamic.unwrap_or(true), rain_wetness_dynamic: b.rain_wetness_dynamic.unwrap_or(true),
            rain_water_dynamic: b.rain_water_dynamic.unwrap_or(true), temp_air_dynamic: b.temp_air_dynamic.unwrap_or(true),
            temp_road_dynamic: b.temp_road_dynamic.unwrap_or(true),
        };
        let dynamic = update_pure_weather_dynamics(&mut self.dynamics, &dt_target, step_weather, &self.dynamics_options, 1.0, sun_angle);
        let (d_rain, d_wet, d_water, d_hum, d_mist, d_ta, d_tr) = match dynamic {
            Some(o) => (o.rain, o.wet, o.water, o.humidity, o.mist, o.temp_air, o.temp_road),
            None => (dt_target.rain, dt_target.wet, dt_target.water, dt_target.humidity, dt_target.mist, dt_target.temp_air, dt_target.temp_road),
        };
        for (slot, v) in [
            (&mut self.weather.rain, d_rain), (&mut self.weather.wet, d_wet), (&mut self.weather.water, d_water),
            (&mut self.weather.humidity, d_hum), (&mut self.weather.mist, d_mist), (&mut self.weather.temp_air, d_ta), (&mut self.weather.temp_road, d_tr),
        ] {
            if v.is_finite() {
                *slot = v;
            }
        }
        let strike = self.update_thunder(step_weather, inp.native_y, inp.rng);
        self.rain_exposure = (inp.rain)(&self.weather);
        let w = self.weather.clone();

        if inp.map_present && inp.native_position_present && time >= self.next_roof {
            if let Some(probe) = inp.roof_probe.as_mut() {
                let r = probe();
                self.next_roof = time + 0.4;
                if let Some(lv) = r.look_visibility {
                    self.look_visibility = lv;
                }
                self.roof_target = (r.covered / 3.0).max(r.region);
            }
        }
        if !inp.map_present {
            self.roof_target = if inp.route_tunnel { 1.0 } else { 0.0 };
        }
        let visibility = (0.5 * (1.0 - self.roof_target) + 0.5 * self.look_visibility).powf(0.25);
        let step = clamp(dt, 0.0, 0.05);
        self.camera_visibility += (visibility - self.camera_visibility) * 5.0 * step;
        self.slow_visibility += (visibility - self.slow_visibility) * step;
        let pure_tunnel = 1.0 - clamp(4.0 * (self.slow_visibility - 0.5), 0.0, 1.0);
        self.exposure.environment = crate::world_env::ExposureEnvironment {
            ambient_luminance: self.ambient_intensity * (0.2126 * self.ambient_color[0] + 0.7152 * self.ambient_color[1] + 0.0722 * self.ambient_color[2]),
            up_visibility: 1.0 - self.roof,
            tunnel: pure_tunnel,
            interior: inp.interior,
        };
        let blend = 1.0 - (-clamp(dt, 0.0, 0.1) * 3.0).exp();
        self.roof += (self.roof_target - self.roof) * blend;
        let value = self.exposure.update(dt);
        let night_parameters = pure_night_parameters(value, inp.interior, pure_tunnel);
        let mut parameters = night_parameters;
        if let Some(pp) = &inp.pp_filter {
            for (key, base) in &pp.base_curve {
                if let Some(slot) = param_mut(&mut parameters, key) {
                    if base.is_finite() && slot.is_finite() {
                        *slot += (base - *slot) * cycle.daylight;
                    }
                }
            }
        }
        parameters.ambient_level = night_parameters.ambient_level + (0.98 - night_parameters.ambient_level) * cycle.daylight;

        // lamba/tint (harita yokken)
        let mut tint: Color = [0.0; 3];
        let mut energy = 0.0;
        if !inp.map_present {
            if let Some((e, sum)) = inp.lamp_sum {
                energy = e;
                tint = sum;
            }
        }
        if energy > 0.0 {
            scale_c(&mut tint, 1.0 / energy);
        } else {
            tint = [0.45, 0.5, 0.6];
        }
        let indirect_target = if inp.map_present { 0.0 } else { (0.14f64).min(energy * 0.025 * 0.35 * 1.5 * (1.0 - 0.4 * self.roof)) };
        self.indirect += (indirect_target - self.indirect) * blend;
        let source_ambient_scale = 1.0 + clamp(w.ambient_mod.pipe_nan0(), -1.0, 3.0) * cycle.daylight;
        let o = self.overrides;
        let ambient_roof_dim = if !o.tunnel_ambient_dimmer { 1.0 } else { 1.0 - 0.99 * self.roof };
        let sun_roof_dim = if !o.tunnel_sunlight_dimmer { 1.0 } else { 1.0 - 0.5 * self.roof };
        let fog_roof_dim = if !o.tunnel_fog_dimmer { 1.0 } else { 1.0 - 0.75 * self.roof };
        let night_ambient_cut = 1.0 - NIGHT_AMBIENT_CUT * (1.0 - cycle.daylight);
        let ambient_intensity = (0.42 * parameters.ambient_level * ambient_roof_dim + self.indirect) * source_ambient_scale * night_ambient_cut * o.ambient;
        let weather_tint = w.tint;
        let weather_pollution_tint = w.pollution_tint;
        let night_ambient = hex(0xa9afb8);
        let day_ambient = hex(0xdce5eb);
        let twilight_light = hex(0xffa36f);
        let mut ambient_color = night_ambient;
        lerp_c(&mut ambient_color, &day_ambient, cycle.daylight);
        lerp_c(&mut ambient_color, &twilight_light, cycle.twilight * 0.3);
        mul_c(&mut ambient_color, &weather_tint);
        let mut ground = hex(0x1a1b1e);
        lerp_c(&mut ground, &hex(0x6b6d6c), cycle.daylight);
        if !inp.map_present {
            lerp_c(&mut ambient_color, &tint, clamp(self.roof * 0.7, 0.0, 1.0));
        }
        let moon_intensity = 0.35 * (1.0 - NIGHT_MOON_CUT) * cycle.moon_visibility * (1.0 - 0.95 * self.roof);
        let cloud_shadow_factor = clamp(o.cloud_shadow_strength.min(1.0) + 1.0, 0.0, 1.0);
        let source_cloud_sun_attenuation = 1.0 - (1.2 * w.overcast.pipe_nan0() * cloud_shadow_factor).min(1.0);
        let mut sun_intensity = 1.1 * cycle.daylight * sun_roof_dim * (1.0 - 0.35 * w.coverage) * (1.0 - 0.25 * w.overcast.pipe_nan0()) * source_cloud_sun_attenuation * o.sun;
        let emissive_overlay = if !o.emissive_adaption { 1.0 } else { 1.0 - cycle.daylight };
        let mut sun_color = hex(0xfff0d8);
        lerp_c(&mut sun_color, &twilight_light, cycle.twilight);
        mul_c(&mut sun_color, &weather_tint);
        let sun_base_y = cycle.sun_direction[1];
        let sun_dir_base = normalize3(cycle.sun_direction);
        let sun_position;
        if self.thunder_flash != 0.0 && sun_base_y < 0.0 {
            sun_position = [self.thunder_direction[0] * 200.0, self.thunder_direction[1] * 200.0, self.thunder_direction[2] * 200.0];
            sun_color = self.thunder_color;
            scale_c(&mut sun_color, 10.0);
            sun_intensity = 1.0;
        } else {
            sun_position = [sun_dir_base[0] * 200.0, sun_dir_base[1] * 200.0, sun_dir_base[2] * 200.0];
        }

        // sis
        let open_fog = NIGHT_OPEN_FOG + (0.0003 - NIGHT_OPEN_FOG) * cycle.daylight;
        let is_pure = w.is_pure;
        let fw = fog::Weather { fog: w.fog, pure_lcs: is_pure, pollution: w.pollution, humidity: w.humidity, mist: w.mist, clear: w.clear, badness: w.badness };
        let condition_fog = clamp(
            if is_pure { fog::pure_lcs_fog(&fw) } else { w.fog + (1.0 - clamp(w.clear, 0.0, 1.0)) * 0.55 + w.pollution * 0.18 },
            0.0,
            2.0,
        );
        let open_weather_fog = if is_pure { fog::pure_lcs_far_fog_density(&fw, condition_fog) } else { open_fog * condition_fog };
        let tunnel_weather_fog = NIGHT_TUNNEL_FOG * condition_fog;
        let fog_density = (open_weather_fog + (tunnel_weather_fog - open_weather_fog) * self.roof + w.rain_fog.pipe_nan0() * self.rain_exposure) * fog_roof_dim * o.fog;
        let visible_sky = (1.0 - self.roof).powi(2);

        // gökyüzü
        let wind_angle = self.wind_degrees() * std::f64::consts::PI / 180.0;
        let wind_kph = self.wind_kph();
        let cloud_drift_rate = wind_kph * 0.00001 * step;
        self.cloud_drift[0] = euclid_mod(self.cloud_drift[0] - wind_angle.sin() * cloud_drift_rate, 1.0);
        self.cloud_drift[1] = euclid_mod(self.cloud_drift[1] + wind_angle.cos() * cloud_drift_rate * 0.35, 1.0);
        let (wind_x, wind_z, wind_speed) = (wind_angle.sin(), wind_angle.cos(), wind_kph / 3.6);
        self.cloud_wind_offset[0] += wind_x * wind_speed * 8.0 * step;
        self.cloud_wind_offset[1] += wind_z * wind_speed * 8.0 * step;
        let cloud_amount = clamp(if w.clouds.is_nan() { w.coverage } else { w.clouds }.pipe_nan0(), 0.0, 1.0);
        let cloud_density = clamp(w.clouds_density.pipe_nan0(), 0.0, 1.0);
        let skew = |strength: f64| strength * clamp(wind_speed / (35.0 / 3.6), 0.3, 1.0);
        let matrix = |strength: f64| {
            let k = skew(strength);
            [1.0 + wind_x * k * wind_x, wind_z * k * wind_x, wind_x * k * wind_z, 1.0 + wind_z * k * wind_z]
        };
        let overcast_k = clamp(w.overcast, 0.0, 1.0);
        let noise = (time / 115000.0).sin();
        let noise2 = (time / 116000.0).sin();
        let noise3 = (time / 117000.0).sin();
        let ca = cloud_amount;
        let mut cloud_ambient = ambient_color;
        scale_c(&mut cloud_ambient, ambient_intensity);
        let mut cloud_sun = sun_color;
        scale_c(&mut cloud_sun, sun_intensity * (1.0 - ca * 0.8) * (1.0 - cloud_density));
        let mut top = hex(0x03070f);
        lerp_c(&mut top, &hex(0x4b82b7), cycle.daylight);
        lerp_c(&mut top, &hex(0x6d3d4c), cycle.twilight * 0.65);
        let mut bottom = hex(0x263442);
        lerp_c(&mut bottom, &hex(0xb9c9d6), cycle.daylight);
        lerp_c(&mut bottom, &hex(0xd38c68), cycle.twilight * 0.65);
        if overcast_k > 0.001 && cycle.daylight > 0.001 {
            let desat = overcast_k * overcast_k * cycle.daylight;
            let top_luma = (0.2126 * top[0] + 0.7152 * top[1] + 0.0722 * top[2]) * (1.0 + 0.55 * overcast_k);
            let bot_luma = (0.2126 * bottom[0] + 0.7152 * bottom[1] + 0.0722 * bottom[2]) * (1.0 - 0.12 * overcast_k);
            lerp_c(&mut top, &[top_luma * 0.96, top_luma * 0.99, top_luma * 1.03], desat);
            lerp_c(&mut bottom, &[bot_luma * 0.97, bot_luma * 0.99, bot_luma * 1.02], desat);
        }
        mul_c(&mut top, &weather_tint);
        scale_c(&mut top, 1.0 - 0.18 * overcast_k);
        mul_c(&mut bottom, &weather_tint);
        let mut moon_mie = self.base_moon_mie;
        scale_c(&mut moon_mie, cycle.moon_visibility);
        let mut fog_color = bottom;
        for i in 0..3 {
            fog_color[i] = (fog_color[i] + self.sky_pollution_tint[i]) * visible_sky;
        }
        let haze = (1.0 - visible_sky) * 0.025;
        for i in 0..3 {
            fog_color[i] += tint[i] * haze;
        }

        let mut sky = SkyOut {
            thunder_flash: self.thunder_flash,
            thunder_direction: self.thunder_direction,
            thunder_color: self.thunder_color,
            cloud_drift: self.cloud_drift,
            cloud_wind_offset: self.cloud_wind_offset,
            matrix0: matrix(-0.75),
            matrix1: matrix(-0.75),
            alt_matrix0: matrix(-0.25),
            alt_matrix1: matrix(-0.25),
            cloud_wind_mix: 0.5 + 0.5 * (time * 0.00007).sin(),
            cloud_coverage: ca * o.cloud_density,
            cloud_overcast: overcast_k,
            cloud_thickness: [
                0.2 * (5.0 * ca / (1.0 + 4.0 * ca)) * (1.0 + 4.0 * cloud_density),
                2.0 * ca / (1.0 + ca),
                2.0 * ca / (1.0 + ca),
            ],
            cloud_mask_shift: [
                -2.5 * (1.0 - ca * 0.15).powi(8) + (noise * 3.0 + 1.5).min(0.0),
                -2.5 * (1.0 - ca.powf(0.3) * 0.4) + (noise2 * 4.0 + 0.5).min(0.0),
                -1.5 * (1.0 - ca.powf(0.3) * 0.3) + (noise3 * 5.0 - 0.5).min(0.0),
            ],
            cloud_ambient_color: cloud_ambient,
            cloud_sun_color: cloud_sun,
            cloud_sun_direction: normalize3(sun_position),
            top,
            bottom,
            moon_mie_color: moon_mie,
            cloud_contrast: 0.0,
            cloud_tint: [0.0; 3],
            star_brightness: self.base_star,
            pollution_tint: self.sky_pollution_tint,
            nebula_amount: 0.0,
        };
        if let Some(pp) = &inp.pp_filter {
            sky.cloud_contrast = parameters.cloud_contrast;
            sky.cloud_coverage = ca * o.cloud_density;
            let mut cloud_tint = pp.base_cloud_tint;
            scale_c(&mut cloud_tint, parameters.cloud_brightness * w.cloud_bright * o.cloud_brightness);
            mul_c(&mut cloud_tint, &weather_tint);
            let mut day_cloud = hex(0xe6e9eb);
            scale_c(&mut day_cloud, w.cloud_bright * o.cloud_brightness);
            lerp_c(&mut cloud_tint, &day_cloud, cycle.daylight);
            sky.cloud_tint = cloud_tint;
            sky.star_brightness = self.base_star * w.star * (1.0 - cycle.daylight) * o.stars;
            let mut poll = self.base_pollution;
            scale_c(&mut poll, w.pollution * (1.0 - 0.55 * cycle.daylight));
            mul_c(&mut poll, &weather_pollution_tint);
            sky.pollution_tint = poll;
            self.sky_pollution_tint = poll;
            sky.nebula_amount = w.nebula * (1.0 - cycle.daylight);
        }

        self.ambient_intensity = ambient_intensity;
        self.ambient_color = ambient_color;
        FrameOut {
            ambient_intensity,
            ambient_color,
            ambient_ground_color: ground,
            moon_intensity,
            sun_intensity,
            sun_color,
            sun_position,
            sun_opacity: cycle.sun_visibility,
            moon_opacity: 0.35 * cycle.moon_visibility,
            moon_disc_opacity: cycle.moon_visibility,
            sun_visible: cycle.sun_visibility > 0.001,
            moon_visible: cycle.moon_visibility > 0.001,
            fog_density,
            fog_color,
            emissive_overlay,
            exposure: value,
            hdr_scale: self.exposure.hdr_scale(),
            parameters,
            lightning_strike: strike,
            sky,
        }
    }
}

trait Nan0 {
    fn pipe_nan0(self) -> f64;
}
impl Nan0 for f64 {
    /// Number(x)||0
    fn pipe_nan0(self) -> f64 {
        if self.is_nan() { 0.0 } else { self }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::weather_presets::Presets;
    use serde_json::Value;

    struct Mulberry(u32);
    impl Mulberry {
        fn next(&mut self) -> f64 {
            self.0 = self.0.wrapping_add(0x6D2B79F5);
            let mut t = self.0;
            t = (t ^ (t >> 15)).wrapping_mul(t | 1);
            t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
            ((t ^ (t >> 14)) as f64) / 4294967296.0
        }
    }

    fn n(v: &Value) -> f64 {
        v.as_f64().unwrap()
    }
    fn c3(v: &Value) -> Color {
        [n(&v[0]), n(&v[1]), n(&v[2])]
    }
    fn near(a: f64, b: f64, what: &str, i: usize) {
        assert!((a - b).abs() <= 1e-9 * (1.0 + b.abs()), "kare {i} {what}: rust {a} != js {b}");
    }
    fn near3(a: &[f64], b: &Value, what: &str, i: usize) {
        for k in 0..a.len() {
            near(a[k], n(&b[k]), what, i);
        }
    }

    fn compare_frame(o: &FrameOut, env: &WorldEnvUpdate, fr: &Value, i: usize) {
            let w = &fr["w"];
            let ew = &env.weather;
            for (k, v) in [("rain", ew.rain), ("wet", ew.wet), ("water", ew.water), ("humidity", ew.humidity), ("mist", ew.mist), ("tempAir", ew.temp_air), ("tempRoad", ew.temp_road), ("fog", ew.fog), ("clear", ew.clear), ("clouds", ew.clouds), ("coverage", ew.coverage), ("overcast", ew.overcast), ("pollution", ew.pollution), ("cloudsDensity", ew.clouds_density), ("thunder", ew.thunder), ("star", ew.star), ("cloudBright", ew.cloud_bright), ("ambientMod", ew.ambient_mod), ("badness", ew.badness)] {
                near(v, n(&w[k]), k, i);
            }
            near3(&ew.tint, &w["tint"], "tint", i);
            near(env.roof, n(&fr["roof"]), "roof", i);
            near(env.roof_target, n(&fr["roofTarget"]), "roofTarget", i);
            near(env.camera_visibility, n(&fr["camVis"]), "camVis", i);
            near(env.slow_visibility, n(&fr["slowVis"]), "slowVis", i);
            near(env.indirect, n(&fr["indirect"]), "indirect", i);
            near(o.exposure, n(&fr["exposure"]), "exposure", i);
            near(o.hdr_scale, n(&fr["hdrScale"]), "hdrScale", i);
            near(o.ambient_intensity, n(&fr["ambI"]), "ambI", i);
            near3(&o.ambient_color, &fr["ambC"], "ambC", i);
            near3(&o.ambient_ground_color, &fr["ambG"], "ambG", i);
            near(o.moon_intensity, n(&fr["moonI"]), "moonI", i);
            near(o.sun_intensity, n(&fr["sunI"]), "sunI", i);
            near3(&o.sun_color, &fr["sunC"], "sunC", i);
            near3(&o.sun_position, &fr["sunP"], "sunP", i);
            near(o.sun_opacity, n(&fr["sunOp"]), "sunOp", i);
            near(o.moon_opacity, n(&fr["moonOp"]), "moonOp", i);
            near(o.moon_disc_opacity, n(&fr["moonDisc"]), "moonDisc", i);
            assert_eq!(o.sun_visible, fr["sunVis"].as_bool().unwrap(), "sunVis {i}");
            assert_eq!(o.moon_visible, fr["moonVis"].as_bool().unwrap(), "moonVis {i}");
            near(o.fog_density, n(&fr["fogD"]), "fogD", i);
            near3(&o.fog_color, &fr["fogC"], "fogC", i);
            let s = &fr["sky"];
            let k = &o.sky;
            near(k.thunder_flash, n(&s["thunderFlash"]), "thunderFlash", i);
            near3(&k.thunder_direction, &s["thunderDir"], "thunderDir", i);
            near3(&k.thunder_color, &s["thunderColor"], "thunderColor", i);
            near3(&k.cloud_drift, &s["drift"], "drift", i);
            near3(&k.cloud_wind_offset, &s["windOff"], "windOff", i);
            near3(&k.matrix0, &s["m0"], "m0", i);
            near3(&k.matrix1, &s["m1"], "m1", i);
            near3(&k.alt_matrix0, &s["a0"], "a0", i);
            near3(&k.alt_matrix1, &s["a1"], "a1", i);
            near(k.cloud_wind_mix, n(&s["mix"]), "mix", i);
            near(k.cloud_coverage, n(&s["cov"]), "cov", i);
            near(k.cloud_overcast, n(&s["over"]), "over", i);
            near3(&k.cloud_thickness, &s["thick"], "thick", i);
            near3(&k.cloud_mask_shift, &s["mask"], "mask", i);
            near3(&k.cloud_ambient_color, &s["amb"], "cloudAmb", i);
            near3(&k.cloud_sun_color, &s["sun"], "cloudSun", i);
            near3(&k.cloud_sun_direction, &s["sunDir"], "sunDir", i);
            near3(&k.top, &s["top"], "top", i);
            near3(&k.bottom, &s["bottom"], "bottom", i);
            near3(&k.moon_mie_color, &s["moonMie"], "moonMie", i);
            near(k.cloud_contrast, n(&s["contrast"]), "contrast", i);
            near3(&k.cloud_tint, &s["cloudTint"], "cloudTint", i);
            near(k.star_brightness, n(&s["star"]), "star", i);
            near3(&k.pollution_tint, &s["poll"], "poll", i);
            near(k.nebula_amount, n(&s["nebula"]), "nebula", i);
    }

    #[test]
    fn update_matches_reference() {
        let f: Value = serde_json::from_str(include_str!("../tests/fixtures/world_update.json")).unwrap();
        let presets = Presets::load();
        let init = &f["init"];
        let curve: Vec<(String, f64)> = init["curve"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), n(v))).collect();
        let pp = PpFilterInput { base_curve: curve, base_cloud_tint: c3(&init["baseCloudTint"]) };
        let mut env = WorldEnvUpdate::new(
            presets.get("clear").unwrap().clone(),
            &SkyInit { star_brightness: n(&init["star"]), pollution_tint: c3(&init["poll"]), moon_mie: c3(&init["moonMie"]), ambient_intensity: n(&init["amb"][0]), ambient_color: [n(&init["amb"][1]), n(&init["amb"][2]), n(&init["amb"][3])] },
        );
        let mut rng = Mulberry(12345);
        let events = f["events"].as_array().unwrap();
        let mut ev = 0;
        let mut strikes = 0;
        for (i, fr) in f["frames"].as_array().unwrap().iter().enumerate() {
            while ev < events.len() && events[ev]["i"].as_u64().unwrap() as usize == i {
                if let Some(p) = presets.get(events[ev]["weather"].as_str().unwrap()) {
                    env.set_weather_target(p);
                }
                env.set_time_of_day(n(&events[ev]["tod"]));
                ev += 1;
            }
            let mut r = || rng.next();
            let mut input = UpdateInput {
                dt: n(&fr["dt"]), time: n(&fr["time"]), interior: fr["view"].as_str().unwrap() == "cockpit",
                map_present: false, native_position_present: false, route_tunnel: fr["tunnel"].as_bool().unwrap(),
                roof_probe: None, rain: &mut |_w: &WeatherPreset| 1.0, native_y: None, lamp_sum: None, pp_filter: Some(pp.clone()), rng: &mut r,
            };
            let o = env.update(&mut input);
            if o.lightning_strike.is_some() {
                strikes += 1;
            }
            compare_frame(&o, &env, fr, i);
        }
        assert!(strikes > 0, "yıldırım olayı hiç tetiklenmedi");
    }

    fn analytic_ray(a: [f64; 7]) -> f64 {
        let [ox, oy, _oz, _dx, dy, _dz, max] = a;
        if dy <= 1e-6 {
            return f64::INFINITY;
        }
        if (((ox / 150.0).floor() as i64 % 2) + 2) % 2 != 0 {
            return f64::INFINITY;
        }
        let ceil = 7.0 + 0.5 * (ox / 30.0).sin();
        let tt = (ceil - oy) / dy;
        if tt > 0.0 && tt < max { tt } else { f64::INFINITY }
    }

    #[test]
    fn update_with_map_matches_reference() {
        use crate::rain_update::{RainInput, RainUpdate};
        let f: Value = serde_json::from_str(include_str!("../tests/fixtures/world_update_map.json")).unwrap();
        let presets = Presets::load();
        let init = &f["init"];
        let curve: Vec<(String, f64)> = init["curve"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), n(v))).collect();
        let pp = PpFilterInput { base_curve: curve, base_cloud_tint: c3(&init["baseCloudTint"]) };
        let mut env = WorldEnvUpdate::new(
            presets.get("clear").unwrap().clone(),
            &SkyInit { star_brightness: n(&init["star"]), pollution_tint: c3(&init["poll"]), moon_mie: c3(&init["moonMie"]), ambient_intensity: n(&init["amb"][0]), ambient_color: [n(&init["amb"][1]), n(&init["amb"][2]), n(&init["amb"][3])] },
        );
        let mut rain = RainUpdate::new();
        let mut rng = Mulberry(12345);
        let events = f["events"].as_array().unwrap();
        let mut ev = 0;
        let opt = |v: &Value| v.as_f64();
        for (i, fr) in f["frames"].as_array().unwrap().iter().enumerate() {
            while ev < events.len() && events[ev]["i"].as_u64().unwrap() as usize == i {
                let e = &events[ev];
                let pr = &e["prof"];
                let mut ov = WeatherOverrides::default();
                for key in ["rain", "wet", "water", "cloudsDensity", "thunder", "rainFog", "coverage", "clouds", "cloudBright", "star", "pollution", "nebula", "fog", "clear", "overcast", "badness", "snow", "snowSize", "snowRainMix", "ash", "ashSize", "ambientMod", "saturation", "tempAir", "tempRoad", "wind", "windDirection"] {
                    if let Some(v) = opt(&pr[key]) {
                        ov.numbers.push((key.to_string(), v));
                    }
                }
                ov.tint = Some(c3(&pr["tint"]));
                ov.pollution_tint = Some(c3(&pr["pollutionTint"]));
                ov.pure_family = pr["pureFamily"].as_str().map(|s| s.to_string());
                ov.source_family = pr["sourceFamily"].as_str().map(|s| s.to_string());
                env.set_weather(presets.get(e["weather"].as_str().unwrap()).unwrap(), Some(&ov));
                let o = &e["ovr"];
                env.overrides = BrowserOverrides {
                    ambient: n(&o["ambient"]), sun: n(&o["sun"]), fog: n(&o["fog"]), cloud_density: n(&o["cloudDensity"]), cloud_brightness: n(&o["cloudBrightness"]),
                    stars: n(&o["stars"]), tunnel_sunlight_dimmer: o["tunnelSunlightDimmer"].as_bool().unwrap(), tunnel_ambient_dimmer: o["tunnelAmbientDimmer"].as_bool().unwrap(),
                    tunnel_fog_dimmer: o["tunnelFogDimmer"].as_bool().unwrap(), emissive_adaption: o["emissiveAdaption"].as_bool().unwrap(), cloud_shadow_strength: n(&o["cloudShadowStrength"]),
                };
                let b = |k: &str| pr[k].as_bool();
                env.browser = BrowserWeather {
                    wind: opt(&pr["wind"]), wind_direction: opt(&pr["windDirection"]), rain: opt(&pr["rain"]), wet: opt(&pr["wet"]), water: opt(&pr["water"]),
                    humidity: opt(&pr["humidity"]), mist: opt(&pr["mist"]), sun: opt(&pr["sun"]), temp_air: opt(&pr["tempAir"]), temp_road: opt(&pr["tempRoad"]),
                    rain_probability: opt(&pr["rainProbability"]), rain_variance: opt(&pr["rainVariance"]),
                    rain_amount_dynamic: b("rainAmountDynamic"), humidity_dynamic: b("humidityDynamic"), mist_dynamic: b("mistDynamic"),
                    rain_wetness_dynamic: b("rainWetnessDynamic"), rain_water_dynamic: b("rainWaterDynamic"), temp_air_dynamic: b("tempAirDynamic"), temp_road_dynamic: b("tempRoadDynamic"),
                    snow_size_scale: opt(&e["bwd"]["snowSizeScale"]), ash_size_scale: opt(&e["bwd"]["ashSizeScale"]), use_weather_particles: e["bwd"]["useWeatherParticles"].as_bool(),
                };
                env.set_time_of_day(n(&e["tod"]));
                ev += 1;
            }
            let pos = [n(&fr["pos"][0]), n(&fr["pos"][1]), n(&fr["pos"][2])];
            let eye = [n(&fr["eye"][0]), n(&fr["eye"][1]), n(&fr["eye"][2])];
            let look = [n(&fr["look"][0]), n(&fr["look"][1]), n(&fr["look"][2])];
            let dt = n(&fr["dt"]);
            let time = n(&fr["time"]);
            let interior = fr["view"].as_str().unwrap() == "cockpit";
            let browser = env.browser;
            let speed = n(&fr["speed"]);
            let mut r = || rng.next();
            let mut roof_cb = || {
                let kind = if (((pos[2] / 400.0).floor() as i64 % 3) + 3) % 3 == 0 { 0.8 * 0.75 } else { 0.0 };
                compute_roof_probe(pos, eye, look, true, kind, &mut |a| analytic_ray(a))
            };
            let mut rain_cb = |w: &WeatherPreset| -> f64 {
                let mut probe = |p: crate::rain_update::Probe| analytic_ray(p.args).is_finite();
                let mut ri = RainInput {
                    dt: clamp(dt, 0.0, 0.1), time, position: Some(pos), speed, eye, browser, core_ray: true, render_ray: false,
                    glass_id: 0, glass_panes: 0, glass_origins: &[], contacts: None, probe: &mut probe,
                };
                rain.update(w, &mut ri).rain_exposure
            };
            let mut input = UpdateInput {
                dt, time, interior, map_present: true, native_position_present: true, route_tunnel: false,
                roof_probe: Some(&mut roof_cb), rain: &mut rain_cb, native_y: Some(pos[1]), lamp_sum: None, pp_filter: Some(pp.clone()), rng: &mut r,
            };
            let o = env.update(&mut input);
            compare_frame(&o, &env, fr, i);
            near(env.look_visibility, n(&fr["lookVis"]), "lookVis", i);
            near(env.rain_exposure, n(&fr["rainExposure"]), "rainExposure", i);
        }
    }
}
