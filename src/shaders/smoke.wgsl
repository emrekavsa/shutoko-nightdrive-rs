// Referans tire-smoke.js: THREE.Points (size 1.6, sizeAttenuation, opacity 0.32, renk 0x9aa0a6, 64px radyal gradyan).
// Three nokta boyutu: piksel çapı = size * (yükseklik/2) / derinlik.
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
    weather: vec4<f32>, // x = rain, y = wet, z = water_puddles, w = wiper_phase
    shadow_view_proj: mat4x4<f32>,
};

@group(0) @binding(0) var<uniform> frame: FrameUniform;

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, @location(0) pos: vec3<f32>) -> VsOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, 1.0));
    let c = corners[vi];
    var clip = frame.view_proj * vec4<f32>(pos, 1.0);
    let half_y = 1.6 * 0.5 / max(clip.w, 0.0001) * 1.0;
    // yarım çap NDC: (size*H/(2 w)) / 2 / (H/2) = size / (2 w); x için H/W oranı = vp[0][0]/vp[1][1]
    let aspect = frame.view_proj[0][0] / frame.view_proj[1][1];
    clip.x = clip.x + c.x * half_y * aspect * clip.w;
    clip.y = clip.y + c.y * half_y * clip.w;
    var out: VsOut;
    out.clip_pos = clip;
    out.uv = c;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let r = length(in.uv);
    if (r >= 1.0) { discard; }
    // createRadialGradient: 0 -> .85, .55 -> .32, 1 -> 0
    let a = select(mix(0.32, 0.0, (r - 0.55) / 0.45), mix(0.85, 0.32, r / 0.55), r < 0.55);
    let col = vec3<f32>(0.3231, 0.3515, 0.3813);
    // FogExp2 (PointsMaterial.fog = true): derinlik = görüş uzayı z
    let depth = 1.0 / in.clip_pos.w;
    let fog_f = 1.0 - exp(-(frame.fog.w * frame.fog.w) * depth * depth);
    return vec4<f32>(mix(col, frame.fog.rgb, fog_f), a * 0.32);
}
