// Port of src/traffic-wreck.js in the Three.js reference.
use glam::{Vec2, Vec3};

const GRIP: f32 = 7.0;
const WHEELS: [Vec2; 4] = [
    Vec2::new(0.75, 1.5),
    Vec2::new(-0.75, 1.5),
    Vec2::new(0.75, -1.5),
    Vec2::new(-0.75, -1.5),
];
const SUBSTEP: f32 = 1.0 / 240.0;
const WRECK_LIFETIME: f32 = 12.0;

pub struct TrafficImpact {
    pub closing: f32,
    pub position: Vec3,
    pub normal: Vec2,
}

pub struct Wreck {
    pub position: Vec3,
    pub velocity: Vec2,
    pub yaw: f32,
    pub pitch: f32,
    vertical_speed: f32,
    start_y: f32,
    age: f32,
    airborne: bool,
    spin: f32,
    mass: f32,
    inertia: f32,
    half_length: f32,
    half_width: f32,
    wheels: [f32; 4],
    time: f32,
    still: f32,
    settled: bool,
}

impl Wreck {
    pub fn new(position: Vec3, yaw: f32, pitch: f32, speed: f32, mass: f32, length: f32) -> Self {
        let width: f32 = 1.85;
        Self {
            position,
            velocity: Vec2::new(yaw.sin(), yaw.cos()) * speed,
            yaw,
            pitch,
            vertical_speed: 0.0,
            start_y: position.y,
            age: 0.0,
            airborne: false,
            spin: 0.0,
            mass,
            inertia: mass * (length.powi(2) + width.powi(2)) / 12.0,
            half_length: length * 0.5,
            half_width: width * 0.5,
            wheels: [speed; 4],
            time: 0.0,
            still: 0.0,
            settled: false,
        }
    }

    pub fn strike(&mut self, impact: &TrafficImpact, player_mass: f32) {
        if impact.closing < 2.0 || !impact.closing.is_finite() {
            return;
        }
        let center = planar(self.position - impact.position);
        let mut normal = if impact.normal.length() < 0.2 {
            center
        } else {
            impact.normal
        };
        if normal.length() < 1e-6 {
            return;
        }
        normal = normal.normalize();
        if normal.dot(center) < 0.0 {
            normal = -normal;
        }
        let player_mass = if player_mass > 100.0 {
            player_mass
        } else {
            1700.0
        };
        let impulse =
            1.2 * (player_mass * self.mass / (player_mass + self.mass)) * (impact.closing / 3.6);
        self.velocity += normal * (impulse / self.mass);
        self.spin += impulse * normal.perp_dot(-center) / self.inertia;
        self.settled = false;
        self.still = 0.0;
    }

    pub fn step(
        &mut self,
        dt: f32,
        ray: impl Fn(Vec3, Vec3, f32) -> f32,
        ground: impl Fn(Vec3) -> f32,
    ) -> bool {
        let dt = dt.min(0.1);
        // A wreck that moved this step may have left the road (ledge) or been
        // pushed into it (slope): always re-ground it, even if the substeps
        // below just marked it settled.
        let was_active = !self.settled;
        self.collide_world(dt, ray);
        let mut left = dt;
        while left > 1e-9 && !self.settled {
            let step = SUBSTEP.min(left);
            self.substep(step);
            left -= step;
        }
        if was_active || !self.settled || self.airborne || self.vertical_speed != 0.0 {
            self.follow_ground(dt, ground);
        }
        self.age += dt.max(0.0);
        self.start_y - self.position.y > 60.0 || self.age >= WRECK_LIFETIME
    }

