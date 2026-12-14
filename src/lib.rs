#![recursion_limit = "512"]
mod cabin_grid;
mod dds;
mod driver;
mod map;
mod map_layers;
mod neck;
mod script_neck;
mod physics;
mod ground_fog;
mod rain3d;
mod weather_particles;
mod rain_puddles;
mod rain_splashes;
mod rest_hold;
#[allow(dead_code)]
mod cabin_fog;
mod cabin_lighting;
#[allow(dead_code)]
mod csp_rain;
mod pure_dynamics;
mod rain_update;
mod weather_presets;
mod world_env_update;
mod world_env_wasm;
mod world_env;
mod world_env_data;
mod renderer;
mod tire_smoke;
mod traffic;
mod traffic_wreck;

use driver::DriverRig;
mod controls;
mod acoustics;
mod gzip;
mod map_tiles;
mod car_loader;
mod car_glue;
mod driver_loader;
mod traffic_loader;
mod traffic_glue;
mod map_stream;
mod meshopt;
mod car_lightmap;
mod gpu_profiler;
mod cloud_field;
mod gamepad;
mod glass_rain;
mod glass_consumer;
mod windscreen_particles;
mod cloud_lighting;
mod frame_clock;
mod browser_loop;
mod instruments;
use glam::{EulerRot, Mat4, Quat, Vec3};
use std::collections::HashMap;

const R35_EYE: Vec3 = Vec3::new(-0.369656, 1.1144, 0.23748);
use map::{Frustum, GpuLight, LightIndex, MapManifest};
use neck::NeckFx;
use physics::PhysicsWorld;
use renderer::{DayLighting, Renderer, TileDrawGroup};
use serde::Deserialize;
use traffic::{TrafficInstance, TrafficProfile, TrafficWorld};
use wasm_bindgen::prelude::*;

/// vehicle.js `engineForce`/`tickVehicleEffects` sinyal otomatik iptali (birebir):
/// seyahat her kare `|yawRate|*dt` birikir; sinyal açıkken seyahat > 0.06 ve
/// direksiyon (`|steer| < 0.03`) ile sapma hızı (`|yawRate| < 0.02`) düzeldiyse
/// sinyal kapanır. Dörtlü flaşör bu yolla kapanmaz (çağıran `signal != 0` ister).
fn signal_autocancel(signal: i8, travel: f32, steer: f32, yaw_rate: f32, dt: f32) -> (i8, f32) {
    let next_travel = travel + yaw_rate.abs() * dt.max(0.0);
    if signal != 0 && next_travel > 0.06 && steer.abs() < 0.03 && yaw_rate.abs() < 0.02 {
        (0, 0.0)
    } else {
        (signal, next_travel)
    }
}

/// vehicle.js `vehicleCommand` shiftUp/shiftDown giriş kilitleri (fizik yolunda
/// `shiftRequest` öncesi uygulananlar, birebir):
/// - vites değişirken (`p.shifting`) yeni istek yok ("VİTES DEĞİŞİYOR");
/// - R/N hedefi (`next <= 0`) yalnız `|hız| <= 2 m/s` ("R / N İÇİN ÖNCE YAVAŞLA");
/// - manuel debriyajda (`autoClutch` kapalı) debriyaj basılı değilse ve
///   `|hız| > 2 m/s` istek yok ("DEBRİYAJ · SHIFT");
/// - hedef `[-1, 6]` aralığına kısılır; vites değişmiyorsa istek düşer.
/// Debriyaj sinyali maske biti 32'dir (basılı/bırakık); JS `v.clutch`
/// yumuşatması (0.7 eşiği, 15/sn) burada korunmaz, basılı anında geçiş sayılır.
fn gate_gear_pulse(pulse: i32, gear: i32, shifting: bool, speed_mps: f32, clutch_held: bool, auto_clutch: bool) -> i32 {
    if pulse == 0 || shifting {
        return 0;
    }
    let next = (gear + pulse.signum()).clamp(-1, 6);
    if next == gear {
        return 0;
    }
    if next <= 0 && speed_mps.abs() > 2.0 {
        return 0;
    }
    if !auto_clutch && !clutch_held && speed_mps.abs() > 2.0 {
        return 0;
    }
    pulse.signum()
}

#[derive(Deserialize)]
struct JsTileGroup {
    material: u32,
    index_start: u32,
    index_count: u32,
    base_vertex: i32,
}

#[derive(Deserialize)]
struct JsCarMaterial {
    id: u32,
    #[serde(default = "def_rgba")]
    base_color: [f32; 4],
    #[serde(default)]
    emissive: [f32; 3],
    #[serde(default = "def_rough")]
    roughness: f32,
    #[serde(default)]
    metallic: f32,
    #[serde(default)]
    alpha_test: f32,
    #[serde(default)]
    double_sided: bool,
    #[serde(default)]
    transparent: bool,
    #[serde(default)]
    is_glass: bool,
    #[serde(default)]
    decal_mode: bool,
    #[serde(default)]
    decal_over_detail: bool,
    #[serde(default = "def_paint")]
    paint_color: [f32; 3],
    #[serde(default = "def_neg")]
    tex_id: i32,
    #[serde(default = "def_neg")]
    detail_tex_id: i32,
    #[serde(default = "def_neg")]
    normal_tex_id: i32,
    #[serde(default = "def_neg")]
    mr_tex_id: i32,
    #[serde(default = "def_one")]
    detail_repeat: f32,
    #[serde(default)]
    detail_amount: f32,
    #[serde(default)]
    is_interior: bool,
    #[serde(default = "def_neg")]
    mirror_idx: i32,
    #[serde(default)]
    lamp_kind: u8,
    #[serde(default)]
    lamp_unmasked: bool,
    #[serde(default)]
    unlit: bool,
    #[serde(default)]
    glass_optics: [f32; 4],
    #[serde(default = "default_glass_tint")]
    glass_tint: [f32; 4],
    #[serde(default)]
    cabin_receiver: bool,
    #[serde(default)]
    polygon_offset: bool,
}

fn def_rgba() -> [f32; 4] { [1.0, 1.0, 1.0, 1.0] }
fn def_rough() -> f32 { 0.5 }
fn def_one() -> f32 { 1.0 }
fn default_glass_tint() -> [f32; 4] { [0.0, 1.0, 1.0, 1.0] }
fn def_paint() -> [f32; 3] { [0.06, 0.06, 0.07] }
fn def_neg() -> i32 { -1 }

const SHIFT_DURATION: f32 = 0.702;

#[derive(Deserialize)]
struct PaddleClip {
    parent: [f32; 16],
    base: [f32; 16],
    frames: Vec<[f32; 10]>,
}

impl PaddleClip {
    fn delta(&self, phase: f32) -> Mat4 {
        let frame = phase.clamp(0.0, 1.0) * (self.frames.len() - 1) as f32;
        let first = frame as usize;
        let a = &self.frames[first];
        let b = &self.frames[(first + 1).min(self.frames.len() - 1)];
        let alpha = frame.fract();
        let rotation = Quat::from_slice(a).normalize().slerp(Quat::from_slice(b).normalize(), alpha);
        let translation = Vec3::from_slice(&a[4..]).lerp(Vec3::from_slice(&b[4..]), alpha);
        let scale = Vec3::from_slice(&a[7..]).lerp(Vec3::from_slice(&b[7..]), alpha);
        Mat4::from_cols_array(&self.parent) * Mat4::from_scale_rotation_translation(scale, rotation, translation)
            * Mat4::from_cols_array(&self.base).inverse()
    }
}

#[derive(Default, Clone)]
struct FogWeather {
    is_pure: bool,
    kinds: Vec<String>,
    humidity: f64,
    mist: f64,
    wind: f64,
    color: [f32; 3],
}

#[wasm_bindgen]
pub struct Engine {
    renderer: Renderer,
    physics: PhysicsWorld,
    traffic: TrafficWorld,
    neck: NeckFx,
    script_neck: Option<script_neck::ScriptNeck>,
    driver: DriverRig,
    traffic_instances: Vec<TrafficInstance>,
    traffic_ranges: Vec<(usize, u32, u32)>,
    lights: Option<LightIndex>,
    active_lights: Vec<GpuLight>,
    elapsed: f32,
    trip_km: f32,
    last_cpu_ms: f32,
    spawn_pos: Vec3,
    spawn_heading: f32,
    steer_pivot: Vec3,
    steer_axis: Vec3,
    rpm_pivot: Vec3,
    speed_pivot: Vec3,
    fuel_pivot: Vec3,
    water_pivot: Vec3,
    needle_axes: [Vec3; 4],
    water_temperature: f32,
    paddles: [Option<PaddleClip>; 4],
    wipers: [Option<PaddleClip>; 2],
    wiper_phase: f32,
    /// `glass-rain.js` `state.wiperOn` karşılığı (0/1): silecek fazı bu karede
    /// ilerledi (`moving`, faz farkı) veya çalıştırılıyor (`rate > 0`:
    /// `mode`/`rain > 0.08`). `update_wipers` içinde gerçek fazdan hesaplanır;
    /// su uniformunun `waterWipers` girdisidir.
    wiper_on: f32,
    /// WHEEL_LF/RF/LR/RR düğümü: (ata dünya matrisi, dinlenme dünya matrisi)
    wheel_nodes: [Option<(Mat4, Mat4)>; 4],
    wheel_rest_rotation: [Option<f32>; 4],
    /// car-model.js brakeDiscs[i].glow
    disc_glow: [f32; 4],
    /// vehicle.js backfire (kalan süre), cooldown, charge, armed; exhaust-flames.js süresi
    flame_remaining: f32,
    tire_smoke: tire_smoke::TireSmoke,
    remote_players: Vec<f32>,
    remote_wheel_spin: [f32; 11],
    remote_steer_sign: f32,
    remote_player_skins: HashMap<u32, String>,
    car_matrix: Mat4,
    carlight_state: (bool, f32),
    last_native_pos: Vec3,
    acoustic_zones: Vec<acoustics::Zone>,
    audio_next_probe: f64,
    audio_occlusion: [f64; 2],
    rain3d: rain3d::Rain3d,
    lightning: [f32; 9], // aktif, yön xyz, renk rgb, seed, boyut
    lightning_time: f32,
    lightning_rng: u32,
    rain_strength: f32,
    rain_wind: rain3d::RainWind,
    collision_epoch: u32,
    collision_seen: u32,
    smoke_debug: f32,
    flame_duration: f32,
    backfire_cooldown: f32,
    backfire_charge: f32,
    backfire_armed: bool,
    car_wet_fading: f32,
    last_gear: Option<i32>,
    shift: Option<(usize, f32)>,
    instruments: instruments::Instruments,
    /// `audio_frame()` temas karesinde biriken sarsıntı tepmesi (darbe 1.0,
    /// kaldırım sürtmesi 0.15); `update_instruments()` tüketir (sıfırlar).
    /// instruments.rs flaşı kareler arası sönümü kendi yapar.
    shake: f32,
    controls: controls::Controls,
    camera_mode: u8, // cockpit, chase, bonnet, bumper, exterior
    orbit_angle: f32,
    orbit_distance: f32,
    chase_offset: Option<Vec3>,
    fov_deg: f32,
    cam_offset: Vec3,
    cam_pitch_deg: f32,
    cam_yaw_deg: f32,
    look_yaw: f32,
    look_pitch: f32,
    headlight_anchors: Option<[Vec3; 2]>,
    roof_timer: f32,
    particles: weather_particles::WeatherParticles,
    particle_params: [f64; 10],
    puddles: rain_puddles::RainPuddles,
    splashes: rain_splashes::RainSplashes,
    splash_weather: [f64; 2],
    ground_fog: Option<ground_fog::GroundFog>,
    fog_weather: FogWeather,
    fog_clock: f64,
    cabin_meshes: Vec<(Vec<f64>, Option<Vec<u32>>)>,
    cabin_info: String,
    cabin_data: Option<cabin_lighting::CabinLighting>,
    cabin_grid: cabin_grid::CabinGrid,
    /// `glass_rain.rs` altı pane verisi: `car_loader` gerçek glTF camlarından
    /// üretir, render bağlantısı yapılana kadar burada korunur (GPU'ya dokunmaz).
    pub(crate) glass_rain_panes: Vec<car_loader::GlassRainPane>,
    /// Gerçek silecek lastik uçları (`car_loader::WiperBlade`, SUB1 bbox +
    /// dinlenme mesh dünyası). Animasyonlu uç üretimde
    /// `wipers[side].delta(faz) * mesh_world * local` ile bulunur; burada
    /// yalnız korunur (GPU'ya dokunmaz).
    pub(crate) wiper_blades: Vec<car_loader::WiperBlade>,
    /// `windscreen-particles.js` boncuk simi: gerçek pane çerçeveleri +
    /// gerçek yağmur izleri ile beslenir (`step_windscreen`). Yağmur beslenene
    /// kadar kuru ve boştur (uydurma emisyon yok).
    windscreen: windscreen_particles::WindscreenParticles,
    /// WorldEnv'den gelen gerçek kare yağmuru (`RainOut::local_rain`) ve barınak
    /// pozu (`RainOut::rain_exposure`); ikisi de beslenene kadar 0/1.
    windscreen_rain: f64,
    windscreen_exposure: f64,
    /// 30 Hz kadans birikimi (`GlassWater::due`).
    windscreen_accum: f64,
    /// Gerçek pencere açıklığı (`car-model.js` `windows.{driver,passenger}`, 0 kapalı).
    /// Referans ilk değeri `0`; yalnız gerçek UI/host girdisiyle değişir.
    window_driver: f64,
    window_passenger: f64,
    /// `glass-rain.js` `lastSpeed` izi: boyuna ivme için önceki kare hızı (m/s).
    /// İlk karede `None` → ivme 0 (referans `lastSpeed === undefined` kuralı).
    last_speed_mps: Option<f64>,
    /// Son hesaplanan boyuna/yanal ivme (m/s², ±25 kırpılmış):
    /// `glass-rain.js` `state.longitudinal` / `state.lateral` karşılığı.
    last_longitudinal: f64,
    last_lateral: f64,
    /// Pane eksenlerine izdüşmüş atalet (`PANE_NAMES` sırası, `[yatay, dikey]`):
    /// `glass-rain.js` `state.paneAccel` + `glass-water.js` `paneAccel0..5`
    /// karşılığı (uniform yazımında `clampAccel` ile ±25).
    pane_accel: [[f64; 2]; 6],
    /// Silecek dilimi geçmişi (`glass-water.js` `lastBlade` anlık görüntüsü,
    /// sim kadansında): JS dilim sırası `[0]` = sağ, `[1]` = sol.
    /// `None` = ilk kare / bağlı değil (referans `ready` bayrağı: ilk bağda
    /// `previous = current`, süpürme yok).
    blade_prev: [Option<[f64; 4]>; 2],
    /// Atalet en az bir kez gerçek hızdan hesaplandı mı (tanı kapısı).
    glass_accel_valid: bool,
    rig_hold: rest_hold::RestHold,
    camera_hold: rest_hold::RestHold,
    last_cam: [f32; 6],
    roof_covered: f32,
    look_visibility: f32,
    roof_native: [f32; 3],
    headlight_mode: u8, // 0 = off, 1 = low, 2 = high
    signal: i8,
    hazards: bool,
    /// vehicle.js `v.turnTravel`: sinyal açıkken biriken |yawRate|*dt; dönüş bitince otomatik iptal.
    turn_travel: f32,
    day: DayLighting,
    time_of_day: u16,
    player_collision: bool,
    traffic_collision: bool,
    mp_traffic_mode: u8,
}

#[wasm_bindgen]
impl Engine {
    #[cfg(target_arch = "wasm32")]
    /// `internal_w/h`: iç render boyutu. Referans 1920x1080 (FIXED_RENDER_SIZE); daha büyüğü FSR'dan önce daha çok piksel çizer.
    pub async fn create(canvas: web_sys::HtmlCanvasElement, internal_w: u32, internal_h: u32, grid_meta: Vec<i32>, grid_data: Vec<f32>) -> Result<Engine, JsValue> {
        console_error_panic_hook::set_once();
        let renderer = Renderer::new(canvas, internal_w, internal_h, &grid_meta, &grid_data)
            .await
            .map_err(|e| JsValue::from_str(&e))?;
        Ok(Engine {
            renderer,
            physics: PhysicsWorld::new(),
            traffic: TrafficWorld::new(),
            neck: NeckFx::new(),
            script_neck: None,
            driver: DriverRig::empty(),
            traffic_instances: Vec::with_capacity(traffic::MAX_TRAFFIC_INSTANCES),
            traffic_ranges: Vec::with_capacity(40),
            lights: None,
            active_lights: Vec::with_capacity(map::MAX_NEARBY_LIGHTS),
            elapsed: 0.0,
            trip_km: 0.0,
            last_cpu_ms: 0.0,
            spawn_pos: Vec3::new(0.0, 23.724, 0.0),
            spawn_heading: 0.3757,
            steer_pivot: Vec3::new(-0.377, 0.78, -0.35),
            steer_axis: Vec3::Z,
            rpm_pivot: Vec3::ZERO,
            speed_pivot: Vec3::ZERO,
            fuel_pivot: Vec3::ZERO,
            water_pivot: Vec3::ZERO,
            needle_axes: [Vec3::NEG_Z; 4],
            water_temperature: 76.0,
            paddles: [None, None, None, None],
            wipers: [None, None],
            wiper_phase: 0.0,
            wiper_on: 0.0,
            wheel_nodes: [None; 4],
            wheel_rest_rotation: [None; 4],
            disc_glow: [0.0; 4],
            flame_remaining: 0.0,
            tire_smoke: tire_smoke::TireSmoke::new(),
            remote_players: Vec::new(),
            remote_wheel_spin: [0.0; 11],
            remote_steer_sign: 1.0,
            remote_player_skins: HashMap::new(),
            car_matrix: Mat4::IDENTITY,
            carlight_state: (false, 0.0),
            last_native_pos: Vec3::ZERO,
            acoustic_zones: Vec::new(),
            audio_next_probe: 0.0,
            audio_occlusion: [0.0; 2],
            rain3d: rain3d::Rain3d::new(),
            lightning: [0.0; 9],
            lightning_time: 0.0,
            lightning_rng: 0x2545_F491,
            rain_strength: 0.0,
            rain_wind: rain3d::RainWind::new(),
            collision_epoch: 0,
            collision_seen: 0,
            smoke_debug: 0.0,
            flame_duration: 0.0,
            backfire_cooldown: 0.0,
            backfire_charge: 0.0,
            backfire_armed: false,
            car_wet_fading: 1.0,
            last_gear: None,
            shift: None,
            instruments: instruments::Instruments::default(),
            shake: 0.0,
            controls: controls::Controls::default(),
            camera_mode: 0,
            orbit_angle: 0.0,
            orbit_distance: 5.5,
            chase_offset: None,
            fov_deg: 85.0,
            cam_offset: Vec3::ZERO,
            cam_pitch_deg: -1.9,
            cam_yaw_deg: 0.0,
            look_yaw: 0.0,
            look_pitch: 0.0,
            headlight_anchors: None,
            roof_timer: 1.0,
            particles: weather_particles::WeatherParticles::new(),
            particle_params: [0.0; 10],
            puddles: rain_puddles::RainPuddles::new(),
            splashes: rain_splashes::RainSplashes::new(),
            splash_weather: [0.0; 2],
            ground_fog: None,
            fog_weather: FogWeather::default(),
            fog_clock: 0.0,
            cabin_meshes: Vec::new(),
            cabin_info: String::new(),
            cabin_data: None,
            cabin_grid: cabin_grid::CabinGrid::new(),
            glass_rain_panes: Vec::new(),
            wiper_blades: Vec::new(),
            windscreen: windscreen_particles::WindscreenParticles::with_defaults(),
            windscreen_rain: 0.0,
            windscreen_exposure: 1.0,
            windscreen_accum: 0.0,
            window_driver: 0.0,
            window_passenger: 0.0,
            last_speed_mps: None,
            last_longitudinal: 0.0,
            last_lateral: 0.0,
            pane_accel: [[0.0; 2]; 6],
            blade_prev: [None, None],
            glass_accel_valid: false,
            rig_hold: rest_hold::RestHold::new(0.0005, 0.0004),
            camera_hold: rest_hold::RestHold::new(0.0003, 0.0003),
            last_cam: [0.0; 6],
            roof_covered: 0.0,
            look_visibility: 1.0,
            roof_native: [0.0; 3],
            headlight_mode: 0,
            signal: 0,
            hazards: false,
            turn_travel: 0.0,
            day: DayLighting::default(),
            time_of_day: 19 * 60 + 10,
            player_collision: true,
            traffic_collision: true,
            mp_traffic_mode: 0,
        })
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.renderer.resize(width, height);
    }

    /// Sağ tık / sağ çubukla etrafa bakma (radyan; referans `look`/`lookPitch`, pozitif yaw = sola).
    pub fn set_look(&mut self, yaw: f32, pitch: f32) {
        self.look_yaw = yaw;
        self.look_pitch = pitch;
    }

    pub fn set_camera_yaw(&mut self, yaw_deg: f32) {
        self.cam_yaw_deg = yaw_deg.clamp(-45.0, 45.0);
    }

    pub fn control_event(&mut self, code: &str, down: bool) {
        self.controls.event(code, down);
    }

    pub fn clear_controls(&mut self) {
        self.controls = controls::Controls::default();
    }

    pub fn horn_pressed(&self) -> bool {
        self.controls.horn()
    }

    pub fn step_frame(&mut self, dt: f32, playing: bool, collision_ready: bool,
        pad: bool, handbrake: bool, shift: i32, throttle: f32, brake: f32, steer: f32,
        steering_speed: f32, steering_filter: f32, speed_sensitivity: f32) -> Result<(), JsValue> {
        if !playing {
            self.controls.shift = 0;
            return self.tick(0.0, 0, 0);
        }
        let dt = if collision_ready { dt } else { 0.0 };
        if pad {
            self.tick_pad_controls(dt, handbrake, shift, throttle, brake, steer, steering_speed, steering_filter, speed_sensitivity)
        } else {
            self.tick_controls(dt, shift)
        }
    }

    pub fn tick_controls(&mut self, dt: f32, pad_shift: i32) -> Result<(), JsValue> {
        let pending = std::mem::take(&mut self.controls.shift);
        // drive-physics.js: boşta kolun vites kenarı klavye sürüşünde de işler.
        let mask = self.controls.mask();
        let pulse = self.gate_gear(pending + pad_shift, mask);
        self.tick(dt, mask, pulse)
    }

    pub fn tick_pad_controls(&mut self, dt: f32, handbrake: bool, shift: i32,
        throttle: f32, brake: f32, steer: f32,
        steering_speed: f32, steering_filter: f32, speed_sensitivity: f32) -> Result<(), JsValue> {
        let kb = self.controls.mask();
        let pending = std::mem::take(&mut self.controls.shift);
        // drive-physics.js pedal birleşimi: klavye gazı basılıysa 1, yoksa kol gazı.
        // Klavye bitleri maskeye girer; bridge (use_pad_steering + gas/brake koruması)
        // kimin yönettiğine karar verir.
        let pedal = if kb & 1 != 0 { 1.0 } else { throttle };
        let mask = (if handbrake { 16 } else { 0 }) | kb;
        let pulse = self.gate_gear(pending + shift, mask);
        self.tick_gamepad(dt, mask, pulse,
            steer, pedal, brake, steering_speed, steering_filter, speed_sensitivity)
    }

