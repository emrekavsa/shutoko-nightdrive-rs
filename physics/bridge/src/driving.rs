// SPDX-License-Identifier: GPL-3.0-or-later
//! Browser host. All forces, tyre contacts and drivetrain updates belong to rustyAC.
use crate::input::{
    gamepad_force::{GamepadForce, RaceTuning},
    keyboard::{KeyboardCarControl, Keys, NoMouse},
    pad_steer::{PadRates, PadSteer},
    CarProbe, Extra,
};
use rustyac_physics::{
    car::body::{category, RigidBody},
    car::{CarControls, CarControlsInput, ChassisEnvironment, ScriptedDevice, VanillaCar},
    data::ini::IniReader,
    ode::{collision::TriMeshData, geom::{GeomId, GEOM_ENABLED}, StaticWorld},
    track::spline::{AiSpline, InterpolatingSpline},
    tyre::{RayCastResult, RayTrackCollisionProvider, SurfaceDef},
    vecmath::{xm_matrix_inverse, xm_matrix_multiply, Mat44f, Vec3f},
};
use std::{cell::RefCell, collections::HashMap, path::Path, sync::{Arc, Mutex}};

#[derive(Clone, Copy, Default)]
struct RoadWater {
    wet: f32,
    depth: f32,
    speed: f32,
}
impl RoadWater {
    fn sample(self, pos: &[f32; 3], up: f32) -> (f32, f32) {
        if self.wet < 0.002 || up.abs() < 0.78 {
            return (0.0, 1.0);
        }
        let [x, _, z] = *pos;
        let smooth = |a: f32, b: f32, v: f32| {
            let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        // Same basin coordinates and slope drainage as the road shader.
        let basin = 0.52 * (x * 0.29 + z * 0.12).sin()
            + 0.31 * (z * 0.37 - x * 0.16).sin()
            + 0.17 * (x * 0.62 - z * 0.41).sin();
        let pool = smooth(0.36, 0.81, basin) * smooth(0.986, 0.999, up.abs()) * self.depth;
        let depth = self.wet * 0.00032 + 0.008 * pool;
        let hydro = smooth(16.0, 40.0, self.speed.abs()) * smooth(0.001, 0.005, depth);
        let grip = 1.0 - 0.12 * self.wet - 0.09 * pool - 0.43 * hydro;
        (depth, grip)
    }
}

#[cfg(test)]
#[test]
fn rain_reduces_tyre_grip_more_in_deep_water_at_speed() {
    let position = [4.0, 0.0, 4.0];
    let dry = RoadWater::default();
    let slow = RoadWater { wet: 1.0, depth: 1.0, speed: 5.0 };
    let fast = RoadWater { speed: 42.0, ..slow };
    let (depth, firm_grip) = slow.sample(&position, 1.0);
    assert_eq!(dry.sample(&position, 1.0), (0.0, 1.0));
    assert!(depth > 0.005 && fast.sample(&position, 1.0).1 < firm_grip - 0.3);
    assert!(fast.sample(&position, 0.98).0 < 0.0004);
    assert_eq!(fast.sample(&position, 0.0), (0.0, 1.0));
}

struct Road(Arc<StaticWorld>, Arc<Mutex<RoadWater>>);
impl RayTrackCollisionProvider for Road {
    fn has_ray_caster(&self) -> bool {
        true
    }
    fn ray_cast(&self, org: &Vec3f, dir: &Vec3f, length: f32) -> Option<RayCastResult> {
        self.0
            .ray_cast(&[org.x, org.y, org.z], &[dir.x, dir.y, dir.z], length)
            .map(|h| RayCastResult {
                pos: Vec3f::new(h.pos[0], h.pos[1], h.pos[2]),
                normal: Vec3f::new(h.normal[0], h.normal[1], h.normal[2]),
                surface_def: SurfaceDef {
                    collision_category: 1,
                    grip_mod: self.1.lock().unwrap().sample(&h.pos, h.normal[1]).1,
                    ..SurfaceDef::default()
                },
            })
    }
}
const DRIVE_FRAME_WORDS: usize = 170;
const AUDIO_WHEELS: usize = 4;
const AUDIO_CONTACT_WORDS: usize = 6;
const AUDIO_FRAME_WORDS: usize = AUDIO_WHEELS + 3 * AUDIO_CONTACT_WORDS;
// Player-vs-traffic contacts latched between render frames: [count, player mass kg,
// then per record closing km/h, contact xyz, normal xyz, depth m].
const TRAFFIC_IMPACT_MAX: usize = 8;
const TRAFFIC_IMPACT_WORDS: usize = 8;
const TRAFFIC_IMPACT_FRAME_WORDS: usize = 2 + TRAFFIC_IMPACT_MAX * TRAFFIC_IMPACT_WORDS;

struct TrackMesh {
    data: Arc<TriMeshData>,
    category: u32,
}

struct Driving {
    car: Option<VanillaCar<ScriptedDevice>>,
    keyboard: KeyboardCarControl,
    /// Kolun kendi direksiyon modeli: klavyeyle hiçbir alanı ve durumu paylaşmaz.
    pad_steer: PadSteer,
    pad_was_steering: bool,
    gamepad_force: GamepadForce,
    race_tuning: RaceTuning,
    points: Vec<[f32; 3]>,
    time: f64,
    frame: [f32; DRIVE_FRAME_WORDS],
    wet_road: Arc<Mutex<RoadWater>>,
    wet_frame: [f32; 20],
    audio_frame: [f32; AUDIO_FRAME_WORDS],
    traffic_impacts: [f32; TRAFFIC_IMPACT_FRAME_WORDS],
    wheel_graphics_offsets: [f32; 4],
    compound: i32,
    controls_file: Vec<u8>,
    session_conditions: [f32; 4],
    session_pressures: [f32; 4],
    shift_recovery: f32,
    grip_settle: f32,
    impact_steps: u8,
    ai_line_bytes: Vec<u8>,
    ai_spline: Option<Arc<InterpolatingSpline>>,
    ai_anchor: [f32; 3],
    track_world: Option<Arc<StaticWorld>>,
    track_build: StaticWorld,
    track_tiles: HashMap<u32, Vec<TrackMesh>>,
    upload: Vec<f32>,
    traffic: [Option<(RigidBody, GeomId)>; 64],
    traffic_box: [TrafficBox; 64],
    traffic_upload: Vec<f32>,
    spawn_ground: f32,
    spawn_position: Vec3f,
}
impl Default for Driving {
    fn default() -> Self {
        Self {
            car: None,
            keyboard: keyboard(),
            pad_steer: PadSteer::default(),
            pad_was_steering: false,
            gamepad_force: GamepadForce::default(),
            race_tuning: RaceTuning::default(),
            points: vec![],
            time: 60000.,
            frame: [0.; DRIVE_FRAME_WORDS],
            wet_road: Arc::new(Mutex::new(RoadWater::default())),
            wet_frame: [0.; 20],
            audio_frame: [0.; AUDIO_FRAME_WORDS],
            traffic_impacts: [0.; TRAFFIC_IMPACT_FRAME_WORDS],
            wheel_graphics_offsets: [0.; 4],
            compound: 0,
            controls_file: vec![],
            session_conditions: [26.0, 30.0, 1.0, 1.0],
            session_pressures: [30.0; 4],
            shift_recovery: 0.0,
            grip_settle: 0.0,
            impact_steps: 0,
            ai_line_bytes: vec![],
            ai_spline: None,
            ai_anchor: [0.0; 3],
            track_world: None,
            track_build: StaticWorld::new(),
            track_tiles: HashMap::new(),
            upload: vec![],
            traffic: [None; 64],
            traffic_box: [TrafficBox::default(); 64],
            traffic_upload: vec![],
            spawn_ground: 0.0,
            spawn_position: Vec3f::default(),
        }
    }
}
thread_local! {static DRIVE:RefCell<Driving>=RefCell::new(Driving::default());}
fn keyboard() -> KeyboardCarControl {
    let mut k = KeyboardCarControl::defaults();
    k.keys = Keys {
        gas: 1,
        brake: 2,
        left: 3,
        right: 4,
        handbrake: 5,
        clutch: 6,
        ..Keys::NONE
    };
    k
}
#[no_mangle]
pub fn drive_road_begin() {
    DRIVE.with(|s| {
        let mut s = s.borrow_mut();
        s.points.clear();
        s.track_world = None;
        s.spawn_position = Vec3f::default();
    });
}
#[no_mangle]
pub fn drive_road_point(x: f32, y: f32, z: f32) {
    DRIVE.with(|s| s.borrow_mut().points.push([x, y, z]));
}
fn world(points: &[[f32; 3]]) -> Arc<StaticWorld> {
    let mut w = StaticWorld::new();
    // Small meshes give the native broad phase useful bounds and fit u16 indices.
    for chunk in points.windows(2) {
        let (a, b) = (chunk[0], chunk[1]);
        let edge = 8.05;
        let v = vec![
            [a[0] - edge, a[1], a[2]],
            [a[0] + edge, a[1], a[2]],
            [b[0] - edge, b[1], b[2]],
            [b[0] + edge, b[1], b[2]],
        ];
        w.create_tri_mesh(v, vec![0, 2, 1, 1, 2, 3], 1, u32::MAX, 0);
        // The two faces of each physical guardrail, matching the rendered road edge.
        for side in [-1., 1.] {
            let v = vec![
                [a[0] + side * edge, a[1] - 0.2, a[2]],
                [b[0] + side * edge, b[1] - 0.2, b[2]],
                [a[0] + side * edge, a[1] + 1.05, a[2]],
                [b[0] + side * edge, b[1] + 1.05, b[2]],
            ];
            w.create_tri_mesh(v, vec![0, 1, 2, 1, 3, 2, 2, 1, 0, 2, 3, 1], 2, u32::MAX, 0);
        }
    }
    w.clean();
    Arc::new(w)
}
#[no_mangle]
pub fn drive_road_end() {
    DRIVE.with(|s| {
        let mut s = s.borrow_mut();
        let world = world(&s.points);
        let water = s.wet_road.clone();
        if let Some(c) = s.car.as_mut() {
            c.car.core.statics = Some(world.clone());
            c.car.ground = Box::new(Road(world, water));
        }
    });
}
#[no_mangle]
pub fn drive_init(heading: f32) -> i32 {
    // Mount the selected AC car ini/lut pack through the shared probe initializer.
    if crate::bridge_init() != 0 {
        return 1;
    }
    crate::STATE.with(|s| s.borrow_mut().car = None);
    let result = DRIVE.with(|s| -> Result<(), String> {
        let mut s = s.borrow_mut();
        let world = s.track_world.clone().unwrap_or_else(|| world(&s.points));
        let spawn = s.spawn_position;
        let ground_y = if s.track_world.is_some() {
            // OPCODE returns the first contact within each source mesh. A long
            // spawn ray can therefore select the lower deck of an interchange.
            // Search short segments from the authored spawn downwards; tyre
            // raycasts and the native solver remain unchanged.
            (0..21)
                .find_map(|step| {
                    world.ray_cast(
                        &[spawn.x, spawn.y + 1.5 - step as f32, spawn.z],
                        &[0.0, -1.0, 0.0],
                        1.001,
                    )
                })
                .ok_or("No source road under the Shutoko spawn")?
                .pos[1]
        } else {
            0.0
        };
        let mut environment = ChassisEnvironment::default();
        // Free drive: preserve collision impulses, but disable permanent
        // engine/suspension damage at the user's request. Probe defaults stay intact.
        environment.mechanical_damage_rate = 0.0;
        environment.ambient_temperature = s.session_conditions[0];
        environment.road_temperature = s.session_conditions[1];
        environment.dynamic_grip_level = s.session_conditions[2];
        environment.allow_tyre_blankets = s.session_conditions[3] != 0.0;
        let mut c = VanillaCar::new(
            Path::new("/car/data"),
            environment,
            Box::new(Road(world.clone(), s.wet_road.clone())),
            1,
            60000.,
            ScriptedDevice::default(),
        )?;
        c.car.core.statics = Some(world);
        if !c.car.load_collider_mesh(Path::new("/"))? {
            return Err("AC car body collider is missing".into());
        }
        let suspension_ini = IniReader::load(Path::new("/car/data/suspensions.ini"))?;
        for (i, key) in ["WHEEL_LF", "WHEEL_RF", "WHEEL_LR", "WHEEL_RR"]
            .iter()
            .enumerate()
        {
            s.wheel_graphics_offsets[i] = suspension_ini.get_float("GRAPHICS_OFFSETS", key)?;
        }
        c.car.autoclutch.use_auto_on_start = true;
        c.car.autoclutch.use_auto_on_change = true;
        c.car.auto_shifter.is_active = true;
        c.car
            .force_rotation(&Vec3f::new(-heading.sin(), 0., -heading.cos()));
        c.car
            .force_position(&Vec3f::new(spawn.x, ground_y, spawn.z));
        c.car.session_start()?;
        for (wheel,name) in ["PRESSURE_LF","PRESSURE_RF","PRESSURE_LR","PRESSURE_RR"].iter().enumerate() {
            if let Some(index)=c.car.setup_manager.get_setup_item(name) {
                c.car.setup_manager.items[index].new_value=s.session_pressures[wheel];
            }
        }
        c.car.fuel = 30.;
        c.device.controls.brake = 1.;
        c.device.controls.hand_brake = 1.;
        // Let all four source suspensions settle before presenting the spawn.
        for i in 1..=667 {
            c.step(0.003, 60000. + i as f64 * 3.);
        }
        // Free-drive spawn is already in first. Selecting it after settling uses
        // the native gearbox and leaves the automatic clutch open at idle;
        // throttle can take up the clutch without revving in neutral first.
        let mut drivetrain = c.car.drivetrain.take().unwrap();
        drivetrain.set_current_gear(2, true, &c.car);
        c.car.drivetrain = Some(drivetrain);
        c.device.controls = CarControls::default();
        s.traffic.fill(None);
        s.traffic_box.fill(TrafficBox::default());
        s.car = Some(c);
        s.audio_frame.fill(0.0);
        s.traffic_impacts.fill(0.0);
        s.time = 62001.;
        s.keyboard = keyboard_from_bytes(&s.controls_file)?;
        s.keyboard.line = s.ai_spline.clone();
        s.gamepad_force = GamepadForce::default();
        s.pad_steer = PadSteer::default();
        s.pad_was_steering = false;
        s.compound = 0;
        s.shift_recovery = 0.0;
        s.grip_settle = 0.0;
        s.impact_steps = 0;
        s.spawn_ground = ground_y;
        update_frame(&mut s);
        Ok(())
    });
    match result {
        Ok(()) => 0,
        Err(e) => {
            crate::STATE.with(|s| s.borrow_mut().error = e);
            1
        }
    }
}
#[no_mangle]
pub fn drive_config(
    auto: i32,
    autoclutch: i32,
    abs: i32,
    compound: i32,
    bias: f32,
    power: f32,
    boost: f32,
    ignition: i32,
) {
    DRIVE.with(|s| {
        let mut s = s.borrow_mut();
        let changed = s.compound != compound;
        if let Some(c) = s.car.as_mut() {
            c.car.auto_shifter.is_active = auto != 0;
            c.car.autoclutch.use_auto_on_start = autoclutch != 0;
            c.car.autoclutch.use_auto_on_change = autoclutch != 0;
            c.car.ignition_on = ignition != 0;
            if let Some(a) = c.car.aids.as_mut() {
                let a = &mut a.base_mut().abs;
                a.is_active = a.is_present && abs != 0;
            }
            if let Some(b) = c.car.brake_system.as_mut() {
                b.base_mut().front_bias = bias;
                b.base_mut().brake_power_multiplier = power;
            }
            c.car
                .drivetrain
                .as_mut()
                .unwrap()
                .engine_mut()
                .set_turbo_boost_level(boost);
            if changed {
                if let Err(e) = c.car.set_compound(compound.max(0)) {
                    crate::STATE.with(|s| s.borrow_mut().error = e);
                }
            }
        }
        s.compound = compound;
    });
}
#[no_mangle]
pub fn drive_refuel(liters: f32) {
    DRIVE.with(|s| {
        if let Some(c) = s.borrow_mut().car.as_mut() {
            c.car.fuel = (liters as f64).clamp(0., c.car.max_fuel as f64);
        }
    });
}
#[no_mangle]
pub fn drive_step(mask: u32, gear_pulse: i32) {
    step(mask, gear_pulse, None);
}

#[no_mangle]
pub fn drive_gamepad_race_tuning(
    return_speed: f32,
    reversal_speed: f32,
    force: f32,
    damping: f32,
    feedback: f32,
    feedback_same: f32,
    feedback_opposite: f32,
    feedback_gamma: f32,
    lock_retention: f32,
    high_speed_authority: f32,
    steering_range: f32,
) {
    let bounded = |value: f32, min: f32, max: f32, fallback: f32| {
        if value.is_finite() { value.clamp(min, max) } else { fallback }
    };
    DRIVE.with(|s| {
        let default = RaceTuning::default();
        let script_dt = s.borrow().race_tuning.script_dt;
        s.borrow_mut().race_tuning = RaceTuning {
            script_dt,
            return_speed: bounded(return_speed, 0.25, 3.0, default.return_speed),
            reversal_speed: bounded(reversal_speed, 0.25, 3.0, default.reversal_speed),
            force: bounded(force, 0.25, 2.5, default.force),
            damping: bounded(damping, 0.950, 0.995, default.damping),
            feedback: bounded(feedback, 0.0, 3.0, default.feedback),
            feedback_same: bounded(feedback_same, 0.0, 2.0, default.feedback_same),
            feedback_opposite: bounded(feedback_opposite, 0.0, 2.0, default.feedback_opposite),
            feedback_gamma: bounded(feedback_gamma, 0.25, 4.0, default.feedback_gamma),
            lock_retention: bounded(lock_retention, 0.0, 1.0, default.lock_retention),
            high_speed_authority: bounded(high_speed_authority, 0.1, 1.0, default.high_speed_authority),
            steering_range: bounded(steering_range, 0.5, 1.0, default.steering_range),
        };
    });
}

/// Render karesinin süresi: Gamepad Force betiği her karede bir kez çalışır (CSP gibi).
#[no_mangle]
pub fn drive_gamepad_script_dt(dt: f32) {
    if dt.is_finite() {
        DRIVE.with(|s| s.borrow_mut().race_tuning.script_dt = dt.clamp(1.0 / 240.0, 1.0 / 30.0));
    }
}

#[no_mangle]
pub fn drive_step_gamepad(
    mask: u32,
    gear_pulse: i32,
    steer: f32,
    throttle: f32,
    brake: f32,
    steering_speed: f32,
    steering_filter: f32,
    speed_sensitivity: f32,
) {
    let bounded = |value: f32, min: f32, max: f32, fallback: f32| {
        if value.is_finite() { value.clamp(min, max) } else { fallback }
    };
    let axes = [
        bounded(steer, -1.0, 1.0, 0.0),
        bounded(throttle, 0.0, 1.0, 0.0),
        bounded(brake, 0.0, 1.0, 0.0),
    ];
    let tuning = [
        bounded(steering_speed, 0.0, 2.0, 0.2),
        bounded(steering_filter, 0.0, 1.0, 0.7),
        bounded(speed_sensitivity, 0.0, 1.0, 0.1),
    ];
    step(mask, gear_pulse, Some((axes, tuning)));
}

fn step(mask: u32, gear_pulse: i32, gamepad: Option<([f32; 3], [f32; 3])>) {
    DRIVE.with(|s| {
        let mut s = s.borrow_mut();
        let Driving {
            car,
            keyboard,
            pad_steer,
            pad_was_steering,
            gamepad_force,
            race_tuning,
            time,
            shift_recovery,
            grip_settle,
            ai_anchor,
            ai_spline,
            ..
        } = &mut *s;
        let c = car.as_mut().unwrap();
        let probe = CarProbe::capture(&mut c.car);
        let mut steering_probe = probe;
        if ai_spline.is_some() {
            for (position, anchor) in steering_probe.position.iter_mut().zip(*ai_anchor) {
                *position += anchor;
            }
        }
        let input = CarControlsInput {
            steer_lock: c.car.steer_lock,
            speed: c.car.speed,
        };
        // Pedal input must not change who owns steering. When steering does
        // pass from the gamepad to the keyboard, resume from the applied angle.
        let use_pad_steering = gamepad.is_some() && mask & (4 | 8 | 64) == 0;
        if !use_pad_steering {
            if *pad_was_steering {
                keyboard.int_steer = c.car.controls.steer;
            }
            if let Some(angle) = gamepad_force.take_steering(c.car.controls.steer) {
                keyboard.int_steer = angle;
            }
        }
        let mut controls = c.car.controls;
        let was_pad = *pad_was_steering;
        *pad_was_steering = use_pad_steering && race_tuning.reversal_speed >= 2.5;
        keyboard.acquire_controls(
            &mut controls,
            &mut Extra::default(),
            0.003,
            &input,
            &steering_probe,
            &|k| k > 0 && k <= 6 && mask & (1 << (k - 1)) != 0,
            &mut NoMouse,
        );
        if let Some(([steer, throttle, brake], tuning)) = gamepad {
            if use_pad_steering {
                if race_tuning.reversal_speed >= 2.5 {
                    // Kendi yumuşak modeli; durumu klavyeden tamamen ayrı.
                    if !was_pad {
                        *pad_steer = PadSteer::resume(c.car.controls.steer);
                    }
                    let turn = tuning[0] * 5.5;
                    let rates = PadRates {
                        turn,
                        centre: turn * 1.5 * race_tuning.return_speed,
                        reverse: turn * tuning[1].max(0.1) * (2.0 / 0.7),
                    };
                    let v = input.speed * tuning[2] * 10.0;
                    let cap = ((1.0 / (v.abs() * 0.5 + 1.0)) * 3.141_592_7).min(1.0);
                    controls.steer = pad_steer.step(steer, cap, 0.003, rates);
                } else {
                    let steering_steps = keyboard.steering_steps(0.003, input.speed);
                    controls.steer = gamepad_force.steer(&c.car, steer, tuning, *race_tuning, steering_steps);
                }
            }
            if mask & 1 == 0 {
                controls.gas = throttle;
            }
            if mask & 2 == 0 {
                controls.brake = brake;
            }
        }
        controls.gear_up = gear_pulse > 0;
        controls.gear_dn = gear_pulse < 0;
        let clutch_assists = (
            c.car.autoclutch.use_auto_on_start,
            c.car.autoclutch.use_auto_on_change,
        );
        // Packs with [AUTOCLUTCH] FORCED_ON=1 (R35) ignore the use_auto flags;
        // suspend the forced autoclutch while the driver holds the clutch key.
        let clutch_forced = c.car.autoclutch.is_forced;
        c.car.autoclutch.is_forced &= mask & 32 == 0;
        c.car.autoclutch.use_auto_on_start &= mask & 32 == 0;
        c.car.autoclutch.use_auto_on_change &= mask & 32 == 0;
        c.device.controls = controls;
        let was_shifting = c.car.drivetrain.as_ref().unwrap().is_changing_gear();
        let automatic = c.car.auto_shifter.is_active;
        // Host anti-hunting guard: allow the new gear to take load before the
        // native automatic aid can immediately reverse its last decision.
        // Keep the source throttle cut running; manual paddles still go straight
        // to the unchanged gearbox, and no force/RPM/ratio is overridden.
        // A crest can unload the tyres without reporting large ndSlip. Do not
        // turn free wheel revs into automatic upshifts followed by downshifts
        // on landing. This is a host assist guard, not a change to native forces.
        let loaded = c.car.tyres[..2].iter().map(|t| t.status.load).sum::<f32>() > 500.0
            && c.car.tyres[2..].iter().map(|t| t.status.load).sum::<f32>() > 500.0;
        let speed = c.car.speed.abs();
        let coupled = c.car.tyres[2..].iter().all(|t|
            (t.status.angular_velocity.abs() * t.status.live_radius - speed).abs()
                < 3.0_f32.max(speed * 0.15));
        if loaded && (speed < 5.0 || coupled) {
            *grip_settle = (*grip_settle - 0.003).max(0.0);
        } else {
            *grip_settle = 0.15;
        }
        if !was_shifting && (*shift_recovery > 0.0 || *grip_settle > 0.0)
            && c.car.auto_shifter.gas_cutoff <= 0.0 {
            c.car.auto_shifter.is_active = false;
        }
        *time += 3.;
        c.step(0.003, *time);
        c.car.auto_shifter.is_active = automatic;
        let is_shifting = c.car.drivetrain.as_ref().unwrap().is_changing_gear();
        if was_shifting && !is_shifting {
            let clutch_time = c
                .car
                .autoclutch
                .clutch_sequence
                .clutch_curve
                .references()
                .last()
                .copied()
                .unwrap_or(0.0);
            *shift_recovery = c.car.auto_shifter.gas_cutoff_time.max(clutch_time);
        } else if !is_shifting {
            *shift_recovery = (*shift_recovery - 0.003).max(0.0);
        }
        c.car.autoclutch.is_forced = clutch_forced;
        c.car.autoclutch.use_auto_on_start = clutch_assists.0;
        c.car.autoclutch.use_auto_on_change = clutch_assists.1;
        accumulate_audio_contacts(&mut s);
        accumulate_traffic_impacts(&mut s);
        traffic_backstop(&mut s);
        limit_crash_launch(&mut s);
        update_frame(&mut s);
    });
}
// Only intervene during a hard collision and its immediate solver rebound.
// Translate every connected body by the same velocity delta so suspension
// relative velocities, horizontal motion and steering are preserved.
fn limit_crash_launch(s: &mut Driving) {
    let car = &mut s.car.as_mut().unwrap().car;
    if car.physics_events.iter().any(|e| e.kind == 0 && e.param4 >= 20.0) {
        s.impact_steps = 100; // 300 ms at the fixed 3 ms step
    }
    if s.impact_steps == 0 { return; }
    s.impact_steps -= 1;
    let excess = car.core.get_velocity(car.body).y - 2.0;
    if excess <= 0.0 || !excess.is_finite() { return; }
    let ids = car.own_bodies();
    let bodies: Vec<_> = car.core.bodies().filter(|b| ids.contains(&b.id)).collect();
    for body in bodies {
        let v = car.core.get_velocity(body);
        car.core.set_velocity(body, &Vec3f::new(v.x, v.y - excess, v.z));
    }
}

// Latch the player's contacts with traffic bodies so the lane simulation can turn a
// struck car into a free body. Strongest contacts win when the buffer is full.
fn accumulate_traffic_impacts(s: &mut Driving) {
    let Some(c) = s.car.as_ref() else { return };
    let car = &c.car;
    if car.physics_events.is_empty() { return; }
    let mass = {
        let inv = car.core.world.body(car.body.id).inv_mass;
        if inv > 0.0 { (1.0 / inv) as f32 } else { 0.0 }
    };
    for event in car.physics_events.iter().filter(|event| event.kind == 0 && event.ul_param0 == category::REMOTE_CAR) {
        if !(event.param4.is_finite() && event.v_param1.x.is_finite() && event.v_param1.z.is_finite()) { continue; }
        let record = [event.param4, event.v_param1.x, event.v_param1.y, event.v_param1.z,
            event.v_param2.x, event.v_param2.y, event.v_param2.z, event.param2];
        latch_traffic_record(&mut s.traffic_impacts, mass, record);
    }
}

#[no_mangle]
pub fn drive_traffic_impacts_ptr() -> *const f32 {
    DRIVE.with(|s| s.borrow().traffic_impacts.as_ptr())
}

#[no_mangle]
pub fn drive_traffic_impacts_clear() {
    DRIVE.with(|s| s.borrow_mut().traffic_impacts.fill(0.0));
}

// Latch contact audio between render frames so a 3 ms impact cannot be lost.
fn accumulate_audio_contacts(s: &mut Driving) {
    let Some(c) = s.car.as_ref() else { return };
    let car = &c.car;
    if car.physics_events.is_empty() { return; }
    let velocity = car.core.get_velocity(car.body);
    let speed_squared = velocity.x * velocity.x + velocity.y * velocity.y + velocity.z * velocity.z;
    for event in car.physics_events.iter().filter(|event| event.kind == 0) {
        let category = match event.ul_param0 { 4 | 8 => 0, 16 => 2, _ => 1 };
        let start = AUDIO_WHEELS + category * AUDIO_CONTACT_WORDS;
        let slot = &mut s.audio_frame[start..start + AUDIO_CONTACT_WORDS];
        let closing = event.param4.max(0.0);
        let normal = event.v_param2;
        let along = velocity.x * normal.x + velocity.y * normal.y + velocity.z * normal.z;
        let tangent = (speed_squared - along * along).max(0.0).sqrt();
        // Sliding along a wall can remain audible after the normal impact is over.
        let scrape = if normal.y.abs() < 0.65 { tangent } else { 0.0 };
        if closing.max(scrape * 0.5) > slot[0].max(slot[1] * 0.5) || slot[5] == 0.0 {
            let pos = event.v_param1;
            slot[2..5].copy_from_slice(&[pos.x, pos.y, pos.z]);
        }
        slot[0] = slot[0].max(closing);
        slot[1] = slot[1].max(scrape);
        slot[5] = 1.0;
    }
}

#[no_mangle]
pub fn drive_audio_frame_ptr() -> *const f32 {
    DRIVE.with(|s| s.borrow().audio_frame.as_ptr())
}

#[no_mangle]
pub fn drive_audio_clear_contacts() {
    DRIVE.with(|s| s.borrow_mut().audio_frame[AUDIO_WHEELS..].fill(0.0));
}

// The same native mesh contact path used by RustyAC's opponents, with a
// kinematic body whose pose is driven by the SRP lane simulation.
#[no_mangle]
pub fn drive_traffic_buffer(words: usize) -> *mut f32 {
    if words > 12_288 { return std::ptr::null_mut(); }
    DRIVE.with(|state| {
        let mut s = state.borrow_mut();
        s.traffic_upload.resize(words, 0.0);
        s.traffic_upload.as_mut_ptr()
    })
}



fn latch_traffic_record(frame: &mut [f32; TRAFFIC_IMPACT_FRAME_WORDS], mass: f32, record: [f32; 8]) {
    frame[1] = mass;
    let count = (frame[0] as usize).min(TRAFFIC_IMPACT_MAX);
    let slot = if count < TRAFFIC_IMPACT_MAX {
        frame[0] = (count + 1) as f32;
        count
    } else {
        let weakest = (0..TRAFFIC_IMPACT_MAX)
            .min_by(|a, b| frame[2 + a * TRAFFIC_IMPACT_WORDS].total_cmp(&frame[2 + b * TRAFFIC_IMPACT_WORDS])).unwrap();
        if frame[2 + weakest * TRAFFIC_IMPACT_WORDS] >= record[0] { return; }
        weakest
    };
    frame[2 + slot * TRAFFIC_IMPACT_WORDS..2 + (slot + 1) * TRAFFIC_IMPACT_WORDS].copy_from_slice(&record);
}

#[derive(Clone, Copy, Default)]
struct TrafficBox {
    active: bool,
    centre: [f32; 2],
    half: [f32; 2],
    y: [f32; 2],
    pos: [f32; 3],
    ax: [f32; 2],
    az: [f32; 2],
    vel: [f32; 3],
    age: f32,
}

// The native triangle-mesh contact generator cannot be trusted between two thin hull
// shells: measured over the 27 fleet colliders, 20 let the player drive straight through
// a parked car (low-poly boxes, buses, police car). The ODE contacts stay (damage, the
// impact records), and this host backstop takes over once the two footprints overlap
// deeper than the native contact margin: it removes the closing velocity (kinematic
// traffic, infinite mass) and drives the player out. [I] host assist, not a native step.
const BACKSTOP_MARGIN: f32 = 0.12;
const PLAYER_HALF: [f32; 2] = [0.9, 2.2];
const BACKSTOP_RESTITUTION: f32 = 0.15;
fn traffic_backstop(s: &mut Driving) {
    let Some(c) = s.car.as_mut() else { return };
    let core = &mut c.car.core;
    let body = c.car.body;
    let wm = core.get_world_matrix(body);
    let (px, py, pz) = (wm.m[3][0], wm.m[3][1], wm.m[3][2]);
    if !(px.is_finite() && py.is_finite() && pz.is_finite()) { return; }
    let pax = [wm.m[0][0], wm.m[0][2]];
    let paz = [wm.m[2][0], wm.m[2][2]];
    let mass = {
        let inv = core.world.body(body.id).inv_mass;
        if inv > 0.0 { (1.0 / inv) as f32 } else { 0.0 }
    };
    for b in s.traffic_box.iter_mut() {
        if !b.active { continue; }
        b.age = (b.age + 0.003).min(10.0); // like the ODE body: coasts on its velocity until re-posed
        let ahead = [b.vel[0] * b.age, b.vel[1] * b.age, b.vel[2] * b.age];
        let b = &*b;
        let bp = [b.pos[0] + ahead[0], b.pos[1] + ahead[1], b.pos[2] + ahead[2]];
        if (bp[0] - px).abs() > 9.0 || (bp[2] - pz).abs() > 9.0 { continue; }
        if py + 0.7 < bp[1] + b.y[0] || py - 0.4 > bp[1] + b.y[1] { continue; }
        let tx = bp[0] + b.centre[0] * b.ax[0] + b.centre[1] * b.az[0];
        let tz = bp[2] + b.centre[0] * b.ax[1] + b.centre[1] * b.az[1];
        let (thx, thz) = ((b.half[0] - BACKSTOP_MARGIN).max(0.1), (b.half[1] - BACKSTOP_MARGIN).max(0.1));
        let (qhx, qhz) = (PLAYER_HALF[0] - BACKSTOP_MARGIN, PLAYER_HALF[1] - BACKSTOP_MARGIN);
        let d = [px - tx, pz - tz];
        let mut best = (f32::MAX, [0.0f32; 2]);
        let mut hit = true;
        for axis in [b.ax, b.az, pax, paz] {
            let len = (axis[0] * axis[0] + axis[1] * axis[1]).sqrt();
            if len < 1e-3 { continue; }
            let a = [axis[0] / len, axis[1] / len];
            let proj = |u: [f32; 2], h: f32| (u[0] * a[0] + u[1] * a[1]).abs() * h;
            let radius = proj(b.ax, thx) + proj(b.az, thz) + proj(pax, qhx) + proj(paz, qhz);
            let dist = d[0] * a[0] + d[1] * a[1];
            let overlap = radius - dist.abs();
            if overlap <= 0.0 { hit = false; break; }
            if overlap < best.0 { best = (overlap, if dist >= 0.0 { a } else { [-a[0], -a[1]] }); }
        }
        if !hit { continue; }
        let (depth, n) = best;
        let v = core.get_velocity(body);
        let vn = (v.x - b.vel[0]) * n[0] + (v.z - b.vel[2]) * n[1];
        let push = (depth * 12.0).min(3.0);
        let mut dv = push - vn.min(0.0) * (1.0 + BACKSTOP_RESTITUTION);
        if vn > push { dv = 0.0; }
        core.set_velocity(body, &Vec3f::new(v.x + n[0] * dv, v.y, v.z + n[1] * dv));
        let closing = -vn * 3.6;
        // Hafif temas/sürtme de (2026-12-10) trafik aracını yerinden oynatsın: raylı sonsuz kütle olarak kalıp
        // oyuncuyu yamultmasın. Etkin yaklaşma en az 4 km/sa sayılır.
        if closing > 0.3 || depth > 0.05 {
            let closing = closing.max(4.0);
            let record = [closing, px - n[0] * 0.9, py, pz - n[1] * 0.9, n[0], 0.0, n[1], depth];
            latch_traffic_record(&mut s.traffic_impacts, mass, record);
        }
    }
}

#[no_mangle]
pub fn drive_traffic_register(slot: usize, vertex_words: usize) -> i32 {
    DRIVE.with(|state| {
        let mut state = state.borrow_mut();
        let Driving { car, traffic, traffic_upload, traffic_box, .. } = &mut *state;
        let Some((c, entry)) = car.as_mut().zip(traffic.get_mut(slot)) else { return 0 };
        if entry.is_some() { return 1; }
        if vertex_words < 9 || vertex_words % 3 != 0 || vertex_words >= traffic_upload.len() ||
            (traffic_upload.len() - vertex_words) % 3 != 0 { return 0; }
        let (vertices, indices) = traffic_upload.split_at(vertex_words);
        let count = vertex_words / 3;
        if !vertices.iter().all(|v| v.is_finite()) ||
            !indices.iter().all(|i| i.is_finite() && *i >= 0.0 && *i < count as f32 && i.fract() == 0.0) {
            return 0;
        }
        let mut bounds = TrafficBox::default();
        {
            let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
            for v in vertices.chunks_exact(3) { for k in 0..3 { lo[k] = lo[k].min(v[k]); hi[k] = hi[k].max(v[k]); } }
            bounds.centre = [(lo[0] + hi[0]) * 0.5, (lo[2] + hi[2]) * 0.5];
            bounds.half = [(hi[0] - lo[0]) * 0.5, (hi[2] - lo[2]) * 0.5];
            bounds.y = [lo[1], hi[1]];
        }
        traffic_box[slot] = bounds;
        let core = &mut c.car.core;
        let body = core.create_rigid_body();
        let geom = core.add_mesh_collider(
            body, vertices.chunks_exact(3).map(|v| [v[0], v[1], v[2]]).collect(),
            indices.iter().map(|&i| i as u16).collect(), &Mat44f::IDENTITY,
            category::REMOTE_CAR, category::CAR, 1024 + slot as u32,
        );
        let rigid = core.world.body_mut(body.id);
        rigid.inv_mass = 0.0;
        rigid.inv_i.fill(0.0);
        core.set_auto_disable(body, false);
        *entry = Some((body, geom));
        set_traffic_active(core, body, geom, false);
        1
    })
}

/// Register a remote player with this session's actual car collider. Remote
/// players are always the same R35 as the local car, so borrowing the first
/// traffic profile here gives them the wrong hull (and can create large,
/// invisible collision gaps). Keep the collider's model-to-body transform.
#[no_mangle]
pub fn drive_remote_register(slot: usize) -> i32 {
    DRIVE.with(|state| {
        let mut state = state.borrow_mut();
        let Driving { car, traffic, traffic_box, .. } = &mut *state;
        let Some((c, entry)) = car.as_mut().zip(traffic.get_mut(slot)) else { return 0 };
        if entry.is_some() { return 1; }
        let Some(mesh) = c.car.colliders.mesh.as_ref() else { return 0 };
        if mesh.vertices.len() < 3 || mesh.indices.len() < 3 { return 0; }

        // The mesh vertices are in model space. Bounds for the host-side
        // contact backstop must use the same model-to-body transform as the
        // native triangle collider below.
        let mut lo = [f32::MAX; 3];
        let mut hi = [f32::MIN; 3];
        for v in &mesh.vertices {
            let p = [v[0], v[1], v[2]];
            for axis in 0..3 {
                let q = p[0] * mesh.matrix.m[0][axis]
                    + p[1] * mesh.matrix.m[1][axis]
                    + p[2] * mesh.matrix.m[2][axis]
                    + mesh.matrix.m[3][axis];
                if !q.is_finite() { return 0; }
                lo[axis] = lo[axis].min(q);
                hi[axis] = hi[axis].max(q);
            }
        }
        let bounds = TrafficBox {
            centre: [(lo[0] + hi[0]) * 0.5, (lo[2] + hi[2]) * 0.5],
            half: [(hi[0] - lo[0]) * 0.5, (hi[2] - lo[2]) * 0.5],
            y: [lo[1], hi[1]],
            ..TrafficBox::default()
        };
        if bounds.half.iter().any(|v| !v.is_finite() || *v <= 0.0)
            || bounds.y.iter().any(|v| !v.is_finite())
        {
            return 0;
        }

        let body = c.car.core.create_rigid_body();
        let geom = c.car.core.add_mesh_collider(
            body,
            mesh.vertices.clone(),
            mesh.indices.clone(),
            &mesh.matrix,
            category::REMOTE_CAR,
            category::CAR,
            1024 + slot as u32,
        );
        let rigid = c.car.core.world.body_mut(body.id);
        rigid.inv_mass = 0.0;
        rigid.inv_i.fill(0.0);
        c.car.core.set_auto_disable(body, false);
        traffic_box[slot] = bounds;
        *entry = Some((body, geom));
        set_traffic_active(&mut c.car.core, body, geom, false);
        1
    })
}

fn set_traffic_active(core: &mut rustyac_physics::car::body::PhysicsCore, body: RigidBody, geom: GeomId, active: bool) {
    let flags = &mut core.world.collision.geom_mut(geom).gflags;
    if active { *flags |= GEOM_ENABLED; } else { *flags &= !GEOM_ENABLED; }
    core.world.collision.set_collide_bits(geom, if active { category::CAR } else { 0 });
    core.set_enabled(body, active);
}

#[no_mangle]
pub fn drive_traffic_pose(slot: usize, x: f32, y: f32, z: f32, yaw: f32, pitch: f32, speed: f32) {
    DRIVE.with(|state| {
        let mut state = state.borrow_mut();
        let Driving { car, traffic, traffic_box, .. } = &mut *state;
        let Some((c, &(body, geom))) = car.as_mut().zip(traffic.get(slot).and_then(Option::as_ref)) else { return };
        let core = &mut c.car.core;
        if ![x, y, z, yaw, pitch, speed].iter().all(|v| v.is_finite()) { return; }
        let heading = Mat44f::create_from_axis_angle(&Vec3f::new(0.0, 1.0, 0.0), yaw);
        let grade = Mat44f::create_from_axis_angle(&Vec3f::new(1.0, 0.0, 0.0), pitch);
        let rotation = xm_matrix_multiply(&grade, &heading);
        let b = &mut traffic_box[slot];
        b.active = true;
        b.age = 0.0;
        b.pos = [x, y, z];
        b.ax = [rotation.m[0][0], rotation.m[0][2]];
        b.az = [rotation.m[2][0], rotation.m[2][2]];
        let fwd = rotation.m[2];
        b.vel = [-fwd[0] * speed, -fwd[1] * speed, -fwd[2] * speed];
        core.set_rotation(body, &rotation);
        core.set_position(body, &Vec3f::new(x, y, z));
        let r = rotation.m[2];
        core.set_velocity(body, &Vec3f::new(-r[0] * speed, -r[1] * speed, -r[2] * speed));
        set_traffic_active(core, body, geom, true);
    });
}

// A struck traffic car is no longer on rails: its body keeps the velocity of the
// free-body simulation, which can differ from its heading.
#[no_mangle]
pub fn drive_traffic_velocity(slot: usize, vx: f32, vy: f32, vz: f32) {
    DRIVE.with(|state| {
        let mut state = state.borrow_mut();
        let Driving { car, traffic, traffic_box, .. } = &mut *state;
        let Some((c, &(body, _))) = car.as_mut().zip(traffic.get(slot).and_then(Option::as_ref)) else { return };
        if ![vx, vy, vz].iter().all(|v| v.is_finite()) { return; }
        traffic_box[slot].vel = [vx, vy, vz];
        c.car.core.set_velocity(body, &Vec3f::new(vx, vy, vz));
    });
}

#[no_mangle]
pub fn drive_traffic_disable(slot: usize) {
    DRIVE.with(|state| {
        let mut state = state.borrow_mut();
        let Driving { car, traffic, traffic_box, .. } = &mut *state;
        traffic_box[slot].active = false;
        if let Some((c, &(body, geom))) = car.as_mut().zip(traffic.get(slot).and_then(Option::as_ref)) {
            set_traffic_active(&mut c.car.core, body, geom, false);
        }
    });
}

fn update_frame(s: &mut Driving) {
    let c = s.car.as_ref().unwrap();
    let car = &c.car;
    let p = car.core.get_position(car.body);
    let v = car.core.get_local_velocity(car.body);
    let m = car.core.get_world_matrix(car.body);
    let d = car.drivetrain.as_ref().unwrap();
    let engine = d.engine().base();
    let water = *s.wet_road.lock().unwrap();
    let f = &mut s.frame;
    f[..8].copy_from_slice(&[
        p.x,
        p.y,
        p.z,
        v.x,
        v.y,
        v.z,
        d.get_engine_rpm(),
        d.base().current_gear as f32,
    ]);
    for i in 0..4 {
        for j in 0..4 {
            f[8 + i * 4 + j] = m.m[i][j];
        }
    }
    f[24] = car.controls.steer;
    f[25] = car.speed;
    f[26] = car.controls.gas;
    f[27] = car.controls.brake;
    f[28] = car.fuel as f32;
    f[29] = engine.status.turbo_boost;
    f[30] = car.controls.clutch;
    f[31] = car.core.get_angular_velocity(car.body).y;
    f[32] = car.steer_lock;
    f[33] = car.steer_ratio;
    f[34] = d.is_changing_gear() as i32 as f32;
    f[35] = if d.is_changing_gear() {
        d.base().gear_request.requested_gear as f32
    } else {
        d.base().current_gear as f32
    };
    for (i, t) in car.tyres.iter().enumerate() {
        let n = 36 + i * 8;
        f[n] = t.status.load;
        f[n + 1] = t.status.slip_angle_rad;
        f[n + 2] = t.status.slip_ratio;
        f[n + 3] = t.status.angular_velocity;
        f[n + 4] = t.status.nd_slip;
        f[n + 5] = car.get_wheel_steer_angle_deg(i).to_radians();
        f[n + 6] = t.status.live_radius;
        f[n + 7] = t.status.is_locked as i32 as f32;
        s.audio_frame[i] = t.surface_def.map_or(0.0, |surface| surface.grip_mod);
        let point = t.unmodified_contact_point;
        let location = [point.x, point.y, point.z];
        let (depth, grip) = if t.status.load > 0.0 && t.surface_def.is_some() {
            water.sample(&location, t.contact_normal.y)
        } else {
            (0.0, 1.0)
        };
        s.wet_frame[i * 5..i * 5 + 5].copy_from_slice(&[depth, grip, point.x, point.y, point.z]);
    }
    f[68] = c.device.last_vibrations.abs;
    f[69] = engine.status.is_limiter_on as i32 as f32;
    f[70] = car.final_steer_angle_signal.to_radians();
    f[71] = s.spawn_ground;
    // Model origin and all four hubs must follow full rigid transforms through
    // rollovers. Never infer suspension travel from small body Euler angles.
    let graphics = xm_matrix_multiply(&car.colliders.mesh.as_ref().unwrap().matrix, &m);
    let inverse_graphics = xm_matrix_inverse(&graphics);
    f[72..88].copy_from_slice(graphics.m.as_flattened());
    for (i, suspension) in car.suspensions.iter().enumerate() {
        let mut hub = suspension.get_hub_world_matrix(&car.core);
        let offset = s.wheel_graphics_offsets[i];
        for axis in 0..3 {
            hub.m[3][axis] += hub.m[0][axis] * offset;
        }
        let local = xm_matrix_multiply(&hub, &inverse_graphics);
        f[88 + i * 16..104 + i * 16].copy_from_slice(local.m.as_flattened());
        f[152 + i] = suspension.damage_amount();
        // Gamepad haptics: per-wheel spring travel (m) and hub damper speed along body up (m/s, + = bump).
        let status = suspension.get_status();
        f[162 + i] = status.travel;
        f[166 + i] = status.damper_speed_ms;
    }
    f[156..159].copy_from_slice(&[car.acc_g.x, car.acc_g.y, car.acc_g.z]);
    let mut ground = [0.0f32; 3];
    for tyre in &car.tyres {
        if tyre.surface_def.is_some() && tyre.status.load > 0.0 {
            let n = tyre.contact_normal;
            ground[0] += n.x * tyre.status.load;
            ground[1] += n.y * tyre.status.load;
            ground[2] += n.z * tyre.status.load;
        }
    }
    let length = (ground[0] * ground[0] + ground[1] * ground[1] + ground[2] * ground[2]).sqrt();
    if length > 0.0 {
        ground = ground.map(|component| component / length);
    } else {
        ground = [0.0, 1.0, 0.0];
    }
    f[159..162].copy_from_slice(&ground);
}
/// Effective engine input after gearbox/limiter/ECU cuts, for audio only.
#[no_mangle]
pub fn drive_engine_throttle()->f32 {
    DRIVE.with(|s|s.borrow().car.as_ref()
        .and_then(|c|c.car.drivetrain.as_ref())
        .map(|d|d.engine().base().last_input.gas_input).unwrap_or(0.0))
}
/// `isGearGrinding`: the H-shifter was moved into a gear whose speeds do not match
/// without the clutch. Audio only; set by the native drivetrain each shift attempt.
#[no_mangle]
pub fn drive_gear_grinding()->u32 {
    DRIVE.with(|s|s.borrow().car.as_ref()
        .and_then(|c|c.car.drivetrain.as_ref())
        .map(|d|d.base().is_gear_grinding as u32).unwrap_or(0))
}
#[no_mangle]
pub fn drive_state_ptr() -> *const f32 {
    DRIVE.with(|s| s.borrow().frame.as_ptr())
}
#[no_mangle]
pub fn drive_state_len() -> usize {
    DRIVE_FRAME_WORDS
}

#[no_mangle]
pub fn drive_water(wet: f32, depth: f32, speed: f32) {
    if wet.is_finite() && depth.is_finite() && speed.is_finite() {
        DRIVE.with(|s| *s.borrow().wet_road.lock().unwrap() = RoadWater {
            wet: wet.clamp(0.0, 1.0), depth: depth.clamp(0.0, 1.0), speed,
        });
    }
}

#[no_mangle]
pub fn drive_water_state_ptr() -> *const f32 {
    DRIVE.with(|s| s.borrow().wet_frame.as_ptr())
}

/// Atomic source-track collision updates: the active world stays intact until end.
#[no_mangle]
pub fn track_spawn(x: f32, y: f32, z: f32) {
    DRIVE.with(|s| s.borrow_mut().spawn_position = Vec3f::new(x, y, z));
}
/// Inspect the exact native track query without changing vehicle state.
#[no_mangle]
pub fn track_ray_height(x: f32, y: f32, z: f32, length: f32) -> f32 {
    DRIVE.with(|s| {
        s.borrow()
            .track_world
            .as_ref()
            .and_then(|world| world.ray_cast(&[x, y, z], &[0.0, -1.0, 0.0], length))
            .map(|hit| hit.pos[1])
            .unwrap_or(f32::NAN)
    })
}
/// Bounded read-only track ray for browser acoustics. No vehicle state changes.
#[no_mangle]
pub fn track_ray_distance(x:f32,y:f32,z:f32,dx:f32,dy:f32,dz:f32,length:f32)->f32 {
    let norm=(dx*dx+dy*dy+dz*dz).sqrt();
    if ![x,y,z,dx,dy,dz,length,norm].iter().all(|v|v.is_finite()) || norm<0.00001 || length<=0.0 { return f32::NAN; }
    DRIVE.with(|s|s.borrow().track_world.as_ref()
        .and_then(|world|world.ray_cast(&[x,y,z],&[dx/norm,dy/norm,dz/norm],length.min(40.0)))
        .map(|h|((h.pos[0]-x).powi(2)+(h.pos[1]-y).powi(2)+(h.pos[2]-z).powi(2)).sqrt())
        .unwrap_or(f32::NAN))
}
#[no_mangle]
pub fn track_begin() {
    DRIVE.with(|s| s.borrow_mut().track_build = StaticWorld::new());
}
#[no_mangle]
pub fn track_buffer(words: usize) -> *mut f32 {
    DRIVE.with(|s| {
        let mut s = s.borrow_mut();
        s.upload.resize(words, 0.0);
        s.upload.as_mut_ptr()
    })
}
fn build_track_mesh(upload: &[f32], vertices: usize, indices: usize, category: u32) -> Result<TrackMesh, i32> {
    if vertices > 65535
        || vertices * 3 + indices > upload.len()
        || ![1, 2].contains(&category)
    {
        return Err(1);
    }
    let points: Vec<[f32; 3]> = upload[..vertices * 3]
        .chunks_exact(3)
        .map(|p| [p[0], p[1], p[2]])
        .collect();
    let mut triangles = Vec::with_capacity(indices);
    for word in &upload[vertices * 3..vertices * 3 + indices] {
        let value = word.to_bits();
        if value as usize >= vertices {
            return Err(2);
        }
        triangles.push(value as u16);
    }
    if points.iter().flatten().any(|x| !x.is_finite()) {
        return Err(3);
    }
    Ok(TrackMesh { data: Arc::new(TriMeshData::build(points, triangles)), category })
}

#[no_mangle]
pub fn track_mesh(vertices: usize, indices: usize, category: u32) -> i32 {
    DRIVE.with(|s| {
        let mut s = s.borrow_mut();
        let mesh = match build_track_mesh(&s.upload, vertices, indices, category) {
            Ok(mesh) => mesh,
            Err(code) => return code,
        };
        s.track_build.add_tri_mesh(mesh.data, mesh.category, u32::MAX, 0);
        0
    })
}

#[no_mangle]
pub fn track_tile_mesh(tile: u32, vertices: usize, indices: usize, category: u32) -> i32 {
    DRIVE.with(|s| {
        let mut s = s.borrow_mut();
        let mesh = match build_track_mesh(&s.upload, vertices, indices, category) {
            Ok(mesh) => mesh,
            Err(code) => return code,
        };
        s.track_tiles.entry(tile).or_default().push(mesh);
        0
    })
}

#[no_mangle]
pub fn track_use_tile(tile: u32) -> i32 {
    DRIVE.with(|s| {
        let mut s = s.borrow_mut();
        let Driving { track_tiles, track_build, .. } = &mut *s;
        let Some(meshes) = track_tiles.get(&tile) else { return 1 };
        for mesh in meshes {
            track_build.add_tri_mesh(Arc::clone(&mesh.data), mesh.category, u32::MAX, 0);
        }
        0
    })
}

#[no_mangle]
pub fn track_drop_tile(tile: u32) {
    DRIVE.with(|s| { s.borrow_mut().track_tiles.remove(&tile); });
}

#[no_mangle]
pub fn track_end() {
    DRIVE.with(|s| {
        let mut s = s.borrow_mut();
        let mut world = std::mem::take(&mut s.track_build);
        world.clean();
        let world = Arc::new(world);
        s.track_world = Some(world.clone());
        let water = s.wet_road.clone();
        if let Some(c) = s.car.as_mut() {
            c.car.core.statics = Some(world.clone());
            c.car.ground = Box::new(Road(world, water));
        }
    })
}

#[cfg(test)]
mod crash_tests {
    use super::*;
    use rustyac_physics::vecmath::{xm_matrix_multiply, Mat44f};