    fn substep(&mut self, dt: f32) {
        if self.airborne {
            // No tire contact while flying: coast ballistically. Never apply
            // ground grip/braking and never settle mid-air.
            self.position += horizontal(self.velocity * dt);
            self.yaw += self.spin * dt;
            self.time += dt;
            self.still = 0.0;
            return;
        }
        let (sin, cos) = self.yaw.sin_cos();
        let forward = Vec2::new(sin, cos);
        let right = Vec2::new(cos, -sin);
        let lag = 0.5_f32.powf(dt * 60.0);
        let braking = self.time > 0.5;
        let mut force = Vec2::ZERO;
        let mut torque = 0.0;
        for (speed, wheel) in self.wheels.iter_mut().zip(WHEELS) {
            let offset = right * wheel.x + forward * wheel.y;
            let contact_velocity = self.velocity - offset.perp() * self.spin;
            let longitudinal = contact_velocity.dot(forward);
            let lateral = contact_velocity.dot(right);
            *speed = *speed * lag + longitudinal * (1.0 - lag);
            if braking {
                *speed *= lag;
            }
            let wheel_force =
                (forward * (*speed - longitudinal) - right * lateral) * (GRIP * self.mass);
            force += wheel_force;
            torque += wheel_force.perp_dot(offset);
        }
        let damping = 0.1_f32.powf(dt);
        self.velocity = (self.velocity + force * (dt / self.mass)) * damping;
        self.spin = (self.spin + torque * dt / self.inertia) * damping;
        self.position += horizontal(self.velocity * dt);
        self.yaw += self.spin * dt;
        self.time += dt;
        if braking && self.velocity.length() < 0.5 / 3.6 && self.spin.abs() < 0.005 {
            self.still += dt;
        } else {
            self.still = 0.0;
        }
        if self.still > 0.1 || self.time > 8.0 {
            self.velocity = Vec2::ZERO;
            self.spin = 0.0;
            self.wheels.fill(0.0);
            self.settled = true;
        }
    }

    fn follow_ground(&mut self, dt: f32, ground: impl Fn(Vec3) -> f32) {
        // Probe high enough to still see the deck after the wreck is shoved
        // slightly underneath it (rising slope, wall pushback). An airborne
        // wreck probes lower so a deck just overhead is not mistaken for the
        // road below.
        let probe = if self.airborne { 1.2 } else { 2.5 };
        let origin = self.position + Vec3::Y * probe;
        let surface = ground(origin);
        if surface.is_finite() {
            // A surface far above the car is an overpass deck, not the road:
            // keep falling instead of snapping up to it.
            if surface - self.position.y > 3.0 {
                self.vertical_speed -= 9.81 * dt;
                self.position.y += self.vertical_speed * dt;
                self.airborne = true;
                self.settled = false;
                self.still = 0.0;
                return;
            }
            let was_airborne = self.airborne;
            if self.position.y - surface > 0.02 {
                // Above the road: ballistic fall, never settle mid-air.
                self.vertical_speed -= 9.81 * dt;
                self.position.y = surface.max(self.position.y + self.vertical_speed * dt);
                self.airborne = self.position.y > surface;
            } else {
                // At or below the deck: clamp up so the wreck can never sink.
                // The high probe may have caught an overpass while the real
                // road is just underneath: confirm a snap-up with a low probe
                // and prefer the lower surface when it sees one.
                if self.position.y < surface {
                    // Overpass guard: a deck 2-3 m overhead is not the road below.
                    // Require the low probe to confirm the same deck before
                    // snapping up; otherwise hold the lower deck (grounded) or
                    // keep falling (airborne) without teleporting onto it.
                    if surface - self.position.y > 1.8 {
                        let low = ground(self.position + Vec3::Y * 0.35);
                        if !(low.is_finite() && (low - surface).abs() < 0.8) {
                            if self.airborne {
                                self.vertical_speed -= 9.81 * dt;
                                self.position.y += self.vertical_speed * dt;
                                self.settled = false;
                                self.still = 0.0;
                            } else {
                                self.vertical_speed = 0.0;
                            }
                            return;
                        }
                    }
                    let low = ground(self.position + Vec3::Y * 0.35);
                    if low.is_finite() && low < surface - 0.5 {
                        self.position.y = self.position.y.max(low);
                    } else {
                        self.position.y = surface;
                    }
                } else {
                    self.position.y = surface;
                }
                self.airborne = false;
            }
            if self.airborne {
                self.settled = false;
                self.still = 0.0;
            } else {
                self.vertical_speed = 0.0;
                if was_airborne {
                    // Fresh touchdown: earn stillness on the ground before settling.
                    self.still = 0.0;
                }
                let reach = self.half_length * 0.8;
                let offset = Vec3::new(self.yaw.sin(), 0.0, self.yaw.cos()) * reach;
                let origin = self.position + Vec3::Y * probe;
                let front = ground(origin + offset);
                let rear = ground(origin - offset);
                if front.is_finite() && rear.is_finite() {
                    let pitch = (front - rear).atan2(reach * 2.0).clamp(-0.6, 0.6);
                    self.pitch += (pitch - self.pitch) * (dt * 10.0).min(1.0);
                }
                // Keep the nose/tail out of the road on crests and in dips:
                // lift the body until neither end sits below its sample.
                let slope = self.pitch.sin() * reach;
                let mut lift: f32 = 0.0;
                if front.is_finite() && front - self.position.y <= 3.0 {
                    lift = lift.max(front - (self.position.y + slope));
                }
                if rear.is_finite() && rear - self.position.y <= 3.0 {
                    lift = lift.max(rear - (self.position.y - slope));
                }
                if lift > 0.0 {
                    self.position.y += lift;
                }
            }
        } else if self.airborne {
            // Already airborne over a void/gap: keep ballistic fall.
            self.vertical_speed -= 9.81 * dt;
            self.position.y += self.vertical_speed * dt;
        } else {
            // Grounded wreck on an unloaded tile (NaN ground, e.g. past the
            // collision radius or near a distant MP guest): hold the last good
            // height instead of falling through missing collision tiles.
            self.vertical_speed = 0.0;
        }
    }

