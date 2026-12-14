//! Trafik yükleyici Rust portu ↔ JS yükleyicinin motora yaptığı çağrılar (doku verisi hariç: Basis çözümü tarayıcıda).
#[path = "../src/meshopt.rs"]
mod meshopt;
#[path = "../src/glass_rain.rs"]
mod glass_rain;
#[path = "../src/car_loader.rs"]
mod car_loader;
#[path = "../src/traffic_loader.rs"]
mod traffic_loader;
#[path = "../src/gzip.rs"]
mod gzip;

use serde_json::{json, Value};
use traffic_loader::*;

fn u32le(b: &[u8], o: usize) -> u32 { u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) }
/// KTX2 v1/v2 başlığı ya da WebP (VP8/VP8L/VP8X) çerçevesinden (genişlik, yükseklik, mip, bc7).
fn image_dims(bytes: &[u8], ktx: bool) -> (u32, u32, u32, bool) {
    if ktx && bytes.len() > 48 && &bytes[..5] == b"\xabKTX " {
        if &bytes[5..7] == b"20" { return (u32le(bytes, 20), u32le(bytes, 24), u32le(bytes, 40).max(1), true); }
        if &bytes[5..7] == b"11" { return (u32le(bytes, 18), u32le(bytes, 22), u32le(bytes, 34).max(1), true); }
    }
    if bytes.len() > 30 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        let tag = &bytes[12..16];
        if tag == b"VP8 " && bytes.len() > 17 {
            let w = (u32le(bytes, 14) & 0x3fff) as u32; let h = (u32le(bytes, 16) & 0x3fff) as u32;
            if w > 0 && h > 0 { return (w, h, 1, false); }
        } else if tag == b"VP8L" && bytes.len() > 24 {
            let b0 = u32le(bytes, 21);
            let w = (b0 & 0x3fff) + 1; let h = ((b0 >> 14) & 0x3fff) + 1;
            if w > 0 && h > 0 { return (w, h, 1, false); }
        } else if tag == b"VP8X" && bytes.len() > 30 {
            let w = (u32::from(bytes[24]) | (u32::from(bytes[25]) << 8) | (u32::from(bytes[26]) << 16)) + 1;
            let h = (u32::from(bytes[27]) | (u32::from(bytes[28]) << 8) | (u32::from(bytes[29]) << 16)) + 1;
            if w > 0 && h > 0 { return (w, h, 1, false); }
        }
    }
    panic!("bilinmeyen görüntü biçimi");
}
fn fnv(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in bytes { h ^= *b as u64; h = h.wrapping_mul(0x100000001b3); }
    format!("{h:x}")
}
fn f32d(v: &[f32]) -> Value { json!(format!("TFloat32Array:{}:{}", v.len(), fnv(&v.iter().flat_map(|f| f.to_le_bytes()).collect::<Vec<_>>()))) }

#[derive(Default)]
struct Rec { calls: Vec<(String, Vec<Value>)>, tex: u32, models: u32 }
impl TrafficSink for Rec {
    fn begin_traffic_model(&mut self, id: &str, m: f32, s: f32, d: f32, v: &[f32], i: &[f32], vin: bool) -> u32 {
        self.tex = 0;
        self.calls.push(("begin_traffic_model".into(), vec![json!(id), json!(m as f64), json!(s as f64), json!(d as f64), f32d(v), f32d(i), json!(vin)]));
        self.models += 1; self.models - 1
    }
    fn add_traffic_texture(&mut self, model: u32, w: u32, h: u32, mips: u32, bc7: bool, _data: &[u8]) -> i32 {
        self.calls.push(("add_traffic_texture".into(), vec![json!(model), json!(w), json!(h), json!(mips), json!(bc7)]));
        self.tex += 1; (self.tex - 1) as i32
    }
    fn add_traffic_detail(&mut self, model: u32, w: u32, h: u32, mips: u32, bc7: bool, _data: &[u8]) -> i32 {
        self.calls.push(("add_traffic_detail_texture".into(), vec![json!(model), json!(w), json!(h), json!(mips), json!(bc7)]));
        self.tex += 1; (self.tex - 1) as i32
    }
    fn add_traffic_batch(&mut self, model: u32, r: f32, g: f32, b: f32, rough: f32, p: bool, gl: bool, br: bool, lk: u8, t: i32, v: &[u8], i: &[u8], dt: i32, da: f32, dr: f32) {
        self.calls.push(("add_traffic_batch".into(), vec![json!(model), json!(r as f64), json!(g as f64), json!(b as f64), json!(rough as f64), json!(p), json!(gl), json!(br), json!(lk), json!(t),
            json!(format!("TUint8Array:{}:{}", v.len(), fnv(v))), json!(format!("TUint8Array:{}:{}", i.len(), fnv(i))), json!(dt), json!(da as f64), json!(dr as f64)]));
    }
}

