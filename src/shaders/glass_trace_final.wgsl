// CSP finalizeBlurred portu: `waterTraceFinalShader` (LOD 4.5'li 16-tap final).
//
// Kaynak (JS referans, degistirme):
//   `src/glass-water-shaders.js` `waterTraceFinalShader` (satir 340-389) +
//   `src/glass-water.js` GlassWater final hatti (satir 99-110, 239-248):
//   girisler = traceRead (1024x1024, mip zincirli; 16 tap LOD 4.5),
//   previousBlurred = finalRead (2048x2048, history),
//   silecek dilimleri blade0..2 / oldBlade0..2 (pane UV, baslangic -2).
//   Cikis = finalWrite (2048x2048, tek kanal gecerli: x bulanik iz,
//   yzw sabit 0,0,1), optik `blurredTraceMap` buradan okur.
//
// Kapsam disi (bilerek yok): `waterStateShader` (glass_water.wgsl'de),
// `waterTraceShader` (glass_trace.wgsl'de), `waterTraceBlurShader`
// (glass_trace_blur.wgsl'de), `waterOpticsShader` (glass_optics.wgsl'de,
// proxy cizimi ayri pakette). Bu dosya renderer'a baglidir
// (`step_glass_trace_final` girisi); canli kapi kapalidir
// (`GLASS_WATER_LIVE = false`).
//
// Giris / binding sozlesmesi (host tarafi kurarken):
//   @binding(0) trace_in  : texture_2d<f32>      // traceRead, 1024x1024, tam mip
//                                                   // zinciri (11 seviye;
//                                                   // blur sonrasi `glass_mip.wgsl`
//                                                   // blit, 16 tap LOD 4.5 okur)
//   @binding(1) prev_blur : texture_2d<f32>      // finalRead (history, .r)
//   @binding(2) t_next    : texture_storage_2d<rgba8unorm, write> // finalWrite
//   @binding(3) s_lin     : sampler              // LinearFilter + ClampToEdge
//   @binding(4) u         : GlassFinalUniform    // (asagi bak)
// JS uniform eslemesi (`glass-water.js` satir 99-104):
//   traceDt, traceFadeFast (.4), traceFadeSlow (.02),
//   traceFading (= 1 - min(1, max(0, 100*wetness))), traceReset (1 = sifirla).
//
// Sayisal sadakat: 16 tap x 0.1875 (= 3/16 agirlik, kaynak sabiti),
// ofsetler kaynak sabitleriyle birebir, olcek 0.015. Bilerek korunan kaynak
// davranisi: yalniz on (id 0) + arka (id 1) pano aktif, yan panolar ve
// sag-ust ceyrek 0 yazar; cikti `vec4(out, 0, 0, 1)` (y/z kanallari
// kullanilmaz, optik yalniz .r okur).

struct GlassFinalUniform {
    dt: f32,          // JS: traceDt
    fade_fast: f32,   // JS: traceFadeFast (.4)
    fade_slow: f32,   // JS: traceFadeSlow (.02)
    fading: f32,      // JS: traceFading = 1 - min(1, max(0, 100*wetness))
    reset: f32,       // JS: traceReset (1 = sifirla)
    _pad0: f32,
    _pad1: f32,
    _pad2: f32,
    blades: array<vec4<f32>, 3>,      // JS: blade0..2 (pane UV)
    old_blades: array<vec4<f32>, 3>,  // JS: oldBlade0..2 (30 Hz anlik goruntu)
};

@group(0) @binding(0) var trace_in: texture_2d<f32>;
@group(0) @binding(1) var prev_blur: texture_2d<f32>;
@group(0) @binding(2) var t_next: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(3) var s_lin: sampler;
@group(0) @binding(4) var<uniform> u: GlassFinalUniform;

fn water_blade_t(p: vec2<f32>, blade: vec4<f32>) -> f32 {
    let ab = blade.zw - blade.xy;
    return clamp(dot(p - blade.xy, ab) / max(dot(ab, ab), 0.000001), 0.0, 1.0);
}

fn water_rubber(p: vec2<f32>, blade: vec4<f32>) -> f32 {
    let d = length(p - mix(blade.xy, blade.zw, water_blade_t(p, blade)));
    // Kaynak: cekirdek .004, sacak .012 ve 1/3 kapsama.
    let core = 1.0 - step(0.004, d);
    let fringe = (1.0 - step(0.012, d)) * (1.0 - core);
    return max(core, fringe * 0.33);
}

fn water_cross(a: vec2<f32>, b: vec2<f32>) -> f32 {
    return a.x * b.y - a.y * b.x;
}

fn water_triangle(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>, c: vec2<f32>) -> f32 {
    let x = water_cross(b - a, p - a);
    let y = water_cross(c - b, p - b);
    let z = water_cross(a - c, p - c);
    let has_area = step(0.000001, abs(water_cross(b - a, c - a)));
    return has_area * max(step(0.0, min(x, min(y, z))), step(max(x, max(y, z)), 0.0));
}

fn water_sweep(p: vec2<f32>, old_blade: vec4<f32>, blade: vec4<f32>) -> f32 {
    let area = water_triangle(p, old_blade.xy, old_blade.zw, blade.zw)
        + water_triangle(p, old_blade.xy, blade.zw, blade.xy);
    let swept = step(0.5, area);
    return max(swept, water_rubber(p, blade));
}

