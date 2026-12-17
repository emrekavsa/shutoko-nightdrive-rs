struct PostUniform {
    texel_size: vec4<f32>, // xy = 1/w, 1/h, z = exposure, w = bloom_strength
    // PP Filter profili (src/pp-filter.js Uchimura-AgX), 8 x vec4:
    // 0 P,a,m,l | 1 c,b,gain,agx_mix | 2 agx_mix_exp,agx_slope,agx_power,agx_sat | 3 agx_sat_dep,exposure,gamma,contrast
    // 4 saturation,vignette,sepia,hue | 5 tint.rgb,transfer | 6 lumaSat,lumaThr,lumaMid,lumaInv | 7 bloom,sourceExposure,enabled,glareThr
    p: array<vec4<f32>, 8>,
    out_size: vec4<f32>,
    // GPU auto-exposure multipliers (src/pp-filter.js L158-174)
    gpu_tone_scale: vec4<f32>, // x = exposureScale, y = contrastScale, z = lumaSatScale, w = lumaThrScale
    gpu_flags: vec4<f32>,      // x = gammaScale, y = gammaOverride, z = curveDaylight, w = browserCurveOverrides
    // Lens & depth post-processing (accSSAO, SSLR, RainHaze, 12-tap Motion Blur)
    inv_view_proj: mat4x4<f32>,
    prev_view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,     // xyz = cam pos, w = near
    post_fx: vec4<f32>,        // x = rain, y = wet, z = speed_mps, w = fog_density
    fog_color: vec4<f32>,      // rgb = fog color, w = 0
    proj: mat4x4<f32>,         // kamera projeksiyonu (accSSAO görüş uzayı)
    inv_proj: mat4x4<f32>,
    view: mat4x4<f32>,         // kamera görünüm matrisi (SSLR)
    cam_world: mat4x4<f32>,    // kamera dünya matrisi (SSLR)
    sslr: vec4<f32>,           // x = road wet, y = road depth, z = road clock, w = 0
    sslr_origin: vec4<f32>,    // xy = RainPuddles pencere orijini
    haze_world: mat4x4<f32>,   // rain-haze.js nativeWorld
    haze: vec4<f32>,           // x yoğunluk, y mesafe katsayısı, zw = 40% hedef boyutu
    dark_post: vec4<f32>,      // ?dark: x = gece ağırlığı (0 = kapalı/gündüz)
    needle_seg: array<vec4<f32>, 4>, // ?dark ibre: uv a.xy, b.xy
    needle_w: array<vec4<f32>, 4>,   // x/y yarı genişlik (yükseklik birimi), z derinlik (m), w geçerli
};

struct ExposureState {
    st0: vec4<f32>,
    st1: vec4<f32>,
    cube_sensor: vec4<f32>,
    c0: vec4<f32>,
    c1: vec4<f32>,
    c2: vec4<f32>,
    c3: vec4<f32>,
    c4: vec4<f32>,
};

@group(0) @binding(0) var<uniform> post: PostUniform;
@group(0) @binding(1) var t_src: texture_2d<f32>;
@group(0) @binding(2) var s_lin: sampler;
@group(0) @binding(3) var t_bloom: texture_2d<f32>;
@group(0) @binding(4) var<storage, read> gpu_exp: ExposureState;
@group(0) @binding(5) var t_depth: texture_depth_multisampled_2d;
@group(1) @binding(0) var t_detail: texture_2d<f32>; // road-water.js puddles.dds (G kanalı)
@group(1) @binding(1) var s_detail: sampler;
@group(2) @binding(0) var t_haze_noise: texture_3d<f32>; // rain-haze-noise.bin 64^3
@group(2) @binding(1) var s_haze_noise: sampler;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_full(@builtin(vertex_index) vid: u32) -> VsOut {
    var p = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    var u = array<vec2<f32>, 3>(
        vec2<f32>(0.0, 1.0),
        vec2<f32>(2.0, 1.0),
        vec2<f32>(0.0, -1.0),
    );
    var out: VsOut;
    out.pos = vec4<f32>(p[vid], 0.0, 1.0);
    out.uv = u[vid];
    return out;
}

// csp-post.js CspBloomPass: CSP_SOURCE.downsample (13 tap) / upsample (9 tap tent), seviye 0 = sampleBright
const DOWN_OFF = array<vec2<f32>, 13>(
    vec2<f32>(-1.0, 1.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0),
    vec2<f32>(-2.0, 2.0), vec2<f32>(0.0, 2.0), vec2<f32>(2.0, 2.0), vec2<f32>(-2.0, 0.0), vec2<f32>(0.0, 0.0),
    vec2<f32>(2.0, 0.0), vec2<f32>(-2.0, -2.0), vec2<f32>(0.0, -2.0), vec2<f32>(2.0, -2.0));
const DOWN_W = array<f32, 13>(0.125, 0.125, 0.125, 0.125, 0.0555555, 0.0555555, 0.0555555, 0.0555555, 0.0555555, 0.0555555, 0.0555555, 0.0555555, 0.0555555);
const UP_OFF = array<vec2<f32>, 9>(
    vec2<f32>(-1.0, 1.0), vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 1.0),
    vec2<f32>(-1.0, 0.0), vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0),
    vec2<f32>(-1.0, -1.0), vec2<f32>(0.0, -1.0), vec2<f32>(1.0, -1.0));
const UP_W = array<f32, 9>(0.0625, 0.125, 0.0625, 0.125, 0.25, 0.125, 0.0625, 0.125, 0.0625);

fn sample_bright(uv: vec2<f32>) -> vec3<f32> {
    var v = textureSampleLevel(t_src, s_lin, clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).rgb;
    if (!(v.r >= 0.0) || !(v.g >= 0.0) || !(v.b >= 0.0)) { return vec3<f32>(0.0); }
    v = min(v, vec3<f32>(128.0));
    // csp-post.js CspBloomPass: GPU exposure (gpu_exp.c3.w) ve glare threshold (gpu_exp.c4.x)
    let e = select(post.p[7].y * (0.95 / 0.2), gpu_exp.c3.w, gpu_exp.c3.w > 0.001);
    let t = select(post.p[7].w, gpu_exp.c4.x, gpu_exp.c4.x > 0.001);
    let l = max(v.r, max(v.g, v.b)) * e;
    return v * (max(0.0, l - t) / max(l, 0.0001));
}

@fragment
fn fs_down_first(in: VsOut) -> @location(0) vec4<f32> {
    let pixel = 1.0 / vec2<f32>(textureDimensions(t_src));
    var sum = vec3<f32>(0.0);
    for (var k = 0; k < 13; k = k + 1) { sum += DOWN_W[k] * sample_bright(in.uv + DOWN_OFF[k] * pixel); }
    return vec4<f32>(sum, 1.0);
}

