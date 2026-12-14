//! Gerçek cam yağmuru tüketici tablosu testleri: `src/glass_consumer.rs`
//! ↔ canlı JS referansı + `src/glass_rain.rs` paritesi.
//!
//! `src/glass_consumer.rs` bilerek bağımsızdır (`lib.rs` değişikliği test
//! için gerekmez); bu test `#[path]` ile içerir. Renderer/pipeline testi
//! değildir: piksel iddiası yok, yalnız atlas sırası, rect değerleri,
//! tablo kurulumu ve uniform düzenleri.

#[path = "../src/glass_consumer.rs"]
mod glass_consumer;

#[path = "../src/glass_rain.rs"]
mod glass_rain_src;

use glass_consumer::*;
use std::mem::size_of;

#[test]
fn pane_order_matches_js_reference() {
    // Kaynak: `src/rain-particles.js` `PANE_NAMES`.
    assert_eq!(
        PANE_NAMES,
        [
            "front",
            "back",
            "driver",
            "passenger",
            "driver-quarter",
            "passenger-quarter"
        ]
    );
    for (i, name) in PANE_NAMES.iter().enumerate() {
        assert_eq!(pane_index_for(name), Some(i));
        assert_eq!(pane_name_for_slot(i), *name);
    }
    assert_eq!(pane_index_for("roof"), None);
    assert_eq!(pane_name_for_slot(6), "");
}

#[test]
fn atlas_rects_match_js_reference() {
    // Kaynak: `src/glass-water-shaders.js` `WATER_RECTS`.
    let expect: [(&str, [f64; 4]); 6] = [
        ("front", [0.0, 0.0, 0.5, 0.5]),
        ("back", [0.0, 0.5, 0.5, 0.5]),
        ("driver", [0.5, 0.0, 0.25, 0.25]),
        ("passenger", [0.75, 0.0, 0.25, 0.25]),
        ("driver-quarter", [0.5, 0.25, 0.25, 0.25]),
        ("passenger-quarter", [0.75, 0.25, 0.25, 0.25]),
    ];
    for (name, rect) in expect {
        assert_eq!(atlas_rect_for(name), Some(rect), "{name}");
    }
    assert_eq!(atlas_rect_for("roof"), None);
}

#[test]
fn atlas_rects_match_glass_rain_module() {
    // `glass_consumer.rs` kopyası `glass_rain.rs` ile birebir kalmalı;
    // biri değişirse bu test özellikle düşer (sessiz sapma yok).
    assert_eq!(glass_rain_src::PANE_NAMES, PANE_NAMES);
    for (name, rect) in glass_rain_src::WATER_RECTS {
        assert_eq!(atlas_rect_for(name), Some(rect), "{name}");
    }
}

#[test]
fn entry_from_frame_uses_real_geometry() {
    // Gerçek R35 ön cam çerçevesi benzeri değerler: rect atlas tablosundan,
    // merkez/normal/eksenler aynen taşınır, uydurma değer üretilmez.
    let e = entry_from_frame(
        0,
        "front",
        None,
        [0.1, 1.2, 2.3],
        [0.0, 0.3, 0.95],
        [1.0, 0.0, 0.0],
        [0.0, 0.9, -0.43],
        [1.4, 0.7],
        [-0.7, -0.35],
    );
    assert!(e.enabled());
    assert_eq!(&e.center[..3], &[0.1f32, 1.2, 2.3]);
    assert_eq!(&e.rect, &[0.0, 0.0, 0.5, 0.5]);
    assert_eq!(&e.geo, &[1.4f32, 0.7, -0.7, -0.35]);
    assert_eq!(e.meta[0], 0.0);
    // Yan pane bayrağı taşınır.
    let s = entry_from_frame(
        2,
        "driver",
        Some("driver"),
        [0.8, 1.1, 0.5],
        [1.0, 0.0, 0.0],
        [0.0, 0.0, -1.0],
        [0.0, 1.0, 0.0],
        [0.9, 0.6],
        [-0.45, -0.3],
    );
    assert!(s.enabled());
    assert_eq!(s.meta[0], 1.0);
    assert_eq!(&s.rect, &[0.5f32, 0.0, 0.25, 0.25]);
}

#[test]
fn unknown_or_degenerate_pane_stays_disabled() {
    // Bilinmeyen ad ya da geçersiz boyut: uydurma rect yok, giriş etkisiz.
    let u = entry_from_frame(
        0,
        "roof",
        None,
        [0.0, 0.0, 0.0],
        [0.0, 0.0, 1.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [1.0, 1.0],
        [0.0, 0.0],
    );
    assert!(!u.enabled());
    let d = entry_from_frame(
        0,
        "front",
        None,
        [0.0, 0.0, 0.0],
        [0.0, 0.0, 1.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0],
        [0.0, 0.0],
    );
    assert!(!d.enabled());
    for (i, e) in default_table().iter().enumerate() {
        assert!(!e.enabled(), "slot {i}");
        assert_eq!(e.meta[1], i as f32);
    }
}

#[test]
fn uniform_layouts_match_wgsl() {
    // Rust tarafı WGSL `GlassTraceUniform` / `GlassFinalUniform` ile aynı
    // düzende olmalı: 8 x f32 başlık + 3 + 3 dilim.
    assert_eq!(size_of::<GlassTraceUniform>(), 8 * 4 + 3 * 16 + 3 * 16);
    assert_eq!(size_of::<GlassFinalUniform>(), 8 * 4 + 3 * 16 + 3 * 16);
    assert_eq!(size_of::<GlassPaneEntry>(), 7 * 16);
    let t = trace_uniform_default();
    assert_eq!(t.header, [0.0, 0.0, 1.0, 0.4, 0.05, 0.02, 0.005, 0.0]);
    assert_eq!(t.blades[0], [-2.0; 4]);
    let f = final_uniform_default();
    assert_eq!(f.header, [0.0, 0.4, 0.02, 0.0, 1.0, 0.0, 0.0, 0.0]);
    // WGSL metin paritesi: bağ sözleşmesi değişirse test düşer.
    let trace = include_str!("../src/shaders/glass_trace.wgsl");
    for needle in [
        "struct GlassTraceUniform",
        "blades: array<vec4<f32>, 3>",
        "old_blades: array<vec4<f32>, 3>",
        "fn step_glass_trace",
    ] {
        assert!(trace.contains(needle), "glass_trace.wgsl parity eksik: {needle}");
    }
    let final_wgsl = include_str!("../src/shaders/glass_trace_final.wgsl");
    for needle in [
        "struct GlassFinalUniform",
        "blades: array<vec4<f32>, 3>",
        "old_blades: array<vec4<f32>, 3>",
        "fn step_glass_trace_final",
        "textureSampleLevel(trace_in, s_lin, v_uv + a * 0.015, 4.5)",
        "0.1875 * taps",
        "fn final_wiper",
    ] {
        assert!(final_wgsl.contains(needle), "glass_trace_final.wgsl parity eksik: {needle}");
    }
    let blur = include_str!("../src/shaders/glass_trace_blur.wgsl");
    assert!(blur.contains("fn step_glass_trace_blur"));
}