fn final_rect(uv: vec2<f32>) -> vec4<f32> {
    var rect = vec4<f32>(0.0, 0.0, 0.5, 0.5);
    if (uv.x < 0.5 && uv.y >= 0.5) {
        rect.y = 0.5;
    }
    if (uv.x >= 0.5) {
        rect = vec4<f32>(0.5, 0.0, 0.25, 0.25);
        if (uv.x >= 0.75) {
            rect.x = 0.75;
        }
        if (uv.y >= 0.25) {
            rect.y = 0.25;
        }
    }
    return rect;
}

fn final_id(uv: vec2<f32>) -> f32 {
    var id = 0.0;
    if (uv.x < 0.5 && uv.y >= 0.5) {
        id = 1.0;
    }
    if (uv.x >= 0.5) {
        id = 2.0;
        if (uv.x >= 0.75) {
            id = 3.0;
        }
        if (uv.y >= 0.25) {
            id = 4.0;
        }
        if (uv.y >= 0.25 && uv.x >= 0.75) {
            id = 5.0;
        }
    }
    return id;
}

// Kaynak: on cam iki bacagin max'i, arka cam tek bacak, yan panolarda 0.
fn final_wiper(p: vec2<f32>, id: f32) -> f32 {
    if (id < 0.5) {
        return max(
            water_sweep(p, u.old_blades[0], u.blades[0]),
            water_sweep(p, u.old_blades[1], u.blades[1])
        );
    }
    if (id < 1.5) {
        return water_sweep(p, u.old_blades[2], u.blades[2]);
    }
    return 0.0;
}

@compute @workgroup_size(8, 8, 1)
fn step_glass_trace_final(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = vec2<i32>(textureDimensions(t_next));
    let coord = vec2<i32>(gid.xy);
    if (coord.x >= dims.x || coord.y >= dims.y) {
        return;
    }
    let v_uv = (vec2<f32>(coord) + 0.5) / vec2<f32>(dims);
    if (u.reset > 0.5) {
        textureStore(t_next, coord, vec4<f32>(0.0, 0.0, 0.0, 1.0));
        return;
    }

    let rect = final_rect(v_uv);
    let id = final_id(v_uv);
    let pane_uv = (v_uv - rect.xy) / rect.zw;
    var pane_active = 0.0;
    if (id < 2.0) {
        pane_active = 1.0;
    }

    // Kaynak ofsetleri x 0.015 (satir 364-380 ile ayni sira).
    let a = vec2<f32>(0.895477, -0.157564);
    let b = vec2<f32>(0.435226, -0.498482);
    let c = vec2<f32>(0.769578, 0.361673);
    let d = vec2<f32>(0.132385, 0.049757);
    let e = vec2<f32>(0.210562, 0.910972);
    let f = vec2<f32>(0.227773, 0.494479);
    let g = vec2<f32>(-0.380273, 0.114714);
    let h = vec2<f32>(-0.111189, -0.283593);
    let i = vec2<f32>(-0.228253, 0.571329);
    let j = vec2<f32>(-0.534642, -0.266723);
    let k = vec2<f32>(-0.589418, -0.762647);
    let l = vec2<f32>(-0.210555, -0.964082);
    let m = vec2<f32>(-0.638359, 0.475587);
    let n = vec2<f32>(-0.928533, 0.150185);
    let o = vec2<f32>(0.393830, -0.914465);
    let p = vec2<f32>(-0.936148, -0.321412);
    // Not: o/p adlari WGSL'de serbet degisken adidir; kaynak harf sirasi korunur.
    let taps = textureSampleLevel(trace_in, s_lin, v_uv + a * 0.015, 4.5).r
        + textureSampleLevel(trace_in, s_lin, v_uv + b * 0.015, 4.5).r
        + textureSampleLevel(trace_in, s_lin, v_uv + c * 0.015, 4.5).r
        + textureSampleLevel(trace_in, s_lin, v_uv + d * 0.015, 4.5).r
        + textureSampleLevel(trace_in, s_lin, v_uv + e * 0.015, 4.5).r
        + textureSampleLevel(trace_in, s_lin, v_uv + f * 0.015, 4.5).r
        + textureSampleLevel(trace_in, s_lin, v_uv + g * 0.015, 4.5).r
        + textureSampleLevel(trace_in, s_lin, v_uv + h * 0.015, 4.5).r
        + textureSampleLevel(trace_in, s_lin, v_uv + i * 0.015, 4.5).r
        + textureSampleLevel(trace_in, s_lin, v_uv + j * 0.015, 4.5).r
        + textureSampleLevel(trace_in, s_lin, v_uv + k * 0.015, 4.5).r
        + textureSampleLevel(trace_in, s_lin, v_uv + l * 0.015, 4.5).r
        + textureSampleLevel(trace_in, s_lin, v_uv + m * 0.015, 4.5).r
        + textureSampleLevel(trace_in, s_lin, v_uv + n * 0.015, 4.5).r
        + textureSampleLevel(trace_in, s_lin, v_uv + o * 0.015, 4.5).r
        + textureSampleLevel(trace_in, s_lin, v_uv + p * 0.015, 4.5).r;
    let b_avg = 0.1875 * taps;
    let prev = textureSampleLevel(prev_blur, s_lin, v_uv, 0.0).r;
    let w = final_wiper(pane_uv, id);
    let e_value = u.fade_fast * u.dt * b_avg * clamp(4.0 * (b_avg - 2.0 * prev), 0.0, 1.0)
        + prev - u.fade_slow * u.dt;
    let tr = (1.0 - w) * e_value;
    let out_value = min(1.0 - u.fading, tr);
    textureStore(t_next, coord, vec4<f32>(clamp(out_value, 0.0, 1.0), 0.0, 0.0, 1.0) * pane_active * (1.0 - u.reset));
}
