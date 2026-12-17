//! web/car-loader.js portu (tarayıcıdan bağımsız kısım): R35 GLB'sini ayrıştırır, malzemeleri, düğüm hiyerarşisini,
//! ayna/far/silecek/direksiyon/kadran bağlantılarını ve mesh kovalarını motora `CarSink` üzerinden verir.
//! Tuval/görüntü çözme (WebP, AO, yazı atlası, halo atlası) tarayıcı API'si gerektirdiğinden `web/car-textures.js` içinde kalır.
use crate::meshopt;
use crate::glass_rain as glass_rain_math;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};

pub const CAR_MIRROR_MAT_BASE_OFFSET: usize = 10;

pub trait CarSink {
    fn add_car_material(&mut self, json: &str);
    fn add_car_mesh(&mut self, material_id: u32, part_group: u8, vertices: &[u8], indices: &[u8], cockpit_hidden: bool, cockpit_ext_hidden: bool);
    fn set_paddle_clip(&mut self, slot: usize, json: &str);
    fn set_wiper_clip(&mut self, side: usize, json: &str);
    fn set_wheel_node(&mut self, idx: usize, parent: &[f32], world: &[f32]);
    fn set_steer_pivot(&mut self, x: f32, y: f32, z: f32);
    fn set_steer_axis(&mut self, x: f32, y: f32, z: f32);
    fn set_needle_pivot(&mut self, kind: u8, x: f32, y: f32, z: f32);
    fn set_needle_axis(&mut self, kind: u8, x: f32, y: f32, z: f32);
    fn cabin_add_window(&mut self, positions: &[f64], indices: &[u32]);
    fn cabin_build(&mut self) -> bool;
    fn set_headlight_anchors(&mut self, l: [f32; 3], r: [f32; 3]);
    /// Gösterge kümesi (DISPLAY_GEAR) ve EVC ekranı konumu (model uzayı); kabin dolgu ışığı için. Varsayılan: yok say.
    fn set_gauge_anchors(&mut self, _cluster: [f32; 3], _evc: Option<[f32; 3]>) {}
    /// ?dark ibre halesi: ibre mesh'inin model uzayı uçları (a, b) ve o uçlardaki yarı genişlik. kind: 0 rpm, 1 hız, 2 yakıt, 3 su.
    fn set_needle_segment(&mut self, _kind: u8, _a: [f32; 3], _b: [f32; 3], _wa: f32, _wb: f32) {}
    /// Kadran düzlemi ışığı: ibre pivotu ve dönme ekseni (model uzayı).
    fn set_needle_dial(&mut self, _kind: u8, _pivot: [f32; 3], _axis: [f32; 3]) {}
    fn set_mirror_bounds(&mut self, idx: usize, min: [f32; 3], max: [f32; 3]);
    fn set_mirror_geometry(&mut self, idx: u32, c: [f32; 3], n: [f32; 3]);
    fn add_wheel_halo(&mut self, led: u32, material_id: u32, vertices: &[u8]);
    fn invalidate_instruments(&mut self);
    fn mark_car_display_texture(&mut self, id: u32);
    fn upload_blank_nav(&mut self, id: u32, width: u32, height: u32);
}

// ---------------------------------------------------------------- glass-spec.js

#[derive(Clone, Debug)]
pub struct GlassSpec {
    pub ior: f64,
    pub film_ior: f64,
    pub thickness_mult: f64,
    pub profile_fix: f64,
    pub desaturate: f64,
    pub brightness: Option<f64>,
}

fn ini_sections(text: &str) -> Vec<(String, HashMap<String, String>)> {
    let mut out: Vec<(String, HashMap<String, String>)> = Vec::new();
    for raw in text.lines() {
        let line = match raw.find(';') { Some(i) => &raw[..i], None => raw }.trim();
        if line.is_empty() { continue; }
        if line.starts_with('[') && line.ends_with(']') {
            out.push((line[1..line.len() - 1].trim().to_string(), HashMap::new()));
        } else if let Some(cur) = out.last_mut() {
            if let Some(eq) = line.find('=') {
                if eq > 0 { cur.1.insert(line[..eq].trim().to_lowercase(), line[eq + 1..].trim().to_string()); }
            }
        }
    }
    out
}

pub fn parse_material_glass(text: &str) -> Vec<(String, GlassSpec)> {
    let mut out: Vec<(String, GlassSpec)> = Vec::new();
    for (name, values) in ini_sections(text) {
        if !name.eq_ignore_ascii_case("Material_Glass") { continue; }
        let names: Vec<String> = values.get("materials").map(|s| s.as_str()).unwrap_or("")
            .split(',').map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).collect();
        if names.is_empty() { continue; }
        let get = |k: &str| values.get(k).and_then(|v| if v.is_empty() { None } else { v.trim().parse::<f64>().ok().filter(|x| x.is_finite()) });
        let ior = get("ior").unwrap_or(1.5);
        let spec = GlassSpec {
            ior,
            film_ior: get("filmior").unwrap_or(ior),
            thickness_mult: get("thicknessmult").unwrap_or(1.0),
            profile_fix: get("profilefix").unwrap_or(0.04),
            desaturate: get("desaturate").unwrap_or(0.0),
            brightness: get("brightnessadjustment"),
        };
        for n in names {
            if let Some(slot) = out.iter_mut().find(|(k, _)| *k == n) { slot.1 = spec.clone(); } else { out.push((n, spec.clone())); }
        }
    }
    out
}

fn f0_from_ior(ior: f64) -> f64 { ((ior - 1.0) / (ior + 1.0)).powi(2) }
fn f90_from_ior(ior: f64) -> f64 { (50.0 * f0_from_ior(ior)).clamp(0.0, 1.0) }

// ---------------------------------------------------------------- animasyonlar (ACAN)

#[derive(Clone, Default)]
pub struct Track { pub name: String, pub frames: Vec<[f32; 10]> }
pub type Animations = HashMap<String, Vec<Track>>;

pub fn decode_car_animations(buf: &[u8]) -> Result<Animations, String> {
    let u32at = |o: usize| u32::from_le_bytes(buf[o..o + 4].try_into().unwrap());
    let u16at = |o: usize| u16::from_le_bytes(buf[o..o + 2].try_into().unwrap()) as usize;
    if buf.len() < 16 { return Err("Truncated ACAN animation archive".into()); }
    if u32at(0) != 0x4e414341 { return Err("Invalid ACAN magic".into()); }
    if u32at(4) != 1 { return Err(format!("Unsupported ACAN version: {}", u32at(4))); }
    let (clip_count, total_floats) = (u32at(8) as usize, u32at(12) as usize);
    let mut off = 16usize;
    let mut meta: Vec<(String, Vec<(String, usize, usize)>)> = Vec::new();
    for _ in 0..clip_count {
        let c_len = u16at(off); off += 2;
        let clip = String::from_utf8_lossy(&buf[off..off + c_len]).into_owned(); off += c_len;
        off += 4; // version
        let track_count = u32at(off) as usize; off += 4;
        let mut tracks = Vec::with_capacity(track_count);
        for _ in 0..track_count {
            let t_len = u16at(off); off += 2;
            let name = String::from_utf8_lossy(&buf[off..off + t_len]).into_owned(); off += t_len;
            let frame_count = u32at(off) as usize; off += 4;
            let stored = u32at(off) as usize; off += 4;
            tracks.push((name, frame_count, stored));
        }
        meta.push((clip, tracks));
    }
    let float_offset = (off + 3) & !3;
    if float_offset + total_floats * 4 > buf.len() { return Err("Corrupted ACAN float payload".into()); }
    let float = |i: usize| f32::from_le_bytes(buf[float_offset + i * 4..float_offset + i * 4 + 4].try_into().unwrap());
    let mut cursor = 0usize;
    let mut out = Animations::new();
    for (clip, tracks) in meta {
        let mut list = Vec::new();
        for (name, frame_count, stored) in tracks {
            if frame_count == 0 || stored == 0 { list.push(Track { name, frames: vec![] }); continue; }
            let read = |c: usize| -> [f32; 10] { std::array::from_fn(|k| float(c + k)) };
            let frames = if stored == 1 {
                let single = read(cursor); cursor += 10; vec![single; frame_count]
            } else {
                (0..frame_count).map(|_| { let f = read(cursor); cursor += 10; f }).collect()
            };
            list.push(Track { name, frames });
        }
        out.insert(clip, list);
    }
    Ok(out)
}

/// Eski animations.json yedeği: { clip: { tracks: [{ name, frames: [[..10]] }] } }.
pub fn animations_from_json(v: &Value) -> Animations {
    let mut out = Animations::new();
    if let Some(map) = v.as_object() {
        for (clip, c) in map {
            let tracks = c["tracks"].as_array().map(|t| t.iter().map(|t| Track {
                name: t["name"].as_str().unwrap_or("").to_string(),
                frames: t["frames"].as_array().map(|f| f.iter().map(|fr| {
                    std::array::from_fn(|k| fr.get(k).and_then(|x| x.as_f64()).unwrap_or(0.0) as f32)
                }).collect()).unwrap_or_default(),
            }).collect()).unwrap_or_default();
            out.insert(clip.clone(), tracks);
        }
    }
    out
}

// ---------------------------------------------------------------- matris yardımcıları

pub type Mat = [f32; 16];

pub fn mat4_mul(a: &Mat, b: &Mat) -> Mat {
    let mut o = [0f32; 16];
    for c in 0..4 {
        for r in 0..4 {
            o[c * 4 + r] = (a[r] as f64 * b[c * 4] as f64
                + a[4 + r] as f64 * b[c * 4 + 1] as f64
                + a[8 + r] as f64 * b[c * 4 + 2] as f64
                + a[12 + r] as f64 * b[c * 4 + 3] as f64) as f32;
        }
    }
    o
}

fn mat4_from_trs(t: [f64; 3], q: [f64; 4], s: [f64; 3]) -> Mat {
    let [x, y, z, w] = q;
    let (x2, y2, z2) = (x + x, y + y, z + z);
    let (xx, xy, xz) = (x * x2, x * y2, x * z2);
    let (yy, yz, zz) = (y * y2, y * z2, z * z2);
    let (wx, wy, wz) = (w * x2, w * y2, w * z2);
    let [sx, sy, sz] = s;
    [
        ((1.0 - (yy + zz)) * sx) as f32, ((xy + wz) * sx) as f32, ((xz - wy) * sx) as f32, 0.0,
        ((xy - wz) * sy) as f32, ((1.0 - (xx + zz)) * sy) as f32, ((yz + wx) * sy) as f32, 0.0,
        ((xz + wy) * sz) as f32, ((yz - wx) * sz) as f32, ((1.0 - (xx + yy)) * sz) as f32, 0.0,
        t[0] as f32, t[1] as f32, t[2] as f32, 1.0,
    ]
}

fn arr_f64<const N: usize>(v: &Value, default: [f64; N]) -> [f64; N] {
    match v.as_array() {
        Some(a) => std::array::from_fn(|i| a.get(i).and_then(|x| x.as_f64()).unwrap_or(default[i])),
        None => default,
    }
}

pub fn node_local_matrix(n: &Value) -> Mat {
    if let Some(m) = n.get("matrix").and_then(|m| m.as_array()) {
        return std::array::from_fn(|i| m.get(i).and_then(|x| x.as_f64()).unwrap_or(0.0) as f32);
    }
    mat4_from_trs(arr_f64(&n["translation"], [0.0; 3]), arr_f64(&n["rotation"], [0.0, 0.0, 0.0, 1.0]), arr_f64(&n["scale"], [1.0; 3]))
}

pub fn transform_point(m: &Mat, x: f64, y: f64, z: f64) -> [f64; 3] {
    [
        m[0] as f64 * x + m[4] as f64 * y + m[8] as f64 * z + m[12] as f64,
        m[1] as f64 * x + m[5] as f64 * y + m[9] as f64 * z + m[13] as f64,
        m[2] as f64 * x + m[6] as f64 * y + m[10] as f64 * z + m[14] as f64,
    ]
}

pub fn transform_normal(m: &Mat, x: f64, y: f64, z: f64) -> [f64; 3] {
    let nx = m[0] as f64 * x + m[4] as f64 * y + m[8] as f64 * z;
    let ny = m[1] as f64 * x + m[5] as f64 * y + m[9] as f64 * z;
    let nz = m[2] as f64 * x + m[6] as f64 * y + m[10] as f64 * z;
    let l = hypot3(nx, ny, nz);
    let l = if l == 0.0 { 1.0 } else { l };
    [nx / l, ny / l, nz / l]
}

/// V8 `Math.hypot` (ölçekli, Kahan toplamlı) — sqrt(x²+y²+z²) son bitte farklı çıkabilir.
pub fn hypot3(x: f64, y: f64, z: f64) -> f64 { hypot(&[x, y, z]) }

pub fn hypot(v: &[f64]) -> f64 {
    let v: Vec<f64> = v.iter().map(|a| a.abs()).collect();
    let max = v.iter().cloned().fold(0.0, f64::max);
    if max == 0.0 { return 0.0; }
    let (mut sum, mut comp) = (0.0f64, 0.0f64);
    for a in v.iter().copied() { let n = a / max; let summand = n * n - comp; let prelim = sum + summand; comp = (prelim - sum) - summand; sum = prelim; }
    sum.sqrt() * max
}

fn srgb_to_linear(v: f64) -> f64 { if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } }

// ---------------------------------------------------------------- ad eşleştiriciler (JS düzenli ifadelerinin karşılığı)

fn ci_eq(a: &str, b: &str) -> bool { a.eq_ignore_ascii_case(b) }
fn ci_starts(name: &str, prefix: &str) -> bool { name.len() >= prefix.len() && name.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes()) }
/// `^prefix(?:_\d+)?$` (büyük/küçük harf duyarlı)
fn with_digit_suffix(name: &str, prefix: &str) -> bool {
    match name.strip_prefix(prefix) {
        Some("") => true,
        Some(rest) => rest.strip_prefix('_').map(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit())).unwrap_or(false),
        None => false,
    }
}
fn digits_then<'a>(s: &'a str) -> Option<&'a str> {
    let n = s.bytes().take_while(|b| b.is_ascii_digit()).count();
    if n == 0 { None } else { Some(&s[n..]) }
}

