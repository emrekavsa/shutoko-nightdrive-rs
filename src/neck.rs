use glam::{Mat3, Quat, Vec3};

/// Exact 1-to-1 port of `/Users/emrekavsa/Projects/shutoko-nightdrive/src/neck-basic.js`
/// + `src/neck-preset.js` (CSP BASIC Neck FX / BLOOB Standard preset).
/// Steering yaw is intentionally disabled (`ALIGN_STEERING = 0.0`, rule S029).

const SLOW_GAIN: [f32; 3] = [-0.12, 0.3, 0.4];
const SLOW_SPEED: [f32; 3] = [2.0, 3.5, 2.5];
const FAST_MULT: [f32; 3] = [0.05, -0.15, -0.1];
const FAST_FADE: f32 = 0.82;
const LIMIT_BASE: [f32; 3] = [0.1, 0.1, 0.1];

const ALIGN_VELOCITY: f32 = 0.25;
const ALIGN_STEERING: f32 = 0.0; // Rule S029: direksiyonla kafa dönmesi kapalı
const VELOCITY_FULL_SPEED: f32 = 40.0 / 3.6;
const VELOCITY_FILTER: f32 = 5.0;
const VELOCITY_TILT_MIX: f32 = 0.1;
const STEERING_TILT_MIX: f32 = 0.4;
const VERTICAL_AXIS_SPEED: f32 = 5.0;
const HORIZON_LOCK: f32 = 0.3;
const VELOCITY_THRESHOLD_MIN: f32 = -0.99;
const VELOCITY_THRESHOLD_MAX: f32 = -0.8;
const HORIZON_FAST_FADE: f32 = 0.98;

const ALIGN_VELOCITY_TILT_INVERSE: bool = true;
const ALIGN_STEERING_TILT_INVERSE: bool = true;
const G_TILT_Z: f32 = 0.25;
const G_TILT_X: f32 = -0.65;

const SHAKE_MUL_DEFAULT: f32 = 3.5;

fn sat(x: f32) -> f32 {
    x.clamp(0.0, 1.0)
}

fn norm(v: Vec3) -> Vec3 {
    let l = v.length();
    if l > 1e-12 { v / l } else { v }
}

fn rotate_axis(v: Vec3, k: Vec3, angle: f32) -> Vec3 {
    let c = angle.cos();
    let s = angle.sin();
    let kv = k.cross(v);
    let kd = k.dot(v) * (1.0 - c);
    v * c + kv * s + k * kd
}

fn to_world(v: Vec3, pitch: f32, roll: f32) -> Vec3 {
    let (cr, sr) = (roll.cos(), roll.sin());
    let (cp, sp) = (pitch.cos(), pitch.sin());
    let x = v.x * cr - v.y * sr;
    let y = v.x * sr + v.y * cr;
    let z = v.z;
    Vec3::new(x, y * cp - z * sp, y * sp + z * cp)
}

fn to_local(v: Vec3, pitch: f32, roll: f32) -> Vec3 {
    let (cr, sr) = (roll.cos(), roll.sin());
    let (cp, sp) = (pitch.cos(), pitch.sin());
    let y = v.y * cp + v.z * sp;
    let z = -v.y * sp + v.z * cp;
    Vec3::new(v.x * cr + y * sr, -v.x * sr + y * cr, z)
}

fn fast_filter(value: f32, target: f32, fade: f32, dt: f32) -> f32 {
    let k = if fade <= 0.0 || dt >= 1.0 {
        1.0
    } else {
        sat((1.0 - fade) * 15.0 * dt)
    };
    let keep = (1.0 - k).powi(4);
    value + (target - value) * (1.0 - keep)
}

pub struct NeckFx {
    pub enabled: bool,
    pub gain: f32,
    slow: [f32; 3],
    fast: [f32; 3],
    tilt_x: f32,
    tilt_z: f32,
    up: Option<Vec3>,
    normal: Vec3,
    vel: Vec3,
    offset: [f32; 3],
}

impl NeckFx {
    pub fn new() -> Self {
        Self {
            enabled: true,
            gain: 1.0,
            slow: [0.0; 3],
            fast: [0.0; 3],
            tilt_x: 0.0,
            tilt_z: 0.0,
            up: None,
            normal: Vec3::Y,
            vel: Vec3::ZERO,
            offset: [0.0; 3],
        }
    }

