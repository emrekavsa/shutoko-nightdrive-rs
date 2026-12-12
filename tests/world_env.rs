#[path = "../src/rain_puddles.rs"]
mod rain_puddles;
#[path = "../src/rain_splashes.rs"]
mod rain_splashes;
#[path = "../src/weather_particles.rs"]
mod weather_particles;
#[path = "../src/ground_fog.rs"]
mod ground_fog;
#[path = "../src/rest_hold.rs"]
mod rest_hold;
// world_env.rs, wasm'a özgü renderer'dan bağımsız olarak yerel hedefte referans JS çıktısıyla karşılaştırılır.
#[path = "../src/world_env_data.rs"]
mod world_env_data;
#[path = "../src/world_env.rs"]
mod world_env;
#[path = "../src/pure_dynamics.rs"]
mod pure_dynamics;
#[path = "../src/csp_rain.rs"]
mod csp_rain;
#[path = "../src/weather_presets.rs"]
mod weather_presets;
#[path = "../src/world_env_update.rs"]
mod world_env_update;
#[path = "../src/rain_update.rs"]
mod rain_update;

#[path = "../src/cabin_fog.rs"]
mod cabin_fog;

#[test]
fn cabin_fog_matches_reference_js() {
    use cabin_fog::*;
    let fx: serde_json::Value = serde_json::from_str(include_str!("fixtures/cabin_fog.json")).unwrap();
    let near = |a: f64, b: f64, what: &str| assert!((a - b).abs() <= 1e-9 * b.abs().max(1.0), "{what}: {a} vs {b}");
    let f = |v: &serde_json::Value| v.as_f64().unwrap();
    for r in fx["fn"]["svp"].as_array().unwrap() { near(saturation_vapor_pressure(f(&r[0])), f(&r[1]), "svp"); }
    for r in fx["fn"]["hr"].as_array().unwrap() { near(humidity_ratio_from_rh(f(&r[0]), f(&r[1])), f(&r[2]), "hr"); }
    for r in fx["fn"]["rh"].as_array().unwrap() { near(relative_humidity(f(&r[0]), f(&r[1])), f(&r[2]), "rh"); }
    for r in fx["fn"]["dp"].as_array().unwrap() { near(dew_point_from_ratio(f(&r[0]), f(&r[1])), f(&r[2]), "dp"); }
    for r in fx["fn"]["dp2"].as_array().unwrap() { near(dew_point(f(&r[0]), f(&r[1])), f(&r[2]), "dp2"); }
    for r in fx["fn"]["rain"].as_array().unwrap() { near(cabin_rain_from_weather(f(&r[0])), f(&r[1]), "rain"); }
    for s in fx["scen"].as_array().unwrap() {
        let name = s["name"].as_str().unwrap();
        let o = &s["o"];
        let g = |k: &str| o.get(k).and_then(|v| v.as_f64());
        let mut m = CabinFogModel::new();
        let steps = s["steps"].as_u64().unwrap() as usize;
        let snaps = s["snaps"].as_array().unwrap();
        let mut si = 0;
        for i in 0..steps {
            let mut opt = StepOptions {
                open: g("open").unwrap_or(0.0), defrost: g("defrost").unwrap_or(0.0),
                wiper_on: o.get("wiperOn").and_then(|v| v.as_bool()).unwrap_or(false), speed: g("speed").unwrap_or(0.0),
                outside_temp: g("outsideTemp"), outside_rh: g("outsideRH"), glass_temp: g("glassTemp"), cabin_temp: g("cabinTemp"),
            };
            if name == "rain-closed" && i > 450 { opt.defrost = 0.6; opt.open = 0.2; }
            let sn = m.step(f(&s["dt"]), f(&s["rain"]), &opt);
            if si < snaps.len() && snaps[si]["i"].as_u64().unwrap() as usize == i {
                let e = &snaps[si];
                for (k, v) in [("fog", sn.fog), ("humidity", sn.humidity), ("dewPoint", sn.dew_point), ("wetBand", sn.wet_band), ("glassTemp", sn.glass_temp),
                    ("cabinTemp", sn.cabin_temp), ("outsideTemp", sn.outside_temp), ("humidityRatio", sn.humidity_ratio), ("bandFog", sn.band_fog),
                    ("film", sn.film), ("defrostFront", sn.defrost_front), ("open", sn.open), ("defrost", sn.defrost)] {
                    near(v, f(&e[k]), &format!("{name}[{i}].{k}"));
                }
                near(m.wet_load, f(&e["wetLoad"]), "wetLoad");
                near(m.condensation_gps, f(&e["cond"]), "cond");
                assert_eq!(sn.condensing, e["condensing"].as_bool().unwrap());
                si += 1;
            }
        }
        assert_eq!(si, snaps.len(), "{name}");
    }
}

