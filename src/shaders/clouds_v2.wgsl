// Pure SkyCloudV2: referans src/webgpu/pure-clouds-v2.js (_buildMaterial) satır satır.
// Örnekleme: 8 x vec4 örnek özniteliği (FLOATS_PER_CLOUD = 32), quad = PlaneGeometry(2,2).
struct FrameUniform { view_proj: mat4x4<f32> };
struct CloudUniform {
    light_dir: vec4<f32>,
    light_color: vec4<f32>,
    ambient: vec4<f32>,
    base_color: vec4<f32>,
    extra_downlit: vec4<f32>,
    horizon_sky: vec4<f32>,
    sun_fog: vec4<f32>,
    material0: vec4<f32>,
    material1: vec4<f32>,
    material2: vec4<f32>,
};

@group(0) @binding(0) var<uniform> frame: FrameUniform;
@group(1) @binding(0) var<uniform> cloud: CloudUniform;
@group(1) @binding(1) var t_atlas: texture_2d<f32>;
@group(1) @binding(2) var s_atlas: sampler;
@group(1) @binding(3) var t_noise: texture_3d<f32>;
@group(1) @binding(4) var s_noise: sampler;

struct VsIn {
    @builtin(vertex_index) vid: u32,
    @location(0) pos_cutoff: vec4<f32>,
    @location(1) right_w: vec4<f32>,
    @location(2) up_h: vec4<f32>,
    @location(3) atlas: vec4<f32>,
    @location(4) proc0: vec4<f32>,
    @location(5) proc1: vec4<f32>,
    @location(6) shade0: vec4<f32>,
    @location(7) shade1: vec4<f32>,
};

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) world_rel: vec3<f32>,
    @location(2) right: vec3<f32>,
    @location(3) up: vec3<f32>,
    @location(4) cutoff: f32,
    @location(5) atlas: vec4<f32>,
    @location(6) proc0: vec4<f32>,
    @location(7) proc1: vec4<f32>,
    @location(8) shade0: vec4<f32>,
    @location(9) shade1: vec4<f32>,
};

@vertex
fn vs_main(in: VsIn) -> VsOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(-1.0, 1.0),
        vec2<f32>(-1.0, 1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
    );
    let quad = corners[in.vid];
    let world_rel = in.pos_cutoff.xyz + in.right_w.xyz * (quad.x * in.right_w.w) + in.up_h.xyz * (quad.y * in.up_h.w);
    // w = 0: yalnız kamera dönüşü + projeksiyon (görünüm öteleme etkisiz)
    let clip = frame.view_proj * vec4<f32>(world_rel, 0.0);
    var out: VsOut;
    out.clip_pos = vec4<f32>(clip.xy, clip.w * 0.999994, clip.w);
    out.uv = quad * 0.5 + vec2<f32>(0.5);
    out.world_rel = world_rel;
    out.right = in.right_w.xyz;
    out.up = in.up_h.xyz;
    out.cutoff = in.pos_cutoff.w;
    out.atlas = in.atlas;
    out.proc0 = in.proc0;
    out.proc1 = in.proc1;
    out.shade0 = in.shade0;
    out.shade1 = in.shade1;
    return out;
}