    /// vehicle.js `vehicleCommand` shiftUp/shiftDown: manuel kol vitesi
    /// otomatiği kapatır, ardından giriş kilitleri (`gate_gear_pulse`)
    /// çekirdeğe giden isteği eler. Telemetri bir önceki karenindir
    /// (JS `p.gear`/`p.shifting` ile aynı).
    fn gate_gear(&mut self, pulse: i32, mask: u32) -> i32 {
        if pulse == 0 {
            return 0;
        }
        self.physics.set_transmission_auto(false);
        let t = &self.physics.telemetry;
        gate_gear_pulse(pulse, t.gear, t.shifting, t.speed_mps, mask & 32 != 0, self.physics.auto_clutch())
    }

    /// vehicle.js `transmission` karşılığı (web/main.js sahibine API):
    /// otomatik vites çekirdek `auto_shifter` yardımını açar/kapatır.
    pub fn set_transmission_auto(&mut self, auto: bool) {
        self.physics.set_transmission_auto(auto);
    }

    /// vehicle.js `clutchAssist` karşılığı (web/main.js sahibine API).
    pub fn set_auto_clutch(&mut self, on: bool) {
        self.physics.set_auto_clutch(on);
    }

    /// drive-physics.js: kol yolundayken kare başına çağrılır (değişince değil).
    pub fn apply_gamepad_race_tuning(&mut self, return_speed: f32, reversal_speed: f32,
        force: f32, damping: f32, feedback: f32, feedback_same: f32,
        feedback_opposite: f32, feedback_gamma: f32) {
        shutoko_physics_bridge::driving::drive_gamepad_race_tuning(return_speed, reversal_speed,
            force, damping, feedback, feedback_same, feedback_opposite, feedback_gamma, 1.0, 1.0, 1.0);
    }

    /// drive-physics.js setScriptFrame: CSP betiği kare süresini her kare ister.
    pub fn gamepad_script_dt(&mut self, dt: f32) {
        shutoko_physics_bridge::driving::drive_gamepad_script_dt(dt);
    }

    pub fn cycle_headlights(&mut self) -> u8 {
        self.set_headlight_mode(self.headlight_mode + 1);
        self.headlight_mode
    }

    pub fn cycle_camera(&mut self, exterior: bool) -> u8 {
        let next = match (exterior, self.camera_mode) {
            (true, 0) => 4,
            (false, mode @ 0..=2) => mode + 1,
            _ => 0,
        };
        self.set_camera_mode(next);
        next
    }

    pub fn update_look(&mut self, dt: f32, mouse: bool, x: f32, y: f32) {
        let (yaw, pitch, rate) = if mouse {
            (x, y, 28.0)
        } else {
            (-x * 1.35, -y * if y > 0.0 { 1.05 } else { 0.45 }, 14.0)
        };
        let blend = 1.0 - (-rate * dt).exp();
        self.look_yaw += (yaw - self.look_yaw) * blend;
        self.look_pitch += (pitch - self.look_pitch) * blend;
    }

    pub fn update_wipers(&mut self, dt: f64, mode: u8, rain: f64, wet: f32, water: f32) -> f64 {
        let rate = match mode {
            2 => 1.55,
            1 => 0.95,
            _ if rain > 0.08 => 0.85,
            _ => 0.0,
        };
        let mut phase = self.wiper_phase as f64;
        if rate > 0.0 {
            phase = (phase + dt * rate) % 1.0;
        } else if phase > 0.002 {
            phase = (phase - dt * 1.4).max(0.0);
        }
        // Referans `glass-rain.js`: `wiperOn = moving || wipers > 0`
        // (`moving` = faz bu karede ilerledi). Burada `rate > 0` çalıştırma
        // karşılığıdır; faz sönümlenirken de `moving` ile 1 kalır.
        let moving = (phase - self.wiper_phase as f64).abs() > 1e-9;
        self.wiper_on = if moving || rate > 0.0 { 1.0 } else { 0.0 };
        self.set_weather_fx(rain as f32, wet, water, phase as f32);
        phase
    }

    // web/main.js reuses the same two typed arrays across frames. No WASM heap views.
    pub fn read_pose(&self, out: &js_sys::Float64Array) {
        let t = &self.physics.telemetry;
        let p = t.native_pos;
        out.copy_from(&[p.x as f64, p.y as f64, p.z as f64, t.heading as f64, t.speed_mps as f64]);
    }

    pub fn invalidate_instruments(&mut self) {
        self.instruments.invalidate();
    }

    pub fn update_instruments(&mut self, dt: f64, now: f64) -> u32 {
        let t = &self.physics.telemetry;
        // Temas tepmesi bu karede tüketilir; flaş sönümü instruments.rs içindedir
        // (simulation.js p.shake: temas karede yükselir, karede 2/sn söner).
        let bump = self.shake;
        self.shake = 0.0;
        let changed = self.instruments.update(instruments::Sample {
            gear: t.gear,
            kmh: (t.speed_mps * 3.6) as f64,
            rpm: t.rpm as f64,
            trip: self.trip_km as f64,
            boost: t.turbo as f64,
            gas: t.gas_pedal as f64,
            crashes: self.traffic.crashes,
            shake: bump as f64,
        }, dt);
        changed | ((self.instruments.map_due(now) as u32) << 12)
    }

    pub fn instrument_text(&self, index: usize) -> String {
        self.instruments.text(index)
    }

    pub fn read_frame(&self, out: &js_sys::Float64Array) {
        let t = &self.physics.telemetry;
        let mut data = [0.0; 51];
        data[..24].copy_from_slice(&[
            t.native_pos.x as f64, t.native_pos.y as f64, t.native_pos.z as f64,
            t.heading as f64, t.speed_mps as f64, (t.speed_mps * 3.6) as f64,
            t.rpm as f64, t.gear as f64, t.throttle as f64, t.brake_pedal as f64,
            t.turbo as f64, t.gas_pedal as f64, self.trip_km as f64,
            t.shifting as u8 as f64, self.shift.is_some() as u8 as f64,
            t.limiter_active as u8 as f64, self.flame_remaining as f64,
            self.traffic.crashes as f64, self.last_cpu_ms as f64,
            self.renderer.last_draw_calls as f64, self.renderer.last_visible_tiles as f64,
            self.renderer.tiles.len() as f64, self.active_lights.len() as f64,
            self.traffic_instances.len() as f64,
        ]);
        for (dst, wheel) in data[24..48].chunks_exact_mut(6).zip(t.wheels.iter()) {
            dst.copy_from_slice(&wheel.map(f64::from));
        }
        data[48] = t.steer_angle as f64;
        data[49] = t.body_pitch as f64;
        data[50] = t.body_roll as f64;
        out.copy_from(&data);
    }

    pub fn enable_script_neck(&mut self, tracking: f32, force: f32) {
        let mut neck = script_neck::ScriptNeck::default();
        neck.gains = [tracking.clamp(0., 1.), force.clamp(0., 1.)];
        self.script_neck = Some(neck);
    }

    pub fn set_neck_road(&mut self, distance: f32, forward: f32, side: f32, x: f32, y: f32, z: f32) {
        if let Some(neck) = self.script_neck.as_mut() {
            neck.road = (distance >= 0.).then_some((distance, forward, side, Vec3::new(x,y,z)));
        }
    }

    pub fn set_camera_mode(&mut self, mode: u8) {
        self.camera_mode = if mode <= 4 { mode } else { 0 };
        if self.camera_mode != 1 {
            self.chase_offset = None;
        }
    }

    pub fn zoom_exterior(&mut self, delta: f32) {
        self.orbit_distance = (self.orbit_distance + delta * 0.008).clamp(3.4, 9.0);
    }

    pub fn set_tyre_compound(&mut self, index: u32) -> bool {
        self.physics.select_compound(index)
    }

    pub fn tyre_indices(&self) -> Vec<f32> {
        self.physics.tyre_indices().to_vec()
    }

    pub fn set_camera_settings(&mut self, fov: f32, ox: f32, oy: f32, oz: f32, pitch_deg: f32, neck_on: bool) {
        self.fov_deg = fov.clamp(40.0, 120.0);
        // Referans camera-settings.js sınırları: ofsetler ±0.5 m, pitch/yaw ±45°
        self.cam_offset = Vec3::new(ox.clamp(-0.5, 0.5), oy.clamp(-0.5, 0.5), oz.clamp(-0.5, 0.5));
        self.cam_pitch_deg = pitch_deg.clamp(-45.0, 45.0);
        self.neck.enabled = neck_on;
    }

    pub fn set_time_of_day(
        &mut self, minute: u16, daylight: f32, moon_visibility: f32, sun: &[f32], moon: &[f32], top: &[f32],
        bottom: &[f32], pollution: &[f32], sun_color: &[f32], sun_visibility: f32,
    ) -> Result<(), JsValue> {
        let vector = |values: &[f32]| -> Result<[f32; 4], JsValue> {
            let components: [f32; 3] = values.try_into().map_err(|_| JsValue::from_str("Expected three atmosphere components"))?;
            Ok(Vec3::from_array(components).extend(0.0).to_array())
        };
        let mut sun_dir = vector(sun)?;
        sun_dir[3] = daylight.clamp(0.0, 1.0);
        let mut moon_dir = vector(moon)?;
        moon_dir[3] = moon_visibility.clamp(0.0, 1.0);
        // sun_color.w: day-cycle sunVisibility (sunSprite/sunDisc opaklığı)
        let mut sun_color_v = vector(sun_color)?;
        sun_color_v[3] = sun_visibility.clamp(0.0, 1.0);
        self.day = DayLighting {
            sun_dir, moon: moon_dir, top: vector(top)?, bottom: vector(bottom)?,
            pollution: vector(pollution)?, sun_color: sun_color_v,
            hemi_sky: self.day.hemi_sky, hemi_ground: self.day.hemi_ground, moon_rgb: self.day.moon_rgb, sun_rgb: self.day.sun_rgb, fog: self.day.fog,
        };
        self.time_of_day = minute % 1440;
        Ok(())
    }

    /// world-environment.js: HemisphereLight/Moonlight/Sunlight, her biri renk × şiddet (doğrusal RGB).
    pub fn set_fog(&mut self, r: f32, g: f32, b: f32, density: f32) {
        self.day.fog = [r, g, b, density];
    }

    pub fn set_world_lights(&mut self, hemi_sky: &[f32], hemi_ground: &[f32], moon_rgb: &[f32], sun_rgb: &[f32]) -> Result<(), JsValue> {
        let vector = |values: &[f32]| -> Result<[f32; 4], JsValue> {
            let c: [f32; 3] = values.try_into().map_err(|_| JsValue::from_str("Expected three light components"))?;
            Ok(Vec3::from_array(c).extend(0.0).to_array())
        };
        self.day.hemi_sky = vector(hemi_sky)?;
        self.day.hemi_ground = vector(hemi_ground)?;
        self.day.moon_rgb = vector(moon_rgb)?;
        self.day.sun_rgb = vector(sun_rgb)?;
        Ok(())
    }

    /// [kapalılık(0..1), bakış görünürlüğü, araç yerel x, y, z] — world-environment.js roofTarget girdileri.
    /// [kamera konumu xyz, bakış yönü xyz] (araç merkezli sahne koordinatı; Three kamerasının dünya konumu/yönü).
    /// ground-fog.js: fast_lane.ai + manifest.anchor'dan billboard sis alanını kurar.
    pub fn init_ground_fog(&mut self, ai_bytes: &[u8], ax: f64, ay: f64, az: f64) -> usize {
        let Some(points) = ground_fog::parse_ai_line(ai_bytes) else { return 0 };
        let fog = ground_fog::GroundFog::new(&points, [ax, ay, az]);
        let count = fog.count();
        self.renderer.init_ground_fog(count);
        self.ground_fog = Some(fog);
        count
    }

    /// Yoğunluk >0.001 olunca hacim gürültüsünün (smoke3D.r8) yüklenmesi gerekir.
    pub fn ground_fog_wants_volume(&self) -> bool {
        self.ground_fog.as_ref().map(|f| f.wants_volume).unwrap_or(false)
    }

    pub fn set_ground_fog_volume(&mut self, data: &[u8]) {
        self.renderer.set_ground_fog_volume(256, data);
        if let Some(f) = self.ground_fog.as_mut() {
            f.wants_volume = false;
        }
    }

    /// kinds: ground-fog.js `[pure.id, sourceProfile.id, name, weather]` adayları (virgülle).
    pub fn set_ground_fog_weather(&mut self, is_pure: bool, kinds: &str, humidity: f64, mist: f64, wind: f64, r: f32, g: f32, b: f32) {
        self.fog_weather = FogWeather { is_pure, kinds: kinds.split(',').map(|s| s.to_string()).collect(), humidity, mist, wind, color: [r, g, b] };
    }

    /// rainWeatherState.rain (etkin yağmur) ve weather.water — rain-splashes.js update girdisi.
    pub fn set_splash_weather(&mut self, rain: f64, water: f64) {
        self.splash_weather = [rain, water];
    }

    /// world-environment.js: weatherParticles.update girdileri (snow, snowSize, ash, ashSize, rüzgâr x/z, rüzgâr m/s, açıkhava, performance.now, sis yoğunluğu).
    pub fn set_weather_particles(&mut self, snow: f64, snow_size: f64, ash: f64, ash_size: f64, wind_x: f64, wind_z: f64, wind_mps: f64, outdoor: f64, now_ms: f64, fog_density: f64) {
        self.particle_params = [snow, snow_size, ash, ash_size, wind_x, wind_z, wind_mps, outdoor, now_ms, fog_density];
    }

    pub fn camera_state(&self) -> Vec<f32> {
        self.last_cam.to_vec()
    }

    /// Fizik çekirdeği ışın sorgusu (map.physics.core.track_ray_distance): isabet yoksa sonsuz.
    pub fn world_ray(&self, ox: f32, oy: f32, oz: f32, dx: f32, dy: f32, dz: f32, length: f32) -> f32 {
        physics::PhysicsWorld::world_ray(Vec3::new(ox, oy, oz), Vec3::new(dx, dy, dz), length)
    }

    pub fn roof_probe(&self) -> Vec<f32> {
        vec![self.roof_covered, self.look_visibility, self.roof_native[0], self.roof_native[1], self.roof_native[2]]
    }

    /// Ölçüm anahtarı: FXAA ve FSR geçişlerini ayrı ayrı kapatır.
    pub fn set_post_debug(&mut self, fxaa: bool, fsr: bool) {
        self.renderer.set_post_debug(fxaa, fsr);
    }

    pub fn set_post_profile(&mut self, values: &[f32]) {
        self.renderer.set_post_profile(values);
    }

    pub fn set_exposure_env(&mut self, ambient: f32, up_visibility: f32) {
        self.renderer.set_exposure_env(ambient, up_visibility);
    }

    /// scene.js starMap/nebulaMap: ham RGBA (flipY=false).
    pub fn set_sky_textures(&mut self, sw: u32, sh: u32, stars: &[u8], nw: u32, nh: u32, nebula: &[u8], mw: u32, mh: u32, moon: &[u8]) {
        self.renderer.set_sky_textures(sw, sh, stars, nw, nh, nebula, mw, mh, moon);
    }

    /// starBrightness ve nebulaAmount (world-environment.js her kare).
    pub fn set_sky_stars(&mut self, star_brightness: f32, nebula_amount: f32) {
        self.renderer.set_sky_stars(star_brightness, nebula_amount);
    }

    pub fn set_cloud_noise_dds(&mut self, bytes: &[u8]) -> Result<(), JsValue> {
        self.renderer.set_cloud_noise_dds(bytes).map_err(|e| JsValue::from_str(&e))
    }

    /// Gerçek damla detayı (`/presets/csp/drops-detail.png` RGBA; `glass-refraction.js`
    /// `NoColorSpace` karşılığı). Boyut tutmazsa `Err` (yer tutucu korunur).
    pub fn set_glass_drop_detail(&mut self, w: u32, h: u32, rgba: &[u8]) -> Result<(), JsValue> {
        self.renderer.set_glass_drop_detail(w, h, rgba).map_err(|e| JsValue::from_str(&e))
    }

    pub fn set_clouds_v2_assets(&mut self, atlas: &[u8], aw: u32, ah: u32, noise: &[u8], nw: u32, nh: u32, nd: u32) -> Result<(), JsValue> {
        self.renderer.set_clouds_v2_assets(atlas, aw, ah, noise, nw, nh, nd).map_err(|e| JsValue::from_str(&e))
    }

    pub fn set_clouds_v2(&mut self, count: u32, uniforms: &[f32], instances: &[f32]) {
        self.renderer.set_clouds_v2(count, uniforms, instances);
    }

    pub fn set_sky_clouds(&mut self, values: &[f32]) {
        self.renderer.set_sky_clouds(values);
    }

    /// signal: -1 sol, 0 kapalı, 1 sağ.
    pub fn set_signals(&mut self, signal: i8, hazards: bool) {
        self.signal = signal.clamp(-1, 1);
        self.hazards = hazards;
        // vehicle.js left/right: yeni sinyal kolu seyahat sayacını sıfırlar.
        self.turn_travel = 0.0;
    }

    pub fn set_headlight_anchors(&mut self, lx: f32, ly: f32, lz: f32, rx: f32, ry: f32, rz: f32) {
        self.headlight_anchors = Some([Vec3::new(lx, ly, lz), Vec3::new(rx, ry, rz)]);
    }

    pub fn set_headlight_mode(&mut self, mode: u8) {
        self.headlight_mode = mode % 3;
    }

    pub fn tick_gamepad(
        &mut self,
        dt: f32,
        input_mask: u32,
        gear_pulse: i32,
        steer: f32,
        throttle: f32,
        brake: f32,
        steering_speed: f32,
        steering_filter: f32,
        speed_sensitivity: f32,
    ) -> Result<(), JsValue> {
        self.physics.sync_traffic(&self.traffic, &self.remote_bodies());
        self.physics.step_gamepad(dt, input_mask, gear_pulse, steer, throttle, brake,
            steering_speed, steering_filter, speed_sensitivity);
        self.render_frame(dt)
    }

    /// STEER_HR düğümünün yerel Z ekseni (araç uzayında); referans bu eksen etrafında döndürür.
    pub fn set_steer_axis(&mut self, x: f32, y: f32, z: f32) {
        self.steer_axis = Vec3::new(x, y, z).try_normalize().unwrap_or(Vec3::Z);
    }

    pub fn set_steer_pivot(&mut self, x: f32, y: f32, z: f32) {
        self.steer_pivot = Vec3::new(x, y, z);
    }

    /// car-model.js wheels: düğümün ata ve dinlenme dünya matrisleri (hub matrisi düğümün yerel konum/dönüşünü değiştirir).
    pub fn set_wheel_node(&mut self, idx: usize, parent: &[f32], world: &[f32]) {
        if idx < 4 && parent.len() == 16 && world.len() == 16 {
            self.wheel_nodes[idx] = Some((Mat4::from_cols_slice(parent), Mat4::from_cols_slice(world)));
        }
    }

    pub fn set_signal(&mut self, dir: i8) {
        self.signal = dir.clamp(-1, 1);
        // vehicle.js left/right: kolda her değişim seyahati sıfırlar (kapatma dahil; zararsız).
        self.turn_travel = 0.0;
    }

    pub fn set_hazards(&mut self, on: bool) {
        self.hazards = on;
        // vehicle.js hazards: her değişimde sinyali söndürür, seyahat sayacına dokunmaz.
        self.signal = 0;
    }

    pub fn set_mirror_bounds(&mut self, idx: usize, x0: f32, y0: f32, z0: f32,
        x1: f32, y1: f32, z1: f32) {
        let lo = Vec3::new(x0, y0, z0);
        let hi = Vec3::new(x1, y1, z1);
        if let Some(slot) = self.renderer.mirror_bounds.get_mut(idx) {
            *slot = (lo.is_finite() && hi.is_finite() && lo.cmple(hi).all()).then_some((lo, hi));
        }
    }

    pub fn set_mirror_geometry(&mut self, idx: u32, cx: f32, cy: f32, cz: f32, nx: f32, ny: f32, nz: f32) {
        self.renderer.set_mirror_geometry(idx as usize, Vec3::new(cx, cy, cz), Vec3::new(nx, ny, nz));
    }

    /// rain-haze.js ayarları: [yoğunluk, mesafe katsayısı, rüzgâr x, y, z].
    pub fn set_rain_haze(&mut self, intensity: f32, distance: f32, wind_x: f32, wind_y: f32, wind_z: f32) {
        self.renderer.set_rain_haze([intensity, distance, wind_x, wind_y, wind_z]);
    }

    /// Tanı: lastik dumanını zorla (1 = tam patinaj); 0 = referans formülü.
    pub fn set_smoke_debug(&mut self, strength: f32) {
        self.smoke_debug = strength;
    }

    /// world-environment.js `rainStrength` (ham yağış, rain3d girdisi) ve csp-rain.js rainVelocity (rüzgâr).
    pub fn set_rain3d_input(&mut self, rain: f32, vx: f32, vz: f32) {
        self.rain_strength = rain;
        self.rain_wind.velocity = [vx as f64, -19.0, vz as f64];
    }

    /// Tanı: bu karedeki çizilen rain3d damla sayısı.
    pub fn rain3d_count(&self) -> u32 {
        self.rain3d.count
    }

    /// csp-lightning.js strike(direction, color): yön.y >= .4 ise çizilmez.
    pub fn lightning_strike(&mut self, dx: f32, dy: f32, dz: f32, r: f32, g: f32, b: f32) {
        if dy >= 0.4 {
            return;
        }
        let mut rnd = || {
            self.lightning_rng ^= self.lightning_rng << 13;
            self.lightning_rng ^= self.lightning_rng >> 17;
            self.lightning_rng ^= self.lightning_rng << 5;
            (self.lightning_rng >> 8) as f32 / 16_777_216.0
        };
        let (seed, size) = (rnd(), 150.0 + 150.0 * rnd());
        self.lightning = [1.0, dx, dy, dz, r, g, b, seed, size];
        self.lightning_time = 0.0;
    }

    /// road-water.js update(dt, {wet, water}): yol su deposu ve saati.
    pub fn set_road_water(&mut self, wet: f32, water: f32, dt: f32) {
        self.renderer.set_road_water(wet, water, dt);
    }

    /// drive-physics.js takeAudioFrame: [grip×4, 3×(var, closing, scrape, x, y, z)] — temas konumu araç yerelinde.
    /// Temas verisi okunur okunmaz temizlenir (3 ms'lik çarpma kare arasında kaybolmaz).
    /// Aktif temas aynı karede sarsıntı tepmesini de kurar (road-audio.js
    /// `ContactAudio.update` darbe eşiği `closing >= 2/3.6` m/s → 1.0,
    /// altında kalan sürtme bordür kuralı → 0.15); `update_instruments` tüketir.
    pub fn audio_frame(&mut self) -> Vec<f32> {
        let frame: Vec<f32> = unsafe { std::slice::from_raw_parts(shutoko_physics_bridge::driving::drive_audio_frame_ptr(), 22).to_vec() };
        let mut out = vec![0.0f32; 22];
        out[0..4].copy_from_slice(&frame[0..4]);
        for i in 0..3 {
            let k = 4 + i * 6;
            if frame[k + 5] != 0.0 {
                let bump = if frame[k] >= 2.0 / 3.6 { 1.0 } else { 0.15 };
                self.shake = self.shake.max(bump);
            }
        }
        if frame[9] != 0.0 || frame[15] != 0.0 || frame[21] != 0.0 {
            let inv = self.car_matrix.inverse();
            for i in 0..3 {
                let k = 4 + i * 6;
                if frame[k + 5] == 0.0 {
                    continue;
                }
                // reference: world = (native.x - f[k+2], f[k+3], native.z - f[k+4]) sahne çerçevesine; yerel = matrisin tersi
                let scene = Vec3::new(self.last_native_pos.x - frame[k + 2], frame[k + 3], self.last_native_pos.z - frame[k + 4]);
                let local = inv.transform_point3(scene);
                out[k] = frame[k];
                out[k + 1] = frame[k + 1];
                out[k + 2] = local.x;
                out[k + 3] = local.y;
                out[k + 4] = local.z;
                out[k + 5] = 1.0;
            }
            shutoko_physics_bridge::driving::drive_audio_clear_contacts();
        }
        out
    }

