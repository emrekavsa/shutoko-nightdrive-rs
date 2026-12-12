// 1-to-1 port of src/webgpu/exposure.wgsl + src/csp-post.js (CspExposurePass)
// Runs screen luminance metering (4 Hz), cubemap metering (4 Hz), and Pure exposure recurrence + LUT coefficients (every frame) purely on GPU.

struct ExposureInput {
    delta: f32,
    ambient: f32,
    up_visibility: f32,
    interior: f32,
    has_screen: f32,
    has_cube: f32,
    _pad0: f32,
    _pad1: f32,
};

struct ExposureState {
    st0: vec4<f32>,         // (exposure, maximumExposure, staticMix, yebis)
    st1: vec4<f32>,         // (cbe, aeMax, screen_encoded_avg, has_screen)
    cube_sensor: vec4<f32>, // (avg, lo, hi, has_cube)
    c0: vec4<f32>,          // (P, a, m, l)
    c1: vec4<f32>,          // (c, b, gain, gamma)
    c2: vec4<f32>,          // (agx_slope, agx_mix, agx_power, agx_sat)
    c3: vec4<f32>,          // (contrast, lumaSaturation, lumaThreshold, exposure * 4.75)
    c4: vec4<f32>,          // (glareThreshold, cloudBrightness, cloudContrast, exposure)
};

@group(0) @binding(0) var t_hdr: texture_2d<f32>;
@group(0) @binding(1) var t_cube: texture_cube<f32>;
@group(0) @binding(2) var s_lin: sampler;
@group(0) @binding(3) var<uniform> input: ExposureInput;
@group(0) @binding(4) var<storage, read_write> state: ExposureState;

var<workgroup> wg_sum: array<f32, 256>;
var<workgroup> wg_lo: array<f32, 256>;
var<workgroup> wg_hi: array<f32, 256>;

fn encode_luma(rgb: vec3<f32>) -> f32 {
    let c = max(rgb, vec3<f32>(0.0));
    let l = max(0.000015258789, dot(c, vec3<f32>(0.2126, 0.7152, 0.0722)));
    return clamp((log2(l) + 16.0) / 24.0, 0.0, 1.0);
}

// csp-post.js CspExposurePass (screen, 32x32 over area [0.1, 0.35, 0.8, 0.6] in Three Y-up = [0.1, 0.05..0.65] in WebGPU Y-down)
@compute @workgroup_size(16, 16, 1)
fn measure_screen(@builtin(local_invocation_id) lid: vec3<u32>) {
    let idx = lid.y * 16u + lid.x;
    var acc = 0.0;
    for (var dy = 0u; dy < 2u; dy = dy + 1u) {
        for (var dx = 0u; dx < 2u; dx = dx + 1u) {
            let u = (f32(lid.x * 2u + dx) + 0.5) / 32.0;
            let v = (f32(lid.y * 2u + dy) + 0.5) / 32.0;
            let uv = vec2<f32>(0.1 + u * 0.8, 1.0 - (0.35 + v * 0.6));
            let c = textureSampleLevel(t_hdr, s_lin, uv, 0.0).rgb;
            acc += encode_luma(c);
        }
    }
    wg_sum[idx] = acc * 0.25;
    workgroupBarrier();

    var stride = 128u;
    loop {
        if (stride == 0u) { break; }
        if (idx < stride) {
            wg_sum[idx] += wg_sum[idx + stride];
        }
        workgroupBarrier();
        stride = stride >> 1u;
    }
    if (idx == 0u) {
        state.st1.z = wg_sum[0] / 256.0;
        state.st1.w = 1.0;
    }
}

