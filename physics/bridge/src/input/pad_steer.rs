// SPDX-License-Identifier: GPL-3.0-or-later
//! Kolun varsayılan direksiyonu: çubuğu kritik sönümlü yay gibi izler, hem açı hem hız süreklidir.
//!
//! AC'nin klavye kuralı (`keyboard.rs`) kolda iki şekilde bozuluyordu (Emre, 2026-12-25):
//! - Sabit hızla gidip aniden durduğu için küçük açıda direksiyon, kare kare okunan çubuğu basamak basamak izliyordu.
//! - Merkezi geçince ters yön hızından dışa dönüş hızına düşüyor, bırakılmış gibi merkezde takılıyordu.
//! Klavye bu dosyadan etkilenmez. Buradaki sabitler his ayarıdır, AC'den gelmez.

/// Varsayılan ayarda yayın hızı (1/s): küçük bir hareketin %90'ı yaklaşık 0,3 s.
const RESPONSE: f32 = 16.0;
const RESPONSE_MAX: f32 = 90.0;
/// Varsayılan ayardaki hızlar; kaydırıcılar yayı buna oranla sıkılaştırır (hız %18, ters yön %70, dönüş %77).
const DEFAULT: PadRates = PadRates { turn: 0.99, centre: 0.99 * 1.5 * 0.77, reverse: 0.99 * 2.0 };
/// Hız sınırı düşerken (ör. merkezi geçince) yeni sınıra iniş süresi (s, üstel); direksiyon basamak yapmaz.
const LIMIT_FADE: f32 = 0.05;
/// Hız sınırları araç hızıyla daralan açıya (`cap`) oranlanır; yoksa direksiyon 150 km/h'te de 400°/s
/// savruluyordu (Emre, 2026-12-25). İlk sayı `cap` çarpanı, ikincisi düşük hızdaki tavan.
const TURN_SCALE: (f32, f32) = (1.5, 0.75);
const CENTRE_SCALE: (f32, f32) = (2.2, 0.8);
const REVERSE_SCALE: (f32, f32) = (1.3, 0.46);
/// Çubuğun ortasındaki hassasiyet (1 = doğrusal). R35'te 100 km/h'te doğrusal yarım çubuk 0,75 g veriyordu.
const CENTRE_GAIN: f32 = 0.3;

/// Ortada ince, uçta tam: küçük hareket küçük açı verir, tam çubuk aynı açıya ulaşır.
fn curve(stick: f32) -> f32 {
    stick * (CENTRE_GAIN + (1.0 - CENTRE_GAIN) * stick * stick)
}

/// En yüksek direksiyon hızları, tam kilit oranı / saniye.
#[derive(Clone, Copy)]
pub struct PadRates {
    /// Merkezden dışa.
    pub turn: f32,
    /// Merkeze toplama.
    pub centre: f32,
    /// Çubuk karşı taraftayken merkeze.
    pub reverse: f32,
}

#[derive(Default)]
pub struct PadSteer {
    angle: f32,
    velocity: f32,
    limit: f32,
}

impl PadSteer {
    pub fn resume(angle: f32) -> Self {
        Self { angle, ..Self::default() }
    }