fn sat(v: f32) -> f32 { return clamp(v, 0.0, 1.0); }

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let dx_x = in.uv.x;
    let dx_y = 1.0 - in.uv.y;

    let dist_sq = max(dot(in.world_rel, in.world_rel), 1.0);
    let dist = sqrt(dist_sq);
    let dir = in.world_rel / dist;

    let is_horizontal = in.shade1.w < 0.0;
    let top_fog_boost = select(max(in.shade1.w - 1.0, 0.0), 0.0, is_horizontal);

    let cx = dx_x * 2.0 - 1.0;
    let cy = dx_y * 2.0 - 1.0;
    let arc = select(cx * cx * abs(dir.y) * (1.0 - cy * cy) * 0.35, 0.0, is_horizontal);
    let warped_v = clamp(dx_y + arc, 0.008, 0.992);

    let is_flipped = in.atlas.z < 0.0;
    let local_u = clamp(select(dx_x, 1.0 - dx_x, is_flipped), 0.005, 0.995);
    let atlas_uv = vec2<f32>(in.atlas.x + abs(in.atlas.z) * local_u, in.atlas.y + in.atlas.w * warped_v);
    let sprite = textureSampleLevel(t_atlas, s_atlas, atlas_uv, 0.0);

    let signed_off_x = select(in.proc0.x, -in.proc0.x, is_flipped);
    let proc_uv = vec2<f32>(signed_off_x + dx_x - 0.5, warped_v + in.proc0.y - 0.5) * in.proc0.zw;
    let noise_sample = textureSampleLevel(t_noise, s_noise, vec3<f32>(proc_uv.x, proc_uv.y, fract(in.proc1.w)), 0.0);
    let noise_normal = noise_sample.rg * 2.0 - vec2<f32>(1.0);
    let noise_density = noise_sample.b;

    let sharp_mask = clamp(sprite.b * in.proc1.z, 0.0, 1.0);
    let shape = (1.0 - in.cutoff) * sprite.a;
    let low = 1.0 + shape * (in.proc1.x - sharp_mask * 0.1 - 1.0);
    let high_map = mix(in.proc1.y, in.proc1.x, sharp_mask) - sharp_mask * 0.1;
    let high = 1.05 + shape * (high_map - 1.05);
    let raw_alpha = clamp((noise_density - low) / max(high - low, 0.002), 0.0, 1.0);
    let linear_alpha = clamp(raw_alpha * in.shade0.w, 0.0, 1.0);
    let alpha = smoothstep(0.0, 1.0, linear_alpha);

    if (alpha < 0.002) { discard; }

    let sprite_nx = select(sprite.r * 2.0 - 1.0, -(sprite.r * 2.0 - 1.0), is_flipped);
    let sprite_ny = sprite.g * 2.0 - 1.0;
    let n2d_x = sprite_nx * in.shade1.y + noise_normal.x * in.shade1.x;
    let n2d_y_raw = sprite_ny * in.shade1.y + noise_normal.y * in.shade1.x;
    let ny_curved = pow(clamp(n2d_y_raw * 0.5 + 0.5, 0.001, 1.0), in.shade1.z) * 2.0 - 1.0;

    let len_sq = n2d_x * n2d_x + ny_curved * ny_curved;
    let nz = pow(max(1.0 - len_sq, 0.0), 2.0);
    let normal_facing = select(-dir, vec3<f32>(0.0, -1.0, 0.0), is_horizontal);
    let world_normal = normalize(in.right * n2d_x + in.up * ny_curved + normal_facing * nz);

    let n_dot_l = dot(world_normal, cloud.light_dir.xyz);
    let front_conc = (alpha * 0.6 + 0.4) * cloud.material0.z;
    let frontlit = clamp(1.0 + front_conc * (n_dot_l - 1.0), 0.0, 1.0) * cloud.material0.y;

    let v_dot_l = clamp(dot(dir, cloud.light_dir.xyz), 0.0, 1.0);
    let mie_exp = max((2.0 - alpha * alpha * 1.5) * cloud.material1.y, 1.0);
    let backlit_trans = clamp(max(1.0 - alpha, 0.001) + (1.0 - cloud.material1.z), 0.0, 1.0);
    let backlit = pow(max(v_dot_l, 0.0001), mie_exp) * cloud.material1.x * backlit_trans;

    let up_weight = clamp(world_normal.y, 0.0, 1.0);
    let rim_scatter = clamp(1.0 - alpha * 0.82, 0.0, 1.0);
    let contour = pow(max(sqrt(min(len_sq, 1.0)), 0.001), max(alpha, 0.08)) * cloud.material2.x;
    let ambient_mask = clamp(
        up_weight * (1.0 - cloud.material0.x * 0.5) + cloud.material0.x * rim_scatter + contour * rim_scatter,
        0.0, 1.35,
    );

    let belly_weight = clamp(-world_normal.y * 0.6 + 0.4, 0.0, 1.0);
    let tint = in.shade0.rgb;
    let sky_term = cloud.ambient.rgb * ambient_mask * tint;
    let belly_term = cloud.base_color.rgb * tint * belly_weight + cloud.extra_downlit.rgb * belly_weight;
    let sun_term = cloud.light_color.rgb * (frontlit + backlit) * tint;

    let lit = (sky_term + belly_term + sun_term) * cloud.material2.y;

    let dist_fog = smoothstep(6500.0, 16500.0, dist) * (1.0 - exp(-dist * cloud.material2.z));
    let horizon_fog = pow(clamp(1.0 - max(dir.y, 0.0) * 18.0, 0.0, 1.0), 2.4) * 0.75;
    let top_boost = clamp(1.0 - warped_v, 0.0, 1.0) * top_fog_boost * 0.5;
    let fog_factor = clamp(max(dist_fog, horizon_fog) + top_boost, 0.0, 0.88);
    let fog_sky = mix(cloud.horizon_sky.rgb, cloud.sun_fog.rgb, pow(v_dot_l, 6.0) * 0.35);
    let final_rgb = mix(lit, fog_sky, fog_factor);
    let final_alpha = clamp(alpha * (1.0 - dist_fog * 0.25), 0.0, 1.0);
    return vec4<f32>(final_rgb, final_alpha);
}
