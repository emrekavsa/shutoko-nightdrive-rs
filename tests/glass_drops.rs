//! pfxWindscreen damga hatti paritesi: `glass_drops.wgsl` <- `windscreen-drops.js`.
//!
//! Kapsam: WGSL metin paritesi (vertex/fragment duzen, blend, atlas sematigi)
//! + `pack()` -> `upload_glass_drops()` sozlesmesi (sirali tamponlar, 1.5
//! hiz olcegi, WATER_RECTS slot sirasi). GPU dispatch/render yok
//! (`GLASS_WATER_LIVE = false`); canli kapi kapali tutulur.

#[path = "../src/windscreen_particles.rs"]
mod windscreen_particles;

use windscreen_particles::WindscreenParticles;

#[test]
fn drops_wgsl_matches_windscreen_drops_source() {
    let wgsl = include_str!("../src/shaders/glass_drops.wgsl");
    // Vertex: axis/up eksenleri, aspect, atlas rect, Y cevirme.
    for needle in [
        "fn vs_main",
        "let up = vec2<f32>(axis.y, -axis.x)",
        "let pane_uv = center + (axis * (corner.x * radius.x) + up * (corner.y * radius.y)) * aspect",
        "rect.xy + pane_uv * rect.zw",
        "1.0 - atlas_uv.y * 2.0",
        "fn fs_main",
        // Fragment: JS noise/disk/rim/halo/inner/fade zinciri.
        "drops_hash",
        "drops_noise",
        "mix(0.1, 0.5, splash)",
        "mix(0.8, 1.4 + splash, n)",
        "mix(0.5, 0.2, splash)",
        "max(rim, halo)",
        "vec4<f32>(in.data.y, in.data.z, in.data.x, 1.0) * fade",
        // Instance tampon sirasi: rect/center/axis/radius/data/misc.
        "@location(0) rect",
        "@location(1) center",
        "@location(2) axis",
        "@location(3) radius",
        "@location(4) data",
        "@location(5) misc",
    ] {
        assert!(wgsl.contains(needle), "glass_drops.wgsl parity eksik: {needle}");
    }
    // particle-stamp yedek yolu bu hatta bagli degil: cap/cover sentetik
    // sozlugu burada olmamali.
    for banned in ["coverage", "STM_MIN_RADIUS", "STAMP_RADIUS_MM"] {
        assert!(!wgsl.contains(banned), "glass_drops.wgsl stamp yedegi karismis: {banned}");
    }
}

#[test]
fn pack_feeds_drops_buffers_in_order() {
    // Tek canli boncuk: pack ciktisi upload sirasiyla birebir ortusmali
    // (rect/center/axis/radius/data/misc).
    let mut sim = WindscreenParticles::new(6, 8, 7);
    {
        let pane = &mut sim.panes[0];
        pane.px[0] = 0.3;
        pane.py[0] = 0.7;
        pane.vx[0] = 0.0;
        pane.vy[0] = -0.1;
        pane.life[0] = 0.6;
        pane.size[0] = 0.5;
        pane.rand[0] = 0.25;
        pane.squished[0] = 0.0;
        pane.size_mult[0] = 0.75;
        pane.sticky[0] = 0.0;
        pane.moved[0] = 0.0;
        pane.splash_mult[0] = 0.0;
        pane.wiper_lag[0] = 0.0;
        pane.alive = 1;
    }
    sim.pane_scale[0] = 1.0;
    sim.pane_aspect[0] = [1.0, 1.0];
    let cap = 4usize;
    let mut center = vec![0.0f32; cap * 2];
    let mut axis = vec![0.0f32; cap * 2];
    let mut radius = vec![0.0f32; cap * 2];
    let mut data = vec![0.0f32; cap * 4];
    let mut rect = vec![0.0f32; cap * 4];
    let mut misc = vec![0.0f32; cap * 4];
    let pane_rects = [
        [0.0, 0.0, 0.5, 0.5],
        [0.0, 0.5, 0.5, 0.5],
        [0.5, 0.0, 0.25, 0.25],
        [0.75, 0.0, 0.25, 0.25],
        [0.5, 0.25, 0.25, 0.25],
        [0.75, 0.25, 0.25, 0.25],
    ];
    let n = sim.pack(
        &mut center,
        &mut axis,
        &mut radius,
        &mut data,
        None,
        &mut rect,
        None,
        None,
        Some(&mut misc),
        Some(&pane_rects),
        1.5,
        None,
    );
    assert_eq!(n, 1);
    assert!((center[0] - 0.3).abs() < 1e-6);
    assert!((center[1] - 0.7).abs() < 1e-6);
    // JS: data = [intensity, -vx*1.5, -vy*1.5, splashK].
    assert!((data[1] - 0.0).abs() < 1e-6);
    assert!((data[2] - 0.15).abs() < 1e-6);
    // rect slot sirasi: on pane WATER_RECTS[0].
    assert_eq!(&rect[0..4], &[0.0, 0.0, 0.5, 0.5]);
    // misc: [rand, sizeMult2, aspectX, aspectY].
    assert!((misc[0] - 0.25).abs() < 1e-6);
    assert!((misc[2] - 1.0).abs() < 1e-6);
    assert!((misc[3] - 1.0).abs() < 1e-6);
}

#[test]
fn drops_gate_stays_closed_without_optical_chain() {
    // Canli kapi gerekcesi: iz/final/optik + mip + drops.dds + ortam kubu
    // bagli degil. Optik shader bagimsiz dosya olarak durur, renderer'da
    // tuketici hattina baglanmaz; damga hatti tek basina kapiyi acmaz.
    let optics = include_str!("../src/shaders/glass_optics.wgsl");
    assert!(optics.contains("drop_detail"), "optik girdi sozlesmesi kaybolmus");
    let renderer = include_str!("../src/renderer.rs");
    assert!(
        renderer.contains("const GLASS_WATER_LIVE: bool = false"),
        "canli kapi acik kalmis"
    );
    assert!(
        renderer.contains("glass_drops_pipeline"),
        "damga hatti renderer'da yok"
    );
    assert!(
        renderer.contains("upload_glass_drops"),
        "pack yukleme kancasi yok"
    );
}
