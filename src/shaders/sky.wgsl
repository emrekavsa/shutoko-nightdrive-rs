struct DayLighting {
    sun_dir: vec4<f32>,
    moon: vec4<f32>,
    top: vec4<f32>,
    bottom: vec4<f32>,
    pollution: vec4<f32>,
    sun_color: vec4<f32>,
    hemi_sky: vec4<f32>,
    hemi_ground: vec4<f32>,
    moon_rgb: vec4<f32>,
    sun_rgb: vec4<f32>,
    fog: vec4<f32>,
};

struct CloudUniform {
    wind_mat0: vec4<f32>,
    wind_mat1: vec4<f32>,
    wind_alt_mat0: vec4<f32>,
    wind_alt_mat1: vec4<f32>,
    mask_boost: vec4<f32>,       // xyz = cloudMaskBoost, w = cloudWindMix
    mask_shift: vec4<f32>,       // xyz = cloudMaskShift, w = cloudCoverage
    thickness: vec4<f32>,        // xyz = cloudThickness, w = hasCloudNoise
    ambient_color: vec4<f32>,    // rgb = cloudAmbientColor, w = cloudContrast
    sun_color: vec4<f32>,        // rgb = cloudSunColor, w = thunderFlash
    sun_dir: vec4<f32>,          // xyz = cloudSunDirection, w = horizonOffset
    wind_mask_offset: vec4<f32>, // xy = cloudWindOffset, zw = cloudMaskOffset
    thunder_dir: vec4<f32>,      // xyz = thunderDirection, w = 0
    thunder_color: vec4<f32>,    // rgb = thunderColor, w = 0
};

struct SkyUniform {
    inv_view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
    stars: vec4<f32>,
    day: DayLighting,
    clouds: CloudUniform,
};

@group(0) @binding(0) var<uniform> sky: SkyUniform;
@group(0) @binding(1) var t_stars: texture_2d<f32>;
@group(0) @binding(2) var t_nebula: texture_2d<f32>;
@group(0) @binding(3) var s_sky: sampler;
@group(0) @binding(4) var t_cloud_noise: texture_2d<f32>;
@group(0) @binding(5) var s_cloud: sampler;
@group(0) @binding(6) var t_moon: texture_2d<f32>;

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) ndc: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> VsOut {
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    let p = pos[vid];
    var out: VsOut;
    out.clip_pos = vec4<f32>(p, 0.99999, 1.0);
    out.ndc = p;
    return out;
}

// 1-to-1 port of Pure Clouds V2 from src/scene.js L550-555
fn cloud_transform(p: vec2<f32>, m: vec4<f32>) -> vec2<f32> {
    return vec2<f32>(dot(p, m.xy), dot(p, m.zw));
}

fn cloud_noise_sample(uv: vec2<f32>, layer: i32) -> f32 {
    let a = textureSampleLevel(t_cloud_noise, s_cloud, uv, 0.0).r;
    let boost = select(select(sky.clouds.mask_boost.z, sky.clouds.mask_boost.y, layer == 1), sky.clouds.mask_boost.x, layer == 0);
    let shift = select(select(sky.clouds.mask_shift.z, sky.clouds.mask_shift.y, layer == 1), sky.clouds.mask_shift.x, layer == 0);
    let scale = select(1.0, 0.5, layer == 2);
    let b = textureSampleLevel(t_cloud_noise, s_cloud, sky.clouds.wind_mask_offset.zw + uv * 0.02645 * scale, 0.0).r;
    return a + b * boost + shift;
}

fn cloud_detail(uv_in: vec2<f32>) -> f32 {
    var uv = uv_in;
    var r = 0.0;
    var m = 0.5;
    let wind_off = sky.clouds.wind_mask_offset.xy * 0.00005;
    for (var i = 0; i < 4; i = i + 1) {
        uv = vec2<f32>(0.8 * uv.x - 0.6 * uv.y, 0.6 * uv.x + 0.8 * uv.y) * 2.0 + vec2<f32>(0.336288, 0.394923) - wind_off;
        r += textureSampleLevel(t_cloud_noise, s_cloud, uv, 0.0).r * m;
        m *= 0.5;
    }
    return r;
}

fn cloud_layer(uv: vec2<f32>, layer: i32) -> f32 {
    var a: f32;
    let wind_mix = sky.clouds.mask_boost.w;
    if (layer == 2) {
        a = cloud_noise_sample(uv, layer) + cloud_detail(uv);
    } else if (layer == 1) {
        let p0 = cloud_transform(uv, sky.clouds.wind_alt_mat0);
        let p1 = cloud_transform(uv, sky.clouds.wind_alt_mat1);
        a = mix(cloud_noise_sample(p0, layer), cloud_noise_sample(p1, layer), wind_mix) + cloud_detail(uv);
    } else {
        let p0 = cloud_transform(uv, sky.clouds.wind_mat0);
        let p1 = cloud_transform(uv, sky.clouds.wind_mat1);
        a = mix(cloud_noise_sample(p0, layer), cloud_noise_sample(p1, layer), wind_mix) + cloud_detail(uv);
    }
    var b = clamp(a / (1.0 + abs(a) * 0.5), 0.0, 1.0);
    b = smoothstep(0.0, 1.0, b);
    if (layer == 1) { return pow(b, 4.0); }
    if (layer == 2) { return pow(b, 3.0); }
    return pow(b, 2.0);
}