// csp-post.js CspExposurePass (cube, 32x32 equirectangular -> avg, min, max)
@compute @workgroup_size(16, 16, 1)
fn measure_cube(@builtin(local_invocation_id) lid: vec3<u32>) {
    let idx = lid.y * 16u + lid.x;
    var acc = 0.0;
    var lo = 1.0;
    var hi = 0.0;
    for (var dy = 0u; dy < 2u; dy = dy + 1u) {
        for (var dx = 0u; dx < 2u; dx = dx + 1u) {
            let u = (f32(lid.x * 2u + dx) + 0.5) / 32.0;
            let v = (f32(lid.y * 2u + dy) + 0.5) / 32.0;
            let y = v * 2.0 - 1.0;
            let a = u * 6.2831853;
            let r = sqrt(max(0.0, 1.0 - y * y));
            let dir = vec3<f32>(r * cos(a), y, r * sin(a));
            let c = textureSampleLevel(t_cube, s_lin, vec3<f32>(dir.x, -dir.y, dir.z), 0.0).rgb;
            let e = encode_luma(c);
            acc += e;
            lo = min(lo, e);
            hi = max(hi, e);
        }
    }
    wg_sum[idx] = acc * 0.25;
    wg_lo[idx] = lo;
    wg_hi[idx] = hi;
    workgroupBarrier();

    var stride = 128u;
    loop {
        if (stride == 0u) { break; }
        if (idx < stride) {
            wg_sum[idx] += wg_sum[idx + stride];
            wg_lo[idx] = min(wg_lo[idx], wg_lo[idx + stride]);
            wg_hi[idx] = max(wg_hi[idx], wg_hi[idx + stride]);
        }
        workgroupBarrier();
        stride = stride >> 1u;
    }
    if (idx == 0u) {
        state.cube_sensor = vec4<f32>(wg_sum[0] / 256.0, wg_lo[0], wg_hi[0], 1.0);
    }
}

fn saturate(value: f32) -> f32 {
    return clamp(value, 0.0, 1.0);
}

fn calibrate(value: f32) -> f32 {
    return sqrt(max(0.0, value) * 0.8) * 3.0;
}

// CSP_SOURCE.pureExposureLut (12 rows, split into two vec4s per row matching gpu-night-exposure.js)
const LUT_X = array<vec4<f32>, 12>(
    vec4<f32>(0.0,   0.0,  0.0, 1.0),
    vec4<f32>(0.02,  0.0,  0.0, 1.0),
    vec4<f32>(0.05,  0.0,  0.0, 1.0),
    vec4<f32>(0.063, 0.1,  0.0, 1.0),
    vec4<f32>(0.075, 0.2,  0.0, 1.0),
    vec4<f32>(0.087, 0.6,  0.0, 1.0),
    vec4<f32>(0.1,   0.9,  0.0, 1.0),
    vec4<f32>(0.15,  1.0,  0.0, 0.75),
    vec4<f32>(0.2,   0.5,  0.1, 0.25),
    vec4<f32>(0.3,   0.25, 0.7, 0.0),
    vec4<f32>(0.5,   0.05, 1.0, 0.0),
    vec4<f32>(1.0,   0.0,  1.0, 0.0),
);
const LUT_Y = array<vec4<f32>, 12>(
    vec4<f32>(1.0,  0.0,  1.0,  1.0),
    vec4<f32>(1.0,  0.0,  1.0,  1.0),
    vec4<f32>(1.0,  0.0,  1.0,  0.55),
    vec4<f32>(0.9,  0.0,  1.0,  0.35),
    vec4<f32>(0.6,  0.0,  0.95, 0.15),
    vec4<f32>(0.3,  0.0,  0.9,  0.0),
    vec4<f32>(0.15, 0.05, 0.8,  0.0),
    vec4<f32>(0.05, 0.15, 0.65, 0.0),
    vec4<f32>(0.0,  0.3,  0.4,  0.0),
    vec4<f32>(0.0,  0.6,  0.2,  0.0),
    vec4<f32>(0.0,  1.0,  0.05, 0.0),
    vec4<f32>(0.0,  1.0,  0.0,  0.0),
);