#[path = "../src/cabin_lighting.rs"]
mod cabin_lighting;

#[test]
fn cabin_lighting_matches_reference_js() {
    use cabin_lighting::*;
    let fx: serde_json::Value = serde_json::from_str(include_str!("fixtures/cabin_lighting.json")).unwrap();
    let f = |v: &serde_json::Value| v.as_f64().unwrap();
    let meshes: Vec<(Vec<f64>, Option<Vec<u32>>)> = fx["meshes"].as_array().unwrap().iter().map(|m| {
        (m["pos"].as_array().unwrap().iter().map(f).collect(), Some(m["idx"].as_array().unwrap().iter().map(|i| i.as_u64().unwrap() as u32).collect()))
    }).collect();
    // pencere düzlemleri (bileşen sırası dahil)
    let mut comps = Vec::new();
    for (p, i) in &meshes { comps.extend(connected_windows(p, i.as_deref())); }
    let mut min = [f64::INFINITY; 3]; let mut max = [f64::NEG_INFINITY; 3];
    for p in comps.iter().flatten() { for k in 0..3 { min[k] = min[k].min(p[k]); max[k] = max[k].max(p[k]); } }
    let center = [(min[0] + max[0]) * 0.5, (min[1] + max[1]) * 0.5, (min[2] + max[2]) * 0.5];
    let wins: Vec<Window> = comps.iter().filter_map(|c| window_plane(c, center)).filter(|w| w.area > 0.01).collect();
    let ew = fx["windows"].as_array().unwrap();
    assert_eq!(wins.len(), ew.len());
    let near = |a: f64, b: f64, what: &str| assert!((a - b).abs() <= 1e-9 * b.abs().max(1.0), "{what}: {a} vs {b}");
    for (w, e) in wins.iter().zip(ew) {
        for k in 0..3 {
            near(w.center[k], f(&e["center"][k]), "center");
            near(w.normal[k], f(&e["normal"][k]), "normal");
            near(w.axis[k], f(&e["axis"][k]), "axis");
            near(w.other[k], f(&e["other"][k]), "other");
        }
        near(w.area, f(&e["area"]), "area");
        near(w.u_min, f(&e["uMin"]), "uMin"); near(w.v_min, f(&e["vMin"]), "vMin");
        near(w.width, f(&e["width"]), "width"); near(w.height, f(&e["height"]), "height");
        assert_eq!(w.edges.len(), e["edges"].as_array().unwrap().len());
        for (ed, ee) in w.edges.iter().zip(e["edges"].as_array().unwrap()) { for k in 0..4 { near(ed[k], f(&ee[k]), "edge"); } }
    }
    // maske ve ortam baytları birebir
    let masks = window_masks(&wins);
    let em: Vec<u8> = fx["masks"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as u8).collect();
    assert_eq!(masks, em);
    let built = build(&meshes).expect("6 pencere");
    assert_eq!(built.count, 6);
    let ea: Vec<u8> = fx["ambient"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as u8).collect();
    assert_eq!(built.ambient, ea);
    assert_eq!(built.masks, em);
    for k in 0..3 {
        assert!((built.amb_min[k] as f64 - f(&fx["ambMin"][k])).abs() < 1e-5);
        assert!((built.amb_size[k] as f64 - f(&fx["ambSize"][k])).abs() < 1e-5);
    }
}
