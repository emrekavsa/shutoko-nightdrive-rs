// Referans src/rain3d.js VERTEX/FRAGMENT (webgpu _createGPUMaterial): CSP accRainDrops_vs/_ps_fastColor.
// Her damla bir hız yönünde gerilmiş ve kameraya dik genişletilmiş dörtgen; renk = sahne*(1+.07*opacity) + ışık*.07 + ton*.02.
struct Rain3dU {
    view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,   // xyz
    params: vec4<f32>,       // x pixelScale, y stretching, z opacity, w 0
    tint: vec4<f32>,         // rgb (ambient renk*şiddet)
    beam_pos: vec4<f32>,
    beam_dir: vec4<f32>,     // xyz, w = cos(angle)
    beam_light: vec4<f32>,   // rgb = renk*güç, w = cos(angle*(1-penumbra))
    street_pos: vec4<f32>,
    street_light: vec4<f32>, // rgb
};

@group(0) @binding(0) var<uniform> u: Rain3dU;
@group(0) @binding(1) var t_scene: texture_2d<f32>;
@group(0) @binding(2) var t_depth: texture_depth_multisampled_2d;

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) corner: vec2<f32>,
    @location(1) keep: f32,
    @location(2) light: vec3<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, @location(0) i_pos: vec4<f32>, @location(1) i_dir: vec4<f32>) -> VsOut {
    // CSP immediate quad: (-1,-1) (1,-1) (-1,1) (-1,1) (1,-1) (1,1)
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(-1.0, 1.0),
        vec2<f32>(-1.0, 1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0));
    let corner = corners[vi];
    let to_drop = i_pos.xyz - u.camera_pos.xyz;
    let V = normalize(to_drop);
    let D = normalize(i_dir.xyz);
    var H = cross(V, D);
    if (dot(H, H) < 1e-12) {
        H = cross(V, select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(V.y) >= 0.99));
    }
    H = normalize(H);
    let tail = i_dir.xyz - V * dot(V, i_dir.xyz);
    let pixel = length(to_drop) * u.params.x;
    let width = max(i_pos.w, pixel * 0.65);
    let p = i_pos.xyz + tail * (corner.y * u.params.y / 1200.0) + H * corner.x * width;
    var out: VsOut;
    out.corner = corner;
    out.keep = i_dir.w * min(1.0, i_pos.w / width);
    let from_light = i_pos.xyz - u.beam_pos.xyz;
    let light_dist = max(dot(from_light, from_light), 0.25);
    let light_cos = dot(from_light * inverseSqrt(light_dist), u.beam_dir.xyz);
    var light = u.beam_light.rgb * smoothstep(u.beam_dir.w, u.beam_light.w, light_cos) / light_dist;
    let from_street = i_pos.xyz - u.street_pos.xyz;
    light += u.street_light.rgb / max(dot(from_street, from_street), 0.25);
    out.light = light;
    out.clip_pos = u.view_proj * vec4<f32>(p, 1.0);
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let radial = clamp(1.0 - 2.0 * (length(in.corner) - 0.5), 0.0, 1.0);
    let tip = clamp(1.0 - 3.333333 * (abs(in.corner.y) - 0.7), 0.0, 1.0);
    let opacity = u.params.z;
    let alpha = radial * tip * opacity * in.keep;
    // MSAA derinliği: damla her örnek için sahne yüzeyinin önündeyse görünür (LessEqual)
    let px = vec2<i32>(in.clip_pos.xy);
    var visible = 0.0;
    for (var s = 0; s < 4; s = s + 1) {
        let d = textureLoad(t_depth, px, s);
        visible = visible + select(0.0, 0.25, in.clip_pos.z <= d);
    }
    let background = textureLoad(t_scene, px, 0).rgb;
    let color = background * (1.0 + 0.07 * opacity) + min(in.light, vec3<f32>(2.0)) * 0.07 + u.tint.rgb * 0.02;
    return vec4<f32>(color, alpha * visible);
}
