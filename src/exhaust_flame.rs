//! R35 egzoz alevi CPU modeli — `src/exhaust-flames.js` 1:1 portu.
//!
//! Kaynak: `/Users/emrekavsa/Projects/shutoko-nightdrive/src/exhaust-flames.js`
//! (`prepare`/`update`), geometri sabitleri `public/cars/r34/effects.json`
//! (`flame` + `header.INTENSITY`; R35 paketinde alev ini'si yok — JS tarafı da
//! `setupFlames`'i hiç çağırmıyor, bkz. `car-model.js:1260`, ölü yol).
//! R35'e özel konum/boy `src/car_loader.rs` egzoz bloğundaki çift çıkış
//! geometrisinde kalır (ölçülü KN5 çapası); burası yalnız zamanlama/zarf/kare
//! seçimini taşır. R35 alev ini'si bulunursa LSIZE/SIZE_MULT/VSIZE_START ve
//! preset renkleri oradan alınır (şu an R34 bildirimsel değeri + JS kodu).
//!
//! DDS kareleri (`x0,x1,x5,x7,x8.dds`) R35 paketinde
//! `source/texture/flames/` altında mevcuttur; doku yükleme + yakındaki
//! SpotLight karşılığı (`0xffa54b`, mesafe 1.25, açı 60°, penumbra 0.65,
//! decay 2, ateşlerken şiddet 6 — `car-model.js:1265,1665`) tarayıcı/lib
//! tarafı ister, rapor bölümüne bakın.

/// JS `update`'te kullanılan 5 kare (diskte 11 DDS var, yalnız bunlar dizili).
pub const FLAME_FRAMES: [&str; 5] = ["x0.dds", "x1.dds", "x5.dds", "x7.dds", "x8.dds"];
/// Kare hızı: `frame = age * 28` (`exhaust-flames.js:46`).
pub const FLAME_FPS: f32 = 28.0;
/// Zarf: `attack = min(1, age / .025)`, `release = min(1, remaining / .08)`.
pub const ATTACK_TIME: f32 = 0.025;
pub const RELEASE_TIME: f32 = 0.08;
/// Boy: `length = LSIZE * SIZE_MULT * (.4 + .6 * envelope)`,
/// `width = VSIZE_START * SIZE_MULT * .7` (`exhaust-flames.js:48`).
pub const LSIZE: f32 = 0.2;
pub const SIZE_MULT: f32 = 1.2;
pub const VSIZE_START: f32 = 0.1;
/// Faz eşikleri: `age < .04 START`, `remaining < .06 END`, yoksa LOOP.
pub const START_AGE: f32 = 0.04;
pub const END_REMAINING: f32 = 0.06;

/// Zarf = attack * release (`exhaust-flames.js:41`).
pub fn envelope(age: f32, remaining: f32) -> f32 {
    (age / ATTACK_TIME).min(1.0).max(0.0) * (remaining / RELEASE_TIME).min(1.0).max(0.0)
}

/// Kare seçimi: `(frame = age * 28, index = floor(frame), blend = frac)`,
/// `map = frames[i % 5]`, `next = frames[(i + 1) % 5]` (`exhaust-flames.js:46-47`).
pub fn frame_blend(age: f32) -> (usize, f32) {
    let frame = (age.max(0.0) * FLAME_FPS).floor();
    let index = (frame as usize) % FLAME_FRAMES.len();
    let blend = (age.max(0.0) * FLAME_FPS - frame).clamp(0.0, 1.0);
    (index, blend)
}

/// Alev boyu (m): `LSIZE * SIZE_MULT * (.4 + .6 * envelope)`.
pub fn flame_length(env: f32) -> f32 {
    LSIZE * SIZE_MULT * (0.4 + 0.6 * env.clamp(0.0, 1.0))
}

/// Alev genişliği (m): `VSIZE_START * SIZE_MULT * .7` (zarftan bağımsız).
pub fn flame_width() -> f32 {
    VSIZE_START * SIZE_MULT * 0.7
}

/// `car.wgsl` egzoz bloğunun okuduğu `flame_anim` paketi:
/// x = kare karışımı, y = kare0 indisi, z = boy ölçeği (.4–1), w = zarf.
pub fn flame_anim(age: f32, remaining: f32) -> [f32; 4] {
    let (index, blend) = frame_blend(age);
    let env = envelope(age, remaining);
    [blend, index as f32, 0.4 + 0.6 * env, env]
}

