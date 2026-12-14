//! Sürücü yükleyici Rust portu ↔ JS yükleyicinin motora yaptığı çağrılar.
#[path = "../src/meshopt.rs"]
mod meshopt;
#[path = "../src/glass_rain.rs"]
mod glass_rain;
#[path = "../src/car_loader.rs"]
mod car_loader;
#[path = "../src/driver_loader.rs"]
mod driver_loader;
#[path = "../src/gzip.rs"]
mod gzip;

use driver_loader::*;
use serde_json::Value;

fn fnv(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in bytes { h ^= *b as u64; h = h.wrapping_mul(0x100000001b3); }
    format!("{h:x}")
}

#[derive(Default)]
struct Rec { calls: Vec<(String, Vec<Value>)> }
impl DriverSink for Rec {
    fn add_car_material(&mut self, j: &str) { self.calls.push(("add_car_material".into(), vec![Value::String(j.into())])) }
    fn load_driver_rig(&mut self, j: &str) -> Result<u32, String> { self.calls.push(("load_driver_rig".into(), vec![Value::String(j.into())])); Ok(0) }
    fn add_driver_mesh(&mut self, m: u32, v: &[u8], i: &[u8]) {
        self.calls.push(("add_driver_mesh".into(), vec![m.into(), format!("TUint8Array:{}:{}", v.len(), fnv(v)).into(), format!("TUint8Array:{}:{}", i.len(), fnv(i)).into()]))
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
        (Value::String(x), Value::String(y)) if x != y => match (serde_json::from_str::<Value>(x), serde_json::from_str::<Value>(y)) {
            (Ok(p @ (Value::Object(_) | Value::Array(_))), Ok(q @ (Value::Object(_) | Value::Array(_)))) => close(&p, &q, path),
            _ => Err(format!("{path}: {x:.120} != {y:.120}")),
        },
        _ => if a == b { Ok(()) } else { Err(format!("{path}: {a} != {b}")) },
    }
}

#[test]
fn driver_loader_matches_reference_js() {
    let root = "/Users/emrekavsa/Projects/shutoko-nightdrive-rs/web/public/cars/bkxhm-nissan-gtr-21-rb-kit/";
    let read = |p: &str| std::fs::read(format!("{root}{p}")).unwrap();
    let meta: Value = serde_json::from_slice(&read("car.json")).unwrap();
    let anims = car_loader::decode_car_animations(&gzip::gunzip(&read("animations.bin.gz")).unwrap()).unwrap();
    let parsed = parse_driver(&read("driver.glb")).unwrap();
    let mut rec = Rec::default();
    let r = load_driver(&mut rec, &parsed, &meta, &anims).unwrap();
    println!("meshes {}", r.meshes);
    let want: Vec<(String, Vec<Value>)> = serde_json::from_str(include_str!("fixtures/driver_transcript.json")).unwrap();
    assert_eq!(want.len(), rec.calls.len(), "çağrı sayısı");
    let mut failures = Vec::new();
    for (i, (w, g)) in want.iter().zip(&rec.calls).enumerate() {
        if w.0 != g.0 { failures.push(format!("#{i}: {} != {}", w.0, g.0)); continue; }
        if let Err(e) = close(&Value::Array(w.1.clone()), &Value::Array(g.1.clone()), &format!("{}#{i}", w.0)) { failures.push(e); }
    }
    assert!(failures.is_empty(), "{} fark:\n{}", failures.len(), failures.join("\n"));
}
