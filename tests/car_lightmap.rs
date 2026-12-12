//! CarLightmap Rust portu ↔ JS referansı (tests/gen_car_lightmap_fixture.mjs).
#[path = "../src/car_lightmap.rs"]
mod car_lightmap;
use car_lightmap::*;
use serde_json::Value;

fn b64(s: &str) -> Vec<u8> {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let (mut out, mut acc, mut bits) = (Vec::new(), 0u32, 0);
    for ch in s.bytes().filter(|c| *c != b'=') {
        acc = (acc << 6) | T.iter().position(|t| *t == ch).unwrap() as u32;
        bits += 6;
        if bits >= 8 { bits -= 8; out.push((acc >> bits) as u8); acc &= (1 << bits) - 1; }
    }
    out
}

#[test]
fn car_lightmap_matches_reference_js() {
    let fx: Value = serde_json::from_str(include_str!("fixtures/car_lightmap.json")).unwrap();
    let f = |v: &Value| v.as_f64().unwrap_or(f64::NAN);
    let a3 = |v: &Value| [f(&v[0]), f(&v[1]), f(&v[2])];
    for s in fx["scenarios"].as_array().unwrap() {
        let name = s["name"].as_str().unwrap();
        let mut lm = CarLightmap::new();
        let mut snaps = s["snaps"].as_array().unwrap().iter();
        for (i, st) in s["steps"].as_array().unwrap().iter().enumerate() {
            let w = &st[1];
            let cw = CarWeather { night: f(&w["night"]), wet: f(&w["wet"]), rain: f(&w["rain"]), sun_direction: a3(&w["sd"]),
                sun_color: a3(&w["sc"]), sun_intensity: f(&w["si"]), ambient_color: a3(&w["ac"]), ambient_intensity: f(&w["ai"]) };
            let baked = lm.update(f(&st[0]), &cw);
            assert_eq!(baked as u64, s["bakes"][i].as_u64().unwrap(), "{name} step {i}: bake");
            assert_eq!(lm.ready() as u64, s["ready"][i].as_u64().unwrap(), "{name} step {i}: ready");
            if baked {
                let sn = snaps.next().unwrap();
                let (mut sum, mut wt) = (0.0f64, 0.0f64);
                for (j, x) in lm.data().iter().enumerate() { sum += *x as f64; wt += *x as f64 * (1 + j % 5) as f64; }
                let near = |a: f64, b: f64| (a - b).abs() <= 1e-6 * b.abs().max(1.0);
                assert!(near(sum, f(&sn["sum"])) && near(wt, f(&sn["weighted"])), "{name} step {i}: {sum} vs {}", sn["sum"]);
                if let Some(d) = sn["data"].as_str() {
                    let bytes = b64(d);
                    for (j, x) in lm.data().iter().enumerate() {
                        let r = f32::from_le_bytes(bytes[j * 4..j * 4 + 4].try_into().unwrap()) as f64;
                        assert!((*x as f64 - r).abs() <= 2e-6 * r.abs().max(1.0), "{name} step {i} texel {j}: {x} vs {r}");
                    }
                }
            }
        }
        assert!(snaps.next().is_none());
    }
}
