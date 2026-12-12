//! Referans src/tire-smoke.js: 120 CPU parçacığı, tek çizim (Points). Kuru zeminde de patinajda çalışır.
const COUNT: usize = 120;

pub struct TireSmoke {
    pub positions: [[f32; 4]; COUNT],
    life: [f32; COUNT],
    vel: [[f32; 3]; COUNT],
    cursor: usize,
    rng: u32,
    pub alive: bool,
}

impl TireSmoke {
    pub fn new() -> Self {
        Self { positions: [[0.0, -1000.0, 0.0, 0.0]; COUNT], life: [0.0; COUNT], vel: [[0.0; 3]; COUNT], cursor: 0, rng: 0x9E37_79B9, alive: false }
    }

    fn random(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        (self.rng >> 8) as f32 / 16_777_216.0
    }

    fn emit(&mut self, x: f32, y: f32, z: f32, strength: f32) {
        let n = 4.min(1 + (strength * 3.0).floor() as usize);
        for _ in 0..n {
            let i = self.cursor;
            self.cursor = (self.cursor + 1) % COUNT;
            let (a, b, c, d, e, f, g) = (self.random(), self.random(), self.random(), self.random(), self.random(), self.random(), self.random());
            self.positions[i] = [x + (a - 0.5) * 1.2, y + b * 0.3, z + (c - 0.5) * 1.2, 0.0];
            self.vel[i] = [(d - 0.5) * 1.5, 0.8 + e * 1.2, (f - 0.5) * 1.5];
            self.life[i] = 0.9 + g * 0.9;
        }
    }

    /// tire-smoke.js update(dt, emitting, x, y, z)
    pub fn update(&mut self, dt: f32, emitting: f32, x: f32, y: f32, z: f32) {
        if emitting > 0.0 {
            self.emit(x, y, z, emitting);
        }
        let mut alive = 0;
        for i in 0..COUNT {
            if self.life[i] <= 0.0 {
                self.positions[i][1] = -1000.0;
                continue;
            }
            self.life[i] -= dt;
            alive += 1;
            for k in 0..3 {
                self.positions[i][k] += self.vel[i][k] * dt;
            }
        }
        self.alive = alive > 0;
    }
}