@fragment
fn fs_down(in: VsOut) -> @location(0) vec4<f32> {
    let pixel = 1.0 / vec2<f32>(textureDimensions(t_src));
    var sum = vec3<f32>(0.0);
    for (var k = 0; k < 13; k = k + 1) {
        var v = textureSampleLevel(t_src, s_lin, clamp(in.uv + DOWN_OFF[k] * pixel, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).rgb;
        if (!(v.r >= 0.0) || !(v.g >= 0.0) || !(v.b >= 0.0)) { v = vec3<f32>(0.0); }
        sum += DOWN_W[k] * min(v, vec3<f32>(128.0));
    }
    return vec4<f32>(sum, 1.0);
}

@fragment
fn fs_up(in: VsOut) -> @location(0) vec4<f32> {
    let pixel = 1.0 / vec2<f32>(textureDimensions(t_src));
    var sum = vec3<f32>(0.0);
    for (var k = 0; k < 9; k = k + 1) { sum += UP_W[k] * textureSampleLevel(t_src, s_lin, in.uv + UP_OFF[k] * pixel, 0.0).rgb; }
    return vec4<f32>(sum + textureSampleLevel(t_bloom, s_lin, in.uv, 0.0).rgb, 1.0);
}

fn aces_tonemap(x: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn to_display(x: vec3<f32>) -> vec3<f32> {
    return select(x * 12.92, 1.055 * pow(max(x, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4)) - 0.055, x >= vec3<f32>(0.0031308));
}

fn to_linear(x: vec3<f32>) -> vec3<f32> {
    return select(x / 12.92, pow(max((x + 0.055) / 1.055, vec3<f32>(0.0)), vec3<f32>(2.4)), x >= vec3<f32>(0.04045));
}

fn rotate_hue(c: vec3<f32>, angle: f32) -> vec3<f32> {
    let y = dot(c, vec3<f32>(0.299, 0.587, 0.114));
    let i = dot(c, vec3<f32>(0.596, -0.274, -0.322));
    let q = dot(c, vec3<f32>(0.211, -0.523, 0.312));
    let cs = cos(angle);
    let sn = sin(angle);
    let ir = i * cs - q * sn;
    let qr = i * sn + q * cs;
    return vec3<f32>(y + 0.956 * ir + 0.621 * qr, y - 0.272 * ir - 0.647 * qr, y - 1.106 * ir + 1.703 * qr);
}

fn agx_contrast(x: vec3<f32>) -> vec3<f32> {
    let x2 = x * x;
    let x4 = x2 * x2;
    return 15.5 * x4 * x2 - 40.14 * x4 * x + 31.96 * x4 - 6.868 * x2 * x + 0.4298 * x2 + 0.1191 * x - 0.00232;
}

fn agx(v_in: vec3<f32>) -> vec3<f32> {
    let m = mat3x3<f32>(
        vec3<f32>(0.842479062253094, 0.0784335999999992, 0.0792237451477643),
        vec3<f32>(0.0423282422610123, 0.878468636469772, 0.0791661274605434),
        vec3<f32>(0.0423756549057051, 0.0784336, 0.879142973793104),
    );
    var v = m * v_in;
    v = clamp(log2(max(v, vec3<f32>(1e-8))), vec3<f32>(-12.47393), vec3<f32>(4.026069));
    return agx_contrast((v + 12.47393) / 16.499999);
}

fn agx_output(v: vec3<f32>) -> vec3<f32> {
    let m = mat3x3<f32>(
        vec3<f32>(1.19687900512017, -0.0980208811401368, -0.0990297440797205),
        vec3<f32>(-0.0528968517574562, 1.15190312990417, -0.0989611768448433),
        vec3<f32>(-0.0529716355144438, -0.0980434501171241, 1.15107367264116),
    );
    return m * v;
}

struct CurveParams {
    P: f32, a: f32, m: f32, l: f32,
    c: f32, b: f32, gain: f32, agx_mix: f32,
    agx_mix_exp: f32, agx_slope: f32, agx_power: f32, agx_sat: f32,
    agx_sat_dep: f32,
};

fn uchimura_p(x: f32, q: CurveParams) -> f32 {
    let l0 = ((q.P - q.m) * q.l) / q.a;
    let S0 = q.m + l0;
    let S1 = q.m + q.a * l0;
    let C2 = (q.a * q.P) / (q.P - S1);
    let CP = -C2 / q.P;
    let w0 = 1.0 - smoothstep(0.0, q.m, x);
    let w2 = step(q.m + l0, x);
    let w1 = 1.0 - w0 - w2;
    let T = q.m * pow(abs(x / q.m), q.c) + q.b;
    let S = q.P - (q.P - S1) * exp(CP * (x - S0));
    let L = q.m + q.a * (x - q.m);
    return T * w0 + L * w1 + S * w2;
}

fn pure_curve_p(x_in: vec3<f32>, q: CurveParams) -> vec3<f32> {
    var x = pow(max(vec3<f32>(0.0), x_in * 1.075), vec3<f32>(1.025));
    let high = max(x.r, max(x.g, x.b));
    let low = min(x.r, min(x.g, x.b));
    let hsv_sat = select(0.0, (high - low) / high, high > 0.0);
    let luma = clamp(dot(x, vec3<f32>(0.2126, 0.7152, 0.0722)), 0.0, 1.0);
    var col = x;
    if (q.agx_mix != 0.0) {
        col = agx(x);
        col = pow(max(vec3<f32>(0.0), col * q.agx_slope), vec3<f32>(q.agx_power));
        col = agx_output(vec3<f32>(luma) + q.agx_sat * (col - vec3<f32>(luma)));
        col = mix(x, col, q.agx_mix * pow(luma, q.agx_mix_exp) * sqrt(max(0.0, 1.0 - q.agx_sat_dep * clamp(hsv_sat, 0.0, 1.0))));
    }
    x = col;
    x = x * q.gain;
    return vec3<f32>(uchimura_p(x.r, q), uchimura_p(x.g, q), uchimura_p(x.b, q));
}

fn pp_filter(src_in: vec3<f32>, uv: vec2<f32>) -> vec3<f32> {
    var q = CurveParams(
        post.p[0].x, post.p[0].y, post.p[0].z, post.p[0].w,
        post.p[1].x, post.p[1].y, post.p[1].z, post.p[1].w,
        post.p[2].x, post.p[2].y, post.p[2].z, post.p[2].w,
        post.p[3].x,
    );
    var exposure = post.p[3].y;
    var gamma = post.p[3].z;
    var contrast = post.p[3].w;
    var luma_sat = post.p[6].x;
    var luma_thr = post.p[6].y;
    var source_exposure = post.p[7].y;
    // src/pp-filter.js L112-124: GPU Compute Auto-Exposure katsayılarını canlı uygula
    if (gpu_exp.c3.w > 0.001) {
        let daylight = post.gpu_flags.z;
        if (post.gpu_flags.w < 0.5) {
            let c0 = mix(gpu_exp.c0, post.p[0], daylight);
            let c1 = mix(gpu_exp.c1.xyz, post.p[1].xyz, daylight);
            let c2 = mix(gpu_exp.c2, vec4<f32>(post.p[2].y, post.p[1].w, post.p[2].z, post.p[2].w), daylight);
            q.P = c0.x; q.a = c0.y; q.m = c0.z; q.l = c0.w;
            q.c = c1.x; q.b = c1.y; q.gain = c1.z;
            q.agx_slope = c2.x; q.agx_mix = c2.y; q.agx_power = c2.z; q.agx_sat = c2.w;
        }
        gamma = select(gpu_exp.c1.w * post.gpu_flags.x, post.gpu_flags.y, post.gpu_flags.y > 0.0);
        exposure = gpu_exp.c3.w * post.gpu_tone_scale.x;
        contrast = gpu_exp.c3.x * post.gpu_tone_scale.y;
        luma_sat = gpu_exp.c3.y * post.gpu_tone_scale.z;
        luma_thr = gpu_exp.c3.z * post.gpu_tone_scale.w;
        source_exposure = gpu_exp.c4.w;
    }
    let saturation = post.p[4].x; let vignette = post.p[4].y; let sepia = post.p[4].z; let hue = post.p[4].w;
    let tint = post.p[5].xyz; let transfer = post.p[5].w;
    let luma_mid = post.p[6].z; let luma_inv = post.p[6].w;
    // CSP pp_final: doğrusal -> sRGB çalışma uzayı, Pure eğrisi, pow(1/gamma). Swapchain sRGB olduğundan sonda doğrusala dönülür.
    let working = to_display(max(src_in, vec3<f32>(0.0)) * (exposure / max(source_exposure, 0.001))) * source_exposure;
    var color = pow(max(pure_curve_p(working, q), vec3<f32>(0.0)), vec3<f32>(1.0 / gamma));
    let l = dot(color, vec3<f32>(0.2126, 0.7152, 0.0722));
    let mid = clamp(luma_mid, 0.0, 1.0);
    let half_w = max(0.001, luma_thr * 0.5);
    var mask = smoothstep(max(0.0, mid - half_w), min(1.0, mid + half_w), l);
    if (luma_inv > 0.5) { mask = 1.0 - mask; }
    let sat = mix(1.0, luma_sat, mask);
    color = mix(vec3<f32>(l), color, sat);
    color = (color - 0.5) * contrast + 0.5;
    color = to_linear(max(color, vec3<f32>(0.0)));
    let luma2 = dot(color, vec3<f32>(0.2126, 0.7152, 0.0722));
    color = mix(vec3<f32>(luma2), color, saturation);
    if (hue != 0.0) {
        color = rotate_hue(color, hue);
    }
    color = color * tint;
    if (sepia != 0.0) {
        let sepia_color = vec3<f32>(
            dot(color, vec3<f32>(0.393, 0.769, 0.189)),
            dot(color, vec3<f32>(0.349, 0.686, 0.168)),
            dot(color, vec3<f32>(0.272, 0.534, 0.131)),
        );
        color = mix(color, sepia_color, clamp(sepia, 0.0, 1.0));
    }
    if (transfer != 1.0) {
        color = pow(max(color, vec3<f32>(0.0)), vec3<f32>(1.0 / transfer));
    }
    var out_color = max(vec3<f32>(0.0), color);
    if (vignette != 0.0) {
        let edge = 1.0 - 16.0 * uv.x * (1.0 - uv.x) * uv.y * (1.0 - uv.y);
        out_color = out_color * (1.0 - vignette * edge);
    }
    return out_color;
}

fn reconstruct_world(uv: vec2<f32>, z: f32) -> vec3<f32> {
    let ndc = vec4<f32>(uv.x * 2.0 - 1.0, (1.0 - uv.y) * 2.0 - 1.0, z, 1.0);
    let wp = post.inv_view_proj * ndc;
    return wp.xyz / max(abs(wp.w), 1e-6);
}

fn linear_depth_at(px: vec2<i32>) -> f32 {
    let dims = vec2<i32>(textureDimensions(t_depth));
    let c = clamp(px, vec2<i32>(0), dims - vec2<i32>(1));
    let z = textureLoad(t_depth, c, 0);
    if (z >= 0.99999) { return 1800.0; }
    let near = max(post.camera_pos.w, 0.02);
    let far = 1800.0;
    return (near * far) / max(far - z * (far - near), 1e-5);
}

// ---- webgpu/ssao.js (accSSAO) satır satır port: ao (yarı çöz.) -> blur H -> blur V -> uygula ----
const SSAO_SAMPLES: i32 = 16;            // quality "high"
const SSAO_RADIUS: f32 = 0.5;
const SSAO_RANGE: f32 = 1.5;
const SSAO_FADE_BASE: f32 = 1.5;
const SSAO_FADE_SCALE: f32 = 0.02;
const SSAO_BLUR_STEP: f32 = 3.7;
const SSAO_DEPTH_WEIGHT: f32 = 10.0;
const SSAO_GOLDEN_ANGLE: f32 = 2.399963229728653; // PI * (3 - sqrt(5))
const SSAO_BLUR_WEIGHTS = array<f32, 9>(
    0.037736889, 0.0758522227, 0.124893941, 0.168455496, 0.186122894,
    0.168455496, 0.124893941, 0.0758522227, 0.037736889);

fn ssao_depth_at(uv: vec2<f32>) -> f32 {
    let size = vec2<i32>(textureDimensions(t_depth));
    let c = min(vec2<i32>(clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0)) * vec2<f32>(size)), size - vec2<i32>(1));
    var d = textureLoad(t_depth, c, 0);
    for (var i = 1; i < 4; i = i + 1) { d = min(d, textureLoad(t_depth, c, i)); }
    return d;
}