    /// Exact port of `stepBasicNeck(state, p, bodyPitch, bodyRoll, dt, base, gain)`.
    /// Returns `(local_eye_pos, local_quat)` in car-rig local space.
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        dt: f32,
        acc_g: [f32; 3],
        steer_norm: f32,
        speed: f32,
        side_speed: f32,
        local_vertical_speed: f32,
        body_pitch: f32,
        body_roll: f32,
        base_eye: Vec3,
        base_pitch: f32,
        shake_mul: f32,
    ) -> (Vec3, Quat) {
        if !self.enabled {
            let q = Quat::from_rotation_x(base_pitch);
            return (base_eye, q);
        }
        let gain = self.gain;
        let car_mult = (if shake_mul.is_finite() { shake_mul } else { SHAKE_MUL_DEFAULT } * 0.2857142984867096).clamp(0.0, 2.0);
        let pose_up_l = Vec3::new(0.0, base_pitch.cos(), base_pitch.sin());
        let pose_look_l = Vec3::new(0.0, base_pitch.sin(), -base_pitch.cos());
        let pose_up = to_world(pose_up_l, body_pitch, body_roll);
        if self.up.is_none() {
            self.up = Some(pose_up);
        }

        if dt > 0.0 {
            self.tilt_x = self.slow[0];
            self.tilt_z = self.slow[2];
            let limit = [
                LIMIT_BASE[0] * car_mult,
                LIMIT_BASE[1] * car_mult,
                LIMIT_BASE[2] * car_mult,
            ];
            for i in 0..3 {
                let felt = -acc_g[i];
                let slow_blend = (SLOW_SPEED[i] * dt).clamp(0.0, 1.0);
                self.slow[i] += (felt * SLOW_GAIN[i] * car_mult - self.slow[i]) * slow_blend;
                self.fast[i] = fast_filter(self.fast[i], felt * FAST_MULT[i] * -0.1, FAST_FADE, dt);
                self.offset[i] = self.slow[i] + self.fast[i];
            }
            let norm_off = (
                (self.offset[0] / limit[0].max(0.0001)).powi(2)
                + (self.offset[1] / limit[1].max(0.0001)).powi(2)
                + (self.offset[2] / limit[2].max(0.0001)).powi(2)
            ).sqrt();
            let off_mag = (self.offset[0].powi(2) + self.offset[1].powi(2) + self.offset[2].powi(2)).sqrt();
            let limit_scale = if off_mag > 0.0001 { 1.0 / (1.0 + norm_off) } else { 0.0 };
            for i in 0..3 {
                self.offset[i] *= limit_scale;
            }
            let cur_up = self.up.unwrap();
            self.up = Some(cur_up.lerp(pose_up, sat(dt * VERTICAL_AXIS_SPEED)));
            self.normal = norm(Vec3::new(
                fast_filter(self.normal.x, 0.0, HORIZON_FAST_FADE, dt),
                fast_filter(self.normal.y, 1.0, HORIZON_FAST_FADE, dt),
                fast_filter(self.normal.z, 0.0, HORIZON_FAST_FADE, dt),
            ));
        }

        let mut up = self.up.unwrap();
        if HORIZON_LOCK > 0.0 {
            up = norm(up.lerp(self.normal, HORIZON_LOCK));
        }
        up = norm(up.lerp(pose_up, 0.75 * sat((0.95 - pose_up.dot(up)) / 0.45)));
        let mut look = to_world(pose_look_l, body_pitch, body_roll);
        look = norm(look - up * look.dot(up));

        let speed_fade = 1.0f32;
        let mut roll = 0.0f32;

        if ALIGN_STEERING != 0.0 {
            let steer_right = -steer_norm;
            let x = speed_fade * steer_right * (std::f32::consts::FRAC_PI_4) * ALIGN_STEERING;
            look = norm(rotate_axis(look, up, -(1.0 - STEERING_TILT_MIX) * x));
            roll += x * STEERING_TILT_MIX * if ALIGN_STEERING_TILT_INVERSE { -1.0 } else { 1.0 };
        }

        if ALIGN_VELOCITY != 0.0 {
            let v_w = to_world(Vec3::new(-side_speed, local_vertical_speed, -speed), body_pitch, body_roll);
            let mag0 = v_w.length();
            let v_hat = if mag0 * mag0 > 1.0 { v_w / mag0 } else { v_w };
            let forward_fade = sat((look.dot(v_hat) - VELOCITY_THRESHOLD_MIN) / (VELOCITY_THRESHOLD_MAX - VELOCITY_THRESHOLD_MIN));
            if dt > 0.0 {
                self.vel = self.vel.lerp(v_w * forward_fade, sat(dt * VELOCITY_FILTER));
            }
            let mag = self.vel.length().max(0.001);
            let amount = (mag / VELOCITY_FULL_SPEED.max(mag)) * speed_fade * ALIGN_VELOCITY;
            let dir = self.vel / mag;
            let angle = look.cross(dir).dot(up).atan2(dir.dot(look));
            let sign = if ALIGN_VELOCITY_TILT_INVERSE { 1.0 } else { -1.0 };
            roll += (angle * sign - roll) * (VELOCITY_TILT_MIX * amount);
            look = norm(look + dir * ((1.0 - VELOCITY_TILT_MIX) * amount));
        }

        // G tilt (BLOOB signed gains)
        look = norm(look + up * (-self.tilt_z * G_TILT_Z * gain));
        let mut right = norm(look.cross(up));
        up = norm(up + right * (self.tilt_x * G_TILT_X * gain));

        if roll != 0.0 {
            up = norm(rotate_axis(up, look, -roll));
        }
        right = norm(look.cross(up));
        up = right.cross(look);

        let look_l = to_local(look, body_pitch, body_roll);
        let right_l = to_local(right, body_pitch, body_roll);
        let up_l = to_local(up, body_pitch, body_roll);
        let rot = Mat3::from_cols(right_l, up_l, -look_l);
        let quat = Quat::from_mat3(&rot);

        let eye = Vec3::new(
            base_eye.x + self.offset[0] * gain + roll * 0.25 * gain,
            base_eye.y + self.offset[1] * gain,
            base_eye.z - self.offset[2] * gain,
        );
        (eye, quat)
    }
}
