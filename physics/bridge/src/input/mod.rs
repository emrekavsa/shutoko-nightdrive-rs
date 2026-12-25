// SPDX-License-Identifier: GPL-3.0-or-later
// Interfaces from rustyAC, same pinned revision.
pub(crate) mod gamepad_force;
pub(crate) mod pad_steer;
pub mod keyboard;
pub mod ini;
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Extra {
    pub brake_balance_up: bool,
    pub brake_balance_dn: bool,
    pub abs_up: bool,
    pub abs_dn: bool,
    pub tc_up: bool,
    pub tc_dn: bool,
    /// The cockpit buttons of the engine brake and the hybrid system (`CarControls`
    /// `engineBrakeUp` ... `MGUHMode`): levels; the game's main thread acts on the press.
    pub engine_brake_up: bool,
    pub engine_brake_dn: bool,
    pub mguk_delivery_up: bool,
    pub mguk_delivery_dn: bool,
    pub mguk_recovery_up: bool,
    pub mguk_recovery_dn: bool,
    pub mguh_mode: bool,
    /// Not AC's: the driver presses the clutch himself (a button, a key, a pedal), so the
    /// automatic clutch aid must stand back for this step.
    pub clutch_pressed: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CarProbe {
    /// `status.ndSlip` of the left and right driven tyre (slip over the slip at peak grip).
    pub driven_left_slip: f32,
    pub driven_right_slip: f32,
    /// `RaceEngineer::getOptimalBrake`: the pedal at which the first axle reaches its grip.
    pub optimal_brake: f32,
    /// Where the car is and how it points (the body's position, forward and left axes), its
    /// place along the track's AI line after the last step (-1: not known) and beside it, the
    /// front wheels' angle at full lock (rad) and the wheelbase (m): what a driver sees.
    pub position: [f32; 3],
    pub forward: [f32; 3],
    pub left: [f32; 3],
    pub npos: f32,
    pub offset: f32,
    pub max_wheel_angle: f32,
    pub wheelbase: f32,
}

impl CarProbe {
    /// Reads the car; changes nothing in it.
    pub fn capture(car: &mut rustyac_physics::car::RollingChassis) -> CarProbe {
        // `RaceEngineer::getLeftDrivenTyre` / `getRightDrivenTyre`: the front pair of a
        // front-wheel-drive car, else the rear pair
        let front = car.drivetrain.as_ref().is_some_and(|d| d.base().traction_type == rustyac_physics::car::TractionType::Fwd);
        let (left, right) = if front { (0, 1) } else { (2, 3) };
        let m = car.core.get_world_matrix(car.body).m;
        let wheelbase = (car.suspensions[0].get_base_position().z - car.suspensions[2].get_base_position().z).abs();
        CarProbe {
            driven_left_slip: car.tyres[left].status.nd_slip,
            driven_right_slip: car.tyres[right].status.nd_slip,
            optimal_brake: rustyac_physics::car::aids::get_optimal_brake(car),
            position: [m[3][0], m[3][1], m[3][2]],
            forward: [m[2][0], m[2][1], m[2][2]],
            left: [m[0][0], m[0][1], m[0][2]],
            npos: if car.spline_locator.normalized_pos >= 0.0 { car.spline_locator_data.npos } else { -1.0 },
            offset: car.spline_locator.offset,
            max_wheel_angle: if car.steer_ratio != 0.0 { (car.steer_lock / car.steer_ratio).to_radians() } else { 0.3 },
            wheelbase,
        }
    }
}
