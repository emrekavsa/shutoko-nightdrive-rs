// R35 direksiyon LED halo'ları: referans src/webgpu/wheel-lights.js.
// Post-tonemap görüntüye (composite çıktısı) çizilir; sahne derinliğine karşı elle derinlik testi (tolerans 0.00035).
struct FrameUniform { view_proj: mat4x4<f32> };
struct CarTransformUniform { model: mat4x4<f32> };

@group(0) @binding(0) var<uniform> frame: FrameUniform;
@group(1) @binding(1) var t_diffuse: texture_2d<f32>;
@group(1) @binding(2) var s_diffuse: sampler;
@group(2) @binding(0) var<uniform> xform: CarTransformUniform;
@group(3) @binding(0) var t_depth: texture_depth_multisampled_2d;

struct VsIn {
    @location(0) pos: vec3<f32>,
    @location(1) nrm: vec3<f32>,
    @location(2) uv: vec2<f32>,
};
struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(in: VsIn) -> VsOut {
    var out: VsOut;
    out.clip_pos = frame.view_proj * (xform.model * vec4<f32>(in.pos, 1.0));
    out.uv = in.uv;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let c = vec2<i32>(floor(in.clip_pos.xy));
    var nearest = textureLoad(t_depth, c, 0);
    nearest = min(nearest, textureLoad(t_depth, c, 1));
    nearest = min(nearest, textureLoad(t_depth, c, 2));
    nearest = min(nearest, textureLoad(t_depth, c, 3));
    let light = textureSample(t_diffuse, s_diffuse, in.uv);
    let visible = in.clip_pos.z <= nearest + 0.00035;
    // JS atlas values are display RGB. Decode the covered colour, including
    // the radial fade, before the Rust linear target is encoded to sRGB.
    let alpha = select(0.0, light.a, visible);
    let s = light.rgb * alpha;
    let rgb = select(s / 12.92, pow((s + 0.055) / 1.055, vec3<f32>(2.4)), s > vec3<f32>(0.04045));
    return vec4<f32>(rgb, alpha);
}