// 1-to-1 port of src/webgpu/exposure.wgsl updateExposure
@compute @workgroup_size(1, 1, 1)
fn update_exposure() {
    let a = state.st0;
    let b = state.st1;
    var maximumExposure = a.y;
    var staticMix = a.z;
    var yebis = a.w;
    var cbe = b.x;
    var aeMax = b.y;
    let hasScreen = input.has_screen > 0.5 && b.w > 0.5;
    let hasCube = input.has_cube > 0.5 && state.cube_sensor.w > 0.5;

    let measured = exp2(b.z * 24.0 - 16.0);
    let raw = select(0.2, max(0.001, 0.018 / measured), hasScreen);
    var cbeTarget = 0.2;
    var cbeMaximum = 1.0;

    if (hasCube) {
        let sensor = exp2(state.cube_sensor.rgb * 24.0 - 16.0);
        let high = pow(calibrate(sensor.b), 0.9);
        let low = pow(calibrate(sensor.g), 0.9);
        var average = mix(calibrate(sensor.r), high, 0.5 * saturate(1.0 - 2.0 * input.up_visibility));
        average = pow(average, 0.9);
        average = max(mix(high, average, min(1.0, pow(average * 10.0, 0.25))), min(1.0, average * 5.0));
        let exponent = 0.4 * (1.0 + 1.0 - saturate(11.112 * (a.x - 0.01)));
        var light = 0.4 / max(0.5 / 0.35, pow(max(0.0, average * 0.5), exponent) * (4.0 + saturate(2.5 * (low - 0.1))));
        light *= 1.0 + 0.34 * (1.0 - saturate(0.8 * low)) * saturate(2.0 * (average - 0.1));
        cbeTarget = clamp(light * 0.82, 0.0415, 0.35);
        cbeMaximum = high;
    }

    let dt = clamp(input.delta, 0.0, 0.05);
    let cbeRate = select(2.75, select(0.1, 0.025, cbe > 0.5) * 4.375, cbeTarget > cbe);
    cbe += (cbeTarget - cbe) * min(1.0, dt * cbeRate);
    aeMax += (max(maximumExposure, 0.5 / max(0.25, cbeMaximum * 5.0)) - aeMax) * dt;
    let yebisTarget = clamp(raw, 0.0275, max(0.0275, aeMax));
    let yebisRate = select(2.75, 4.375, yebisTarget > yebis);
    yebis += (yebisTarget - yebis) * min(1.0, dt * yebisRate);
    let cbeExposure = clamp(cbe * 1.4 * mix(1.0, 1.175, input.interior), 0.0415, 0.35);
    maximumExposure += (0.2 + 0.15 * saturate(raw - 0.5) - maximumExposure) * dt;
    let desired = pow(saturate(1.0 - input.ambient * 0.1), 4.0);
    let speed = select(2.0, 4.375, staticMix < desired);
    staticMix = staticMix * max(0.01, 1.0 - speed * dt) + desired * speed * min(0.99, dt);
    let exposure = min(0.35, mix(0.5 * (yebis + cbeExposure), maximumExposure, saturate(staticMix)));

    state.st0 = vec4<f32>(exposure, maximumExposure, staticMix, yebis);
    state.st1 = vec4<f32>(cbe, aeMax, b.z, b.w);

    var x = LUT_X[0];
    var y = LUT_Y[0];
    for (var i = 1; i < 12; i = i + 1) {
        let nextX = LUT_X[i];
        let nextY = LUT_Y[i];
        if (exposure <= nextX.x) {
            let t = clamp((exposure - x.x) / max(0.000001, nextX.x - x.x), 0.0, 1.0);
            x = mix(x, nextX, t);
            y = mix(y, nextY, t);
            break;
        }
        x = nextX;
        y = nextY;
    }

    let L1 = x.y;
    let L3 = x.w;
    let L4 = y.x;
    let L6 = y.z;
    let L7 = y.w;
    let s = 0.3535533905932738;
    let gain = 1.0 + (-0.2875 - 0.05 * L4) * (0.7 + 0.3 * L6) - 0.235 * s * L4;
    let slope = 1.21 + 0.05 * (1.0 - L6 * L6) + (0.05 * s * L4 + 0.15 * L1 * s) * 0.875;
    let gamma = (1.75 - 0.45 * L7) * (1.0 + s * (0.3 * sqrt(L4) + 0.2 * L1));
    let saturation = pow(s * L4, 2.0);
    state.c0 = vec4<f32>(1.035, 1.6 - 0.2 * L7, 0.105, min(0.895, 0.4 + 0.15 * L7));
    state.c1 = vec4<f32>(1.0 + L6 * mix(0.8, 0.4, input.interior), mix(-0.0015 * L6, 0.0, input.interior), gain, gamma);
    state.c2 = vec4<f32>(slope, 0.85, 6.468, 0.962);
    state.c3 = vec4<f32>(
        1.0 + 0.015 * s * L4,
        0.5 + (0.5 + 0.3 * saturation) * L4,
        (0.1 + 0.1 * L3) * (1.0 - L4) + (1.0 - 0.6 * s * L4) * L4,
        exposure * 4.75,
    );
    state.c4 = vec4<f32>(3.0 - max(1.0, 2.0 * (1.0 - L3)), 1.0 - 0.25 * saturation, 1.0 - 0.5 * saturation, exposure);
}
