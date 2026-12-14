// CSP finalizeTraces portu: `waterTraceShader` (iz / kir birikimi).
//
// Kaynak (JS referans, degistirme):
//   `src/glass-water-shaders.js` `waterTraceShader` (satir 242-316) +
//   `src/glass-water.js` GlassWater trace hatti (satir 25-51, 225-238):
//   girisler = traceRead (1024x1024, mip zincirli; history),
//   water atlas (2048x2048 RGBA; currentWater = write, previousWater = read),
//   wiperDirtMap (256x1 R32F, Nearest).
//   Cikis = traceWrite (1024x1024, tek mip, LinearFilter).
//   `waterStateShader` ile ayni pano atlas duzeni (WATER_RECTS, 6 pano).
//
// Kapsam disi (bilerek yok): `waterStateShader` (glass_water.wgsl'de),
// `waterTraceBlurShader` (glass_trace_blur.wgsl'de), `waterTraceFinalShader`
// (LOD 4.5'li 16-tap final), `waterOpticsShader` (sahne kirilimi/yansima).
// Bu dosya renderer'a bagli degil: `renderer.rs` icinde `include_str!` yok,
// pipeline yok; baska ajan `glass_water.wgsl` / `glass_rain.rs` uzerinde
// calistigi icin ortak ad paylasilmaz (`step_glass_trace` ozgun).
//
// Giris / binding sozlesmesi (host tarafi kurarken):
//   @binding(0) t_prev_trace : texture_2d<f32>  // traceRead, 1024x1024, tam mip
//                                              // zinciri (11 seviye, blur sonrasi
//                                              // `glass_mip.wgsl` ile uretilir)
//   @binding(1) t_cur_water  : texture_2d<f32>  // water write, 2048x2048, tam mip
//                                              // zinciri (12 seviye, damga sonrasi
//                                              // `glass_mip.wgsl` ile uretilir;
//                                              // C terimi LOD 3.5 okur)
//   @binding(2) t_prev_water : texture_2d<f32>  // water read, 2048x2048
//   @binding(3) t_wiper_dirt : texture_2d<f32>  // 256x1 R32F dirt tamponu
//   @binding(4) s_lin        : sampler          // LinearFilter + ClampToEdge
//                                              // (JS varsayilani; atlas disina
//                                              // tasirmaz)
//   @binding(5) s_nearest    : sampler          // NearestFilter + ClampToEdge
//                                              // (wiperDirtMap kaynak ayari)
//   @binding(6) t_next       : texture_storage_2d<rgba8unorm, write> // traceWrite
//   @binding(7) u            : GlassTraceUniform (asagi bak)
// JS uniform eslemesi (`glass-water.js` satir 48-59, 225-234):
//   dt=time adimi (traceDt, 30 Hz kadansta ~1/30, takilmada 0.25 cap),
//   time=state.time (traceTime), reset=traceReset (1 = sifirla),
//   fade_fast=.4, fade_normal=.05, fade_slow=.02, fade_extra_slow=.005
//   (NOT: su gecisindeki gibi /30'a bolunmez; dt ile carpilmis ham hiz),
//   fading=1-min(1,max(0,100*wetness)) (traceFading, kuru cam tavani),
//   blades/old_blades = pane UV izdusurulmus silecek dilimleri (blade0..2,
//   baslangic -2; on cam 0+1, arka cam 2; yan panolarda yok).
// Cikis kanallari (finalizeTraces): x = birikimli iz, y = silecek hafizasi,
// z = yogusma (bu pasta hep 0), w = okluzyon (1-A).
//
// Sayisal sadakat: maske ortalamasi 0.2 (5 tap), A tap ofsetleri kaynak
// sabitleriyle birebir (x0.01), K zinciri terim terim korunur. Bilerek korunan
// kaynak davranislari: yalniz on (id 0) + arka (id 1) pano aktif, yan panolar
// ve sag-ust ceyrek 0 yazar; `oldState`/`state` okunur ama kullanilmaz (JS'de
// de olu okuma: history P'den gelir); splash/dirt girdileri bu pasta bagli
// olmadigindan E = yalniz silecek kiri, D/splash terimleri 0 (K4'teki .6*D,
// K5/K6/K17 sifirlanmis haliyle yazilir); b kanali hep 0
// (max(0, -fade_extra_slow*dt)).