    /// Aracın sahne çerçevesindeki dünya matrisi (kolon-öncelikli 16 float); ses tıkanıklığı sondaları için.
    /// acoustics.json içeriği (SFXSpace kutuları).
    pub fn set_acoustic_zones(&mut self, json: &str) {
        self.acoustic_zones = acoustics::parse_zones(json);
    }

    /// `environment_flat` düzeni: [amount, zoneIndex, kind, width, length, height, ...12 reverb].
    pub fn acoustic_environment(&self, x: f64, y: f64, z: f64) -> Vec<f64> {
        acoustics::environment_flat(&self.acoustic_zones, [x, y, z]).to_vec()
    }

    /// scene.js audioView(): FMOD dinleyicisi araba yerel uzayında + 200 ms'de bir rüzgâr/tekerlek tıkanıklığı.
    /// Düzen: [pos(3), forward(3), up(3), occWind, occWheel, ...environment_flat(18)].
    pub fn audio_spatial(&mut self, now_ms: f64) -> Vec<f64> {
        let [cpx, cpy, cpz, cfx, cfy, cfz] = self.last_cam.map(|v| v as f64);
        let np = self.physics.telemetry.native_pos;
        let (npx, npz) = (np.x as f64, np.z as f64);
        let listener = [npx - cpx, cpy, npz - cpz];
        let m: Vec<f64> = self.car_matrix.to_cols_array().iter().map(|v| *v as f64).collect();
        if now_ms >= self.audio_next_probe {
            self.audio_next_probe = now_ms + 200.0;
            let probe = |x: f64, y: f64, z: f64| -> f64 {
                let wx = m[0] * x + m[4] * y + m[8] * z + m[12];
                let wy = m[1] * x + m[5] * y + m[9] * z + m[13];
                let wz = m[2] * x + m[6] * y + m[10] * z + m[14];
                let (sx, sz) = (npx - wx, npz - wz);
                let (dx, dy, dz) = (listener[0] - sx, listener[1] - wy, listener[2] - sz);
                let length = (dx * dx + dy * dy + dz * dz).sqrt();
                if length < 0.05 { return 0.0; }
                let hit = physics::PhysicsWorld::world_ray(
                    Vec3::new(sx as f32, wy as f32, sz as f32), Vec3::new(dx as f32, dy as f32, dz as f32), length.min(40.0) as f32) as f64;
                if hit.is_finite() && hit < length - 0.04 { 1.0 } else { 0.0 }
            };
            self.audio_occlusion = [(probe(0.65, 1.05, 0.1) + probe(-0.65, 1.05, 0.1)) * 0.5, probe(0.0, 0.35, 0.0)];
        }
        let (dx, dy, dz) = (cpx - m[12], cpy - m[13], cpz - m[14]);
        let lx = m[0] * dx + m[1] * dy + m[2] * dz;
        let ly = m[4] * dx + m[5] * dy + m[6] * dz;
        let lz = m[8] * dx + m[9] * dy + m[10] * dz;
        let lfx = m[0] * cfx + m[1] * cfy + m[2] * cfz;
        let lfy = m[4] * cfx + m[5] * cfy + m[6] * cfz;
        let lfz = m[8] * cfx + m[9] * cfy + m[10] * cfz;
        let flen = { let l = (lfx * lfx + lfy * lfy + lfz * lfz).sqrt(); if l == 0.0 { 1.0 } else { l } };
        let fwd = [lfx / flen, lfy / flen, lfz / flen];
        let dot_up = fwd[1];
        let upv = [-fwd[0] * dot_up, 1.0 - fwd[1] * dot_up, -fwd[2] * dot_up];
        let upn = { let l = (upv[0] * upv[0] + upv[1] * upv[1] + upv[2] * upv[2]).sqrt(); if l == 0.0 { 1.0 } else { l } };
        let mut out = Vec::with_capacity(29);
        out.extend_from_slice(&[lx, ly, lz, fwd[0], fwd[1], fwd[2], upv[0] / upn, upv[1] / upn, upv[2] / upn,
            self.audio_occlusion[0], self.audio_occlusion[1]]);
        out.extend_from_slice(&acoustics::environment_flat(&self.acoustic_zones, listener));
        out
    }

    pub fn car_matrix(&self) -> Vec<f32> {
        self.car_matrix.to_cols_array().to_vec()
    }

    /// scene.js carLightMesh durumu; `data` yalnız doku değişince (64×64×4 float). visible = hazır && yağmur > .02.
    pub fn set_car_lightmap(&mut self, visible: bool, yaw: f32, data: Option<Vec<f32>>) {
        self.carlight_state = (visible, yaw);
        if let Some(d) = data {
            self.renderer.set_car_lightmap_data(&d);
        }
    }

    /// Rust içi çağrı: `set_car_lightmap` ile aynı, ama veri dilimi Rust belleğinden gelir (JS kopyası yok).
    pub(crate) fn set_car_lightmap_from(&mut self, visible: bool, yaw: f32, data: Option<&[f32]>) {
        self.carlight_state = (visible, yaw);
        if let Some(d) = data {
            self.renderer.set_car_lightmap_data(d);
        }
    }

    /// WebGPU timestamp-query ile geçiş başına GPU ms (kapalıyken maliyet yok). `gpu_profile_json`: {supported, frames, passes:[[ad, ortalama, son, adet]]}.
    /// [ana görünümde trafik üçgenleri, trafik draw call'ları]
    pub fn traffic_stats(&self) -> Vec<f64> {
        vec![self.renderer.traffic_stats.0 as f64, self.renderer.traffic_stats.1 as f64]
    }
    pub fn set_draw_mask(&mut self, mask: u32) {
        self.renderer.set_draw_mask(mask);
    }
    /// Deneysel `?opt=` maskesi -> `Renderer::set_opt_mask` -> `FrameUniform.dbg.y`.
    /// `0` iken varsayılan render davranışı değişmez.
    pub fn set_opt_mask(&mut self, mask: u32) {
        self.renderer.set_opt_mask(mask);
    }
    pub fn gpu_profile(&mut self, on: bool) {
        self.renderer.gpu_profile(on);
    }
    pub fn gpu_profile_json(&self) -> String {
        self.renderer.gpu_profile_json()
    }

    pub fn set_exposure_debug(&mut self, on: bool) {
        self.renderer.set_exposure_debug(on);
    }

    /// [exposure, maximumExposure, staticMix, yebis, cbe, aeMax, screenAvg, hasScreen, cubeAvg, lo, hi, hasCube, ...]
    pub fn exposure_debug(&self) -> Vec<f32> {
        self.renderer.exposure_debug()
    }

    pub fn set_rain_haze_noise(&mut self, bytes: &[u8]) {
        self.renderer.set_rain_haze_noise(bytes);
    }

    pub fn set_weather_fx(&mut self, rain: f32, wet: f32, water: f32, wiper_phase: f32) {
        self.wiper_phase = wiper_phase;
        // car-wetness.js advanceFading: 30s drying under roof / 2s recovery in open rain
        let target_fade = if rain > 0.02 { 0.0 } else { 1.0 };
        let dt_est = 1.0 / 60.0;
        if target_fade < 0.5 {
            self.car_wet_fading = (self.car_wet_fading - dt_est / 2.0).max(0.0);
        } else {
            self.car_wet_fading = (self.car_wet_fading + dt_est / 30.0).min(1.0);
        }
        let effective_wet = wet.max(1.0 - self.car_wet_fading);
        self.renderer.set_weather_fx(rain, effective_wet, water, wiper_phase);
        // road-water.js: yol ıslaklığı araç ıslaklığından bağımsız ham `wet`
        self.renderer.set_road_wet(wet);
    }

    pub fn set_wiper_clip(&mut self, side: usize, json: &str) -> Result<(), JsValue> {
        let clip: PaddleClip = serde_json::from_str(json).map_err(|error| JsValue::from_str(&error.to_string()))?;
        if side >= self.wipers.len() || clip.frames.is_empty() {
            return Err(JsValue::from_str("Invalid R35 wiper clip"));
        }
        self.wipers[side] = Some(clip);
        Ok(())
    }

    pub fn set_paddle_clip(&mut self, direction: usize, json: &str) -> Result<(), JsValue> {
        let clip: PaddleClip = serde_json::from_str(json).map_err(|error| JsValue::from_str(&error.to_string()))?;
        if direction >= self.paddles.len() || clip.frames.is_empty() {
            return Err(JsValue::from_str("Invalid R35 paddle clip"));
        }
        self.paddles[direction] = Some(clip);
        Ok(())
    }

    pub fn set_needle_pivot(&mut self, kind: u8, x: f32, y: f32, z: f32) {
        let pivot = Vec3::new(x, y, z);
        match kind {
            0 => self.rpm_pivot = pivot,
            1 => self.speed_pivot = pivot,
            2 => self.fuel_pivot = pivot,
            3 => self.water_pivot = pivot,
            _ => {}
        }
    }

    pub fn set_needle_axis(&mut self, kind: u8, x: f32, y: f32, z: f32) {
        if (kind as usize) < 4 {
            self.needle_axes[kind as usize] = Vec3::new(x, y, z).try_normalize().unwrap_or(Vec3::NEG_Z);
        }
    }

    pub fn load_traffic_roads(&mut self, json: &str, routes: &str) -> Result<String, JsValue> {
        let count = self
            .traffic
            .load_roads(json, routes)
            .map_err(|e| JsValue::from_str(&e))?;
        Ok(format!("{{\"lanes\":{count}}}"))
    }

    pub fn begin_traffic_model(
        &mut self, id: &str, mass: f32, max_speed: f32, dynamic: f32, vertices: &[f32], indices: &[f32], vintage: bool,
    ) -> u32 {
        let idx = self.renderer.begin_traffic_model();
        let mut profile = TrafficProfile::new(id, mass, max_speed, dynamic, vertices, indices);
        profile.vintage = vintage;
        self.traffic.profiles.push(profile);
        idx as u32
    }

    pub fn has_bc_compression(&self) -> bool {
        self.renderer.has_bc_compression
    }

    pub fn add_traffic_texture(
        &mut self, model_idx: u32, width: u32, height: u32, mip_count: u32, bc7: bool, bytes: &[u8],
    ) -> i32 {
        self.renderer.add_traffic_texture(model_idx as usize, width, height, mip_count, bc7, bytes)
    }

