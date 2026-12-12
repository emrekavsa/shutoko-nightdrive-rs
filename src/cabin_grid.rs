//! Kabin lamba görünürlüğü CPU ızgarası.
//!
//! `world_lamps` alıcı yolu (araba + sürücü iç mekânı) her fragmentte her lamba
//! için 6 pencere testi + doku okuyordu (~6 ms). Bunun yerine her karede arabaya
//! en çok ışık veren K lamba seçilir, kabin uzayındaki kaba bir ızgarada pencere
//! testleri CPU'da pişirilir; fragment tek üçlü-doğrusal okuma yapar.
//!
//! Matematik `cabin_visibility.wgsl` ile birebir aynı formüllerdir (f32); tek
//! fark uzamsal enterpolasyondur. Güneş/ay analitik yolda kalır, alıcı-dışı
//! (harita/trafik) hücre yürüyüşü değişmez.

use crate::map::ManifestLight;

/// Izgara başına lamba (shader top-K listesiyle aynı sıra).
/// Yoğun sahnede bile ilk 16, toplam katkının ~%90'ını verir; kalanı mesh
/// difüzüne gömülür (A/B ile doğrulandı).
pub const GRID_K: usize = 16;
/// Izgara çözünürlüğü (kabin uzayı).
pub const GX: usize = 8;
pub const GY: usize = 6;
pub const GZ: usize = 10;
pub const GRID_PTS: usize = GX * GY * GZ;
/// Lamba başına vec4: 4 kayıt + ızgara.
pub const LAMP_BLOCK: usize = 4 + GRID_PTS / 4;
/// Ay/güneş bölgesi (düğüm başına 1 float, R32 düğüm dizimiyle aynı sıra).
pub const SUN_PTS: usize = GRID_PTS;
pub const SUN_BLOCK: usize = SUN_PTS / 4;
/// Tampon boyutu (vec4): 4 başlık + K blok + ay + güneş.
pub const BUF_VEC4S: usize = 4 + GRID_K * LAMP_BLOCK + 2 * SUN_BLOCK;

#[derive(Clone, Copy, Default)]
struct LampStatic {
    pos: [f32; 3],
    color: [f32; 3],
    /// min(180, 125*brightness) — paketleyiciyle aynı.
    factor: f32,
    inv_r2: f32,
    cone_dir: [f32; 3],
    cos_inner: f32,
    cos_outer: f32,
    has_cone: bool,
    always_on: bool,
}

pub struct CabinGrid {
    db: Vec<LampStatic>,
    planes: Vec<f32>,
    rects: Vec<f32>,
    masks: Vec<u8>,
    has_cabin: bool,
    buf: Vec<f32>,
}

impl CabinGrid {
    pub fn new() -> Self {
        Self {
            db: Vec::new(),
            planes: Vec::new(),
            rects: Vec::new(),
            masks: Vec::new(),
            has_cabin: false,
            buf: vec![0.0; BUF_VEC4S * 4],
        }
    }

    /// Manifest ışıklarından statik tablo (bir kez; paketleyici kuralları).
    pub fn set_db(&mut self, lights: &[ManifestLight]) {
        self.db.clear();
        for l in lights {
            if l.brightness <= 0.0 || l.range <= 0.0 {
                continue;
            }
            let outer = (l.outer_angle.unwrap_or(180.0) as f64).clamp(0.0, 180.0);
            let inner = (l.inner_angle.unwrap_or(outer as f32) as f64).clamp(0.0, outer);
            let outer_cos = (outer * std::f64::consts::PI / 360.0).cos();
            let inner_cos = (outer_cos + 0.00001)
                .max((inner * std::f64::consts::PI / 360.0).cos());
            self.db.push(LampStatic {
                pos: l.position,
                color: l.color,
                factor: (125.0 * l.brightness as f64).min(180.0) as f32,
                inv_r2: (1.0 / (l.range as f64 * l.range as f64)) as f32,
                cone_dir: l.direction.unwrap_or([0.0, 0.0, 0.0]),
                cos_inner: inner_cos as f32,
                cos_outer: outer_cos as f32,
                has_cone: l.direction.is_some(),
                always_on: l.condition == "ALWAYS_ON",
            });
        }
    }

    pub fn db_len(&self) -> usize {
        self.db.len()
    }

    /// Kabin kopyası (pencereler, maskeler). Yoksa ızgara üretilmez.
    pub fn set_cabin(&mut self, planes: &[f32], rects: &[f32], masks: &[u8]) {
        self.planes = planes.to_vec();
        self.rects = rects.to_vec();
        self.masks = masks.to_vec();
        self.has_cabin = self.planes.len() >= 72 && self.rects.len() >= 24 && self.masks.len() >= 6 * 64 * 64;
    }