    fn flat() {
        drive_road_begin();
        for z in (-100..=100).step_by(4) {
            drive_road_point(0.0, 0.0, z as f32);
        }
        drive_road_end();
        assert_eq!(drive_init(0.0), 0);
    }
    fn flat_long() {
        drive_road_begin();
        for z in (-1500..=1500).step_by(4) { drive_road_point(0.0, 0.0, z as f32); }
        drive_road_end();
        assert_eq!(drive_init(0.0), 0);
    }
    fn roll_and_lift(angle: f32, height: f32) {
        DRIVE.with(|s| {
            let mut s = s.borrow_mut();
            let c = &mut s.car.as_mut().unwrap().car;
            let centre = c.core.get_position(c.body);
            c.sleeping_frames = 0;
            for tyre in &mut c.tyres {
                tyre.status.load = 0.0;
            }
            let rotation = Mat44f::create_from_axis_angle(&Vec3f::new(0., 0., 1.), angle);
            let ids = c.own_bodies();
            let bodies: Vec<_> = c.core.bodies().filter(|b| ids.contains(&b.id)).collect();
            for body in bodies {
                let mut m = c.core.get_world_matrix(body);
                m.m[3][0] -= centre.x;
                m.m[3][1] -= centre.y;
                m.m[3][2] -= centre.z;
                let mut m = xm_matrix_multiply(&m, &rotation);
                m.m[3][0] += centre.x;
                m.m[3][1] += centre.y + height;
                m.m[3][2] += centre.z;
                c.core.set_rotation(body, &m);
                c.core
                    .set_position(body, &Vec3f::new(m.m[3][0], m.m[3][1], m.m[3][2]));
                c.core.stop(body);
                c.core.set_enabled(body, true);
            }
            c.core.no_collision_counter = 0;
        });
    }
    fn mesh_floor() -> f32 {
        DRIVE.with(|s| {
            let s = s.borrow();
            let c = &s.car.as_ref().unwrap().car;
            let mesh = c.colliders.mesh.as_ref().unwrap();
            let m = xm_matrix_multiply(&mesh.matrix, &c.core.get_world_matrix(c.body));
            mesh.vertices
                .iter()
                .map(|v| v[0] * m.m[0][1] + v[1] * m.m[1][1] + v[2] * m.m[2][1] + m.m[3][1])
                .fold(f32::INFINITY, f32::min)
        })
    }
    #[test]
    fn pad_steering_carries_through_the_centre() {
        flat_long();
        drive_gamepad_race_tuning(0.77, 3.0, 1.0, 0.988, 1.0, 0.5, 1.0, 1.0, 0.8, 0.12, 0.88);
        let step = |stick: f32| {
            drive_step_gamepad(0, 0, stick, 0.6, 0.0, 0.18, 0.7, 0.13);
            DRIVE.with(|s| {
                let s = s.borrow();
                let c = &s.car.as_ref().unwrap().car;
                (c.controls.steer, c.speed * 3.6)
            })
        };
        while step(0.0).1 < 80.0 {}
        for _ in 0..400 { step(-0.5); }
        let (left, kmh) = step(-0.5);
        let mut steps = 0;
        while step(0.5).0 < -left * 0.9 {
            steps += 1;
            assert!(steps < 1000);
        }
        println!("{kmh:.0} km/h: {left:.3} -> {:.3}, {:.2} s", -left * 0.9, steps as f32 * 0.003);
        assert!(steps < 200, "{steps}");
        let mut released = 0;
        while step(0.0).0.abs() > 0.001 { released += 1; assert!(released < 300); }
    }
    #[test]
    fn roof_drop_keeps_original_body_collider_above_road() {
        for angle in [
            std::f32::consts::PI,
            std::f32::consts::FRAC_PI_2,
            -std::f32::consts::FRAC_PI_2,
        ] {
            flat();
            roll_and_lift(angle, 3.0);
            assert!(mesh_floor() > 2.0);
            let mut lowest = f32::INFINITY;
            for _ in 0..2000 {
                drive_step(0, 0);
                lowest = lowest.min(mesh_floor());
            }
            let settled = mesh_floor();
            eprintln!("roll {angle}: min mesh y {lowest}, settled {settled}");
            // Optional test-only snapshots for inspecting the loaded browser
            // model against the exact native settled pose (no runtime teleport).
            if let Ok(directory) = std::env::var("CRASH_CAPTURE_DIR") {
                let path = Path::new(&directory);
                std::fs::create_dir_all(path).unwrap();
                DRIVE.with(|s| {
                    std::fs::write(
                        path.join(format!("roll-{angle:.3}.json")),
                        format!("{:?}", s.borrow().frame.as_slice()),
                    )
                    .unwrap()
                });
            }
            // The discrete native soft-contact solver permits transient impact
            // penetration. Check it resolves, rather than inventing a hard clamp.
            assert!(lowest > -0.15, "body passed through the road: {lowest}");
            assert!(
                settled > -0.04 && settled < 0.3,
                "body did not settle on the road: {settled}"
            );
        }
    }
    // Hızlı oyuncu trafik gövdesinin içinden geçmemeli. Trafik pozu tarayıcıdaki gibi
    // render karesinde bir kez (her ~5 fizik adımında) güncellenir.
    const FLEET_V: [f32; 24] = [-0.862099711894989, 0.18, -2.2589963237201114, 0.862099711894989, 0.18, -2.2589963237201114, 0.862099711894989, 1.2702161672482741, -2.2589963237201114, -0.862099711894989, 1.2702161672482741, -2.2589963237201114, -0.862099711894989, 0.18, 2.2589963237201114, 0.862099711894989, 0.18, 2.2589963237201114, 0.862099711894989, 1.2702161672482741, 2.2589963237201114, -0.862099711894989, 1.2702161672482741, 2.2589963237201114];
    const FLEET_I: [f32; 36] = [0.0, 2.0, 1.0, 0.0, 3.0, 2.0, 4.0, 5.0, 6.0, 4.0, 6.0, 7.0, 0.0, 4.0, 7.0, 0.0, 7.0, 3.0, 1.0, 2.0, 6.0, 1.0, 6.0, 5.0, 3.0, 7.0, 6.0, 3.0, 6.0, 2.0, 0.0, 1.0, 5.0, 0.0, 5.0, 4.0];
    fn register_fleet_traffic(slot: usize) {
        let words = FLEET_V.len() + FLEET_I.len();
        let ptr = drive_traffic_buffer(words);
        let upload = unsafe { std::slice::from_raw_parts_mut(ptr, words) };
        upload[..FLEET_V.len()].copy_from_slice(&FLEET_V);
        upload[FLEET_V.len()..].copy_from_slice(&FLEET_I);
        assert_eq!(drive_traffic_register(slot, FLEET_V.len()), 1);
    }
    #[test]
    fn remote_shape_reuses_exact_player_r35_collider_and_hits_it() {
        flat_long();
        let slot = 63;
        assert_eq!(drive_remote_register(slot), 1, "remote must clone the loaded R35 collider");

        // The remote backstop box must be derived from the same transformed
        // collider mesh, not from a traffic profile or a hand-authored hull.
        DRIVE.with(|s| {
            let s = s.borrow();
            let c = &s.car.as_ref().unwrap().car;
            let mesh = c.colliders.mesh.as_ref().unwrap();
            let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
            for v in &mesh.vertices {
                for axis in 0..3 {
                    let q = v[0] * mesh.matrix.m[0][axis]
                        + v[1] * mesh.matrix.m[1][axis]
                        + v[2] * mesh.matrix.m[2][axis]
                        + mesh.matrix.m[3][axis];
                    lo[axis] = lo[axis].min(q);
                    hi[axis] = hi[axis].max(q);
                }
            }
            let b = s.traffic_box[slot];
            assert!((b.centre[0] - (lo[0] + hi[0]) * 0.5).abs() < 1e-5);
            assert!((b.centre[1] - (lo[2] + hi[2]) * 0.5).abs() < 1e-5);
            assert!((b.half[0] - (hi[0] - lo[0]) * 0.5).abs() < 1e-5);
            assert!((b.half[1] - (hi[2] - lo[2]) * 0.5).abs() < 1e-5);
            assert!((b.y[0] - lo[1]).abs() < 1e-5 && (b.y[1] - hi[1]).abs() < 1e-5);
        });

        let start = player_position();
        for _ in 0..200 { drive_step(1, 0); }
        let moved = player_position();
        let dx = moved.x - start.x;
        let dz = moved.z - start.z;
        let len = (dx * dx + dz * dz).sqrt().max(1e-3);
        let (fx, fz) = (dx / len, dz / len);
        let yaw = fx.atan2(fz);
        let mut remote_x = moved.x + fx * 35.0;
        let mut remote_z = moved.z + fz * 35.0;
        let mut contact_count = 0;
        let mut passed = 0.0f32;
        for step in 0..5000 {
            drive_step(1, 0);
            if step % 5 == 0 {
                drive_traffic_pose(slot, remote_x, start.y, remote_z, yaw + std::f32::consts::PI, 0.0, 0.0);
            }
            let (events, _) = contact_events();
            contact_count += events;
            let p = player_position();
            let along = (p.x - remote_x) * fx + (p.z - remote_z) * fz;
            let lateral = ((p.x - remote_x) * fz - (p.z - remote_z) * fx).abs();
            if along > passed && lateral < 0.7 { passed = along; }
            if along > 2.5 && lateral < 0.7 { break; }
            if along > 8.0 { break; }
            // Move the kinematic R35 forward on the same line, matching a
            // slow remote update stream without using any traffic profile.
            if step % 5 == 4 {
                remote_x += fx * 0.015;
                remote_z += fz * 0.015;
            }
        }
        assert!(contact_count > 0, "player must contact the remote R35 collider");
        assert!(passed < 1.0, "player passed through remote R35 (along={passed})");
    }
    fn player_position() -> Vec3f {
        DRIVE.with(|s| { let s = s.borrow(); let c = &s.car.as_ref().unwrap().car; c.core.get_position(c.body) })
    }
    fn contact_events() -> (u32, f32) {
        DRIVE.with(|s| {
            let s = s.borrow();
            let c = &s.car.as_ref().unwrap().car;
            let mut n = 0; let mut closing = 0.0f32;
            for e in &c.physics_events { if e.kind == 0 && e.ul_param0 == category::REMOTE_CAR { n += 1; closing = closing.max(e.param4) } }
            (n, closing)
        })
    }
    fn run_traffic_collision(traffic_speed: f32, frame_steps: usize) -> (u32, f32, f32, f32) {
        flat_long();
        register_fleet_traffic(0);
        let start = player_position();
        // İleri yönü: kısa süre gaz verip hareketten bul.
        for _ in 0..200 { drive_step(1, 0); }
        let moved = player_position();
        let (fx, fz) = { let dx = moved.x - start.x; let dz = moved.z - start.z; let l = (dx*dx + dz*dz).sqrt().max(1e-3); (dx / l, dz / l) };
        let yaw = fx.atan2(fz);
        let mut car_pos = (moved.x + fx * 45.0, moved.z + fz * 45.0);
        let mut contacts = 0u32; let mut max_closing = 0.0f32; let mut passed = 0.0f32; let mut max_speed = 0.0f32;
        for step in 0..6000 {
            drive_step(1, 0);
            car_pos.0 += fx * traffic_speed * PHYSICS_STEP_TEST;
            car_pos.1 += fz * traffic_speed * PHYSICS_STEP_TEST;
            if step % frame_steps == 0 {
                drive_traffic_pose(0, car_pos.0, 0.0, car_pos.1, yaw + std::f32::consts::PI, 0.0, traffic_speed);
            }
            let (n, closing) = contact_events();
            contacts += n + DRIVE.with(|s| { let mut s = s.borrow_mut(); let k = s.traffic_impacts[0] as u32; s.traffic_impacts.fill(0.0); k }); max_closing = max_closing.max(closing);
            let p = player_position();
            let along = (p.x - car_pos.0) * fx + (p.z - car_pos.1) * fz; // > 0: oyuncu araç merkezini geçti
            let speed = DRIVE.with(|s| s.borrow().car.as_ref().unwrap().car.speed.abs());
            max_speed = max_speed.max(speed);
            let lateral = ((p.x - car_pos.0) * fz - (p.z - car_pos.1) * fx).abs();
            if along > passed && lateral < 0.7 { passed = along; }
            if along > 2.5 && lateral < 0.7 { break; }
            if along > 8.0 { break; }
        }
        eprintln!("traffic {traffic_speed} m/s frame {frame_steps}: contacts {contacts}, closing {max_closing} km/h, max player {max_speed} m/s, deepest along {passed}");
        (contacts, max_closing, passed, max_speed)
    }
    const PHYSICS_STEP_TEST: f32 = 0.003;
    #[test]
    fn fast_player_does_not_pass_through_traffic_body() {
        for (speed, frame) in [(0.0f32, 5usize), (15.0, 5), (15.0, 11), (28.0, 11)] {
            let (contacts, _closing, passed, _) = run_traffic_collision(speed, frame);
            assert!(contacts > 0, "no contact at traffic {speed} m/s, frame {frame}");
            assert!(passed < 1.0, "player passed the traffic car center ({passed} m) at traffic {speed} m/s, frame {frame}");
        }
    }
    #[test]
    fn crash_guard_only_limits_upward_rebound() {
        flat();
        DRIVE.with(|state| {
            let mut s = state.borrow_mut();
            let c = &mut s.car.as_mut().unwrap().car;
            c.physics_events.clear();
            c.core.set_velocity(c.body, &Vec3f::new(10., 30., -8.));
            limit_crash_launch(&mut s);
            let c = &s.car.as_ref().unwrap().car;
            assert_eq!(c.core.get_velocity(c.body).y, 30.);
            s.impact_steps = 2;
            limit_crash_launch(&mut s);
            let c = &mut s.car.as_mut().unwrap().car;
            let v = c.core.get_velocity(c.body);
            assert_eq!((v.x, v.y, v.z), (10., 2.0, -8.));
            c.core.set_velocity(c.body, &Vec3f::new(0., -15., 0.));
            limit_crash_launch(&mut s);
            let c = &s.car.as_ref().unwrap().car;
            assert_eq!(c.core.get_velocity(c.body).y, -15.);
            assert_eq!(s.impact_steps, 0);
        });
    }

