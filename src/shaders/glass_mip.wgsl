// Cam suyu / iz / final mip zinciri uretimi (2x kutu indirgeme blit).
//
// Kaynak (JS referans, degistirme):
//   `src/glass-water.js` GlassWater hedefleri:
//   su `RenderTarget`(2048, `LinearMipmapLinear`, `generateMipmaps: true`) x2,
//   iz `traceRead` (1024, `LinearMipmapLinear`, `generateMipmaps: true`),
//   `traceWrite` tek mip (`LinearFilter`, uretimsiz),
//   final `finalRead`/`finalWrite` (2048, `LinearMipmapLinear`,
//   `generateMipmaps: true`) x2.
//   LOD okumalar: `waterTraceShader` C terimi `textureLod(currentWater, vUv, 3.5).a`,
//   `waterTraceFinalShader` 16 tap `textureLod(traceInput, vUv + o*0.015, 4.5).r`.
//
// WebGPU'da otomatik `generateMipmaps` yoktur; bu pass her seviyeyi bir onceki
// seviyeden tek linear tap ile uretir. 2x indirgemede hedef texel merkezi kaynak
// texel kesisimine duser, linear filtre esit agirlikli 4 texel ortalamasidir
// (= 2x2 kutu, `upload_mipped` CPU zinciriyle ayni). Tepe konvansiyonu
// `bloom_post.wgsl` `vs_full` ile aynidir (yon degistirmez; LOD okumalari
// seviye 0 ile ayni yonu gorur).
//
// Kullanim (`renderer.rs`, `GLASS_WATER_LIVE` arkasi):
//   su compute + damga -> `water_write` zinciri -> iz -> blur ->
//   `trace_read` zinciri -> final -> `final_read` zinciri (+ `water_read` esitleme).
// Formatlar ayri pipeline ister (renk hedefi formati): float hattı
// (`Rgba16Float`, su) ve unorm hatti (`Rgba8Unorm`, iz/final) ayni modulu
// paylasir, bag duzeni ortaktir (kaynak doku + linear sampler).

struct MipOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_mip(@builtin(vertex_index) vid: u32) -> MipOut {
    var p = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    var u = array<vec2<f32>, 3>(
        vec2<f32>(0.0, 1.0),
        vec2<f32>(2.0, 1.0),
        vec2<f32>(0.0, -1.0),
    );
    var out: MipOut;
    out.pos = vec4<f32>(p[vid], 0.0, 1.0);
    out.uv = u[vid];
    return out;
}

@group(0) @binding(0) var t_src: texture_2d<f32>;
@group(0) @binding(1) var s_lin: sampler;

@fragment
fn fs_mip(inp: MipOut) -> @location(0) vec4<f32> {
    return textureSample(t_src, s_lin, inp.uv);
}