    pub fn add_traffic_detail_texture(
        &mut self, model_idx: u32, width: u32, height: u32, mip_count: u32, bc7: bool, bytes: &[u8],
    ) -> i32 {
        self.renderer.add_traffic_detail_texture(model_idx as usize, width, height, mip_count, bc7, bytes)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_traffic_batch(
        &mut self,
        model_idx: u32,
        r: f32,
        g: f32,
        b: f32,
        roughness: f32,
        is_paint: bool,
        is_glass: bool,
        is_brake: bool,
        lamp_kind: u8,
        texture_index: i32,
        vertex_bytes: &[u8],
        index_bytes: &[u8],
        detail_index: i32,
        detail_amount: f32,
        detail_repeat: f32,
    ) {
        self.renderer.add_traffic_batch(
            model_idx as usize,
            [r, g, b, 1.0],
            roughness,
            is_paint,
            is_glass,
            is_brake,
            lamp_kind,
            texture_index,
            vertex_bytes,
            index_bytes,
            detail_index,
            detail_amount,
            detail_repeat,
        );
    }

    pub fn configure_traffic(&mut self, enabled: bool, count: u32, pace: f32, aggression: f32) {
        self.traffic.configure(enabled, count as usize, pace, aggression);
    }

    pub fn set_traffic_closed_lanes(&mut self, ids: &[u32]) {
        self.traffic.set_closed_lanes(ids);
    }

    pub fn reseed_traffic(&mut self) {
        self.traffic.request_reseed();
    }

    pub fn set_collision_flags(&mut self, player_collision: bool, traffic_collision: bool) {
        self.player_collision = player_collision;
        self.traffic_collision = traffic_collision;
        self.physics.player_collision = player_collision;
        self.physics.traffic_collision = traffic_collision;
        if self.physics.initialized {
            use shutoko_physics_bridge::driving::{drive_traffic_disable};
            if !player_collision {
                for slot in (PhysicsWorld::REMOTE_SLOT_BASE + 1)..64 {
                    drive_traffic_disable(slot);
                }
            }
            if !traffic_collision {
                for slot in 0..=52 {
                    drive_traffic_disable(slot);
                }
            }
        }
    }

    pub fn set_mp_traffic_mode(&mut self, mode: u8) {
        let mode = mode.min(2);
        let prev = self.mp_traffic_mode;
        let _ = prev;
        self.mp_traffic_mode = mode;
        self.traffic.set_mp_mode(mode);
        if mode == 1 && self.traffic.is_enabled() && self.traffic.car_count() == 0 {
            self.traffic.request_reseed();
        }
    }

    pub fn export_traffic_snapshot(&self) -> Vec<f32> {
        self.traffic.export_snapshot(&PhysicsWorld::ground_height)
    }

    pub fn set_traffic_guest_state(&mut self, data: &[f32]) {
        self.traffic.set_guest_state(data);
    }

    pub fn take_traffic_hits(&mut self) -> Vec<f32> {
        self.traffic.take_guest_hits()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn apply_remote_traffic_hit(&mut self, slot: u32, spawn_gen: u32, closing: f32, hit_x: f32, hit_y: f32, hit_z: f32, nx: f32, nz: f32) {
        if !self.traffic_collision {
            return;
        }
        self.traffic.apply_remote_hit(
            slot,
            spawn_gen as u16,
            closing,
            Vec3::new(hit_x, hit_y, hit_z),
            glam::Vec2::new(nx, nz),
        );
    }

    /// Multiplayer remote players: 14 floats per player
    /// `[x, y, z, yaw, speed, brake, steer, pitch, roll, r, g, b, flags_f32, peer_id_f32]`
    /// where `flags = flags_f32 as u32`: `headlight_mode = flags & 3` (0=off,1=low,2=high),
    /// `reverse = flags & 4 != 0`, `sig_left = flags & 8 != 0`, `sig_right = flags & 16 != 0`,
    /// `hazards = flags & 32 != 0`.
    pub fn set_remote_players(&mut self, data: &[f32]) {
        self.remote_players.clear();
        self.remote_players.extend_from_slice(data);
    }

    /// Exact remote R35 exterior skin textures (`AOBODY3`, `spoilAO`,
    /// `Plate_D`, `caliper_detail`, `metal_detail_rim`, etc.).
    /// `linear = true` uploads as Unorm, else sRGB (mipmapped like car textures).
    pub fn upload_remote_skin_rgba(&mut self, skin_id: String, tex_id: u32, w: u32, h: u32, data: &[u8], linear: bool) {
        self.renderer.upload_remote_skin_texture(&skin_id, tex_id, w, h, data, linear);
    }

    /// Build per-material bind groups for a remote skin (call after all
    /// `upload_remote_skin_rgba` calls for that skin).
    pub fn build_remote_skin(&mut self, skin_id: String) {
        self.renderer.build_remote_skin(&skin_id);
    }

    /// Assign an exact skin to a remote player (`peer_id` = chunk[13] as u32).
    /// Empty `skin_id` clears back to the default shared textures.
    pub fn set_remote_player_skin(&mut self, peer_id: u32, skin_id: String) {
        if skin_id.is_empty() {
            self.remote_player_skins.remove(&peer_id);
        } else {
            self.remote_player_skins.insert(peer_id, skin_id);
        }
    }

    /// True once `build_remote_skin(skin_id)` has finished binding that
    /// skin's material overrides (düz-boya yedeği dahil). Yükleme sürerken
    /// false kalır; o aralıkta uzak araç düz boyayla çizilir.
    pub fn has_remote_skin(&self, skin_id: &str) -> bool {
        self.renderer.has_remote_skin(skin_id)
    }

    /// Fleet palettes in linear RGB (traffic-fleet.js modelColor).
    pub fn set_traffic_palettes(&mut self, modern: &[f32], vintage: &[f32]) {
        self.traffic.set_palettes(modern, vintage);
    }

    /// Hata ayıklama: çizilen trafik araçlarının yol yan eğimi (instance matrisinin sağ ekseninin y bileşeni).
    pub fn debug_traffic_roll(&self) -> String {
        let rolls: Vec<f32> = self.traffic_instances.iter().map(|instance| instance.col0[1]).collect();
        let max = rolls.iter().fold(0.0f32, |acc, value| acc.max(value.abs()));
        let banked = rolls.iter().filter(|value| value.abs() > 0.004).count();
        format!("{{\"cars\":{},\"banked\":{banked},\"maxRight\":{max}}}", rolls.len())
    }

    /// On-demand traffic diagnostics for browser integration checks.
    pub fn debug_traffic_state(&self) -> String {
        serde_json::json!({
            "player": self.physics.telemetry.native_pos.to_array(),
            "cars": self.traffic.debug_cars(),
            "instances": self.traffic_instances.iter().map(|instance| [
                instance.col0, instance.col1, instance.col2, instance.col3,
            ]).collect::<Vec<_>>(),
        }).to_string()
    }

    pub fn spawn_traffic(&mut self, count: u32) {
        let pos = if self.physics.initialized {
            self.physics.telemetry.native_pos
        } else {
            self.spawn_pos
        };
        let heading = if self.physics.initialized {
            self.physics.telemetry.heading
        } else {
            self.spawn_heading
        };
        self.traffic.set_count(count as usize, pos, heading);
    }

    pub fn load_manifest(&mut self, json: &str, spawn_name: Option<String>) -> Result<String, JsValue> {
        let mut manifest: MapManifest =
            serde_json::from_str(json).map_err(|e| JsValue::from_str(&e.to_string()))?;
        manifest.apply_texture_lods();
        if let Some(sp) = manifest
            .spawns
            .iter()
            .find(|spawn| Some(spawn.name.as_str()) == spawn_name.as_deref())
            .or_else(|| manifest.spawns.iter().find(|spawn| spawn.name == "spawn_road"))
            .or_else(|| manifest.spawns.iter().find(|spawn| spawn.name == manifest.default_spawn))
            .or_else(|| manifest.spawns.first())
        {
            self.spawn_pos = Vec3::from_array(sp.position);
            self.spawn_heading = sp.heading;
        }
        let mat_count = manifest.materials.len();
        let light_count = manifest.lights.len();
        let tile_count = manifest.tiles.len();
        self.renderer.register_materials(manifest.materials)
            .map_err(|e| JsValue::from_str(&e.to_string()))?;
        self.lights = Some(LightIndex::build(manifest.lights));
        self.physics.set_spawn(self.spawn_pos);
        Ok(format!(
            "{{\"materials\":{mat_count},\"lights\":{light_count},\"tiles\":{tile_count},\"spawn\":[{},{},{}],\"heading\":{}}}",
            self.spawn_pos.x, self.spawn_pos.y, self.spawn_pos.z, self.spawn_heading
        ))
    }

    /// Geliştirme/test: başlangıcı haritada herhangi bir noktaya taşır (init_drive'dan önce çağrılmalı).
    pub fn set_spawn_override(&mut self, x: f32, y: f32, z: f32, heading: f32) {
        self.spawn_pos = Vec3::new(x, y, z);
        self.spawn_heading = heading;
        self.physics.set_spawn(self.spawn_pos);
    }

    pub fn load_car_pack(&mut self, bytes: &[u8]) -> Result<(), JsValue> {
        self.physics
            .load_car_pack(bytes)
            .map_err(|e| JsValue::from_str(&e))
    }

    pub fn add_collision_group(
        &mut self,
        tile_id: u32,
        vertices: &[f32],
        indices: &[u32],
        category: u32,
    ) -> Result<(), JsValue> {
        self.physics
            .add_collision_group(tile_id, vertices, indices, category)
            .map_err(|e| JsValue::from_str(&e))
    }

    pub fn publish_collision_tiles(&mut self, tiles: &[u32]) -> Result<(), JsValue> {
        self.physics.publish_collision_tiles(tiles).map_err(|error| JsValue::from_str(&error))
    }

    pub fn drop_collision_tile(&mut self, tile: u32) {
        self.physics.drop_collision_tile(tile);
    }

    pub fn drop_render_tile(&mut self, id: &str) {
        self.renderer.drop_render_tile(id);
    }

    pub fn drop_map_texture(&mut self, path: &str, srgb: bool) {
        self.renderer.drop_map_texture(path, srgb);
    }

    pub fn needs_recovery(&mut self, dt: f32, collision_ready: bool) -> bool {
        self.physics.needs_recovery(dt, collision_ready)
    }

    pub fn map_ground_height(&self, x: f32, y: f32, z: f32) -> f32 {
        PhysicsWorld::ground_height(Vec3::new(x, y, z))
    }

    pub fn init_drive(&mut self) -> Result<(), JsValue> {
        self.physics
            .init_drive(self.spawn_heading)
            .map_err(|e| JsValue::from_str(&e))
    }

    pub fn upload_dds_texture(&mut self, path: &str, bytes: &[u8]) -> Result<(), JsValue> {
        self.renderer
            .upload_dds_texture(path, bytes, true)
            .map_err(|e| JsValue::from_str(&e))
    }

    pub fn upload_dds_linear(&mut self, path: &str, bytes: &[u8]) -> Result<(), JsValue> {
        self.renderer
            .upload_dds_texture(path, bytes, false)
            .map_err(|e| JsValue::from_str(&e))
    }

    pub fn upload_map_rgba(&mut self, path: &str, width: u32, height: u32, rgba: &[u8], srgb: bool) {
        self.renderer.upload_map_rgba_texture(path, width, height, rgba, srgb);
    }

    /// Direksiyon LED halo geometrisi (referans wheel-lights.js); malzeme: halo atlas dokulu add_car_material.
    pub fn add_wheel_halo(&mut self, led: u32, material_id: u32, vertices: &[u8]) {
        self.renderer.add_wheel_halo(led as usize, material_id, vertices);
    }

    /// Referanstaki CanvasTexture+LinearFilter okumaları (sayaç yazıları, Pioneer): mip ve anisotropi yok.
    pub fn mark_car_display_texture(&mut self, id: u32) {
        self.renderer.mark_car_display_texture(id);
    }

    pub fn upload_car_rgba_texture(&mut self, id: u32, width: u32, height: u32, rgba: &[u8]) {
        self.renderer.upload_car_rgba_texture(id, width, height, rgba, true);
    }

    pub fn upload_car_rgba_linear(&mut self, id: u32, width: u32, height: u32, rgba: &[u8]) {
        self.renderer.upload_car_rgba_texture(id, width, height, rgba, false);
    }

    pub fn add_car_material(&mut self, json: &str) -> Result<(), JsValue> {
        let m: JsCarMaterial =
            serde_json::from_str(json).map_err(|e| JsValue::from_str(&e.to_string()))?;
        self.renderer.add_car_material(
            m.id,
            m.base_color,
            m.emissive,
            m.roughness,
            m.metallic,
            m.alpha_test,
            m.double_sided,
            m.transparent,
            m.is_glass,
            if m.decal_over_detail { 2.0 } else if m.decal_mode { 1.0 } else { 0.0 },
            m.paint_color,
            m.tex_id,
            m.detail_tex_id,
            m.normal_tex_id,
            m.mr_tex_id,
            m.detail_repeat,
            m.detail_amount,
            m.is_interior,
            m.mirror_idx,
            m.lamp_kind,
            m.lamp_unmasked,
            m.unlit,
            m.glass_optics,
            m.glass_tint,
            m.cabin_receiver,
            m.polygon_offset,
        );
        Ok(())
    }

    pub fn set_pioneer_music_active(&mut self, active: bool) {
        self.renderer.set_pioneer_music_active(active);
    }

    /// cabin-lighting.js: dört cam düğümünün (araç-kök uzayı) üçgen ağını ekle; cabin_build ile kurulur.
    pub fn cabin_add_window(&mut self, positions: &[f64], indices: &[u32]) {
        self.cabin_meshes.push((positions.to_vec(), if indices.is_empty() { None } else { Some(indices.to_vec()) }));
    }

    pub fn cabin_info(&self) -> String {
        self.cabin_info.clone()
    }

    /// createR35CabinLighting: 6 cam bileşeni bulunursa GPU kaynaklarını yazar (false = kabin aydınlatması yok).
    pub fn cabin_build(&mut self) -> bool {
        let built = cabin_lighting::build(&self.cabin_meshes);
        self.cabin_info = match &built {
            Some(c) => {
                let sum: u64 = c.ambient.iter().map(|&v| v as u64).sum();
                format!("windows={} amb_min={:?} amb_size={:?} ambient min={} max={} mean={:.1} planes0={:?}", c.count, c.amb_min, c.amb_size,
                    c.ambient.iter().min().unwrap(), c.ambient.iter().max().unwrap(), sum as f64 / c.ambient.len() as f64, &c.planes[..12])
            }
            None => "none".to_string(),
        };
        self.cabin_meshes.clear();
        self.renderer.set_cabin_lighting(built.as_ref());
        if let Some(c) = &built {
            self.cabin_grid.set_cabin(&c.planes, &c.rects, &c.masks);
        } else {
            self.cabin_grid.clear_cabin();
        }
        self.cabin_data = built;
        self.cabin_data.is_some()
    }

    /// Altı pane özeti (tüketici: yağmur/GPU paketi). Sıra `glass-rain.js` ile aynı:
    /// front, rear_sides bileşenleri, driver, passenger. Maske/UV hamlesi ayrı
    /// erişimcilerde; bu JSON yalnız çerçeve + kaynak bilgisidir.
    pub fn glass_rain_panes_json(&self) -> String {
        serde_json::Value::Array(self.glass_rain_panes.iter().map(|p| serde_json::json!({
            "name": p.name, "side": p.side, "source": p.source_node,
            "verts": p.ids.len(), "center": p.center, "normal": p.normal,
            "horizontal": p.horizontal, "vertical": p.vertical,
            "physicalSize": p.physical_size, "min": p.min,
            "sourceCenter": p.source_center, "maskSize": p.mask_size,
        })).collect()).to_string()
    }

    pub fn glass_rain_pane_count(&self) -> usize { self.glass_rain_panes.len() }

    /// Bir panenin 128² kaplama maskesi (satır-öncelikli). Yoksa boş döner.
    pub fn glass_rain_pane_mask(&self, index: usize) -> Vec<f32> {
        self.glass_rain_panes.get(index).map(|p| p.mask.clone()).unwrap_or_default()
    }

    /// Bir panenin sınırlayıcı-kutu UV'si (`ids` sırasıyla, düz `[u0,v0,...]`).
    pub fn glass_rain_pane_uv(&self, index: usize) -> Vec<f32> {
        self.glass_rain_panes.get(index).map(|p| p.uv.iter().flat_map(|t| [t[0] as f32, t[1] as f32]).collect()).unwrap_or_default()
    }

    /// Bir panenin `TANGENT.xy` geçişi (düz `[x0,y0,...]`).
    pub fn glass_rain_pane_native_uv(&self, index: usize) -> Vec<f32> {
        self.glass_rain_panes.get(index).map(|p| p.native_uv.iter().flat_map(|t| [t[0] as f32, t[1] as f32]).collect()).unwrap_or_default()
    }

    /// GPU pane tablosunu gerçek çerçevelerden kurar (tüketici kancası).
    /// Sıra `PANE_NAMES` yuvasıdır; kaynakta olmayan yuva etkisiz yazılır
    /// (uydurma rect yok). Kapı kapalı (`GLASS_WATER_LIVE = false`) iken
    /// yalnız tampon güncellenir, çizim/dispatch tetiklenmez. Döner: etkin
    /// giriş sayısı.
    ///
    /// Aynı çağrı gerçek proxy optik çorbasını da yükler
    /// (`car_loader::GlassRainPane::proxy_*` → `upload_glass_proxy`;
    /// `glass-refraction.js` `createEntries` karşılığı). Proxy boşsa optik
    /// çizim yok demektir (kapı gerekçesi).
    pub fn upload_glass_panes(&mut self) -> usize {
        let mut entries = Vec::with_capacity(crate::glass_consumer::GLASS_PANE_COUNT);
        for slot in 0..crate::glass_consumer::GLASS_PANE_COUNT {
            let name = crate::glass_consumer::pane_name_for_slot(slot);
            match self.glass_rain_panes.iter().find(|p| p.name == name) {
                Some(p) => entries.push(crate::glass_consumer::entry_from_frame(
                    slot,
                    &p.name,
                    p.side.as_deref(),
                    p.center,
                    p.normal,
                    p.horizontal,
                    p.vertical,
                    p.physical_size,
                    p.min,
                )),
                None => entries.push(crate::glass_consumer::disabled_entry(slot)),
            }
        }
        let live = entries.iter().filter(|e| e.enabled()).count();
        self.renderer.upload_glass_pane_table(&entries);
        // Gerçek proxy çorbası: 6 pane sırası, üçgen sırası korunur.
        let mut pos: Vec<[f32; 3]> = Vec::new();
        let mut nrm: Vec<[f32; 3]> = Vec::new();
        let mut uv: Vec<[f32; 2]> = Vec::new();
        let mut rect: Vec<[f32; 4]> = Vec::new();
        let mut pane: Vec<[f32; 4]> = Vec::new();
        let mut idx: Vec<u32> = Vec::new();
        for slot in 0..crate::glass_consumer::GLASS_PANE_COUNT {
            let name = crate::glass_consumer::pane_name_for_slot(slot);
            let Some(p) = self.glass_rain_panes.iter().find(|p| p.name == name) else {
                continue;
            };
            let base = pos.len() as u32;
            pos.extend_from_slice(&p.proxy_positions);
            nrm.extend_from_slice(&p.proxy_normals);
            uv.extend_from_slice(&p.proxy_uv);
            rect.extend_from_slice(&p.proxy_rect);
            pane.extend_from_slice(&p.proxy_pane);
            idx.extend(p.proxy_indices.iter().map(|i| i + base));
        }
        self.renderer.upload_glass_proxy(&pos, &nrm, &uv, &rect, &pane, &idx);
        live
    }

    /// Proxy optik geçidi (tanı): kapı + indis + eksik girdiler. Piksel iddiası yok.
    pub fn glass_optics_status(&self) -> String {
        self.renderer.glass_optics_status()
    }

    /// Bağlı su/iz/final çerçevesi (tanı): `Renderer::glass_frame_status`
    /// çıktısı — gölge başlığı + `bound` + `probeReady`. Piksel iddiası yok.
    pub fn glass_frame_status(&self) -> String {
        self.renderer.glass_frame_status()
    }

    /// Tüketici durumu (tanı): kapı + yüklenen pane sayısı. Piksel iddiası yok.
    pub fn glass_consumer_status(&self) -> String {
        self.renderer.glass_consumer_status()
    }

    /// Gerçek pencere açıklığı (`car-model.js` `windows.{driver,passenger}` karşılığı,
    /// `windowTarget/travel` integrasyonu host tarafında; burada yalnız durum tutulur).
    /// `side`: 0 = driver, 1 = passenger. Aralık dışı yuva yok sayılır.
    /// İlk değer `0` (kapalı, referans ilk değeriyle aynı); uydurma açılma yok.
    pub fn set_window_open(&mut self, side: u32, value: f64) {
        if !value.is_finite() {
            return;
        }
        let v = value.clamp(0.0, 1.0);
        match side {
            0 => self.window_driver = v,
            1 => self.window_passenger = v,
            _ => {}
        }
    }

    /// Cam girdi/kapı durumu (tanı, saf veri): gerçek pane çerçeveleri +
    /// gerçek ıslaklık (`weather_fx[1]`) + gerçek pencere açıklığı ile
    /// `glass_rain::pane_overlay_visible` kapısı her yuva için çalışır;
    /// silecek açısı `glass_rain::wiper_angle` ile gerçek fazdan gelir.
    /// Silecek dilim uçları `car_loader::WiperBlade` ile bağlıdır (gerçek
    /// SUB1 bbox uçları + dinlenme mesh dünyası): animasyonlu uç
    /// `wipers[side].delta(faz) * mesh_world * local` ile bulunur, ön pane
    /// `glass_rain::project_blade_uv` ile izdüşer. Klip/pane eksikse
    /// `bladesBound=false` raporlanır, park pozu gösterilir, uydurma dilim yok.
    /// Önceki/şimdiki dilim geçmişi (`glass-water.js` `lastBlade` anlık
    /// görüntüsü) sim kadansında tutulur: ilk bağda `previous = current`
    /// (süpürme yok), klip yoksa dinlenme pozu izdüşer (hâlâ `old == cur`,
    /// süpürme yok). Pane ataleti gerçek hız farkından gelir
    /// (`glass-rain.js` `lastSpeed` izi + `lateralAcceleration`): ilk karede
    /// boyuna ivme 0, geçersiz `dt`/hızda durum değişmez. Piksel iddiası yok.
    pub fn glass_inputs_status(&self) -> String {
        use crate::glass_consumer::pane_name_for_slot;
        let wet = self.renderer.weather_wet() as f64 > 0.02;
        let phase = self.renderer.weather_wiper_phase() as f64;
        let mut slots = Vec::with_capacity(crate::glass_consumer::GLASS_PANE_COUNT);
        for slot in 0..crate::glass_consumer::GLASS_PANE_COUNT {
            let name = pane_name_for_slot(slot);
            let pane = self.glass_rain_panes.iter().find(|p| p.name == name);
            let side = pane.and_then(|p| p.side.as_deref());
            let window_open = match side {
                Some("driver") => self.window_driver,
                Some("passenger") => self.window_passenger,
                _ => 0.0,
            };
            let visible = crate::glass_rain::pane_overlay_visible(wet, side, window_open);
            slots.push(serde_json::json!({
                "slot": slot,
                "name": name,
                "side": side,
                "windowOpen": window_open,
                "overlayVisible": visible,
            }));
        }
        let blades = self.wiper_blade_uvs();
        let bound = !self.wiper_blades.is_empty()
            && self.glass_rain_panes.iter().any(|p| p.name == "front")
            && self.wiper_blades.iter().all(|b| b.side < self.wipers.len() && self.wipers[b.side].is_some());
        let currents = self.blade_current_uvs();
        let old_blades: Vec<serde_json::Value> = [0usize, 1usize]
            .iter()
            .map(|js| {
                let cur = currents[*js].unwrap_or([-2.0, -2.0, -2.0, -2.0]);
                let old = self.blade_prev[*js].unwrap_or(cur);
                serde_json::json!({"id": js, "old": old, "cur": cur})
            })
            .collect();
        serde_json::json!({
            "live": false,
            "wet": wet,
            "wiperPhase": phase,
            "wiperAngle": crate::glass_rain::wiper_angle(phase),
            "windows": {"driver": self.window_driver, "passenger": self.window_passenger},
            "slots": slots,
            "bladesBound": bound,
            "blades": blades,
            "bladesMissing": if bound { serde_json::Value::Null } else { serde_json::json!("wiper SUB1 clip/pane (blade a/b endpoints)") },
            "bladeHistory": old_blades,
            "accelBound": self.glass_accel_valid,
            "accelMissing": if self.glass_accel_valid { serde_json::Value::Null } else { serde_json::json!("lastSpeed trace not yet stepped (first frame / no valid dt)") },
            "lateral": self.last_lateral,
            "longitudinal": self.last_longitudinal,
            "paneAccel": self.pane_accel.to_vec(),
        })
        .to_string()
    }

    /// Silecek lastik uçları (üretim verisi, tanı): her dilimde bağ
    /// pozundaki lokal/araç uzayı uçlar + eksen + kaynak/pane.
    pub fn wiper_blades_json(&self) -> String {
        serde_json::Value::Array(self.wiper_blades.iter().map(|b| serde_json::json!({
            "name": b.name, "side": b.side, "source": b.source_node, "pane": b.pane,
            "axis": (b.axis as char).to_string(),
            "aLocal": b.a_local, "bLocal": b.b_local,
            "aCar": b.a_car, "bCar": b.b_car,
        })).collect()).to_string()
    }

    /// Animasyonlu silecek uçlarının ön pane UV'si (üretim izdüşümü):
    /// `delta(side, faz) * mesh_world * local` → [`crate::glass_rain::project_blade_uv`].
    /// Klip yoksa bağ (park) pozu kullanılır. Pane yoksa boş döner.
    fn wiper_blade_uvs(&self) -> Vec<serde_json::Value> {
        let Some(front) = self.glass_rain_panes.iter().find(|p| p.name == "front") else {
            return Vec::new();
        };
        let frame = crate::glass_rain::PaneFrame {
            name: front.name.clone(),
            side: front.side.clone(),
            ids: Vec::new(),
            center: front.center,
            normal: front.normal,
            horizontal: front.horizontal,
            vertical: front.vertical,
            physical_size: front.physical_size,
            min: front.min,
        };
        let phase = self.renderer.weather_wiper_phase().rem_euclid(1.0);
        self.wiper_blades.iter().map(|b| {
            let (a_car, b_car) = match (b.side < self.wipers.len()).then(|| self.wipers[b.side].as_ref()).flatten() {
                Some(clip) => {
                    let delta = clip.delta(phase);
                    let mesh = Mat4::from_cols_array(&b.mesh_world);
                    let animated = delta * mesh;
                    let a = animated.transform_point3(Vec3::new(b.a_local[0] as f32, b.a_local[1] as f32, b.a_local[2] as f32));
                    let c = animated.transform_point3(Vec3::new(b.b_local[0] as f32, b.b_local[1] as f32, b.b_local[2] as f32));
                    ([a.x as f64, a.y as f64, a.z as f64], [c.x as f64, c.y as f64, c.z as f64])
                }
                None => (b.a_car, b.b_car),
            };
            let uv_a = crate::glass_rain::project_blade_uv(a_car, &frame);
            let uv_b = crate::glass_rain::project_blade_uv(b_car, &frame);
            serde_json::json!({
                "name": b.name, "side": b.side, "pane": b.pane,
                "aCar": a_car, "bCar": b_car,
                "uvA": uv_a, "uvB": uv_b,
            })
        }).collect()
    }

    /// Animasyonlu silecek dilimlerinin ham pane-UV karşılığı (JS dilim sırası):
    /// `[0]` = sağ (`side == 1`), `[1]` = sol (`side == 0`).
    /// Klip yoksa dinlenme pozu izdüşer; ön pane yoksa, dilim verisi yoksa ya da
    /// izdüşüm sonlu değilse yuva `None` döner (tüketici park pozu yazar).
    fn blade_current_uvs(&self) -> [Option<[f64; 4]>; 2] {
        let Some(front) = self.glass_rain_panes.iter().find(|p| p.name == "front") else {
            return [None, None];
        };
        let frame = crate::glass_rain::PaneFrame {
            name: front.name.clone(),
            side: front.side.clone(),
            ids: Vec::new(),
            center: front.center,
            normal: front.normal,
            horizontal: front.horizontal,
            vertical: front.vertical,
            physical_size: front.physical_size,
            min: front.min,
        };
        let phase = self.renderer.weather_wiper_phase().rem_euclid(1.0);
        let mut out: [Option<[f64; 4]>; 2] = [None, None];
        // JS `bladeNames` sırası: `[0]` sağ, `[1]` sol.
        for (js, side) in [(0usize, 1usize), (1usize, 0usize)] {
            let Some(b) = self.wiper_blades.iter().find(|w| w.side == side) else {
                continue;
            };
            let (a_car, b_car) = match (b.side < self.wipers.len()).then(|| self.wipers[b.side].as_ref()).flatten() {
                Some(clip) => {
                    let delta = clip.delta(phase);
                    let mesh = Mat4::from_cols_array(&b.mesh_world);
                    let animated = delta * mesh;
                    let a = animated.transform_point3(Vec3::new(b.a_local[0] as f32, b.a_local[1] as f32, b.a_local[2] as f32));
                    let c = animated.transform_point3(Vec3::new(b.b_local[0] as f32, b.b_local[1] as f32, b.b_local[2] as f32));
                    ([a.x as f64, a.y as f64, a.z as f64], [c.x as f64, c.y as f64, c.z as f64])
                }
                None => (b.a_car, b.b_car),
            };
            let uv_a = crate::glass_rain::project_blade_uv(a_car, &frame);
            let uv_b = crate::glass_rain::project_blade_uv(b_car, &frame);
            let seg = [uv_a[0], uv_a[1], uv_b[0], uv_b[1]];
            if seg.iter().all(|v| v.is_finite()) {
                out[js] = Some(seg);
            }
        }
        out
    }

    /// Renderer tüketici çerçevesi (tanı/sözleşme, saf veri): `glass-water.js`
    /// `GlassWater.update` yazım sırasının Rust karşılığı — 3 dilim + 3 eski
    /// dilim (pane UV, parkta `-2`) ve 6 pane ataleti (pane düzlemi, ±25).
    /// Aynı çerçeve her kadans adımında `step_windscreen` içinden tipli
    /// arayüzle tampona yazılır (`Renderer::set_glass_water_frame` /
    /// `set_glass_trace_blades` / `set_glass_final_blades`); kapı kapalı
    /// olduğu için dispatch yok, tampon/gölge gerçektir. Piksel iddiası yok.
    pub fn glass_water_frame_json(&self) -> String {
        let currents = self.blade_current_uvs();
        let mut blades = [[-2.0f32; 4]; 3];
        let mut old = [[-2.0f32; 4]; 3];
        for js in 0..2 {
            if let Some(cur) = currents[js] {
                let prv = self.blade_prev[js].unwrap_or(cur);
                blades[js] = [cur[0] as f32, cur[1] as f32, cur[2] as f32, cur[3] as f32];
                old[js] = [prv[0] as f32, prv[1] as f32, prv[2] as f32, prv[3] as f32];
            }
        }
        let accel: Vec<[f64; 2]> = self.pane_accel.to_vec();
        serde_json::json!({
            "live": false,
            "blades": blades.to_vec(),
            "oldBlades": old.to_vec(),
            "paneAccel": accel,
            "lateral": self.last_lateral,
            "longitudinal": self.last_longitudinal,
            "accelValid": self.glass_accel_valid,
            "rendererInterface": {
                "owner": "renderer (renderer.rs; bu dosya imzaya dokunmaz)",
                "bound": [
                    "set_glass_water_frame(blades, old_blades, pane_accel, dt, fading, wipers): tampon + golge yazilir, kapali kapi arkasinda dispatch yok",
                    "set_glass_trace_blades(blades, old_blades) + set_glass_final_blades(blades, old_blades): iz/final golge + tampon yazilir",
                    "30 Hz kadans + elapsed>1 reset + GLASS_WATER_LIVE kapisi korunur; asil dispatch golgedeki gercek cerceveyi tuketir"
                ],
            },
        })
        .to_string()
    }

    /// Cam boncuk siminin kare yağmur beslemesi: `WorldEnv::apply_frame`
    /// gerçek `RainOut::{local_rain, rain_exposure}` değerlerini yazar.
    /// Beslenene kadar yağmur 0'dır (emisyon yok, uydurma girdi yok).
    pub fn set_windscreen_weather(&mut self, rain: f64, exposure: f64) {
        if rain.is_finite() {
            self.windscreen_rain = rain.clamp(0.0, 1.0);
        }
        if exposure.is_finite() {
            self.windscreen_exposure = exposure.clamp(0.0, 1.0);
        }
    }

    /// Boncuk simi durumu (tanı): canlı boncuk + sayaçlar + besleme. Kapı
    /// (`GLASS_WATER_LIVE`) kapalı kalır; piksel iddiası yok.
    pub fn windscreen_status(&self) -> String {
        serde_json::json!({
            "live": false,
            "rain": self.windscreen_rain,
            "exposure": self.windscreen_exposure,
            "alive": self.windscreen.count(),
            "emitted": self.windscreen.stats.emitted,
            "died": self.windscreen.stats.died,
            "impacts": self.windscreen.stats.impacts,
            "panes": self.windscreen.pane_count,
        })
        .to_string()
    }

    /// Gerçek `wiperDirt` çıktısı (256 kir texeli, tanı/doğrulama için).
    pub fn windscreen_wiper_dirt(&self) -> Vec<f32> {
        self.windscreen.wiper_dirt.to_vec()
    }

    /// `glass-water.js` `_stepWindscreenDrops` sırasının üretim karşılığı:
    /// gerçek cam çerçeveleri + gerçek yağmur izleri + gerçek araç eksenleri
    /// simi besler; `step_frame` içinden 30 Hz kadansla çağrılır.
    /// Uydurma girdi yok: pane yoksa yuva etkisizdir, yağmur beslenmediyse ve
    /// boncuk kalmadıysa sim adımı atlanır (cam geçmişi yine de güncellenir).
    /// Silecek dilimleri ön pane için JS dilim sırasıyla beslenir
    /// (`bladeIds`: front `[0, 1]`, arka/yan yok); pencere-açık kapısı
    /// gerçektir (`windows`: `Engine::{window_driver, window_passenger}`;
    /// `>= .995` açık yan yuva etkisizdir — `glass-water.js`
    /// `_stepWindscreenDrops` ile aynı kural).
    /// Her kadans adımında tipli su/iz/final çerçevesi de renderer'a yazılır
    /// (`set_glass_water_frame` / `set_glass_trace_blades` /
    /// `set_glass_final_blades`; gerçek dilim + `pane_accel` + `h` + islaklık
    /// + `wiper_on`): kapı kapalı olduğu için yalnız tampon/gölge güncellenir,
    /// dispatch yok.
    /// `pack()` çıktısı damga tamponlarına yüklenir (`upload_glass_drops`,
    /// `glass_drops.wgsl` <- `windscreen-drops.js`); çizim iz/final/optik
    /// tüketicisi eksik olduğu için `GLASS_WATER_LIVE` kapalı kalır.
    /// Gerçek `wiperDirt` dokusu her adımda yüklenir.
    /// `step_frame` içindeki `tel` ödüncüyle çakışmaması için ayrık alanlarla
    /// çağrılır (bkz. çağrı noktası).
    ///
    /// Cam geçmişi (`blade_prev`, `last_speed_mps`, `pane_accel`) bu adımda,
    /// kuru/boş erken-çıkıştan ÖNCE güncellenir (referans `GlassRain.update` +
    /// `GlassWater.update` her kare çalışır): ilk karede ivme 0 ve
    /// `previous = current` (süpürme yok); geçersiz `dt`'de durum değişmez.
    /// Silecek dilimleri ön pane için JS dilim sırasıyla (`[0]` sağ, `[1]` sol)
    /// `windscreen_particles::Blade` olarak beslenir; bağlı olmayan dilim
    /// atlanır (park pozu, uydurma süpürme yok).
    #[allow(clippy::too_many_arguments)]
    fn step_windscreen(
        windscreen: &mut windscreen_particles::WindscreenParticles,
        accum: &mut f64,
        rain: f64,
        exposure: f64,
        panes: &[car_loader::GlassRainPane],
        rain3d: &rain3d::Rain3d,
        car_matrix: &Mat4,
        speed_mps: f64,
        lateral_accel: f64,
        last_speed: &mut Option<f64>,
        pane_accel_out: &mut [[f64; 2]; 6],
        accel_valid_out: &mut bool,
        last_lateral_out: &mut f64,
        last_longitudinal_out: &mut f64,
        blade_currents: [Option<[f64; 4]>; 2],
        blade_prev: &mut [Option<[f64; 4]>; 2],
        renderer: &mut Renderer,
        windows: [f64; 2],
        wiper_on: f64,
        dt: f64,
    ) {
        use crate::glass_rain as gr;
        use crate::windscreen_particles as wp;
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        // 30 Hz kadans (`GlassWater::due`); takılmada 250 ms'lik adım.
        *accum += dt.min(1.0);
        if *accum < 1.0 / 30.0 - 1e-4 {
            return;
        }
        let h = accum.min(0.25);
        *accum = 0.0;
        // --- Cam geçmişi: kuru/boş olsak da güncellenir (aşağıdaki erken-çıkış
        // yalnız sim adımını atlar). `step_frame` dışı çağrılarda `h` zaten
        // kadans adımıdır; payda `glass_longitudinal_step` içinde korunur.
        let speed_for_trace = if speed_mps.is_finite() { speed_mps } else { 0.0 };
        let (longitudinal, new_last) = glass_longitudinal_step(*last_speed, speed_for_trace, h);
        *last_speed = new_last;
        let lateral = if lateral_accel.is_finite() {
            gr::clamp_accel(lateral_accel)
        } else {
            0.0
        };
        *last_lateral_out = lateral;
        *last_longitudinal_out = longitudinal;
        let inv = car_matrix.inverse();
        let root_inv =
            gr::Mat4::from_elements(inv.to_cols_array().map(|v| v as f64));
        let front = panes.iter().find(|p| p.name == "front");
        let (up, forward, across) =
            gr::true_axes(&root_inv, front.map(|p| p.normal), [0.0, 0.0, 1.0]);
        let accel_world = glass_accel_world(across, forward, lateral, longitudinal);
        *pane_accel_out = project_pane_accel_all(panes, accel_world);
        // İlk geçerli adımda kapı açılır (tanı): hız izi kuruldu.
        *accel_valid_out = last_speed.is_some();
        // Silecek dilimi geçmişi: `previous` bir önceki kadansın `current`idir
        // (`glass-water.js` `lastBlade` anlık görüntüsü). İlk bağda
        // `previous = current` (süpürme yok); çözülemeyen dilim `None` kalır
        // ve sim girdisine girmez.
        let mut front_blades: Vec<wp::Blade> = Vec::new();
        for js in 0..2 {
            match blade_currents[js] {
                None => {
                    blade_prev[js] = None;
                }
                Some(cur) => {
                    let old = blade_prev[js].unwrap_or(cur);
                    let finite = cur.iter().chain(old.iter()).all(|v| v.is_finite());
                    if finite && cur[0] > -1.0 && old[0] > -1.0 {
                        front_blades.push(wp::Blade { old, cur, id: js });
                    }
                    blade_prev[js] = Some(cur);
                }
            }
        }
        // Tipli su/iz/final cercevesi (gercek kaynaklar): kadans adimi `h`,
        // dilimler (`blade_currents` + `blade_prev` anlik goruntu, JS `lastBlade`),
        // pane ataleti (`pane_accel_out`), islaklik (`weather_wet`) ve silecek
        // (`wiper_on`). Kapali kapi arkasinda tampona islenir; dispatch yok.
        // Kuru/bos erken-cikistan ONCE calisir (gecmis her kadansta gunceldir).
        {
            let mut blades = [[-2.0f32; 4]; 3];
            let mut old = [[-2.0f32; 4]; 3];
            for js in 0..2 {
                if let Some(cur) = blade_currents[js] {
                    let prv = blade_prev[js].unwrap_or(cur);
                    blades[js] = [cur[0] as f32, cur[1] as f32, cur[2] as f32, cur[3] as f32];
                    old[js] = [prv[0] as f32, prv[1] as f32, prv[2] as f32, prv[3] as f32];
                }
            }
            let mut accel = [[0.0f32; 2]; 6];
            for (dst, src) in accel.iter_mut().zip(pane_accel_out.iter()) {
                dst[0] = src[0] as f32;
                dst[1] = src[1] as f32;
            }
            let wet = renderer.weather_wet() as f64;
            let fading = 1.0 - (100.0 * wet).clamp(0.0, 1.0);
            renderer.set_glass_water_frame(blades, old, accel, h as f32, fading as f32, wiper_on as f32);
            renderer.set_glass_trace_blades(blades, old);
            renderer.set_glass_final_blades(blades, old);
        }
        if rain <= 0.001 && windscreen.count() == 0 {
            return; // kuru ve boş: emit de simulate de bir şey yapmaz
        }
        let speed = speed_mps.abs().min(70.0).max(0.0);
        let velocity = gr::drop_env_velocity(up, forward, speed);
        // `V.side0 = across * .3`, `V.side1 = (velocity × across).normalize() * .3`.
        let side0 = [across[0] * 0.3, across[1] * 0.3, across[2] * 0.3];
        let cross = [
            velocity[1] * across[2] - velocity[2] * across[1],
            velocity[2] * across[0] - velocity[0] * across[2],
            velocity[0] * across[1] - velocity[1] * across[0],
        ];
        let cl = (cross[0] * cross[0] + cross[1] * cross[1] + cross[2] * cross[2])
            .sqrt()
            .max(1.0);
        let side1 = [cross[0] / cl * 0.3, cross[1] / cl * 0.3, cross[2] / cl * 0.3];
        // Gerçek yağmur-cam kesişimleri: `rain3d` izleri dünya çerçevesinden
        // araç çerçevesine alınır (`impactRootInverse`), her pane düzlemine
        // `glass_rain::impact_crossing` ile düşürülür (pane başına 192 kap).
        let mut impacts: Vec<Vec<f64>> = vec![Vec::new(); 6];
        if rain > 0.001 {
            let count = (rain3d.count as usize)
                .min(rain3d.pos.len())
                .min(rain3d.dir.len());
            let step_len = h.min(0.1);
            for j in 0..count {
                let p = rain3d.pos[j];
                let d = rain3d.dir[j];
                if !(d[3] > 0.001) {
                    continue;
                }
                let start_w = Vec3::new(p[0], p[1], p[2]);
                let dv = Vec3::new(d[0], d[1], d[2]);
                if !start_w.is_finite() || !dv.is_finite() {
                    continue;
                }
                let prev_w = start_w - dv * step_len as f32;
                let cur = inv.transform_point3(start_w);
                let prv = inv.transform_point3(prev_w);
                let (sx, sy, sz) = (cur.x as f64, cur.y as f64, cur.z as f64);
                let (ex, ey, ez) = (prv.x as f64, prv.y as f64, prv.z as f64);
                for slot in 0..6 {
                    if impacts[slot].len() >= 192 * 3 {
                        continue;
                    }
                    let name = crate::glass_consumer::pane_name_for_slot(slot);
                    let Some(pane) = panes.iter().find(|p| p.name == name) else {
                        continue;
                    };
                    if let Some(hit) = gr::impact_crossing(
                        pane.center,
                        pane.normal,
                        pane.horizontal,
                        pane.vertical,
                        pane.min,
                        pane.physical_size,
                        [ex, ey, ez],
                        [sx, sy, sz],
                        p[3] as f64,
                    ) {
                        impacts[slot].extend_from_slice(&hit);
                    }
                }
            }
        }
        let front_physical = front.map(|p| p.physical_size);
        let mut inputs = build_windscreen_inputs(
            panes,
            rain,
            exposure,
            up,
            front_physical,
            &mut impacts,
            windows,
        );
        // Ön pane dilimleri JS dilim sırasıyla beslenir (`bladeIds`:
        // front `[0, 1]`); arka/yan panolara dilim yok (referansta üçüncü
        // dilim `null`, yan panolara dilim atanmaz).
        if let Some(slot) = crate::glass_consumer::pane_index_for("front") {
            if let Some(input) = inputs.get_mut(slot) {
                if input.enabled {
                    input.blades = front_blades;
                }
            }
        }
        // `glass-water.js` `_stepWindscreenDrops` env'i + `??` yedekleri
        // (`dropSpeedDensity` .35, `dropEmitPerSecond` 60, `dropSourceEmission`
        // true, `dropDirtChance` .0007, `sourceExposure` tanımsız → 1).
        let env = wp::Env {
            velocity,
            side0,
            side1,
            car_velocity: [
                forward[0] * speed,
                forward[1] * speed,
                forward[2] * speed,
            ],
            speed_direction: forward,
            speed_density: (speed / 30.0).min(1.0) * 0.35,
            sticky_mult: 0.9 - 0.3 * (speed / 30.0).min(1.0),
            emit_per_second: 60.0,
            source_emission: true,
            source_exposure: 1.0,
            splash_speed: speed,
            up,
            forward,
            ..Default::default()
        };
        windscreen.step(h, &inputs, &env);
        renderer.set_glass_wiper_dirt(&windscreen.wiper_dirt);
        // pfxWindscreen damga beslemesi (`windscreen-drops.js` `update()`):
        // `pack()` ciktisi damga tamponlarina yuklenir. `pane_rects` slot
        // sirasi (`WATER_RECTS`), `velocity_scale = 1.5` JS `update` varsayilani.
        // Sentetik damla yok: bos/kuru sim `count = 0` yukler (cizim yok).
        // Cizim `GLASS_WATER_LIVE` arkasinda kalir (tuketici eksik).
        let alive = windscreen.count();
        if alive == 0 {
            renderer.upload_glass_drops(&[], &[], &[], &[], &[], &[]);
        } else {
            let cap = alive.min(crate::renderer::GLASS_DROPS_MAX_INSTANCES);
            let mut center = vec![0.0f32; cap * 2];
            let mut axis = vec![0.0f32; cap * 2];
            let mut radius = vec![0.0f32; cap * 2];
            let mut data = vec![0.0f32; cap * 4];
            let mut rect = vec![0.0f32; cap * 4];
            let mut misc = vec![0.0f32; cap * 4];
            let pane_rects: [[f64; 4]; 6] = [
                crate::glass_consumer::WATER_RECTS[0].1,
                crate::glass_consumer::WATER_RECTS[1].1,
                crate::glass_consumer::WATER_RECTS[2].1,
                crate::glass_consumer::WATER_RECTS[3].1,
                crate::glass_consumer::WATER_RECTS[4].1,
                crate::glass_consumer::WATER_RECTS[5].1,
            ];
            windscreen.pack(
                &mut center,
                &mut axis,
                &mut radius,
                &mut data,
                None,
                &mut rect,
                None,
                None,
                Some(&mut misc),
                Some(&pane_rects),
                1.5,
                None,
            );
            renderer.upload_glass_drops(&rect, &center, &axis, &radius, &data, &misc);
        }
    }
    pub fn set_cabin_debug(&mut self, v: f32) { self.renderer.set_cabin_debug(v); } // EXP
    /// Geçici tanı: 1 ise kabin lamba ızgarası baypas edilir (shader geri-dönüş yolu).
    pub fn set_cabin_grid_bypass(&mut self, v: f32) { self.cabin_grid.force_fallback = v > 0.5; } // EXP

    pub fn clear_car(&mut self) {
        self.renderer.set_cabin_lighting(None);
        self.cabin_data = None;
        self.cabin_grid.clear_cabin();
        self.glass_rain_panes.clear();
        self.wiper_blades.clear();
        self.windscreen.reset();
        self.windscreen_rain = 0.0;
        self.windscreen_exposure = 1.0;
        self.windscreen_accum = 0.0;
        self.window_driver = 0.0;
        self.window_passenger = 0.0;
        self.last_speed_mps = None;
        self.last_longitudinal = 0.0;
        self.last_lateral = 0.0;
        self.pane_accel = [[0.0; 2]; 6];
        self.blade_prev = [None, None];
        self.glass_accel_valid = false;
        self.renderer.clear_car();
    }

    pub fn add_car_mesh(&mut self, material_id: u32, part_group: u8, vertex_bytes: &[u8], index_bytes: &[u8], cockpit_hidden: bool) {
        self.renderer.add_car_mesh(material_id, part_group, vertex_bytes, index_bytes, cockpit_hidden, false);
    }

    /// Internal Rust path for `CarMeshSink` (sibling `car_loader` agent):
    /// exterior-cull flag (`opt_mask & 32`) ile kokpitte gizlenen dış parça.
    /// JS/`wasm_bindgen` girişi 5 argümanlı `add_car_mesh` olarak korunur.
    pub(crate) fn add_car_mesh_full(&mut self, material_id: u32, part_group: u8, vertex_bytes: &[u8], index_bytes: &[u8], cockpit_hidden: bool, cockpit_ext_hidden: bool) {
        self.renderer.add_car_mesh(material_id, part_group, vertex_bytes, index_bytes, cockpit_hidden, cockpit_ext_hidden);
    }

    pub fn load_driver_rig(&mut self, json: &str) -> Result<u32, JsValue> {
        let count = self.driver.load_json(json).map_err(|e| JsValue::from_str(&e))?;
        self.renderer.upload_driver_joints(&self.driver.joint_mats);
        Ok(count as u32)
    }

    pub fn add_driver_mesh(&mut self, material_id: u32, vertex_bytes: &[u8], index_bytes: &[u8]) {
        self.renderer.add_driver_mesh(material_id, vertex_bytes, index_bytes);
    }

    pub fn add_render_tile(
        &mut self,
        id: &str,
        bounds: &[f32],
        vertex_bytes: &[u8],
        index_bytes: &[u8],
        groups_json: &str,
    ) -> Result<(), JsValue> {
        if bounds.len() < 6 {
            return Err(JsValue::from_str("bounds needs 6 floats"));
        }
        let parsed: Vec<JsTileGroup> =
            serde_json::from_str(groups_json).map_err(|e| JsValue::from_str(&e.to_string()))?;
        let groups = parsed
            .into_iter()
            .map(|g| TileDrawGroup {
                material_id: g.material,
                index_start: g.index_start,
                index_count: g.index_count,
                base_vertex: g.base_vertex,
            })
            .collect();
        self.renderer.add_render_tile(
            id.to_string(),
            [bounds[0], bounds[1], bounds[2], bounds[3], bounds[4], bounds[5]],
            vertex_bytes,
            index_bytes,
            groups,
        );
        Ok(())
    }

    /// Uzak oyuncuların çarpışma gövdeleri (native koordinat; taban = CoG - 0.55 m).
    fn remote_bodies(&self) -> Vec<physics::RemoteBody> {
        // `render_frame` ile aynı dilim kuralı (14 / eski 13 baytlık paket); uyumsuz
        // dilimleme fizik ile çizimi farklı araçlara kaydırırdı.
        let stride = if !self.remote_players.is_empty() && self.remote_players.len() % 14 == 0 { 14 } else if !self.remote_players.is_empty() && self.remote_players.len() % 13 == 0 { 13 } else { 14 };
        self.remote_players
            .chunks_exact(stride)
            .take(11)
            .filter(|c| c[0].is_finite() && c[1].is_finite() && c[2].is_finite())
            .map(|c| physics::RemoteBody {
                position: Vec3::new(c[0], c[1] - 0.55, c[2]),
                yaw: c[3],
                pitch: c[7],
                speed: c[4],
            })
            .collect()
    }

    pub fn tick(&mut self, dt: f32, input_mask: u32, gear_pulse: i32) -> Result<(), JsValue> {
        self.physics.sync_traffic(&self.traffic, &self.remote_bodies());
        self.physics.step(dt, input_mask, gear_pulse);
        self.render_frame(dt)
    }

    fn render_frame(&mut self, dt: f32) -> Result<(), JsValue> {
        let perf = web_sys::window().and_then(|w| w.performance());
        let t0 = perf.as_ref().map(|p| p.now()).unwrap_or(0.0);

        self.elapsed += dt;
        // Oyuncu↔uzak R35 2-daire ayrıştırması: aynı katmanda (|dy|<=2.2)
        // çakışan uzak varsa oyuncu native xz'yi en derin itmeyle dışarı taşı
        // (uzak sabit). Üst geçitler atlanır, NaN/girdap yok.
        if self.player_collision && self.physics.initialized && !self.remote_players.is_empty() {
            let (pos, yaw) = {
                let tel = &self.physics.telemetry;
                (tel.native_pos, tel.heading)
            };
            let push = resolve_remote_car_collisions(pos, yaw, &self.remote_players);
            if push.length_squared() > 1e-12 && push.is_finite() {
                self.physics.telemetry.native_pos.x += push.x;
                self.physics.telemetry.native_pos.z += push.z;
            }
        }
        if self.traffic_collision {
            let remotes = self.remote_bodies();
            self.physics.apply_traffic_impacts(&mut self.traffic, &remotes);
        }
        if self.physics.initialized {
            self.traffic.step_wrecks(dt, PhysicsWorld::world_ray, PhysicsWorld::ground_height);
        }

        let tel = &self.physics.telemetry;
        self.trip_km += tel.speed_mps.abs() * dt.max(0.0) / 1000.0;
        let native_pos = if self.physics.initialized {
            tel.native_pos
        } else {
            self.spawn_pos
        };

        let car_mat = if self.physics.initialized {
            tel.graphics_matrix
        } else {
            Mat4::from_translation(Vec3::new(0.0, self.spawn_pos.y, 0.0))
                * Mat4::from_rotation_y(self.spawn_heading)
        };
        // scene.js: rigHold.apply(rig, duruş oturdu) — duran araçta gövde
        // pozunun mikro titreşimini tutar. Bekçi drive-physics.js `read()`
        // ile aynıdır: tam duruş ~1 sn sürmeden (300 fizik adımı) tutma kurulmaz.
        let settled = self.physics.rest_settled();
        let car_mat = {
            let (scale, mut rot, mut pos) = car_mat.to_scale_rotation_translation();
            if self.rig_hold.apply(&mut pos, &mut rot, settled) {
                Mat4::from_scale_rotation_translation(scale, rot, pos)
            } else {
                car_mat
            }
        };
        self.car_matrix = car_mat;
        self.last_native_pos = tel.native_pos;
        // vehicle.js engineForce/tickVehicleEffects: sinyal dönüş sonrası otomatik kapanır.
        // `p.steer`/`p.yawRate` karşılıkları telemetrideki `steer_norm`/`yaw_rate`.
        {
            let (steer_n, yaw_r) = (tel.steer_norm, tel.yaw_rate);
            let (sig, travel) = signal_autocancel(self.signal, self.turn_travel, steer_n, yaw_r, dt);
            self.signal = sig;
            self.turn_travel = travel;
        }
        let steer_rot = Mat4::from_translation(self.steer_pivot)
            * Mat4::from_axis_angle(self.steer_axis, tel.steer_angle)
            * Mat4::from_translation(-self.steer_pivot);
        let steer_mat = car_mat * steer_rot;
        // R35 source needle curves from car-model.js (lines 1491-1494, 1517): rotate(+angle) around each node's local Z axis
        let rpm_rad = (tel.rpm * 0.026125).to_radians();
        let speed_rad = ((tel.speed_mps.abs() * 3.6) * 0.7646893).to_radians();
        let rpm_mat = car_mat
            * Mat4::from_translation(self.rpm_pivot)
            * Mat4::from_axis_angle(self.needle_axes[0], rpm_rad)
            * Mat4::from_translation(-self.rpm_pivot);
        let speed_mat = car_mat
            * Mat4::from_translation(self.speed_pivot)
            * Mat4::from_axis_angle(self.needle_axes[1], speed_rad)
            * Mat4::from_translation(-self.speed_pivot);

        // Accessory temperature step from tickVehicleEffects in src/vehicle.js.
        let water_target = if tel.rpm > 0.0 && tel.fuel > 0.0 { 83.0 + tel.gas_pedal * 10.0 + tel.turbo * 2.0 } else { 22.0 };
        self.water_temperature += (water_target - self.water_temperature) * (1.0 - (-0.003 * dt).exp());
        let fuel_rad = (tel.fuel * 1.040541).to_radians();
        let water_rad = (-31.0 + (self.water_temperature.clamp(50.0, 130.0) - 50.0) * 0.925).to_radians();
        let fuel_mat = car_mat * Mat4::from_translation(self.fuel_pivot)
            * Mat4::from_axis_angle(self.needle_axes[2], fuel_rad) * Mat4::from_translation(-self.fuel_pivot);
        let water_mat = car_mat * Mat4::from_translation(self.water_pivot)
            * Mat4::from_axis_angle(self.needle_axes[3], water_rad) * Mat4::from_translation(-self.water_pivot);

        if let Some(last) = self.last_gear {
            if tel.gear != 0 && tel.gear != last {
                self.shift = Some((usize::from(tel.gear < last), self.elapsed));
                // vehicle.js shiftAfterfire: manuel, yukarı vites, önceki vites > 0, |hız| > 3, rpm >= 7000, gaz >= 0,8, boost > 0,5
                if last > 0 && tel.gear > last && tel.fuel > 0.0 && tel.speed_mps.abs() > 3.0
                    && tel.rpm >= 7000.0 && tel.gas_pedal >= 0.8 && tel.turbo > 0.5 && self.backfire_cooldown <= 0.0 {
                    self.flame_remaining = 0.2;
                    self.backfire_cooldown = 0.3;
                }
            }
        }
        if tel.gear != 0 {
            self.last_gear = Some(tel.gear);
        }
        // car-model.js update(): disk parlaması = maxGlow * fren * clamp((|açısalHız|-10)/150), gecikmeli (kazanç 0,95 / 0,995)
        const BRAKE_GLOW_MAX: [f32; 4] = [70.0, 70.0, 50.0, 50.0];
        for i in 0..4 {
            let angular_speed = tel.wheels[i][3].abs();
            let target = BRAKE_GLOW_MAX[i] * tel.brake_pedal.clamp(0.0, 1.0) * ((angular_speed - 10.0) / 150.0).clamp(0.0, 1.0);
            let lag = if target > self.disc_glow[i] { 0.95 } else { 0.995 };
            self.disc_glow[i] += (target - self.disc_glow[i]) * (dt * (1.0 - lag) * 60.0).clamp(0.0, 1.0);
        }
        // vehicle.js tickVehicleEffects: 3000..8000 rpm, gaz > 0,8 ve boost > 0,5 iken 0,5 sn dolar; gaz < 0,4 olunca
        // dolmuşsa 0,2 sn geri tepme (cooldown 0,3 sn).
        self.flame_remaining = (self.flame_remaining - dt).max(0.0);
        self.backfire_cooldown = (self.backfire_cooldown - dt).max(0.0);
        if tel.fuel > 0.0 && tel.rpm >= 3000.0 && tel.rpm <= 8000.0 {
            if tel.gas_pedal > 0.8 && tel.turbo > 0.5 {
                self.backfire_charge = (self.backfire_charge + dt).min(0.5);
                if self.backfire_charge >= 0.5 {
                    self.backfire_armed = true;
                }
            } else if tel.gas_pedal < 0.4 {
                if self.backfire_armed && self.backfire_cooldown <= 0.0 {
                    self.flame_remaining = 0.2;
                    self.backfire_cooldown = 0.3;
                }
                self.backfire_armed = false;
                self.backfire_charge = 0.0;
            }
        } else {
            self.backfire_armed = false;
            self.backfire_charge = 0.0;
        }
        // exhaust-flames.js update(): zarf = attack(0,025 sn) * release(0,08 sn)
        let flame_intensity = if self.flame_remaining > 0.0 {
            if self.flame_remaining > self.flame_duration + 0.01 || self.flame_duration <= 0.0 {
                self.flame_duration = self.flame_remaining;
            }
            let age = (self.flame_duration - self.flame_remaining).max(0.0);
            (age / 0.025).min(1.0) * (self.flame_remaining / 0.08).min(1.0)
        } else {
            self.flame_duration = 0.0;
            0.0
        };
        let active_shift = self.shift.map(|(direction, start)| (direction, self.elapsed - start))
            .filter(|(_, elapsed)| *elapsed < SHIFT_DURATION);
        self.shift = self.shift.filter(|_| active_shift.is_some());
        let paddle_matrices = std::array::from_fn(|index| {
            if index == 2 {
                // car-model.js L1593-1596: GEARDRIVE/gearR seçici duruşu, vites != 0 iken son kare
                let clip = if tel.gear < 0 { &self.paddles[3] } else { &self.paddles[2] };
                let phase = if tel.gear != 0 { 1.0 } else { 0.0 };
                return clip.as_ref().map_or(car_mat, |clip| car_mat * clip.delta(phase));
            }
            let phase = active_shift.filter(|(direction, _)| *direction == index)
                .map_or(0.0, |(_, elapsed)| elapsed / SHIFT_DURATION);
            self.paddles[index].as_ref().map_or(car_mat, |clip| car_mat * clip.delta(phase))
        });
        let wiper_phase = self.wiper_phase.rem_euclid(1.0);
        let wiper_matrices = std::array::from_fn(|index| {
            self.wipers[index].as_ref().map_or(car_mat, |clip| car_mat * clip.delta(wiper_phase))
        });
        // car-model.js update(): hubMatrix -> düğümün konumu ve dönüşü (ölçek dinlenme ölçeği), ardından X ekseninde
        // birikmiş dönüş; duruş oturunca (`settled`, JS restPose ile aynı kapı) son dönüş tutulur.
        let wheel_matrices = std::array::from_fn(|i| {
            let Some((parent, world)) = self.wheel_nodes[i] else { return car_mat };
            let mut rotation = tel.wheel_rotation[i];
            if settled {
                rotation = *self.wheel_rest_rotation[i].get_or_insert(rotation);
            } else {
                self.wheel_rest_rotation[i] = None;
            }
            let (rest_scale, _, _) = (parent.inverse() * world).to_scale_rotation_translation();
            let (_, hub_rotation, hub_position) = tel.wheel_hub[i].to_scale_rotation_translation();
            let local = Mat4::from_scale_rotation_translation(
                rest_scale,
                hub_rotation * Quat::from_axis_angle(Vec3::X, rotation),
                hub_position,
            );
            car_mat * parent * local * world.inverse()
        });

        if self.driver.loaded {
            let joints = self.driver.evaluate(tel.steer_angle.to_degrees(), active_shift, tel.acc_g, dt);
            self.renderer.upload_driver_joints(joints);
        }

        let (cam_pos, forward, up) = if self.camera_mode == 1 {
            // Three.js drive-cameras.js: axle mount, acceleration lag and look orbit.
            let kmh = tel.speed_mps.abs() * 3.6;
            let moving = (kmh * 0.1).clamp(0.0, 1.0);
            let upright = if self.physics.initialized { tel.upright } else { car_mat.y_axis.y > 0.0 };
            let desired = Vec3::new(
                -(tel.acc_g[0] * 0.4).clamp(-0.5, 0.5) * moving,
                if upright { 1.4 } else { -1.4 },
                3.0 - (tel.acc_g[2] * -0.2).clamp(-0.5, 0.5) * moving,
            );
            let offset = match self.chase_offset {
                Some(old) if kmh >= 2.0 && old.distance_squared(desired) < 2.0 =>
                    old.lerp(desired, (dt * 3.0).clamp(0.0, 1.0)),
                _ => desired,
            };
            self.chase_offset = Some(offset);

            let axle = tel.rear_axle.unwrap_or(Vec3::new(0.0, 0.33, 1.3));
            let (look_sin, look_cos) = self.look_yaw.sin_cos();
            let eye = car_mat.transform_point3(axle + Vec3::new(
                offset.x + look_sin * offset.z,
                offset.y,
                look_cos * offset.z,
            ));
            let target = car_mat.transform_point3(axle + Vec3::NEG_Z * 4.0);
            let forward = (target - eye).normalize();
            let right = forward.cross(Vec3::Y).normalize();
            let up = right.cross(forward);
            let pitch = Quat::from_axis_angle(right, 2.0_f32.to_radians() + self.look_pitch);
            (eye, pitch * forward, pitch * up)
        } else if self.camera_mode == 4 {
            // scene.js exterior: orbit in world space, including when the car rolls.
            self.orbit_angle += self.look_yaw * dt * 1.4;
            let (sin, cos) = self.orbit_angle.sin_cos();
            let eye = car_mat.w_axis.truncate()
                + Vec3::new(sin * self.orbit_distance, 2.1, cos * self.orbit_distance);
            let target = car_mat.transform_point3(Vec3::Y * 0.85);
            (eye, (target - eye).normalize(), Vec3::Y)
        } else if matches!(self.camera_mode, 2 | 3) {
            // drive-cameras.js R35 mounts share body translation. Bumper axes follow the rig.
            let body = if self.physics.initialized { tel.body_matrix } else { car_mat };
            let (mount, axes, pitch) = if self.camera_mode == 2 {
                (Vec3::new(0.0, 0.72, -0.52), body, -0.416254_f32)
            } else {
                (Vec3::new(0.0, 0.75, -2.4), car_mat, 0.0)
            };
            let eye = body.transform_point3(mount);
            let rotation = Quat::from_mat3(&glam::Mat3::from_mat4(axes)).normalize()
                * Quat::from_rotation_y(self.look_yaw)
                * Quat::from_rotation_x(pitch.to_radians() + self.look_pitch);
            (eye, rotation * Vec3::NEG_Z, rotation * Vec3::Y)
        } else {
            // Exact Three.js DEFAULT_CAMERA_SETTINGS + stepBasicNeck (neck-basic.js)
            let base_eye = R35_EYE + self.cam_offset;
            let base_pitch = (-4.773_f32).to_radians();
            let (eye_local, q_neck) = if let Some(script) = self.script_neck.as_mut() {
                script.step(dt, tel.speed_mps, tel.side_speed_mps, tel.acc_g, tel.neck_ground, base_eye, base_pitch)
            } else {
                self.neck.step(
                    dt,
                    tel.acc_g,
                    tel.steer_norm,
                    tel.speed_mps,
                    tel.side_speed_mps,
                    tel.local_vertical_speed,
                    tel.body_pitch,
                    tel.body_roll,
                    base_eye,
                    base_pitch,
                    3.0,
                )
            };
            let cp = car_mat.transform_point3(eye_local);
            // scene.js applies the camera panel and user look to the YXZ pose after Neck FX.
            let (yaw, pitch, roll) = q_neck.to_euler(EulerRot::YXZ);
            let rotation = Quat::from_euler(
                EulerRot::YXZ,
                yaw + self.look_yaw - self.cam_yaw_deg.to_radians(),
                pitch + self.look_pitch + self.cam_pitch_deg.to_radians(),
                roll,
            );
            let local_fwd = rotation * Vec3::NEG_Z;
            let local_up = rotation * Vec3::Y;
            let fwd = car_mat.transform_vector3(local_fwd).normalize();
            let u = car_mat.transform_vector3(local_up).normalize();
            (cp, fwd, u)
        };

        // scene.js: cameraHold.apply(camera, rest && cockpit) — kamera rig'in çocuğu olduğundan tutma rig yerelinde yapılır.
        let (cam_pos, forward, up) = if self.camera_mode == 0 {
            let inv = car_mat.inverse();
            let mut local_pos = inv.transform_point3(cam_pos);
            let lf = inv.transform_vector3(forward).normalize();
            let lu = inv.transform_vector3(up).normalize();
            let lr = lf.cross(lu).normalize();
            let mut local_rot = Quat::from_mat3(&glam::Mat3::from_cols(lr, lr.cross(lf), -lf)).normalize();
            if self.camera_hold.apply(&mut local_pos, &mut local_rot, settled) {
                let m = car_mat * Mat4::from_rotation_translation(local_rot, local_pos);
                (m.transform_point3(Vec3::ZERO), m.transform_vector3(Vec3::NEG_Z).normalize(), m.transform_vector3(Vec3::Y).normalize())
            } else {
                (cam_pos, forward, up)
            }
        } else {
            (cam_pos, forward, up)
        };
        // world-environment.js roofTarget: 3 yukarı ışın (kapalılık) + 3 kamera ışını (bakış görünürlüğü), 0,4 sn'de bir
        self.roof_timer += dt;
        if self.physics.initialized && self.roof_timer >= 0.4 {
            self.roof_timer = 0.0;
            self.roof_native = native_pos.to_array();
            let mut covered = 0.0f32;
            for x in [-1.5f32, 0.0, 1.5] {
                let hit = physics::PhysicsWorld::world_ray(Vec3::new(native_pos.x + x, native_pos.y + 0.8, native_pos.z), Vec3::Y, 28.0);
                if hit.is_finite() {
                    covered += (1.0f32 - hit / 28.0).max(0.25);
                }
            }
            self.roof_covered = covered / 3.0;
            let mut open = 0.0f32;
            let origin = Vec3::new(native_pos.x - cam_pos.x, cam_pos.y, native_pos.z - cam_pos.z);
            for angle in [-0.45f32, 0.0, 0.45] {
                let mut d = Quat::from_axis_angle(Vec3::Y, angle) * forward;
                d.y += 0.2;
                let d = d.normalize();
                let hit = physics::PhysicsWorld::world_ray(origin, Vec3::new(-d.x, d.y, -d.z), 35.0);
                open += if hit.is_finite() { (hit / 35.0).min(1.0) } else { 1.0 };
            }
            self.look_visibility = open / 3.0;
        }
        self.last_cam = [cam_pos.x, cam_pos.y, cam_pos.z, forward.x, forward.y, forward.z];
        let view = Mat4::look_to_rh(cam_pos, forward, up);
        let (fov, near, far) = match self.camera_mode {
            1 => (60.0_f32, 1.0, 2400.0),
            2 | 3 => (60.0_f32, 0.05, 1800.0),
            _ => (self.fov_deg, 0.035, 1800.0),
        };
        let proj = Mat4::perspective_rh(fov.to_radians(), self.renderer.aspect(), near, far);
        self.renderer.set_post_proj(proj);
        let view_proj = proj * view;

        if let Some(idx) = &self.lights {
            idx.gather_nearby(native_pos, 1.0 - self.day.sun_dir[3], &mut self.active_lights);
        }
        let traffic_frustum = Frustum::from_view_proj(view_proj);
        let heading = if self.physics.initialized { tel.heading } else { self.spawn_heading };
        // Host dual-driver anchors (mp_mode == 1): remote pos/heading/speed.
        if self.mp_traffic_mode == 1 {
            let stride = if !self.remote_players.is_empty() && self.remote_players.len() % 14 == 0 { 14 } else if !self.remote_players.is_empty() && self.remote_players.len() % 13 == 0 { 13 } else { 14 };
            let anchors: Vec<traffic::RemoteAnchor> = self.remote_players
                .chunks_exact(stride)
                .filter(|c| c[0].is_finite() && c[1].is_finite() && c[2].is_finite())
                .map(|c| traffic::RemoteAnchor {
                    pos: Vec3::new(c[0], c[1], c[2]),
                    heading: if c[3].is_finite() { c[3] } else { 0.0 },
                    speed: if c[4].is_finite() { c[4] } else { 0.0 },
                })
                .collect();
            self.traffic.set_remote_anchors(anchors);
        } else if !self.traffic.remote_anchors.is_empty() {
            self.traffic.set_remote_anchors(Vec::new());
        }
        self.traffic.step(dt, native_pos, heading, tel.speed_mps, &traffic_frustum);
        // Lastik dumanı efekti kullanıcı isteğiyle tamamen devre dışı.
        self.renderer.set_tire_smoke(&self.tire_smoke.positions, false);
        self.traffic.build_instances(
            native_pos,
            &PhysicsWorld::ground_height,
            &mut self.traffic_instances,
            &mut self.traffic_ranges,
        );
        // Uzak multiplayer oyuncuları trafik sedanı yerine gerçek R35 dış görünümüyle çizilir.
        // `body_matrix.inverse() * graphics_matrix` fizik ağırlık merkezinden R35 görsel
        // tabanına olan sabit ofseti taşır; böylece lastikler yola tam oturur (uçma biter).
        let local_gfx_offset = if self.physics.initialized {
            tel.body_matrix.inverse() * tel.graphics_matrix
        } else {
            // Fizik henüz yoksa bile tekerlek tabanda dursun (CoG → görsel taban ≈ -0.55 m).
            Mat4::from_translation(Vec3::new(0.0, -0.55, 0.0))
        };
        let remote_blink = (self.elapsed / 0.38).floor() as i64 % 2 == 0;
        // Yerel ön tekerleğin hub dönüşünden direksiyon işaretini öğren: uzak tekerlekler
        // yerel araçla aynı yöne dönsün (hub = Ry(k*steer) * dinlenme dönüşü).
        if self.physics.initialized && tel.steer_angle.abs() > 0.03 {
            if let Some((parent, world)) = self.wheel_nodes[0] {
                let (_, rest_rot, _) = (parent.inverse() * world).to_scale_rotation_translation();
                let (_, hub_rot, _) = tel.wheel_hub[0].to_scale_rotation_translation();
                let d = hub_rot * rest_rot.inverse();
                let yaw = 2.0 * d.y.atan2(d.w);
                let yaw = if yaw > std::f32::consts::PI { yaw - std::f32::consts::TAU } else if yaw < -std::f32::consts::PI { yaw + std::f32::consts::TAU } else { yaw };
                if yaw.abs() > 0.01 {
                    self.remote_steer_sign = if yaw * tel.steer_angle > 0.0 { 1.0 } else { -1.0 };
                }
            }
        }
        // Local headlight anchors in car space (reused for remote world transform below).
        let (hl_local_center, hl_local_half, hl_local_dir) = match self.headlight_anchors {
            Some([l, r]) => {
                let c = (l + r) * 0.5;
                (Vec3::new(c.x, c.y, c.z - 0.06), (r.x - l.x) * 0.5, Vec3::new(0.0, -1.0, -69.94))
            }
            None => (Vec3::new(0.0, 0.65, -2.0), 0.6, Vec3::new(0.0, -0.55, -68.0)),
        };
        // 14 floats per player: [x,y,z,yaw,speed,brake,steer,pitch,roll,r,g,b,flags,peer_id];
        // tolerate legacy 13-float payloads (peer_id = u32::MAX).
        let stride = if !self.remote_players.is_empty() && self.remote_players.len() % 14 == 0 { 14 } else if !self.remote_players.is_empty() && self.remote_players.len() % 13 == 0 { 13 } else { 14 };
        let mut remote_cars = Vec::with_capacity(self.remote_players.len() / stride.max(1));
        let mut best_remote: Option<(f32, Vec3, Vec3, f32, f32)> = None; // (dist2, pos, dir, half, power)
        for (slot, chunk) in self.remote_players.chunks_exact(stride).enumerate().take(11) {
            let (x, y, z, yaw, speed, brake, steer, pitch, roll, r, g, b, flags_f) =
                (chunk[0], chunk[1], chunk[2], chunk[3], chunk[4], chunk[5], chunk[6],
                 chunk[7], chunk[8], chunk[9], chunk[10], chunk[11], chunk[12]);
            let peer_id = if stride >= 14 { chunk[13] as u32 } else { u32::MAX };
            // Bozuk paket (NaN/sonsuz) ne tekerlek fazını ne GPU matrisini zehirlesin.
            if !chunk.iter().all(|v| v.is_finite()) {
                continue;
            }
            // Wheel spin integrates per slot: spin += speed * dt / 0.34.
            self.remote_wheel_spin[slot] += speed * dt.max(0.0) / 0.34;
            let remote_native = Vec3::new(x, y, z);
            let dx = remote_native.x - native_pos.x;
            let dz = remote_native.z - native_pos.z;
            if dx * dx + dz * dz > 500.0 * 500.0 {
                continue;
            }
            let flags = flags_f as u32;
            let hl = (flags & 3) as u8;
            let reverse = (flags & 4) != 0;
            let sig_left = (flags & 8) != 0;
            let sig_right = (flags & 16) != 0;
            let hazards = (flags & 32) != 0;
            let body = remote_car_matrix(native_pos, remote_native, yaw, pitch, roll, local_gfx_offset);
            let spin = self.remote_wheel_spin[slot];
            let wheels: [Mat4; 4] = std::array::from_fn(|i| {
                let Some((parent, world)) = self.wheel_nodes[i] else { return body };
                let (rest_scale, rest_rot, rest_pos) =
                    (parent.inverse() * world).to_scale_rotation_translation();
                // Yerel araçla aynı: direksiyon ve yuvarlanma araç ekseninde (steer * Rx(-spin) * rest_rot);
                // böylece sağ/sol tekerleklerdeki 180° Y dinlenme farkı tekerlekleri ters yöne döndürmez.
                let steer_rot = if i < 2 {
                    Quat::from_axis_angle(Vec3::Y, self.remote_steer_sign * steer)
                } else {
                    Quat::IDENTITY
                };
                body * parent
                    * Mat4::from_scale_rotation_translation(
                        rest_scale,
                        steer_rot * Quat::from_axis_angle(Vec3::X, -spin) * rest_rot,
                        rest_pos,
                    )
                    * world.inverse()
            });
            // Exact same formula as local car in renderer.rs render().
            let lamps = [
                if brake > 0.3 { 130.0 } else if hl > 0 { 16.0 } else { 0.0 },
                if hl > 0 { 40.0 } else { 0.0 },
                if hl > 0 { 24.0 } else { 0.0 },
                if hl == 2 { 36.0 } else { 0.0 },
            ];
            let lamps2 = [
                if reverse { 10.0 } else { 0.0 },
                if remote_blink && (hazards || sig_left) { 30.0 } else { 0.0 },
                if remote_blink && (hazards || sig_right) { 30.0 } else { 0.0 },
                if hl > 0 { 10.0 } else { 0.0 },
            ];
            remote_cars.push(renderer::RemoteCarRender {
                body,
                wheels,
                lamps,
                lamps2,
                paint: [r, g, b],
                skin_id: if peer_id == u32::MAX { None } else { self.remote_player_skins.get(&peer_id).cloned() },
            });
            // Closest lit remote car within 250 m lights road/walls/traffic/player car.
            if hl > 0 {
                let dx = x - native_pos.x;
                let dy = y - native_pos.y;
                let dz = z - native_pos.z;
                let d2 = dx * dx + dy * dy + dz * dz;
                if d2 <= 250.0 * 250.0 && best_remote.map_or(true, |(bd, _, _, _, _)| d2 < bd) {
                    let r_hl_pos = body.transform_point3(hl_local_center);
                    let r_hl_dir = body.transform_vector3(hl_local_dir).normalize();
                    let r_hl_power = if hl == 2 { 1700.0 } else { 900.0 };
                    best_remote = Some((d2, r_hl_pos, r_hl_dir, hl_local_half, r_hl_power));
                }
            }
        }
        self.renderer.set_remote_cars(&remote_cars);
        if let Some((_, r_pos, r_dir, r_half, r_power)) = best_remote {
            self.renderer.set_remote_headlight(r_pos, r_dir, r_half, r_power);
        } else {
            self.renderer.set_remote_headlight(Vec3::ZERO, Vec3::NEG_Z, hl_local_half, 0.0);
        }
        // Kabin ızgarası: arabaya en çok ışık veren lambaların oklüzyonu CPU'da.
        if self.cabin_grid.db_len() == 0 {
            if let Some(idx) = &self.lights {
                self.cabin_grid.set_db(&idx.lights);
            }
        }
        let amb = self.cabin_data.as_ref().map(|c| (c.amb_min, c.amb_size));
        if let Some((amb_min, amb_size)) = amb {
            let night_frac = (1.0 - self.day.sun_dir[3]).clamp(0.0, 1.0);
            let sun_moon = [
                ([self.day.moon[0], self.day.moon[1], self.day.moon[2]],
                    [self.day.moon_rgb[0], self.day.moon_rgb[1], self.day.moon_rgb[2]]),
                ([self.day.sun_dir[0], self.day.sun_dir[1], self.day.sun_dir[2]],
                    [self.day.sun_rgb[0], self.day.sun_rgb[1], self.day.sun_rgb[2]]),
            ];
            self.cabin_grid.update(
                native_pos.x, native_pos.z,
                native_pos.x, native_pos.y, native_pos.z,
                night_frac, amb_min, amb_size, sun_moon,
                self.car_matrix.inverse().to_cols_array_2d(),
            );
        }

        let blink = (self.elapsed / 0.38).floor() as i64 % 2 == 0;
        let lit = |on: bool| if blink && on { 30.0 } else { 0.0 };
        self.renderer.set_lamps2([
            if tel.gear < 0 { 10.0 } else { 0.0 },
            lit(self.hazards || self.signal == -1),
            lit(self.hazards || self.signal == 1),
            if self.headlight_mode > 0 { 10.0 } else { 0.0 },
        ]);
        // scene.js: ışık = çapa (z −0,06), hedef = (çapa.x, çapa.y−1, çapa.z−70); gölgesiz, iki far simetrik
        let (hl_center, hl_half, hl_dir) = (hl_local_center, hl_local_half, hl_local_dir);
        self.day.hemi_ground[3] = hl_half;
        let headlight_pos = car_mat.transform_point3(hl_center);
        let headlight_dir = car_mat.transform_vector3(hl_dir).normalize();
        let headlight_power = match self.headlight_mode {
            0 => 0.0,
            1 => 520.0,
            _ => 1050.0,
        };
        // rain3d.js: Pure/CSP havadaki damlalar (sahne çerçevesinde), kabin tavan kalkanı ve harita kapanması
        {
            if self.physics.loaded_collision_tiles != self.collision_seen {
                self.collision_seen = self.physics.loaded_collision_tiles;
                self.collision_epoch = self.collision_epoch.wrapping_add(1);
            }
            let ray = |o: Vec3, d: Vec3, len: f32| physics::PhysicsWorld::world_ray(o, d, len);
            let shelter = Some(car_mat.inverse()); // R35 çatısı kapalı (car.roofOpen yok)
            let rain = self.rain_strength as f64;
            self.rain3d.update(rain3d::Rain3dFrame {
                dt: dt as f64,
                camera: cam_pos,
                forward,
                view_proj: proj * view,
                rain,
                origin: [native_pos.x as f64, native_pos.z as f64],
                wind: self.rain_wind,
                collision_epoch: self.collision_epoch,
                shelter,
                ray: &ray,
            });
            // rain-splashes.js: RoadWater.update (puddles pencere/pişirme) + RainSplashes.update
            let bake = self.puddles.update_gpu(native_pos.x as f64, native_pos.z as f64);
            self.renderer.apply_rain_map(&bake, self.splash_weather[0] as f32);
            {
                self.rain3d.occlusion.begin_frame(&self.rain_wind, self.collision_epoch, cam_pos.y as f64);
                let (road_wet, road_water) = self.renderer.road_reservoirs();
                let occlusion = &mut self.rain3d.occlusion;
                let mut height_at = |x: f64, y: f64, z: f64| occlusion.height_at(x, y, z, &ray);
                let count = self.splashes.update(&mut rain_splashes::SplashInput {
                    dt: dt as f64,
                    rain: self.splash_weather[0],
                    weather_water: self.splash_weather[1],
                    eye: [cam_pos.x as f64, cam_pos.y as f64, cam_pos.z as f64],
                    native: [native_pos.x as f64, native_pos.z as f64],
                    height_at: &mut height_at,
                    road_wet: road_wet as f64,
                    road_water: road_water as f64,
                    puddles: &self.puddles,
                });
                self.renderer.set_splashes(&(proj * view).to_cols_array(), cam_pos.to_array(), &self.splashes.instances, count);
            }
            let mut u = [0.0f32; 48];
            u[0..16].copy_from_slice(&(proj * view).to_cols_array());
            u[16..19].copy_from_slice(&cam_pos.to_array());
            let aspect_h = self.renderer.internal_height() as f32;
            u[20] = 2.0 / (proj.y_axis.y * aspect_h);
            u[21] = self.rain3d.stretching;
            u[22] = 1.0;
            let amb = self.day.hemi_sky;
            u[24..27].copy_from_slice(&[amb[0], amb[1], amb[2]]);
            // headlight SpotLight: renk × güç, cos(angle), cos(angle*(1-penumbra))
            let (hl_pos, hl_dir, hl_power) = (headlight_pos, headlight_dir, headlight_power);
            let hl_angle: f32 = if self.headlight_mode == 2 { 0.4 } else { 0.27 };
            u[28..31].copy_from_slice(&hl_pos.to_array());
            u[32..35].copy_from_slice(&hl_dir.to_array());
            u[35] = hl_angle.cos();
            if hl_power > 0.0 && self.rain3d.count > 0 {
                u[36..39].copy_from_slice(&[hl_power, hl_power, hl_power]);
                u[39] = (hl_angle * (1.0 - 0.65)).cos();
            } else {
                u[39] = 0.99;
            }
            // en güçlü yakın sokak lambası (strength / (1 + d²))
            let mut score = 0.0f32;
            for l in &self.active_lights {
                let d = Vec3::new(l.pos_range[0] - cam_pos.x, l.pos_range[1] - cam_pos.y, l.pos_range[2] - cam_pos.z);
                let at = l.color_power[3] / (1.0 + d.length_squared());
                if at > score {
                    score = at;
                    u[40..43].copy_from_slice(&[l.pos_range[0], l.pos_range[1], l.pos_range[2]]);
                    u[44..47].copy_from_slice(&[l.color_power[0] * l.color_power[3], l.color_power[1] * l.color_power[3], l.color_power[2] * l.color_power[3]]);
                }
            }
            self.renderer.set_rain3d(self.rain3d.count, &u, &self.rain3d.pos, &self.rain3d.dir);
            // Cam boncuk simi: gerçek pane + yağmur izi + silecek dilim geçmişi +
            // ivme izdüşümü beslemesi + tipli su/iz/final çerçevesi (gerçek
            // pencere açıklığı + silecek durumu; çıktı kapısı kapalı).
            let blade_currents = self.blade_current_uvs();
            let lateral_accel = tel.lateral_acceleration as f64;
            let windows = [self.window_driver, self.window_passenger];
            let wiper_on = self.wiper_on as f64;
            Self::step_windscreen(
                &mut self.windscreen,
                &mut self.windscreen_accum,
                self.windscreen_rain,
                self.windscreen_exposure,
                &self.glass_rain_panes,
                &self.rain3d,
                &self.car_matrix,
                tel.speed_mps as f64,
                lateral_accel,
                &mut self.last_speed_mps,
                &mut self.pane_accel,
                &mut self.glass_accel_valid,
                &mut self.last_lateral,
                &mut self.last_longitudinal,
                blade_currents,
                &mut self.blade_prev,
                &mut self.renderer,
                windows,
                wiper_on,
                dt as f64,
            );
        }
        // csp-lightning.js update(): süre += dt*10, >1 olunca gizlenir; şerit kameranın 500 m önünde
        {
            let mut u = [0.0f32; 32];
            let mut on = false;
            if self.lightning[0] > 0.0 {
                self.lightning_time += dt.max(0.0) * 10.0;
                if self.lightning_time > 1.0 {
                    self.lightning[0] = 0.0;
                } else {
                    on = true;
                    let size = self.lightning[8];
                    let mut f = Vec3::new(self.lightning[1], 0.0, self.lightning[3]);
                    f = f.normalize_or_zero();
                    let center = Vec3::new(cam_pos.x + f.x * 500.0, cam_pos.y + size * 0.5, cam_pos.z + f.z * 500.0);
                    u[0..16].copy_from_slice(&(proj * view).to_cols_array());
                    u[16..19].copy_from_slice(&center.to_array());
                    u[20..23].copy_from_slice(&[-f.z, 0.0, f.x]);
                    u[24] = self.lightning[7];
                    u[25] = self.lightning_time;
                    u[26] = size;
                    u[28..31].copy_from_slice(&[self.lightning[4], self.lightning[5], self.lightning[6]]);
                }
            }
            self.renderer.set_lightning(on, &u);
        }
        // weather-particles.js: kar/kül (kamera dünya konumunda), 1 px nokta listesi
        {
            let q = self.particle_params;
            self.particles.update(&weather_particles::ParticleInput {
                dt: dt as f64, camera: [cam_pos.x as f64, cam_pos.y as f64, cam_pos.z as f64], snow: q[0], snow_size: q[1], ash: q[2], ash_size: q[3],
                wind_x: q[4], wind_z: q[5], wind_speed: q[6], outdoor: q[7], now_ms: q[8],
            });
            let (sv, av) = (self.particles.snow.visible, self.particles.ash.visible);
            if sv || av {
                let srgb = |c: u32| -> [f32; 3] {
                    let f = |v: u32| {
                        let x = v as f32 / 255.0;
                        if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }
                    };
                    [f((c >> 16) & 255), f((c >> 8) & 255), f(c & 255)]
                };
                let mut u = [0.0f32; 32];
                u[0..16].copy_from_slice(&view_proj.to_cols_array());
                u[16..20].copy_from_slice(&[view.x_axis.z, view.y_axis.z, view.z_axis.z, view.w_axis.z]);
                u[20..23].copy_from_slice(&self.fog_weather.color);
                u[23] = q[9] as f32;
                let (sc, ac) = (srgb(0xe9f1f7), srgb(0x887968));
                u[24..27].copy_from_slice(&sc);
                u[27] = self.particles.snow.opacity;
                u[28..31].copy_from_slice(&ac);
                u[31] = self.particles.ash.opacity;
                let mut pts = vec![0.0f32; 1100 * 4];
                for (n, ch) in [&self.particles.snow, &self.particles.ash].iter().enumerate() {
                    for k in 0..550 {
                        let o = (n * 550 + k) * 4;
                        pts[o..o + 3].copy_from_slice(&ch.positions[k * 3..k * 3 + 3]);
                    }
                }
                self.renderer.set_weather_points(&u, &pts, sv, av);
            } else {
                self.renderer.set_weather_points(&[0.0; 32], &[], false, false);
            }
        }
        // ground-fog.js update: harita yerel uzayı = (oyuncu - dünya) xz
        self.fog_clock += dt.max(0.0) as f64;
        if let Some(fog) = self.ground_fog.as_mut() {
            let kinds: Vec<&str> = self.fog_weather.kinds.iter().map(|s| s.as_str()).collect();
            fog.update(&ground_fog::GroundFogUpdate {
                is_pure: self.fog_weather.is_pure,
                kind_names: &kinds,
                humidity: self.fog_weather.humidity,
                mist: self.fog_weather.mist,
                wind: self.fog_weather.wind,
                dt: dt as f64,
                fog_color: self.fog_weather.color,
                camera_local: [native_pos.x - cam_pos.x, cam_pos.y, native_pos.z - cam_pos.z],
                now: self.fog_clock,
            });
            let mut u = [0.0f32; 32];
            if fog.active {
                u[0..16].copy_from_slice(&view_proj.to_cols_array());
                let cl = fog.camera_local();
                u[16..19].copy_from_slice(&cl);
                u[20..23].copy_from_slice(&fog.color);
                u[23] = fog.density as f32;
                u[24..28].copy_from_slice(&[0.15, fog.params()[2], fog.params()[3], fog.params()[4]]);
                u[28] = native_pos.x;
                u[29] = native_pos.z;
            }
            let upload = fog.active && fog.dirty;
            if fog.active {
                fog.dirty = false;
            }
            self.renderer.set_ground_fog(fog.active, &u, if upload { Some(&fog.instances) } else { None });
        }
        // scene.js carLightMesh: araç kökü konumu + 0,02 m, yaw ile döner
        {
            let p = self.car_matrix.w_axis.truncate();
            let model = Mat4::from_translation(Vec3::new(p.x, p.y + 0.02, p.z)) * Mat4::from_rotation_y(self.carlight_state.1);
            self.renderer.set_car_lightmap(self.carlight_state.0, &(proj * view * model).to_cols_array());
        }
        self.renderer.update_cabin_grid(&[], self.cabin_grid.atlas_u8());
        self.renderer
            .render(
                view_proj,
                cam_pos,
                native_pos,
                headlight_pos,
                headlight_dir,
                headlight_power,
                car_mat,
                steer_mat,
                rpm_mat,
                speed_mat,
                fuel_mat,
                water_mat,
                paddle_matrices,
                wiper_matrices,
                wheel_matrices,
                tel.rpm,
                tel.speed_mps,
                [tel.acc_g[0], tel.acc_g[2]],
                self.disc_glow.map(|glow| glow / BRAKE_GLOW_MAX[0]),
                flame_intensity,
                tel.brake_pedal > 0.01,
                self.headlight_mode,
                self.camera_mode == 0,
                R35_EYE + self.cam_offset,
                self.day,
                self.active_lights.len(),
                &self.traffic_instances,
                &self.traffic_ranges,
                self.cabin_grid.upload_data(),
                dt,
                self.elapsed,
            )
            .map_err(|e| JsValue::from_str(&e))?;

        if let Some(p) = perf {
            self.last_cpu_ms = (p.now() - t0) as f32;
        }
        Ok(())
    }

    pub fn telemetry_json(&self) -> String {
        let t = &self.physics.telemetry;
        format!(
            "{{\"kmh\":{:.1},\"speed\":{:.2},\"rpm\":{:.0},\"gear\":{},\"throttle\":{:.3},\"brake\":{:.3},\"turbo\":{:.3},\"gasPedal\":{:.3},\"fuel\":{:.3},\"tripKm\":{:.5},\"shifting\":{},\"heading\":{:.4},\"cpuMs\":{:.2},\"drawCalls\":{},\"visibleTiles\":{},\"loadedTiles\":{},\"lights\":{},\"traffic\":{},\"trafficActive\":{},\"laneChanges\":{},\"shiftAnimating\":{},\"mirrorFrames\":[{},{},{}],\"timeOfDay\":{},\"crashes\":{},\"pos\":[{:.1},{:.1},{:.1}],\"bc\":{},\"limiter\":{},\"backfire\":{:.3},\"wheels\":[{}]}}",
            t.speed_mps * 3.6,
            t.speed_mps,
            t.rpm,
            t.gear,
            t.throttle,
            t.brake_pedal,
            t.turbo,
            t.gas_pedal,
            t.fuel,
            self.trip_km,
            t.shifting,
            t.heading,
            self.last_cpu_ms,
            self.renderer.last_draw_calls,
            self.renderer.last_visible_tiles,
            self.renderer.tiles.len(),
            self.active_lights.len(),
            self.traffic_instances.len(),
            self.traffic.cars.len(),
            self.traffic.completed_lane_changes,
            self.shift.is_some(),
            self.renderer.mirror_frames[0],
            self.renderer.mirror_frames[1],
            self.renderer.mirror_frames[2],
            self.time_of_day,
            self.traffic.crashes,
            t.native_pos.x,
            t.native_pos.y,
            t.native_pos.z,
            self.renderer.has_bc_compression,
            t.limiter_active,
            self.flame_remaining,
            t.wheels
                .iter()
                .map(|w| format!("{{\"load\":{:.1},\"slipAngle\":{:.4},\"slipRatio\":{:.4},\"angularVelocity\":{:.2},\"locked\":{},\"ndSlip\":{:.3}}}", w[0], w[1], w[2], w[3], w[4] > 0.5, w[5]))
                .collect::<Vec<_>>()
                .join(",")
        )
    }
}

/// `glass-rain.js` boyuna ivme izi (`lastSpeed`): gerçek hız farkından
/// boyuna ivme. `step` sim adımıdır (`h.min(0.1)` taşınır); payda
/// `max(1e-3, step)` ile korunur, sonuç `clamp_accel` ile ±25.
///
/// Güvenli davranış (referans kuralları):
/// - `step` sonlu değilse ya da `<= 0` ise durum değişmez, ivme 0.
/// - Hız sonlu değilse 0 sayılır (referans `Number.isFinite(drive?.speed) ? : 0`).
/// - İlk karede (`last == None`) `last` hıza kurulur, ivme 0
///   (referans `lastSpeed === undefined` dalı).
pub(crate) fn glass_longitudinal_step(
    last: Option<f64>,
    speed_now_in: f64,
    step_in: f64,
) -> (f64, Option<f64>) {
    if !step_in.is_finite() || step_in <= 0.0 {
        return (0.0, last);
    }
    let speed_now = if speed_now_in.is_finite() { speed_now_in } else { 0.0 };
    let Some(prev) = last else {
        return (0.0, Some(speed_now));
    };
    let denom = step_in.min(0.1).max(1e-3);
    let raw = (speed_now - prev) / denom;
    (crate::glass_rain::clamp_accel(raw), Some(speed_now))
}

/// `glass-rain.js` atalet dünyası: `accelWorld = across * lateral +
/// forward * longitudinal`. Çağıran iki terimi de kırpılmış verir.
pub(crate) fn glass_accel_world(
    across: [f64; 3],
    forward: [f64; 3],
    lateral: f64,
    longitudinal: f64,
) -> [f64; 3] {
    [
        across[0] * lateral + forward[0] * longitudinal,
        across[1] * lateral + forward[1] * longitudinal,
        across[2] * lateral + forward[2] * longitudinal,
    ]
}

/// Ataletin altı pane eksenine izdüşümü (`PANE_NAMES` sırası):
/// yuva başına `[accel·horizontal, accel·vertical]`
/// (`glass-rain.js` `state.paneAccel`), bileşen başına `clamp_accel` ile ±25
/// (`glass-water.js` uniform yazımı). Kaynakta olmayan yuva `[0, 0]` yazar
/// (referans `clampAccel(undefined) == 0`); uydurma pane yok.
pub(crate) fn project_pane_accel_all(
    panes: &[car_loader::GlassRainPane],
    accel_world: [f64; 3],
) -> [[f64; 2]; 6] {
    let mut out = [[0.0f64; 2]; 6];
    for slot in 0..crate::glass_consumer::GLASS_PANE_COUNT {
        let name = crate::glass_consumer::pane_name_for_slot(slot);
        let Some(pane) = panes.iter().find(|p| p.name == name) else {
            continue;
        };
        let [x, y] = crate::glass_rain::pane_accel_project(
            accel_world,
            pane.horizontal,
            pane.vertical,
        );
        out[slot] = [
            crate::glass_rain::clamp_accel(x),
            crate::glass_rain::clamp_accel(y),
        ];
    }
    out
}

/// Altı yuvayı (`glass_consumer::PANE_NAMES` sırası) gerçek pane çerçevelerinden
/// `windscreen_particles::PaneInput` dizisine çevirir. Kaynakta olmayan yuva
/// etkisiz yazılır (uydurma rect/pane yok). Ön pane silecek dilimleri bu çağrıda
/// boş tutulur; çağıran (`step_windscreen`) JS dilim sırasındaki
/// (`[0]` sağ, `[1]` sol) önceki/şimdiki `Blade` listesini ön yuvaya yazar
/// (arka/yan yuvalara dilim yok — referans `bladeIds` kuralı).
/// `impacts` yuva başına `[x, y, radius_mm]` üçlüleridir ve taşınarak devredilir.
pub(crate) fn build_windscreen_inputs(
    panes: &[car_loader::GlassRainPane],
    rain: f64,
    exposure: f64,
    rain_dir: [f64; 3],
    front_physical: Option<[f64; 2]>,
    impacts: &mut [Vec<f64>],
    windows: [f64; 2],
) -> Vec<windscreen_particles::PaneInput> {
    let mut inputs = Vec::with_capacity(crate::glass_consumer::GLASS_PANE_COUNT);
    for slot in 0..crate::glass_consumer::GLASS_PANE_COUNT {
        let name = crate::glass_consumer::pane_name_for_slot(slot);
        match panes.iter().find(|p| p.name == name) {
            None => inputs.push(windscreen_particles::PaneInput {
                enabled: false,
                ..Default::default()
            }),
            Some(p) => {
                // Pencere-acik kapisi (gercek kaynak): `glass-water.js`
                // `_stepWindscreenDrops` — `pane.side` varsa ve o pencere
                // `>= .995` aciksa yuva etkisizdir (yan cam islanmaz).
                // `side == None` (on/arka/ceyrek) her zaman etkindir.
                // `windows`: `[driver, passenger]` gercek acikliklari
                // (`Engine::{window_driver, window_passenger}`).
                let open_shut = match p.side.as_deref() {
                    Some("driver") => windows[0] < 0.995,
                    Some("passenger") => windows[1] < 0.995,
                    _ => true,
                };
                inputs.push(windscreen_particles::PaneInput {
                enabled: open_shut,
                dir_x: p.horizontal,
                dir_y: p.vertical,
                normal: p.normal,
                rain,
                exposure,
                rain_dir,
                blades: Vec::new(),
                g_scale: crate::glass_rain::pane_gscale(
                    1.0,
                    front_physical,
                    Some(p.physical_size),
                    None,
                ),
                aspect: Some(crate::glass_rain::pane_aspect(p.physical_size)),
                mask: if p.mask.is_empty() {
                    None
                } else {
                    Some(windscreen_particles::GlassMask {
                        data: p.mask.clone(),
                        size: p.mask_size,
                    })
                },
                impacts: std::mem::take(&mut impacts[slot]),
                dir_y_w: 0.0,
            });
            }
        }
    }
    inputs
}


#[cfg(test)]
mod signal_tests {
    use super::signal_autocancel;
    #[test]
    fn travel_accumulates_while_turning_and_cancels_when_straight() {
        // Referans vehicle.js: |yawRate|*dt birikir; dönüşte kapanmaz, düzelince kapanır.
        let dt = 1.0 / 60.0;
        let (sig, travel) = signal_autocancel(1, 0.0, 0.2, 0.3, dt);
        assert_eq!(sig, 1);
        assert!(travel > 0.0);
        // Seyahat eşiği aşılmadan düz gidilse bile sinyal sürer.
        let (sig, _) = signal_autocancel(1, 0.0, 0.0, 0.0, dt);
        assert_eq!(sig, 1);
        // Eşik aşıldı + direksiyon düz + sapma durdu → kapanır.
        let (sig, travel) = signal_autocancel(1, 0.07, 0.0, 0.0, 0.0);
        assert_eq!((sig, travel), (0, 0.0));
        // Direksiyon hâlâ dönükse kapanmaz.
        let (sig, _) = signal_autocancel(-1, 0.07, 0.2, 0.0, 0.0);
        assert_eq!(sig, -1);
        // Sapma sürüyorsa kapanmaz.
        let (sig, _) = signal_autocancel(1, 0.07, 0.0, 0.1, 0.0);
        assert_eq!(sig, 1);
        // Sinyal kapalıyken seyahat birikir ama kapanma olmaz; negatif dt geri sarmaz.
        let (sig, travel) = signal_autocancel(0, 0.05, 0.0, 0.5, -1.0);
        assert_eq!((sig, travel), (0, 0.05));
    }
}

#[cfg(test)]
mod gear_gate_tests {
    use super::gate_gear_pulse;