fn ssao_view_pos(uv: vec2<f32>, depth: f32) -> vec3<f32> {
    let clip = vec4<f32>(uv.x * 2.0 - 1.0, (1.0 - uv.y) * 2.0 - 1.0, depth, 1.0);
    let v = post.inv_proj * clip;
    return v.xyz / v.w;
}

// Yarı çözünürlük (960x540) view-position önbelleği: 4x MSAA depth çözümünü ve inv_proj çarpımını
// piksel başına 21 kez yerine 1 kez yapar (93M MSAA load -> 2M, görsel %100 aynı).
@fragment
fn fs_ssao_depth(in: VsOut) -> @location(0) vec4<f32> {
    let d = ssao_depth_at(in.uv);
    if (d < 1.0) {
        return vec4<f32>(ssao_view_pos(in.uv, d), 1.0);
    }
    return vec4<f32>(0.0, 0.0, -1800.0, 0.0);
}

fn ssao_vp_at(uv: vec2<f32>) -> vec4<f32> {
    let size = vec2<i32>(textureDimensions(t_bloom));
    let c = clamp(vec2<i32>(uv * vec2<f32>(size)), vec2<i32>(0), size - vec2<i32>(1));
    return textureLoad(t_bloom, c, 0);
}

fn ssao_normal_at(uv: vec2<f32>, center: vec3<f32>) -> vec3<f32> {
    let texel = vec2<f32>(1.0) / vec2<f32>(textureDimensions(t_bloom));
    let left = ssao_vp_at(uv - vec2<f32>(texel.x, 0.0)).xyz;
    let right = ssao_vp_at(uv + vec2<f32>(texel.x, 0.0)).xyz;
    let down = ssao_vp_at(uv + vec2<f32>(0.0, texel.y)).xyz;
    let up = ssao_vp_at(uv - vec2<f32>(0.0, texel.y)).xyz;
    let dx = select(center - left, right - center, abs(right.z - center.z) < abs(center.z - left.z));
    let dy = select(center - down, up - center, abs(up.z - center.z) < abs(center.z - down.z));
    let valid = dot(dx, dx) > 1e-12 && dot(dy, dy) > 1e-12;
    var normal = select(vec3<f32>(0.0, 0.0, 1.0), normalize(cross(dx, dy)), valid);
    let facing = dot(normal, normalize(-center));
    if (facing < 0.0) { normal = -normal; }
    return normal;
}

@fragment
fn fs_ssao(in: VsOut) -> @location(0) vec4<f32> {
    let uv = in.uv;
    let center_vp = ssao_vp_at(uv);
    var output = vec4<f32>(1.0, 0.0, 0.0, 1.0);
    if (center_vp.w > 0.5) {
        let position = center_vp.xyz;
        let normal = ssao_normal_at(uv, position);
        let distance = -position.z;
        let scale = (2.0 - abs(normal.z)) * SSAO_RADIUS;
        let fade = clamp(SSAO_FADE_BASE - distance * SSAO_FADE_SCALE, 0.0, 1.0);
        var occlusion = 0.0;
        let up = select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 0.0, 1.0), abs(normal.z) < 0.999);
        let tangent = normalize(cross(up, normal));
        let bitangent = cross(normal, tangent);
        for (var i = 0; i < SSAO_SAMPLES; i = i + 1) {
            let radius = sqrt((f32(i) + 0.5) / f32(SSAO_SAMPLES));
            let angle = f32(i) * SSAO_GOLDEN_ANGLE;
            let kx = cos(angle) * radius;
            let ky = sin(angle) * radius;
            let kz = sqrt(max(0.0, 1.0 - radius * radius));
            let direction = normalize(tangent * kx + bitangent * ky + normal * kz);
            // accSSAO hemisferi 2 * scale'de izdüşürür.
            let sample_pos = position + direction * (scale * 2.0);
            let clip = post.proj * vec4<f32>(sample_pos, 1.0);
            if (clip.w > 0.0) {
                let ndc = clip.xy / clip.w;
                let sample_uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
                if (sample_uv.x >= 0.0 && sample_uv.x <= 1.0 && sample_uv.y >= 0.0 && sample_uv.y <= 1.0) {
                    let sample_vp = ssao_vp_at(sample_uv);
                    if (sample_vp.w > 0.5) {
                        let sample_view = sample_vp.xyz;
                        let difference = distance - (-sample_view.z);
                        let sample_dir = normalize(sample_view - position);
                        let bias = scale * (0.1 - dot(sample_dir, normal) * 0.2);
                        if (difference > bias && difference < scale * SSAO_RANGE) {
                            occlusion += fade;
                        }
                    }
                }
            }
        }
        let visibility = clamp(1.0 - occlusion / f32(SSAO_SAMPLES), 0.0, 1.0);
        output = vec4<f32>(visibility, normal);
    }
    return output;
}

fn ssao_blur(uv: vec2<f32>, dir: vec2<f32>) -> vec4<f32> {
    let center = textureSampleLevel(t_src, s_lin, uv, 0.0);
    let center_normal = normalize(vec3<f32>(center.y, center.z, center.w));
    let center_depth = -ssao_vp_at(uv).z;
    var sum = 0.0;
    var total = 0.0;
    for (var i = 0; i < 9; i = i + 1) {
        let tap_uv = clamp(uv + dir * f32(i - 4), vec2<f32>(0.0), vec2<f32>(1.0));
        let tap = textureSampleLevel(t_src, s_lin, tap_uv, 0.0);
        let tap_depth = -ssao_vp_at(tap_uv).z;
        let depth_weight = 1.0 / (1.0 + abs(tap_depth - center_depth) * SSAO_DEPTH_WEIGHT);
        let normal_weight = clamp(dot(center_normal, normalize(vec3<f32>(tap.y, tap.z, tap.w))), 0.0, 1.0);
        let weight = normal_weight * depth_weight * SSAO_BLUR_WEIGHTS[i];
        sum += tap.x * weight;
        total += weight;
    }
    let average = select(center.x, sum / max(total, 1e-5), total > 0.0);
    return vec4<f32>(clamp(average, 0.0, 1.0), center_normal);
}

