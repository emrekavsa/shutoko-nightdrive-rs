//! R35 yükleyici Rust portu ↔ JS yükleyicinin motora yaptığı çağrılar (web/dev-recorder.js ile kaydedildi).
#[path = "../src/meshopt.rs"]
mod meshopt;
#[path = "../src/car_loader.rs"]
mod car_loader;
#[path = "../src/gzip.rs"]
mod gzip;

use car_loader::*;
use serde_json::{json, Value};
use std::collections::BTreeMap;

fn fnv(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in bytes { h ^= *b as u64; h = h.wrapping_mul(0x100000001b3); }
    format!("{h:x}")
}
fn num(v: f64) -> Value { json!(v) }
fn tf32(v: &[f32]) -> Value { json!(format!("TFloat32Array:{}:{}", v.len(), fnv(&v.iter().flat_map(|f| f.to_le_bytes()).collect::<Vec<_>>()))) }

#[derive(Default)]
struct Rec { calls: Vec<(String, Vec<Value>)> }
impl Rec { fn push(&mut self, n: &str, a: Vec<Value>) { self.calls.push((n.into(), a)); } }
impl CarSink for Rec {
    fn add_car_material(&mut self, j: &str) { self.push("add_car_material", vec![json!(j)]) }
    fn add_car_mesh(&mut self, m: u32, g: u8, v: &[u8], i: &[u8]) {
        self.push("add_car_mesh", vec![json!(m), json!(g), json!(format!("TUint8Array:{}:{}", v.len(), fnv(v))), json!(format!("TUint8Array:{}:{}", i.len(), fnv(i)))])
    }
    fn set_paddle_clip(&mut self, s: usize, j: &str) { self.push("set_paddle_clip", vec![json!(s), json!(j)]) }
    fn set_wiper_clip(&mut self, s: usize, j: &str) { self.push("set_wiper_clip", vec![json!(s), json!(j)]) }
    fn set_wheel_node(&mut self, i: usize, p: &[f32], w: &[f32]) { self.push("set_wheel_node", vec![json!(i), tf32(p), tf32(w)]) }
    fn set_steer_pivot(&mut self, x: f32, y: f32, z: f32) { self.push("set_steer_pivot", vec![num(x as f64), num(y as f64), num(z as f64)]) }
    fn set_steer_axis(&mut self, x: f32, y: f32, z: f32) { self.push("set_steer_axis", vec![num(x as f64), num(y as f64), num(z as f64)]) }
    fn set_needle_pivot(&mut self, k: u8, x: f32, y: f32, z: f32) { self.push("set_needle_pivot", vec![json!(k), num(x as f64), num(y as f64), num(z as f64)]) }
    fn set_needle_axis(&mut self, k: u8, x: f32, y: f32, z: f32) { self.push("set_needle_axis", vec![json!(k), num(x as f64), num(y as f64), num(z as f64)]) }
    fn cabin_add_window(&mut self, p: &[f64], i: &[u32]) {
        let pb: Vec<u8> = p.iter().flat_map(|f| f.to_le_bytes()).collect();
        let ib: Vec<u8> = i.iter().flat_map(|f| f.to_le_bytes()).collect();
        self.push("cabin_add_window", vec![json!(format!("TFloat64Array:{}:{}", p.len(), fnv(&pb))), json!(format!("TUint32Array:{}:{}", i.len(), fnv(&ib)))])
    }
    fn cabin_build(&mut self) -> bool { self.push("cabin_build", vec![]); true }
    fn set_headlight_anchors(&mut self, l: [f32; 3], r: [f32; 3]) { self.push("set_headlight_anchors", l.iter().chain(r.iter()).map(|v| num(*v as f64)).collect()) }
    fn set_mirror_bounds(&mut self, i: usize, a: [f32; 3], b: [f32; 3]) { let mut v = vec![json!(i)]; v.extend(a.iter().chain(b.iter()).map(|x| num(*x as f64))); self.push("set_mirror_bounds", v) }
    fn set_mirror_geometry(&mut self, i: u32, c: [f32; 3], n: [f32; 3]) { let mut v = vec![json!(i)]; v.extend(c.iter().chain(n.iter()).map(|x| num(*x as f64))); self.push("set_mirror_geometry", v) }
    fn add_wheel_halo(&mut self, led: u32, m: u32, v: &[u8]) { self.push("add_wheel_halo", vec![json!(led), json!(m), json!(format!("TUint8Array:{}:{}", v.len(), fnv(v)))]) }
    fn invalidate_instruments(&mut self) { self.push("invalidate_instruments", vec![]) }
    fn mark_car_display_texture(&mut self, id: u32) { self.push("mark_car_display_texture", vec![json!(id)]) }
    fn upload_blank_nav(&mut self, id: u32, w: u32, h: u32) {
        let mut blank = vec![0u8; (w * h * 4) as usize];
        for p in blank.chunks_exact_mut(4) { p[3] = 255; }
        self.push("upload_car_rgba_texture", vec![json!(id), json!(w), json!(h), json!(format!("TUint8Array:{}:{}", blank.len(), fnv(&blank)))])
    }
}

