// Optional cockpit.lua mode from driving-view.js. Steering yaw stays disabled.
use glam::{Mat3, Quat, Vec3};

#[derive(Default)]
pub struct ScriptNeck {
    pub road: Option<(f32, f32, f32, Vec3)>,
    pub gains: [f32; 2],
    drift_loss: f32,
    angle: f32,
    turn: f32,
    blend: f32,
    ahead_x: f32,
    ahead_y: f32,
    force: Vec3,
    head: Vec3,
    offset: Vec3,
    pose: Option<(Vec3, Quat)>,
}

impl ScriptNeck {
    pub fn step(
        &mut self,
        dt: f32,
        speed: f32,
        side: f32,
        acc: [f32; 3],
        ground: [f32; 3],
        eye: Vec3,
        pitch: f32,
    ) -> (Vec3, Quat) {
        let dt = dt.clamp(0., 0.1);
        if dt == 0. {
            return self.pose.unwrap_or((eye, Quat::from_rotation_x(pitch)));
        }
        let lag =
            |x: f32, target: f32, retention: f32| target + (x - target) * retention.powf(60. * dt);
        let speed = speed.abs();
        let moving = (speed / 10. - 0.1).clamp(0., 1.);
        let slide = side / speed.max(3.);
        let sliding = slide.abs() * 0.8;
        self.drift_loss =
            (self.drift_loss + if sliding > 0.2 { dt / 2. } else { -dt / 4. }).clamp(0., 1.);
        let drift = 1. - self.drift_loss;
        self.angle = lag(self.angle, sliding * 0.5, 0.99);
        self.turn = lag(
            self.turn,
            (sliding - 0.2 * drift).max(0.) * slide.signum(),
            0.964 + self.angle / 50.,
        );
        let (distance, forward, lateral, direction) =
            self.road.unwrap_or((15., 0., 0., Vec3::ZERO));
        let confidence = ((15. - distance) / 7.).clamp(0., 1.) * forward.max(0.).sqrt();
        self.blend = lag(self.blend, confidence, 0.99);
        self.ahead_x = lag(
            self.ahead_x,
            lateral * drift.powi(2) * moving * 0.85 * self.blend,
            0.95,
        );
        let y = direction.dot(Vec3::from_array(ground)) * 0.7 * self.blend;
        self.ahead_y = lag(self.ahead_y, if y < 0. { y * 0.5 } else { y }, 0.98);
        let tracking = if self.road.is_some() {
            self.gains[0]
        } else {
            0.
        };
        let turn = self.turn + self.ahead_x * tracking;
        let [x, y, z] = acc;
        self.force.x = lag(self.force.x, -x, 0.96);
        self.force.z = lag(self.force.z, -z, 0.96);
        self.force.y = lag(
            self.force.y,
            ((y.abs() + 1.).sqrt() - 1.) * y.signum() * 0.02,
            0.952,
        );
        self.head = self.force + (self.head - self.force) * 0.98f32.powf(60. * dt);
        let delta = self.force - self.head;
        self.offset.x = lag(
            self.offset.x,
            delta.x * 0.01 / (2. - drift.powi(2) + turn.abs()),
            0.9,
        );
        self.offset.z = lag(
            self.offset.z,
            (delta.z * 0.02 / (1. + turn.abs())).clamp(-0.02, 0.2),
            0.9,
        );
        let vertical = self.force.y.clamp(-0.01, 0.01) / (1. + self.head.y * 2.);
        self.head *= 0.99f32.powf(60. * dt);
        if speed < 3. {
            self.offset = Vec3::ZERO;
            self.force = Vec3::ZERO;
            self.head.x = 0.;
            self.head.z = 0.;
        }
        let gain = self.gains[1];
        let x = self.offset.x;
        let z = self.offset.z;
        let shift = Vec3::new(-x, -(z + x.abs()) * 0.1 + vertical, -z) * gain;
        let look_y =
            (-z / (2. + self.head.z.abs() * 2.) - vertical / 3. + self.ahead_y * tracking) * gain;
        let (s, c) = pitch.sin_cos();
        let f = Vec3::new(-(turn - x / 2.) * gain, s + look_y, -c).normalize();
        let right = f.cross(Vec3::new(-x * gain, c, s)).normalize();
        let q = Quat::from_mat3(&Mat3::from_cols(right, right.cross(f).normalize(), -f));
        self.pose = Some((eye + shift, q));
        (eye + shift, q)
    }
}

#[test]
fn script_corner_matches_driving_view_js() {
    // 90 frames from newDrivingView + stepDrivingView, script mode, both gains 1.
    let mut neck = ScriptNeck {
        road: Some((4., 0.8, 0.6, Vec3::new(0.6, 0.1, 0.8))),
        gains: [1., 1.],
        ..Default::default()
    };
    for _ in 0..90 {
        neck.step(
            1. / 60.,
            22.,
            8.,
            [0.5, 0.1, -0.7],
            [0., 1., 0.],
            Vec3::ZERO,
            -0.08,
        );
    }
    let (pos, q) = neck.pose.unwrap();
    assert!(pos.abs_diff_eq(Vec3::new(0.0010561175, 0.00034805864, -0.005097687), 1e-6));
    assert!(q.abs_diff_eq(
        Quat::from_xyzw(-0.03001927, 0.11194684, -0.006096651, 0.99324197),
        1e-6
    ));
}