fn mix_cloud(base: vec4<f32>, cover: vec4<f32>) -> vec4<f32> {
    let alpha = mix(base.a, 1.0, cover.a);
    return vec4<f32>(mix(base.rgb * base.a, cover.rgb, cover.a) / max(0.000001, alpha), alpha);
}

fn pure_cloud_layers(dir: vec3<f32>) -> vec4<f32> {
    let up = max(0.01, dir.y);
    let cam = vec3<f32>(sky.camera_pos.x, 0.0, sky.camera_pos.z);
    let wind = sky.clouds.wind_mask_offset.xy;
    let h_pos = cam + dir * ((14000.0 - sky.camera_pos.y) / up) + vec3<f32>(wind.x, 0.0, wind.y);
    let m_pos = cam + dir * ((8000.0 - sky.camera_pos.y) / up) + vec3<f32>(wind.x * 1.2, 0.0, wind.y * 1.2);
    let l_pos = cam + dir * ((4000.0 - sky.camera_pos.y) / up) + vec3<f32>(wind.x * 1.4, 0.0, wind.y * 1.4);
    let high = cloud_layer(h_pos.xz / 33500.0, 0);
    let mid = cloud_layer(m_pos.xz / 21700.0, 1);
    let low = cloud_layer(l_pos.xz / 5760.0, 2);
    let l0 = cloud_noise_sample(l_pos.xz / 5000.0, 2);
    let lx = cloud_noise_sample(l_pos.xz / 5000.0 + vec2<f32>(0.02, 0.0), 2);
    let ly = cloud_noise_sample(l_pos.xz / 5000.0 + vec2<f32>(0.0, 0.02), 2);
    let normal = normalize(vec3<f32>(lx - l0, -0.2, ly - l0));
    let amb = sky.clouds.ambient_color.rgb;
    let sun_c = sky.clouds.sun_color.rgb;
    let sun_d = sky.clouds.sun_dir.xyz;
    let base = (amb + sun_c) * 0.1;
    var mixed = vec4<f32>(base, high * sky.clouds.thickness.x);
    mixed = mix_cloud(mixed, vec4<f32>(base, mid * sky.clouds.thickness.y));
    mixed = mix_cloud(mixed, vec4<f32>((amb + sun_c * (0.5 + 0.5 * dot(normal, sun_d))) * 0.1, low * sky.clouds.thickness.z));
    mixed.a = clamp(mixed.a - 1.0 + clamp((dir.y - 0.01) * 50.0, 0.0, 1.0), 0.0, 1.0);
    let sc = mixed.rgb + pow(clamp(dot(dir, sun_d), 0.0, 1.0), 3.0) * sun_c * clamp(1.0 - mixed.a, 0.0, 1.0);
    return vec4<f32>(sc, mixed.a);
}

const CELESTIAL_DISTANCE: f32 = 1800.0; // world-environment.js CELESTIAL_DISTANCE

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    return select(pow((c + 0.055) / 1.055, vec3<f32>(2.4)), c / 12.92, c <= vec3<f32>(0.04045));
}

// Three.js Sprite: kamera eksenlerine hizalı kare; merkez = kamera + yön * 1800.
fn sprite_uv(dir: vec3<f32>, facing: f32, fwd: vec3<f32>, right: vec3<f32>, up: vec3<f32>, center: vec3<f32>, size: f32) -> vec2<f32> {
    let t = dot(center, fwd) / facing;
    let p = dir * t - center;
    return vec2<f32>(dot(p, right), dot(p, up)) / size + 0.5;
}

