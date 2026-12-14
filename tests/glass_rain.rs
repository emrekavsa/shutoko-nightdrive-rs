//! Side/rear glass rain math ↔ live JS reference.
//! Tests `src/glass_rain.rs` via path include so the module stays unwired
//! (no `lib.rs` change) until the input/WASM worker integrates it.
//! Fixture values were generated from the real JS functions:
//! `src/glass-pane-mask.js` rasterPaneMask/sample, `src/glass-water-shaders.js`
//! WATER_RECTS, `src/rain-particles.js` PANE_NAMES, and the verbatim scalar
//! expressions from `src/glass-rain.js` update + `src/glass-water.js`
//! _paneAspect/_paneGScale.

#[path = "../src/glass_rain.rs"]
mod glass_rain;

use glass_rain::*;
use serde_json::Value;
use std::collections::HashSet;

fn close(a: f64, b: f64, what: &str) {
    assert!(
        (a - b).abs() <= 1e-9 * (1.0 + b.abs()),
        "{what}: rust {a} != js {b}"
    );
}

fn quad_inputs() -> (Vec<u32>, Vec<f32>) {
    (
        vec![0, 1, 2, 0, 2, 3],
        vec![0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0],
    )
}

#[test]
fn glass_rain_matches_reference() {
    let f: Value =
        serde_json::from_str(include_str!("fixtures/glass_rain.json")).unwrap();

    // Pane order + atlas layout are the shared contract with the water target.
    let names: Vec<&str> = f["pane_names"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
    assert_eq!(names, PANE_NAMES);
    for (name, rect) in WATER_RECTS {
        let e = &f["water_rects"][name];
        for (k, got) in rect.iter().enumerate() {
            close(*got, e[k].as_f64().unwrap(), &format!("rect {name}[{k}]"));
        }
    }

    // Full-quad masks at both resolutions.
    let (index, uv) = quad_inputs();
    // Default mask size matches the JS source resolution.
    assert_eq!(PANE_MASK_SIZE, 128);
    let full = raster_pane_mask(Some(&index), &uv, 4, None, PANE_MASK_SIZE);
    close(full.sample(0.5, 0.5, 0.0), 1.0, "mask default-size center");
    for c in f["masks"].as_array().unwrap() {
        let size = c["size"].as_u64().unwrap() as usize;
        let m = raster_pane_mask(Some(&index), &uv, 4, None, size);
        assert_eq!(m.size, size);
        close(
            m.sample(c["x"].as_f64().unwrap(), c["y"].as_f64().unwrap(), c["lod"].as_f64().unwrap()),
            c["v"].as_f64().unwrap(),
            &format!("mask size={size} x={} y={} lod={}", c["x"], c["y"], c["lod"]),
        );
    }

    // Triangle subset: only verts {0,1,2} keep their triangle.
    for c in f["subset_masks"].as_array().unwrap() {
        let ids: HashSet<usize> = c["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as usize).collect();
        let m = raster_pane_mask(Some(&index), &uv, 4, Some(&ids), c["size"].as_u64().unwrap() as usize);
        close(
            m.sample(c["x"].as_f64().unwrap(), c["y"].as_f64().unwrap(), 0.0),
            c["v"].as_f64().unwrap(),
            &format!("subset x={} y={}", c["x"], c["y"]),
        );
    }

    // Sequential (null index) path matches indexed path on the same quad.
    let seq = raster_pane_mask(None, &uv, 4, None, 8);
    close(seq.sample(0.5, 0.5, 0.0), 1.0, "sequential center");

    // Scalar update math, verbatim from glass-rain.js.
    for c in f["scalars"].as_array().unwrap() {
        let a: Vec<f64> = c["args"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap_or(1.0)).collect();
        let got = match c["f"].as_str().unwrap() {
            "paneRain" => pane_rain(a[0], a[1], a[2], a[3]),
            "cover" => smooth_cover_exposure(a[0], a[1], a[2]),
            "wet" | "wetDry" => wetness_step(a[0], a[1], a[2], a[3]),
            "rainState" => rain_state_step(a[0], a[1], a[2]),
            "wiperAngle" => wiper_angle(a[0]),
            other => panic!("unknown scalar {other}"),
        };
        close(got, c["v"].as_f64().unwrap(), c["f"].as_str().unwrap());
    }

    // Aspect + gscale helpers from glass-water.js.
    let fa = &f["aspect"];
    let front = [fa["front"][0].as_f64().unwrap(), fa["front"][1].as_f64().unwrap()];
    let side = [fa["side"][0].as_f64().unwrap(), fa["side"][1].as_f64().unwrap()];
    for (k, got) in pane_aspect([1.4, 0.7]).iter().enumerate() {
        close(*got, front[k], &format!("aspect front[{k}]"));
    }
    for (k, got) in pane_aspect([0.9, 0.5]).iter().enumerate() {
        close(*got, side[k], &format!("aspect side[{k}]"));
    }
    assert_eq!(pane_aspect([0.0, 0.0]), [1.0, 1.0]);
    let g = &f["gscale"];
    close(
        pane_gscale(g["base"].as_f64().unwrap(), Some([1.4, 0.7]), Some([0.9, 0.5]), None),
        g["v"].as_f64().unwrap(),
        "gscale",
    );
    // Override + degenerate inputs keep the car-wide base value.
    assert_eq!(pane_gscale(1.2, Some([1.4, 0.7]), Some([0.9, 0.5]), Some(0.7)), 0.7);
    assert_eq!(pane_gscale(1.2, None, Some([0.9, 0.5]), None), 1.2);

    // Inertial projection: lateral 3 m/s² on car +x, longitudinal -2 m/s² on +z,
    // side pane (h=[0,0,1], v=[0,1,0]) resolves to [-2, 0].
    let p = &f["project_accel"];
    let world = [p["world"][0].as_f64().unwrap(), p["world"][1].as_f64().unwrap(), p["world"][2].as_f64().unwrap()];
    let got = pane_accel_project(
        world,
        [p["horizontal"][0].as_f64().unwrap(), p["horizontal"][1].as_f64().unwrap(), p["horizontal"][2].as_f64().unwrap()],
        [p["vertical"][0].as_f64().unwrap(), p["vertical"][1].as_f64().unwrap(), p["vertical"][2].as_f64().unwrap()],
    );
    close(got[0], p["wuv"][0].as_f64().unwrap(), "accel u");
    close(got[1], p["wuv"][1].as_f64().unwrap(), "accel v");
    assert_eq!(clamp_accel(40.0), 25.0);
    assert_eq!(clamp_accel(-40.0), -25.0);

    // Overlay visibility: side panes hide when their window is fully open.
    assert!(pane_overlay_visible(true, None, 0.0));
    assert!(pane_overlay_visible(true, Some("driver"), 0.0));
    assert!(!pane_overlay_visible(true, Some("driver"), 1.0));
    assert!(!pane_overlay_visible(false, None, 0.0));

    // Wet latch: rain fading out keeps the overlay alive via wetness/dry timer.
    let mut wetness = 0.0f64;
    for _ in 0..600 {
        wetness = wetness_step(wetness, 0.5, 20.0, 0.016);
    }
    assert!(wetness > 0.01, "glass should have wetted after 10 s of rain");
    let mut dry = 12.0f64;
    for _ in 0..60 {
        dry = dry_remaining_step(dry, 0.0, 0.016);
    }
    assert!(dry > 0.0, "dry timer should still arm the screen layer");
}

/// Real droplet input math <-> `src/glass-water.js`.
///
/// Source lines: `_collectRainImpacts` `stampCrossing` (plane test + UV +
/// `radius*1000` clamped `.4..1.6`), `_stepWindscreenDrops` host airflow vector
/// (`down*.72*texel - forward*speed²*.0005*texel`, `|speed| <= 70`) and
/// `_sourceGScale` (`1.5083317*sqrt(U/W)`). The `WindscreenParticles` sim and
/// atlas draw passes are NOT ported (no fabricated emission), so this tests
/// only the wired-ready input math; `GLASS_WATER_LIVE` stays off.
#[test]
fn glass_rain_real_drop_inputs() {
    // Pane frame: unit normal +z, 2x2 m pane centred on the origin.
    let center = [0.0, 0.0, 0.0];
    let normal = [0.0, 0.0, 1.0];
    let h = [1.0, 0.0, 0.0];
    let v = [0.0, 1.0, 0.0];
    let min = [-1.0, -1.0];
    let size = [2.0, 2.0];

    // Head-on crossing through the centre: t = 1/2, uv = (0.5, 0.5), r = 1 mm.
    let hit = impact_crossing(center, normal, h, v, min, size, [0.0, 0.0, 1.0], [0.0, 0.0, -1.0], 0.001)
        .expect("head-on streak should cross");
    close(hit[0], 0.5, "impact x");
    close(hit[1], 0.5, "impact y");
    close(hit[2], 1.0, "impact r");

    // Outside-to-inside only: starting behind or ending in front is no bead.
    assert!(impact_crossing(center, normal, h, v, min, size, [0.0, 0.0, -1.0], [0.0, 0.0, -2.0], 0.001).is_none());
    assert!(impact_crossing(center, normal, h, v, min, size, [0.0, 0.0, 1.0], [0.0, 0.0, 2.0], 0.001).is_none());
    // Off-pane crossing is skipped (no neighbour-pane bleed).
    assert!(impact_crossing(center, normal, h, v, min, size, [5.0, 0.0, 1.0], [5.0, 0.0, -1.0], 0.001).is_none());

    // Radius band: 0.1 mm clamps up, 5 mm clamps down (JS `.4..1.6`).
    close(impact_radius_mm(0.0001), 0.4, "radius min");
    close(impact_radius_mm(0.005), 1.6, "radius max");

    // Host airflow vector: parked car hangs beads straight down the glass.
    let k = 1.5083317 / 512.0;
    let parked = drop_env_velocity([0.0, 1.0, 0.0], [0.0, 0.0, 1.0], 0.0);
    close(parked[0], 0.0, "env parked x");
    close(parked[1], -0.72 * k, "env parked y");
    close(parked[2], 0.0, "env parked z");
    // 30 m/s headwind pushes along -forward; 70 m/s clamp holds above it.
    let fast = drop_env_velocity([0.0, 1.0, 0.0], [0.0, 0.0, 1.0], 30.0);
    close(fast[2], -900.0 * 0.0005 * k, "env wind z");
    let capped = drop_env_velocity([0.0, 1.0, 0.0], [0.0, 0.0, 1.0], 100.0);
    let at_cap = drop_env_velocity([0.0, 1.0, 0.0], [0.0, 0.0, 1.0], 70.0);
    close(capped[2], at_cap[2], "env speed clamp");

    // Car-wide RainFX scale: 1.5083317*sqrt(U/W); degenerate areas stay 1.
    close(source_gscale(2.0, 1.0), 1.5083317 * (0.5f64).sqrt(), "gscale");
    assert_eq!(source_gscale(0.0, 1.0), 1.0);
    assert_eq!(source_gscale(2.0, 0.0), 1.0);
}
