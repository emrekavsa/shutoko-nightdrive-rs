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
        self.collide_world(dt, ray);
        let mut left = dt;
        while left > 1e-9 && !self.settled {
            let step = SUBSTEP.min(left);
            self.substep(step);
            left -= step;
        }
        if !self.settled || self.vertical_speed != 0.0 {
            self.follow_ground(dt, ground);
        }
        self.age += dt.max(0.0);
        self.start_y - self.position.y > 60.0 || self.age >= WRECK_LIFETIME
    }

    fn substep(&mut self, dt: f32) {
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
        let origin = self.position + Vec3::Y * 1.2;
        let surface = ground(origin);
        if surface.is_finite() {
            if self.position.y - surface > 0.02 {
                self.vertical_speed -= 9.81 * dt;
                self.position.y = surface.max(self.position.y + self.vertical_speed * dt);
                self.airborne = self.position.y > surface;
            } else {
                self.position.y = surface;
                self.airborne = false;
            }
            if !self.airborne {
                self.vertical_speed = 0.0;
                let reach = self.half_length * 0.8;
                let offset = Vec3::new(self.yaw.sin(), 0.0, self.yaw.cos()) * reach;
                let origin = self.position + Vec3::Y * 1.2;
                let front = ground(origin + offset);
                let rear = ground(origin - offset);
                if front.is_finite() && rear.is_finite() {
                    let pitch = (front - rear).atan2(reach * 2.0).clamp(-0.6, 0.6);
                    self.pitch += (pitch - self.pitch) * (dt * 10.0).min(1.0);
                }
            }
        } else if !self.settled || self.airborne {
            self.vertical_speed -= 9.81 * dt;
            self.position.y += self.vertical_speed * dt;
            self.airborne = true;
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
}