    pub fn clear_cabin(&mut self) {
        self.has_cabin = false;
        self.planes.clear();
        self.rects.clear();
        self.masks.clear();
    }

    /// Bir karelik kayıt+ızgara tamponu. `anchor_*`: shader ankrajıyla aynı
    /// (frame.native_pos.xz, y=0). `night_frac`: 1-daylight. `sun_moon`: [(dir, rgb)]
    /// ay ve güneş için (rgb toplamı 0 ise ızgara sıfırlanır). Döner: yazılan lamba sayısı.
    pub fn update(
        &mut self,
        anchor_x: f32,
        anchor_z: f32,
        car_x: f32,
        car_y: f32,
        car_z: f32,
        night_frac: f32,
        amb_min: [f32; 3],
        amb_size: [f32; 3],
        sun_moon: [([f32; 3], [f32; 3]); 2],
    ) -> usize {
        // Başlık: (sayı, GX, GY, GZ) + min + size. Sayı sonda yazılır.
        self.buf[0] = 0.0;
        self.buf[1] = GX as f32;
        self.buf[2] = GY as f32;
        self.buf[3] = GZ as f32;
        self.buf[4..7].copy_from_slice(&amb_min);
        self.buf[8..11].copy_from_slice(&amb_size);
        self.buf[12] = (4 + GRID_K * LAMP_BLOCK) as f32; // ay/güneş bölgesi tabanı (vec4)
        if !self.has_cabin || self.db.is_empty() {
            return 0;
        }
        // Top-K: arabada en güçlüler (izotropik skor; koni fragmentte).
        let mut top: [(f32, usize); GRID_K] = [(-1.0, usize::MAX); GRID_K];
        for (i, l) in self.db.iter().enumerate() {
            let power = if l.always_on { 1.0 } else { night_frac };
            if power <= 0.0 {
                continue;
            }
            let dx = l.pos[0] - car_x;
            let dy = l.pos[1] - car_y;
            let dz = l.pos[2] - car_z;
            let d2 = dx * dx + dy * dy + dz * dz;
            let lum = 0.2126 * l.color[0] + 0.7152 * l.color[1] + 0.0722 * l.color[2];
            let score = l.factor * lum * power / (1.0 + d2);
            if score > top[GRID_K - 1].0 {
                top[GRID_K - 1] = (score, i);
                let mut j = GRID_K - 1;
                while j > 0 && top[j].0 > top[j - 1].0 {
                    top.swap(j, j - 1);
                    j -= 1;
                }
            }
        }
        let mut count = 0usize;
        for (score, i) in top {
            if i == usize::MAX || score <= 0.0 {
                break;
            }
            let l = self.db[i];
            let power = if l.always_on { 1.0 } else { night_frac };
            let base = (4 + count * LAMP_BLOCK) * 4;
            {
                let r = &mut self.buf[base..base + 16 + GRID_PTS];
                r[0] = l.pos[0];
                r[1] = l.pos[1];
                r[2] = l.pos[2];
                r[3] = l.inv_r2;
                r[4] = l.color[0] * l.factor;
                r[5] = l.color[1] * l.factor;
                r[6] = l.color[2] * l.factor;
                r[7] = power;
                r[8] = l.cone_dir[0];
                r[9] = l.cone_dir[1];
                r[10] = l.cone_dir[2];
                r[11] = 0.0;
                r[12] = if l.has_cone { l.cos_inner } else { -2.0 };
                r[13] = l.cos_outer;
                r[14] = 0.0;
                r[15] = 0.0;
            }
            Self::eval_grid(
                &self.planes,
                &self.rects,
                &self.masks,
                l,
                anchor_x,
                anchor_z,
                amb_min,
                amb_size,
                &mut self.buf[base + 16..base + 16 + GRID_PTS],
            );
            count += 1;
        }
        self.buf[0] = count as f32;
        // Ay/güneş oklüzyonu: düğüm başına yön sabit (uzak ışık).
        let sun_base = (4 + GRID_K * LAMP_BLOCK) * 4;
        for (s, (dir, rgb)) in sun_moon.iter().enumerate() {
            let base = sun_base + s * SUN_PTS;
            if rgb[0] + rgb[1] + rgb[2] <= 0.0 {
                self.buf[base..base + SUN_PTS].fill(0.0);
                continue;
            }
            let il = 1.0 / (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).max(1e-12).sqrt();
            let d = [dir[0] * il, dir[1] * il, dir[2] * il];
            let mut n = 0usize;
            for lz in 0..GZ {
                for ly in 0..GY {
                    for lx in 0..GX {
                        let gx = amb_min[0] + amb_size[0] * (lx as f32 / (GX - 1) as f32);
                        let gy = amb_min[1] + amb_size[1] * (ly as f32 / (GY - 1) as f32);
                        let gz = amb_min[2] + amb_size[2] * (lz as f32 / (GZ - 1) as f32);
                        self.buf[base + n] =
                            windows(&self.planes, &self.rects, &self.masks, [gx, gy, gz], d, 100000.0);
                        n += 1;
                    }
                }
            }
        }
        count
    }