/// Render döngüsü alev saati. `lib.rs` JS `update()` süre kuralını ve zarfı
/// (`attack * release`) hesaplayıp sonucu `flame_intensity` olarak geçirir — bu
/// saat yalnız kareler arası yanma yaşını tutar ki `flame_anim` boy rampasını
/// (`anim.z`) yeniden kurabilsin. Yeniden ateşleme 0→pozitif kenarıdır: zarf
/// tek yanışta yükselip düştüğü için kalan-süre `> duration + .01` testi burada
/// çalışmaz (yükselen zarf yaşı sürekli sıfırlar, attack rampasını 0'a çiviler).
#[derive(Clone, Copy, Default)]
pub struct FlameClock {
    age: f32,
    active: bool,
}

impl FlameClock {
    pub fn new() -> Self {
        Self { age: 0.0, active: false }
    }

    /// Bir kare ilerletir; `flame_anim` paketini döndürür (boştayken sıfır).
    /// `intensity`: `lib.rs` zarfı, `dt`: kare süresi (sn).
    pub fn update(&mut self, intensity: f32, dt: f32) -> [f32; 4] {
        if intensity <= 0.0 {
            self.age = 0.0;
            self.active = false;
            return [0.0; 4];
        }
        if !self.active {
            self.active = true;
            self.age = 0.0;
        } else {
            self.age += dt.max(0.0);
        }
        flame_anim(self.age, intensity)
    }

    pub fn age(&self) -> f32 {
        self.age
    }

    pub fn is_active(&self) -> bool {
        self.active
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn envelope_matches_js_attack_release() {
        // Saldırı rampası: age .025'te 1.
        assert!((envelope(0.025, 1.0) - 1.0).abs() < 1e-6);
        assert!((envelope(0.0125, 1.0) - 0.5).abs() < 1e-6);
        // Bırakma: remaining .08'de 1, 0'da 0.
        assert!((envelope(1.0, 0.08) - 1.0).abs() < 1e-6);
        assert!((envelope(1.0, 0.04) - 0.5).abs() < 1e-6);
        assert_eq!(envelope(1.0, 0.0), 0.0);
    }

    #[test]
    fn frame_advances_at_28fps_with_wraparound() {
        let (i0, b0) = frame_blend(0.0);
        assert_eq!((i0, b0), (0, 0.0));
        // 1/28 sn sonra kare 1.
        let (i1, _) = frame_blend(1.0 / 28.0);
        assert_eq!(i1, 1);
        // 5 kare sonra başa sarar.
        let (i5, _) = frame_blend(5.0 / 28.0);
        assert_eq!(i5, 0);
    }

    #[test]
    fn length_tracks_envelope_width_constant() {
        assert!((flame_length(0.0) - 0.2 * 1.2 * 0.4).abs() < 1e-6);
        assert!((flame_length(1.0) - 0.2 * 1.2).abs() < 1e-6);
        assert!((flame_width() - 0.1 * 1.2 * 0.7).abs() < 1e-6);
    }

    #[test]
    fn clock_resets_only_on_zero_to_positive_edge() {
        let mut c = FlameClock::new();
        assert_eq!(c.update(0.0, 1.0 / 60.0), [0.0; 4]);
        assert!(!c.is_active());
        // Attack rampası: tek yanışta yükselen zarf yaşı sıfırlamamalı.
        let a0 = c.update(0.4, 0.016);
        assert!(c.is_active());
        assert_eq!(c.age(), 0.0);
        assert_eq!(a0, [0.0, 0.0, 0.4, 0.0]);
        let a1 = c.update(0.9, 0.016);
        assert!((c.age() - 0.016).abs() < 1e-6);
        assert!(a1[3] > a0[3]);
        assert!((a1[2] - (0.4 + 0.6 * a1[3])).abs() < 1e-6);
        // Kuyruk: düşen zarf yanışı canlı tutar, yaş büyümeye devam eder.
        let before = c.age();
        let _ = c.update(0.05, 0.016);
        assert!(c.is_active());
        assert!(c.age() > before);
        // Duruş: boşa döner.
        assert_eq!(c.update(0.0, 0.016), [0.0; 4]);
        assert!(!c.is_active());
        assert_eq!(c.age(), 0.0);
    }
}
