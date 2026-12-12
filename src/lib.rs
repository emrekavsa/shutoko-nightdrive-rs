#![recursion_limit = "512"]
mod cabin_grid;
mod dds;
mod driver;
mod map;
mod map_layers;
mod neck;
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
mod cloud_lighting;
mod frame_clock;
mod browser_loop;
mod instruments;
use glam::{Mat4, Quat, Vec3};

const R35_EYE: Vec3 = Vec3::new(-0.369656, 1.1144, 0.23748);
use map::{Frustum, GpuLight, LightIndex, MapManifest};
use neck::NeckFx;
use physics::PhysicsWorld;
use renderer::{DayLighting, Renderer, TileDrawGroup};
use serde::Deserialize;
use traffic::{TrafficInstance, TrafficProfile, TrafficWorld};
use wasm_bindgen::prelude::*;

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
    /// WHEEL_LF/RF/LR/RR düğümü: (ata dünya matrisi, dinlenme dünya matrisi)
    wheel_nodes: [Option<(Mat4, Mat4)>; 4],
    wheel_rest_rotation: [Option<f32>; 4],
    /// car-model.js brakeDiscs[i].glow
    disc_glow: [f32; 4],
    /// vehicle.js backfire (kalan süre), cooldown, charge, armed; exhaust-flames.js süresi
    flame_remaining: f32,
    tire_smoke: tire_smoke::TireSmoke,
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
    rig_hold: rest_hold::RestHold,
    camera_hold: rest_hold::RestHold,
    last_cam: [f32; 6],
    roof_covered: f32,
    look_visibility: f32,
    roof_native: [f32; 3],
    headlight_mode: u8, // 0 = off, 1 = low, 2 = high
    signal: i8,
    hazards: bool,
    day: DayLighting,
    time_of_day: u16,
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
            wheel_nodes: [None; 4],
            wheel_rest_rotation: [None; 4],
            disc_glow: [0.0; 4],
            flame_remaining: 0.0,
            tire_smoke: tire_smoke::TireSmoke::new(),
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
            controls: controls::Controls::default(),
            camera_mode: 0,
            orbit_angle: 0.0,
            orbit_distance: 5.5,
            chase_offset: None,
            fov_deg: 85.0,
            cam_offset: Vec3::ZERO,
            cam_pitch_deg: 0.0,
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
            rig_hold: rest_hold::RestHold::new(0.0005, 0.0004),
            camera_hold: rest_hold::RestHold::new(0.0003, 0.0003),
            last_cam: [0.0; 6],
            roof_covered: 0.0,
            look_visibility: 1.0,
            roof_native: [0.0; 3],
            headlight_mode: 0,
            signal: 0,
            hazards: false,
            day: DayLighting::default(),
            time_of_day: 19 * 60 + 10,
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
        self.tick(dt, self.controls.mask(), pending + pad_shift)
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
        self.tick_gamepad(dt, (if handbrake { 16 } else { 0 }) | kb, pending + shift,
            steer, pedal, brake, steering_speed, steering_filter, speed_sensitivity)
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
        let changed = self.instruments.update(instruments::Sample {
            gear: t.gear,
            kmh: (t.speed_mps * 3.6) as f64,
            rpm: t.rpm as f64,
            trip: self.trip_km as f64,
            boost: t.turbo as f64,
            gas: t.gas_pedal as f64,
            crashes: self.traffic.crashes,
        }, dt);
        changed | ((self.instruments.map_due(now) as u32) << 12)
    }

    pub fn instrument_text(&self, index: usize) -> String {
        self.instruments.text(index)
    }

    pub fn read_frame(&self, out: &js_sys::Float64Array) {
        let t = &self.physics.telemetry;
        let mut data = [0.0; 48];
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
        for (dst, wheel) in data[24..].chunks_exact_mut(6).zip(t.wheels.iter()) {
            dst.copy_from_slice(&wheel.map(f64::from));
        }
        out.copy_from(&data);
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
        self.physics.sync_traffic(&self.traffic);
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
    }

    pub fn set_hazards(&mut self, on: bool) {
        self.hazards = on;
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
    pub fn audio_frame(&mut self) -> Vec<f32> {
        let frame: Vec<f32> = unsafe { std::slice::from_raw_parts(shutoko_physics_bridge::driving::drive_audio_frame_ptr(), 22).to_vec() };
        let mut out = vec![0.0f32; 22];
        out[0..4].copy_from_slice(&frame[0..4]);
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

    pub fn reseed_traffic(&mut self) {
        self.traffic.request_reseed();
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
        let manifest: MapManifest =
            serde_json::from_str(json).map_err(|e| JsValue::from_str(&e.to_string()))?;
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

    pub fn set_cabin_debug(&mut self, v: f32) { self.renderer.set_cabin_debug(v); } // EXP

    pub fn clear_car(&mut self) {
        self.renderer.set_cabin_lighting(None);
        self.cabin_data = None;
        self.cabin_grid.clear_cabin();
        self.renderer.clear_car();
    }

    pub fn add_car_mesh(&mut self, material_id: u32, part_group: u8, vertex_bytes: &[u8], index_bytes: &[u8]) {
        self.renderer.add_car_mesh(material_id, part_group, vertex_bytes, index_bytes);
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

    pub fn tick(&mut self, dt: f32, input_mask: u32, gear_pulse: i32) -> Result<(), JsValue> {
        self.physics.sync_traffic(&self.traffic);
        self.physics.step(dt, input_mask, gear_pulse);
        self.render_frame(dt)
    }

    fn render_frame(&mut self, dt: f32) -> Result<(), JsValue> {
        let perf = web_sys::window().and_then(|w| w.performance());
        let t0 = perf.as_ref().map(|p| p.now()).unwrap_or(0.0);

        self.elapsed += dt;
        self.physics.apply_traffic_impacts(&mut self.traffic);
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
        // scene.js: rigHold.apply(rig, |speed| < 0.15) — duran araçta gövde pozunun mikro titreşimini tutar.
        let at_rest = tel.speed_mps.abs() < 0.15;
        let car_mat = {
            let (scale, mut rot, mut pos) = car_mat.to_scale_rotation_translation();
            if self.rig_hold.apply(&mut pos, &mut rot, at_rest) {
                Mat4::from_scale_rotation_translation(scale, rot, pos)
            } else {
                car_mat
            }
        };
        self.car_matrix = car_mat;
        self.last_native_pos = tel.native_pos;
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
        // birikmiş dönüş; duruşta (|hız|<0,05 ve gaz yok) son dönüş tutulur.
        let at_rest = tel.speed_mps.abs() < 0.05 && !(tel.throttle > 0.05);
        let wheel_matrices = std::array::from_fn(|i| {
            let Some((parent, world)) = self.wheel_nodes[i] else { return car_mat };
            let mut rotation = tel.wheel_rotation[i];
            if at_rest {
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
            let base_pitch = (-4.773f32 - 1.9 + self.cam_pitch_deg).to_radians();
            let (eye_local, q_neck) = self.neck.step(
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
            );
            let cp = car_mat.transform_point3(eye_local);
            let q_neck = q_neck * Quat::from_rotation_y(-self.cam_yaw_deg.to_radians());
            let local_fwd = q_neck * Vec3::NEG_Z;
            let local_up = q_neck * Vec3::Y;
            let fwd = car_mat.transform_vector3(local_fwd).normalize();
            let u = car_mat.transform_vector3(local_up).normalize();
            (cp, fwd, u)
        };

        let (forward, up) = if self.camera_mode == 0 && (self.look_yaw != 0.0 || self.look_pitch != 0.0) {
            let q_yaw = Quat::from_axis_angle(up, self.look_yaw);
            let right = forward.cross(up).normalize();
            let q = q_yaw * Quat::from_axis_angle(right, self.look_pitch);
            ((q * forward).normalize(), (q * up).normalize())
        } else {
            (forward, up)
        };
        // scene.js: cameraHold.apply(camera, rest && cockpit) — kamera rig'in çocuğu olduğundan tutma rig yerelinde yapılır.
        let (cam_pos, forward, up) = if self.camera_mode == 0 {
            let inv = car_mat.inverse();
            let mut local_pos = inv.transform_point3(cam_pos);
            let lf = inv.transform_vector3(forward).normalize();
            let lu = inv.transform_vector3(up).normalize();
            let lr = lf.cross(lu).normalize();
            let mut local_rot = Quat::from_mat3(&glam::Mat3::from_cols(lr, lr.cross(lf), -lf)).normalize();
            if self.camera_hold.apply(&mut local_pos, &mut local_rot, at_rest) {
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
        self.traffic.step(dt, native_pos, heading, tel.speed_mps, &traffic_frustum);
        // world-environment.js: patinajda arka tekerleklerden lastik dumanı (kuru zeminde de)
        {
            let skid = if self.smoke_debug > 0.0 { self.smoke_debug } else { (tel.brake_lock * 0.7 + (tel.lateral_acceleration.abs() - 7.0) / 10.0).clamp(0.0, 1.0) };
            let smoke_dt = dt.clamp(0.0, 0.1);
            if skid > 0.45 {
                let (fx, fz) = (heading.sin(), heading.cos());
                self.tire_smoke.update(smoke_dt, skid, native_pos.x - fx * 1.9, native_pos.y + 0.25, native_pos.z - fz * 1.9);
            } else {
                self.tire_smoke.update(smoke_dt, 0.0, 0.0, -1000.0, 0.0);
            }
            self.renderer.set_tire_smoke(&self.tire_smoke.positions, self.tire_smoke.alive);
        }
        self.traffic.build_instances(
            native_pos,
            &PhysicsWorld::ground_height,
            &mut self.traffic_instances,
            &mut self.traffic_ranges,
        );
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
        let (hl_center, hl_half, hl_dir) = match self.headlight_anchors {
            Some([l, r]) => {
                let c = (l + r) * 0.5;
                (Vec3::new(c.x, c.y, c.z - 0.06), (r.x - l.x) * 0.5, Vec3::new(0.0, -1.0, -69.94))
            }
            None => (Vec3::new(0.0, 0.65, -2.0), 0.6, Vec3::new(0.0, -0.55, -68.0)),
        };
        self.day.hemi_ground[3] = hl_half;
        let headlight_pos = car_mat.transform_point3(hl_center);
        let headlight_dir = car_mat.transform_vector3(hl_dir).normalize();
        let headlight_power = match self.headlight_mode {
            0 => 0.0,
            1 => 900.0,
            _ => 1700.0,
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

