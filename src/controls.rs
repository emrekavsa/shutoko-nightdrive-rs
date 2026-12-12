// Separate sources so releasing W never cancels a held arrow or touch button.
#[derive(Default)]
pub struct Controls {
    held: u16,
    pub shift: i32,
}

impl Controls {
    pub fn event(&mut self, code: &str, down: bool) {
        let bit = match code {
            "KeyW" => 0,
            "KeyS" => 1,
            "KeyA" => 2,
            "KeyD" => 3,
            "ArrowUp" => 4,
            "ArrowDown" => 5,
            "ArrowLeft" => 6,
            "ArrowRight" => 7,
            "throttle" => 8,
            "brake" => 9,
            "left" => 10,
            "right" => 11,
            "Space" => 12,
            "KeyH" => 13,
            "KeyE" | "KeyQ" if down => {
                self.shift = if code == "KeyE" { 1 } else { -1 };
                return;
            }
            _ => return,
        };
        if down {
            self.held |= 1 << bit;
        } else {
            self.held &= !(1 << bit);
        }
    }

    pub fn mask(&self) -> u32 {
        let h = self.held as u32;
        // drive-physics.js keyboardSteering biti: yalnız A/D, oklar veya dokunmatik
        // yön tuşları basılıyken. Eskiden koşulsuz 64 yazılıyordu; bağlı ama boşta
        // duran kolun direksiyonu (bridge use_pad_steering) o yüzden hiç devralamıyordu.
        let kb_steer = if h & ((1 << 2) | (1 << 3) | (1 << 6) | (1 << 7) | (1 << 10) | (1 << 11)) != 0 { 64 } else { 0 };
        kb_steer | ((h | h >> 4 | h >> 8) & 15) | ((h >> 8) & 16)
    }

    pub fn horn(&self) -> bool {
        self.held & (1 << 13) != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn overlapping_sources() {
        let mut c = Controls::default();
        for key in ["KeyW", "ArrowUp", "throttle"] {
            c.event(key, true);
        }
        for key in ["KeyW", "ArrowUp"] {
            c.event(key, false);
            assert_eq!(c.mask(), 1);
        }
        c.event("throttle", false);
        assert_eq!(c.mask(), 0);
        for key in ["Space", "KeyH", "left", "ArrowRight", "KeyS"] {
            c.event(key, true);
        }
        assert_eq!(c.mask(), 64 | 16 | 4 | 8 | 2);
        assert!(c.horn());
    }
    #[test]
    fn keyboard_steer_bit_drives_pad_handoff() {
        // Bridge use_pad_steering: kol yalnız maskede yön biti yoksa devralır.
        let mut c = Controls::default();
        assert_eq!(c.mask() & 64, 0);
        c.event("KeyW", true);
        assert_eq!(c.mask() & 64, 0);
        c.event("KeyA", true);
        assert_eq!(c.mask() & 64, 64);
        c.event("KeyA", false);
        c.event("ArrowRight", true);
        assert_eq!(c.mask() & 64, 64);
    }
    #[test]
    fn shift_survives_keyup_once() {
        let mut c = Controls::default();
        for (key, pulse) in [("KeyE", 1), ("KeyQ", -1)] {
            c.event(key, true);
            c.event(key, false);
            assert_eq!(std::mem::take(&mut c.shift), pulse);
            assert_eq!(c.shift, 0);
        }
    }
}