    #[test]
    fn locks_match_vehicle_command() {
        // Vites değişirken yeni istek yok ("VİTES DEĞİŞİYOR").
        assert_eq!(gate_gear_pulse(1, 1, true, 0.0, false, true), 0);
        assert_eq!(gate_gear_pulse(-1, 3, true, 0.0, true, true), 0);
        // R/N kilidi: |hız| > 2 m/s ("R / N İÇİN ÖNCE YAVAŞLA").
        assert_eq!(gate_gear_pulse(-1, 1, false, 10.0, true, true), 0);
        assert_eq!(gate_gear_pulse(-1, 1, false, -3.0, true, true), 0);
        assert_eq!(gate_gear_pulse(-1, 1, false, 2.0, false, true), -1);
        assert_eq!(gate_gear_pulse(1, 0, false, 0.5, false, true), 1);
        // Sınırda artış/azalış düşer (hedef [-1, 6]).
        assert_eq!(gate_gear_pulse(1, 6, false, 50.0, false, true), 0);
        assert_eq!(gate_gear_pulse(-1, -1, false, 0.0, false, true), 0);
        // Manuel debriyaj kilidi ("DEBRİYAJ · SHIFT").
        assert_eq!(gate_gear_pulse(1, 1, false, 10.0, false, false), 0);
        assert_eq!(gate_gear_pulse(1, 1, false, 10.0, true, false), 1);
        assert_eq!(gate_gear_pulse(1, 1, false, 1.0, false, false), 1);
        assert_eq!(gate_gear_pulse(1, 2, false, 30.0, false, true), 1);
        // Boş istek ve R'de geri vites isteği.
        assert_eq!(gate_gear_pulse(0, 3, false, 30.0, false, true), 0);
        assert_eq!(gate_gear_pulse(-1, 0, false, 0.0, false, true), -1);
    }
}

#[cfg(test)]
mod windscreen_feed_tests {
    use super::*;

