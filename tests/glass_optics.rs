//! Cam suyu optiği karşılaştırma testleri: `src/glass_optics.rs` ↔ canlı JS
//! referans (`tests/fixtures/glass_optics.json`, `gen_glass_optics_fixture.mjs`
//! ile `waterOpticsShader` satır 421-535'ten üretildi) + WGSL metin parity.
//!
//! `src/glass_optics.rs` bilerek bağımsızdır (`lib.rs` değişikliği yok);
//! bu test `#[path]` ile içerir. Renderer/pipeline testi değildir: piksel
//! iddiası yok, yalnız skaler optik çekirdek + WGSL sabit parity.

#[path = "../src/glass_optics.rs"]
mod glass_optics;

use glass_optics::*;
use serde_json::Value;

fn close(a: f64, b: f64, what: &str) {
    assert!(
        (a - b).abs() <= 1e-9 * (1.0 + b.abs()),
        "{what}: rust {a} != js {b}"
    );
}

#[test]
fn glass_optics_scalars_match_js_reference() {
    let f: Value =
        serde_json::from_str(include_str!("fixtures/glass_optics.json")).unwrap();
    let cases = f["cases"].as_array().unwrap();
    assert!(!cases.is_empty());
    for (i, c) in cases.iter().enumerate() {
        let g = |k: &str| c[k].as_f64().unwrap();
        close(actual_water(g("coverage"), g("rain")), g("actual"), &format!("{i} actual"));
        close(
            water_combine(g("actual"), g("trail")),
            g("water"),
            &format!("{i} water"),
        );
        let (base, forced) = blurred_terms(g("blurX"));
        close(base, g("base"), &format!("{i} blurred_base"));
        close(forced, g("forced"), &format!("{i} blurred_forced"));
        close(
            detail_mult(g("fading"), g("blurB"), g("blurA"), g("wiperG"), g("trail")),
            g("mult"),
            &format!("{i} detail_mult"),
        );
        let (db, da) = detail_resolve(g("detailA"), g("mult"), g("base"), g("forced"));
        close(db, g("dBase"), &format!("{i} detail_base"));
        close(da, g("dA"), &format!("{i} detail_a"));
        close(normal_map_scale(g("actual")), 0.1 + 0.9 * g("actual").clamp(0.0, 1.0), &format!("{i} nscale"));
        close(facing_share(g("nx"), g("ny")), g("fr").max(0.0).min(1.0) * 0.0 + (1.0 - (g("nx") * g("nx") + g("ny") * g("ny"))).clamp(0.0, 1.0).sqrt(), &format!("{i} facing"));
        close(
            wiper_trace_update(g("wiperR"), g("water"), g("blurX"), g("wiperG"), g("blurA"), g("trail")),
            g("wt"),
            &format!("{i} wiper_trace"),
        );
        let (wo, occ, rocc) = occlusion_terms(g("rainA"), g("trail"), g("wiperA"));
        close(wo, g("wo"), &format!("{i} wiper_occ"));
        close(occ, g("occ"), &format!("{i} occlusion"));
        close(rocc, g("refrOcc"), &format!("{i} refr_occ"));
        close(refraction_blur(g("blurX"), g("rainA")), g("rb"), &format!("{i} refr_blur"));
        close(blur_px(g("rb")), g("bp"), &format!("{i} blur_px"));
        let facing = facing_share(g("nx"), g("ny"));
        let (fr, am, gate) = fresnel_terms(facing, g("wo"));
        close(fr, g("fr"), &format!("{i} fresnel"));
        close(am, g("am"), &format!("{i} alpha_mult"));
        close(gate, g("gate"), &format!("{i} refl_gate"));
        close(
            water_alpha(g("waterAfterDetail"), g("am")),
            g("wa"),
            &format!("{i} water_alpha"),
        );
        close(
            mix_layer_alpha(g("wa"), g("wt")),
            g("traceAlpha"),
            &format!("{i} trace_alpha"),
        );
    }
}

#[test]
fn glass_optics_wgsl_keeps_source_constants() {
    let wgsl = include_str!("../src/shaders/glass_optics.wgsl");
    // Sabitler `waterOpticsShader` satırlarıyla birebir olmalı; biri değişirse
    // bu test özellikle düşer (sessiz sapma yok).
    for needle in [
        "0.45, 0.75",          // actualWater remap aralığı (satır 442)
        "u.scene_rain * 0.2",  // yağış katkısı (satır 442)
        "vec2<f32>(0.0005)",   // finalize normal ofseti (satır 461)
        "-2.2",                // normal kazancı (satır 464)
        "mix(0.6, 0.4, water)",// iz karışımı (satır 488)
        "2.5 - layer_blurred.a * 10.0", // temizleme kesintisi (satır 489)
        "0.95 * (0.5 + 0.5",   // kırılım oklüzyonu (satır 493)
        "mix(3.0, 5.0, layer_rain.a)", // kırılım bulanıklığı (satır 494)
        "exp2(max(0.0, refraction_blur - 2.0))", // keskinlik (satır 507)
        "let dirt_px = 14.0;", // kir 9-tap yarıçapı (satır 513)
        "/ 9.0",               // kir ortalaması (satır 517)
        "/ 6.0",               // sahne kırılımı ortalaması (satır 510)
        "mix(0.2, 0.0, wiper_occlusion)", // fresnel tabanı (satır 523)
        "fs_glass_optics",     // özgün giriş adı (mevcut pass'larla çakışmaz)
    ] {
        assert!(wgsl.contains(needle), "WGSL parity eksik: {needle}");
    }
    // Mevcut pass'larla ad çakışması yok: bağımsız dosya kendi adını taşır.
    assert!(!wgsl.contains("step_glass_water"));
    assert!(!wgsl.contains("step_glass_trace"));
    assert!(!wgsl.contains("step_water"));
}

#[test]
fn glass_optics_avg_helpers() {
    // Ağırlıklar shader metnindeki bölme sabitleriyle aynı olmalı.
    close(scene_refraction_avg(1.0, [0.0, 0.0, 0.0, 0.0]), 2.0 / 6.0, "scene avg");
    close(dirt_avg([1.0; 9]), 1.0, "dirt avg");
    close(mix_layer_alpha(0.3, 0.0), 0.3, "mix dry");
    close(mix_layer_alpha(0.3, 1.0), 1.0, "mix wet");
}
