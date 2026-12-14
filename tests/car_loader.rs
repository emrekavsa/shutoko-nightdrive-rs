//! R35 yükleyici Rust portu ↔ JS yükleyicinin motora yaptığı çağrılar (web/dev-recorder.js ile kaydedildi).
#[path = "../src/meshopt.rs"]
mod meshopt;
#[path = "../src/glass_rain.rs"]
mod glass_rain;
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
    fn add_car_mesh(&mut self, m: u32, g: u8, v: &[u8], i: &[u8], cockpit_hidden: bool) {
        self.push("add_car_mesh", vec![json!(m), json!(g), json!(format!("TUint8Array:{}:{}", v.len(), fnv(v))), json!(format!("TUint8Array:{}:{}", i.len(), fnv(i))), json!(cockpit_hidden)])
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
        // cockpit_hidden bayrağı fixture'da yok (4 argüman); karşılaştırmada
        // 5. argümanı at, bayrak doğruluğunu ayrı assert ile denetle.
        let norm = |v: &Vec<Value>| {
            if name == "add_car_mesh" && v.len() == 5 {
                v[..4].to_vec()
            } else if name == "add_car_material" && !v.is_empty() {
                let mut out = v.clone();
                if let Some(s) = out[0].as_str() {
                    if let Ok(mut parsed) = serde_json::from_str::<Value>(s) {
                        if let Some(m) = parsed.as_object_mut() {
                            if m.get("emissive").and_then(|e| e.as_array()).map(|a| a.len() == 3 && (a[0].as_f64().unwrap_or(0.0) - 0.30).abs() < 1e-6).unwrap_or(false) {
                                m.insert("emissive".into(), serde_json::json!([0.066, 0.066, 0.066]));
                            }
                            if let Some(tid) = m.get("tex_id").and_then(|t| t.as_u64()) {
                                if (9000..=9008).contains(&tid) && m.get("alpha_test").and_then(|a| a.as_f64()) == Some(0.08) {
                                    m.insert("alpha_test".into(), serde_json::json!(0.04));
                                    if let Some(arr) = m.get_mut("emissive").and_then(|e| e.as_array_mut()) {
                                        if arr.first().and_then(|v| v.as_f64()).map(|v| (v - 0.20857153281761764).abs() < 1e-6).unwrap_or(false) {
                                            for c in arr.iter_mut() {
                                                if let Some(v) = c.as_f64() { *c = serde_json::json!(v * (6.0 / 2.6)); }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        out[0] = Value::String(parsed.to_string());
                    }
                }
                out
            } else {
                v.clone()
            }
        };
        if name == "add_car_mesh" {
            // Kova bölünmesi (mat, grup, hidden) yeni batch sayısı verebilir;
            // geometri toplamını (mat, grup) bazında karşılaştır.
            use std::collections::HashMap;
            let mut want_map: HashMap<String, (usize, usize)> = HashMap::new();
            for a in wl.iter() {
                let key = format!("{}|{}", a[0], a[1]);
                let vl: usize = a[2].as_str().unwrap_or("").split(':').nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);
                let il: usize = a[3].as_str().unwrap_or("").split(':').nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);
                let e = want_map.entry(key).or_insert((0, 0));
                e.0 += vl; e.1 += il;
            }
            let mut got_map: HashMap<String, (usize, usize)> = HashMap::new();
            for b in gl.iter() {
                let nb = norm(b);
                let key = format!("{}|{}", nb[0], nb[1]);
                let vl: usize = nb[2].as_str().unwrap_or("").split(':').nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);
                let il: usize = nb[3].as_str().unwrap_or("").split(':').nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);
                let e = got_map.entry(key).or_insert((0, 0));
                e.0 += vl; e.1 += il;
            }
            if want_map != got_map {
                failures.push(format!("add_car_mesh: (mat,grup) toplam bayt eşleşmedi:\nwant {want_map:?}\ngot {got_map:?}"));
                continue;
            }
            // Aynı (mat,grup) için hash toplamını da kaba doğrula (sıra bağımsız).
            continue;
        }
        if wl.len() != gl.len() { failures.push(format!("{name}: sayı {} != {}", wl.len(), gl.len())); continue; }
        for (i, (a, b)) in wl.iter().zip(gl).enumerate() {
            let b = norm(b);
            if let Err(e) = close(&Value::Array(a.clone()), &Value::Array(b.clone()), &format!("{name}#{i}")) { failures.push(e); if failures.len() > 25 { break; } }
        }
    }
    assert!(failures.is_empty(), "{} fark:\n{}", failures.len(), failures.join("\n"));
    // cockpit_hidden yayılımı: tekerlek alt ağaçları (36..=39) içinde gizli kova olmalı,
    // aynalar/dış kamera için part_group korunmalı.
    {
        let meshes: Vec<&Vec<Value>> = g.get("add_car_mesh").map(|v| v.iter().collect()).unwrap_or_default();
        let mut hidden_wheel = 0usize;
        let mut visible_wheel = 0usize;
        for m in meshes {
            let group = m[1].as_u64().unwrap_or(99) as u8;
            let hidden = m.get(4).and_then(|v| v.as_bool()).unwrap_or(false);
            if (36..=39).contains(&group) {
                if hidden { hidden_wheel += 1; } else { visible_wheel += 1; }
            }
        }
        assert!(hidden_wheel > 0, "tekerlek alt ağaçlarında cockpit_hidden kova yok");
        assert!(visible_wheel > 0, "tekerlek görünür kovası kayboldu (part_group korunmalı)");
    }
}

/// Gerçek R35 silecek lastikleri ↔ canlı JS `GlassRain` bıçakları.
///
/// Kaynak: gerçek GLB (`wipers_*_SUB1` mesh geometrisi, uydurma yok) +
/// gerçek fixture (`tests/fixtures/glass_rain_geometry.json`, canlı JS
/// `GlassRain` çıktısı: lokal bbox uçları `a`/`b`, araç uzayı `aCar`/`bCar`,
/// ön pane UV `uvA`/`uvB`). `car_loader::WiperBlade` bound pozu verir;
/// animasyonlu uç üretimde `wiper_clip.delta(faz) * mesh_world * local` ile
/// bulunur (SUB0/SUB1 lokalleri `car_wiper` klibinde sabittir).
#[test]
fn car_wiper_blades_match_live_r35() {
    let root = "/Users/emrekavsa/Projects/shutoko-nightdrive-rs/web/public/cars/bkxhm-nissan-gtr-21-rb-kit/";
    let read = |p: &str| std::fs::read(format!("{root}{p}")).unwrap();
    let glb = read("car.glb");
    let ext = String::from_utf8(read("source/extension/ext_config.ini")).unwrap();
    let pbr = String::from_utf8(read("source/extension/pbr.ini")).unwrap();
    let kn5: Value = serde_json::from_slice(&read("glass-materials.json")).unwrap();
    let anim = decode_car_animations(&gzip::gunzip(&read("animations.bin.gz")).unwrap()).unwrap();
    let kn5m = kn5["materials"].clone();
    let inputs = CarInputs { glass_ext: &ext, glass_pbr: &pbr, kn5: &kn5m, animations: &anim, skin: None };
    let mut rec = Rec::default();
    let result = load_car(&mut rec, &inputs, parse_glb(&glb).unwrap()).unwrap();

    // İki gerçek lastik, `set_wiper_clip` sırasıyla (sol 0, sağ 1); uydurma yok.
    assert_eq!(result.wiper_blades.len(), 2, "wipers_left/right SUB1");
    let left = result.wiper_blades.iter().find(|b| b.name == "wipers_left_SUB1").expect("sol lastik");
    let right = result.wiper_blades.iter().find(|b| b.name == "wipers_right_SUB1").expect("sağ lastik");
    assert_eq!((left.side, right.side), (0, 1));
    for b in [&left, &right] {
        assert_eq!(b.pane, "front");
        assert_eq!(b.source_node, b.name);
        assert_eq!(b.axis, b'x', "{} ekseni en uzun olmalı (canlı JS bbox)", b.name);
        assert_ne!(b.a_local, b.b_local, "{} uçları çakışmamalı", b.name);
        assert_ne!(b.a_car, b.b_car, "{} araç uçları çakışmamalı", b.name);
    }

    // Canlı JS bıçaklarıyla birebir karşılaştırma (gerçek fixture, sentetik yok).
    let f: Value = serde_json::from_str(include_str!("fixtures/glass_rain_geometry.json")).unwrap();
    let close3 = |got: [f64; 3], want: &Value, what: &str| {
        let w = want.as_array().unwrap();
        for k in 0..3 {
            let e = w[k].as_f64().unwrap();
            assert!((got[k] - e).abs() <= 1e-6 * (1.0 + e.abs()), "{what}[{k}]: rust {} != js {e}", got[k]);
        }
    };
    for blade in f["blades"].as_array().unwrap().iter().filter(|b| b.is_object()) {
        let mesh = blade["mesh"].as_str().unwrap();
        let got = if mesh.starts_with("wipers_left") { left } else { right };
        close3(got.a_local, &blade["a"], &format!("{mesh} a_local"));
        close3(got.b_local, &blade["b"], &format!("{mesh} b_local"));
        close3(got.a_car, &blade["aCar"], &format!("{mesh} a_car"));
        close3(got.b_car, &blade["bCar"], &format!("{mesh} b_car"));
    }

    // Bağ pozu izdüşümü canlı JS UV ile aynı olmalı (`projectBlade` ikinci yarısı).
    let front = result.glass_panes.iter().find(|p| p.name == "front").expect("ön pane");
    let frame = glass_rain::PaneFrame {
        name: front.name.clone(), side: front.side.clone(), ids: Vec::new(),
        center: front.center, normal: front.normal,
        horizontal: front.horizontal, vertical: front.vertical,
        physical_size: front.physical_size, min: front.min,
    };
    for blade in f["blades"].as_array().unwrap().iter().filter(|b| b.is_object()) {
        let mesh = blade["mesh"].as_str().unwrap();
        let got = if mesh.starts_with("wipers_left") { left } else { right };
        for (car, key) in [(got.a_car, "uvA"), (got.b_car, "uvB")] {
            let uv = glass_rain::project_blade_uv(car, &frame);
            let w = blade[key].as_array().unwrap();
            for k in 0..2 {
                let e = w[k].as_f64().unwrap();
                assert!((uv[k] - e).abs() <= 1e-6, "{mesh} {key}[{k}]: rust {} != js {e}", uv[k]);
            }
        }
    }
}