fn is_glass_name(n: &str) -> bool {
    ["EXT_Glass", "INTERNAL_glass", "DASHgLassInt", "Glass_Int", "GlassClear"].iter().any(|g| ci_eq(n, g))
}

/// Gösterge ibresi mesh'i (düz ince şerit): PCA ile uzunluk/genişlik eksenini bulup genişliğe doğru kalınlaştırır (referans ibreler kalın).
/// İbre mesh'inin (model uzayı, v_arr 8'li) uzun ekseni boyunca uçları ve uçlardaki yarı genişlik.
fn needle_segment(v_arr: &[f32], v_count: usize) -> Option<([f32; 3], [f32; 3], f32, f32)> {
    if v_count < 3 { return None; }
    let p = |i: usize| [v_arr[i * 8] as f64, v_arr[i * 8 + 1] as f64, v_arr[i * 8 + 2] as f64];
    let mut c = [0f64; 3];
    for i in 0..v_count { let q = p(i); for a in 0..3 { c[a] += q[a]; } }
    for a in 0..3 { c[a] /= v_count as f64; }
    let mut m = [[0f64; 3]; 3];
    for i in 0..v_count { let q = p(i); let d = [q[0] - c[0], q[1] - c[1], q[2] - c[2]]; for a in 0..3 { for b in 0..3 { m[a][b] += d[a] * d[b]; } } }
    let mut e = [1.0f64, 0.7, 0.3];
    for _ in 0..64 {
        let w = [m[0][0] * e[0] + m[0][1] * e[1] + m[0][2] * e[2], m[1][0] * e[0] + m[1][1] * e[1] + m[1][2] * e[2], m[2][0] * e[0] + m[2][1] * e[1] + m[2][2] * e[2]];
        let l = (w[0] * w[0] + w[1] * w[1] + w[2] * w[2]).sqrt();
        if l < 1e-30 { return None; }
        e = [w[0] / l, w[1] / l, w[2] / l];
    }
    let (mut tmin, mut tmax) = (f64::MAX, f64::MIN);
    let ts: Vec<f64> = (0..v_count).map(|i| { let q = p(i); (q[0] - c[0]) * e[0] + (q[1] - c[1]) * e[1] + (q[2] - c[2]) * e[2] }).collect();
    for &t in &ts { tmin = tmin.min(t); tmax = tmax.max(t); }
    let len = tmax - tmin;
    if len < 1e-5 { return None; }
    // Derinlik ekseni (2. PCA) ve görünen genişlik ekseni l = e x depth; genişlik yalnız l boyunca ölçülür.
    let mut m2 = m;
    let l1 = { let w = [m[0][0] * e[0] + m[0][1] * e[1] + m[0][2] * e[2], m[1][0] * e[0] + m[1][1] * e[1] + m[1][2] * e[2], m[2][0] * e[0] + m[2][1] * e[1] + m[2][2] * e[2]]; w[0] * e[0] + w[1] * e[1] + w[2] * e[2] };
    for a in 0..3 { for b in 0..3 { m2[a][b] -= l1 * e[a] * e[b]; } }
    let mut dp = [0.3f64, 1.0, 0.5];
    for _ in 0..64 {
        let w = [m2[0][0] * dp[0] + m2[0][1] * dp[1] + m2[0][2] * dp[2], m2[1][0] * dp[0] + m2[1][1] * dp[1] + m2[1][2] * dp[2], m2[2][0] * dp[0] + m2[2][1] * dp[1] + m2[2][2] * dp[2]];
        let l = (w[0] * w[0] + w[1] * w[1] + w[2] * w[2]).sqrt();
        if l < 1e-30 { break; }
        dp = [w[0] / l, w[1] / l, w[2] / l];
    }
    let dd = dp[0] * e[0] + dp[1] * e[1] + dp[2] * e[2];
    dp = [dp[0] - dd * e[0], dp[1] - dd * e[1], dp[2] - dd * e[2]];
    let lat = [e[1] * dp[2] - e[2] * dp[1], e[2] * dp[0] - e[0] * dp[2], e[0] * dp[1] - e[1] * dp[0]];
    let ll = (lat[0] * lat[0] + lat[1] * lat[1] + lat[2] * lat[2]).sqrt().max(1e-12);
    let lat = [lat[0] / ll, lat[1] / ll, lat[2] / ll];
    let (mut wa, mut wb) = (0f64, 0f64);
    for i in 0..v_count {
        let q = p(i);
        let r = ((q[0] - c[0]) * lat[0] + (q[1] - c[1]) * lat[1] + (q[2] - c[2]) * lat[2]).abs();
        if ts[i] < tmin + 0.2 * len { wa = wa.max(r); }
        if ts[i] > tmax - 0.2 * len { wb = wb.max(r); }
    }
    let a = [(c[0] + e[0] * tmin) as f32, (c[1] + e[1] * tmin) as f32, (c[2] + e[2] * tmin) as f32];
    let b = [(c[0] + e[0] * tmax) as f32, (c[1] + e[1] * tmax) as f32, (c[2] + e[2] * tmax) as f32];
    Some((a, b, wa as f32, wb as f32))
}

fn thicken_needle(pos: &[f32], factor: f64) -> Vec<f32> {
    let n = pos.len() / 3;
    if n < 3 { return pos.to_vec(); }
    let (mut cx, mut cy, mut cz) = (0f64, 0f64, 0f64);
    for i in 0..n { cx += pos[i * 3] as f64; cy += pos[i * 3 + 1] as f64; cz += pos[i * 3 + 2] as f64; }
    cx /= n as f64; cy /= n as f64; cz /= n as f64;
    let mut c = [[0f64; 3]; 3];
    for i in 0..n {
        let d = [pos[i * 3] as f64 - cx, pos[i * 3 + 1] as f64 - cy, pos[i * 3 + 2] as f64 - cz];
        for a in 0..3 { for b in 0..3 { c[a][b] += d[a] * d[b]; } }
    }
    let power = |m: &[[f64; 3]; 3], start: [f64; 3]| -> [f64; 3] {
        let mut v = start;
        for _ in 0..64 {
            let w = [m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2], m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2], m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2]];
            let l = (w[0] * w[0] + w[1] * w[1] + w[2] * w[2]).sqrt();
            if l < 1e-30 { break; }
            v = [w[0] / l, w[1] / l, w[2] / l];
        }
        v
    };
    let e1 = power(&c, [1.0, 0.7, 0.3]);
    let l1 = { let w = [c[0][0] * e1[0] + c[0][1] * e1[1] + c[0][2] * e1[2], c[1][0] * e1[0] + c[1][1] * e1[1] + c[1][2] * e1[2], c[2][0] * e1[0] + c[2][1] * e1[1] + c[2][2] * e1[2]]; w[0] * e1[0] + w[1] * e1[1] + w[2] * e1[2] };
    let mut c2 = c;
    for a in 0..3 { for b in 0..3 { c2[a][b] -= l1 * e1[a] * e1[b]; } }
    let e2 = power(&c2, [0.3, 1.0, 0.5]);
    // e2'yi e1'e dik tut
    let dot = e2[0] * e1[0] + e2[1] * e1[1] + e2[2] * e1[2];
    let mut e2 = [e2[0] - dot * e1[0], e2[1] - dot * e1[1], e2[2] - dot * e1[2]];
    let el = (e2[0] * e2[0] + e2[1] * e2[1] + e2[2] * e2[2]).sqrt();
    if el < 1e-12 { return pos.to_vec(); }
    e2 = [e2[0] / el, e2[1] / el, e2[2] / el];
    // e2 = kadran normali/derinlik (kama şeklindeki mesh'te derinlik > genişlik); görünen genişlik ekseni e3 = e1 x e2.
    let e2 = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]];
    let mut half = 0f64;
    for i in 0..n {
        let lat = (pos[i * 3] as f64 - cx) * e2[0] + (pos[i * 3 + 1] as f64 - cy) * e2[1] + (pos[i * 3 + 2] as f64 - cz) * e2[2];
        half = half.max(lat.abs());
    }
    // Referans ibresi sivri: pivot (yerel orijin) tarafı kalın, uca doğru incelir.
    // Uç = pivottan e1 boyunca en uzak taraf; kalınlaştırma pivotta tam, uçta tip_k kadar.
    let (mut tmin, mut tmax) = (f64::MAX, f64::MIN);
    for i in 0..n {
        let t = pos[i * 3] as f64 * e1[0] + pos[i * 3 + 1] as f64 * e1[1] + pos[i * 3 + 2] as f64 * e1[2];
        tmin = tmin.min(t); tmax = tmax.max(t);
    }
    let tip = if tmax.abs() >= tmin.abs() { tmax } else { tmin };
    let tip_k = 0.45;
    let mut out = pos.to_vec();
    for i in 0..n {
        let lat = (pos[i * 3] as f64 - cx) * e2[0] + (pos[i * 3 + 1] as f64 - cy) * e2[1] + (pos[i * 3 + 2] as f64 - cz) * e2[2];
        let t = pos[i * 3] as f64 * e1[0] + pos[i * 3 + 1] as f64 * e1[1] + pos[i * 3 + 2] as f64 * e1[2];
        let sfrac = if tip.abs() > 1e-12 { (t / tip).clamp(0.0, 1.0) } else { 0.0 };
        let delta = half * factor * (1.0 - (1.0 - tip_k) * sfrac);
        let sg = if lat >= 0.0 { 1.0 } else { -1.0 };
        for a in 0..3 { out[i * 3 + a] = (pos[i * 3 + a] as f64 + e2[a] * sg * delta) as f32; }
    }
    out
}

fn cabin_part(n: &str) -> bool {
    ["cockpit_hr", "int_cage_hr", "steer_hr", "steering_base", "interior_", "plasticinterio", "seat_l", "seat_r", "arrow_",
     "gear_gauge", "gearazniil", "hksevc", "shiftup", "shiftdown", "small_lcd", "windscreen_ok_int", "glass_lf_ok_int", "glass_rf_ok_int"]
        .iter().any(|p| ci_starts(n, p))
}

fn door_dummy(n: &str) -> bool {
    let l = n.to_ascii_lowercase();
    l == "door_lf_dummy" || l == "door_rf_dummy"
}

fn door_trim(n: &str) -> bool {
    ["int_", "plasticinterior", "vehiclelights_int", "decal_bolt1_int", "decal_grill1_int", "decal_stitch"].iter().any(|p| ci_starts(n, p))
}

fn cabin_window(n: &str) -> bool {
    ["windscreen_ok_ext", "glass_lf_ok_ext", "glass_rf_ok_ext", "windscreen_ok_ext_rear_sides"].iter().any(|p| with_digit_suffix(n, p))
}

fn is_interior_name(n: &str) -> bool {
    if n.starts_with("INT_") || ci_starts(n, "INT_") { return true; }
    let l = n.to_ascii_lowercase();
    ["interior", "seat", "leather", "carpet", "dash", "stitch", "alcantara", "plasticinteriorr", "carbonwheel"].iter().any(|k| l.contains(k))
}

fn remote_hidden_static_part_name(n: &str) -> bool {
    // Uzak R35'te çizilmeyen statik parçalar (donmuş bind-pose gövde dönüşümüyle
    // çizilip direksiyon/yaylanma ile hareket eden tekerleklerin içinden taşanlar):
    // `hub_{lf,rf,lb,rb}_SUB*` (SUSP_* altında, WHEEL_* dış gövde RIM/TYRE/GEO_DISC
    // tekerlek xform'uyla dönerken bunlar gövde xform'uyla donmuş kalır),
    // `suspension*`, `enginebay*`. Gerçek GLB denetimi: hub_SUB* düğümleri
    // WHEEL_LF/RF/LR/RR altında DEĞİL, SUSP altında ayrı dallardır.
    // `lights_front_*`, `m_light_*`, `chassis_a`, `intercooler` uzak araçta
    // görünür kalır (part_group 40). Bu parçalar part_group 42 alır: yerelde
    // gövdeyle çizilir, uzak opak/ayna/şeffaf döngüler `0 | 34..=40` filtresiyle
    // otomatik atlanır.
    let l = n.to_ascii_lowercase();
    let l = l.as_str();
    for side in ["lf", "rf", "lb", "rb"] { if l.starts_with(&format!("hub_{side}_sub")) { return true; } }
    l.starts_with("suspension") || l.starts_with("enginebay")
}
fn static_part_name(n: &str) -> bool {
    let l = n.to_ascii_lowercase();
    let l = l.as_str();
    let lit = ["enginebay", "chassis_sub", "chassis_a", "intercooler", "suspension", "geo_disc_", "tyre_", "f_shake_mu", "lights_front_", "m_light_", "m_lightglass_"];
    if lit.iter().any(|p| l.starts_with(p)) { return true; }
    for side in ["lf", "rf", "lb", "rb"] { if l.starts_with(&format!("hub_{side}_sub")) { return true; } }
    // [38]_T\d+_
    if let Some(rest) = l.strip_prefix('3').or_else(|| l.strip_prefix('8')) {
        if let Some(r) = rest.strip_prefix("_t") { if let Some(r) = digits_then(r) { if r.starts_with('_') { return true; } } }
    }
    if let Some(r) = l.strip_prefix("5_cm") { if let Some(r) = digits_then(r) { if r.starts_with('_') { return true; } } }
    for p in ["024_", "025_", "027_"] { if l.starts_with(p) { return true; } }
    for (p, set) in [("bonnet_ok_sub", "034"), ("bump_front_ok_sub", "013")] {
        if let Some(r) = l.strip_prefix(p) { let mut c = r.chars(); if let (Some(d), Some('_')) = (c.next(), c.next()) { if set.contains(d) { return true; } } }
    }
    if let Some(r) = l.strip_prefix("chassis_ext_ao") {
        if let Some(r) = digits_then(r) { if let Some(r) = r.strip_prefix("_sub") { let mut c = r.chars(); if let (Some(d), Some('_')) = (c.next(), c.next()) { if d == '1' || d == '2' { return true; } } } }
    }
    false
}

const SKIN_TINTS: &[(&str, &str)] = &[]; // eşleştirme `skin_tint_key` içinde