    fn collide_world(&mut self, dt: f32, ray: impl Fn(Vec3, Vec3, f32) -> f32) {
        let speed = self.velocity.length();
        if self.settled || speed < 0.5 {
            return;
        }
        let heading = self.velocity / speed;
        let forward = Vec2::new(self.yaw.sin(), self.yaw.cos());
        let extent = heading.dot(forward).abs() * self.half_length
            + heading.perp_dot(forward).abs() * self.half_width;
        let travel = horizontal(heading);
        let reach = extent + speed * dt + 0.15;
        let offset = horizontal(heading.perp()) * 0.6_f32.min(self.half_width * 0.6);
        let low = self.position + Vec3::Y * 0.5;
        let origins = [low + offset, low - offset, self.position + Vec3::Y * 1.1];
        let distances = origins.map(|origin| ray(origin, travel, reach));
        let closest = distances
            .into_iter()
            .filter(|d| d.is_finite())
            .fold(f32::INFINITY, f32::min);
        if !closest.is_finite() {
            return;
        }
        let hits = std::array::from_fn::<_, 3, _>(|i| {
            distances[i]
                .is_finite()
                .then(|| origins[i] + travel * distances[i])
        });
        let mut normal = -heading;
        match hits {
            [Some(a), Some(b), Some(c)] => {
                let surface = (b - a).cross(c - a).normalize_or_zero();
                if surface.y.abs() > 0.6 {
                    return;
                }
                if planar(surface).length() > 1e-6 {
                    normal = planar(surface).normalize();
                }
            }
            [Some(a), Some(b), None] => {
                let tangent = planar(b - a);
                if tangent.length() > 1e-6 {
                    normal = tangent.perp().normalize();
                }
            }
            _ => {}
        }
        if normal.dot(heading) > 0.0 {
            normal = -normal;
        }
        let approach = self.velocity.dot(normal);
        if approach >= 0.0 {
            return;
        }
        self.velocity -= normal * (1.3 * approach);
        let tangent = normal.perp();
        self.velocity -= tangent * (self.velocity.dot(tangent) * 0.25);
        self.spin *= 0.6;
        if closest < extent {
            self.position += horizontal(normal) * (extent - closest);
        }
        self.settled = false;
        self.still = 0.0;
    }

