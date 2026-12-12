// SPDX-License-Identifier: GPL-3.0-or-later
// Isolated probe: unchanged rustyAC algorithms and the user's exact plaintext data.
pub mod driving;
pub mod input;
mod crt {
    pub use rustyac_physics::math::expf;
    #[cfg(test)]
    pub fn is_msvcr120() -> bool {
        rustyac_physics::math::backend() != rustyac_physics::math::Backend::Std
    }
}
use rustyac_content::vfs::{self, MemFs};
use rustyac_physics::{
    car::replay::{snapshot, Ground},
    car::{ChassisEnvironment, ScriptedDevice, VanillaCar},
    vecmath::Vec3f,
};
use std::{cell::RefCell, path::Path, sync::Arc};
#[derive(Default)]
struct State {
    car: Option<VanillaCar<ScriptedDevice>>,
    time: f64,
    frame: [f32; 32],
    error: String,
}
thread_local! {static STATE:RefCell<State>=RefCell::new(State::default());}
thread_local! {static CAR_PACK:RefCell<Vec<u8>>=const { RefCell::new(Vec::new()) };}
#[no_mangle]
pub fn drive_car_pack_buffer(len: usize) -> *mut u8 {
    CAR_PACK.with(|p| { let mut p=p.borrow_mut(); p.clear(); p.resize(len, 0); p.as_mut_ptr() })
}
#[no_mangle]
pub fn drive_car_pack_apply(len: usize) -> i32 {
    CAR_PACK.with(|p| {
        let p=p.borrow();
        if p.len()!=len || p.len()<8 || &p[..4]!=b"ACCP" { return 1; }
        let mut at=4usize;
        let count=u32::from_le_bytes(p[at..at+4].try_into().unwrap()) as usize; at+=4;
        for _ in 0..count {
            if at+6>p.len(){return 2;}
            let nl=u16::from_le_bytes(p[at..at+2].try_into().unwrap()) as usize; at+=2;
            let dl=u32::from_le_bytes(p[at..at+4].try_into().unwrap()) as usize; at+=4;
            if at+nl+dl>p.len(){return 2;}
            at+=nl+dl;
        }
        if at!=p.len(){return 2;}
        0
    })
}
pub fn initialize() -> Result<(), String> {
    let bytes = CAR_PACK.with(|p| if p.borrow().is_empty() { None } else { Some(p.borrow().clone()) });
    let fallback=include_bytes!("../default-car-physics.pack");
    let bytes: &[u8]=bytes.as_deref().unwrap_or(fallback);
    let fs = Arc::new(MemFs::new());
    let mut at = 4;
    let count = u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    at += 4;
    for _ in 0..count {
        let nl = u16::from_le_bytes(bytes[at..at + 2].try_into().unwrap()) as usize;
        at += 2;
        let dl = u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
        at += 4;
        let name = std::str::from_utf8(&bytes[at..at + nl]).unwrap();
        at += nl;
        let target=if name=="collider.kn5" { "/content/cars/car/collider.kn5".to_string() } else { format!("/car/data/{name}") };
        fs.insert(&target, Arc::from(&bytes[at..at + dl]));
        at += dl;
    }
    if CAR_PACK.with(|p|p.borrow().is_empty()) { fs.insert("/content/cars/car/collider.kn5", Arc::from(include_bytes!("../default-car-collider.kn5").as_slice())); }
    vfs::mount(Some(fs));
    let mut car = VanillaCar::new(
        Path::new("/car/data"),
        ChassisEnvironment::default(),
        Box::new(Ground::Flat),
        1,
        60000.0,
        ScriptedDevice::default(),
    )?;
    car.car.autoclutch.use_auto_on_start = true;
    car.car.autoclutch.use_auto_on_change = true;
    car.car.auto_shifter.is_active = true;
    car.car.force_rotation(&Vec3f::new(0.0, 0.0, -1.0));
    car.car.force_position(&Vec3f::new(0.0, 0.0, 0.0));
    car.car.session_start()?;
    car.car.trace = Some(Default::default());
    STATE.with(|s| {
        *s.borrow_mut() = State {
            car: Some(car),
            time: 60000.0,
            ..State::default()
        }
    });
    Ok(())
}
#[no_mangle]
pub fn bridge_init() -> i32 {
    match initialize() {
        Ok(()) => 0,
        Err(e) => {
            STATE.with(|s| s.borrow_mut().error = e);
            1
        }
    }
}
#[no_mangle]
pub fn bridge_error_ptr() -> *const u8 {
    STATE.with(|s| s.borrow().error.as_ptr())
}
#[no_mangle]
pub fn bridge_error_len() -> usize {
    STATE.with(|s| s.borrow().error.len())
}
#[no_mangle]
pub fn bridge_step(gas: f32, brake: f32, steer: f32, handbrake: f32) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.time += 3.0;
        let time = s.time;
        let car = s.car.as_mut().unwrap();
        car.device.controls.gas = gas;
        car.device.controls.brake = brake;
        car.device.controls.steer = steer;
        car.device.controls.hand_brake = handbrake;
        car.step(0.003, time);
        let p = car.car.core.get_position(car.car.body);
        let v = car.car.core.get_local_velocity(car.car.body);
        let m = car.car.core.get_world_matrix(car.car.body);
        let d = car.car.drivetrain.as_ref().unwrap();
        let mut f = [0f32; 32];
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
        f[24] = car.car.controls.steer;
        f[25] = car.car.speed;
        f[26] = car.car.tyres.len() as f32;
        s.frame = f;
    });
}
#[no_mangle]
pub fn bridge_state_ptr() -> *const f32 {
    STATE.with(|s| s.borrow().frame.as_ptr())
}
pub fn frame() -> [f32; 32] {
    STATE.with(|s| s.borrow().frame)
}
fn hash() -> u64 {
    STATE.with(|s| {
        let s = s.borrow();
        let car = s.car.as_ref().unwrap();
        let mut h = 0xcbf29ce484222325u64;
        for word in snapshot(&car.car) {
            for b in word.to_le_bytes() {
                h ^= b as u64;
                h = h.wrapping_mul(0x100000001b3)
            }
        }
        h
    })
}
#[no_mangle]
pub fn bridge_hash_lo() -> u32 {
    hash() as u32
}
#[no_mangle]
pub fn bridge_hash_hi() -> u32 {
    (hash() >> 32) as u32
}
