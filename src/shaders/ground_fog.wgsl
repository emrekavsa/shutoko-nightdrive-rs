// ground-fog.js makeMaterial (TSL → WGSL satır satır): fast_lane çizgisi boyunca kameraya dönük billboard'lar, smoke3D hacim gürültüsü.
struct FogU {
    view_proj: mat4x4<f32>,
    cam_local: vec4<f32>,   // xyz: harita yerel uzayında kamera
    color: vec4<f32>,       // rgb, a = yoğunluk
    params: vec4<f32>,      // x scale, y scaleMod, z structure, w offset
    origin: vec4<f32>,      // x,y: oyuncu native x,z (dünya = origin - yerel)
};
@group(0) @binding(0) var<uniform> u: FogU;
@group(0) @binding(1) var<storage, read> inst: array<vec4<f32>>;
@group(0) @binding(2) var t_noise: texture_3d<f32>;
@group(0) @binding(3) var s_noise: sampler;

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) progress: f32,
    @location(2) fade: f32,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> VsOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(-0.5, -0.5), vec2<f32>(0.5, -0.5), vec2<f32>(-0.5, 0.5),
        vec2<f32>(-0.5, 0.5), vec2<f32>(0.5, -0.5), vec2<f32>(0.5, 0.5));
    let corner = corners[vi];
    let a = inst[ii * 2u];
    let b = inst[ii * 2u + 1u];
    let center = a.xyz;
    let width = a.w;
    let height = b.x;
    let to_camera = u.cam_local.xyz - center;
    let flat_v = vec3<f32>(to_camera.x, 0.0, to_camera.z);
    let flat_len = length(flat_v);
    var forward = vec3<f32>(0.0, 0.0, 1.0);
    if (flat_len > 1e-5) {
        forward = flat_v / max(flat_len, 1e-5);
    }
    let side = vec3<f32>(forward.z, 0.0, -forward.x);
    let local = center + side * (corner.x * width) + vec3<f32>(0.0, corner.y * height, 0.0);
    // harita kökü: dünya = (oyuncu - yerel) xz, y aynı
    let world = vec3<f32>(u.origin.x - local.x, local.y, u.origin.y - local.z);
    var out: VsOut;
    out.clip_pos = u.view_proj * vec4<f32>(world, 1.0);
    out.uv = corner + vec2<f32>(0.5);
    out.progress = b.y;
    out.fade = b.z;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let uv = in.uv;
    var billboard = clamp(1.0 - length(abs(vec2<f32>(0.5, 0.5) - uv)) * 2.0, 0.0, 1.0);
    let d_mod = sqrt(billboard);
    var vertical = 0.0;
    if (uv.y < 0.5) {
        vertical = uv.y * 2.0;
    } else {
        vertical = 3.75 - pow(abs(uv.y * 2.0), 2.0);
    }
    vertical = clamp(vertical, 0.0, 1.0);
    billboard = billboard * vertical;
    let p = vec3<f32>(uv.x, uv.y, in.progress) * u.params.x + vec3<f32>(u.params.w, 0.0, u.params.w * 0.1);
    let a = textureSampleLevel(t_noise, s_noise, p, 0.0).r;
    let b = textureSampleLevel(t_noise, s_noise, p * 2.0, 0.0).r;
    var blend = 0.25;
    if (u.params.y > 1.0) {
        blend = clamp(u.params.y - 1.0, 0.0, 1.0);
    }
    let s = mix(a, b, blend);
    let smoke = pow(max(0.0, (1.0 - s) * 1.25), 0.5 + s * 1.5);
    let structure = (4.0 - d_mod) * u.params.z;
    let density_noise = pow(smoke, structure);
    let density = u.color.a;
    let alpha = clamp(density * density_noise / (density * density + 1.0) * billboard * in.fade * 0.5, 0.0, 1.0);
    return vec4<f32>(u.color.rgb, alpha);
}
