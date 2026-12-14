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
/// 3D `R8Unorm` kabin atlası: 18 dilim × (8 × 6 × 12).
/// Dilim 0..15 = lamba 0..15 (seçili değilse 0), 16 = ay, 17 = güneş.
/// Her dilimde `lz_pad = 0` `lz = 0`'ı kopyalar, `lz_pad = 1..=10`
/// `lz = 0..=9`'u taşır, `lz_pad = 11` `lz = 9`'u kopyalar (12 derinlik,
/// üçlü-doğrusal kenar kıskaçları için).
pub const ATLAS_SLICES: usize = 18;
pub const ATLAS_LZ: usize = 12;
pub const ATLAS_D: usize = ATLAS_SLICES * ATLAS_LZ;
pub const ATLAS_BYTES: usize = GX * GY * ATLAS_D;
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
    /// 3D `R8Unorm` atlas (`ATLAS_BYTES = 8 * 6 * 216 = 10368` bayt).
    pub atlas: Vec<u8>,
    /// Geçici tanı anahtarı: true ise ızgara sayısı 0 yazılır, shader
    /// pencere-başına ışın geri-dönüş yolunu kullanır (JS ile aynı matematik).
    pub force_fallback: bool,
    /// Önceki karede seçili lamba indisleri (db sırası). lighting.js
    /// WorldLighting.candidates() ile aynı ×1.15 incumbency bonusu için.
    sel: Vec<usize>,
}

fn xform_point(m: &[[f32; 4]; 4], p: [f32; 3]) -> [f32; 3] {
    [
        m[0][0] * p[0] + m[1][0] * p[1] + m[2][0] * p[2] + m[3][0],
        m[0][1] * p[0] + m[1][1] * p[1] + m[2][1] * p[2] + m[3][1],
        m[0][2] * p[0] + m[1][2] * p[1] + m[2][2] * p[2] + m[3][2],
    ]
}

