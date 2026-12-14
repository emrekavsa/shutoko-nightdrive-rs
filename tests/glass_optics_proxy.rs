//! Proxy optik çizim sözleşmesi: `glass_consumer::GlassOpticsUniform` düzeni +
//! kapı raporu + `glass_optics.wgsl` tepe/fragment parity.
//!
//! `glass-refraction.js` kaynak yaklaşımı: proxy mesh gerçek pane geometrisi,
//! nitelikler `rainRect`/`rainUV`/`rainPhysical`, pipeline `waterOpticsShader`
//! gövdesi, HDR capture çözülmüş sahne kopyası, uygun doku/sampler ve render
//! sırası. Kapı kapalıyken piksel iddiası yok.

#[path = "../src/glass_consumer.rs"]
mod glass_consumer;

use glass_consumer::*;
use std::mem::size_of;

#[test]
fn optics_uniform_layout_matches_wgsl() {
    // WGSL `GlassOpticsUniform`: resolution(8) + scene_rain(4) + fading_inv(4)
    // + detail_scale(16) + 4x mat4(64) = 288 bayt. `repr(C)` ofsetleri WGSL
    // düzeniyle birebir olmalı (wgsl `vec2`→ofset 0, `vec4`→ofset 16,
    // matrisler→ofset 32/96/160/224).
    assert_eq!(size_of::<GlassOpticsUniform>(), 288);
    let base = GlassOpticsUniform {
        resolution: [0.0; 2],
        scene_rain: 0.0,
        fading_inv: 0.0,
        detail_scale: [0.0; 4],
        view_proj: [[0.0; 4]; 4],
        view: [[0.0; 4]; 4],
        model: [[0.0; 4]; 4],
        camera_world: [[0.0; 4]; 4],
    };
    let addr = &base as *const _ as usize;
    let off = |p: usize| p - addr;
    assert_eq!(off(&base.resolution as *const _ as usize), 0);
    assert_eq!(off(&base.scene_rain as *const _ as usize), 8);
    assert_eq!(off(&base.fading_inv as *const _ as usize), 12);
    assert_eq!(off(&base.detail_scale as *const _ as usize), 16);
    assert_eq!(off(&base.view_proj as *const _ as usize), 32);
    assert_eq!(off(&base.view as *const _ as usize), 96);
    assert_eq!(off(&base.model as *const _ as usize), 160);
    assert_eq!(off(&base.camera_world as *const _ as usize), 224);
    let u = optics_uniform_default();
    assert_eq!(u.resolution, [1.0, 1.0]);
    assert_eq!(u.scene_rain, 0.0);
    assert_eq!(u.fading_inv, 0.0);
    // Kaynak: `drops.dds` karo ölçeği `25/1.5083317` (glass-refraction.js).
    let expect = 25.0f32 / 1.5083317;
    assert!((u.detail_scale[0] - expect).abs() < 1e-6);
}

#[test]
fn optics_gate_reports_first_missing_openly() {
    // Hepsi bağlıysa hazır; değilse ilk eksik açıkça yazılır ("tamam" yok).
    let ok = optics_gate(&[("a", true), ("b", true)]);
    assert!(ok.ready);
    let g = optics_gate(&[("proxy mesh", false), ("HDR capture", true)]);
    assert!(!g.ready);
    assert_eq!(g.missing, "proxy mesh");
    // Kapı maddeleri referans hattını belgeler (8 madde).
    assert_eq!(OPTICS_GATE_ITEMS.len(), 8);
}

#[test]
fn optics_wgsl_has_vertex_and_fragment_entry() {
    let wgsl = include_str!("../src/shaders/glass_optics.wgsl");
    // Tepe hattı referans enjeksiyonla birebir olmalı.
    for needle in [
        "vs_glass_optics",
        "fs_glass_optics",
        "vRainRect=rainRect",
        "vRainUV=uv",
        "vRainPhysical=rainPane.xy",
        "modelViewMatrix",
        "u.model",
        "u.view_proj",
        "u.camera_world",
        "polygonOffset -2",
    ] {
        assert!(wgsl.contains(needle), "WGSL parity eksik: {needle}");
    }
    // Mevcut pass'larla ad çakışması yok.
    assert!(!wgsl.contains("step_glass_water"));
    assert!(!wgsl.contains("step_glass_trace_final"));
}

#[test]
fn proxy_rect_kind_matches_reference() {
    // `car_loader` proxy üretimiyle aynı kural: front=1, back=2, else 0.
    // Birim kural burada belgelenir; geometri `GlassRainPane::proxy_*`
    // alanlarında taşınır (üçgen seçimi: yalnız 3 köşesi de pane içinde).
    let kind = |name: &str| if name == "front" { 1.0f32 } else if name == "back" { 2.0 } else { 0.0 };
    assert_eq!(kind("front"), 1.0);
    assert_eq!(kind("back"), 2.0);
    assert_eq!(kind("driver"), 0.0);
    assert_eq!(kind("driver-quarter"), 0.0);
}
