// Order matches DISPLAY_SPECS in car-loader.js, followed by the two HUD rings and damage.
#[derive(Default)]
pub struct Instruments {
    values: Option<[i64; 12]>,
    crashes: u32,
    flash: f64,
    last_map: f64,
}

pub struct Sample {
    pub gear: i32,
    pub kmh: f64,
    pub rpm: f64,
    pub trip: f64,
    pub boost: f64,
    pub gas: f64,
    pub crashes: u32,
    /// drive-physics.js `takeAudioFrame` teması: darbe (kapanma >= 2/3.6 m/s,
    /// road-audio.js `ContactAudio.update` eşiği) 1.0, kaldırım sürtmesi 0.15
    /// (simulation.js bordür kuralı). Çarpışma karesinde en büyük değer taşınır.
    pub shake: f64,
}

impl Instruments {
    pub fn invalidate(&mut self) {
        self.values = None;
    }

    pub fn map_due(&mut self, now: f64) -> bool {
        if now - self.last_map < 33.0 {
            return false;
        }
        self.last_map = now;
        true
    }

    pub fn update(&mut self, s: Sample, dt: f64) -> u32 {
        if s.crashes > self.crashes {
            self.flash = 1.0;
        }
        self.crashes = s.crashes;
        // JS parity (simulation.js/drive-physics.js + road-audio.js): sarsıntı
        // önce 2/sn söner, sonra temas karesi tabanı yükseltir (darbe 1.0,
        // bordür 0.15); hasar opaklığı = sarsıntı*0.65.
        self.flash = (self.flash - dt * 2.0).max(0.0).max(s.shake);
        let ring = |v: f64| ((v * 75.0).clamp(0.0, 75.0) * 10.0).round() as i64;
        // JS parity (ui/hud.js + r35-spec.js): turbo ring = boost/displayMaxBoost, displayMaxBoost = 2.43.
        let next = [
            s.gear.max(-1) as i64,
            s.kmh.abs().round() as i64,
            0,
            s.rpm.round() as i64,
            s.trip.floor() as i64,
            (s.trip * 10.0).round() as i64,
            // JS Math.round breaks negative ties toward positive infinity.
            (s.boost * 100.0 + 0.5).floor() as i64,
            (s.gas.clamp(0.0, 1.0) * 100.0).round() as i64,
            (s.rpm * 0.01).round() as i64,
            ring(s.rpm / 8100.0),
            ring(s.boost / 2.43),
            (self.flash * 650.0).round() as i64,
        ];
        let mut changed = 0;
        for (i, value) in next.iter().enumerate() {
            if self.values.as_ref().map(|v| v[i]) != Some(*value) {
                changed |= 1 << i;
            }
        }
        self.values = Some(next);
        changed
    }

    pub fn text(&self, index: usize) -> String {
        let Some(&v) = self.values.as_ref().and_then(|a| a.get(index)) else {
            return String::new();
        };
        match index {
            0 if v < 0 => "R".into(),
            0 if v == 0 => "N".into(),
            2 => "km/h".into(),
            5 => format!("{}.{}", v / 10, v % 10),
            9 | 10 => format!("{}.{} 100", v / 10, v % 10),
            11 => format!("{}.{:03}", v / 1000, v % 1000),
            _ => v.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Sample {
        Sample {
            gear: -1,
            kmh: -12.5,
            rpm: 4050.0,
            trip: 9.96,
            boost: 1.1,
            gas: 1.5,
            crashes: 0,
            shake: 0.0,
        }
    }
    #[test]
    fn displays_and_reload() {
        let mut d = Instruments::default();
        assert_eq!(d.update(sample(), 0.0), 4095);
        for (i, expected) in [
            "R", "13", "km/h", "4050", "9", "10.0", "110", "100", "41", "37.5 100", "34.0 100",
            "0.000",
        ]
        .iter()
        .enumerate()
        {
            assert_eq!(d.text(i), *expected);
        }
        assert_eq!(d.update(sample(), 0.01), 0);
        d.invalidate();
        assert_eq!(d.update(sample(), 0.01), 4095);
    }
    #[test]
    fn limits_and_crash() {
        let mut d = Instruments::default();
        d.update(
            Sample {
                gear: 0,
                boost: -0.125,
                rpm: 9000.0,
                crashes: 1,
                ..sample()
            },
            0.02,
        );
        assert_eq!(d.text(0), "N");
        assert_eq!(d.text(6), "-12");
        assert_eq!(d.text(9), "75.0 100");
        assert_eq!(d.text(10), "0.0 100");
        assert_eq!(d.text(11), "0.624");
        assert!(d.map_due(33.0));
        assert!(!d.map_due(65.0));
    }
    #[test]
    fn contact_and_curb_shake() {
        let mut d = Instruments::default();
        // Darbe teması: sarsıntı 1.0 → opaklık 0.65 (simulation.js p.shake = 1).
        assert_eq!(d.update(Sample { shake: 1.0, ..sample() }, 0.0), 4095);
        assert_eq!(d.text(11), "0.650");
        // 0.25 sn sönüm: 1.0 - 2*0.25 = 0.5 → 0.325.
        d.update(Sample { shake: 0.0, ..sample() }, 0.25);
        assert_eq!(d.text(11), "0.325");
        // Kaldırım sürtmesi tabanı yükseltir (bordür 0.15), üstüne çıkmazken
        // sönüm sürer: max(0.5 - 2*0.25, 0.15) = 0.15 → 0.098 (JS String(0.0975)).
        d.update(Sample { shake: 0.15, ..sample() }, 0.25);
        assert_eq!(d.text(11), "0.098");
        // Trafik çarpışması sayacı da tam flaş verir (önceki davranış korunur).
        d.update(Sample { crashes: 1, ..sample() }, 0.02);
        assert_eq!(d.text(11), "0.624");
    }
}
