//! weather-particles.js SourceWeatherParticles: Pure LCS kar ve kül için iki kanal (550 + 550 nokta).
//! WebGPU'da Three `Points` 1 piksellik nokta listesidir (boyut yok sayılır); çizim de nokta listesi.

fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    v.max(lo).min(hi)
}

pub struct Channel {
    pub count: usize,
    /// xyz × count
    pub positions: Vec<f32>,
    seed: u32,
    phase: f64,
    pub visible: bool,
    pub opacity: f32,
}

pub struct WeatherParticles {
    pub snow: Channel,
    pub ash: Channel,
}

pub struct ParticleInput {
    pub dt: f64,
    pub camera: [f64; 3],
    pub snow: f64,
    pub snow_size: f64,
    pub ash: f64,
    pub ash_size: f64,
    pub wind_x: f64,
    pub wind_z: f64,
    pub wind_speed: f64,
    pub outdoor: f64,
    /// performance.now() (ms)
    pub now_ms: f64,
}

impl Channel {
    fn new(count: usize, seed_offset: u32) -> Self {
        let mut c = Channel { count, positions: vec![0.0; count * 3], seed: 0x359u32.wrapping_add(seed_offset), phase: seed_offset as f64, visible: false, opacity: 0.0 };
        for i in 0..count {
            c.respawn(i, 0.0, 0.0, 0.0, true);
        }
        c
    }

    fn random(&mut self) -> f64 {
        self.seed = (1664525u64.wrapping_mul(self.seed as u64).wrapping_add(1013904223) & 0xffff_ffff) as u32;
        self.seed as f64 / 4294967296.0
    }

    fn respawn(&mut self, index: usize, x: f64, y: f64, z: f64, initial: bool) {
        let o = index * 3;
        let rx = self.random();
        self.positions[o] = (x + (rx - 0.5) * 42.0) as f32;
        let ry = if initial { self.random() * 24.0 } else { 14.0 + self.random() * 10.0 };
        self.positions[o + 1] = (y + ry) as f32;
        let rz = self.random();
        self.positions[o + 2] = (z + (rz - 0.5) * 42.0) as f32;
    }

    fn update(&mut self, amount: f64, size: f64, i: &ParticleInput, is_ash: bool) {
        let _ = size; // PointsMaterial.size WebGPU Points'te etkisiz (1 px)
        let amount = clamp(if amount.is_finite() { amount } else { 0.0 }, 0.0, 1.0);
        self.visible = amount > 0.002 && i.outdoor > 0.02;
        if !self.visible {
            self.opacity = 0.0;
            return;
        }
        self.opacity = (amount * i.outdoor * if is_ash { 0.38 } else { 0.76 }) as f32;
        let speed = (if is_ash { 0.7 } else { 1.2 }) + i.wind_speed * if is_ash { 0.2 } else { 0.35 };
        let fall = (if is_ash { 1.1 } else { 2.0 }) + amount * if is_ash { 0.6 } else { 2.4 };
        let dt_step = i.dt.max(0.0).min(0.08);
        let drift_x = (i.wind_x * speed + 0.12 * (i.now_ms * 0.00022 + self.phase).sin()) * dt_step;
        let drift_z = i.wind_z * speed * dt_step;
        let half = 21.0;
        let (cx, cy, cz) = (i.camera[0], i.camera[1], i.camera[2]);
        for n in 0..self.count {
            let j = n * 3;
            self.positions[j] += drift_x as f32;
            let r = self.random();
            self.positions[j + 1] -= (fall * (0.35 + r * 0.65) * dt_step) as f32;
            self.positions[j + 2] += drift_z as f32;
            if (self.positions[j + 1] as f64) < cy - 3.0 || (self.positions[j] as f64 - cx).abs() > half || (self.positions[j + 2] as f64 - cz).abs() > half {
                self.respawn(n, cx, cy, cz, false);
            }
        }
    }
}

impl WeatherParticles {
    pub fn new() -> Self {
        Self { snow: Channel::new(550, 0), ash: Channel::new(550, 1) }
    }

    pub fn update(&mut self, i: &ParticleInput) {
        self.snow.update(i.snow, i.snow_size, i, false);
        self.ash.update(i.ash, i.ash_size, i, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(snow: f64, ash: f64, outdoor: f64) -> ParticleInput {
        ParticleInput { dt: 0.016, camera: [0.0, 1.0, 0.0], snow, snow_size: 0.3, ash, ash_size: 0.3, wind_x: 0.2, wind_z: 0.5, wind_speed: 3.0, outdoor, now_ms: 1000.0 }
    }

    #[test]
    fn hidden_when_dry_or_indoors() {
        let mut p = WeatherParticles::new();
        p.update(&input(0.0, 0.0, 1.0));
        assert!(!p.snow.visible && !p.ash.visible);
        p.update(&input(1.0, 1.0, 0.01));
        assert!(!p.snow.visible);
    }

    #[test]
    fn snow_falls_and_respawns_near_camera() {
        let mut p = WeatherParticles::new();
        let before = p.snow.positions[1];
        p.update(&input(1.0, 0.0, 1.0));
        assert!(p.snow.visible && (p.snow.opacity - 0.76).abs() < 1e-6);
        assert!(p.snow.positions[1] < before || p.snow.positions[1] > 13.0);
        for _ in 0..2000 {
            p.update(&input(1.0, 0.0, 1.0));
        }
        for n in 0..p.snow.count {
            assert!((p.snow.positions[n * 3] as f64).abs() < 60.0);
        }
    }
}
