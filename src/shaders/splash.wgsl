// rain-splashes.js (webgpu malzemesi) satır satır: kameraya dönük dikey billboard, yumuşak disk + taç ağırlığı.
struct SplashU {
    view_proj: mat4x4<f32>,
    camera: vec4<f32>,
};
@group(0) @binding(0) var<uniform> u: SplashU;
@group(0) @binding(1) var<storage, read> inst: array<vec4<f32>>;

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) corner: vec2<f32>,
    @location(1) alpha: f32,
    @location(2) seed: f32,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> VsOut {
    var cx = array<f32, 6>(-1.0, 1.0, -1.0, -1.0, 1.0, 1.0);
    var cy = array<f32, 6>(-1.0, -1.0, 1.0, 1.0, -1.0, 1.0);
    let corner = vec2<f32>(cx[vi], cy[vi]);
    let a = inst[ii * 2u];
    let b = inst[ii * 2u + 1u];
    let center = a.xyz;
    let size = a.w;
    var to_camera = normalize(u.camera.xyz - center);
    let up = mix(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), step(0.999, abs(to_camera.y)));
    let right = normalize(cross(up, to_camera));
    let world = center + right * (corner.x * size) + vec3<f32>(0.0, 1.0, 0.0) * (corner.y * size * b.z);
    var out: VsOut;
    out.clip_pos = u.view_proj * vec4<f32>(world, 1.0);
    out.corner = corner;
    out.alpha = b.x;
    out.seed = b.y;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let disc = 1.0 - smoothstep(0.72, 1.0, length(in.corner));
    if (disc < 0.02) { discard; }
    let crown = abs(in.corner.y) * 0.45 + 0.55;
    let glint = sin(in.seed * 6.2831853) * 0.25 + 0.75;
    return vec4<f32>(vec3<f32>(0.58, 0.68, 0.8) * glint, in.alpha * disc * crown);
}