    /// Güçten bağımsız salt oklüzyon ızgarası (0..1).
    fn eval_grid(
        planes: &[f32],
        rects: &[f32],
        masks: &[u8],
        l: LampStatic,
        anchor_x: f32,
        anchor_z: f32,
        amb_min: [f32; 3],
        amb_size: [f32; 3],
        out: &mut [f32],
    ) {
        let mut n = 0usize;
        for lz in 0..GZ {
            for ly in 0..GY {
                for lx in 0..GX {
                    let gx = amb_min[0] + amb_size[0] * (lx as f32 / (GX - 1) as f32);
                    let gy = amb_min[1] + amb_size[1] * (ly as f32 / (GY - 1) as f32);
                    let gz = amb_min[2] + amb_size[2] * (lz as f32 / (GZ - 1) as f32);
                    // Shader ile aynı: native = ankraj + G*axes, axes=(-1,1,-1).
                    let nx = anchor_x - gx;
                    let ny = gy;
                    let nz = anchor_z - gz;
                    let dx = l.pos[0] - nx;
                    let dy = l.pos[1] - ny;
                    let dz = l.pos[2] - nz;
                    let d2 = dx * dx + dy * dy + dz * dz;
                    let dist = d2.max(0.000001).sqrt();
                    let dir = [dx / dist, dy / dist, dz / dist];
                    out[n] = windows(planes, rects, masks, [gx, gy, gz], dir, dist);
                    n += 1;
                }
            }
        }
    }

    pub fn upload_len(&self) -> usize {
        BUF_VEC4S * 4
    }

    pub fn upload_data(&self) -> &[f32] {
        &self.buf
    }
}

fn gaps_of(planes: &[f32], o: [f32; 3]) -> [f32; 6] {
    let mut g = [0.0f32; 6];
    for i in 0..6 {
        let b = i * 12;
        g[i] = planes[b + 3]
            - (planes[b] * o[0] + planes[b + 1] * o[1] + planes[b + 2] * o[2]);
    }
    g
}

fn mask_at(masks: &[u8], layer: usize, u: f32, v: f32) -> f32 {
    let x = (u * 63.0).clamp(0.0, 63.0);
    let y = (v * 63.0).clamp(0.0, 63.0);
    let x0 = x.floor() as usize;
    let y0 = y.floor() as usize;
    let x1 = (x0 + 1).min(63);
    let y1 = (y0 + 1).min(63);
    let base = layer * 4096;
    let at = |xx: usize, yy: usize| masks[base + yy * 64 + xx] as f32 / 255.0;
    let fx = x - x0 as f32;
    let fy = y - y0 as f32;
    at(x0, y0) * (1.0 - fx) * (1.0 - fy)
        + at(x1, y0) * fx * (1.0 - fy)
        + at(x0, y1) * (1.0 - fx) * fy
        + at(x1, y1) * fx * fy
}

fn window(planes: &[f32], rects: &[f32], masks: &[u8], i: usize, o: [f32; 3], dir: [f32; 3], gap: f32, dist: f32) -> f32 {
    let b = i * 12;
    let outward =
        planes[b] * dir[0] + planes[b + 1] * dir[1] + planes[b + 2] * dir[2];
    let t = gap / outward.max(0.001);
    if outward <= 0.001 || t <= 0.0 || t >= dist {
        return 0.0;
    }
    let hx = o[0] + dir[0] * t;
    let hy = o[1] + dir[1] * t;
    let hz = o[2] + dir[2] * t;
    let u = planes[b + 4] * hx + planes[b + 5] * hy + planes[b + 6] * hz + planes[b + 7];
    let v = planes[b + 8] * hx + planes[b + 9] * hy + planes[b + 10] * hz + planes[b + 11];
    if u < 0.0 || u > 1.0 || v < 0.0 || v > 1.0 {
        return 0.0;
    }
    // params.y == 0 (set_cabin_lighting yalnız params[0] yazar).
    let r = &rects[i * 4..i * 4 + 4];
    if u >= r[0] && u <= r[2] && v >= r[1] && v <= r[3] {
        return 1.0;
    }
    mask_at(masks, i, u, v)
}

fn windows(planes: &[f32], rects: &[f32], masks: &[u8], o: [f32; 3], dir: [f32; 3], dist: f32) -> f32 {
    let g = gaps_of(planes, o);
    let mut vis = 0.0f32;
    for i in 0..6 {
        let v = window(planes, rects, masks, i, o, dir, g[i], dist);
        if v > vis {
            vis = v;
        }
    }
    vis
}

