struct FrameUniform {
    view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
    native_pos: vec4<f32>,
    headlight_pos: vec4<f32>,
    headlight_dir: vec4<f32>,
    car_lamps: vec4<f32>,
    sun_dir: vec4<f32>,
    sun_color: vec4<f32>,
    car_lamps2: vec4<f32>,
    car_lamps3: vec4<f32>,
    car_discs: vec4<f32>,
    hemi_sky: vec4<f32>,
    hemi_ground: vec4<f32>,
    moon_dir: vec4<f32>,
    moon_rgb: vec4<f32>,
    sun_rgb: vec4<f32>,
    fog: vec4<f32>,
    sky_top: vec4<f32>,
    sky_bottom: vec4<f32>,
    sky_pollution: vec4<f32>,
    weather: vec4<f32>,
    shadow_view_proj: mat4x4<f32>,
    road: vec4<f32>,
    road_origin: vec4<f32>,
    flame_anim: vec4<f32>,
    remote_hl_pos: vec4<f32>,
    remote_hl_dir: vec4<f32>,
    dbg: vec4<f32>,
    dark2: vec4<f32>,
    dark3: vec4<f32>,
};
@group(0) @binding(0) var<uniform> frame: FrameUniform;

struct CabinUniform {
    world_to_cabin: mat4x4<f32>,
    amb_min: vec4<f32>,
    amb_size: vec4<f32>,
    params: vec4<f32>,
    planes: array<vec4<f32>, 18>,
    rects: array<vec4<f32>, 6>,
    fill: array<vec4<f32>, 17>,
};
@group(0) @binding(9) var<uniform> cabin: CabinUniform;

struct CarXform {
    model: mat4x4<f32>,
    paint: vec4<f32>,
    lamps: vec4<f32>,
    lamps2: vec4<f32>,
};
@group(1) @binding(0) var<uniform> xform: CarXform;

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) p: vec2<f32>,
    @location(1) a: vec2<f32>,
    @location(2) b: vec2<f32>,
    @location(3) gate: f32,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> VsOut {
    var out: VsOut;
    out.clip_pos = vec4<f32>(0.0, 0.0, 2.0, 1.0);
    out.p = vec2<f32>(0.0);
    out.a = vec2<f32>(0.0);
    out.b = vec2<f32>(0.0);
    out.gate = 0.0;

    let night = clamp(1.0 - frame.sun_dir.w, 0.0, 1.0);
    if (frame.dark2.w <= 0.0 || night <= 0.001) {
        return out;
    }
    let k = vid / 6u;
    let c = vid % 6u;
    let na = cabin.fill[9u + 2u * k];
    let nb = cabin.fill[10u + 2u * k];
    if (na.w < 0.5) {
        return out;
    }

    let wa0 = (xform.model * vec4<f32>(na.xyz, 1.0)).xyz;
    let wb0 = (xform.model * vec4<f32>(nb.xyz, 1.0)).xyz;
    let ca = frame.view_proj * vec4<f32>(wa0, 1.0);
    let cb = frame.view_proj * vec4<f32>(wb0, 1.0);
    if (ca.w <= 0.01 || cb.w <= 0.01) {
        return out;
    }
    // Depth bias 1.5 cm toward camera (no XY parallax shift, clears dial face while steering wheel ~30 cm ahead occludes).
    let to_cam = normalize(frame.camera_pos.xyz - 0.5 * (wa0 + wb0));
    let za = frame.view_proj * vec4<f32>(wa0 + to_cam * 0.015, 1.0);
    let zb = frame.view_proj * vec4<f32>(wb0 + to_cam * 0.015, 1.0);

    let ua = vec2<f32>(ca.x / ca.w * 0.5 + 0.5, 0.5 - ca.y / ca.w * 0.5);
    let ub = vec2<f32>(cb.x / cb.w * 0.5 + 0.5, 0.5 - cb.y / cb.w * 0.5);
    let aspect = max(cabin.fill[2].y, 0.5);
    let pa = vec2<f32>(ua.x * aspect, ua.y);
    let pb = vec2<f32>(ub.x * aspect, ub.y);

    // Tight quad around capsule in aspect-corrected UV space (pad = 44 px @1600p so exp(-de/7) fades to 0 before edge)
    let pad = 44.0 / 1600.0;
    let pmin = min(pa, pb) - vec2<f32>(pad);
    let pmax = max(pa, pb) + vec2<f32>(pad);
    let idx = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0)
    );
    let corner = idx[c];
    let p = mix(pmin, pmax, corner);
    let uv = vec2<f32>(p.x / aspect, p.y);
    let ndc = vec2<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
    let z_ndc = 0.5 * (za.z / za.w + zb.z / zb.w);

    out.clip_pos = vec4<f32>(ndc, z_ndc, 1.0);
    out.p = p;
    out.a = pa;
    out.b = mix(pa, pb, 0.96);
    out.gate = night;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    if (in.gate <= 0.001) { discard; }
    let ab = in.b - in.a;
    let t = clamp(dot(in.p - in.a, ab) / max(dot(ab, ab), 1.0e-10), 0.0, 1.0);
    let d = length(in.p - (in.a + ab * t));
    let unit = 1.0 / 1600.0;
    let half_w = mix(0.0018, 0.0006, t);
    let de = max(d - half_w, 0.0) / unit;
    let near_t = exp(-de / 1.8);
    let far_t = exp(-de / 4.2);
    let col = (vec3<f32>(0.09, 0.008, 0.004) * near_t + vec3<f32>(0.04, 0.002, 0.004) * far_t) * in.gate;
    if (col.r < 0.0005) { discard; }
    return vec4<f32>(col, 0.0);
}