    /// Gerçek R35 ön cam çerçevesi (`tests/fixtures/glass_rain_geometry.json`,
    /// canlı JS `GlassRain` çıktısı; uydurma değil, ölçülen değer).
    fn front_pane() -> car_loader::GlassRainPane {
        car_loader::GlassRainPane {
            name: "front".to_string(),
            side: None,
            source_node: "windscreen_ok_ext_1".to_string(),
            ids: Vec::new(),
            center: [-2.315236422579213e-05, 1.1076237101629411, -0.5155840685125648],
            normal: [-5.800787816948651e-05, 0.8982900010257362, -0.43940308452748567],
            horizontal: [0.9999999999999171, -8.789150112609267e-09, -4.0693468485927485e-07],
            vertical: [-1.9465279828202502e-07, -0.8883577027760429, -0.45915203573373575],
            physical_size: [1.4720706839425732, 0.7189288695007832],
            min: [-0.7360352239431851, 0.363665928737341],
            source_center: [0.0; 3],
            uv: Vec::new(),
            native_uv: Vec::new(),
            mask: Vec::new(),
            mask_size: 0,
            proxy_positions: Vec::new(),
            proxy_normals: Vec::new(),
            proxy_uv: Vec::new(),
            proxy_rect: Vec::new(),
            proxy_pane: Vec::new(),
            proxy_indices: Vec::new(),
        }
    }

