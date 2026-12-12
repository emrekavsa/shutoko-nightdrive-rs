//! Acoustics Rust portu ↔ JS referansı (tests/gen_acoustics_fixture.mjs).
#[path = "../src/acoustics.rs"]
mod acoustics;
use acoustics::*;
use serde_json::Value;

#[test]
fn acoustics_match_reference_js() {
    let fx: Value = serde_json::from_str(include_str!("fixtures/acoustics.json")).unwrap();
    let zones: Vec<Zone> = serde_json::from_value(fx["zones"].clone()).unwrap();
    let f = |v: &Value| v.as_f64().unwrap();
    let (mut inside, mut kinds) = (0, [0; 3]);
    for (n, c) in fx["cases"].as_array().unwrap().iter().enumerate() {
        let p = [f(&c["p"][0]), f(&c["p"][1]), f(&c["p"][2])];
        let out = environment_flat(&zones, p);
        assert_eq!(out[0], f(&c["amount"]), "case {n}: amount");
        assert_eq!(out[1], f(&c["idx"]), "case {n}: zone");
        assert_eq!(out[2], f(&c["kind"]), "case {n}: kind");
        if out[1] >= 0.0 {
            inside += 1;
            kinds[out[2] as usize] += 1;
            for i in 0..3 { assert_eq!(out[3 + i], f(&c["dims"][i]), "case {n}: dim {i}"); }
            for i in 0..12 { assert_eq!(out[6 + i], f(&c["reverb"][i]), "case {n}: reverb {i}"); }
        }
    }
    assert!(inside > 20, "yeterli bölge içi örnek yok: {inside}");
    println!("inside {inside}, kinds overpass/tunnel/parking {kinds:?}");
}