impl Default for CabinGrid {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tek pencere +X'e bakar, maske hep 1: öne bakan yön açık, arkası kapalı.
    fn one_window() -> CabinGrid {
        let mut g = CabinGrid::new();
        // planes: 6 pencere × 12 float. Pencere 0: normal +X, merkez (1,0,0);
        // u ekseni +Y (v: -1..1 → uv 0..1), v ekseni +Z.
        let mut planes = vec![0.0f32; 72];
        planes[0..4].copy_from_slice(&[1.0, 0.0, 0.0, 1.0]);
        planes[4..8].copy_from_slice(&[0.0, 0.5, 0.0, 0.5]);
        planes[8..12].copy_from_slice(&[0.0, 0.0, 0.5, 0.5]);
        g.planes = planes;
        g.rects = vec![0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
            0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        g.masks = vec![255u8; 6 * 64 * 64];
        g.has_cabin = true;
        g
    }

    #[test]
    fn window_open_and_closed_directions() {
        let g = one_window();
        // gap: düzlem x=1, origin x=0 → 1.0
        let gaps = gaps_of(&g.planes, [0.0, 0.0, 0.0]);
        assert!((gaps[0] - 1.0).abs() < 1e-6);
        // +X yönü: pencereye varır (t=1), uv merkezde → rect 1.0
        assert!((window(&g.planes, &g.rects, &g.masks, 0, [0.0, 0.0, 0.0], [1.0, 0.0, 0.0], gaps[0], 100.0) - 1.0).abs() < 1e-4);
        // -X yönü: outward<0 → 0
        assert_eq!(window(&g.planes, &g.rects, &g.masks, 0, [0.0, 0.0, 0.0], [-1.0, 0.0, 0.0], gaps[0], 100.0), 0.0);
        // Kapalı pencereler (normal 0): 0
        assert_eq!(windows(&g.planes, &g.rects, &g.masks, [0.0, 0.0, 0.0], [1.0, 0.0, 0.0], 100.0), 1.0);
        assert_eq!(windows(&g.planes, &g.rects, &g.masks, [0.0, 0.0, 0.0], [-1.0, 0.0, 0.0], 100.0), 0.0);
    }

    #[test]
    fn mask_bilinear_midpoint() {
        let mut g = one_window();
        // sol yarı 0, sağ yarı 255
        for layer in 0..6 {
            for y in 0..64 {
                for x in 0..64 {
                    g.masks[layer * 4096 + y * 64 + x] = if x >= 32 { 255 } else { 0 };
                }
            }
        }
        // rect'i daralt ki maske okunsun
        g.rects[0] = 0.0; g.rects[1] = 0.0; g.rects[2] = 0.0; g.rects[3] = 0.0;
        let v = mask_at(&g.masks, 0, 0.5, 0.5);
        assert!((v - 0.5).abs() < 0.02, "v={v}");
    }

    #[test]
    fn update_selects_nearest_and_fills_header() {
        let mut g = one_window();
        g.db = vec![
            LampStatic { pos: [100.0, 0.0, 0.0], color: [1.0, 1.0, 1.0], factor: 100.0, inv_r2: 1.0 / 625.0,
                cone_dir: [0.0, 0.0, 0.0], cos_inner: 0.0, cos_outer: 0.0, has_cone: false, always_on: true },
            LampStatic { pos: [3.0, 0.0, 0.0], color: [1.0, 0.0, 0.0], factor: 100.0, inv_r2: 1.0 / 625.0,
                cone_dir: [0.0, 0.0, 0.0], cos_inner: 0.0, cos_outer: 0.0, has_cone: false, always_on: true },
        ];
        let n = g.update(0.0, 0.0, 0.0, 0.0, 0.0, 1.0, [-2.0, -2.0, -2.0], [4.0, 4.0, 4.0],
            [([1.0, 0.0, 0.0], [1.0, 1.0, 1.0]), ([0.0, 1.0, 0.0], [0.0, 0.0, 0.0])]);
        assert_eq!(n, 2);
        assert_eq!(g.buf[0] as usize, 2);
        // İlk kayıt en yakın (kırmızı) lamba olmalı.
        assert_eq!(g.buf[16 + 0], 3.0);
        assert_eq!(g.buf[16 + 5], 0.0); // g kanal
        // Ay bölgesi doldu (rgb>0), güneş bölgesi sıfır.
        let sun_base = (4 + GRID_K * LAMP_BLOCK) * 4;
        assert!((g.buf[12] as usize) == sun_base / 4);
        assert!(g.buf[sun_base..sun_base + SUN_PTS].iter().any(|&v| v > 0.0));
        assert!(g.buf[sun_base + SUN_PTS..sun_base + 2 * SUN_PTS].iter().all(|&v| v == 0.0));
    }
}