    fn env_still() -> windscreen_particles::Env {
        windscreen_particles::Env {
            velocity: [0.0, -0.03, 0.0],
            speed_direction: [0.0, 0.0, 1.0],
            emit_per_second: 200.0,
            ..Default::default()
        }
    }

    #[test]
    fn missing_pane_is_disabled_and_dry_emits_nothing() {
        // Kaynakta olmayan yuva etkisizdir.
        let panes = vec![front_pane()];
        let mut impacts: Vec<Vec<f64>> = vec![Vec::new(); 6];
        let inputs = build_windscreen_inputs(&panes, 0.55, 1.0, [0.0, 1.0, 0.0], None, &mut impacts, [0.0, 0.0]);
        assert_eq!(inputs.len(), 6);
        assert!(inputs[0].enabled);
        for input in inputs.iter().skip(1) {
            assert!(!input.enabled);
        }
        // Kuru besleme: boncuk doğmaz (üretimdeki erken-çıkışla aynı kapı).
        let mut sim = windscreen_particles::WindscreenParticles::new(6, 64, 7);
        let dry: Vec<windscreen_particles::PaneInput> = inputs
            .iter()
            .map(|p| windscreen_particles::PaneInput { rain: 0.0, ..p.clone() })
            .collect();
        for _ in 0..120 {
            sim.step(1.0 / 60.0, &dry, &env_still());
        }
        assert_eq!(sim.count(), 0);
        assert_eq!(sim.stats.emitted, 0);
    }