    pub fn gap(&self, position: Vec3, forward: Vec3, length: f32) -> f32 {
        let offset = planar(self.position - position);
        let direction = planar(forward).normalize_or_zero();
        let along = offset.dot(direction);
        if along <= 0.0 || along > 90.0 {
            return f32::INFINITY;
        }
        let axis = Vec2::new(self.yaw.sin(), self.yaw.cos());
        let cos = axis.dot(direction);
        let sin = axis.perp_dot(direction).abs();
        let extent_side = cos.abs() * self.half_width + sin * self.half_length;
        if offset.perp_dot(direction).abs() > extent_side + 0.95 + 0.35 {
            return f32::INFINITY;
        }
        let extent_long = cos.abs() * self.half_length + sin * self.half_width;
        let pad = if cos < 0.5 && along / offset.length() > 0.5 {
            4.0
        } else {
            0.0
        };
        (along - extent_long - length * 0.5 - pad).max(0.0)
    }
}

fn planar(v: Vec3) -> Vec2 {
    Vec2::new(v.x, v.z)
}

fn horizontal(v: Vec2) -> Vec3 {
    Vec3::new(v.x, 0.0, v.y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heavy_wreck_moves_less_and_expires() {
        let mut car = Wreck::new(Vec3::ZERO, 0.0, 0.0, 0.0, 1500.0, 4.6);
        let mut truck = Wreck::new(Vec3::ZERO, 0.0, 0.0, 0.0, 7500.0, 8.0);
        let impact = TrafficImpact {
            closing: 60.0,
            position: Vec3::NEG_X,
            normal: Vec2::X,
        };
        car.strike(&impact, 1700.0);
        truck.strike(&impact, 1700.0);
        assert!(car.velocity.length() > truck.velocity.length() * 2.0);
        for _ in 0..239 {
            assert!(!car.step(0.05, |_, _, _| f32::NAN, |_| 0.0));
        }
        assert!(car.step(0.05, |_, _, _| f32::NAN, |_| 0.0));
    }

    #[test]
    fn wall_contact_reverses_the_wrecks_normal_velocity() {
        let mut wreck = Wreck::new(Vec3::ZERO, 0.0, 0.0, 0.0, 1500.0, 4.6);
        wreck.velocity = Vec2::X * 10.0;
        wreck.collide_world(0.05, |_, _, _| 0.85);
        assert!((wreck.velocity.x + 3.0).abs() < 0.01);
    }

    #[test]
    fn airborne_wreck_falls_and_lands_instead_of_freezing() {
        // Road exists only for x >= 4; before that the wreck flies over a void.
        let ground = |o: Vec3| if o.x >= 4.0 { 0.0 } else { f32::NAN };
        let mut wreck = Wreck::new(
            Vec3::new(0.0, 2.0, 0.0),
            std::f32::consts::FRAC_PI_2,
            0.0,
            8.0,
            1500.0,
            4.6,
        );
        wreck.airborne = true;
        let mut landed = false;
        for _ in 0..200 {
            wreck.step(0.05, |_, _, _| f32::NAN, ground);
            assert!(
                !(wreck.airborne && wreck.settled),
                "wreck settled mid-air at {:?}",
                wreck.position
            );
            let probe = wreck.position + Vec3::Y * 2.5;
            let surface = ground(probe);
            if surface.is_finite() {
                assert!(
                    wreck.position.y >= surface - 1e-4,
                    "wreck sank below the road: y={} surface={}",
                    wreck.position.y,
                    surface
                );
            }
            if !wreck.airborne {
                landed = true;
                break;
            }
        }
        assert!(landed, "wreck never landed: {:?}", wreck.position);
        assert!((wreck.position.y - 0.0).abs() < 1e-4);
    }

    #[test]
    fn buried_wreck_snaps_up_instead_of_sinking() {
        // Raycast-like ground: missed when the probe starts underneath the deck.
        let ground = |o: Vec3| if o.y >= 0.0 { 0.0 } else { f32::NAN };
        let mut wreck = Wreck::new(Vec3::new(0.0, -1.5, 0.0), 0.0, 0.0, 0.0, 1500.0, 4.6);
        wreck.step(0.05, |_, _, _| f32::NAN, ground);
        assert!(
            (wreck.position.y - 0.0).abs() < 1e-4,
            "buried wreck did not snap up: y={}",
            wreck.position.y
        );
        assert!(!wreck.airborne);
    }

    #[test]
    fn wreck_climbing_a_rising_slope_never_sinks() {
        // Rising plane, missed when the probe starts underneath it.
        let ground = |o: Vec3| {
            let surface = o.x * 0.3;
            if o.y >= surface {
                surface
            } else {
                f32::NAN
            }
        };
        let mut wreck = Wreck::new(
            Vec3::new(-2.0, -2.0, 0.0),
            std::f32::consts::FRAC_PI_2,
            0.0,
            10.0,
            1500.0,
            4.6,
        );
        for _ in 0..60 {
            wreck.step(0.05, |_, _, _| f32::NAN, ground);
            let probe = wreck.position + Vec3::Y * 2.5;
            let surface = ground(probe);
            if surface.is_finite() {
                assert!(
                    wreck.position.y >= surface - 1e-4,
                    "wreck sank into the slope: y={} surface={}",
                    wreck.position.y,
                    surface
                );
            }
        }
        // Starts 1.4 m under the deck and must end up riding on top of it.
        let surface = ground(wreck.position + Vec3::Y * 2.5);
        assert!(surface.is_finite());
        assert!((wreck.position.y - surface).abs() < 0.05);
    }

    #[test]
    fn settled_airborne_wreck_resumes_falling() {
        let mut wreck = Wreck::new(Vec3::new(0.0, 5.0, 0.0), 0.0, 0.0, 0.0, 1500.0, 4.6);
        // Stale state that used to freeze wrecks mid-air: settled, no fall speed.
        wreck.airborne = true;
        wreck.settled = true;
        wreck.vertical_speed = 0.0;
        let start_y = wreck.position.y;
        wreck.step(0.05, |_, _, _| f32::NAN, |_| 0.0);
        assert!(!wreck.settled, "wreck stayed settled mid-air");
        assert!(wreck.airborne);
        assert!(wreck.position.y < start_y, "wreck froze mid-air");
    }

    #[test]
    fn valley_lifts_the_body_so_the_ends_clear_the_road() {
        // V-shaped dip: the center sample is low, both ends are high.
        let ground = |o: Vec3| {
            let surface = o.x.abs() * 0.5;
            if o.y >= surface {
                surface
            } else {
                f32::NAN
            }
        };
        let mut wreck = Wreck::new(
            Vec3::ZERO,
            std::f32::consts::FRAC_PI_2,
            0.0,
            0.0,
            1500.0,
            4.6,
        );
        wreck.step(0.05, |_, _, _| f32::NAN, ground);
        let reach = wreck.half_length * 0.8;
        let nose = wreck.position.y + wreck.pitch.sin() * reach;
        let tail = wreck.position.y - wreck.pitch.sin() * reach;
        assert!(nose >= 0.92 - 1e-4, "nose buried: {nose}");
        assert!(tail >= 0.92 - 1e-4, "tail buried: {tail}");
    }

    #[test]
    fn wreck_holds_altitude_on_nan_ground() {
        // Unloaded tile (NaN): hold last good height, no gravity integration.
        let mut wreck = Wreck::new(Vec3::new(0.0, 5.0, 0.0), 0.0, 0.0, 0.0, 1500.0, 4.6);
        let start_y = wreck.position.y;
        wreck.step(0.05, |_, _, _| f32::NAN, |_| f32::NAN);
        assert!(
            (wreck.position.y - start_y).abs() < 1e-6,
            "wreck must hold altitude on NaN ground: y={}",
            wreck.position.y
        );
        assert_eq!(wreck.vertical_speed, 0.0);
        assert!(!wreck.airborne, "missing tile must not mark airborne");
    }
}
