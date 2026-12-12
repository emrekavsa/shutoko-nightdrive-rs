// SPDX-License-Identifier: GPL-3.0-or-later
//! Steering model adapted from Dmitrii Alekseev's Gamepad Force 0.92 (CSP).
use super::keyboard::SteeringSteps;
use rustyac_physics::car::RollingChassis;

const DT: f32 = 0.003;

#[derive(Clone, Copy)]
pub struct RaceTuning {
    pub return_speed: f32,
    pub reversal_speed: f32,
    pub force: f32,
    pub damping: f32,
    pub feedback: f32,
    pub feedback_same: f32,
    pub feedback_opposite: f32,
    pub feedback_gamma: f32,
    pub lock_retention: f32,
    pub high_speed_authority: f32,
    pub steering_range: f32,
    /// CSP betiği her render karesinde çalışır; sönüm sabitleri çağrı başınadır. Tarayıcıdaki kare süresi (s).
    pub script_dt: f32,
}

impl Default for RaceTuning {
    fn default() -> Self {
        Self {
            return_speed: 1.0,
            reversal_speed: 1.0,
            force: 1.0,
            damping: 0.988,
            feedback: 1.0,
            feedback_same: 0.5,
            feedback_opposite: 1.0,
            feedback_gamma: 1.0,
            lock_retention: 0.8,
            high_speed_authority: 0.12,
            steering_range: 0.88,
            script_dt: 1.0 / 60.0,
        }
    }
}

/// CSP `joypad-assist/gamepad_force/modes/race.lua`, ported line by line.
/// The script runs once per render frame with a variable `dt` and its fade
/// constants are per call, so the reference rate here is 60 Hz; the physics
/// loop (333 Hz) only holds the last result between calls.
/// Motorun yerel x ekseni AGA'nın (sağ = +) tersi mi.
const X_SIGN: f32 = -1.0;

fn sign(v: f32) -> f32 {
    if v > 0.0 { 1.0 } else if v < 0.0 { -1.0 } else { 0.0 }
}

#[derive(Default)]
pub struct GamepadForce {
    active: bool,
    virtual_steer: f32,
    angle: f32,
    velocity: f32,
    output: f32,
    // Komut 60 Hz'te hesaplanır; fizik 333 Hz'te çalışır. Çıkış iki komut arasında doğrusal geçer ki direksiyon basamak basamak gitmesin (2026-12-10).
    previous_output: f32,
    target_output: f32,
    clock: f32,
    aga: Aga,
}

/// Advanced Gamepad Assist 1.5.5 (assist.lua) girişi, sadeleştirilmiş. Yalnız direksiyon çekirdeği:
/// yumuşatılmış çubuk, ön lastik kayma açısına göre direksiyon sınırı, arka aks hızına göre kendiliğinden toparlama.
#[derive(Default)]
struct Aga {
    steer: f32,
    abs_steer: f32,
    self_steer: f32,
    limit: f32,
    counter: f32,
    target_slip: f32,
    limit_init: bool,
}