@fragment
fn fs_ssao_blur_h(in: VsOut) -> @location(0) vec4<f32> {
    return ssao_blur(in.uv, vec2<f32>(SSAO_BLUR_STEP / f32(textureDimensions(t_src).x), 0.0));
}

@fragment
fn fs_ssao_blur_v(in: VsOut) -> @location(0) vec4<f32> {
    return ssao_blur(in.uv, vec2<f32>(0.0, SSAO_BLUR_STEP / f32(textureDimensions(t_src).y)));
}

// composite: referans WebGPU'da ssao.pass.frames === 0 olduğu için HDR kaynağı karartmadan aktarılır
@fragment
fn fs_ssao_apply(in: VsOut) -> @location(0) vec4<f32> {
    return textureSampleLevel(t_src, s_lin, in.uv, 0.0);
}

// ---- webgpu/sslr.js (accSSLR) satır satır port: trace (yarı çöz.) -> sample -> blur H -> blur V -> composite ----
const SSLR_MAX_STEPS: i32 = 24;       // quality "high"
const SSLR_EARLY_OUT: f32 = 0.002;
const SSLR_EDGE_K: f32 = 0.05;
const SSLR_GROWTH: f32 = 1.4;
const SSLR_MAX_DISTANCE: f32 = 60.0;
const SSLR_THICKNESS: f32 = 0.05;
const SSLR_STRENGTH: f32 = 0.6;
const SSLR_FRESNEL0: f32 = 0.02;
const SSLR_BLUR_RADIUS: f32 = 1.0;

fn sslr_world_pos(uv: vec2<f32>, depth: f32) -> vec3<f32> {
    return (post.cam_world * vec4<f32>(ssao_view_pos(uv, depth), 1.0)).xyz;
}

fn sslr_depth_sample(uv: vec2<f32>) -> f32 {
    let size = vec2<i32>(textureDimensions(t_depth));
    let c = min(vec2<i32>(clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0)) * vec2<f32>(size)), size - vec2<i32>(1));
    return textureLoad(t_depth, c, 0);
}

fn sslr_normal_at(uv: vec2<f32>, center_depth: f32) -> vec3<f32> {
    let texel = vec2<f32>(1.0) / vec2<f32>(textureDimensions(t_depth));
    let left_uv = uv - vec2<f32>(texel.x, 0.0);
    let right_uv = uv + vec2<f32>(texel.x, 0.0);
    let up_uv = uv - vec2<f32>(0.0, texel.y);
    let down_uv = uv + vec2<f32>(0.0, texel.y);
    let center = sslr_world_pos(uv, center_depth);
    let left = sslr_world_pos(left_uv, ssao_depth_at(left_uv));
    let right = sslr_world_pos(right_uv, ssao_depth_at(right_uv));
    let down = sslr_world_pos(down_uv, ssao_depth_at(down_uv));
    let up = sslr_world_pos(up_uv, ssao_depth_at(up_uv));
    let dx = select(center - left, right - center, abs(right.z - center.z) < abs(center.z - left.z));
    let dy = select(center - down, up - center, abs(up.z - center.z) < abs(center.z - down.z));
    let valid = dot(dx, dx) > 1e-12 && dot(dy, dy) > 1e-12;
    var normal = select(vec3<f32>(0.0, 1.0, 0.0), normalize(cross(dx, dy)), valid);
    let facing = dot(normal, normalize(post.camera_pos.xyz - center));
    if (facing < 0.0) { normal = -normal; }
    return normal;
}

// pool + runoff (road-water.js), yeniden kurulan dünya konumundan
fn sslr_wet_mask(world: vec3<f32>, normal: vec3<f32>) -> f32 {
    let native = post.sslr_origin.xy - world.xz;
    let basin = sin(dot(native, vec2<f32>(0.29, 0.12))) * 0.52
        + sin(dot(native, vec2<f32>(-0.16, 0.37))) * 0.31
        + sin(dot(native, vec2<f32>(0.62, -0.41))) * 0.17;
    let flatness = smoothstep(0.986, 0.999, abs(normal.y));
    let pool = smoothstep(0.36, 0.81, basin) * flatness * post.sslr.y;
    let down = normal.xz / max(length(normal.xz), 0.04);
    let channels = vec2<f32>(
        dot(native, vec2<f32>(-down.y, down.x)) * 1.75,
        dot(native, down) * 0.08 + post.sslr.z * 0.16);
    let runoff = textureSampleLevel(t_detail, s_detail, channels, 0.0).g * (1.0 - flatness) * post.sslr.x;
    return clamp(pool + runoff, 0.0, 1.0);
}

@fragment
fn fs_sslr_trace(in: VsOut) -> @location(0) vec4<f32> {
    let uv = in.uv;
    let scene_depth = ssao_depth_at(uv);
    var result = vec4<f32>(uv, 0.0, 0.0);
    if (scene_depth < 1.0 && post.sslr.x > SSLR_EARLY_OUT) {
        let world = sslr_world_pos(uv, scene_depth);
        let normal = sslr_normal_at(uv, scene_depth);
        let wet = sslr_wet_mask(world, normal);
        let view_dir = normalize(world - post.camera_pos.xyz);
        let ndotv = clamp(dot(normal, -view_dir), 0.0, 1.0);
        let fresnel = SSLR_FRESNEL0 + (1.0 - SSLR_FRESNEL0) * pow(1.0 - ndotv, 5.0);
        if (wet * fresnel > SSLR_EARLY_OUT) {
            let reflect_world = normalize(reflect(view_dir, normal));
            let origin = ssao_view_pos(uv, scene_depth);
            let reflect_view = normalize((post.view * vec4<f32>(reflect_world, 0.0)).xyz);
            if (reflect_view.z < 0.0) {
                let distance = length(origin);
                let dk0 = pow(clamp(distance / 4.0 - 1.0, 0.0, 1.0), 4.0);
                var step_length = mix(0.1, 0.2, dk0);
                step_length = min(step_length, distance / 200.0);
                step_length = max(step_length, distance / 100.0 - 1.0);
                step_length = max(step_length, 0.01);
                let max_trace = min(SSLR_MAX_DISTANCE, max(8.0, distance * 1.5));
                let jitter = fract(fract(dot(in.pos.xy, vec2<f32>(0.06711056, 0.00583715))) * 52.9829189);
                var travelled = step_length * (jitter * 0.5 + 0.25);
                for (var i = 0; i < SSLR_MAX_STEPS; i = i + 1) {
                    if (travelled > max_trace) { break; }
                    travelled += step_length;
                    step_length *= SSLR_GROWTH;
                    if (travelled > max_trace) { break; }
                    let ray = origin + reflect_view * travelled;
                    let clip = post.proj * vec4<f32>(ray, 1.0);
                    if (clip.w <= 0.0) { break; }
                    let ndc = clip.xy / clip.w;
                    let hit_uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
                    if (hit_uv.x < 0.0 || hit_uv.x > 1.0 || hit_uv.y < 0.0 || hit_uv.y > 1.0) { break; }
                    let ray_depth = sslr_depth_sample(hit_uv);
                    if (ray_depth < 1.0) {
                        let surface = ssao_view_pos(hit_uv, ray_depth);
                        let delta = surface.z - ray.z;
                        if (delta > 0.0) {
                            let thickness = min(max(SSLR_THICKNESS, step_length * 0.2), 1.0);
                            if (delta < thickness) {
                                let surface_world = sslr_world_pos(hit_uv, ray_depth);
                                let surface_normal = sslr_normal_at(hit_uv, ray_depth);
                                // ray görüş uzayında; dünya uzayına çevrilip karşılaştırılır (referansta da surfaceWorld - ray)
                                let miss = length(surface_world - ray);
                                let threshold = max(distance / mix(100.0, 10.0, dk0), 1e-3);
                                let q_dist = 1.0 - clamp(miss / threshold - 1.0, 0.0, 1.0);
                                let facing = clamp(dot(surface_normal, -reflect_world), 0.0, 1.0);
                                let edge = clamp((min(hit_uv.x, 1.0 - hit_uv.x) + SSLR_EDGE_K) / SSLR_EDGE_K, 0.0, 1.0)
                                    * clamp((min(hit_uv.y, 1.0 - hit_uv.y) + SSLR_EDGE_K) / SSLR_EDGE_K, 0.0, 1.0);
                                let fade = clamp(2.0 - miss / max(min(distance * 2.0, 200.0), 1e-3), 0.0, 1.0);
                                let dk1 = pow(clamp(distance - 1.0, 0.0, 1.0), 4.0);
                                let ray_length = clamp(travelled / mix(0.3, 10.0, dk1), 0.0, 1.0);
                                let quality = clamp(q_dist * edge * fade * (facing * 2.0), 0.0, 1.0);
                                result = vec4<f32>(hit_uv, ray_length, quality);
                            }
                            break;
                        }
                    }
                }
            }
        }
    }
    return result;
}