    #[test]
    fn real_impact_crossing_births_beads() {
        // Cam düzlemini dıştan içe kesen gerçek bir iz: başlangıç normal
        // yönünde dışarıda, bitiş içeride (`impact_crossing` sözleşmesi).
        let pane = front_pane();
        let n = pane.normal;
        let start = [
            pane.center[0] + n[0] * 0.05,
            pane.center[1] + n[1] * 0.05,
            pane.center[2] + n[2] * 0.05,
        ];
        let end = [
            pane.center[0] - n[0] * 0.05,
            pane.center[1] - n[1] * 0.05,
            pane.center[2] - n[2] * 0.05,
        ];
        let hit = crate::glass_rain::impact_crossing(
            pane.center, pane.normal, pane.horizontal, pane.vertical,
            pane.min, pane.physical_size, start, end, 0.0016,
        )
        .expect("merkez kesişimi pane içinde olmalı");
        let mut impacts: Vec<Vec<f64>> = vec![Vec::new(); 6];
        impacts[0] = vec![hit[0], hit[1], hit[2]];
        let inputs = build_windscreen_inputs(
            &[pane], 0.55, 1.0, [0.0, 1.0, 0.0], None, &mut impacts, [0.0, 0.0],
        );
        assert!(inputs[0].enabled);
        assert_eq!(inputs[0].impacts.len(), 3);
        // Aynı yalıtılmış sim çekirdeği (`tests/windscreen_particles.rs`
        // kilidi): gerçek kesişim boncuk doğurur.
        let mut sim = windscreen_particles::WindscreenParticles::new(6, 64, 7);
        sim.step(1.0 / 60.0, &inputs, &env_still());
        assert!(sim.count() > 0, "kesişim boncuğu doğurmalı");
        assert!(sim.stats.impacts > 0);
    }
}

#[cfg(test)]
mod glass_history_tests {
    use super::*;

    fn test_pane(name: &str) -> car_loader::GlassRainPane {
        car_loader::GlassRainPane {
            name: name.to_string(),
            side: None,
            source_node: "test".to_string(),
            ids: Vec::new(),
            center: [0.0, 0.0, 0.0],
            normal: [0.0, 0.0, 1.0],
            horizontal: [1.0, 0.0, 0.0],
            vertical: [0.0, 1.0, 0.0],
            physical_size: [1.0, 1.0],
            min: [-0.5, -0.5],
            source_center: [0.0; 3],
            uv: Vec::new(),
            native_uv: Vec::new(),
            mask: Vec::new(),
            mask_size: 0,
            proxy_positions: Vec::new(),
            proxy_normals: Vec::new(),
            proxy_uv: Vec::new(),
            proxy_rect: Vec::new(),
            proxy_pane: Vec::new(),
            proxy_indices: Vec::new(),
        }
    }

    #[test]
    fn longitudinal_first_frame_is_zero_and_invalid_dt_keeps_state() {
        // Referans `lastSpeed === undefined`: ilk karede iz kurulur, ivme 0.
        let (a0, last) = glass_longitudinal_step(None, 12.0, 1.0 / 30.0);
        assert_eq!(a0, 0.0);
        assert_eq!(last, Some(12.0));
        // Gerçek hız farkı: (14 - 12) / (1/30) = 60 → ±25 kırpılır.
        let (a1, last) = glass_longitudinal_step(last, 14.0, 1.0 / 30.0);
        assert_eq!(a1, 25.0);
        assert_eq!(last, Some(14.0));
        // Fren: (10 - 14) / (1/30) = -120 → -25.
        let (a2, last) = glass_longitudinal_step(last, 10.0, 1.0 / 30.0);
        assert_eq!(a2, -25.0);
        assert_eq!(last, Some(10.0));
        // Geçersiz dt: durum değişmez, ivme 0 (referans erken-dönüş).
        for bad in [0.0, -1.0 / 60.0, f64::NAN, f64::INFINITY] {
            let (a, kept) = glass_longitudinal_step(last, 99.0, bad);
            assert_eq!(a, 0.0);
            assert_eq!(kept, last);
        }
        // Sonlu olmayan hız 0 sayılır.
        let (a, last) = glass_longitudinal_step(Some(5.0), f64::NAN, 1.0 / 30.0);
        assert!((a - (-25.0)).abs() < 1e-9, "NaN hız 0 sayılır: {a}");
        assert_eq!(last, Some(0.0));
    }

    #[test]
    fn accel_world_projects_onto_pane_axes_with_clamp() {
        // `accelWorld = across * lateral + forward * longitudinal`.
        let across = [1.0, 0.0, 0.0];
        let forward = [0.0, 0.0, 1.0];
        let w = glass_accel_world(across, forward, 3.0, -4.0);
        assert_eq!(w, [3.0, 0.0, -4.0]);
        // Eksenel pane: yatay [1,0,0], dikey [0,1,0] → [3, 0]; z düşer.
        let panes = vec![test_pane("front")];
        let proj = project_pane_accel_all(&panes, w);
        assert_eq!(proj[0], [3.0, 0.0]);
        // Kaynakta olmayan yuva sıfır yazar (`clampAccel(undefined) == 0`).
        for slot in 1..6 {
            assert_eq!(proj[slot], [0.0, 0.0]);
        }
        // Aşırı ivme ±25 kırpılır.
        let big = project_pane_accel_all(&panes, [100.0, -100.0, 0.0]);
        assert_eq!(big[0], [25.0, -25.0]);
    }

    #[test]
    fn blade_history_first_bind_has_no_sweep_and_tracks_snapshot() {
        // İlk bağ: `previous = current` → süpürme yok (referans `ready` bayrağı).
        let cur = Some([0.1, 0.2, 0.4, 0.5]);
        let mut prev: [Option<[f64; 4]>; 2] = [None, None];
        let old = prev[0].unwrap_or(cur.unwrap());
        assert_eq!(old, cur.unwrap());
        prev[0] = cur;
        // İkinci kadans: eski = ilk akım (referans `lastBlade` anlık görüntüsü).
        let cur2 = [0.12, 0.22, 0.42, 0.52];
        let old2 = prev[0].unwrap_or(cur2);
        assert_eq!(old2, cur.unwrap());
        // Aynı dilimde süpürme hızı sıfırdır (güvenli: `sweep_at` `None`).
        let still = cur.unwrap();
        assert!(windscreen_particles::sweep_at(still[0], still[1], still, still, 1.0 / 30.0).is_none());
        // Hareketli dilim süpürür (bağlantı gerçekten taşınıyor).
        let swept = windscreen_particles::sweep_at(0.25, 0.35, old2, cur2, 1.0 / 30.0);
        assert!(swept.is_some(), "hareketli dilim süpürmeli");
        // Çözülemeyen dilim sıfırlanır (sonraki bağ yine `old == cur`).
        prev[0] = None;
        let cur3 = [0.2, 0.3, 0.5, 0.6];
        assert_eq!(prev[0].unwrap_or(cur3), cur3);
        // Park pozu (`x < -1`) sim girdisine girmez (referans `cur.x < -1` atlama).
        let parked = [-2.0, -2.0, -2.0, -2.0];
        assert!(parked[0] < -1.0);
    }

    #[test]
    fn window_open_disables_only_that_side_pane() {
        // `glass-water.js` `_stepWindscreenDrops`: `pane.side` varsa ve o
        // pencere `>= .995` aciksa yuva etkisizdir; on/arka/ceyrek
        // (`side == None`) her zaman etkindir. Gercek kaynak: acikliklar
        // `Engine::{window_driver, window_passenger}` (ilk deger 0 = kapali).
        let mut driver = test_pane("driver");
        driver.side = Some("driver".to_string());
        let mut passenger = test_pane("passenger");
        passenger.side = Some("passenger".to_string());
        let panes = vec![test_pane("front"), driver, passenger];
        // Kapali: uc yuva da etkin.
        let mut impacts: Vec<Vec<f64>> = vec![Vec::new(); 6];
        let inputs = build_windscreen_inputs(&panes, 0.5, 1.0, [0.0, 1.0, 0.0], None, &mut impacts, [0.0, 0.0]);
        assert!(inputs[0].enabled);
        assert!(inputs[2].enabled);
        assert!(inputs[3].enabled);
        // Sofor cami tam acik: yalniz sofor yuvasi kapanir (referans `0.995`).
        let mut impacts: Vec<Vec<f64>> = vec![Vec::new(); 6];
        let inputs = build_windscreen_inputs(&panes, 0.5, 1.0, [0.0, 1.0, 0.0], None, &mut impacts, [1.0, 0.0]);
        assert!(inputs[0].enabled, "on cam pencereden etkilenmez");
        assert!(!inputs[2].enabled, "acik sofor cami islanmaz");
        assert!(inputs[3].enabled);
        // Esik alti aciklik kapatmaz (referans `< .995`).
        let mut impacts: Vec<Vec<f64>> = vec![Vec::new(); 6];
        let inputs = build_windscreen_inputs(&panes, 0.5, 1.0, [0.0, 1.0, 0.0], None, &mut impacts, [0.994, 0.994]);
        assert!(inputs[2].enabled);
        assert!(inputs[3].enabled);
    }

    #[test]
    fn front_slot_receives_js_ordered_blades_only() {        // `bladeIds`: front `[0, 1]`; arka/yan yuvalara dilim yok.
        let panes = vec![test_pane("front")];
        let mut impacts: Vec<Vec<f64>> = vec![Vec::new(); 6];
        let mut inputs = build_windscreen_inputs(&panes, 0.5, 1.0, [0.0, 1.0, 0.0], None, &mut impacts, [0.0, 0.0]);
        assert!(inputs[0].enabled);
        assert!(inputs[0].blades.is_empty());
        let currents = [Some([0.1, 0.2, 0.4, 0.5]), Some([0.5, 0.2, 0.8, 0.5])];
        let mut prev: [Option<[f64; 4]>; 2] = [None, None];
        let mut front_blades = Vec::new();
        for js in 0..2 {
            if let Some(cur) = currents[js] {
                let old = prev[js].unwrap_or(cur);
                front_blades.push(windscreen_particles::Blade { old, cur, id: js });
                prev[js] = Some(cur);
            }
        }
        inputs[0].blades = front_blades;
        assert_eq!(inputs[0].blades.len(), 2);
        assert_eq!(inputs[0].blades[0].id, 0);
        assert_eq!(inputs[0].blades[1].id, 1);
        // İlk bağda `old == cur`: sim süpürme üretmez.
        for b in &inputs[0].blades {
            assert_eq!(b.old, b.cur);
        }
        for slot in 1..6 {
            assert!(!inputs[slot].enabled);
        }
    }

    #[test]
    fn remote_car_matrix_grounds_r35_with_local_graphics_offset() {
        let player = Vec3::new(100.0, 12.55, -250.0);
        let yaw = 0.75_f32;
        let local_gfx = Mat4::from_translation(Vec3::new(0.0, -0.55, 0.04));
        // Same position/heading as local car -> visual origin Y must sit at 12.00 (not CoG 12.55).
        let same = remote_car_matrix(player, player, yaw, 0.0, 0.0, local_gfx);
        let expected_local = Mat4::from_translation(Vec3::new(0.0, player.y, 0.0))
            * Mat4::from_rotation_y(yaw)
            * local_gfx;
        assert!((same.w_axis.y - 12.0).abs() < 1e-4, "expected ground-flush y=12.0, got {}", same.w_axis.y);
        for c in 0..4 {
            assert!((same.col(c) - expected_local.col(c)).length() < 1e-4);
        }
        // Remote car 6 m ahead on native X -> floating-origin X = player.x - remote.x = -6.0.
        let remote = Vec3::new(106.0, 12.55, -250.0);
        let m = remote_car_matrix(player, remote, 0.0, 0.0, 0.0, local_gfx);
        assert!((m.w_axis.x - (-6.0)).abs() < 1e-4);
        assert!((m.w_axis.y - 12.0).abs() < 1e-4);
        // body_pitch = asin(f[17]) = forward.y (sayısal olarak doğrulandı): pozitif = burun yukarı.
        let climb = remote_car_matrix(player, player, 0.0, 0.2, 0.0, Mat4::IDENTITY);
        let fwd = climb.transform_vector3(Vec3::new(0.0, 0.0, -1.0));
        assert!((fwd.y - 0.2_f32.sin()).abs() < 1e-4, "nose should rise on a ramp, got fwd.y={}", fwd.y);
        // body_roll = atan2(right.y, up.y): pozitif = sağ taraf yukarı.
        let rolled = remote_car_matrix(player, player, 0.0, 0.0, 0.2, Mat4::IDENTITY);
        let right = rolled.transform_vector3(Vec3::X);
        assert!((right.y - 0.2_f32.sin()).abs() < 1e-4, "roll mismatch: right.y={}", right.y);
    }

    #[test]
    fn remote_car_matrix_matches_physics_on_ramp_and_bank() {
        // Uphill ramp: body_pitch > 0 (nose up) with yaw must lift the nose
        // independent of order tricks; banked turn: body_roll leans with yaw.
        // Reference built with the same ZXY-equivalent yaw-last convention
        // (Ry * Rx * Rz) via quaternions so a YXZ/ZXY swap fails on yaw != 0.
        for (yaw, pitch, roll) in [(0.6_f32, 0.12, 0.0), (0.6, 0.0, 0.15), (0.6, 0.08, 0.12)] {
            let m = remote_car_matrix(Vec3::ZERO, Vec3::ZERO, yaw, pitch, roll, Mat4::IDENTITY);
            let q = Quat::from_rotation_y(yaw)
                * Quat::from_rotation_x(pitch)
                * Quat::from_rotation_z(roll);
            let fwd = m.transform_vector3(Vec3::new(0.0, 0.0, -1.0));
            let up = m.transform_vector3(Vec3::Y);
            let exp_fwd = q * Vec3::new(0.0, 0.0, -1.0);
            let exp_up = q * Vec3::Y;
            assert!((fwd - exp_fwd).length() < 1e-5, "yaw {yaw} pitch {pitch} roll {roll}: fwd {fwd:?} != {exp_fwd:?}");
            assert!((up - exp_up).length() < 1e-5, "yaw {yaw} pitch {pitch} roll {roll}: up {up:?} != {exp_up:?}");
            assert!(fwd.is_finite() && up.is_finite());
            assert!((fwd.length() - 1.0).abs() < 1e-5 && (up.length() - 1.0).abs() < 1e-5);
        }
        // Rampa çıkışı (pitch > 0) burnu yukarı kaldırır.
        let climb = remote_car_matrix(Vec3::ZERO, Vec3::ZERO, 0.0, 0.2, 0.0, Mat4::IDENTITY);
        assert!(climb.transform_vector3(Vec3::new(0.0, 0.0, -1.0)).y > 1e-4);
    }

    #[test]
    fn remote_r35s_separate_on_same_deck_and_ignore_overpass() {
        // Aynı katmanda burun buruna iki R35 ayrışmalı (itme sonlu, NaN yok).
        let player = Vec3::new(0.0, 10.0, 0.0);
        let remote = Vec3::new(2.0, 10.0, 0.0);
        let push = resolve_player_remote_push(player, 0.0, remote, 0.0)
            .expect("overlapping R35s must collide");
        assert!(push.is_finite());
        assert!(push.length() > 0.05 && push.length() <= R35_COLLIDE_MAX_PUSH + 1e-4);
        // İtme oyuncuyu uzaktan uzağa taşır (doğu-batı ekseninde -x).
        assert!(push.x < -1e-4, "push should separate west, got {push:?}");
        let moved = player + push;
        // Bir karelik itmeden sonra en azından nüfuz azalmış olmalı (tünelleme yok).
        let push2 = resolve_player_remote_push(moved, 0.0, remote, 0.0);
        if let Some(p2) = push2 {
            assert!(p2.length() < push.length() + 1e-4, "second push {p2:?} should not grow (first {push:?})");
        }
        // Tam üst üste (sıfır mesafe): yedek normalle sonlu itme, NaN yok.
        let coincident = resolve_player_remote_push(player, 0.0, player, 0.0)
            .expect("coincident R35s must still push");
        assert!(coincident.is_finite() && coincident.length() > 0.5);
        // Üst geçit (dy > 2.5): çarpışma yok.
        let over = Vec3::new(2.0, 12.6, 0.0);
        assert!(resolve_player_remote_push(player, 0.0, over, 0.0).is_none(), "overpass dy>2.5 must not collide");
        // Uzakta: çarpışma yok.
        let far = Vec3::new(20.0, 10.0, 0.0);
        assert!(resolve_player_remote_push(player, 0.0, far, 0.0).is_none());
        // Çoklu uzak: en derin itme döner, NaN yok, üst geçit atlanır.
        let remotes = vec![
            2.0, 10.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
            2.0, 12.6, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
        ];
        let total = resolve_remote_car_collisions(player, 0.0, &remotes);
        assert!(total.is_finite() && total.length() > 0.05, "multi-remote must push, got {total:?}");
        assert!((total - push).length() < 1e-4, "overpass entry must be ignored, got {total:?} vs {push:?}");
    }
}

/// Uzak oyuncunun R35 dünya matrisi: yüzen merkezli `(player.x - remote.x, remote.y, player.z - remote.z)`
/// üzerine yön açısı, gövde yunuslama/yatma ve fizik ağırlık merkezinden R35 görsel
/// tabanına olan ofset uygulanır.
///
/// İşaret kuralı `physics.rs` ile birebir (`body_pitch = asin(forward.y)`
/// pozitif = burun yukarı, `body_roll = atan2(right.y, up.y)`): rampa ve
/// viraj eğimi yerel araçla aynı yöne yatar.
fn remote_car_matrix(
    player_native: Vec3,
    remote_native: Vec3,
    remote_yaw: f32,
    remote_pitch: f32,
    remote_roll: f32,
    local_gfx_offset: Mat4,
) -> Mat4 {
    let world = Vec3::new(
        player_native.x - remote_native.x,
        remote_native.y,
        player_native.z - remote_native.z,
    );
    Mat4::from_translation(world)
        * Mat4::from_rotation_y(remote_yaw)
        * Mat4::from_rotation_x(remote_pitch)
        * Mat4::from_rotation_z(remote_roll)
        * local_gfx_offset
}

/// R35 (4.65m x 1.90m) 2-daire carrousel çarpışması: her araç ön/arka iki daire
/// (yarıçap, boy/4 ve genişlik/2'den), aynı katmandaki (|dy|<=2.2) uzaklarla.
/// NaN/girdap yok (sonlu kontrol, sıfır mesafede yedek normal), tünelleme yok
/// (kare başına max itme, her render karesinde ayrıştırma).
const R35_COLLIDE_LEN: f32 = 4.65;
const R35_COLLIDE_WID: f32 = 1.90;
const R35_CIRCLE_OFF: f32 = R35_COLLIDE_LEN / 4.0;
const R35_CIRCLE_R: f32 = 1.501;
const R35_COLLIDE_DY_SKIP: f32 = 2.2;
const R35_COLLIDE_MAX_PUSH: f32 = 1.5;

/// R35 ön/arka daire merkezleri (xz, native): ileri = (sin yaw, cos yaw).
fn r35_circles_2d(x: f32, z: f32, yaw: f32) -> [(f32, f32); 2] {
    let (sy, cy) = yaw.sin_cos();
    let (fx, fz) = (sy, cy);
    [
        (x + fx * R35_CIRCLE_OFF, z + fz * R35_CIRCLE_OFF),
        (x - fx * R35_CIRCLE_OFF, z - fz * R35_CIRCLE_OFF),
    ]
}

/// Tek uzak R35'e karşı oyuncu itmesi: `Some(düzeltme)` çakışınca (xz),
/// `None` çakışma yoksa / üst geçit (|dy|>2.2) / sonlu değilse.
/// En derin daire çiftinin tam nüfuzunu döndürür (uzak sabit, oyuncu kaçar).
fn resolve_player_remote_push(
    player: Vec3,
    player_yaw: f32,
    remote: Vec3,
    remote_yaw: f32,
) -> Option<Vec3> {
    if !player.is_finite() || !remote.is_finite() || !player_yaw.is_finite() || !remote_yaw.is_finite() {
        return None;
    }
    if (player.y - remote.y).abs() > R35_COLLIDE_DY_SKIP {
        return None;
    }
    let pc = r35_circles_2d(player.x, player.z, player_yaw);
    let rc = r35_circles_2d(remote.x, remote.z, remote_yaw);
    let mut best: Option<(f32, f32, f32)> = None; // (penetrasyon, nx, nz)
    for (px, pz) in pc {
        for (rx, rz) in rc {
            if !px.is_finite() || !pz.is_finite() || !rx.is_finite() || !rz.is_finite() {
                continue;
            }
            let (dx, dz) = (px - rx, pz - rz);
            let dist_sq = dx * dx + dz * dz;
            if !dist_sq.is_finite() {
                continue;
            }
            let dist = dist_sq.sqrt();
            let diameter = R35_CIRCLE_R * 2.0;
            if dist >= diameter {
                continue;
            }
            let (nx, nz) = if dist > 1e-4 {
                (dx / dist, dz / dist)
            } else {
                // Çakışık merkezler: uzak ileri eksenine dik yedek normal (NaN yok).
                let (sy, cy) = remote_yaw.sin_cos();
                (cy, -sy)
            };
            if !nx.is_finite() || !nz.is_finite() {
                continue;
            }
            let pen = diameter - dist;
            if !pen.is_finite() || pen <= 0.0 {
                continue;
            }
            if best.map_or(true, |(b, _, _)| pen > b) {
                best = Some((pen, nx, nz));
            }
        }
    }
    best.map(|(pen, nx, nz)| {
        let push = pen.min(R35_COLLIDE_MAX_PUSH);
        Vec3::new(nx * push, 0.0, nz * push)
    })
}

/// Tüm uzaklara karşı oyuncu pozu: en derin itme bir kez uygulanır
/// (birikimli fırlatma yok), üst geçitler atlanır. Dönüş: düzeltme vektörü.
fn resolve_remote_car_collisions(
    player: Vec3,
    player_yaw: f32,
    remote_players: &[f32],
) -> Vec3 {
    if !player.is_finite() || !player_yaw.is_finite() || remote_players.is_empty() {
        return Vec3::ZERO;
    }
    let stride = if remote_players.len() % 14 == 0 {
        14
    } else if remote_players.len() % 13 == 0 {
        13
    } else {
        return Vec3::ZERO;
    };
    let mut best: Option<(f32, Vec3)> = None;
    for chunk in remote_players.chunks_exact(stride) {
        let (x, y, z, yaw) = (chunk[0], chunk[1], chunk[2], chunk[3]);
        if ![x, y, z, yaw].iter().all(|v| v.is_finite()) {
            continue;
        }
        let remote = Vec3::new(x, y, z);
        if let Some(push) = resolve_player_remote_push(player, player_yaw, remote, yaw) {
            let pen = push.length();
            if best.map_or(true, |(b, _)| pen > b) {
                best = Some((pen, push));
            }
        }
    }
    best.map(|(_, p)| p).unwrap_or(Vec3::ZERO)
}
