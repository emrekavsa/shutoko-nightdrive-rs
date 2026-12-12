// 3D Airborne Rain Streaks — 1-to-1 port of src/rain-streaks.js (accRainDrops_ps soft oval + tip fade)
// Drawn with 2600 instanced quads around camera when weather.x (rain) > 0.01; zero cost when dry.

struct FrameUniform {
    view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>, // xyz = cam pos, w = time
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
};

@group(0) @binding(0) var<uniform> frame: FrameUniform;

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) alpha: f32,
    @location(2) world_pos: vec3<f32>,
};

fn hash3(n: f32) -> vec3<f32> {
    let p = fract(vec3<f32>(n * 0.1031, n * 0.1030, n * 0.0973));
    let q = p + dot(p, p.yzx + 33.33);
    return fract((q.xxy + q.yzz) * q.zyx);
}

@vertex
fn vs_main(
    @builtin(vertex_index) vid: u32,
    @builtin(instance_index) iid: u32,
) -> VsOut {
    // 6 vertices -> 2 triangles per raindrop quad
    var quad_u = array<f32, 6>(-1.0, 1.0, 1.0, -1.0, 1.0, -1.0);
    var quad_v = array<f32, 6>(-1.0, -1.0, 1.0, -1.0, 1.0, 1.0);
    let u = quad_u[vid];
    let v = quad_v[vid];

    let rain = frame.weather.x;
    let t = frame.camera_pos.w;
    let seed = hash3(f32(iid) + 1.0);

    // 60m x 25m x 60m rain box wrapped around camera (rain-streaks.js WIDTH=60, HEIGHT=25, FALL=14)
    let box_xz = 56.0;
    let box_y = 24.0;
    let fall_speed = 14.0 + seed.x * 4.0;
    let base_x = fract(seed.x + (frame.native_pos.x * 0.018)) * box_xz - box_xz * 0.5;
    let base_z = fract(seed.z + (frame.native_pos.z * 0.018)) * box_xz - box_xz * 0.5;
    let base_y = fract(seed.y - t * (fall_speed / box_y)) * box_y - 4.0;

    let center = frame.camera_pos.xyz + vec3<f32>(base_x, base_y, base_z);
    let to_cam = frame.camera_pos.xyz - center;
    let dist = length(to_cam);

    // Keep rain outside cabin interior (< 1.7m from camera)
    let near_fade = smoothstep(1.6, 3.0, dist);
    let far_fade = 1.0 - smoothstep(22.0, 38.0, dist);

    let streak_dir = normalize(vec3<f32>(0.08, -1.0, 0.04));
    let side = normalize(cross(to_cam, streak_dir));
    let half_w = 0.012 + 0.006 * seed.y;
    let half_h = 0.24 + 0.14 * seed.z;

    let world_pos = center + side * (u * half_w) + streak_dir * (v * half_h);

    var out: VsOut;
    out.clip_pos = frame.view_proj * vec4<f32>(world_pos, 1.0);
    out.uv = vec2<f32>(u, v);
    out.alpha = clamp(rain * 0.55, 0.0, 0.55) * near_fade * far_fade;
    out.world_pos = world_pos;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    if (in.alpha < 0.002) { discard; }
    // CSP accRainDrops_ps fast coverage: soft oval + independent tip fade (rain-streaks.js L40)
    let cov = clamp((1.0 - abs(in.uv.y)) / 0.3, 0.0, 1.0) * clamp((1.0 - length(in.uv)) / 0.5, 0.0, 1.0);
    let a = cov * in.alpha;
    if (a < 0.004) { discard; }

    // Headlight illumination on nearby rain streaks
    var hl = 0.0;
    if (frame.headlight_pos.w > 0.01) {
        let to_p = in.world_pos - frame.headlight_pos.xyz;
        let d = length(to_p);
        if (d > 0.5 && d < 65.0) {
            let spot = smoothstep(0.72, 0.92, dot(normalize(to_p), normalize(frame.headlight_dir.xyz)));
            hl = spot * frame.headlight_pos.w * 0.0025 / max(d * d, 4.0);
        }
    }
    let col = vec3<f32>(0.62, 0.66, 0.72) * (0.14 + frame.hemi_sky.rgb * 0.5 + vec3<f32>(hl));
    return vec4<f32>(col, a);
}

