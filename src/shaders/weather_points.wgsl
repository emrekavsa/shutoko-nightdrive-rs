// weather-particles.js: PointsMaterial (sisli, saydam, derinlik yazmasız) — WebGPU'da 1 pikselik nokta listesi.
struct PointsU {
    view_proj: mat4x4<f32>,
    view_z: vec4<f32>,      // görünüm matrisinin z satırı (xyz, w)
    fog: vec4<f32>,         // rgb, yoğunluk (FogExp2)
    snow: vec4<f32>,        // rgb (doğrusal), opaklık
    ash: vec4<f32>,
};
@group(0) @binding(0) var<uniform> u: PointsU;
@group(0) @binding(1) var<storage, read> pts: array<vec4<f32>>;

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> VsOut {
    let p = vec4<f32>(pts[vi].xyz, 1.0);
    let depth = -dot(u.view_z, p);
    let is_snow = vi < 550u;
    let base = select(u.ash, u.snow, is_snow);
    let f = 1.0 - exp(-u.fog.w * u.fog.w * depth * depth);
    var out: VsOut;
    out.clip_pos = u.view_proj * p;
    out.color = vec4<f32>(mix(base.rgb, u.fog.rgb, f), base.a);
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    return in.color;
}