// t_src = trace, t_bloom = HDR sahne
@fragment
fn fs_sslr_sample(in: VsOut) -> @location(0) vec4<f32> {
    let trace = textureSampleLevel(t_src, s_lin, in.uv, 0.0);
    let hit_uv = clamp(trace.xy, vec2<f32>(0.0), vec2<f32>(1.0));
    let color = textureSampleLevel(t_bloom, s_lin, hit_uv, 0.0).rgb;
    let safe = select(vec3<f32>(0.0), color, color.x >= 0.0 && color.y >= 0.0 && color.z >= 0.0);
    return vec4<f32>(safe, trace.w);
}

const SSLR_TAP_OFFSETS = array<f32, 5>(-3.294214972162989, -1.4073334000459303, 0.0, 1.4073334000459303, 3.294214972162989);
const SSLR_TAP_WEIGHTS = array<f32, 5>(0.09391279592526003, 0.30400535971715614, 0.20416368871516755, 0.30400535971715614, 0.09391279592526003);

fn sslr_blur(uv: vec2<f32>, dir: vec2<f32>) -> vec4<f32> {
    let center_depth = sslr_depth_sample(uv);
    var sum = vec3<f32>(0.0);
    var quality = 0.0;
    var total = 0.0;
    for (var i = 0; i < 5; i = i + 1) {
        let tap_uv = clamp(uv + dir * SSLR_TAP_OFFSETS[i], vec2<f32>(0.0), vec2<f32>(1.0));
        let tap = textureSampleLevel(t_src, s_lin, tap_uv, 0.0);
        let tap_depth = sslr_depth_sample(tap_uv);
        let depth_weight = 1.0 / (1.0 + abs(tap_depth - center_depth) / max(center_depth, 1e-5) * 90.0);
        let w = depth_weight * SSLR_TAP_WEIGHTS[i];
        sum += tap.rgb * w;
        quality += tap.a * w;
        total += w;
    }
    let inverse = 1.0 / max(total, 1e-5);
    return vec4<f32>(sum * inverse, quality * inverse);
}

@fragment
fn fs_sslr_blur_h(in: VsOut) -> @location(0) vec4<f32> {
    return sslr_blur(in.uv, vec2<f32>(SSLR_BLUR_RADIUS / f32(textureDimensions(t_src).x), 0.0));
}

@fragment
fn fs_sslr_blur_v(in: VsOut) -> @location(0) vec4<f32> {
    return sslr_blur(in.uv, vec2<f32>(0.0, SSLR_BLUR_RADIUS / f32(textureDimensions(t_src).y)));
}

// t_src = HDR sahne, t_bloom = bulanık yansıma; yalnız ekleme (analitik speküler çıkarılmaz)
@fragment
fn fs_sslr_composite(in: VsOut) -> @location(0) vec4<f32> {
    let uv = in.uv;
    let source = textureSampleLevel(t_src, s_lin, uv, 0.0);
    let scene_depth = ssao_depth_at(uv);
    var output = source;
    if (scene_depth < 1.0 && post.sslr.x > SSLR_EARLY_OUT) {
        let world = sslr_world_pos(uv, scene_depth);
        let normal = sslr_normal_at(uv, scene_depth);
        let wet = sslr_wet_mask(world, normal);
        let view_dir = normalize(world - post.camera_pos.xyz);
        let ndotv = clamp(dot(normal, -view_dir), 0.0, 1.0);
        let fresnel = SSLR_FRESNEL0 + (1.0 - SSLR_FRESNEL0) * pow(1.0 - ndotv, 5.0);
        let mask = fresnel * wet;
        if (mask > SSLR_EARLY_OUT) {
            let blurred = textureSampleLevel(t_bloom, s_lin, uv, 0.0);
            let color = blurred.rgb;
            let safe = select(vec3<f32>(0.0), color, color.x >= 0.0 && color.y >= 0.0 && color.z >= 0.0);
            let quality = clamp(blurred.a, 0.0, 1.0);
            output = vec4<f32>(source.rgb + safe * mask * quality * SSLR_STRENGTH, source.a);
        }
    }
    return output;
}

// ---- webgpu/rain-haze.js (CSP rain haze) satır satır port: 40% çözünürlükte integral -> 16 tap blur + alfa karışımı ----
const HAZE_BLUR = array<vec2<f32>, 16>(
    vec2<f32>(0.8954767, -0.1575644), vec2<f32>(0.4352259, -0.4984821), vec2<f32>(0.7695779, 0.3616731), vec2<f32>(0.1323851, 0.0497573),
    vec2<f32>(0.2105618, 0.9109722), vec2<f32>(0.2277734, 0.4944786), vec2<f32>(-0.380273, 0.1147139), vec2<f32>(-0.1111894, -0.2835931),
    vec2<f32>(-0.2282531, 0.5713289), vec2<f32>(-0.5346423, -0.2667225), vec2<f32>(-0.5894181, -0.762647), vec2<f32>(-0.2105553, -0.9640824),
    vec2<f32>(-0.6383594, 0.4755866), vec2<f32>(-0.9285333, 0.1501847), vec2<f32>(0.3938299, -0.9144654), vec2<f32>(-0.9361477, -0.3214122));

@fragment
fn fs_haze_integrate(in: VsOut) -> @location(0) vec4<f32> {
    let uv = in.pos.xy / post.haze.zw;
    let texel = vec2<i32>(uv * vec2<f32>(textureDimensions(t_depth)));
    var z = 1.0;
    for (var i = 0; i < 4; i = i + 1) { z = min(z, textureLoad(t_depth, texel, i)); }
    let point = post.inv_proj * vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, z, 1.0);
    let view = point.xyz / point.w;
    let depth = -view.z;
    var density = 0.0;
    if (z < 1.0 && depth > 10.0 && depth < 2000.0) {
        let noise_texel = vec2<f32>(vec2<u32>(in.pos.xy) % vec2<u32>(32u));
        let jitter = 0.5 + (fract(dot(noise_texel, vec2<f32>(0.754878, 0.56984))) - 0.5) * 0.45;
        var transmittance = 1.0;
        for (var i = 1; i < 10; i = i + 1) {
            let p = (post.haze_world * vec4<f32>(view * (1.0 - (f32(i) + jitter) * 0.1), 1.0)).xyz;
            let n = textureSampleLevel(t_haze_noise, s_haze_noise, p * (vec3<f32>(0.075) / vec3<f32>(100.0, 200.0, 100.0)), 0.0).r;
            transmittance *= 1.0 - n * n * n;
        }
        density = post.haze.x * clamp((1.0 - transmittance) * 2.5 - 1.5, 0.0, 1.0)
            * clamp(depth / 10.0 - 1.0, 0.0, 1.0) * clamp(2.0 - depth / 1000.0, 0.0, 1.0)
            * (1.0 - 1.0 / (1.0 + depth * post.haze.y));
    }
    return vec4<f32>(density, 0.0, 0.0, 1.0);
}

