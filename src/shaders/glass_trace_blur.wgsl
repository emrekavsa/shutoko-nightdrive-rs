// CSP finalizeTraces oncesi iz bulaniklastirma: `waterTraceBlurShader` portu.
//
// Kaynak (JS referans, degistirme):
//   `src/glass-water-shaders.js` `waterTraceBlurShader` (satir 318-335) +
//   `src/glass-water.js` GlassWater.traceBlurQuad (satir 92-98):
//   giris = traceWrite (1024x1024, tek mip, LinearFilter), cikis = traceRead.
//   `accRainWindscreen_blurTraces_ps`: float4(blur.x, base.y, blur.z, base.w);
//   y (silecek hafizasi) ve w (okluzyon) bulaniklasmaz, x (birikimli iz) ve
//   z (yogusma) bulaniklasir.
//
// Kapsam disi (bilerek yok): `waterStateShader` (glass_water.wgsl'de),
// `waterTraceShader` (kir/splash terimli iz birikimi), `waterTraceFinalShader`
// (LOD 4.5'li 16-tap final), `waterOpticsShader` (sahne kirilimi/yansima).
// Bu dosya renderer'a bagli degil: `renderer.rs` icinde `include_str!` yok,
// pipeline yok; baska ajan `glass_water.wgsl` / `glass_rain.rs` uzerinde
// calistigi icin ortak ad paylasilmaz (`step_glass_trace_blur` ozgun).
//
// Sayisal sadakat: 8 tap (merkez + 7 ofset) x 0.125 (= 1/8); ofsetler kaynak
// sabitleriyle birebir, olcek 0.002. Bilerek korunan kaynak davranisi: pano
// rect'e clamp YOK (blur atlas derzinden tasabilir, native boyle calisir).
// JS LinearFilter orneklemesi burada manuel bilinear ile eslenir
// (glass_water.wgsl'deki `sample_prev_bilinear` ile ayni yontem).

@group(0) @binding(0) var t_src: texture_2d<f32>;
@group(0) @binding(1) var t_dst: texture_storage_2d<rgba8unorm, write>;

fn load_src(coord: vec2<i32>, dims: vec2<i32>) -> vec4<f32> {
    let c = clamp(coord, vec2<i32>(0), dims - vec2<i32>(1));
    return textureLoad(t_src, c, 0);
}

fn sample_src_bilinear(uv: vec2<f32>, dims: vec2<i32>) -> vec4<f32> {
    let f = clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0)) * vec2<f32>(dims - vec2<i32>(1));
    let i0 = vec2<i32>(floor(f));
    let t = f - vec2<f32>(i0);
    let a = load_src(i0, dims);
    let b = load_src(i0 + vec2<i32>(1, 0), dims);
    let c = load_src(i0 + vec2<i32>(0, 1), dims);
    let d = load_src(i0 + vec2<i32>(1, 1), dims);
    return mix(mix(a, b, t.x), mix(c, d, t.x), t.y);
}

@compute @workgroup_size(8, 8, 1)
fn step_glass_trace_blur(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = vec2<i32>(textureDimensions(t_src));
    let coord = vec2<i32>(gid.xy);
    if (coord.x >= dims.x || coord.y >= dims.y) {
        return;
    }
    let uv = (vec2<f32>(coord) + 0.5) / vec2<f32>(dims);

    // Kaynak ofsetleri x 0.002 (satir 322-328 ile ayni sira).
    let o0 = vec2<f32>(-0.608921, -0.450188) * 0.002;
    let o1 = vec2<f32>(-0.009814, 0.720582) * 0.002;
    let o2 = vec2<f32>(-0.625022, 0.355785) * 0.002;
    let o3 = vec2<f32>(0.163966, -0.973345) * 0.002;
    let o4 = vec2<f32>(0.194564, -0.074192) * 0.002;
    let o5 = vec2<f32>(0.690341, 0.686608) * 0.002;
    let o6 = vec2<f32>(0.819938, -0.549265) * 0.002;

    let center = sample_src_bilinear(uv, dims);
    var acc = center.xz;
    acc += sample_src_bilinear(uv + o0, dims).xz;
    acc += sample_src_bilinear(uv + o1, dims).xz;
    acc += sample_src_bilinear(uv + o2, dims).xz;
    acc += sample_src_bilinear(uv + o3, dims).xz;
    acc += sample_src_bilinear(uv + o4, dims).xz;
    acc += sample_src_bilinear(uv + o5, dims).xz;
    acc += sample_src_bilinear(uv + o6, dims).xz;

    textureStore(t_dst, coord, vec4<f32>(acc.x * 0.125, center.y, acc.y * 0.125, center.w));
}