/// Kokpit (`cockpit_view`) ana-pass eleme: sürücü gözünden
/// (`(-0.37, 1.114, 0.237)`, ileriye/yana bakış) ASLA görünmeyen
/// `part_group == 0` dış/arka parça adları.
///
/// Gerçek R35 GLB (`bkxhm-nissan-gtr-21-rb-kit/car.glb`, 807 düğüm)
/// denetimine dayanır — uydurma tahmin değil. Eşleşen gerçek düğümler:
/// `bump_rear_ok_SUB0/1/2/3/4/5/6/7/8/9/10/011/012`,
/// `bump_rear_ok_red_glass_left/right`, `bump_rear_ok_diffuser_glass_red`,
/// `bump_rear_ok_diffuser_light_base`, `boot_ok_SUB0..4`, `boot_ok.011`,
/// `lights_rear_brakes/tail_left/tail_right/ind_left/ind_right/misc_1/misc_2/reverse`,
/// `lights_red_rear_side_left/right`, `lights_bumper_rear_diffuser_red`,
/// `ledrearbrake`, `rear_plate`, `exhaust001` (0-tri kukla).
/// `wing*`/`spoiler*`/`trunk*`/`taillight*` bu GLB'de yoktur ama aynı
/// kural ailesi için ileriye dönük korunur.
///
/// ASLA `true` dönmez: `bonnet*`, `bump_front*`, `lights_front*`,
/// `door*`, `mirror*`, `wiper*`, `glass*`, `windscreen*`, `interior*`,
/// `int_*`, `dash*`, `seat*`, `steer*`, `wheel*`, göstergeler/iğneler/LED'ler
/// (`LED_*`, `ARROW_*`, `gear*`), ön çamurluklar/A-direkleri.
pub fn cockpit_exterior_part_name(n: &str) -> bool {
    let l = n.to_ascii_lowercase();
    let l = l.as_str();
    // Ön/yan camdan görünenler + kokpit parçaları: asla eleme.
    if ["bonnet", "door", "mirror", "wiper", "glass", "windscreen", "interior", "int_", "dash",
        "seat", "steer", "wheel", "led_", "arrow_", "gear", "cockpit", "f_steer", "steering",
        "bump_front", "lights_front", "fender", "pillar"]
        .iter().any(|p| l.starts_with(p))
    {
        return false;
    }
    l.starts_with("bump_rear")
        || l.starts_with("boot")
        || l.starts_with("trunk")
        || l.starts_with("wing")
        || l.starts_with("spoiler")
        || l.starts_with("exhaust")
        || l.starts_with("diffuser")
        || l.contains("_diffuser_")
        || l.starts_with("lights_rear_")
        || l.starts_with("lights_red_rear_")
        || l.starts_with("lights_bumper_rear_")
        || l.starts_with("lights_boot_tail")
        || l.starts_with("ledrearbrake")
        || l.starts_with("taillight")
        || l.starts_with("rear_plate")
}

fn skin_tint_key(n: &str) -> Option<&'static str> {
    let _ = SKIN_TINTS;
    let l = n.to_ascii_lowercase();
    let l = l.as_str();
    if l == "int_interior_leather" { return Some("leather"); }
    if l == "int_interior_perforated" || l == "int_interior_perforated2" || l == "int_interior_fabric" || l == "int_interior_belt" { return Some("leather2"); }
    if l == "int_interior_roof" || l == "int_interior_carpet" || l == "int_alcantara" { return Some("leather3"); }
    if let Some(r) = l.strip_prefix("seat") { if r.bytes().all(|b| b.is_ascii_digit()) { return Some("leather"); } }
    if l == "plasticinteriorr" { return Some("leatherColored"); }
    if ["int_white_nissan_plastic", "int_grey_plastic", "int_plastic_details", "int_plastic_gloss"].contains(&l) { return Some("trimming1"); }
    None
}

fn hex_linear(hex: &str) -> [f64; 3] {
    let h = &hex[hex.len() - 6..];
    std::array::from_fn(|i| srgb_to_linear(u8::from_str_radix(&h[i * 2..i * 2 + 2], 16).unwrap_or(0) as f64 / 255.0))
}