/// AGALib.SmoothTowards:get
fn smooth_towards(state: &mut f32, rate: f32, linearity: f32, range: f32, target: f32, dt: f32) -> f32 {
    let lin2 = linearity * linearity;
    let r = rate / (1.0 - (1.0 / (lin2 + 1.0 / 0.75))) * 0.5;
    let diff = (target - *state) / range;
    let adjusted = (diff.abs() * (1.0 - lin2) + lin2) * r;
    *state += sign(diff) * diff.abs().min(dt * adjusted) * range;
    *state
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn inv_sat(a: f32, b: f32, v: f32) -> f32 {
    if (b - a).abs() < 1e-9 { 0.0 } else { ((v - a) / (b - a)).clamp(0.0, 1.0) }
}

fn clamp_eased(val: f32, min: f32, max: f32, window: f32) -> f32 {
    let half = window * (max - min) * 0.5;
    let (min_low, min_high, max_low, max_high) = (min - half, min + half, max - half, max + half);
    if val < min_low {
        min
    } else if val < min_high {
        let t = (val - min_low) / (2.0 * half).max(1e-9);
        min + half * t * t
    } else if val <= max_low {
        val
    } else if val <= max_high {
        let t = (max_high - val) / (2.0 * half).max(1e-9);
        max - half * t * t
    } else {
        max
    }
}

impl GamepadForce {
    /// assist.lua `processInitialInput` + `calcCorrectedSteering`, ham çubuktan -1..1 direksiyon.
    fn aga_step(&mut self, car: &RollingChassis, stick: f32, tuning: [f32; 3], dt: f32) -> f32 {
        use rustyac_physics::vecmath::Vec3f;
        let lock_deg = if car.steer_ratio != 0.0 { (car.steer_lock / car.steer_ratio).abs().max(5.0) } else { 30.0 };
        let wheelbase = (car.suspensions[0].get_base_position().z - car.suspensions[2].get_base_position().z).abs().max(1.0);
        let wheelbase_factor = wheelbase / 2.6;
        let front_z = car.suspensions[0].get_base_position().z;
        let rear_z = car.suspensions[2].get_base_position().z;
        let v = car.core.get_local_velocity(car.body);
        let fv = car.core.get_local_point_velocity(car.body, &Vec3f::new(0.0, 0.0, front_z));
        let rv = car.core.get_local_point_velocity(car.body, &Vec3f::new(0.0, 0.0, rear_z));
        let w = car.core.get_local_angular_velocity(car.body);
        let finite = |x: f32| if x.is_finite() { x } else { 0.0 };
        let h_len = (v.x * v.x + v.z * v.z).sqrt();
        let f_len = (fv.x * fv.x + fv.z * fv.z).sqrt();
        let f_angle = finite(X_SIGN * fv.x.atan2(fv.z.abs()).to_degrees());
        let r_angle = finite(X_SIGN * rv.x.atan2(rv.z.abs()).to_degrees());
        let travel = finite(v.x.atan2(v.z).to_degrees());

        // Hedef ön kayma açısı: tepe kayma, anlık |kayma| / nd_slip ölçümünden öğrenilir (AGA CarPerformanceData).
        let slip_deg = (car.tyres[0].status.slip_angle_rad.abs() + car.tyres[1].status.slip_angle_rad.abs()) * 0.5 * 57.29578;
        let nd = ((car.tyres[0].status.nd_slip + car.tyres[1].status.nd_slip) * 0.5).max(0.05);
        if !self.aga.limit_init {
            self.aga.target_slip = 8.0;
        }
        if nd > 0.3 && slip_deg.is_finite() {
            let ideal = (slip_deg / nd).clamp(4.0, 14.0);
            self.aga.target_slip += (ideal - self.aga.target_slip) * (dt * 1.5).min(1.0);
        }

        // Çubuk yumuşatma.
        let rate_mult = (tuning[0] * 2.5).clamp(0.05, 5.0);
        let raw = stick.clamp(-1.0, 1.0);
        let mut centring = 1.0;
        if rate_mult > 0.0 && rate_mult < 0.5 {
            let st = self.aga.steer;
            if (raw.abs() < st.abs() && sign(raw) == sign(st)) || sign(raw) != sign(st) {
                centring = (rate_mult * 0.5 + 0.25) / rate_mult;
            }
        }
        let initial = smooth_towards(&mut self.aga.steer, 7.0 * rate_mult * centring, 0.13, 2.0, raw, dt);
        let abs_initial = smooth_towards(&mut self.aga.abs_steer, 7.0 * rate_mult * centring, 0.13, 2.0, raw.abs(), dt);

        let assist_fade = inv_sat(2.0 * wheelbase_factor, 6.0 * wheelbase_factor, f_len);
        let mid_fade = inv_sat(10.0 * wheelbase_factor, 20.0 * wheelbase_factor, h_len);
        let input_sign = sign(initial);

        // Kendiliğinden direksiyon (self-steer) ve sönüm.
        let (self_resp, damping_str, max_self, counter_resp, max_reduction, target_slip_mult) = (0.37f32, 0.37f32, 90.0f32, 0.2f32, 5.0f32, 0.95f32);
        let exponent = 1.0 + (1.0 - (10.0 * (self_resp * 0.9 + 0.1)).log10());
        let base = sign(-r_angle) * (-r_angle / 72.0).clamp(-1.0, 1.0).abs().powf(exponent) * 72.0 / lock_deg;
        let cap = (max_self / lock_deg).clamp(0.0, 1.0);
        let damping = X_SIGN * w.y * damping_str * 0.15 * (30.0 / lock_deg);
        let cap_t = (4.0 / (2.0 * cap).max(1e-6)).min(1.0);
        let raw_self = clamp_eased(base, -cap, cap, cap_t) + damping;
        let sm = smooth_towards(&mut self.aga.self_steer, 7.0, 0.13, 2.0, raw_self, dt);
        let self_force = sm.clamp(-2.0, 2.0) * assist_fade;

        // Direksiyon sınırı.
        let final_slip = self.aga.target_slip * target_slip_mult;
        let max_red = lerp(final_slip * 0.4, final_slip * 0.75, (max_reduction / 10.0f32).clamp(0.0, 1.0));
        let sub_limit = max_red;
        let clamped_f = clamp_eased(input_sign * f_angle, -lock_deg - 15.0, sub_limit, (sub_limit * 0.4) / (lock_deg + 15.0 + sub_limit));
        let counter_steering = input_sign != sign(if rv.x == 0.0 { 1e-9 } else { X_SIGN * rv.x }) && initial.abs() > 1e-6;
        let raw_counter = if counter_steering {
            clamp_eased(inv_sat(4.5, 10.0, r_angle.abs()), 0.0, 1.0, 0.6)
        } else {
            0.0
        };
        let return_rate = lerp(0.8, 0.3, inv_sat(2.0, 10.0, (f_angle - r_angle).abs()));
        let mult = if raw_counter < self.aga.counter { return_rate } else { 1.0 };
        let counter = smooth_towards(&mut self.aga.counter, 12.0 * mult, 1.0, 1.0, raw_counter, dt) * mid_fade;
        let anti = abs_initial * -self_force;
        let target_inward = final_slip - clamped_f;
        let counter_mult = lerp(inv_sat(0.0, 30.0, -input_sign * r_angle) * (1.0 / 3.0) + (2.0 / 3.0), 1.0, counter_resp);
        let target_counter = final_slip * (counter_resp * counter_mult * 0.7 + 0.1) - input_sign * r_angle;
        let target_angle = lerp(target_inward.clamp(0.0, lock_deg), target_counter.clamp(0.0, lock_deg), counter);
        let not_forward = (travel * 2.0 / 3.0).to_radians().clamp(-1.5707964, 1.5707964).sin().powi(16);
        if !self.aga.limit_init {
            self.aga.limit = 32.0;
            self.aga.limit_init = true;
        }
        let smooth_limit = smooth_towards(&mut self.aga.limit, 11.0, 0.01, 32.0, target_angle, dt);
        let limit = lerp(smooth_limit / lock_deg, 1.0, not_forward).clamp(0.0, 1.0);
        let out = initial * limit + self_force + anti;
        if out.is_finite() { out.clamp(-1.0, 1.0) } else { 0.0 }
    }
}

impl GamepadForce {
    pub fn take_steering(&mut self, position: f32) -> Option<f32> {
        if !self.active {
            return None;
        }
        *self = Self::default();
        Some(position)
    }

    pub fn steer(
        &mut self,
        car: &RollingChassis,
        stick: f32,
        tuning: [f32; 3],
        race: RaceTuning,
        _keyboard: SteeringSteps,
    ) -> f32 {
        let script_dt = race.script_dt.clamp(1.0 / 240.0, 1.0 / 30.0);
        if !self.active {
            self.active = true;
            self.angle = car.controls.steer;
            self.output = self.angle;
            self.previous_output = self.angle;
            self.target_output = self.angle;
            self.clock = script_dt; // run the script on the first step
        }
        self.clock += DT;
        if self.clock < script_dt {
            let blend = (self.clock / script_dt).clamp(0.0, 1.0);
            return self.previous_output + (self.target_output - self.previous_output) * blend;
        }
        self.clock -= script_dt;
        let dt = script_dt;
        if race.reversal_speed >= 1.5 {
            // Advanced Gamepad Assist modu (deneysel, ?aga).
            self.angle = self.aga_step(car, stick, tuning, dt);
            self.velocity = 0.0;
            self.previous_output = self.target_output;
            self.target_output = self.angle;
            self.output = self.previous_output;
            return self.output;
        }
        let speed_kmh = car.speed.abs() * 3.6;
        let local_x = car.core.get_local_velocity(car.body).x;
        let [steering_speed, steering_filter, speed_sensitivity] = tuning;

        // CSP race.lua (varsayılan): sanal çubuk.
        let steer_sens = steering_speed * 150.0 + 4.0;
        let stick_speed = 70.0 / (steering_filter * 8.0 + 1.0);
        let new_stick = stick * (steer_sens * 0.1);
        let delta = new_stick - self.virtual_steer;
        self.virtual_steer += (stick_speed * dt).min(delta.abs()) * sign(delta);

        let speed_force = 0.04 * race.feedback * (((local_x.abs() / 3.0).powi(2) / 10.0) + 1.0);
        let mut ffb = car.last_ff_final();
        if !ffb.is_finite() {
            ffb = 0.0;
        }
        let mut ffb_force = -ffb.clamp(-1.0, 1.0) * speed_force;
        let position_mult = if sign(self.angle) == sign(ffb_force) {
            race.feedback_same
        } else {
            race.feedback_opposite
        };
        let mix = self.angle.abs().powf(race.feedback_gamma);
        ffb_force *= 1.0 + (position_mult - 1.0) * mix;
        let force = self.virtual_steer + ffb_force;

        let mut force_factor = 14.0 * race.force;
        force_factor /= 1.0 + (speed_kmh / (60.0 + 100.0 * speed_sensitivity)).powf(1.5);
        let force = force / (1.0 + force.abs());

        let mut fade = race.damping
            + (new_stick.abs() * 0.0025)
                * (1.0 + car.acc_g.x.abs().powf(1.5) / 3.0)
                * (1.0 + (local_x.abs() / 4.0).powi(2) / 10.0);
        fade += 0.004 / (1.0 + (speed_kmh / (30.0 + 40.0 * speed_sensitivity)).powi(2));
        fade /= 1.0 + (speed_kmh / (60.0 + 80.0 * speed_sensitivity)).powf(0.3) / 700.0;
        if fade > 0.998 {
            fade = 0.998;
        }
        self.velocity = self.velocity * fade + force_factor * force * dt;
        self.angle = self.angle * fade + self.velocity * dt;
        if self.angle < -1.0 || self.angle > 1.0 {
            self.velocity *= 0.8;
        }
        self.previous_output = self.target_output;
        self.target_output = self.angle.clamp(-1.0, 1.0);
        self.output = self.previous_output;
        self.output
    }
}