#[test]
fn traffic_loader_matches_reference_js() {
    let root = "/Users/emrekavsa/Projects/shutoko-nightdrive-rs/web/public/traffic/srp-093/fleet/";
    let fleet: Value = serde_json::from_slice(&std::fs::read(format!("{root}fleet.json")).unwrap()).unwrap();
    let gz: Vec<String> = fleet["gzipModels"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
    let want: Vec<(String, Vec<Value>)> = serde_json::from_str(include_str!("fixtures/traffic_transcript.json")).unwrap();
    // JS doku sırasını (w,h,mips,bc7) çözülmüş görüntüler olarak yeniden oynat.
    let mut rec = Rec::default();
    let mut wi = 0usize;
    for vehicle in fleet["vehicles"].as_array().unwrap() {
        let Some(near) = vehicle["near"].as_str() else { continue };
        if vehicle["id"] == "isuzu-haulerb" { continue; }
        let path = format!("{root}{near}{}", if gz.iter().any(|g| g == near) { ".gz" } else { "" });
        let mut bytes = std::fs::read(&path).unwrap();
        if bytes.starts_with(&[0x1f, 0x8b]) { bytes = gzip::gunzip(&bytes).unwrap(); }
        let mut plan = parse_vehicle(&bytes, vehicle).unwrap();
        begin_model(&mut rec, &mut plan, vehicle);
        let n = plan.images.len();
        let image_indices: Vec<usize> = plan.images.iter().map(|i| i.index).collect();
        // wi bu aracın beklenen add_traffic_texture çağrılarına işaret eder
        while want[wi].0 != "begin_traffic_model" { wi += 1; }
        wi += 1;
        for k in 0..n {
            // RS yönlendirmesi web/traffic-textures.js ile aynı: detay görüntüler
            // add_traffic_detail_texture alır. Boyutlar dosyadan okunur (KTX2 v1/v2
            // başlığı ya da WebP çerçevesi); bc7 = KTX2 (BC sıkıştırmalı test makinesi).
            let is_detail = plan.detail.values().any(|d| d.image_idx as usize == image_indices[k]);
            let (w, h, m, b) = image_dims(&plan.images[k].bytes, plan.images[k].mime == "image/ktx2");
            if is_detail { add_detail_texture(&mut rec, &mut plan, image_indices[k], w, h, m, b, &[]); }
            else { add_texture(&mut rec, &mut plan, image_indices[k], w, h, m, b, &[]); }
            wi += 1;
        }
        add_batches(&mut rec, &plan);
    }
    // doku verisi argümanını (6.) karşılaştırmadan çıkar
    let strip = |c: &(String, Vec<Value>)| -> (String, Vec<Value>) {
        let mut a = c.1.clone();
        if c.0 == "add_traffic_texture" || c.0 == "add_traffic_detail_texture" { a.truncate(5); }
        (c.0.clone(), a)
    };
    if std::env::var("UPDATE_TRAFFIC_FIXTURE").is_ok() {
        let out: Vec<(String, Vec<Value>)> = rec.calls.iter().map(|c| strip(c)).collect();
        std::fs::write("tests/fixtures/traffic_transcript.json", serde_json::to_string(&out).unwrap()).unwrap();
        return;
    }
    assert_eq!(want.len(), rec.calls.len(), "çağrı sayısı");
    let mut fails = Vec::new();
    for (i, (w, g)) in want.iter().zip(&rec.calls).enumerate() {
        let (w, g) = (strip(w), strip(g));
        let close = |a: &Value, b: &Value| a == b || matches!((a.as_f64(), b.as_f64()), (Some(x), Some(y)) if (x - y).abs() <= 1e-9 * x.abs().max(1.0));
        if w.0 != g.0 || w.1.len() != g.1.len() || !w.1.iter().zip(&g.1).all(|(a, b)| close(a, b)) { fails.push(format!("#{i} {}: {:?} != {:?}", w.0, w.1, g.1)); if fails.len() > 8 { break; } }
    }
    assert!(fails.is_empty(), "{} fark:\n{}", fails.len(), fails.join("\n"));
}

