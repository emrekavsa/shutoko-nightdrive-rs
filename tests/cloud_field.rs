//! PureCloudField Rust portu ↔ JS referansı (tests/gen_cloud_field_fixture.mjs ile üretilen fixture).
#[path = "../src/cloud_field.rs"]
mod cloud_field;

use cloud_field::*;
use serde_json::Value;

fn b64(s: &str) -> Vec<u8> {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::new();
    let (mut acc, mut bits) = (0u32, 0);
    for ch in s.bytes().filter(|c| *c != b'=') {
        acc = (acc << 6) | T.iter().position(|t| *t == ch).unwrap() as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    out
}

#[test]
fn constants_match_reference() {
    assert_eq!(DEFAULT_SEED, 20261202);
    assert_eq!(CLOUD_SPAWN_SCALE, 0.5);
    assert_eq!(CLOUD_CELL_SIZE, 2000.0);
    assert_eq!(CLOUD_CELL_DISTANCE, 6);
    assert_eq!(MAX_RENDERED_CLOUDS, 768);
    assert_eq!(FLOATS_PER_CLOUD, 32);
}

#[test]
fn cloud_field_matches_reference_js() {
    let fx: Value = serde_json::from_str(include_str!("fixtures/cloud_field.json")).unwrap();
    assert_eq!(fx["floatsPerCloud"].as_u64().unwrap() as usize, FLOATS_PER_CLOUD);
    let rel = |a: f64, b: f64| (a - b).abs() <= 1e-6 * b.abs().max(1.0);
    let mut total_steps = 0;
    for s in fx["scenarios"].as_array().unwrap() {
        let name = s["name"].as_str().unwrap();
        let mut field = CloudField::new(s["seed"].as_u64().unwrap() as u32);
        assert_eq!(field.static_cloud_count() as u64, s["statics"].as_u64().unwrap(), "{name}: static count");
        let counts = s["counts"].as_array().unwrap();
        let sums = s["sums"].as_array().unwrap();
        let weighted = s["weighted"].as_array().unwrap();
        let mut snaps = s["snaps"].as_array().unwrap().iter().peekable();
        for (i, st) in s["steps"].as_array().unwrap().iter().enumerate() {
            let v: Vec<f64> = st.as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
            // keys: clouds, cloudsDensity, humidity, clear, overcast, fog, sunDirY, windKph, windDirection, cameraX/Y/Z, cloudsMult
            let p = CloudParams {
                clouds: v[1], clouds_density: v[2], humidity: v[3], clear: v[4], overcast: v[5], fog: v[6], sun_dir_y: v[7],
                wind_kph: v[8], wind_direction: v[9], camera_x: v[10], camera_y: v[11], camera_z: v[12], clouds_mult: v[13],
            };
            let n = field.update(v[0], &p);
            assert_eq!(n as u64, counts[i].as_u64().unwrap(), "{name} step {i}: count");
            let d = field.instance_data();
            let (mut sum, mut w) = (0.0f64, 0.0f64);
            for (j, x) in d.iter().enumerate() {
                sum += *x as f64;
                w += *x as f64 * (1 + j % 7) as f64;
            }
            assert!(rel(sum, sums[i].as_f64().unwrap()), "{name} step {i}: sum {sum} vs {}", sums[i]);
            assert!(rel(w, weighted[i].as_f64().unwrap()), "{name} step {i}: weighted {w} vs {}", weighted[i]);
            if snaps.peek().map(|sn| sn["step"].as_u64().unwrap() as usize == i).unwrap_or(false) {
                let sn = snaps.next().unwrap();
                let bytes = b64(sn["data"].as_str().unwrap());
                assert_eq!(bytes.len(), d.len() * 4, "{name} step {i}: snapshot length");
                for (j, x) in d.iter().enumerate() {
                    let r = f32::from_le_bytes(bytes[j * 4..j * 4 + 4].try_into().unwrap()) as f64;
                    let x = *x as f64;
                    assert!((x - r).abs() <= 2e-5 * r.abs().max(1.0),
                        "{name} step {i}: cloud {} float {} rust {x} js {r}", j / 32, j % 32);
                }
            }
            total_steps += 1;
        }
        assert!(snaps.next().is_none(), "{name}: unused snapshots");
        assert_eq!(field.cell_count() as u64, s["cells"].as_u64().unwrap(), "{name}: final cell count");
    }
    assert!(total_steps > 7000);
}