// t_src = haze yoğunluk hedefi; alfa karışımla HDR sahneye (quad 10 m düzleminde: daha yakın piksellerde çizilmez)
@fragment
fn fs_haze_apply(in: VsOut) -> @location(0) vec4<f32> {
    let full = vec2<f32>(textureDimensions(t_depth));
    let scene_z = ssao_depth_at(in.uv);
    let clip10 = post.proj * vec4<f32>(0.0, 0.0, -10.0, 1.0);
    if (scene_z < clip10.z / clip10.w) { discard; }
    let blur = vec2<f32>(8.0) / full;
    var total = vec2<f32>(0.0);
    for (var i = 0; i < 16; i = i + 1) {
        let uv = in.uv + HAZE_BLUR[i] * blur;
        let inside = step(0.0, min(uv.x, uv.y)) * step(max(uv.x, uv.y), 1.0);
        let value = textureSampleLevel(t_src, s_lin, uv, 0.0).r * inside;
        total += vec2<f32>(value, 1.0) * (value + 0.1);
    }
    return vec4<f32>(post.fog_color.rgb, pow(max(total.x / total.y, 0.0), 2.5));
}

@fragment
fn fs_composite(in: VsOut) -> @location(0) vec4<f32> {
    var hdr = textureSample(t_src, s_lin, in.uv).rgb;
    if (post.p[7].z > 0.5) {
        let bloom = select(vec3<f32>(0.0), vec3<f32>(1.0), post.p[7].x > 0.0001);
        var hdr_bloom = hdr;
        // ?dark küme kapısı: dark_post = [gece, küme uv.x, uv.y, yarıçap (yükseklik birimi)]
        let aspect = post.out_size.x / max(post.out_size.y, 1.0);
        let dcl = length((in.uv - post.dark_post.yz) * vec2<f32>(aspect, 1.0));
        let gate = post.dark_post.x * (1.0 - smoothstep(0.75 * post.dark_post.w, 1.1 * post.dark_post.w, dcl));
        if (post.p[7].x > 0.0001) {
            let bloom_tex = textureSample(t_bloom, s_lin, in.uv).rgb;
            // Küme içinde geniş bloom kısılır (referansta rakamlar/ibre çevresi kahverengi sis yok); hale aşağıda ayrı.
            hdr_bloom = hdr + bloom_tex * (bloom * post.p[7].x) * (1.0 - 0.8 * gate);
        }
        // Analitik ibre halesi artık main-pass içinde donanım MSAA derinlik testiyle çiziliyor (4x MSAA depth store yok).
        return vec4<f32>(pp_filter(hdr_bloom, in.uv), 1.0);
    }
    var bloom = vec3<f32>(0.0);
    if (post.texel_size.w > 0.0001) {
        bloom = textureSample(t_bloom, s_lin, in.uv).rgb;
    }
    let combined = (hdr + bloom * post.texel_size.w) * post.texel_size.z;
    return vec4<f32>(aces_tonemap(combined), 1.0);
}

// 1-to-1 port of src/webgpu/lens-post.js (12-tap camera velocity motion blur,
// skips cockpit < 1.8m, 0 cost when stationary). scene.js L295: taps 12,
// shutter .3, strength .45; lens-post.js: MAX_PIXELS 24, band .33–.67.
// Wired between composite and FXAA (lens-stack.js order); the CPU gate skips
// the pass when quality-disabled or stationary, the shader early-outs below.
@fragment
fn fs_motion_blur(in: VsOut) -> @location(0) vec4<f32> {
    let center = textureSampleLevel(t_src, s_lin, in.uv, 0.0);
    let speed = post.post_fx.z;
    if (speed < 2.0) {
        return center;
    }
    let dims = vec2<i32>(textureDimensions(t_depth));
    let px = clamp(vec2<i32>(in.pos.xy), vec2<i32>(0), dims - vec2<i32>(1));
    let z = textureLoad(t_depth, px, 0);
    // lens-post.js: depth >= 1 (gökyüzü) → motion 0 → erken çıkış; gökyüzü keskin kalır.
    if (z >= 1.0) {
        return center;
    }
    let lin_d = linear_depth_at(px);
    // Keep cockpit interior (steering wheel, gauges, mirrors) razor sharp
    if (lin_d < 1.8) {
        return center;
    }
    let wp = reconstruct_world(in.uv, z);
    let prev_clip = post.prev_view_proj * vec4<f32>(wp, 1.0);
    if (prev_clip.w <= 1e-5) {
        return center;
    }
    let prev_ndc = prev_clip.xy / prev_clip.w;
    let prev_uv = vec2<f32>(prev_ndc.x * 0.5 + 0.5, 0.5 - prev_ndc.y * 0.5);
    // Shutter yalnızca vektöre uygulanır (lens-post.js L129); güç son karışımda.
    var vel = (prev_uv - in.uv) * 0.30; // shutter 0.3 (scene.js L295)
    let max_uv = 24.0 / f32(max(dims.x, 1)); // LENS_MAX_PIXELS 24
    let vlen = length(vel);
    if (vlen < 0.0004) {
        return center;
    }
    if (vlen > max_uv) {
        vel *= max_uv / vlen;
    }
    let vlen_c = length(vel);
    var acc = center.rgb;
    var wsum = 1.0;
    for (var i = 0; i < 12; i = i + 1) {
        let t = (f32(i) + 0.5) / 12.0 - 0.5;
        let suv = clamp(in.uv + vel * t, vec2<f32>(0.001), vec2<f32>(0.999));
        let spx = clamp(vec2<i32>(suv * vec2<f32>(dims)), vec2<i32>(0), dims - vec2<i32>(1));
        let sd = linear_depth_at(spx);
        // accMotionBlur_ps göreli derinlik bandı: |zTap - zC| / max(zC, zTap),
        // ağırlık = clamp(1 - (r - .33) / (.67 - .33)) (lens-post.js L42, L150-155)
        let ratio = abs(sd - lin_d) / max(max(lin_d, sd), 0.00001);
        var w = clamp(1.0 - (ratio - 0.33) / max(0.67 - 0.33, 0.00001), 0.0, 1.0);
        if (w > 0.0) {
            // Musluk hareket yönü merkezle uyuşmuyorsa düşür (lens-post.js L157-160)
            let tzw = textureLoad(t_depth, spx, 0);
            let twp = reconstruct_world(suv, tzw);
            let tprev = post.prev_view_proj * vec4<f32>(twp, 1.0);
            if (tprev.w > 1e-5) {
                let tprev_uv = vec2<f32>(tprev.x / tprev.w * 0.5 + 0.5, 0.5 - tprev.y / tprev.w * 0.5);
                let tm = (tprev_uv - suv) * 0.30;
                let prod = max(vlen_c * length(tm), 0.000001);
                w *= clamp(dot(vel, tm) / prod, 0.0, 1.0);
            } else {
                w = 0.0;
            }
        }
        if (w > 0.0) {
            acc += textureSampleLevel(t_src, s_lin, suv, 0.0).rgb * w;
            wsum += w;
        }
    }
    let blurred = acc / max(wsum, 0.000001);
    // lens-post.js NaN koruması: bozuk kanal merkez değere düşer.
    var bl = blurred;
    if (!(bl.r == bl.r)) { bl.r = center.r; }
    if (!(bl.g == bl.g)) { bl.g = center.g; }
    if (!(bl.b == bl.b)) { bl.b = center.b; }
    return vec4<f32>(mix(center.rgb, bl, 0.45), 1.0); // strength .45 (scene.js L295)
}

// webgpu/fxaa.js — FXAA 3.11 quality (high: 3 tap, 8 adım), 1080p lineer ara tampon -> ekran
fn fx_luma(uv: vec2<f32>) -> f32 {
    return dot(textureSampleLevel(t_src, s_lin, clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).rgb, vec3<f32>(0.299, 0.587, 0.114));
}