// scene.js glowTexture: 128px radyal gradyan, durak 0:1, .1:.6, .3:.09, 1:0
fn glow_alpha(uv: vec2<f32>) -> f32 {
    if (any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0))) { return 0.0; }
    let r = length(uv - 0.5) * 2.0;
    if (r < 0.1) { return mix(1.0, 0.6, r / 0.1); }
    if (r < 0.3) { return mix(0.6, 0.09, (r - 0.1) / 0.2); }
    if (r < 1.0) { return mix(0.09, 0.0, (r - 0.3) / 0.7); }
    return 0.0;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let far_world = sky.inv_view_proj * vec4<f32>(in.ndc, 1.0, 1.0);
    let dir = normalize(far_world.xyz / far_world.w - sky.camera_pos.xyz);
    // Base sky, Pure Clouds V2, CSP ExtraGradient, thunder and moon-Mie from src/scene.js
    let h = clamp(dir.y, 0.0, 1.0);
    var color = mix(sky.day.bottom.rgb, sky.day.top.rgb, pow(h, 0.45));
    var cloud_cover = 0.0;
    if (sky.clouds.thickness.w > 0.5 && dir.y > 0.01 && sky.clouds.mask_shift.w > 0.001) {
        let layers = pure_cloud_layers(dir);
        cloud_cover = layers.a * sky.clouds.mask_shift.w * 0.22;
        color = mix(color, layers.rgb, cloud_cover);
    }
    let down = clamp(1.0 - dir.y, 0.0, 1.0);
    let extra_gradient = sky.day.pollution.rgb * sqrt(down * down * (3.0 - 2.0 * down));
    color += extra_gradient;
    let thunder_flash = sky.clouds.sun_color.w;
    if (thunder_flash > 0.001) {
        color += sky.clouds.thunder_color.rgb * thunder_flash * pow(max(dot(dir, sky.clouds.thunder_dir.xyz), 0.0), 8.0);
    }
    let moon_angle = max(dot(dir, sky.day.moon.xyz), 0.0);
    let mie = pow(moon_angle, 128.0) * sky.day.moon.w * vec3<f32>(0.254, 0.387, 0.617) * 0.004;
    color += mie;
    // scene.js starMap / nebulaMap (equirectangular, flipY=false)
    let suv = vec2<f32>(atan2(-dir.x, dir.z) / 6.2831853 + 0.5, 0.5 - asin(clamp(dir.y, -1.0, 1.0)) / 3.14159265);
    let star_rgb = textureSample(t_stars, s_sky, suv).rgb;
    let neb_rgb = textureSample(t_nebula, s_sky, suv).rgb;
    let moon_mask = 1.0 - smoothstep(0.999986, 0.999989, moon_angle);
    if (sky.stars.z > 0.5) {
        color += star_rgb * sky.stars.x * moon_mask * smoothstep(0.0, 0.1, h);
        if (sky.stars.w > 0.5) {
            color += neb_rgb * sky.stars.y * moon_mask * smoothstep(0.02, 0.25, h) * (1.0 - cloud_cover);
        }
    }
    // scene.js: moonSprite/moonDisc/sunSprite/sunDisc, 1800 m uzakta kameraya bakan Sprite'lar (sıradan alfa karışımı).
    let origin = sky.camera_pos.xyz;
    let c0 = sky.inv_view_proj * vec4<f32>(0.0, 0.0, 1.0, 1.0);
    let c1 = sky.inv_view_proj * vec4<f32>(1.0, 0.0, 1.0, 1.0);
    let cam_fwd = normalize(c0.xyz / c0.w - origin);
    let ray_r = normalize(c1.xyz / c1.w - origin);
    let cam_right = normalize(ray_r - cam_fwd * dot(ray_r, cam_fwd));
    let cam_up = cross(cam_right, cam_fwd);
    let facing = dot(dir, cam_fwd);
    if (facing > 0.0) {
        let moon_vis = sky.day.moon.w;
        let sun_vis = sky.day.sun_color.w;
        if (moon_vis > 0.001) {
            let uv = sprite_uv(dir, facing, cam_fwd, cam_right, cam_up, sky.day.moon.xyz * CELESTIAL_DISTANCE, 100.0);
            color = mix(color, srgb_to_linear(vec3<f32>(186.0, 216.0, 239.0) / 255.0), glow_alpha(uv) * 0.35 * moon_vis);
            if (textureDimensions(t_moon).x > 1u && all(uv >= vec2<f32>(0.0)) && all(uv <= vec2<f32>(1.0))) {
                let disc_uv = sprite_uv(dir, facing, cam_fwd, cam_right, cam_up, sky.day.moon.xyz * CELESTIAL_DISTANCE, 12.0);
                if (all(disc_uv >= vec2<f32>(0.0)) && all(disc_uv <= vec2<f32>(1.0))) {
                    let m = textureSampleLevel(t_moon, s_sky, disc_uv, 0.0);
                    let n = normalize(m.rgb * 2.0 - 1.0);
                    color = mix(color, vec3<f32>(max(0.0, n.z)), m.a * moon_vis);
                }
            }
        }
        if (sun_vis > 0.001) {
            let uv = sprite_uv(dir, facing, cam_fwd, cam_right, cam_up, sky.day.sun_dir.xyz * CELESTIAL_DISTANCE, 330.0);
            color = mix(color, sky.day.sun_color.rgb, glow_alpha(uv) * sun_vis);
            let disc_uv = sprite_uv(dir, facing, cam_fwd, cam_right, cam_up, sky.day.sun_dir.xyz * CELESTIAL_DISTANCE, 18.0);
            if (all(disc_uv >= vec2<f32>(0.0)) && all(disc_uv <= vec2<f32>(1.0))) {
                color = mix(color, sky.day.sun_color.rgb, sun_vis);
            }
        }
    }
    return vec4<f32>(color, 1.0);
}