fn is_hex(s: &str, lens: &[usize]) -> bool {
    s.starts_with('#') && lens.contains(&(s.len() - 1)) && s[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

// ---------------------------------------------------------------- yükleyici

pub struct CarInputs<'a> {
    pub glass_ext: &'a str,
    pub glass_pbr: &'a str,
    pub kn5: &'a Value,
    pub animations: &'a Animations,
    pub skin: Option<&'a Value>,
}

#[derive(Debug)]
pub struct ImageRef {
    pub index: usize,
    pub name: Option<String>,
    pub mime: String,
    pub bytes: Vec<u8>,
    pub srgb: bool,
    pub linear: bool,
}

#[derive(Debug)]
pub struct DisplayRef {
    pub index: usize,
    pub texture_id: u32,
    pub name: &'static str,
    pub anchor: &'static str,
    pub align: &'static str,
    pub initial: &'static str,
    pub width_px: u32,
    pub height_px: u32,
}

#[derive(Debug, Default)]
pub struct CarResult {
    pub meshes: usize,
    pub draw_batches: usize,
    pub textures: usize,
    pub images: Vec<ImageRef>,
    pub displays: Vec<DisplayRef>,
    pub needs_halo: bool,
    pub nav_texture: Option<u32>,
    pub skin_overrides: Value,
    /// Gerçek glTF cam geometrilerinden üretilen altı pane (`glass-rain.js` sırası:
    /// front, rear_sides bileşenleri, driver, passenger). Render bağlantısı sonraki
    /// pakette; burada yalnız korunur, uydurma veri yok (kaynak yoksa boş).
    pub glass_panes: Vec<GlassRainPane>,
    /// Gerçek R35 silecek lastikleri (`glass-rain.js` `bladeNames`):
    /// `wipers_left_SUB1` / `wipers_right_SUB1` mesh'lerinin lokal
    /// bounding-box uçları (`a`/`b`, en uzun eksen) + mesh düğümünün
    /// araç-kök uzayındaki dünyası (dinlenme pozu). Üretimde animasyonlu
    /// uç `wiper_clip_delta(side, faz) * mesh_world * local` ile bulunur
    /// (SUB0/SUB1 lokalleri `car_wiper` klibinde sabittir, hareket pivot
    /// `wipers_left/right` düğümündedir); izdüşüm
    /// [`glass_rain_math::project_blade_uv`] ile ön pane yapılır.
    /// Kaynak yoksa boştur, uydurma uç yok.
    pub wiper_blades: Vec<WiperBlade>,
}

/// Gerçek silecek lastiği ucu (`glass-rain.js` `blades` girdisinin
/// render-öncesi karşılığı).
///
/// `a_local`/`b_local`: mesh-lokal uçlar (bounding-box, en uzun eksen;
/// JS `box.getCenter` + eksen min/maks). `axis`: `b'x'`/`b'y'`/`b'z'`.
/// `mesh_world`: mesh düğümünün araç-kök uzayındaki dünyası (dinlenme).
/// `a_car`/`b_car`: dinlenme pozunda araç uzayındaki uçlar
/// (`mesh_world * local`; park pozu izdüşümü için hazır).
/// `side`: `set_wiper_clip` yuvasıyla aynı (`0` = sol, `1` = sağ).
/// `pane`: her zaman `"front"` (JS birincil seçim; R35'te ön pane
/// ayrık `windscreen_ok_ext` olduğu için yedek dal gerekmez).
#[derive(Clone, Debug, Default)]
pub struct WiperBlade {
    pub name: String,
    pub side: usize,
    pub source_node: String,
    pub pane: String,
    pub axis: u8,
    pub a_local: [f64; 3],
    pub b_local: [f64; 3],
    pub a_car: [f64; 3],
    pub b_car: [f64; 3],
    pub mesh_world: Mat,
}

/// `glass-rain.js` `add` çıktısının render-öncesi karşılığı: [`glass_rain_math::PaneFrame`]
/// + pane UV / native splash UV / 128² kaplama maskesi. Tüketici (GPU/worker paketi)
/// `center`/`normal`/`horizontal`/`vertical`/`physical_size`/`min` ile izdüşüm kurar,
/// `mask` ile damla emisyonunu cam dışına taşırmaz.
///
/// `proxy_*` alanları gerçek proxy optik geometrisidir
/// (`glass-refraction.js` `createEntries` + `glMaterials` vertex enjeksiyonu
/// karşılığı): pane üçgenlerinin araç-kök uzayındaki çorbası + pane UV +
/// atlas rect + pane niteliği. `proxy_positions`/`proxy_normals` araç-kök
/// uzayındadır (kaynakta mesh `source` altında durur, geometri lokaldir;
/// burada bake edilir çünkü optik pass tek `model` üniformuyla çizer).
/// Üçgen seçimi gerçektir: yalnız üç köşesi de `ids` içinde olan kaynak
/// üçgenler alınır (u cândan bounding-box tahmini yok).
#[derive(Clone, Debug, Default)]
pub struct GlassRainPane {
    pub name: String,
    pub side: Option<String>,
    pub source_node: String,
    pub ids: Vec<usize>,
    pub center: [f64; 3],
    pub normal: [f64; 3],
    pub horizontal: [f64; 3],
    pub vertical: [f64; 3],
    pub physical_size: [f64; 2],
    pub min: [f64; 2],
    pub source_center: [f64; 3],
    /// Pane içi sınırlayıcı-kutu UV'si (`ids` sırasıyla).
    pub uv: Vec<[f64; 2]>,
    /// `TANGENT.xy` geçişi (`rainNativeUV` karşılığı).
    pub native_uv: Vec<[f64; 2]>,
    /// Cam dış çizgisi (`rasterPaneMask`, `PANE_MASK_SIZE`²).
    pub mask: Vec<f32>,
    pub mask_size: usize,
    /// Gerçek proxy üçgen çorbası (araç-kök uzayı konum, `f32`).
    pub proxy_positions: Vec<[f32; 3]>,
    /// Araç-kök uzayı normal (`normal_matrix` ile taşınmış, normalize).
    pub proxy_normals: Vec<[f32; 3]>,
    /// Pane sınırlayıcı-kutu UV'si (üçgen çorbası sırasıyla).
    pub proxy_uv: Vec<[f32; 2]>,
    /// Atlas dikdörtgeni (`WATER_RECTS`, üçgen çorbası sırasıyla).
    pub proxy_rect: Vec<[f32; 4]>,
    /// Pane niteliği (`[physical.x, physical.y, kind, slot]`; `kind`: front=1,
    /// back=2, else 0 — kaynak `rainPane` yazımı; `slot`: `PANE_NAMES` sırası).
    pub proxy_pane: Vec<[f32; 4]>,
    /// Sıralı üçgen indisleri (`0..n`, çorba).
    pub proxy_indices: Vec<u32>,
}

struct Bucket { mat_id: u32, part_group: u8, cockpit_hidden: bool, cockpit_ext_hidden: bool, verts: Vec<f32>, idxs: Vec<u32>, v_total: u32 }

/// Yağmur panesi üretimi için ham cam kaynağı: mesh düğümünün lokal
/// POSITION/NORMAL/TANGENT verisi + düğümün araç-kök uzayındaki dünyası.
/// (`glass-rain.js`: `source.geometry` + `matrix = inverse(root) * sourceWorld`;
/// burada `world` zaten sahne köküne göreli olduğu için `matrix` ile aynıdır.)
struct GlassSource {
    node: String,
    world: Mat,
    positions: Vec<[f64; 3]>,
    normals: Vec<[f64; 3]>,
    tangent_xy: Vec<[f64; 2]>,
    index: Vec<u32>,
}

/// Silecek lastiği ham kaynağı: `wipers_*_SUB1` mesh düğümünün lokal
/// POSITION verisi + düğümün araç-kök uzayındaki dünyası (dinlenme pozu).
/// (`glass-rain.js`: `firstMesh(...)` + `computeBoundingBox`; burada kova/
/// malzeme yoluna dokunulmaz, yalnız uç çıkarımı için korunur.)
struct WiperSource {
    node: String,
    world: Mat,
    positions: Vec<[f64; 3]>,
}

struct MirrorBounds { min: [f64; 3], max: [f64; 3], n: [f64; 3], count: u32 }

#[derive(Clone)]
struct Lamp { fields: Vec<(&'static str, Value)>, lamp_kind: i64, unmasked: bool }

struct Loader<'a, S: CarSink> {
    sink: &'a mut S,
    gltf: Value,
    views: Vec<Vec<u8>>,
    animations: &'a Animations,
    mirror_base: u32,
    registered: HashMap<u32, Map<String, Value>>,
    cabin_variants: Vec<(u32, u32)>,
    cabin_windows: Vec<(Vec<f64>, Vec<u32>)>,
    halo_ready: bool,
    source_materials: Vec<Map<String, Value>>,
    lamp_materials: Vec<(String, u32)>,
    windscreen_materials: Vec<(i64, u32)>,
    lamp_nodes: HashMap<String, Lamp>,
    buckets: Vec<Bucket>,
    bucket_index: HashMap<(u32, u8, bool, bool), usize>,
    glass_sources: HashMap<String, GlassSource>,
    wiper_sources: HashMap<String, WiperSource>,
    anchors: HashMap<&'static str, Mat>,
    mesh_count: usize,
    bulb_depth: i32,
    bulb_sum: [[f64; 4]; 2],
    mirror_bounds: [MirrorBounds; 3],
    brake_discs: [&'static str; 4],
    mat_names: Vec<String>,
}

fn comp_size(t: u64) -> usize { match t { 5120 | 5121 => 1, 5122 | 5123 => 2, _ => 4 } }
fn num_comps(s: &str) -> usize { match s { "SCALAR" => 1, "VEC2" => 2, "VEC3" => 3, "VEC4" => 4, _ => 16 } }

fn pack_f32(v: &[f32]) -> Vec<u8> { v.iter().flat_map(|f| f.to_le_bytes()).collect() }
fn pack_u32(v: &[u32]) -> Vec<u8> { v.iter().flat_map(|f| f.to_le_bytes()).collect() }

impl<'a, S: CarSink> Loader<'a, S> {
    fn add_mat(&mut self, spec: Map<String, Value>) {
        let id = spec["id"].as_u64().unwrap() as u32;
        self.sink.add_car_material(&Value::Object(spec.clone()).to_string());
        self.registered.insert(id, spec);
    }

    fn accessor(&self, idx: usize) -> (Vec<f64>, bool) { read_accessor(&self.gltf, &self.views, idx, false) }

    fn read_f32(&self, idx: usize) -> Vec<f32> { self.accessor(idx).0.into_iter().map(|v| v as f32).collect() }
    fn read_u32(&self, idx: usize) -> Vec<u32> { self.accessor(idx).0.into_iter().map(|v| v as i64 as u32).collect() }

    fn cabin_variant(&mut self, mat_id: u32) -> u32 {
        let Some(base) = self.registered.get(&mat_id).cloned() else { return mat_id };
        if base.get("mirror_idx").and_then(|v| v.as_i64()).unwrap_or(-1) >= 0 || base.get("unlit").and_then(|v| v.as_bool()).unwrap_or(false) { return mat_id; }
        if let Some((_, id)) = self.cabin_variants.iter().find(|(m, _)| *m == mat_id) { return *id; }
        let id = self.mirror_base + 200 + self.cabin_variants.len() as u32;
        let mut spec = base;
        spec.insert("id".into(), json!(id));
        spec.insert("cabin_receiver".into(), json!(true));
        self.add_mat(spec);
        self.cabin_variants.push((mat_id, id));
        id
    }

    fn clip_json(&self, clip: &str, track_name: &str, parent: &Mat, world: &Mat) -> Option<String> {
        let track = self.animations.get(clip)?.iter().find(|t| t.name == track_name)?;
        if track.frames.is_empty() { return None; }
        Some(self.clip_json_for(track, parent, world))
    }

    fn clip_json_for(&self, track: &Track, parent: &Mat, world: &Mat) -> String {
        let f = |m: &Mat| m.iter().map(|v| json!(*v as f64)).collect::<Vec<_>>();
        let frames: Vec<Value> = track.frames.iter().map(|fr| Value::Array(fr.iter().map(|v| json!(*v as f64)).collect())).collect();
        json!({ "parent": f(parent), "base": f(world), "frames": frames }).to_string()
    }

    fn visit(&mut self, node_idx: usize, parent: &Mat, group_tag: u8, inherited_lamp: Option<Lamp>, inherited_cabin: &'static str, inherited_hidden: bool, inherited_ext_hidden: bool) {
        let n = self.gltf["nodes"][node_idx].clone();
        let name = n["name"].as_str().unwrap_or("").to_string();
        let name = name.as_str();
        let cabin_state: &'static str = if cabin_part(name) { "yes" } else if door_dummy(name) { "door" } else { inherited_cabin };
        let cockpit_hidden = inherited_hidden || static_part_name(name);
        let cockpit_ext_hidden = inherited_ext_hidden || cockpit_exterior_part_name(name);
        let world = mat4_mul(parent, &node_local_matrix(&n));
        let mut next_tag = group_tag;
        let disc = self.brake_discs.iter().position(|d| *d == name);
        let lamp = self.lamp_nodes.get(name).cloned().or_else(|| disc.map(|i| Lamp {
            fields: vec![("lamp_kind", json!(20 + i)), ("emissive", json!([1.0, 0.2, 0.0])), ("lamp_unmasked", json!(false))],
            lamp_kind: 20 + i as i64, unmasked: false,
        })).or(inherited_lamp);
        let entering_bulb = name == "Lamp_B";
        if entering_bulb { self.bulb_depth += 1; }

        if name == "shiftUP" || name == "shiftDOWN" {
            let dir = if name == "shiftUP" { 0 } else { 1 };
            if let Some(js) = self.clip_json(if dir == 0 { "car_shift_up" } else { "car_shift_dw" }, name, parent, &world) {
                self.sink.set_paddle_clip(dir, &js);
                next_tag = 32 + dir as u8;
            }
        } else if name == "gearazniil" {
            let d = self.animations.get("GEARDRIVE").and_then(|c| c.iter().find(|t| t.name == name)).filter(|t| !t.frames.is_empty());
            let r = self.animations.get("gearR").and_then(|c| c.iter().find(|t| t.name == name)).filter(|t| !t.frames.is_empty());
            if let (Some(d), Some(r)) = (d, r) {
                for (slot, t) in [(2usize, d), (3, r)] { let js = self.clip_json_for(t, parent, &world); self.sink.set_paddle_clip(slot, &js); }
                next_tag = 41;
            }
        } else if name == "wipers_left" || name == "wipers_right" {
            let side = if name == "wipers_left" { 0 } else { 1 };
            if let Some(js) = self.clip_json("car_wiper", name, parent, &world) { self.sink.set_wiper_clip(side, &js); next_tag = 34 + side as u8; }
        } else if let Some(wi) = ["WHEEL_LF", "WHEEL_RF", "WHEEL_LR", "WHEEL_RR"].iter().position(|w| *w == name) {
            self.sink.set_wheel_node(wi, parent, &world);
            next_tag = 36 + wi as u8;
        } else if name == "STEER_HR" {
            self.sink.set_steer_pivot(world[12], world[13], world[14]);
            self.sink.set_steer_axis(world[8], world[9], world[10]);
            next_tag = 1;
        } else if let Some((k, tag)) = [("ARROW_RPM", (0u8, 2u8)), ("ARROW_SPEED", (1, 3)), ("ARROW_FUEL", (2, 30)), ("ARROW_TEMP", (3, 31))].iter().find(|(a, _)| *a == name).map(|(_, v)| *v) {
            self.sink.set_needle_pivot(k, world[12], world[13], world[14]);
            self.sink.set_needle_dial(k, [world[12] as f32, world[13] as f32, world[14] as f32], [world[8] as f32, world[9] as f32, world[10] as f32]);
            self.sink.set_needle_axis(k, world[8], world[9], world[10]);
            next_tag = tag;
        } else if name.len() == 5 && name.starts_with("LED_") && matches!(name.as_bytes()[4], b'0'..=b'4') {
            next_tag = 4 + (name.as_bytes()[4] - b'0');
        } else if let Some(idx) = name.strip_prefix("LED_RPM_").filter(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit())).and_then(|d| d.parse::<usize>().ok()) {
            if idx < 20 { next_tag = 10 + idx as u8; }
        } else if next_tag == 0 && static_part_name(name) {
            // Donmuş bind-pose ile uzak tekerlekten taşanlar (hub/suspension/
            // enginebay) 42: yerelde gövdeyle çizilir, uzak döngüler atlar.
            next_tag = if remote_hidden_static_part_name(name) { 42 } else { 40 };
        }
        for a in ["DISPLAY_GEAR", "STEER_13", "DISPLAY_EVC"] { if name == a { self.anchors.insert(a, world); } }
        let mirror_idx: i32 = match name { "interior_Mirror" => 0, "door_lf_ok_Mirror" => 1, "door_rf_ok_Mirror" => 2, _ => -1 };

        if let Some(mesh_idx) = n["mesh"].as_u64() {
            if !ci_starts(name, "DRIVER") {
                let prims = self.gltf["meshes"][mesh_idx as usize]["primitives"].as_array().cloned().unwrap_or_default();
                for prim in &prims { self.visit_primitive(prim, name, &world, next_tag, &lamp, cabin_state, mirror_idx, cockpit_hidden, cockpit_ext_hidden); }
            }
        }
        for c in n["children"].as_array().cloned().unwrap_or_default() { self.visit(c.as_u64().unwrap() as usize, &world, next_tag, lamp.clone(), cabin_state, cockpit_hidden, cockpit_ext_hidden); }
        if entering_bulb { self.bulb_depth -= 1; }
    }

    #[allow(clippy::too_many_arguments)]
    fn visit_primitive(&mut self, prim: &Value, name: &str, world: &Mat, next_tag: u8, lamp: &Option<Lamp>, cabin_state: &str, mirror_idx: i32, cockpit_hidden: bool, cockpit_ext_hidden: bool) {
        let attrs = &prim["attributes"];
        let Some(pos_acc) = attrs["POSITION"].as_u64() else { return };
        let pos = self.read_f32(pos_acc as usize);
        let nrm = attrs["NORMAL"].as_u64().map(|a| self.read_f32(a as usize));
        let uv = attrs["TEXCOORD_0"].as_u64().map(|a| self.read_f32(a as usize));
        let idx = prim["indices"].as_u64().map(|a| self.read_u32(a as usize));
        let v_count = pos.len() / 3;
        // `glass-rain.js` altı pane girdisi: dört gerçek cam düğümünün ham
        // geometrisi (lokal + dünya). Mevcut kov/malzeme yoluna dokunmaz.
        if matches!(name, "windscreen_ok_ext" | "windscreen_ok_ext_rear_sides" | "glass_lf_ok_ext" | "glass_rf_ok_ext") {
            let tan = prim["attributes"]["TANGENT"].as_u64().map(|a| self.read_f32(a as usize)).unwrap_or_default();
            let entry = self.glass_sources.entry(name.to_string()).or_insert_with(|| GlassSource {
                node: name.to_string(), world: *world, positions: Vec::new(), normals: Vec::new(), tangent_xy: Vec::new(), index: Vec::new(),
            });
            let base = entry.positions.len() as u32;
            for v in 0..v_count {
                entry.positions.push([pos[v * 3] as f64, pos[v * 3 + 1] as f64, pos[v * 3 + 2] as f64]);
                entry.normals.push(match &nrm {
                    Some(n) => [n[v * 3] as f64, n[v * 3 + 1] as f64, n[v * 3 + 2] as f64],
                    None => [0.0, 1.0, 0.0],
                });
                entry.tangent_xy.push(if tan.len() >= (v + 1) * 4 { [tan[v * 4] as f64, tan[v * 4 + 1] as f64] } else { [0.0, 0.0] });
            }
            match &idx {
                Some(ix) => entry.index.extend(ix.iter().map(|i| i + base)),
                None => entry.index.extend((0..v_count as u32).map(|k| k + base)),
            }
        }
        // `glass-rain.js` silecek lastikleri: `wipers_*_SUB1` mesh'lerinin ham
        // lokal konumu + düğüm dünyası (dinlenme). Kova/malzeme yoluna dokunmaz.
        if matches!(name, "wipers_left_SUB1" | "wipers_right_SUB1") {
            let entry = self.wiper_sources.entry(name.to_string()).or_insert_with(|| WiperSource {
                node: name.to_string(), world: *world, positions: Vec::new(),
            });
            for v in 0..v_count {
                entry.positions.push([pos[v * 3] as f64, pos[v * 3 + 1] as f64, pos[v * 3 + 2] as f64]);
            }
        }
        let prim_mat = prim["material"].as_u64().unwrap_or(0) as usize;
        let mut mat_id = prim_mat as u32;
        if mirror_idx >= 0 {
            mat_id = self.mirror_base + mirror_idx as u32;
        } else if let Some(l) = lamp {
            let key = format!("{mat_id}|{}|{}", l.lamp_kind, l.unmasked);
            let found = self.lamp_materials.iter().find(|(k, _)| *k == key).map(|(_, id)| *id);
            mat_id = match found {
                Some(id) => id,
                None => {
                    let id = self.mirror_base + 20 + self.lamp_materials.len() as u32;
                    let mut spec = self.source_materials[mat_id as usize].clone();
                    for (k, v) in &l.fields { spec.insert((*k).into(), v.clone()); }
                    spec.insert("id".into(), json!(id));
                    self.add_mat(spec);
                    self.lamp_materials.push((key, id));
                    id
                }
            };
        } else if name == "wipers_left_SUB0" || name == "wipers_right_SUB0" {
            let id = self.mirror_base + 95;
            if !self.windscreen_materials.iter().any(|(k, _)| *k == -95) {
                let mut spec = self.source_materials[mat_id as usize].clone();
                spec.insert("id".into(), json!(id));
                spec.insert("base_color".into(), json!([0.025, 0.027, 0.03, 1]));
                spec.insert("roughness".into(), json!(0.94));
                spec.insert("metallic".into(), json!(0));
                spec.insert("emissive".into(), json!([0, 0, 0]));
                spec.insert("tex_id".into(), json!(-1));
                self.add_mat(spec);
                self.windscreen_materials.push((-95, id));
            }
            mat_id = id;
        } else if with_digit_suffix(name, "windscreen_ok_ext") && self.source_materials.get(mat_id as usize).and_then(|m| m["is_glass"].as_bool()).unwrap_or(false) {
            let found = self.windscreen_materials.iter().find(|(k, _)| *k == mat_id as i64).map(|(_, id)| *id);
            mat_id = match found {
                Some(id) => id,
                None => {
                    let id = self.mirror_base + 80 + self.windscreen_materials.len() as u32;
                    let mut spec = self.source_materials[mat_id as usize].clone();
                    spec.insert("id".into(), json!(id));
                    spec.insert("double_sided".into(), json!(false));
                    self.add_mat(spec);
                    self.windscreen_materials.push((mat_id as i64, id));
                    id
                }
            };
        }
        let mat_name = self.mat_names.get(prim_mat).map(|s| s.as_str()).unwrap_or("");
        let cabin_receiver = cabin_state == "yes" || (cabin_state == "door" && door_trim(mat_name));
        if cabin_receiver && mirror_idx < 0 { mat_id = self.cabin_variant(mat_id); }
        if cabin_window(name) {
            let mut wp = vec![0f64; v_count * 3];
            for v in 0..v_count {
                let p = transform_point(world, pos[v * 3] as f64, pos[v * 3 + 1] as f64, pos[v * 3 + 2] as f64);
                wp[v * 3..v * 3 + 3].copy_from_slice(&p);
            }
            self.cabin_windows.push((wp, idx.clone().unwrap_or_default()));
        }
        let part_group = next_tag;
        let b_index = match self.bucket_index.get(&(mat_id, part_group, cockpit_hidden, cockpit_ext_hidden)) {
            Some(i) => *i,
            None => { self.buckets.push(Bucket { mat_id, part_group, cockpit_hidden, cockpit_ext_hidden, verts: vec![], idxs: vec![], v_total: 0 }); self.bucket_index.insert((mat_id, part_group, cockpit_hidden, cockpit_ext_hidden), self.buckets.len() - 1); self.buckets.len() - 1 }
        };
        let base_v = self.buckets[b_index].v_total;
        // Gösterge ibreleri: referansta kalın, ışın gibi parlak; mesh genişliğe doğru kalınlaştırılır.
        let needle_pos: Vec<f32>;
        let pos: &[f32] = if matches!(name, "spedook_SUB2" | "tahook_SUB2" | "petrolook_SUB2" | "oilook_SUB2") { needle_pos = thicken_needle(&pos, 0.9); &needle_pos } else { &pos };
        let mut v_arr = vec![0f32; v_count * 8];
        let (mut mn_x, mut mn_y, mut mn_z) = (0f64, 0f64, 0f64);
        for v in 0..v_count {
            let [px, py, pz] = transform_point(world, pos[v * 3] as f64, pos[v * 3 + 1] as f64, pos[v * 3 + 2] as f64);
            let [nx, ny, nz] = match &nrm {
                Some(n) => transform_normal(world, n[v * 3] as f64, n[v * 3 + 1] as f64, n[v * 3 + 2] as f64),
                None => [0.0, 1.0, 0.0],
            };
            v_arr[v * 8] = px as f32; v_arr[v * 8 + 1] = py as f32; v_arr[v * 8 + 2] = pz as f32;
            if self.bulb_depth > 0 && pz < 0.0 { let a = &mut self.bulb_sum[if px < 0.0 { 0 } else { 1 }]; a[0] += px; a[1] += py; a[2] += pz; a[3] += 1.0; }
            v_arr[v * 8 + 3] = nx as f32; v_arr[v * 8 + 4] = ny as f32; v_arr[v * 8 + 5] = nz as f32;
            v_arr[v * 8 + 6] = uv.as_ref().map(|u| u[v * 2]).unwrap_or(0.0);
            v_arr[v * 8 + 7] = uv.as_ref().map(|u| u[v * 2 + 1]).unwrap_or(0.0);
            if mirror_idx >= 0 {
                let mb = &mut self.mirror_bounds[mirror_idx as usize];
                for (k, p) in [px, py, pz].into_iter().enumerate() { if p < mb.min[k] { mb.min[k] = p; } if p > mb.max[k] { mb.max[k] = p; } }
                mb.n[0] += nx; mb.n[1] += ny; mb.n[2] += nz; mb.count += 1;
                mn_x += nx; mn_y += ny; mn_z += nz;
            }
        }
        if matches!(name, "spedook_SUB2" | "tahook_SUB2" | "petrolook_SUB2" | "oilook_SUB2") {
            let kind = match part_group { 2 => Some(0u8), 3 => Some(1), 30 => Some(2), 31 => Some(3), _ => None };
            if let (Some(k), Some((a, b, wa, wb))) = (kind, needle_segment(&v_arr, v_count)) { self.sink.set_needle_segment(k, a, b, wa, wb); }
        }
        if mirror_idx >= 0 && v_count > 0 {
            let mut n_len = hypot3(mn_x, mn_y, mn_z);
            if n_len < 1e-6 { mn_x = 0.0; mn_y = 0.0; mn_z = 1.0; n_len = 1.0; }
            mn_x /= n_len; mn_y /= n_len; mn_z /= n_len;
            if mn_z < 0.0 { mn_x = -mn_x; mn_y = -mn_y; mn_z = -mn_z; }
            let (mut ux, uy, mut uz) = (mn_z, 0.0f64, -mn_x);
            let u_len = { let l = hypot3(ux, uy, uz); if l == 0.0 { 1.0 } else { l } };
            ux /= u_len; uz /= u_len;
            let mut vx = mn_y * uz - mn_z * uy;
            let mut vy = mn_z * ux - mn_x * uz;
            let mut vz = mn_x * uy - mn_y * ux;
            let v_len = { let l = hypot3(vx, vy, vz); if l == 0.0 { 1.0 } else { l } };
            vx /= v_len; vy /= v_len; vz /= v_len;
            let (mut min_u, mut max_u, mut min_v, mut max_v) = (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
            let mut proj = vec![0f32; v_count * 2];
            for v in 0..v_count {
                let (px, py, pz) = (v_arr[v * 8] as f64, v_arr[v * 8 + 1] as f64, v_arr[v * 8 + 2] as f64);
                let a = px * ux + py * uy + pz * uz;
                let bv = px * vx + py * vy + pz * vz;
                proj[v * 2] = a as f32; proj[v * 2 + 1] = bv as f32;
                if a < min_u { min_u = a; } if a > max_u { max_u = a; }
                if bv < min_v { min_v = bv; } if bv > max_v { max_v = bv; }
            }
            let range_u = (max_u - min_u).max(1e-6);
            let range_v = (max_v - min_v).max(1e-6);
            for v in 0..v_count {
                v_arr[v * 8 + 6] = ((proj[v * 2] as f64 - min_u) / range_u) as f32;
                v_arr[v * 8 + 7] = ((proj[v * 2 + 1] as f64 - min_v) / range_v) as f32;
            }
        }
        // Direksiyon vites LED halo'ları: LED_0..LED_4, rpm_lights malzemeli, 6'lı dörtgenler 2x büyütülür.
        if name.len() == 5 && name.starts_with("LED_") && matches!(name.as_bytes()[4], b'0'..=b'4') {
            if let Some(ix) = &idx {
                if ix.len() % 6 == 0 && self.mat_names.get(prim_mat).map(|s| s.as_str()) == Some("rpm_lights") {
                    if !self.halo_ready { self.create_halo_material(self.mirror_base + 97); self.halo_ready = true; }
                    let mut out = vec![0f32; ix.len() * 8];
                    let mut first = 0;
                    while first < ix.len() {
                        let (mut cx, mut cy, mut cz) = (0f64, 0f64, 0f64);
                        for k in first..first + 6 { let i = ix[k] as usize; cx += pos[i * 3] as f64; cy += pos[i * 3 + 1] as f64; cz += pos[i * 3 + 2] as f64; }
                        cx /= 6.0; cy /= 6.0; cz /= 6.0;
                        for k in first..first + 6 {
                            let v = ix[k] as usize;
                            let [px, py, pz] = transform_point(world, (pos[v * 3] as f64 - cx) * 2.0 + cx, (pos[v * 3 + 1] as f64 - cy) * 2.0 + cy, (pos[v * 3 + 2] as f64 - cz) * 2.0 + cz);
                            let [nx, ny, nz] = match &nrm { Some(n) => transform_normal(world, n[v * 3] as f64, n[v * 3 + 1] as f64, n[v * 3 + 2] as f64), None => [0.0, 1.0, 0.0] };
                            let o = k * 8;
                            out[o] = px as f32; out[o + 1] = py as f32; out[o + 2] = pz as f32;
                            out[o + 3] = nx as f32; out[o + 4] = ny as f32; out[o + 5] = nz as f32;
                            out[o + 6] = uv.as_ref().map(|u| u[v * 2]).unwrap_or(0.0);
                            out[o + 7] = uv.as_ref().map(|u| u[v * 2 + 1]).unwrap_or(0.0);
                        }
                        first += 6;
                    }
                    let led = (name.as_bytes()[4] - b'0') as u32;
                    self.sink.add_wheel_halo(led, self.mirror_base + 97, &pack_f32(&out));
                }
            }
        }
        let i_arr: Vec<u32> = match &idx {
            Some(ix) => ix.iter().map(|i| i.wrapping_add(base_v)).collect(),
            None => (0..v_count as u32).map(|k| k + base_v).collect(),
        };
        let b = &mut self.buckets[b_index];
        b.verts.extend_from_slice(&v_arr);
        b.idxs.extend_from_slice(&i_arr);
        b.v_total += v_count as u32;
        self.mesh_count += 1;
    }

    fn create_halo_material(&mut self, material_id: u32) {
        // Atlas dokusu (64x64 canvas) tarayıcı tarafında üretilir (car-textures.js); malzeme tanımı burada.
        let mut spec = Map::new();
        spec.insert("id".into(), json!(material_id));
        spec.insert("base_color".into(), json!([1, 1, 1, 1]));
        spec.insert("emissive".into(), json!([0, 0, 0]));
        spec.insert("unlit".into(), json!(true));
        spec.insert("transparent".into(), json!(true));
        spec.insert("tex_id".into(), json!(9500));
        self.sink.add_car_material(&Value::Object(spec).to_string());
    }
}

const CLUSTER_COLOR: [f64; 3] = [80.0, 200.0, 255.0];
const EVC_COLOR: [f64; 3] = [10.0, 10.0, 15.0];

struct DisplaySpec { name: &'static str, anchor: &'static str, x: f64, y: f64, z: f64, size: f64, align: &'static str, initial: &'static str, layout: &'static str, color: [f64; 3], intensity: f64 }

fn display_specs() -> Vec<DisplaySpec> {
    let s = |name, anchor, x, y, z, size, align, initial, layout, color, intensity| DisplaySpec { name, anchor, x, y, z, size, align, initial, layout, color, intensity };
    let mut v = vec![
        s("GEAR", "DISPLAY_GEAR", 0.0, -0.001, 0.0, 0.023, "CENTER", "N", "N", CLUSTER_COLOR, 2.6),
        s("SPEED", "DISPLAY_GEAR", 0.056, -0.0515, -0.005, 0.014, "RIGHT", "0", "000", CLUSTER_COLOR, 2.6),
        s("SPEED_UNIT", "DISPLAY_GEAR", 0.049, -0.0525, -0.005, 0.003, "RIGHT", "km/h", "km/h", CLUSTER_COLOR, 2.6),
        s("WHEEL_RPM", "STEER_13", 0.0004, 0.1769, -0.087, 0.007, "CENTER", "0000", "0000", [200.0, 200.0, 300.0], 2.7),
        s("ODO_MAIN", "DISPLAY_GEAR", 0.041, -0.0375, -0.005, 0.007, "RIGHT", "0", "000", CLUSTER_COLOR, 2.6),
        s("ODO_TRIP", "DISPLAY_GEAR", 0.041, -0.0435, -0.005, 0.007, "RIGHT", "0.0", "000.0", CLUSTER_COLOR, 2.6),
    ];
    for (name, y, size) in [("EVC_BOOST", -0.0105, 0.013), ("EVC_GAS", 0.001, 0.007), ("EVC_RPM", 0.007, 0.007)] {
        v.push(s(name, "DISPLAY_EVC", -0.021, y, 0.0, size, "RIGHT", "0", "000", EVC_COLOR, 0.5));
    }
    v
}

/// GLB → (gltf JSON, çözülmüş bufferView'lar); meshopt sıkıştırmalı görünümler açılır.
pub fn glb_parts(ab: &[u8]) -> Result<(Value, Vec<Vec<u8>>), String> {
    if ab.len() < 28 { return Err("GLB geçersiz".into()); }
    let json_len = u32::from_le_bytes(ab[12..16].try_into().unwrap()) as usize;
    let gltf: Value = serde_json::from_slice(&ab[20..20 + json_len]).map_err(|e| format!("GLB JSON: {e}"))?;
    let bin_len = u32::from_le_bytes(ab[20 + json_len..24 + json_len].try_into().unwrap()) as usize;
    let bin = &ab[28 + json_len..28 + json_len + bin_len];
    let mut views: Vec<Vec<u8>> = Vec::new();
    for bv in gltf["bufferViews"].as_array().ok_or("bufferViews yok")? {
        if let Some(mo) = bv["extensions"]["EXT_meshopt_compression"].as_object() {
            let off = mo.get("byteOffset").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            let len = mo["byteLength"].as_u64().unwrap() as usize;
            let mode = mo["mode"].as_str().unwrap_or("ATTRIBUTES");
            let filter = mo.get("filter").and_then(|f| f.as_str()).unwrap_or("NONE");
            views.push(meshopt::decode_gltf_buffer(mo["count"].as_u64().unwrap() as usize, mo["byteStride"].as_u64().unwrap() as usize, &bin[off..off + len], mode, filter).map_err(|e| e.0.to_string())?);
        } else {
            let off = bv["byteOffset"].as_u64().unwrap_or(0) as usize;
            views.push(bin[off..off + bv["byteLength"].as_u64().unwrap() as usize].to_vec());
        }
    }
    Ok((gltf, views))
}

/// JS readAccessor: float → f32 değerleri, tamsayı → (normalized ise 8/16 bit bölünür) Uint32Array'e atanır (kesilir).
pub fn read_accessor(gltf: &Value, views: &[Vec<u8>], idx: usize, normalize: bool) -> (Vec<f64>, bool) {
    let acc = &gltf["accessors"][idx];
    let view_idx = acc["bufferView"].as_u64().unwrap() as usize;
    let bv = &gltf["bufferViews"][view_idx];
    let bytes = &views[view_idx];
    let ct = acc["componentType"].as_u64().unwrap();
    let c_size = comp_size(ct);
    let n_comp = num_comps(acc["type"].as_str().unwrap());
    let stride = bv["byteStride"].as_u64().map(|s| s as usize).filter(|s| *s != 0).unwrap_or(c_size * n_comp);
    let base = acc["byteOffset"].as_u64().unwrap_or(0) as usize;
    let count = acc["count"].as_u64().unwrap() as usize;
    let norm = normalize && acc["normalized"].as_bool().unwrap_or(false);
    let mut out = Vec::with_capacity(count * n_comp);
    for i in 0..count {
        for k in 0..n_comp {
            let p = base + i * stride + k * c_size;
            let mut v = match ct {
                5126 => f32::from_le_bytes(bytes[p..p + 4].try_into().unwrap()) as f64,
                5125 => u32::from_le_bytes(bytes[p..p + 4].try_into().unwrap()) as f64,
                5123 => u16::from_le_bytes(bytes[p..p + 2].try_into().unwrap()) as f64,
                5121 => bytes[p] as f64,
                5122 => i16::from_le_bytes(bytes[p..p + 2].try_into().unwrap()) as f64,
                _ => bytes[p] as i8 as f64,
            };
            if norm && ct != 5126 { if ct == 5121 { v /= 255.0 } else if ct == 5123 { v /= 65535.0 } }
            // Uint32Array'e atama: kesme + mod 2^32
            if ct != 5126 { v = v.trunc(); v = (v as i64 as u32) as f64; }
            out.push(v);
        }
    }
    (out, ct == 5126)
}

pub struct Parsed {
    gltf: Value,
    views: Vec<Vec<u8>>,
    mat_tex: HashMap<usize, usize>,
    mat_detail: HashMap<usize, (usize, f64, f64)>,
    mat_normal: HashMap<usize, usize>,
    mat_mr: HashMap<usize, usize>,
    used_images: Vec<usize>,
    pub images: Vec<ImageRef>,
}

/// GLB'yi açar, meshopt görünümlerini çözer ve kullanılan görüntüleri listeler (malzemelerden ÖNCE yüklenmeleri gerekir).
pub fn parse_glb(ab: &[u8]) -> Result<Parsed, String> {
    let (gltf, views) = glb_parts(ab)?;
    let materials: Vec<Value> = gltf["materials"].as_array().cloned().unwrap_or_default();
    let tex_to_img = |ti: u64| -> Option<usize> {
        let tex = gltf["textures"].get(ti as usize)?;
        tex["extensions"]["EXT_texture_webp"]["source"].as_u64().or_else(|| tex["source"].as_u64()).map(|v| v as usize)
    };
    let mut mat_tex: HashMap<usize, usize> = HashMap::new();
    let mut mat_detail: HashMap<usize, (usize, f64, f64)> = HashMap::new();
    let mut mat_normal: HashMap<usize, usize> = HashMap::new();
    let mut mat_mr: HashMap<usize, usize> = HashMap::new();
    let (mut srgb_images, mut linear_images): (Vec<usize>, Vec<usize>) = (vec![], vec![]);
    let push_unique = |v: &mut Vec<usize>, i: usize| if !v.contains(&i) { v.push(i) };
    for (i, m) in materials.iter().enumerate() {
        if let Some(img) = m["pbrMetallicRoughness"]["baseColorTexture"]["index"].as_u64().and_then(tex_to_img) { mat_tex.insert(i, img); push_unique(&mut srgb_images, img); }
        let det = &m["extras"]["acMaterialDetail"];
        if let Some(t) = det["texture"].as_u64() {
            if det["texture"].as_f64().map(|f| f.fract() == 0.0).unwrap_or(false) {
                if let Some(img) = tex_to_img(t) {
                    let repeat = det["uvMultiplier"].as_f64().filter(|v| *v != 0.0).unwrap_or(1.0);
                    let amount = det["amount"].as_f64().unwrap_or(1.0);
                    mat_detail.insert(i, (img, repeat, amount));
                    push_unique(&mut srgb_images, img);
                }
            }
        }
        if let Some(img) = m["normalTexture"]["index"].as_u64().and_then(tex_to_img) { mat_normal.insert(i, img); push_unique(&mut linear_images, img); }
        if let Some(img) = m["pbrMetallicRoughness"]["metallicRoughnessTexture"]["index"].as_u64().and_then(tex_to_img) { mat_mr.insert(i, img); push_unique(&mut linear_images, img); }
    }
    let mut used_images: Vec<usize> = srgb_images.clone();
    for i in &linear_images { push_unique(&mut used_images, *i); }
    let mut images = Vec::new();
    for &img_idx in &used_images {
        let Some(img) = gltf["images"].get(img_idx) else { continue };
        let Some(bv) = img["bufferView"].as_u64() else { continue };
        images.push(ImageRef {
            index: img_idx,
            name: img["name"].as_str().map(|s| s.to_string()),
            mime: img["mimeType"].as_str().unwrap_or("image/webp").to_string(),
            bytes: views[bv as usize].clone(),
            srgb: srgb_images.contains(&img_idx),
            linear: linear_images.contains(&img_idx),
        });
    }
    Ok(Parsed { gltf, views, mat_tex, mat_detail, mat_normal, mat_mr, used_images, images })
}

/// Modelden bağımsız kadran listesi (tuval boyutları dahil); tarayıcı tarafı dokuları malzemelerden önce çizer.
pub fn display_refs() -> Vec<DisplayRef> {
    display_specs().iter().enumerate().map(|(index, spec)| {
        let width = (spec.size * spec.layout.chars().count() as f64 * 0.66).max(spec.size * 1.25);
        DisplayRef { index, texture_id: 9000 + index as u32, name: spec.name, anchor: spec.anchor, align: spec.align, initial: spec.initial,
            width_px: (256.0 * width / spec.size).round() as u32, height_px: 256 }
    }).collect()
}

fn mat_to_rain_mat(m: &Mat) -> glass_rain_math::Mat4 {
    glass_rain_math::Mat4::from_elements(std::array::from_fn(|i| m[i] as f64))
}

/// `glass-rain.js` `GlassRain` kurulumunun `bladeNames` karşılığı:
/// toplanan `wipers_*_SUB1` kaynaklarından lastik uçları üretir.
/// Sıra `set_wiper_clip` yuvasıyla aynıdır (sol `0`, sağ `1`).
/// Uçlar JS ile aynı kuraldır (lokal bounding-box, en uzun eksen;
/// [`glass_rain_math::blade_endpoints_from_bbox`]). Kaynak yoksa boş
/// döner; uydurma uç üretilmez.
fn build_wiper_blades(sources: &HashMap<String, WiperSource>) -> Vec<WiperBlade> {
    // İthal R35 adlandırma (`isImportedCar == true`); JS `bladeNames` sırası
    // `[sağ, sol]` iken burada `set_wiper_clip` sırası `[sol, sağ]` kullanılır
    // (JS `i=0` sağ → Rust yuva `1`, JS `i=1` sol → Rust yuva `0`).
    let mut out = Vec::new();
    for (node, side) in [("wipers_left_SUB1", 0usize), ("wipers_right_SUB1", 1usize)] {
        let Some(src) = sources.get(node) else { continue };
        if src.positions.is_empty() { continue; }
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        for p in &src.positions {
            for k in 0..3 {
                if p[k] < min[k] { min[k] = p[k]; }
                if p[k] > max[k] { max[k] = p[k]; }
            }
        }
        if !min.iter().zip(max.iter()).all(|(a, b)| a.is_finite() && b.is_finite() && b >= a) { continue; }
        let ends = glass_rain_math::blade_endpoints_from_bbox(min, max);
        let world = mat_to_rain_mat(&src.world);
        let a_car = world.apply_to_point(ends.a);
        let b_car = world.apply_to_point(ends.b);
        out.push(WiperBlade {
            name: node.to_string(),
            side,
            source_node: src.node.clone(),
            pane: "front".to_string(),
            axis: ends.axis,
            a_local: ends.a,
            b_local: ends.b,
            a_car,
            b_car,
            mesh_world: src.world,
        });
    }
    out
}

/// `glass-rain.js` `GlassRain` kurulumunun `add` + `fixedGroup` karşılığı:
/// toplanan dört cam kaynağından altı pane çerçevesi üretir. Sıra referansla
/// aynıdır (front, rear_sides bileşenleri, driver, passenger). Kaynak yoksa
/// boş döner; uydurma pane üretilmez.
fn build_glass_rain_panes(sources: &HashMap<String, GlassSource>) -> Vec<GlassRainPane> {
    // İthal R35 adlandırma (`isImportedCar == true`); bu adlar yoksa port
    // edilecek gerçek veri yok demektir.
    let fixed_front = sources.get("windscreen_ok_ext");
    let fixed_rear = sources.get("windscreen_ok_ext_rear_sides");
    if fixed_front.is_none() && fixed_rear.is_none() && !sources.contains_key("glass_lf_ok_ext") && !sources.contains_key("glass_rf_ok_ext") {
        return Vec::new();
    }
    // `axes = inverse(root) * fixed.matrixWorld`; burada world zaten köke
    // göreli. `direction` = üst 3x3 + normalize (`transformDirection`).
    let axes_world = fixed_front.or(fixed_rear).map(|s| mat_to_rain_mat(&s.world)).unwrap_or_else(glass_rain_math::Mat4::identity);
    let across = axes_world.transform_direction([1.0, 0.0, 0.0]);
    let vertical_front = axes_world.transform_direction([0.0, 0.46, -0.89]);
    let vertical_back = axes_world.transform_direction([0.0, 0.33, 0.94]);
    const SIDE_H: [f64; 3] = [0.0, 0.0, -1.0];
    const SIDE_V: [f64; 3] = [0.0, 1.0, 0.0];

    struct Job<'a> { src: &'a GlassSource, ids: Vec<usize>, name: &'static str, side: Option<&'static str>, side_pane: bool, h: [f64; 3], v: [f64; 3] }
    let mut jobs: Vec<Job> = Vec::new();
    if let Some(src) = fixed_front {
        jobs.push(Job { src, ids: (0..src.positions.len()).collect(), name: "front", side: None, side_pane: false, h: across, v: vertical_front });
    }
    if let Some(src) = fixed_rear {
        // `fixedGroup`: bileşenleri bul, LOCAL merkezle sınıfla.
        for group in glass_rain_math::mesh_components(&src.positions, Some(&src.index)) {
            let mut c = [0.0f64; 3];
            for &id in &group { c[0] += src.positions[id][0]; c[1] += src.positions[id][1]; c[2] += src.positions[id][2]; }
            let n = group.len().max(1) as f64;
            let (name, h, v, side_pane) = match glass_rain_math::classify_fixed_component([c[0] / n, c[1] / n, c[2] / n], true) {
                "front" => ("front", across, vertical_front, false),
                "back" => ("back", across, vertical_back, false),
                "driver-quarter" => ("driver-quarter", SIDE_H, SIDE_V, true),
                _ => ("passenger-quarter", SIDE_H, SIDE_V, true),
            };
            jobs.push(Job { src, ids: group, name, side: None, side_pane, h, v });
        }
    }
    for (node, name, side) in [("glass_lf_ok_ext", "driver", Some("driver")), ("glass_rf_ok_ext", "passenger", Some("passenger"))] {
        if let Some(src) = sources.get(node) {
            jobs.push(Job { src, ids: (0..src.positions.len()).collect(), name, side, side_pane: true, h: SIDE_H, v: SIDE_V });
        }
    }

    let mut out = Vec::with_capacity(jobs.len());
    for job in &jobs {
        let world = mat_to_rain_mat(&job.src.world);
        let normal_matrix = world.normal_matrix();
        let points: Vec<[f64; 3]> = job.src.positions.iter().map(|p| world.apply_to_point(*p)).collect();
        let frame = glass_rain_math::make_pane_frame(
            &points, &job.ids, job.name, job.side, job.side_pane,
            job.h, job.v, Some(&job.src.normals), &normal_matrix,
        );
        let uv: Vec<[f64; 2]> = job.ids.iter().map(|&id| glass_rain_math::pane_uv(points[id], &frame)).collect();
        let native: Vec<[f64; 2]> = glass_rain_math::native_uv_from_tangent(
            &job.ids.iter().map(|&id| job.src.tangent_xy[id]).collect::<Vec<_>>(),
        );
        // Tam ağ UV'si (pane dışı sıfır) + gerçek dış çizgi maskesi.
        let mut flat = vec![0f32; job.src.positions.len() * 2];
        for (k, &id) in job.ids.iter().enumerate() {
            flat[id * 2] = uv[k][0] as f32;
            flat[id * 2 + 1] = uv[k][1] as f32;
        }
        let idset: HashSet<usize> = job.ids.iter().copied().collect();
        let mask = glass_rain_math::raster_pane_mask(
            Some(&job.src.index), &flat, job.src.positions.len(), Some(&idset),
            glass_rain_math::PANE_MASK_SIZE,
        );
        let from_car = world.invert();
        // Gerçek proxy üçgen çorbası: yalnız üç köşesi de pane `ids`
        // kümesinde olan kaynak üçgenler (bounding-box tahmini yok).
        // Konum/normal araç-kök uzayında bake edilir (optik pass tek `model`
        // üniformuyla çizer); UV/rect/pane pane başına gerçek değerlerdir.
        let kind: f32 = if frame.name == "front" {
            1.0
        } else if frame.name == "back" {
            2.0
        } else {
            0.0
        };
        // `glass_consumer::pane_index_for` ile aynı sıra (`PANE_NAMES`);
        // `car_loader` testleri `crate::glass_consumer` modülünü taşımadığı
        // için burada `glass_rain_math::PANE_NAMES` üzerinden çözülür
        // (test kasasında `mod glass_rain` mevcuttur).
        let slot = glass_rain_math::PANE_NAMES
            .iter()
            .position(|n| *n == frame.name)
            .map(|s| s as f32)
            .unwrap_or(-1.0);
        let rect = glass_rain_math::WATER_RECTS
            .iter()
            .find(|(n, _)| *n == frame.name)
            .map(|(_, r)| [r[0] as f32, r[1] as f32, r[2] as f32, r[3] as f32])
            .unwrap_or([0.0, 0.0, 0.0, 0.0]);
        let mut proxy_positions: Vec<[f32; 3]> = Vec::new();
        let mut proxy_normals: Vec<[f32; 3]> = Vec::new();
        let mut proxy_uv: Vec<[f32; 2]> = Vec::new();
        let mut proxy_rect: Vec<[f32; 4]> = Vec::new();
        let mut proxy_pane: Vec<[f32; 4]> = Vec::new();
        let mut proxy_indices: Vec<u32> = Vec::new();
        // world üst 3x3 ile taşınmış normal (rigid araç: normalize yeterli;
        // referans `normalMatrix * normal` karşılığı).
        let xform_normal = |n: [f64; 3]| {
            let t = glass_rain_math::apply_normal_matrix(&normal_matrix, n);
            let l = (t[0] * t[0] + t[1] * t[1] + t[2] * t[2]).sqrt();
            let s = if l > 1e-12 { 1.0 / l } else { 1.0 };
            [(t[0] * s) as f32, (t[1] * s) as f32, (t[2] * s) as f32]
        };
        let mut k = 0;
        while k + 2 < job.src.index.len() {
            let (a, b, c) = (
                job.src.index[k] as usize,
                job.src.index[k + 1] as usize,
                job.src.index[k + 2] as usize,
            );
            k += 3;
            if !(idset.contains(&a) && idset.contains(&b) && idset.contains(&c)) {
                continue;
            }
            for vi in [a, b, c] {
                let p = points[vi];
                proxy_positions.push([p[0] as f32, p[1] as f32, p[2] as f32]);
                proxy_normals.push(xform_normal(job.src.normals[vi]));
                let t = glass_rain_math::pane_uv(points[vi], &frame);
                proxy_uv.push([t[0] as f32, t[1] as f32]);
                proxy_rect.push(rect);
                proxy_pane.push([
                    frame.physical_size[0] as f32,
                    frame.physical_size[1] as f32,
                    kind,
                    slot,
                ]);
                proxy_indices.push(proxy_positions.len() as u32 - 1);
            }
        }
        out.push(GlassRainPane {
            name: frame.name.clone(),
            side: frame.side.clone(),
            source_node: job.src.node.clone(),
            ids: job.ids.clone(),
            center: frame.center,
            normal: frame.normal,
            horizontal: frame.horizontal,
            vertical: frame.vertical,
            physical_size: frame.physical_size,
            min: frame.min,
            source_center: glass_rain_math::pane_source_center(&frame, &from_car),
            uv, native_uv: native, mask: mask.data, mask_size: mask.size,
            proxy_positions,
            proxy_normals,
            proxy_uv,
            proxy_rect,
            proxy_pane,
            proxy_indices,
        });
    }
    out
}

pub fn load_car<S: CarSink>(sink: &mut S, inp: &CarInputs, parsed: Parsed) -> Result<CarResult, String> {
    // ---- cam verisi
    let mut glass: Vec<(String, GlassSpec)> = parse_material_glass(inp.glass_ext);
    for (name, spec) in parse_material_glass(inp.glass_pbr) {
        if let Some(slot) = glass.iter_mut().find(|(k, _)| *k == name) { slot.1 = spec; } else { glass.push((name, spec)); }
    }
    glass.retain(|(k, _)| k != "Red_Glass");

    let Parsed { gltf, views, mat_tex, mat_detail, mat_normal, mat_mr, used_images, images } = parsed;
    let materials: Vec<Value> = gltf["materials"].as_array().cloned().unwrap_or_default();
    let mirror_base = materials.len() as u32 + CAR_MIRROR_MAT_BASE_OFFSET as u32;
    let mat_names: Vec<String> = materials.iter().map(|m| m["name"].as_str().unwrap_or("").to_string()).collect();
    let skin = inp.skin;
    let overrides = skin.map(|s| s["overrides"].clone()).unwrap_or(Value::Null);
    let has_aobody3 = overrides.get("aobody3").map(|v| !v.is_null() && v != "").unwrap_or(false);

    // lamba grupları
    let groups: Vec<(Vec<&str>, u32)> = vec![
        (vec!["ledrearbrake", "lights_rear_brakes", "lights_boot_tail_brake_light", "Pit_Light_001"], 0xff1c0a),
        (vec!["lights_rear_tail_left", "lights_rear_tail_right", "lights_red_rear_side_left", "lights_red_rear_side_right", "lights_bumper_rear_diffuser_red"], 0xff1808),
        (vec!["lights_front_lowbeams_left", "lights_front_lowbeams_right", "lights_front_drl_2"], 0xddeaff),
        (vec!["lights_front_highbeams"], 0xddeaff),
        (vec!["lights_rear_reverse"], 0xe2f2ff),
        (vec!["lights_front_ind_left", "lights_rear_ind_left"], 0xff9a12),
        (vec!["lights_front_ind_right", "lights_rear_ind_right"], 0xff9a12),
        (vec!["interior_e_SUB1", "door_lf_ok_alpha_SUB3", "door_rf_ok_alpha_SUB3", "f_steer270_SUB2", "spedook_SUB2", "tahook_SUB2", "petrolook_SUB2", "oilook_SUB2"], 0xffffff),
        (vec!["LED_0"], 0xffffff), (vec!["LED_1"], 0xffffff), (vec!["LED_2"], 0xffffff), (vec!["LED_3"], 0xffffff), (vec!["LED_4"], 0xffffff),
    ];
    let mut lamp_nodes: HashMap<String, Lamp> = HashMap::new();
    for (index, (names, color)) in groups.iter().enumerate() {
        let emissive: Vec<f64> = if index >= 8 { vec![150.0 / 255.0; 3] } else { [16u32, 8, 0].iter().map(|s| srgb_to_linear(((color >> s) & 255) as f64 / 255.0)).collect() };
        for name in names {
            let unmasked = *name == "ledrearbrake" || (2..=6).contains(&index);
            // İbre mesh'leri (?dark gece parlaması yalnız bunlara): emissive 1.002 ile ayrışır (görsel fark ~0, shader r > 1.001 ile tanır).
            let is_needle = matches!(*name, "spedook_SUB2" | "tahook_SUB2" | "petrolook_SUB2" | "oilook_SUB2");
            let emissive: Vec<f64> = if is_needle { emissive.iter().map(|v| v * 1.002).collect() } else { emissive.clone() };
            lamp_nodes.insert((*name).to_string(), Lamp {
                fields: vec![("lamp_kind", json!(index + 1)), ("emissive", json!(emissive)), ("lamp_unmasked", json!(unmasked))],
                lamp_kind: index as i64 + 1, unmasked,
            });
        }
    }
    for i in 0..20 {
        lamp_nodes.insert(format!("LED_RPM_{i}"), Lamp { fields: vec![("unlit", json!(true)), ("emissive", json!([5.0, 5.0, 5.0]))], lamp_kind: 0, unmasked: false });
    }

    let mut ld = Loader {
        sink, gltf: gltf.clone(), views, animations: inp.animations, mirror_base, registered: HashMap::new(),
        cabin_variants: vec![], cabin_windows: vec![], halo_ready: false, source_materials: vec![], lamp_materials: vec![],
        windscreen_materials: vec![], lamp_nodes, buckets: vec![], bucket_index: HashMap::new(), glass_sources: HashMap::new(), wiper_sources: HashMap::new(), anchors: HashMap::new(),
        mesh_count: 0, bulb_depth: 0, bulb_sum: [[0.0; 4]; 2],
        mirror_bounds: std::array::from_fn(|_| MirrorBounds { min: [f64::INFINITY; 3], max: [f64::NEG_INFINITY; 3], n: [0.0; 3], count: 0 }),
        brake_discs: ["GEO_DISC_LF", "GEO_DISC_LF001", "GEO_DISC_LF002", "GEO_DISC_LF003"], mat_names: mat_names.clone(),
    };
    let mut result = CarResult { skin_overrides: overrides.clone(), ..Default::default() };

    for mi in 0..3u32 {
        let mut spec = Map::new();
        spec.insert("id".into(), json!(mirror_base + mi));
        spec.insert("double_sided".into(), json!(true));
        spec.insert("mirror_idx".into(), json!(mi));
        ld.add_mat(spec);
    }

    // ---- malzemeler
    let palette = skin.map(|s| s["cmSkin"].clone()).unwrap_or(Value::Null);
    for (i, m) in materials.iter().enumerate() {
        let pbr = &m["pbrMetallicRoughness"];
        let name = m["name"].as_str().unwrap_or("");
        let sm = glass.iter().find(|(k, _)| k == name).or_else(|| glass.iter().find(|(k, _)| k.eq_ignore_ascii_case(name))).map(|(_, s)| s);
        let is_glass = sm.is_some() || is_glass_name(name);
        let glass_optics: [f64; 4] = match sm { Some(s) => [s.ior, f0_from_ior(s.film_ior), f90_from_ior(s.film_ior), s.thickness_mult], None => [0.0; 4] };
        let spec_ext = &m["extensions"]["KHR_materials_specular"];
        let cc_ext = &m["extensions"]["KHR_materials_clearcoat"];
        let surface_ext = [spec_ext["specularFactor"].as_f64().unwrap_or(1.0), cc_ext["clearcoatFactor"].as_f64().unwrap_or(0.0), cc_ext["clearcoatRoughnessFactor"].as_f64().unwrap_or(0.0), 1.0];
        let glass_tint: [f64; 4] = match sm {
            Some(s) => [s.profile_fix, (1.0 - s.desaturate).clamp(0.0, 1.0),
                s.brightness.or_else(|| inp.kn5[name]["props"]["ksDiffuse"].as_f64()).unwrap_or(1.0), 1.0],
            None => [0.0, 1.0, 1.0, if name == "INTERNAL_glass" { 0.0 } else { 1.0 }],
        };
        // skin3 gövde malzemesi her zaman çıkartma-kapsama (decal) karışımı
        // kullanır (`mix(boya, doku, alfa)`): uzak araç boyası (xform.paint) +
        // RemoteSkin AOBODY3, yerli kaplama seçiminden bağımsız çalışmalıdır.
        // `has_aobody3` yalnız doku baytlarını seçer (override/yerleşik),
        // karışım bayrağını değil.
        let is_skin3 = name == "skin3";
        let alpha_test = if name == "EXT_Plastic_Gloss" || name == "carbonfront" || name == "INT_CAGE_SHDR" { 0.0 }
            else if m["alphaMode"] == "MASK" { m["alphaCutoff"].as_f64().unwrap_or(0.5) } else { 0.0 };
        let emissive: [f64; 3] = arr_f64(&m["emissiveFactor"], [0.0; 3]);
        let det = mat_detail.get(&i);
        let base_color: [f64; 4] = arr_f64(&pbr["baseColorFactor"], [1.0; 4]);
        let mut base_color = base_color;
        let mut paint_color = [0.07, 0.075, 0.09];
        let mut emissive = emissive;
        let mut tex_id: i64 = mat_tex.get(&i).map(|v| *v as i64).unwrap_or(-1);
        let mut detail_tex_id: i64 = det.map(|d| d.0 as i64).unwrap_or(-1);
        let mut glass_optics_out: Vec<f64> = if sm.is_some() || is_glass { glass_optics.to_vec() } else { surface_ext.to_vec() };
        let mut unlit = false;

        let paint_hex = palette["carPaint"]["color"].as_str().filter(|c| is_hex(c, &[6, 8]));
        // `red-2` gibi kaplamalarda `carPaint.enabled == false` iken `#FFF7EFEF`
        // beyazı gövdeye basma: yalnız enabled açıkken (veya anahtar yokken) boya.
        let paint_enabled = palette["carPaint"]["enabled"].as_bool().unwrap_or(true);
        // Uzak-araç yalıtımı için yerli cmSkin tonu izi (renksiz tabana dönüş için).
        let mut skinned = false;
        if name == "skin3" && paint_enabled && paint_hex.is_some() {
            let linear = hex_linear(paint_hex.unwrap());
            base_color = [linear[0], linear[1], linear[2], base_color[3]];
            paint_color = linear;
        } else if m["extras"]["acMaterialDetail"].is_null() || m["extras"]["acMaterialDetail"] == false {
            if let Some(key) = skin_tint_key(name) {
                if let Some(tint) = palette[key]["colors"][0].as_str().filter(|c| is_hex(c, &[6])) {
                    let l = hex_linear(tint);
                    base_color = [l[0], l[1], l[2], base_color[3]];
                    skinned = true;
                }
            }
        }
        if name == "INT_interior_roof" {
            base_color = [base_color[0] * 0.4, base_color[1] * 0.4, base_color[2] * 0.4, base_color[3]];
            glass_optics_out = vec![0.0, 0.0, 0.0, 2.0];
        }
        if name == "interior_nav" {
            result.nav_texture = Some(9600);
            ld.sink.mark_car_display_texture(9600);
            ld.sink.upload_blank_nav(9600, 384, 192);
            tex_id = 9600;
            detail_tex_id = -9;
        }
        if name == "HKS EVC" { unlit = true; base_color = [0.0, 0.0, 0.0, 1.0]; emissive = [1.45; 3]; }
        let img_name = |t: i64| gltf["images"].get(t as usize).and_then(|im| im["name"].as_str()).unwrap_or("");
        if (name == "Material #40" && img_name(tex_id) == "blue.png") || (name == "Material #41" && img_name(tex_id) == "1_700a.png") {
            unlit = true;
            emissive = [0.30, 0.55, 1.80];
        }
        // Uzak-araç renk yalıtımı: gövde-dışı malzemelerde `paint_color`
        // (shader'da mat.paint.rgb bu malzemelerde ÖLÜDÜR — yalnız skin3
        // karışımında ve cam bayrağında (`paint.w`) kullanılır) renksiz tabanı
        // taşır, böylece renderer yerli cmSkin tonunu uzak arabaya kopyalamaz.
        // Jant/fren denetimi: GLB'de `EXT_RIM*`/`tyre`/`Brake_Caliper_Color`
        // malzemeleri `skin_tint_key` dışında — renkleri `metal_detail_rim`/
        // `caliper_detail` doku override'larıyla gelir, taban tonu uygulanmaz.
        if !is_skin3 {
            let ub = if skinned { arr_f64(&pbr["baseColorFactor"], [1.0; 4]) } else { base_color };
            paint_color = [ub[0], ub[1], ub[2]];
        }
        let mut spec = Map::new();
        spec.insert("id".into(), json!(i));
        spec.insert("base_color".into(), json!(base_color));
        spec.insert("emissive".into(), json!(emissive));
        spec.insert("roughness".into(), json!(pbr["roughnessFactor"].as_f64().unwrap_or(0.5)));
        spec.insert("metallic".into(), json!(pbr["metallicFactor"].as_f64().unwrap_or(0.0)));
        spec.insert("alpha_test".into(), json!(if is_glass { 0.0 } else { alpha_test }));
        spec.insert("double_sided".into(), json!(m["doubleSided"].as_bool().unwrap_or(false) || (is_glass && sm.is_none())));
        spec.insert("transparent".into(), json!(m["alphaMode"] == "BLEND" && !is_glass));
        spec.insert("is_glass".into(), json!(is_glass));
        spec.insert("glass_optics".into(), json!(glass_optics_out));
        spec.insert("glass_tint".into(), json!(glass_tint));
        spec.insert("decal_mode".into(), json!(is_skin3));
        spec.insert("decal_over_detail".into(), json!(name == "corbonHOOD" && has_aobody3));
        spec.insert("paint_color".into(), json!(paint_color));
        spec.insert("tex_id".into(), json!(tex_id));
        spec.insert("detail_tex_id".into(), json!(detail_tex_id));
        spec.insert("normal_tex_id".into(), json!(mat_normal.get(&i).map(|v| *v as i64 + 4000).unwrap_or(-1)));
        spec.insert("mr_tex_id".into(), json!(mat_mr.get(&i).map(|v| *v as i64 + 4000).unwrap_or(-1)));
        spec.insert("detail_repeat".into(), json!(det.map(|d| d.1).unwrap_or(1.0)));
        spec.insert("detail_amount".into(), json!(det.map(|d| d.2).unwrap_or(0.0)));
        spec.insert("is_interior".into(), json!(is_interior_name(name)));
        spec.insert("polygon_offset".into(), json!(name.starts_with("decal_") || name.starts_with("vehiclelights_int_lit")));
        spec.insert("mirror_idx".into(), json!(-1));
        if unlit { spec.insert("unlit".into(), json!(true)); }
        ld.source_materials.push(spec.clone());
        ld.add_mat(spec);
    }

    // ---- sahne
    let scene = &gltf["scenes"][gltf["scene"].as_u64().unwrap_or(0) as usize];
    let identity: Mat = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
    for r in scene["nodes"].as_array().cloned().unwrap_or_default() { ld.visit(r.as_u64().unwrap() as usize, &identity, 0, None, "", false, false); }

    let windows = std::mem::take(&mut ld.cabin_windows);
    for (p, i) in &windows { ld.sink.cabin_add_window(p, i); }
    let _ready = ld.sink.cabin_build();

    // Altı pane: kabin yolundan bağımsız, aynı ham geometriden.
    result.glass_panes = build_glass_rain_panes(&ld.glass_sources);

    // Silecek lastikleri: aynı gezintide toplanan SUB1 ham geometrisinden.
    result.wiper_blades = build_wiper_blades(&ld.wiper_sources);

    if ld.bulb_sum[0][3] > 0.0 && ld.bulb_sum[1][3] > 0.0 {
        let avg = |a: [f64; 4]| [(a[0] / a[3]) as f32, (a[1] / a[3]) as f32, (a[2] / a[3]) as f32];
        let (l, r) = (avg(ld.bulb_sum[0]), avg(ld.bulb_sum[1]));
        ld.sink.set_headlight_anchors(l, r);
    }
    for i in 0..3 {
        let (min, max, mut n, count) = { let mb = &ld.mirror_bounds[i]; (mb.min, mb.max, mb.n, mb.count) };
        if count > 0 {
            let len = { let l = hypot3(n[0], n[1], n[2]); if l == 0.0 { 1.0 } else { l } };
            n = [n[0] / len, n[1] / len, n[2] / len];
            if n[2] < 0.0 { n = [-n[0], -n[1], -n[2]]; }
            ld.sink.set_mirror_bounds(i, [min[0] as f32, min[1] as f32, min[2] as f32], [max[0] as f32, max[1] as f32, max[2] as f32]);
            ld.sink.set_mirror_geometry(i as u32,
                [((min[0] + max[0]) * 0.5) as f32, ((min[1] + max[1]) * 0.5) as f32, ((min[2] + max[2]) * 0.5) as f32],
                [n[0] as f32, n[1] as f32, n[2] as f32]);
        }
    }

    // egzoz alevi (R35 çift çıkış; JS `exhaust-flames.js` 3 şerit/çıkış + eksen
    // kapağı tasarımına karşılık 3 çapraz quad/çıkış; zamanlama/zarf/kare
    // seçimi `exhaust_flame.rs` + `car.wgsl` flame_anim ile 1:1).
    // DDS kareleri (`x0,x1,x5,x7,x8.dds`, R35 paketi `source/texture/flames/`)
    // + SpotLight (`0xffa54b`, 1.25 m, 60°, .65, decay 2, şiddet 6) bağlanana
    // kadar prosedürel çekirdek; gereken tarayıcı/lib çağrıları rapordadır.
    {
        let id = mirror_base + 98;
        let mut spec = Map::new();
        spec.insert("id".into(), json!(id));
        spec.insert("base_color".into(), json!([1, 1, 1, 1]));
        spec.insert("emissive".into(), json!([1, 0.4, 0.05]));
        spec.insert("roughness".into(), json!(1));
        spec.insert("transparent".into(), json!(true));
        spec.insert("double_sided".into(), json!(true));
        spec.insert("lamp_kind".into(), json!(15));
        ld.add_mat(spec);
        let (mut fv, mut fi): (Vec<f32>, Vec<u32>) = (vec![], vec![]);
        let mut f_base = 0u32;
        let (len, rad) = (0.58f64, 0.095f64);
        for tx in [-0.48f64, 0.48] {
            let (ty, tz) = (0.29f64, 2.26f64);
            for r in 0..3 {
                let ang = (r as f64 * std::f64::consts::PI) / 3.0;
                let (ux, uy) = (ang.cos() * rad, ang.sin() * rad);
                let rows: [[f64; 8]; 4] = [
                    [tx - ux, ty - uy, tz, 0.0, 1.0, 0.0, 0.0, 0.0],
                    [tx + ux, ty + uy, tz, 0.0, 1.0, 0.0, 0.0, 1.0],
                    [tx + ux * 0.45, ty + uy * 0.45, tz + len, 0.0, 1.0, 0.0, 1.0, 1.0],
                    [tx - ux * 0.45, ty - uy * 0.45, tz + len, 0.0, 1.0, 0.0, 1.0, 0.0],
                ];
                for row in rows { fv.extend(row.iter().map(|v| *v as f32)); }
                fi.extend_from_slice(&[f_base, f_base + 1, f_base + 2, f_base, f_base + 2, f_base + 3]);
                f_base += 4;
            }
        }
        ld.sink.add_car_mesh(id, 0, &pack_f32(&fv), &pack_u32(&fi), false, true);
    }

    let buckets = std::mem::take(&mut ld.buckets);
    for b in &buckets { ld.sink.add_car_mesh(b.mat_id, b.part_group, &pack_f32(&b.verts), &pack_u32(&b.idxs), b.cockpit_hidden, b.cockpit_ext_hidden); }

    if let Some(c) = ld.anchors.get("DISPLAY_GEAR").copied() {
        let e = ld.anchors.get("DISPLAY_EVC").copied();
        ld.sink.set_gauge_anchors([c[12], c[13], c[14]], e.map(|m| [m[12], m[13], m[14]]));
    }
    // ---- kadran ekranları (tuval çizimi tarayıcı tarafında)
    ld.sink.invalidate_instruments();
    for (index, spec) in display_specs().iter().enumerate() {
        let Some(world) = ld.anchors.get(spec.anchor).copied() else { continue };
        let id = mirror_base + 100 + index as u32;
        let texture_id = 9000 + index as u32;
        ld.sink.mark_car_display_texture(texture_id);
        let width = (spec.size * spec.layout.chars().count() as f64 * 0.66).max(spec.size * 1.25);
        let height = spec.size;
        let canvas_w = (256.0 * width / height).round() as u32;
        let mut mat = Map::new();
        mat.insert("id".into(), json!(id));
        mat.insert("base_color".into(), json!([1, 1, 1, 1]));
        mat.insert("emissive".into(), json!(spec.color.iter().map(|v| srgb_to_linear(v / 255.0) * spec.intensity).collect::<Vec<_>>()));
        mat.insert("alpha_test".into(), json!(0.08));
        mat.insert("polygon_offset".into(), json!(true));
        mat.insert("transparent".into(), json!(true));
        mat.insert("is_interior".into(), json!(true));
        mat.insert("unlit".into(), json!(true));
        mat.insert("tex_id".into(), json!(texture_id));
        ld.add_mat(mat);
        let camera = [-0.369656f64, 1.1144, 0.23748];
        let normal = transform_normal(&world, 0.0, 0.0, 1.0);
        let toward: f64 = (0..3).fold(0.0, |d, i| d + normal[i] * (camera[i] - world[12 + i] as f64));
        let facing = if toward < 0.0 { -1.0 } else { 1.0 };
        let x = spec.x - if spec.align == "RIGHT" { facing * width / 2.0 } else { 0.0 };
        let z = spec.z + facing * 0.0015;
        let corners: [[f64; 4]; 4] = [[-1.0, 1.0, 0.0, 0.0], [1.0, 1.0, 1.0, 0.0], [1.0, -1.0, 1.0, 1.0], [-1.0, -1.0, 0.0, 1.0]];
        let mut verts: Vec<f32> = Vec::with_capacity(32);
        for [dx, dy, u, v] in corners {
            let p = transform_point(&world, x + dx * facing * width / 2.0, spec.y + dy * height / 2.0, z);
            verts.extend(p.iter().map(|c| *c as f32));
            verts.extend(normal.iter().map(|c| (c * facing) as f32));
            verts.push(u as f32); verts.push(v as f32);
        }
        ld.sink.add_car_mesh(id, if spec.anchor == "STEER_13" { 1 } else { 0 }, &pack_f32(&verts), &pack_u32(&[0, 3, 2, 0, 2, 1]), false, false);
        result.displays.push(DisplayRef { index, texture_id, name: spec.name, anchor: spec.anchor, align: spec.align, initial: spec.initial, width_px: canvas_w, height_px: 256 });
    }

    result.meshes = ld.mesh_count;
    result.draw_batches = buckets.len();
    result.textures = used_images.len();
    result.needs_halo = ld.halo_ready;
    result.images = images;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MockSink {
        pub meshes: Vec<(u32, u8, bool, bool)>,
    }

    impl CarSink for MockSink {
        fn add_car_material(&mut self, _json: &str) {}
        fn add_car_mesh(&mut self, material_id: u32, part_group: u8, _vertices: &[u8], _indices: &[u8], cockpit_hidden: bool, cockpit_ext_hidden: bool) {
            self.meshes.push((material_id, part_group, cockpit_hidden, cockpit_ext_hidden));
        }
        fn set_paddle_clip(&mut self, _slot: usize, _json: &str) {}
        fn set_wiper_clip(&mut self, _side: usize, _json: &str) {}
        fn set_wheel_node(&mut self, _idx: usize, _parent: &[f32], _world: &[f32]) {}
        fn set_steer_pivot(&mut self, _x: f32, _y: f32, _z: f32) {}
        fn set_steer_axis(&mut self, _x: f32, _y: f32, _z: f32) {}
        fn set_needle_pivot(&mut self, _kind: u8, _x: f32, _y: f32, _z: f32) {}
        fn set_needle_axis(&mut self, _kind: u8, _x: f32, _y: f32, _z: f32) {}
        fn cabin_add_window(&mut self, _positions: &[f64], _indices: &[u32]) {}
        fn cabin_build(&mut self) -> bool { true }
        fn set_headlight_anchors(&mut self, _l: [f32; 3], _r: [f32; 3]) {}
        fn set_mirror_bounds(&mut self, _idx: usize, _min: [f32; 3], _max: [f32; 3]) {}
        fn set_mirror_geometry(&mut self, _idx: u32, _c: [f32; 3], _n: [f32; 3]) {}
        fn add_wheel_halo(&mut self, _led: u32, _material_id: u32, _vertices: &[u8]) {}
        fn invalidate_instruments(&mut self) {}
        fn mark_car_display_texture(&mut self, _id: u32) {}
        fn upload_blank_nav(&mut self, _id: u32, _width: u32, _height: u32) {}
    }

    #[test]
    fn cockpit_exterior_matches_real_rear_nodes() {
        // Gerçek `car.glb` (bkxhm R35) arka/dış düğümleri: kokpitten görünmez.
        for n in [
            "bump_rear_ok_SUB0", "bump_rear_ok_SUB5", "bump_rear_ok_SUB011", "bump_rear_ok_SUB1",
            "bump_rear_ok_red_glass_left", "bump_rear_ok_red_glass_right",
            "bump_rear_ok_diffuser_glass_red", "bump_rear_ok_diffuser_light_base",
            "boot_ok_SUB0", "boot_ok_SUB1", "boot_ok_SUB2", "boot_ok.011",
            "lights_rear_brakes", "lights_rear_tail_left", "lights_rear_tail_right",
            "lights_rear_ind_left", "lights_rear_ind_right", "lights_rear_misc_1",
            "lights_rear_misc_2", "lights_rear_reverse",
            "lights_red_rear_side_left", "lights_red_rear_side_right",
            "lights_bumper_rear_diffuser_red", "lights_boot_tail_brake_light",
            "ledrearbrake", "rear_plate", "exhaust001",
        ] {
            assert!(cockpit_exterior_part_name(n), "{n} gizlenmeli");
        }
    }

    #[test]
    fn cockpit_exterior_rejects_visible_nodes() {
        // Sürücü gözünden görünenler: kaput, kapılar, aynalar, silecekler,
        // camlar, kokpit, koltuklar, direksiyon, tekerler, göstergeler, ön tampon/farlar.
        for n in [
            "bonnet_ok", "bonnet_ok_SUB1",
            "door_lf_ok", "door_lf_ok_SUB0", "door_rf_ok_SUB3",
            "door_lf_ok_Mirror", "interior_Mirror",
            "interior_dash", "interior_ao_SUB0",
            "wipers_left", "wipers_left_SUB1", "wipers_right_SUB0",
            "glass_lf_ok_ext", "windscreen_ok_ext", "windscreen_ok_ext_rear_sides",
            "seat_r_SUB5", "f_steer270_SUB5", "steering_base_SUB1",
            "WHEEL_LF", "TYRE_235_35_19_LF",
            "LED_0", "LED_RPM_10", "ARROW_RPM", "gear_gauge",
            "bump_front_ok_SUB5", "lights_front_lowbeams_left",
        ] {
            assert!(!cockpit_exterior_part_name(n), "{n} gizlenmemeli");
        }
    }

    #[test]
    fn mock_sink_accepts_ext_hidden_flag() {
        let mut s = MockSink { meshes: vec![] };
        s.add_car_mesh(1, 0, &[], &[], false, true);
        s.add_car_mesh(2, 0, &[], &[], false, false);
        assert_eq!(s.meshes, vec![(1, 0, false, true), (2, 0, false, false)]);
    }
}