@fragment
fn fs_fxaa(in: VsOut) -> @location(0) vec4<f32> {
    if (post.out_size.z < 0.5) { return vec4<f32>(sqrt(max(textureSampleLevel(t_src, s_lin, in.uv, 0.0).rgb, vec3<f32>(0.0))), 1.0); }
    let texel = 1.0 / vec2<f32>(textureDimensions(t_src));
    let uv = in.uv;
    let center = textureSampleLevel(t_src, s_lin, clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0);
    let lumaM = dot(center.rgb, vec3<f32>(0.299, 0.587, 0.114));
    let lumaN = fx_luma(uv + vec2<f32>(0.0, texel.y));
    let lumaE = fx_luma(uv + vec2<f32>(texel.x, 0.0));
    let lumaS = fx_luma(uv + vec2<f32>(0.0, -texel.y));
    let lumaW = fx_luma(uv + vec2<f32>(-texel.x, 0.0));
    let rangeMax = max(max(lumaN, lumaE), max(max(lumaS, lumaW), lumaM));
    let rangeMin = min(min(lumaN, lumaE), min(min(lumaS, lumaW), lumaM));
    let range = rangeMax - rangeMin;
    let threshold = max(0.0312, rangeMax * 0.125);
    if (range < threshold) { return vec4<f32>(sqrt(max(center.rgb, vec3<f32>(0.0))), 1.0); }

    let nw = fx_luma(uv + vec2<f32>(-1.0, 1.0) * texel);
    let ne = fx_luma(uv + vec2<f32>(1.0, 1.0) * texel);
    let sw = fx_luma(uv + vec2<f32>(-1.0, -1.0) * texel);
    let se = fx_luma(uv + vec2<f32>(1.0, -1.0) * texel);
    let edgeHorz = abs(lumaN + lumaS - lumaM * 2.0) * 2.0 + abs(ne + se - lumaE * 2.0) + abs(nw + sw - lumaW * 2.0);
    let edgeVert = abs(lumaE + lumaW - lumaM * 2.0) * 2.0 + abs(ne + nw - lumaN * 2.0) + abs(se + sw - lumaS * 2.0);
    let horizontalSpan = edgeHorz >= edgeVert;

    let subpixA = (lumaN + lumaS + lumaE + lumaW) * 2.0 + (nw + sw + ne + se);
    let subpixB = subpixA / 12.0 - lumaM;
    let subpixC = clamp(abs(subpixB) / max(range, 1e-6), 0.0, 1.0);
    let subpixF = (subpixC * -2.0 + 3.0) * subpixC * subpixC;
    let subpixel = subpixF * subpixF * 0.75;

    let lumaN2 = select(lumaW, lumaN, horizontalSpan);
    let lumaS2 = select(lumaE, lumaS, horizontalSpan);
    let gradientN = lumaN2 - lumaM;
    let gradientS = lumaS2 - lumaM;
    let pairN = abs(gradientN) >= abs(gradientS);
    let gradientScaled = max(abs(gradientN), abs(gradientS)) * 0.25;
    var lengthSign = select(texel.x, texel.y, horizontalSpan);
    if (pairN) { lengthSign = -lengthSign; }

    let offNP = select(vec2<f32>(0.0, texel.y), vec2<f32>(texel.x, 0.0), horizontalSpan);
    var posB = uv;
    if (horizontalSpan) { posB.y = posB.y + lengthSign * 0.5; } else { posB.x = posB.x + lengthSign * 0.5; }

    let lumaNN = select(lumaS2 + lumaM, lumaN2 + lumaM, pairN);
    let lumaMM = lumaM - lumaNN * 0.5;
    var posN = posB - offNP;
    var posP = posB + offNP;
    var lumaEndN = fx_luma(posN) - lumaNN * 0.5;
    var lumaEndP = fx_luma(posP) - lumaNN * 0.5;
    var doneN = abs(lumaEndN) >= gradientScaled;
    var doneP = abs(lumaEndP) >= gradientScaled;
    for (var i = 0; i < 8; i = i + 1) {
        if (i >= 7 || (doneN && doneP)) { break; }
        if (!doneN) {
            posN = posN - offNP;
            lumaEndN = fx_luma(posN) - lumaNN * 0.5;
            doneN = abs(lumaEndN) >= gradientScaled;
        }
        if (!doneP) {
            posP = posP + offNP;
            lumaEndP = fx_luma(posP) - lumaNN * 0.5;
            doneP = abs(lumaEndP) >= gradientScaled;
        }
    }
    let dstN = select(uv.y - posN.y, uv.x - posN.x, horizontalSpan);
    let dstP = select(posP.y - uv.y, posP.x - uv.x, horizontalSpan);
    let goodSpanN = (lumaEndN < 0.0) != (lumaMM < 0.0);
    let goodSpanP = (lumaEndP < 0.0) != (lumaMM < 0.0);
    let directionN = dstN < dstP;
    let dst = min(dstN, dstP);
    let goodSpan = select(goodSpanP, goodSpanN, directionN);
    let spanLength = max(dstN + dstP, 1e-6);
    let pixelOffset = 0.5 - dst / spanLength;
    let pixelOffsetGood = select(0.0, pixelOffset, goodSpan);
    let pixelOffsetSubpix = max(pixelOffsetGood, subpixel);
    var finalUv = uv;
    if (horizontalSpan) { finalUv.y = finalUv.y + lengthSign * pixelOffsetSubpix; } else { finalUv.x = finalUv.x + lengthSign * pixelOffsetSubpix; }
    let out_rgb = textureSampleLevel(t_src, s_lin, clamp(finalUv, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).rgb;
    // Output gamma 2.0 directly so FSR EASU skips 12x sqrt() per Retina pixel (71M sqrt/frame saved)
    return vec4<f32>(sqrt(max(out_rgb, vec3<f32>(0.0))), 1.0);
}

// ---- FSR 1.0 (src/webgpu/fsr.js, GPUOpen ffx_fsr1.h): EASU + RCAS ----
const RCAS_LIMIT: f32 = 0.1875; // 0.25 - 1/16
const RCAS_SHARPNESS: f32 = 0.2;

fn fsr_luma(c: vec3<f32>) -> f32 {
    return c.z * 0.5 + (c.x * 0.5 + c.y);
}

fn easu_at(fp: vec2<f32>, dx: f32, dy: f32, in_max: vec2<f32>) -> vec3<f32> {
    let p = clamp(fp + vec2<f32>(dx, dy), vec2<f32>(0.0), in_max);
    return textureLoad(t_src, vec2<i32>(p), 0).rgb;
}

fn easu_set(dir: ptr<function, vec2<f32>>, len: ptr<function, vec2<f32>>, w: f32,
            lA: f32, lB: f32, lC: f32, lD: f32, lE: f32) {
    let lenX = 1.0 / max(max(abs(lD - lC), abs(lC - lB)), 1e-6);
    let dirX = lD - lB;
    (*dir).x = (*dir).x + dirX * w;
    let lx = clamp(abs(dirX) * lenX, 0.0, 1.0);
    let lenY = 1.0 / max(max(abs(lE - lC), abs(lC - lA)), 1e-6);
    let dirY = lE - lA;
    (*dir).y = (*dir).y + dirY * w;
    let ly = clamp(abs(dirY) * lenY, 0.0, 1.0);
    (*len).x = (*len).x + (lx * lx + ly * ly) * w;
}

fn easu_tap(acc: ptr<function, vec3<f32>>, wsum: ptr<function, f32>, off: vec2<f32>, dir: vec2<f32>,
            len: vec2<f32>, lob: f32, clp: f32, color: vec3<f32>) {
    let vx = (off.x * dir.x + off.y * dir.y) * len.x;
    let vy = (off.x * (-dir.y) + off.y * dir.x) * len.y;
    let d2 = min(vx * vx + vy * vy, clp);
    let wB0 = d2 * (2.0 / 5.0) - 1.0;
    let wA0 = lob * d2 - 1.0;
    let w = (wB0 * wB0 * (25.0 / 16.0) - (25.0 / 16.0 - 1.0)) * (wA0 * wA0);
    *acc = *acc + color * w;
    *wsum = *wsum + w;
}

@fragment
fn fs_easu(in: VsOut) -> @location(0) vec4<f32> {
    if (post.out_size.w < 0.5) { return vec4<f32>(sqrt(max(textureSampleLevel(t_src, s_lin, in.uv, 0.0).rgb, vec3<f32>(0.0))), 1.0); }
    let in_size = vec2<u32>(textureDimensions(t_src));
    // 1:1 kopya kısayolu (1920x1080 iç -> 1920x1080 canvas): EASU ölçeği 1
    // olduğunda 12-tap Lanczos çekirdeği çalıştırılmaz; linear -> gamma 2.0 (sqrt)
    // dönüşümü burada uygulanır (post-fxaa atlandığı için RCAS'ın e*e dönüşümüyle eşleşir).
    if (in_size.x == u32(post.out_size.x) && in_size.y == u32(post.out_size.y)) {
        let tc = clamp(vec2<i32>(floor(in.pos.xy)), vec2<i32>(0), vec2<i32>(in_size) - vec2<i32>(1));
        return vec4<f32>(sqrt(max(textureLoad(t_src, tc, 0).rgb, vec3<f32>(0.0))), 1.0);
    }
    let in_size_f = vec2<f32>(in_size);
    let in_max = in_size_f - vec2<f32>(1.0);
    let scale = in_size_f / post.out_size.xy;
    let off = scale * 0.5 - 0.5;
    let ip = floor(in.pos.xy);
    let pp0 = ip * scale + off;
    let fp = floor(pp0);
    let pp = pp0 - fp;
    let cf = easu_at(fp, 0.0, 0.0, in_max);
    let cg = easu_at(fp, 1.0, 0.0, in_max);
    let cj = easu_at(fp, 0.0, 1.0, in_max);
    let ck = easu_at(fp, 1.0, 1.0, in_max);
    // Düz alan kısayolu: EASU çekirdeği düzde bilineara indirgenir (çıktı farkı
    // 8-bit kuantanın altında kalır). Tünel duvarı/yol gibi alanlarda 8 sekme atlanır.
    let min4 = min(min(min(cf, cg), cj), ck);
    let max4 = max(max(max(cf, cg), cj), ck);
    let spread = max(max4.x - min4.x, max(max4.y - min4.y, max4.z - min4.z));
    if (spread < 0.02) {
        return vec4<f32>(sqrt(max(mix(mix(cf, cg, pp.x), mix(cj, ck, pp.x), pp.y), vec3<f32>(0.0))), 1.0);
    }
    let cb = easu_at(fp, 0.0, -1.0, in_max);
    let cc = easu_at(fp, 1.0, -1.0, in_max);
    let ce = easu_at(fp, -1.0, 0.0, in_max);
    let ch = easu_at(fp, 2.0, 0.0, in_max);
    let ci = easu_at(fp, -1.0, 1.0, in_max);
    let cl = easu_at(fp, 2.0, 1.0, in_max);
    let cn = easu_at(fp, 0.0, 2.0, in_max);
    let co = easu_at(fp, 1.0, 2.0, in_max);
    let bL = fsr_luma(cb); let cL = fsr_luma(cc); let eL = fsr_luma(ce); let fL = fsr_luma(cf);
    let gL = fsr_luma(cg); let hL = fsr_luma(ch); let iL = fsr_luma(ci); let jL = fsr_luma(cj);
    let kL = fsr_luma(ck); let lL = fsr_luma(cl); let nL = fsr_luma(cn); let oL = fsr_luma(co);

    var dir = vec2<f32>(0.0);
    var len = vec2<f32>(0.0);
    easu_set(&dir, &len, (1.0 - pp.x) * (1.0 - pp.y), bL, eL, fL, gL, jL);
    easu_set(&dir, &len, pp.x * (1.0 - pp.y), cL, fL, gL, hL, kL);
    easu_set(&dir, &len, (1.0 - pp.x) * pp.y, fL, iL, jL, kL, nL);
    easu_set(&dir, &len, pp.x * pp.y, gL, jL, kL, lL, oL);

    let dir2 = dir * dir;
    let dirR0 = dir2.x + dir2.y;
    let zro = dirR0 < (1.0 / 32768.0);
    let dirR = select(inverseSqrt(dirR0), 1.0, zro);
    let dx = select(dir.x, 1.0, zro);
    let dn = vec2<f32>(dx * dirR, dir.y * dirR);
    let l0 = (len.x * 0.5) * (len.x * 0.5);
    let stretch = (dn.x * dn.x + dn.y * dn.y) / max(max(abs(dn.x), abs(dn.y)), 1e-6);
    let len2 = vec2<f32>(1.0 + (stretch - 1.0) * l0, 1.0 - l0 * 0.5);
    let lob = 0.5 + (0.25 - 0.04 - 0.5) * l0;
    let clp = 1.0 / lob;

    var acc = vec3<f32>(0.0);
    var wsum = 0.0;
    easu_tap(&acc, &wsum, vec2<f32>(0.0, -1.0) - pp, dn, len2, lob, clp, cb);
    easu_tap(&acc, &wsum, vec2<f32>(1.0, -1.0) - pp, dn, len2, lob, clp, cc);
    easu_tap(&acc, &wsum, vec2<f32>(-1.0, 1.0) - pp, dn, len2, lob, clp, ci);
    easu_tap(&acc, &wsum, vec2<f32>(0.0, 1.0) - pp, dn, len2, lob, clp, cj);
    easu_tap(&acc, &wsum, vec2<f32>(0.0, 0.0) - pp, dn, len2, lob, clp, cf);
    easu_tap(&acc, &wsum, vec2<f32>(-1.0, 0.0) - pp, dn, len2, lob, clp, ce);
    easu_tap(&acc, &wsum, vec2<f32>(1.0, 1.0) - pp, dn, len2, lob, clp, ck);
    easu_tap(&acc, &wsum, vec2<f32>(2.0, 1.0) - pp, dn, len2, lob, clp, cl);
    easu_tap(&acc, &wsum, vec2<f32>(2.0, 0.0) - pp, dn, len2, lob, clp, ch);
    easu_tap(&acc, &wsum, vec2<f32>(1.0, 0.0) - pp, dn, len2, lob, clp, cg);
    easu_tap(&acc, &wsum, vec2<f32>(1.0, 2.0) - pp, dn, len2, lob, clp, co);
    easu_tap(&acc, &wsum, vec2<f32>(0.0, 2.0) - pp, dn, len2, lob, clp, cn);
    let avg = acc / max(wsum, 1e-6);
    return vec4<f32>(sqrt(max(min(max4, max(min4, avg)), vec3<f32>(0.0))), 1.0);
}

fn rcas_at(ip: vec2<f32>, dx: f32, dy: f32, out_max: vec2<f32>) -> vec3<f32> {
    let p = clamp(ip + vec2<f32>(dx, dy), vec2<f32>(0.0), out_max);
    return textureLoad(t_src, vec2<i32>(p), 0).rgb;
}

@fragment
fn fs_rcas(in: VsOut) -> @location(0) vec4<f32> {
    if (post.out_size.w < 0.5) { let c = textureLoad(t_src, vec2<i32>(floor(in.pos.xy)), 0).rgb; return vec4<f32>(c * c, 1.0); }
    let out_max = post.out_size.xy - vec2<f32>(1.0);
    let ip = floor(in.pos.xy);
    let b = rcas_at(ip, 0.0, -1.0, out_max);
    let d = rcas_at(ip, -1.0, 0.0, out_max);
    let e = rcas_at(ip, 0.0, 0.0, out_max);
    let f = rcas_at(ip, 1.0, 0.0, out_max);
    let h = rcas_at(ip, 0.0, 1.0, out_max);
    let mn4 = min(min(min(b, d), f), h);
    let mx4 = max(max(max(b, d), f), h);
    // Düz alan kısayolu: tekdüze gökyüzü/tünel/kokpit piksellerinde 5-tap
    // çapraz aralık kuantanın altında kalır; keskinleştirme ALU'su atlanır.
    let flat_spread = mx4 - mn4;
    if (max(flat_spread.r, max(flat_spread.g, flat_spread.b)) < 0.0005) {
        return vec4<f32>(e * e, 1.0);
    }
    let hitMin = min(mn4, e) / max(mx4 * 4.0, vec3<f32>(1e-6));
    let hitMax = (vec3<f32>(1.0) - max(mx4, e)) / min(mn4 * 4.0 - 4.0, vec3<f32>(-1e-6));
    let lobeV = max(-hitMin, hitMax);
    let lobeMax = max(lobeV.x, max(lobeV.y, lobeV.z));
    let lobe = max(-RCAS_LIMIT, min(lobeMax, 0.0)) * exp2(-RCAS_SHARPNESS);
    let rcpL = 1.0 / (lobe * 4.0 + 1.0);
    let pix = max(((b + d + f + h) * lobe + e) * rcpL, vec3<f32>(0.0));
    // Decode FSR’s gamma-2 RGB. The canvas attachment encodes linear RGB to sRGB.
    return vec4<f32>(pix * pix, 1.0);
}