struct GlassTraceUniform {
    dt: f32,            // JS: traceDt
    time: f32,          // JS: traceTime
    reset: f32,         // JS: traceReset (1 = dort kanali da temizler)
    fade_fast: f32,     // JS: traceFadeFast (.4)
    fade_normal: f32,   // JS: traceFadeNormal (.05)
    fade_slow: f32,     // JS: traceFadeSlow (.02)
    fade_extra_slow: f32, // JS: traceFadeExtraSlow (.005)
    fading: f32,        // JS: traceFading = 1 - min(1, max(0, 100*wetness))
    blades: array<vec4<f32>, 3>,      // JS: blade0..2 (pane UV)
    old_blades: array<vec4<f32>, 3>,  // JS: oldBlade0..2 (30 Hz anlik goruntu)
};

@group(0) @binding(0) var t_prev_trace: texture_2d<f32>;
@group(0) @binding(1) var t_cur_water: texture_2d<f32>;
@group(0) @binding(2) var t_prev_water: texture_2d<f32>;
@group(0) @binding(3) var t_wiper_dirt: texture_2d<f32>;
@group(0) @binding(4) var s_lin: sampler;
@group(0) @binding(5) var s_nearest: sampler;
@group(0) @binding(6) var t_next: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(7) var<uniform> u: GlassTraceUniform;

fn water_hash(p: f32) -> f32 {
    var p3 = fract(vec3<f32>(p) * 0.1031);
    p3 += dot(p3, p3.yzx + 19.19);
    return fract((p3.x + p3.y) * p3.z);
}

fn water_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    var f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    let a = water_hash(i.x + i.y * 57.0);
    let b = water_hash(i.x + 1.0 + i.y * 57.0);
    let c = water_hash(i.x + (i.y + 1.0) * 57.0);
    let d = water_hash(i.x + 1.0 + (i.y + 1.0) * 57.0);
    return mix(mix(a, b, f.x), mix(c, d, f.x), f.y);
}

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

