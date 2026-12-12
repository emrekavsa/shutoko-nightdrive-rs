//! rest-hold.js: duran araçta fizik çözücünün ~20 µm / 1e-5 rad titremesini görüntüye sızdırmamak için son pozu tutar.
//! Eşiklerin üstündeki gerçek hareket doğrudan geçer.

use glam::{Quat, Vec3};

#[derive(Clone, Copy, Debug)]
pub struct RestHold {
    pos_eps: f32,
    rot_eps: f32,
    position: Vec3,
    quaternion: Quat,
    valid: bool,
}

impl RestHold {
    pub fn new(pos_eps: f32, rot_eps: f32) -> Self {
        Self { pos_eps, rot_eps, position: Vec3::ZERO, quaternion: Quat::IDENTITY, valid: false }
    }

    /// Durağan ve fark eşiğin altındaysa tutulan pozu yazar (true). Aksi halde pozu kaydeder.
    pub fn apply(&mut self, position: &mut Vec3, quaternion: &mut Quat, at_rest: bool) -> bool {
        if at_rest && self.valid {
            let angle = 2.0 * self.quaternion.dot(*quaternion).abs().min(1.0).acos();
            if self.position.distance(*position) < self.pos_eps && angle < self.rot_eps {
                *position = self.position;
                *quaternion = self.quaternion;
                return true;
            }
        }
        self.position = *position;
        self.quaternion = *quaternion;
        self.valid = true;
        false
    }

    pub fn reset(&mut self) {
        self.valid = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holds_small_jitter_and_passes_real_motion() {
        let mut h = RestHold::new(0.0005, 0.0004);
        let q = Quat::IDENTITY;
        let (mut p, mut r) = (Vec3::new(1.0, 2.0, 3.0), q);
        assert!(!h.apply(&mut p, &mut r, true)); // ilk çağrı kaydeder
        let (mut p2, mut r2) = (Vec3::new(1.0002, 2.0, 3.0), Quat::from_rotation_y(1e-5));
        assert!(h.apply(&mut p2, &mut r2, true));
        assert_eq!(p2, Vec3::new(1.0, 2.0, 3.0));
        let (mut p3, mut r3) = (Vec3::new(1.01, 2.0, 3.0), q);
        assert!(!h.apply(&mut p3, &mut r3, true));
        assert_eq!(p3.x, 1.01);
        let (mut p4, mut r4) = (Vec3::new(1.01, 2.0, 3.0), q);
        assert!(!h.apply(&mut p4, &mut r4, false)); // hareketteyken tutma yok
    }
}