fn xform_dir(m: &[[f32; 4]; 4], d: [f32; 3]) -> [f32; 3] {
    [
        m[0][0] * d[0] + m[1][0] * d[1] + m[2][0] * d[2],
        m[0][1] * d[0] + m[1][1] * d[1] + m[2][1] * d[2],
        m[0][2] * d[0] + m[1][2] * d[1] + m[2][2] * d[2],
    ]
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
            atlas: vec![0u8; ATLAS_BYTES],
            force_fallback: false,
            sel: Vec::new(),
        }
    }

    /// Manifest ışıklarından statik tablo (bir kez; paketleyici kuralları).
    /// İndisler değiştiğinden bekleyen incumbency bonusu sıfırlanır.
    pub fn set_db(&mut self, lights: &[ManifestLight]) {
        self.db.clear();
        self.sel.clear();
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
    /// ay ve güneş için (rgb toplamı 0 ise ızgara sıfırlanır). `w2c`: dünya→kabin
    /// (araç-kök uzayı) dönüşümü, sütun-ana (glam to_cols_array_2d) — GPU'daki
    /// cabin.world_to_cabin ile aynı matris. Lamba/ay-güneş yönleri bu matrisle
    /// kabin uzayına taşınır; pencere testleri aksi halde yanlış uzayda yapılır
    /// (dönmüş araçta oklüzyon bozulur). Döner: yazılan lamba sayısı.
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
        w2c: [[f32; 4]; 4],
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
            self.atlas.fill(0);
            return 0;
        }
        // Izgara düğüm noktaları + pencere gap'leri lamba/güneş/ay yönünden
        // bağımsızdır (yalnız origin): kare başına bir kez pişir, tüm lamba +
        // ay/güneş oklüzyonunda yeniden kullan. gaps_of f32 işlem sırası
        // korunur → bit-exact; yalnızca tekrarlı hesap kalkar.
        let mut origins = [[0.0f32; 3]; GRID_PTS];
        let mut gap_cache = [[0.0f32; 6]; GRID_PTS];
        {
            let mut n = 0usize;
            for lz in 0..GZ {
                for ly in 0..GY {
                    for lx in 0..GX {
                        let o = [
                            amb_min[0] + amb_size[0] * (lx as f32 / (GX - 1) as f32),
                            amb_min[1] + amb_size[1] * (ly as f32 / (GY - 1) as f32),
                            amb_min[2] + amb_size[2] * (lz as f32 / (GZ - 1) as f32),
                        ];
                        origins[n] = o;
                        gap_cache[n] = gaps_of(&self.planes, o);
                        n += 1;
                    }
                }
            }
        }
        // Top-K: arabada en güçlüler. Skor, referans lighting.js
        // WorldLighting.score ile aynı şekildir: menzil düşüşü
        // (falloff+.002)/(1+d2); falloff shader kesme formülüyle birebir
        // ((1-(d/r)^4)^2), menzil-dışı lamba katkısı 0 olduğundan seçimi
        // kirletmez. Koni skorda yoktur (JS'de de yok); shader her fragmentte
        // kesin uygular. Seçili lambaya ×1.15 incumbency bonusu (JS candidates):
        // marjinal skor geçişleri üyelik devirmez, açık ara güçlü rakip devreder.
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
            let r2 = d2 * l.inv_r2;
            let f = (1.0 - r2 * r2).max(0.0);
            let falloff = f * f;
            let lum = 0.2126 * l.color[0] + 0.7152 * l.color[1] + 0.0722 * l.color[2];
            let mut score = l.factor * lum * power * (falloff + 0.002) / (1.0 + d2);
            if self.sel.contains(&i) {
                score *= 1.15;
            }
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
        let mut next_sel = Vec::with_capacity(GRID_K);
        for (score, i) in top {
            if i == usize::MAX || score <= 0.0 {
                break;
            }
            next_sel.push(i);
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
                &origins,
                &gap_cache,
                &w2c,
                &mut self.buf[base + 16..base + 16 + GRID_PTS],
            );
            count += 1;
        }
        self.sel = next_sel;
        if self.force_fallback {
            // Tanı: ay/güneş ızgaraları pişer, yalnız lamba sayısı 0 yazılır;
            // shader lamba katkısında pencere-başına ışın geri-dönüş yolunu kullanır.
            self.buf[0] = 0.0;
        } else {
            self.buf[0] = count as f32;
        }
        // Ay/güneş oklüzyonu: düğüm başına yön sabit (uzak ışık).
        let sun_base = (4 + GRID_K * LAMP_BLOCK) * 4;
        for (s, (dir, rgb)) in sun_moon.iter().enumerate() {
            let base = sun_base + s * SUN_PTS;
            if rgb[0] + rgb[1] + rgb[2] <= 0.0 {
                self.buf[base..base + SUN_PTS].fill(0.0);
                continue;
            }
            let il = 1.0 / (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).max(1e-12).sqrt();
            let dw = [dir[0] * il, dir[1] * il, dir[2] * il];
            // Uzak ışık yönü dünya uzayındadır; pencere testleri kabin uzayında yapılır.
            let dc = xform_dir(&w2c, dw);
            let ilc = 1.0 / (dc[0] * dc[0] + dc[1] * dc[1] + dc[2] * dc[2]).max(1e-12).sqrt();
            let d = [dc[0] * ilc, dc[1] * ilc, dc[2] * ilc];
            let mut n = 0usize;
            for o in origins.iter() {
                self.buf[base + n] =
                    windows_with_gaps(&self.planes, &self.rects, &self.masks, *o, d, gap_cache[n], 100000.0);
                n += 1;
            }
        }
        self.bake_atlas(count);
        count
    }

    /// Güçten bağımsız salt oklüzyon ızgarası (0..1). Shader geri-dönüş
    /// yoluyla aynı matematik: lamba dünya konumu kabin uzayına taşınır,
    /// yön/uzaklık kabin uzayında hesaplanır (world_lights.wgsl `receiver &&
    /// grid_cnt == 0` dalı ve cabin_visibility.wgsl ile birebir).
    fn eval_grid(
        planes: &[f32],
        rects: &[f32],
        masks: &[u8],
        l: LampStatic,
        anchor_x: f32,
        anchor_z: f32,
        origins: &[[f32; 3]; GRID_PTS],
        gap_cache: &[[f32; 6]; GRID_PTS],
        w2c: &[[f32; 4]; 4],
        out: &mut [f32],
    ) {
        // Lamba manifest konumu native uzaydadır; önce dünyaya çevir
        // (shader: native = ankraj + dünya*axes, axes=(-1,1,-1)), sonra kabine taşı.
        let lw = [
            (l.pos[0] - anchor_x) * -1.0,
            l.pos[1],
            (l.pos[2] - anchor_z) * -1.0,
        ];
        let lc = xform_point(w2c, lw);
        for n in 0..GRID_PTS {
            let o = origins[n];
            let dx = lc[0] - o[0];
            let dy = lc[1] - o[1];
            let dz = lc[2] - o[2];
            let d2 = dx * dx + dy * dy + dz * dz;
            let dist = d2.max(0.000001).sqrt();
            let dir = [dx / dist, dy / dist, dz / dist];
            out[n] = windows_with_gaps(planes, rects, masks, o, dir, gap_cache[n], dist);
        }
    }

    pub fn upload_len(&self) -> usize {
        BUF_VEC4S * 4
    }

    /// 3D `R8Unorm` atlas görünümü (`ATLAS_BYTES` bayt).
    pub fn atlas_u8(&self) -> &[u8] {
        &self.atlas
    }

    /// `buf` ızgaralarından 3D atlası pişirir (`update()` sonunda çağrılır).
    /// Düzen: 18 dilim × (8 × 6 × 12); dilim `s = 0..15` lamba `s`
    /// (seçili değilse 0), `16` = ay, `17` = güneş. Her dilimde
    /// `lz_pad = 0` → `lz = 0`, `1..=10` → `lz = 0..=9`, `11` → `lz = 9`.
    fn bake_atlas(&mut self, count: usize) {
        self.atlas.fill(0);
        let quant = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        for s in 0..GRID_K {
            if s >= count {
                break;
            }
            let base = (4 + s * LAMP_BLOCK) * 4 + 16;
            for lz_pad in 0..ATLAS_LZ {
                let lz_src = lz_pad.saturating_sub(1).min(GZ - 1);
                for ly in 0..GY {
                    for lx in 0..GX {
                        let n = (lz_src * GY + ly) * GX + lx;
                        let z = s * ATLAS_LZ + lz_pad;
                        self.atlas[(z * GY + ly) * GX + lx] = quant(self.buf[base + n]);
                    }
                }
            }
        }
        let sun_base = (4 + GRID_K * LAMP_BLOCK) * 4;
        for (k, slice) in [(0usize, GRID_K), (1usize, GRID_K + 1)] {
            let base = sun_base + k * SUN_PTS;
            for lz_pad in 0..ATLAS_LZ {
                let lz_src = lz_pad.saturating_sub(1).min(GZ - 1);
                for ly in 0..GY {
                    for lx in 0..GX {
                        let n = (lz_src * GY + ly) * GX + lx;
                        let z = slice * ATLAS_LZ + lz_pad;
                        self.atlas[(z * GY + ly) * GX + lx] = quant(self.buf[base + n]);
                    }
                }
            }
        }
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

#[allow(dead_code)] // yalnız test/prob yolunda doğrudan çağrılır; üretim yolu windows_with_gaps kullanır.
fn windows(planes: &[f32], rects: &[f32], masks: &[u8], o: [f32; 3], dir: [f32; 3], dist: f32) -> f32 {
    windows_with_gaps(planes, rects, masks, o, dir, gaps_of(planes, o), dist)
}

/// Önceden pişmiş gap ile pencere görünürlüğü. `windows` ile bit-exact:
/// gap f32 bitleri aynen taşınır, `window` çağrı sırası ve işlemler aynıdır.
fn windows_with_gaps(
    planes: &[f32],
    rects: &[f32],
    masks: &[u8],
    o: [f32; 3],
    dir: [f32; 3],
    gaps: [f32; 6],
    dist: f32,
) -> f32 {
    let mut vis = 0.0f32;
    for i in 0..6 {
        let v = window(planes, rects, masks, i, o, dir, gaps[i], dist);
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
            [([1.0, 0.0, 0.0], [1.0, 1.0, 1.0]), ([0.0, 1.0, 0.0], [0.0, 0.0, 0.0])],
            [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]]);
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

    #[test]
    fn update_transforms_lamp_into_cabin_space() {
        // Pencere +X'e bakar (merkez (1,0,0)); lamba native [10,0,0], ankraj (0,0):
        // dünya konumu [-10,0,0] olur. Kimlik dönüşümünde pencerenin arkasında
        // kalır (oklüzyon 0); 180° Y dönüşümünde pencereye döner (oklüzyon ~1).
        // Dönüşümsüz eski pişirme iki durumda da aynı (yanlış) değeri üretirdi.
        let lamp = || LampStatic { pos: [10.0, 0.0, 0.0], color: [1.0, 1.0, 1.0], factor: 100.0, inv_r2: 1.0 / 2500.0,
            cone_dir: [0.0, 0.0, 0.0], cos_inner: 0.0, cos_outer: 0.0, has_cone: false, always_on: true };
        let max_occ = |w2c: [[f32; 4]; 4]| {
            let mut g = one_window();
            g.db = vec![lamp()];
            let n = g.update(0.0, 0.0, 0.0, 0.0, 0.0, 1.0, [-2.0, -2.0, -2.0], [4.0, 4.0, 4.0],
                [([0.0, 0.0, 0.0], [0.0, 0.0, 0.0]), ([0.0, 0.0, 0.0], [0.0, 0.0, 0.0])], w2c);
            assert_eq!(n, 1);
            g.buf[16 + 16..16 + 16 + GRID_PTS].iter().cloned().fold(0.0f32, f32::max)
        };
        let ident = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];
        let rot_y180 = [[-1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, -1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];
        assert_eq!(max_occ(ident), 0.0, "arka lambanın oklüzyonu 0 olmalı");
        let max_rot = max_occ(rot_y180);
        assert!(max_rot > 0.9, "pencereye dönen lamba açık olmalı, max={max_rot}");
    }

    use crate::map::ManifestLight;

    fn ident() -> [[f32; 4]; 4] {
        [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0],
         [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]]
    }

    fn no_sun() -> [([f32; 3], [f32; 3]); 2] {
        [([0.0, 0.0, 0.0], [0.0, 0.0, 0.0]), ([0.0, 0.0, 0.0], [0.0, 0.0, 0.0])]
    }

    /// Seçili lambaların manifest x konumları (kayıt sırasıyla).
    fn selected_xs(g: &CabinGrid) -> Vec<f32> {
        let n = g.buf[0] as usize;
        (0..n).map(|k| g.buf[(4 + k * LAMP_BLOCK) * 4]).collect()
    }

    #[test]
    fn range_gates_selection() {
        // Uzak parlak lamba menzil dışında (shader katkısı birebir 0:
        // ratio=d2*inv_r2=4>=1 → continue); yakın sönük lamba menzilde.
        // Menzil-ağırlıklı skor (lighting.js WorldLighting.score) yakını seçmeli.
        let mut g = one_window();
        g.db = vec![
            LampStatic { pos: [40.0, 0.0, 0.0], color: [1.0, 1.0, 1.0], factor: 180.0, inv_r2: 1.0 / 400.0,
                cone_dir: [0.0, 0.0, 0.0], cos_inner: 0.0, cos_outer: 0.0, has_cone: false, always_on: true },
            LampStatic { pos: [3.0, 0.0, 0.0], color: [1.0, 1.0, 1.0], factor: 1.0, inv_r2: 1.0 / 400.0,
                cone_dir: [0.0, 0.0, 0.0], cos_inner: 0.0, cos_outer: 0.0, has_cone: false, always_on: true },
        ];
        let n = g.update(0.0, 0.0, 0.0, 0.0, 0.0, 1.0, [-2.0, -2.0, -2.0], [4.0, 4.0, 4.0],
            no_sun(), ident());
        assert_eq!(n, 2, "boş yuva varken menzil-dışı lamba da tutulur (JS .002 kalıntısı)");
        let xs = selected_xs(&g);
        assert_eq!(xs[0], 3.0, "menzildeki yakın lamba birinci olmalı, xs={xs:?}");
    }

    #[test]
    fn incumbency_hysteresis() {
        // lighting.js: aktif lamba skoruna ×1.15. %7 daha güçlü rakip
        // yerinden etmemeli; açık ara güçlü rakip etmeli. Bonus yalnız
        // sınırda anlamlıdır: 15 çıpa + A/B 16. yuva için dövüşür.
        let mk = |x: f32| LampStatic { pos: [x, 0.0, 0.0], color: [1.0, 1.0, 1.0], factor: 100.0,
            inv_r2: 1.0 / 2500.0, cone_dir: [0.0, 0.0, 0.0], cos_inner: 0.0, cos_outer: 0.0,
            has_cone: false, always_on: true };
        let mut g = one_window();
        let mut db = vec![mk(5.0), mk(-6.0)];
        db.extend(std::iter::repeat_with(|| mk(5.5)).take(15));
        g.db = db;
        let amb_min = [-2.0, -2.0, -2.0];
        let amb_size = [4.0, 4.0, 4.0];
        g.update(0.0, 0.0, 0.0, 0.0, 0.0, 1.0, amb_min, amb_size, no_sun(), ident());
        assert_eq!(selected_xs(&g)[0], 5.0);
        // Araba -0.6'ya kayar: B ham skorda %7 önde ama seçili değil;
        // bonuslu A kalmalı (B bir çıpanın yuvasını alsa da birinci A).
        g.update(0.0, 0.0, -0.6, 0.0, 0.0, 1.0, amb_min, amb_size, no_sun(), ident());
        let xs = selected_xs(&g);
        assert_eq!(xs.len(), 16);
        assert_eq!(xs[0], 5.0, "marjinal rakip birinciyi yerinden etmemeli");
        // Araba -3'e kayar: B açık ara önde, devir olmalı.
        g.update(0.0, 0.0, -3.0, 0.0, 0.0, 1.0, amb_min, amb_size, no_sun(), ident());
        assert_eq!(selected_xs(&g)[0], -6.0, "açık ara güçlü rakip devralmalı");
    }

    /// Kabin merkezindeki (kabin uzayı origin) kesin shader katkısı:
    /// kayıtlı lamba başına cutoff/d2 zayıflaması × tam pencere görünürlüğü.
    fn probe_total(g: &CabinGrid, anchor_x: f32, anchor_z: f32) -> f32 {
        let n = g.buf[0] as usize;
        let mut tot = 0.0f32;
        for k in 0..n {
            let base = (4 + k * LAMP_BLOCK) * 4;
            let (px, py, pz) = (g.buf[base], g.buf[base + 1], g.buf[base + 2]);
            let inv = g.buf[base + 3];
            let (r, gg, b) = (g.buf[base + 4], g.buf[base + 5], g.buf[base + 6]);
            let power = g.buf[base + 7];
            let lw = [(px - anchor_x) * -1.0, py, (pz - anchor_z) * -1.0];
            let d2 = lw[0] * lw[0] + lw[1] * lw[1] + lw[2] * lw[2];
            let ratio = d2 * inv;
            if ratio >= 1.0 || power <= 0.0 {
                continue;
            }
            let cutoff = (1.0 - ratio * ratio) * (1.0 - ratio * ratio);
            let dist = d2.max(0.000001).sqrt();
            let dir = [lw[0] / dist, lw[1] / dist, lw[2] / dist];
            let lum = 0.2126 * r + 0.7152 * gg + 0.0722 * b;
            let tone = 1.0 / (1.0 + lum * cutoff * power / dist.max(0.01f32).powi(2) / 8.0);
            let vis = windows(&g.planes, &g.rects, &g.masks, [0.0, 0.0, 0.0], dir, dist);
            tot += lum * cutoff * power / dist.max(0.01f32).powi(2) * tone * vis;
        }
        tot
    }

    #[test]
    fn oscillation_churn_and_shock() {
        // 15 çıpa lamba (hep seçilir) + sınırda berabere A/B (biri görünür,
        // biri pencere arkasında). Araba ±0.5 m salınır: ham skorlar her
        // sıfır geçişinde el değiştirir. Histerezis sıfır devir + süreklilik vermeli.
        let mut g = one_window();
        let mut lights = Vec::new();
        for i in 0..15 {
            lights.push(ManifestLight {
                position: [2.0 + i as f32, 1.0, 0.0], color: [1.0, 1.0, 1.0],
                brightness: 1.2, range: 25.0, condition: "ALWAYS_ON".to_string(),
                direction: None, outer_angle: None, inner_angle: None,
            });
        }
        for x in [26.0, -26.0] {
            lights.push(ManifestLight {
                position: [x, 1.0, 0.0], color: [1.0, 1.0, 1.0],
                brightness: 1.44, range: 60.0, condition: "ALWAYS_ON".to_string(),
                direction: None, outer_angle: None, inner_angle: None,
            });
        }
        g.set_db(&lights);
        let amb_min = [-2.0, -2.0, -2.0];
        let amb_size = [4.0, 4.0, 4.0];
        let frames = 120usize;
        let mut swaps = 0usize;
        let mut prev: Vec<f32> = Vec::new();
        let mut max_delta = 0.0f32;
        let mut prev_tot = 0.0f32;
        for k in 0..frames {
            let car_x = 0.5 * (2.0 * std::f32::consts::PI * 3.0 * k as f32 / frames as f32).sin();
            g.update(0.0, 0.0, car_x, 0.0, 0.0, 1.0, amb_min, amb_size, no_sun(), ident());
            let xs = selected_xs(&g);
            assert_eq!(xs.len(), 16, "17 adaydan 16'sı seçilmeli");
            if k > 0 && xs != prev {
                swaps += 1;
            }
            prev = xs;
            let tot = probe_total(&g, 0.0, 0.0);
            if k > 0 {
                max_delta = max_delta.max((tot - prev_tot).abs());
            }
            prev_tot = tot;
        }
        eprintln!("churn: {swaps} devir / {frames} kare, maks kare-arası prob sıçraması: {max_delta:.4}");
        assert_eq!(swaps, 0, "salınım sınırda devir üretmemeli");
        assert!(max_delta < 0.02, "prob sürekliliği bozulmamalı, max_delta={max_delta}");
    }

    #[test]
    fn update_stays_cheap() {
        // 300 lambalı gerçekçi DB ile kare maliyeti: FPS fedası yok.
        let mut g = one_window();
        let lights: Vec<ManifestLight> = (0..300)
            .map(|i| ManifestLight {
                position: [-150.0 + i as f32, 6.0, (i % 7) as f32 * 3.0],
                color: [1.0, 0.9, 0.8], brightness: 1.0, range: 30.0,
                condition: String::new(), direction: None, outer_angle: None, inner_angle: None,
            })
            .collect();
        g.set_db(&lights);
        let amb_min = [-2.0, -2.0, -2.0];
        let amb_size = [4.0, 4.0, 4.0];
        let t0 = std::time::Instant::now();
        let iters = 60u32;
        for k in 0..iters {
            g.update(0.0, 0.0, k as f32 * 0.5, 0.0, 0.0, 1.0, amb_min, amb_size, no_sun(), ident());
        }
        let avg_us = t0.elapsed().as_micros() as f64 / iters as f64;
        eprintln!("cabin_grid.update ort: {avg_us:.1} µs/kare (300 lamba, 16×480 pişirme)");
        assert!(avg_us < 2000.0, "kare bütçesi aşılmamalı: {avg_us:.1} µs");
    }

    #[test]
    fn hoisted_gaps_bit_exact() {
        // Hoist kanıtı: update() içindeki ön-pişmiş gap önbelleği, eski
        // desendeki lamba/güneş başına gaps_of tekrarıyla bit-bit aynı
        // çıktıyı üretmeli. Referans: aynı formüllerle doğrudan windows().
        let mut g = one_window();
        let lights: Vec<ManifestLight> = (0..40)
            .map(|i| ManifestLight {
                position: [-20.0 + i as f32, 6.0, (i % 7) as f32 * 3.0],
                color: [1.0, 0.9, 0.8], brightness: 1.0, range: 30.0,
                condition: String::new(), direction: None, outer_angle: None, inner_angle: None,
            })
            .collect();
        g.set_db(&lights);
        let amb_min = [-2.0, -2.0, -2.0];
        let amb_size = [4.0, 4.0, 4.0];
        let anchor = (3.0f32, -7.0f32);
        let sun: [([f32; 3], [f32; 3]); 2] = [
            ([0.3, -1.0, 0.2], [0.8, 0.9, 1.0]),
            ([-0.5, -0.4, 0.7], [1.0, 0.6, 0.3]),
        ];
        // Dönmüş araç: kabin uzayı kimlik değil.
        let w2c = [
            [0.0, 0.0, 1.0, 0.0], [0.0, 1.0, 0.0, 0.0],
            [-1.0, 0.0, 0.0, 0.0], [5.0, 0.0, -2.0, 1.0],
        ];
        let n = g.update(anchor.0, anchor.1, 1.0, 0.5, -2.0, 0.9,
            amb_min, amb_size, sun, w2c);
        assert!(n > 0);
        let cnt = g.buf[0] as usize;
        assert_eq!(cnt, n);
        // Eski desen: düğüm başına gaps_of + windows, lamba başına yeniden.
        let mut m = 0usize;
        for lz in 0..GZ {
            for ly in 0..GY {
                for lx in 0..GX {
                    let o = [
                        amb_min[0] + amb_size[0] * (lx as f32 / (GX - 1) as f32),
                        amb_min[1] + amb_size[1] * (ly as f32 / (GY - 1) as f32),
                        amb_min[2] + amb_size[2] * (lz as f32 / (GZ - 1) as f32),
                    ];
                    // Önbellek gap'i doğrudan hesapla aynı olmalı (bit-bit).
                    let direct = gaps_of(&g.planes, o);
                    for k in 0..cnt {
                        let base = (4 + k * LAMP_BLOCK) * 4;
                        let (px, py, pz) = (g.buf[base], g.buf[base + 1], g.buf[base + 2]);
                        let lw = [(px - anchor.0) * -1.0, py, (pz - anchor.1) * -1.0];
                        let lc = xform_point(&w2c, lw);
                        let (dx, dy, dz) = (lc[0] - o[0], lc[1] - o[1], lc[2] - o[2]);
                        let d2 = dx * dx + dy * dy + dz * dz;
                        let dist = d2.max(0.000001).sqrt();
                        let dir = [dx / dist, dy / dist, dz / dist];
                        let expect = windows(&g.planes, &g.rects, &g.masks, o, dir, dist);
                        let got = g.buf[base + 16 + m];
                        assert_eq!(got.to_bits(), expect.to_bits(),
                            "lamba {k} düğüm {m}: hoist bit-exact olmalı");
                        // Önbellek varyantı da aynı kapıyı vermeli.
                        let cached = windows_with_gaps(
                            &g.planes, &g.rects, &g.masks, o, dir, direct, dist);
                        assert_eq!(cached.to_bits(), expect.to_bits());
                    }
                    m += 1;
                }
            }
        }
        // Ay/güneş bölgesi: uzak yön + aynı düğüm gap'leri.
        let sun_base = (4 + GRID_K * LAMP_BLOCK) * 4;
        for (s, (dir, _)) in sun.iter().enumerate() {
            let base = sun_base + s * SUN_PTS;
            let il = 1.0 / (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).max(1e-12).sqrt();
            let dw = [dir[0] * il, dir[1] * il, dir[2] * il];
            let dc = xform_dir(&w2c, dw);
            let ilc = 1.0 / (dc[0] * dc[0] + dc[1] * dc[1] + dc[2] * dc[2]).max(1e-12).sqrt();
            let d = [dc[0] * ilc, dc[1] * ilc, dc[2] * ilc];
            let mut mm = 0usize;
            for lz in 0..GZ {
                for ly in 0..GY {
                    for lx in 0..GX {
                        let o = [
                            amb_min[0] + amb_size[0] * (lx as f32 / (GX - 1) as f32),
                            amb_min[1] + amb_size[1] * (ly as f32 / (GY - 1) as f32),
                            amb_min[2] + amb_size[2] * (lz as f32 / (GZ - 1) as f32),
                        ];
                        let expect = windows(&g.planes, &g.rects, &g.masks, o, d, 100000.0);
                        assert_eq!(g.buf[base + mm].to_bits(), expect.to_bits(),
                            "güneş/ay {s} düğüm {mm}: hoist bit-exact olmalı");
                        mm += 1;
                    }
                }
            }
        }
    }

    #[test]
    fn atlas_dims_padding_and_quant() {
        let mut g = one_window();
        g.db = vec![
            LampStatic { pos: [3.0, 0.0, 0.0], color: [1.0, 1.0, 1.0], factor: 100.0, inv_r2: 1.0 / 625.0,
                cone_dir: [0.0, 0.0, 0.0], cos_inner: 0.0, cos_outer: 0.0, has_cone: false, always_on: true },
        ];
        let n = g.update(0.0, 0.0, 0.0, 0.0, 0.0, 1.0, [-2.0, -2.0, -2.0], [4.0, 4.0, 4.0],
            [([1.0, 0.0, 0.0], [1.0, 1.0, 1.0]), ([0.0, 1.0, 0.0], [0.5, 0.5, 0.5])],
            ident());
        assert_eq!(n, 1);
        let a = g.atlas_u8();
        assert_eq!(a.len(), 8 * 6 * 216, "atlas 10368 bayt olmalı");
        assert_eq!(a.len(), ATLAS_BYTES);
        let at = |s: usize, lz_pad: usize, ly: usize, lx: usize| {
            a[((s * ATLAS_LZ + lz_pad) * GY + ly) * GX + lx]
        };
        // Kuantizasyon: dilim 0, (lz=0..9) buf ile birebir eşleşmeli.
        let base = (4 + 0 * LAMP_BLOCK) * 4 + 16;
        for lz in 0..GZ {
            for ly in 0..GY {
                for lx in 0..GX {
                    let n = (lz * GY + ly) * GX + lx;
                    let expect = (g.buf[base + n].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                    assert_eq!(at(0, lz + 1, ly, lx), expect,
                        "lamba dilim kuantizasyonu birebir olmalı (lz={lz})");
                }
            }
        }
        // Dolgu: lz_pad=0 → lz=0, lz_pad=11 → lz=9.
        for ly in 0..GY {
            for lx in 0..GX {
                assert_eq!(at(0, 0, ly, lx), at(0, 1, ly, lx), "lz_pad=0, lz=0'ı kopyalamalı");
                assert_eq!(at(0, 11, ly, lx), at(0, 10, ly, lx), "lz_pad=11, lz=9'u kopyalamalı");
            }
        }
        // Seçili olmayan lamba dilimleri sıfır.
        for s in 1..GRID_K {
            for lz_pad in 0..ATLAS_LZ {
                for ly in 0..GY {
                    for lx in 0..GX {
                        assert_eq!(at(s, lz_pad, ly, lx), 0, "seçili olmayan dilim sıfır olmalı (s={s})");
                    }
                }
            }
        }
        // Ay (16) ve güneş (17) buf ile eşleşmeli.
        let sun_base = (4 + GRID_K * LAMP_BLOCK) * 4;
        let mut moon_nonzero = false;
        for lz_pad in 0..ATLAS_LZ {
            let lz_src = lz_pad.saturating_sub(1).min(GZ - 1);
            for ly in 0..GY {
                for lx in 0..GX {
                    let n = (lz_src * GY + ly) * GX + lx;
                    let e_moon = (g.buf[sun_base + n].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                    let e_sun = (g.buf[sun_base + SUN_PTS + n].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                    assert_eq!(at(16, lz_pad, ly, lx), e_moon, "ay dilimi buf ile eşleşmeli");
                    assert_eq!(at(17, lz_pad, ly, lx), e_sun, "güneş dilimi buf ile eşleşmeli");
                    moon_nonzero |= at(16, lz_pad, ly, lx) != 0;
                }
            }
        }
        assert!(moon_nonzero, "ay yönünde açık pencere varken ay dilimi sıfır kalmamalı");
    }
}
