// Separate sources so releasing W never cancels a held arrow or touch button.
// Debriyaj kaynakları da ayrı bitlerde tutulur: JS referansı (main.js
// `keys.has("ShiftLeft") || keys.has("ShiftRight") || holds.has("clutch")`)
// OR mantığıyla çalışır; tek biti paylaşmak eşzamanlı basımlarda erken bırakır.
#[derive(Default)]
pub struct Controls {
    held: u32,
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
            // JS referans main.js: debriyaj ShiftLeft/ShiftRight basılıyken (drive-physics.js mask biti 32).
            // Her kaynak ayrı bit: ShiftLeft=14, ShiftRight=15, touch "clutch"=16.
            // JS `||` OR eşdeğeri maskede birleşir; biri bırakılınca diğeri sürer.
            "ShiftLeft" => 14,
            "ShiftRight" => 15,
            "clutch" => 16,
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
        // JS parity (drive-physics.js): debriyaj mask biti 32.
        // Üç kaynaktan biri basılıysa debriyaj kapalı (açık debriyaj pedalı).
        let clutch = if h & ((1 << 14) | (1 << 15) | (1 << 16)) != 0 { 32 } else { 0 };
        kb_steer | ((h | h >> 4 | h >> 8) & 15) | ((h >> 8) & 16) | clutch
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
    fn clutch_shift_sets_mask_bit_32() {
        // JS parity: drive-physics.js mask biti 32 = ShiftLeft/ShiftRight debriyajı.
        let mut c = Controls::default();
        assert_eq!(c.mask() & 32, 0);
        c.event("ShiftLeft", true);
        assert_eq!(c.mask() & 32, 32);
        // Direksiyon biti etkilenmez; gaz/fren maskesi korunur.
        assert_eq!(c.mask() & 64, 0);
        c.event("ShiftLeft", false);
        c.event("ShiftRight", true);
        assert_eq!(c.mask() & 32, 32);
        c.event("ShiftRight", false);
        assert_eq!(c.mask() & 32, 0);
        c.event("KeyW", true);
        c.event("ShiftLeft", true);
        assert_eq!(c.mask() & (1 | 32), 1 | 32);
    }
    #[test]
    fn clutch_sources_release_independently() {
        // JS parity: main.js `keys.has("ShiftLeft") || keys.has("ShiftRight") ||
        // holds.has("clutch")`. Eşzamanlı basımlarda birini bırakmak debriyajı
        // kapatmaz; touch takma adı ("clutch") klavyeden bağımsız sürer.
        let mut c = Controls::default();
        // Tekrar (OS key repeat): üst üste down aynı bit, bırakmadan kapanmaz.
        c.event("ShiftLeft", true);
        c.event("ShiftLeft", true);
        assert_eq!(c.mask() & 32, 32);
        // İkinci kaynak eklenirken birincinin bırakılması debriyajı sürdürür.
        c.event("ShiftRight", true);
        c.event("ShiftLeft", false);
        assert_eq!(c.mask() & 32, 32);
        // Ters sıra: Right bırakılırsa Left sürer.
        c.event("ShiftLeft", true);
        c.event("ShiftRight", false);
        assert_eq!(c.mask() & 32, 32);
        c.event("ShiftLeft", false);
        assert_eq!(c.mask() & 32, 0);
        // Touch takma adı klavye ile OR'lanır.
        c.event("clutch", true);
        assert_eq!(c.mask() & 32, 32);
        c.event("ShiftLeft", true);
        c.event("clutch", false);
        assert_eq!(c.mask() & 32, 32);
        c.event("ShiftLeft", false);
        assert_eq!(c.mask() & 32, 0);
        // İlgisiz bırakma debriyajı etkilemez; gaz + el freni korunur.
        c.event("ShiftLeft", false);
        c.event("ShiftRight", false);
        c.event("KeyW", true);
        c.event("Space", true);
        assert_eq!(c.mask() & 32, 0);
        c.event("ShiftRight", true);
        assert_eq!(c.mask() & (1 | 16 | 32), 1 | 16 | 32);
        // Debriyaj direksiyon bitini asla yakmaz.
        assert_eq!(c.mask() & 64, 0);
        // Odak kaybı / clear_controls eşdeğeri: varsayılan sıfır maske.
        c = Controls::default();
        assert_eq!(c.mask(), 0);
        // Bilinmeyen kod yoksayılır.
        c.event("Shift", true);
        assert_eq!(c.mask(), 0);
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