fn trace_rect(uv: vec2<f32>) -> vec4<f32> {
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

fn trace_id(uv: vec2<f32>) -> f32 {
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
fn trace_mask(p: vec2<f32>, id: f32) -> f32 {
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

// sampleWiperDirt: 256-slot dirt tamponunda bicak boyunca dort Nearest tap.
fn wiper_dirt_at(blade: f32, t: f32) -> f32 {
    let x = (blade + t) / 3.0;
    return 0.25 * (textureSampleLevel(t_wiper_dirt, s_nearest, vec2<f32>(x - 0.01, 0.5), 0.0).r
        + textureSampleLevel(t_wiper_dirt, s_nearest, vec2<f32>(x - 0.005, 0.5), 0.0).r
        + textureSampleLevel(t_wiper_dirt, s_nearest, vec2<f32>(x, 0.5), 0.0).r
        + textureSampleLevel(t_wiper_dirt, s_nearest, vec2<f32>(x + 0.005, 0.5), 0.0).r);
}

@compute @workgroup_size(8, 8, 1)
fn step_glass_trace(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = vec2<i32>(textureDimensions(t_prev_trace));
    let coord = vec2<i32>(gid.xy);
    if (coord.x >= dims.x || coord.y >= dims.y) {
        return;
    }
    let v_uv = (vec2<f32>(coord) + 0.5) / vec2<f32>(dims);
    if (u.reset > 0.5) {
        textureStore(t_next, coord, vec4<f32>(0.0));
        return;
    }

    let rect = trace_rect(v_uv);
    let id = trace_id(v_uv);
    let pane_uv = (v_uv - rect.xy) / rect.zw;
    var pane_on = 1.0 - step(0.5, v_uv.x) * step(0.5, v_uv.y);
    if (id >= 2.0) {
        pane_on = 0.0;
    }

    let prev = textureSampleLevel(t_prev_trace, s_lin, v_uv, 0.0);
    // Kaynakta da okunup kullanilmayan olu okumalar: history P'den gelir.
    // Bag sozlesmesi icin orneklenir, sonuca katilmaz.
    let old_state = textureSampleLevel(t_prev_water, s_lin, v_uv, 0.0);
    let state = textureSampleLevel(t_cur_water, s_lin, v_uv, 0.0);
    let _keep_old = old_state;
    let _keep_state = state;

    let w = trace_mask(pane_uv, id);
    let o0 = vec2<f32>(0.426589, -0.028568);
    let o1 = vec2<f32>(-0.495862, 0.628468);
    let o2 = vec2<f32>(0.151011, -0.967221);
    let o3 = vec2<f32>(-0.882342, -0.061115);
    let a = 0.2 * (trace_mask(pane_uv + o0 * 0.01, id)
        + trace_mask(pane_uv + o1 * 0.01, id)
        + trace_mask(pane_uv + o2 * 0.01, id)
        + trace_mask(pane_uv + o3 * 0.01, id) + w);
    // layerBaseBlurred.a: yukseklik degil, bulanik su ortusu (atlas a).
    let c = textureSampleLevel(t_cur_water, s_lin, v_uv, 3.5).a;
    let n = water_noise(vec2<f32>(prev.r * 1.3, 0.1 * u.time + 0.7 * prev.r));
    let t1 = clamp((prev.r + n)
        * (0.5 + 0.5 * clamp(2.5 * (water_noise(vec2<f32>(n, u.time * 0.07)) - 0.3), 0.0, 1.0)),
        0.0, 1.0);
    // finalizeTraces: layerPrevious = iz history (x birikimli, y silecek hafizasi).
    let sx = prev.r;
    let sg = prev.g;
    let a1 = clamp(sqrt(max(a, 0.0)) - 10.0 * sg, 0.0, 1.0);
    let a2 = clamp(10.0 * c - 0.1, 0.0, 1.0);
    let t = a1 * a2;
    // E/splash/D: native girdiler bu pasta bagli degil, kaynakta sifirlanmis.
    var e = 0.0;
    if (id < 0.5) {
        if (water_sweep(pane_uv, u.old_blades[0], u.blades[0]) > 0.5) {
            e = wiper_dirt_at(0.0, water_blade_t(pane_uv, u.blades[0]));
        } else if (water_sweep(pane_uv, u.old_blades[1], u.blades[1]) > 0.5) {
            e = wiper_dirt_at(1.0, water_blade_t(pane_uv, u.blades[1]));
        }
    } else if (id < 1.5) {
        if (water_sweep(pane_uv, u.old_blades[2], u.blades[2]) > 0.5) {
            e = wiper_dirt_at(2.0, water_blade_t(pane_uv, u.blades[2]));
        }
    }
    let k4 = 0.7 * (e * (0.1 + 0.4 * t1) * clamp(10.0 * prev.g, 0.0, 1.0));
    // K5 = clamp(1 - 100.0001*(0 - 0.51)) = 1, K6 = K5*0 = 0 (splash yok).
    let k7 = max(w, prev.g);
    let k9 = sx - u.fade_slow * u.dt - 10.0 * u.fade_fast * u.dt * k7;
    let k12 = clamp(10.0 * (t - sx), 0.0, 1.0);
    let k13 = k12 * t * u.fade_fast * u.dt;
    let k15 = max(4.0 * k13 + k9, k4);
    // K16 = 1 - K15, K17 = clamp(2*0 - 1) = 0  =>  r = K15.
    let r = k15;
    let g = max(w, prev.g) - u.fade_normal * u.dt;
    let b = max(0.0, -u.fade_extra_slow * u.dt);
    var result = clamp(vec4<f32>(r, g, b, 1.0 - a), vec4<f32>(0.0), vec4<f32>(1.0))
        * (1.0 - u.reset) * pane_on;
    result = vec4<f32>(min(result.rgb, vec3<f32>(1.0 - u.fading)), result.a);
    textureStore(t_next, coord, result);
}
