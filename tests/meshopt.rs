//! Meshopt Rust çözücüsü ↔ üretim (wasm) çözücüsü; gerçek varlıklarla (tests/gen_meshopt_fixture.mjs).
#[path = "../src/meshopt.rs"]
mod meshopt;
#[path = "../src/gzip.rs"]
mod gzip;
use serde_json::Value;

fn fnv(b: &[u8]) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for x in b { h ^= *x as u64; h = h.wrapping_mul(0x100000001b3); }
    format!("{h:x}")
}

const ROOT: &str = "/Users/emrekavsa/Projects/shutoko-nightdrive-rs/web/public/";

#[test]
fn meshopt_matches_production_decoder() {
    let fx: Value = serde_json::from_str(include_str!("fixtures/meshopt.json")).unwrap();
    let s = |v: &Value| v.as_str().unwrap().to_string();
    let u = |v: &Value| v.as_u64().unwrap() as usize;
    let mut kinds = std::collections::BTreeSet::new();
    let mut cache: std::collections::HashMap<String, Vec<u8>> = Default::default();
    for g in fx["glb"].as_array().unwrap() {
        let file = s(&g["file"]);
        let data = cache.entry(file.clone()).or_insert_with(|| std::fs::read(format!("{ROOT}{file}")).unwrap());
        let src = &data[u(&g["off"])..u(&g["off"]) + u(&g["len"])];
        let out = meshopt::decode_gltf_buffer(u(&g["count"]), u(&g["stride"]), src, &s(&g["mode"]), &s(&g["filter"])).unwrap();
        assert_eq!(fnv(&out), s(&g["hash"]), "{file} mode {} stride {}", g["mode"], g["stride"]);
        kinds.insert(format!("{}/{}/v{}", g["mode"], g["stride"], src[0] & 0x0f));
    }
    for t in fx["tiles"].as_array().unwrap() {
        let file = s(&t["file"]);
        let raw = std::fs::read(format!("{ROOT}maps/srp-093/{file}")).unwrap();
        let bytes = gzip::gunzip(&raw).unwrap();
        let end = 8 + u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
        let data = &bytes[end..];
        let v = &data[u(&t["vOff"])..u(&t["vOff"]) + u(&t["vLen"])];
        let i = &data[u(&t["iOff"])..u(&t["iOff"]) + u(&t["iLen"])];
        let vo = meshopt::decode_gltf_buffer(u(&t["vCount"]), u(&t["vStride"]), v, "ATTRIBUTES", "NONE").unwrap();
        let io = meshopt::decode_gltf_buffer(u(&t["iCount"]), 4, i, "INDICES", "NONE").unwrap();
        assert_eq!(fnv(&vo), s(&t["vHash"]), "tile {file} vertex");
        assert_eq!(fnv(&io), s(&t["iHash"]), "tile {file} index");
    }
    println!("kapsanan: {kinds:?}");
}