    #[test]
    fn free_drive_wall_impacts_do_not_bend_suspensions() {
        flat();
        let mut contacts = 0;
        let mut closing = 0.0f32;
        for i in 0..3000 {
            drive_step(if i < 700 { 1 } else { 9 }, 0);
            DRIVE.with(|s| {
                let s = s.borrow();
                let c = &s.car.as_ref().unwrap().car;
                assert_eq!(c.env.mechanical_damage_rate, 0.0);
                for e in &c.physics_events {
                    if e.kind == 0 {
                        contacts += 1;
                        closing = closing.max(e.param4);
                        if e.param4 >= 20.0 {
                            assert!(s.impact_steps > 0);
                            assert!(c.core.get_velocity(c.body).y <= 2.001);
                        }
                    }
                }
                assert!(c.damage_zone_level.iter().all(|d| *d == 0.0));
                assert!(c.suspensions.iter().all(|x| x.damage_amount() == 0.0));
            });
        }
        eprintln!("wall impact contacts {contacts}, closing {closing} km/h");
        assert!(contacts > 0);
        assert!(closing > 40.0);
    }
}

// Local controls.ini import: retain the browser's W/A/S/D and Q/E mapping;
// only native steering parameters are imported. No mouse/AI-line automation.
fn keyboard_from_bytes(bytes: &[u8]) -> Result<KeyboardCarControl, String> {
    if bytes.is_empty() { return Ok(keyboard()); }
    let ini = crate::input::ini::ControlsIni::from_bytes(bytes);
    for key in ["STEERING_SPEED", "STEERING_OPPOSITE_DIRECTION_SPEED", "STEER_GAIN", "STEER_RESET_SPEED"] {
        if !ini.has_key("KEYBOARD", key) { return Err(format!("controls.ini: [KEYBOARD] {key} eksik")); }
        let v = ini.get_float("KEYBOARD", key);
        if !v.is_finite() || v <= 0.0 || v > 100.0 { return Err(format!("controls.ini: {key} geçersiz")); }
    }
    let mut k = KeyboardCarControl::from_ini(&ini);
    let defaults = keyboard();
    k.keys = defaults.keys;
    k.keys2 = Keys::NONE;
    k.mouse_steering = false;
    k.mouse_accelerator_brake = false;
    k.speed_sensitivity = 1.0;
    Ok(k)
}
#[no_mangle]
pub fn drive_controls_buffer(len: usize) -> *mut u8 {
    if len > 262144 { return std::ptr::null_mut(); }
    DRIVE.with(|s| { let mut s=s.borrow_mut(); s.upload.resize(len.div_ceil(4), 0.0); s.upload.as_mut_ptr() as *mut u8 })
}
#[no_mangle]
pub fn drive_controls_apply(len: usize) -> i32 {
    DRIVE.with(|s| {
        let mut s=s.borrow_mut();
        if len > s.upload.len()*4 { return 1; }
        let bytes=unsafe {std::slice::from_raw_parts(s.upload.as_ptr() as *const u8,len)}.to_vec();
        match keyboard_from_bytes(&bytes) {
            Ok(mut k) => {k.line=s.ai_spline.clone();s.keyboard=k;s.controls_file=bytes; 0},
            Err(e) => {crate::STATE.with(|s|s.borrow_mut().error=e); 1}
        }
    })
}

/// Buffer for the source track's Assetto Corsa `ai/fast_lane.ai` file.
#[no_mangle]
pub fn drive_ai_line_buffer(len: usize) -> *mut u8 {
    if len == 0 || len > 8 * 1024 * 1024 { return std::ptr::null_mut(); }
    DRIVE.with(|s| {
        let mut s = s.borrow_mut();
        s.ai_line_bytes.resize(len, 0);
        s.ai_line_bytes.as_mut_ptr()
    })
}

/// Parse the original AC AI file and attach its native spline to AC keyboard steering.
/// The points stay in source coordinates; steering samples the car position in that frame.
#[no_mangle]
pub fn drive_ai_line_apply(len: usize, anchor_x: f32, anchor_y: f32, anchor_z: f32) -> i32 {
    DRIVE.with(|s| {
        let mut s = s.borrow_mut();
        if len == 0 || len != s.ai_line_bytes.len()
            || ![anchor_x, anchor_y, anchor_z].iter().all(|v| v.is_finite())
        { return 1; }
        let line = match AiSpline::parse_fast(&s.ai_line_bytes) {
            Ok(line) if line.spline.points_count() >= 3 => Arc::new(line.spline),
            Ok(_) => return 2,
            Err(error) => {
                crate::STATE.with(|state| state.borrow_mut().error = format!("SRP fast_lane.ai: {error}"));
                return 3;
            }
        };
        s.ai_anchor = [anchor_x, anchor_y, anchor_z];
        s.ai_spline = Some(line.clone());
        s.keyboard.line = Some(line);
        0
    })
}
// Read-only diagnostics, separate from the graphics frame.
// 0..8 environment, 10..20 keyboard tuning, 30..49 wheel groups of five.
#[no_mangle]
pub fn drive_condition(index: u32) -> f32 {
    DRIVE.with(|s| {
        let s=s.borrow();
        if (10..21).contains(&index) { return s.keyboard.tuning()[(index-10) as usize]; }
        let Some(c)=s.car.as_ref() else {return f32::NAN};
        let car=&c.car;
        match index {
            0=>car.env.ambient_temperature, 1=>car.env.road_temperature,
            2=>car.env.dynamic_grip_level, 3=>car.env.mechanical_damage_rate,
            4=>car.env.fuel_consumption_rate, 5=>car.env.tyre_consumption_rate,
            6=>if car.env.allow_tyre_blankets {1.0}else{0.0},
            7=>car.fuel as f32, 8=>s.compound as f32,
            30..=49=> {let t=&car.tyres[((index-30)/5) as usize]; match (index-30)%5 {
                0=>t.current_compound_index as f32,1=>t.status.pressure_static,
                2=>t.status.pressure_dynamic,3=>t.thermal_model.core_temp,
                _=>t.thermal_model.get_avg_surface_temp()
            }},
            _=>f32::NAN
        }
    })
}

// Takes effect at the next spawn; changing live tyre temperatures would hide history.
#[no_mangle]
pub fn drive_session_config(air:f32, road:f32, grip:f32, blankets:i32) -> i32 {
    if !air.is_finite() || !road.is_finite() || !grip.is_finite() ||
        !(-20.0..=60.0).contains(&air) || !(-20.0..=90.0).contains(&road) || !(0.5..=1.0).contains(&grip) {return 1}
    DRIVE.with(|s|s.borrow_mut().session_conditions=[air,road,grip,if blankets!=0 {1.0}else{0.0}]);0
}

#[cfg(feature="read-audit")]
pub fn drive_setup_items() -> Vec<(String,f32,String)> {
    DRIVE.with(|s|s.borrow().car.as_ref().unwrap().car.setup_manager.items.iter().map(|i|(i.name.clone(),i.new_value,i.units.clone())).collect())
}

#[no_mangle]
pub fn drive_session_pressure(wheel:usize, psi:f32) -> i32 {
    if wheel>=4 || !psi.is_finite() || !(10.0..=60.0).contains(&psi) {return 1}
    DRIVE.with(|s|s.borrow_mut().session_pressures[wheel]=psi);0
}