    /// `stick`: -1..1. `cap`: bu hızda izin verilen en büyük direksiyon (0..1).
    pub fn step(&mut self, stick: f32, cap: f32, dt: f32, rates: PadRates) -> f32 {
        let target = curve(stick) * cap;
        let diff = target - self.angle;
        let scaled = |rate: f32, (gain, most): (f32, f32)| rate * (cap * gain).min(most);
        let (limit, tightness) = if self.angle * diff >= 0.0 {
            (scaled(rates.turn, TURN_SCALE), rates.turn / DEFAULT.turn)
        } else if self.angle * target < 0.0 {
            (scaled(rates.reverse, REVERSE_SCALE), rates.reverse / DEFAULT.reverse)
        } else {
            (scaled(rates.centre, CENTRE_SCALE), rates.centre / DEFAULT.centre)
        };
        self.limit = limit + (self.limit - limit).max(0.0) * (-dt / LIMIT_FADE).exp();
        let response = (RESPONSE * tightness.sqrt()).min(RESPONSE_MAX);
        self.velocity += (response * response * diff - 2.0 * response * self.velocity) * dt;
        self.velocity = self.velocity.clamp(-self.limit, self.limit);
        self.angle = (self.angle + self.velocity * dt).clamp(-1.0, 1.0);
        self.angle
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 0.003;

    fn cap(kmh: f32) -> f32 {
        ((1.0 / (kmh / 3.6 * 1.3 * 0.5 + 1.0)) * 3.141_592_7).min(1.0)
    }

    /// Çubuk `ramp` saniyede `from` → `to`; tarayıcı gibi karede bir okunur. Sonuç: çubuk oranı cinsinden açılar.
    fn drive(kmh: f32, fps: f32, from: f32, to: f32, ramp: f32, rates: PadRates) -> Vec<f32> {
        let cap = cap(kmh);
        let mut pad = PadSteer::resume(curve(from) * cap);
        (0..1000)
            .map(|i| {
                let t = (i as f32 * DT * fps).floor() / fps;
                pad.step(from + (to - from) * (t / ramp).min(1.0), cap, DT, rates) / cap
            })
            .collect()
    }

    const MOVES: [(f32, f32, f32); 8] = [
        (0.0, 0.1, 0.1), (0.0, 0.2, 0.3), (0.3, 0.15, 0.15), (0.0, 0.5, 0.1),
        (0.0, 1.0, 0.1), (0.5, 0.0, 0.05), (-1.0, 1.0, 0.1), (-1.0, 0.1, 0.1),
    ];

    #[test]
    fn follows_without_steps_or_overshoot() {
        for kmh in [0.0, 60.0, 120.0, 200.0] {
            for fps in [30.0, 60.0, 120.0] {
                for (from, to, ramp) in MOVES {
                    let angles = drive(kmh, fps, from, to, ramp, DEFAULT);
                    let name = format!("{kmh} km/h {fps} fps {from}->{to}");
                    let sign = (to - from).signum();
                    let (from, to) = (curve(from), curve(to));
                    assert!((angles[999] - to).abs() < 0.01, "{name}: {}", angles[999]);
                    assert!(angles.iter().all(|a| (a - to) * sign < 0.005), "{name}: aşım");
                    let speeds: Vec<f32> = angles.windows(2).map(|w| (w[1] - w[0]) / DT * sign).collect();
                    assert!(speeds.iter().all(|s| *s > -0.02), "{name}: geri gitti");
                    // Bir fizik adımında hız, hareketin büyüklüğüne göre küçük değişir.
                    let jump = speeds.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
                    assert!(jump <= (to - from).abs() * RESPONSE * RESPONSE * DT * 1.05 + 0.02, "{name}: {jump}");
                }
            }
        }
    }

    #[test]
    fn small_and_large_moves_arrive_in_time() {
        for kmh in [60.0, 120.0, 200.0] {
            for (from, to, ramp) in MOVES {
                let t = drive(kmh, 60.0, from, to, ramp, DEFAULT).iter().position(|a| (a - curve(from)) / (curve(to) - curve(from)) >= 0.9).unwrap() as f32 * DT;
                println!("{kmh} km/h {from}->{to} ({ramp} s): {t:.2} s");
                assert!(t < ramp + 1.0, "{kmh} km/h {from}->{to}: {t}");
            }
        }
    }

    /// Hızlı sağ-solda aşırı dönmesin: 0,25 s'lik vuruş iznin yarısına bile ulaşmaz.
    #[test]
    fn short_taps_stay_small() {
        for kmh in [60.0, 100.0, 150.0] {
            for (stick, most) in [(0.3, 0.15), (0.6, 0.35), (1.0, 0.45)] {
                let cap = cap(kmh);
                let mut pad = PadSteer::default();
                let peak = (0..250).map(|i| pad.step(if i < 83 { stick } else { 0.0 }, cap, DT, DEFAULT) / cap).fold(0.0, f32::max);
                println!("{kmh} km/h vurus {stick}: {peak:.2}");
                assert!(peak < most, "{kmh} {stick}: {peak}");
            }
        }
    }

    /// Direksiyon simidinin hızı (R35 kilidi 360°): araç hızlandıkça sakinleşir, hiçbir harekette savrulmaz.
    #[test]
    fn wheel_speed_calms_down_with_road_speed() {
        for (kmh, most) in [(20.0, 340.0), (60.0, 250.0), (100.0, 160.0), (150.0, 110.0), (200.0, 85.0)] {
            for (from, to, ramp) in MOVES {
                let degrees = cap(kmh) * 360.0;
                let peak = drive(kmh, 60.0, from, to, ramp, DEFAULT).windows(2).map(|w| ((w[1] - w[0]) * degrees / DT).abs()).fold(0.0, f32::max);
                println!("{kmh} km/h {from}->{to}: {peak:.0} derece/s");
                assert!(peak < most, "{kmh} km/h {from}->{to}: {peak}");
            }
        }
    }

    #[test]
    fn slider_extremes_stay_stable() {
        for speed in [0.01, 0.18, 2.0] {
            for reverse in [0.1, 0.7, 1.0] {
                for centre in [0.25, 0.77, 3.0] {
                    let turn = speed * 5.5;
                    let rates = PadRates { turn, centre: turn * 1.5 * centre, reverse: turn * reverse * (2.0 / 0.7) };
                    for (from, to, ramp) in MOVES {
                        let angles = drive(120.0, 60.0, from, to, ramp, rates);
                        let (low, high) = (curve(from.min(to)) - 0.1, curve(from.max(to)) + 0.1);
                        assert!(angles.iter().all(|a| (low..=high).contains(a)), "{speed} {reverse} {centre} {from}->{to}");
                    }
                }
            }
        }
    }
}
