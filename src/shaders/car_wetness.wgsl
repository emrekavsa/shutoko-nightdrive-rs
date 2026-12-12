// 1-to-1 WGSL compute port of CSP accRainCarWetness (src/car-wetness.js)
// Storage: 256x256 RGBA8, car XZ plane (2.0m x 4.6m), 30 Hz step (frames = 2.0)

struct CarWetUniform {
    params: vec4<f32>, // x = rain, y = fading (0=exposed, 1=sheltered), z = splash, w = time
};

@group(0) @binding(0) var t_prev: texture_2d<f32>;
@group(0) @binding(1) var t_next: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(2) var<uniform> u: CarWetUniform;

fn hash21(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

@compute @workgroup_size(8, 8, 1)
fn step_car_wetness(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = vec2<i32>(textureDimensions(t_prev));
    let coord = vec2<i32>(gid.xy);
    if (coord.x >= dims.x || coord.y >= dims.y) { return; }

    let prev = clamp(textureLoad(t_prev, coord, 0).r, 0.0, 1.0);
    let rain = clamp(u.params.x, 0.0, 1.0);
    let fading = clamp(u.params.y, 0.0, 1.0);
    let splash_in = max(0.0, u.params.z);

    // rainShadow(exposure=1, rain): saturate(rain * 10) * 0.8 (car-wetness.js L61)
    let shadow = clamp(rain * 10.0, 0.0, 1.0) * 0.8;
    // carWetnessStep (car-wetness.js L44-58, frames = 60 / 30 = 2.0)
    let fast = 0.0004 * 2.0;
    let gain = 0.02 * 2.0;
    let roof = 1.0 - fading;

    // Subtle per-texel raindrop variation so body wetness beads naturally
    let uv = (vec2<f32>(coord) + 0.5) / vec2<f32>(dims);
    let h = hash21(floor(uv * 64.0) + floor(u.params.w * 15.0));
    let drops = select(0.0, 0.12 * rain, rain > 0.01 && h > 0.96) + splash_in * 0.08;

    var res = prev - fast - gain * 0.2 * clamp(prev * 20.0 - 10.0, 0.0, 1.0);
    res += clamp((shadow - res) * 200.0, 0.0, 1.0) * gain;
    res += drops;
    res = clamp(min(res, roof), 0.0, 1.0);

    textureStore(t_next, coord, vec4<f32>(res, 0.0, 0.0, 1.0));
}
