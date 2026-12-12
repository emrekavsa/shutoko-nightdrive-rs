//! Rust gamepad izleyicisi ↔ JS GamepadControls (400 rastgele yoklama).
#[path = "../src/gamepad.rs"]
mod gamepad;
use gamepad::*;
use serde_json::Value;

#[test]
fn gamepad_matches_reference_js() {
    let f: Value = serde_json::from_str(include_str!("fixtures/gamepad.json")).unwrap();
    let mut t = Tracker::default();
    for (i, (s, want)) in f["steps"].as_array().unwrap().iter().zip(f["out"].as_array().unwrap()).enumerate() {
        let (enabled, present) = (s["enabled"].as_bool().unwrap(), s["present"].as_bool().unwrap());
        let dz = s["dz"].as_f64().unwrap();
        if !enabled { t.disabled(); assert!(want.is_null(), "#{i}"); continue; }
        if !present { t.missing(); assert!(want.is_null(), "#{i}"); continue; }
        let mask = s["mask"].as_u64().unwrap() as u32;
        let mut pressed = [false; 16];
        for (k, p) in pressed.iter_mut().enumerate() { *p = mask & (1 << k) != 0; }
        let a = s["axes"].as_array().unwrap();
        let snap = PadSnapshot { index: s["index"].as_u64().unwrap() as u32, pressed, axes: [a[0].as_f64().unwrap(), a[1].as_f64().unwrap(), a[2].as_f64().unwrap(), a[3].as_f64().unwrap()],
            trigger_l: s["tl"].as_f64().unwrap(), trigger_r: s["tr"].as_f64().unwrap() };
        let g = t.step(&snap, dz);
        let n = |k: &str| want[k].as_f64().unwrap();
        let b = |k: &str| want[k].as_bool().unwrap();
        assert_eq!((g.confirm, g.back, g.pause, g.lights, g.view, g.tuning, g.reset_tuning, g.handbrake, g.horn),
            (b("confirm"), b("back"), b("pause"), b("lights"), b("view"), b("tuning"), b("resetTuning"), b("handbrake"), b("horn")), "#{i} bools");
        for (k, v) in [("menuX", g.menu_x), ("menuY", g.menu_y), ("shift", g.shift), ("lookX", g.look_x), ("lookY", g.look_y)] { assert!((n(k) - v).abs() < 1e-12, "#{i} {k}"); }
        match (&want["drive"], g.drive) {
            (Value::Null, None) => {}
            (d, Some((s, th, br))) => { assert!((d["steer"].as_f64().unwrap() - s).abs() < 1e-12 && (d["throttle"].as_f64().unwrap() - th).abs() < 1e-12 && (d["brake"].as_f64().unwrap() - br).abs() < 1e-12, "#{i} drive"); }
            _ => panic!("#{i} drive null mismatch"),
        }
    }
}