fn close(a: &Value, b: &Value, path: &str) -> Result<(), String> {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            let (x, y) = (x.as_f64().unwrap(), y.as_f64().unwrap());
            if x == y || (x - y).abs() <= 1e-12 * x.abs().max(y.abs()).max(1.0) { Ok(()) } else { Err(format!("{path}: {x} != {y}")) }
        }
        (Value::Object(x), Value::Object(y)) => {
            if x.len() != y.len() { return Err(format!("{path}: anahtarlar {:?} != {:?}", x.keys().collect::<Vec<_>>(), y.keys().collect::<Vec<_>>())); }
            for (k, v) in x { close(v, y.get(k).ok_or(format!("{path}.{k}: yok"))?, &format!("{path}.{k}"))?; }
            Ok(())
        }
        (Value::Array(x), Value::Array(y)) => {
            if x.len() != y.len() { return Err(format!("{path}: uzunluk {} != {}", x.len(), y.len())); }
            for (i, (p, q)) in x.iter().zip(y).enumerate() { close(p, q, &format!("{path}[{i}]"))?; }
            Ok(())
        }
        (Value::String(x), Value::String(y)) if x != y => {
            // JSON metinleri sayısal olarak karşılaştır
            match (serde_json::from_str::<Value>(x), serde_json::from_str::<Value>(y)) {
                (Ok(p @ (Value::Object(_) | Value::Array(_))), Ok(q @ (Value::Object(_) | Value::Array(_)))) => close(&p, &q, path),
                _ => Err(format!("{path}: {x:.120} != {y:.120}")),
            }
        }
        _ => if a == b { Ok(()) } else { Err(format!("{path}: {a} != {b}")) },
    }
}

#[test]
fn car_loader_matches_reference_js() {
    let root = "/Users/emrekavsa/Projects/shutoko-nightdrive-rs/web/public/cars/bkxhm-nissan-gtr-21-rb-kit/";
    let read = |p: &str| std::fs::read(format!("{root}{p}")).unwrap();
    let glb = read("car.glb");
    let ext = String::from_utf8(read("source/extension/ext_config.ini")).unwrap();
    let pbr = String::from_utf8(read("source/extension/pbr.ini")).unwrap();
    let kn5: Value = serde_json::from_slice(&read("glass-materials.json")).unwrap();
    let anim = decode_car_animations(&gzip::gunzip(&read("animations.bin.gz")).unwrap()).unwrap();
    let skins: Value = serde_json::from_slice(&read("skins.json")).unwrap();
    let list = skins["skins"].as_array().unwrap();
    let want_id = std::env::var("SKIN").ok();
    let skin_ref = match &want_id { Some(id) if id == "none" => None, Some(id) => list.iter().find(|s| s["id"] == id.as_str()), None => list.iter().find(|s| s["id"] == "satin-grey-white") };
    let skin = skin_ref.unwrap_or(&Value::Null);
    let kn5m = kn5["materials"].clone();
    let inputs = CarInputs { glass_ext: &ext, glass_pbr: &pbr, kn5: &kn5m, animations: &anim, skin: if skin.is_null() { None } else { Some(skin) } };
    let mut rec = Rec::default();
    let result = load_car(&mut rec, &inputs, parse_glb(&glb).unwrap()).unwrap();
    println!("meshes {} batches {} textures {} displays {}", result.meshes, result.draw_batches, result.textures, result.displays.len());

    let want: Vec<(String, Vec<Value>)> = serde_json::from_str::<Vec<(String, Vec<Value>)>>(include_str!("fixtures/car_transcript.json")).unwrap();
    let group = |calls: &[(String, Vec<Value>)]| {
        let mut m: BTreeMap<String, Vec<Vec<Value>>> = BTreeMap::new();
        for (n, a) in calls { m.entry(n.clone()).or_default().push(a.clone()); }
        m
    };
    let (w, g) = (group(&want), group(&rec.calls));
    assert_eq!(w.keys().collect::<Vec<_>>(), g.keys().collect::<Vec<_>>(), "çağrı türleri");
    let mut failures = Vec::new();
    for (name, wl) in &w {
        let gl = &g[name];
        if wl.len() != gl.len() { failures.push(format!("{name}: sayı {} != {}", wl.len(), gl.len())); continue; }
        for (i, (a, b)) in wl.iter().zip(gl).enumerate() {
            if let Err(e) = close(&Value::Array(a.clone()), &Value::Array(b.clone()), &format!("{name}#{i}")) { failures.push(e); if failures.len() > 25 { break; } }
        }
    }
    assert!(failures.is_empty(), "{} fark:\n{}", failures.len(), failures.join("\n"));
}
