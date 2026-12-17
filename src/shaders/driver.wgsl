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
    dark2: vec4<f32>, // ?dark: x = gece ortam dolgusu çarpanı (hemisfer/ay/IBL), y = lamba şiddeti; kapalıyken 1.0
    dark3: vec4<f32>, // ?dark: x = kabin ortamı, y = araç dış gövde, z = harita emissive, w = kabine giren lamba (kapalıyken 1)
};

// Three.js EnvironmentNode: rough surfaces gather light toward their normal.
fn env_spec(n: vec3<f32>, v: vec3<f32>, rough: f32) -> vec3<f32> {
    let rough2 = rough * rough;
    let direction = normalize(mix(reflect(-v, n), n, rough2 * rough2));
    let last_level = f32(textureNumLevels(t_probe) - 1u);
    return textureSampleLevel(t_probe, s_probe, vec3<f32>(direction.x, -direction.y, direction.z), last_level * rough * (2.0 - rough)).rgb;
}

fn env_diffuse(n: vec3<f32>) -> vec3<f32> {
    return textureSampleLevel(t_probe, s_probe, vec3<f32>(n.x, -n.y, n.z), f32(textureNumLevels(t_probe) - 1u)).rgb;
}


// world-environment.js: Hemisphere + Moonlight + Sunlight, Three.js difüz BRDF (albedo/π). Işık renk×şiddet CPU'da hazırlanır.
fn world_irradiance(n: vec3<f32>) -> vec3<f32> {
    let h = mix(frame.hemi_ground.rgb, frame.hemi_sky.rgb, n.y * 0.5 + 0.5);
    let m = frame.moon_rgb.rgb * max(dot(n, normalize(frame.moon_dir.xyz)), 0.0);
    let s = frame.sun_rgb.rgb * max(dot(n, frame.sun_dir.xyz), 0.0);
    return (h + m + s) / 3.14159265;
}



struct CarMaterialUniform {
    base_color: vec4<f32>,
    emissive: vec4<f32>,
    pbr: vec4<f32>,
    paint: vec4<f32>,
    detail: vec4<f32>,
    flags: vec4<f32>,
    glass_optics: vec4<f32>,
};

struct CarTransformUniform {
    model: mat4x4<f32>,
};

@group(0) @binding(0) var<uniform> frame: FrameUniform;
@group(0) @binding(3) var t_probe: texture_cube<f32>;

// webgpu/cabin-lighting.js: cam izdüşümlü güneş/ay/lamba görünürlüğü ve 12×10×16 ortam ızgarası
struct CabinUniform {
    world_to_cabin: mat4x4<f32>,
    amb_min: vec4<f32>,
    amb_size: vec4<f32>,
    params: vec4<f32>,
    planes: array<vec4<f32>, 18>,
    rects: array<vec4<f32>, 6>,
};
@group(0) @binding(9) var<uniform> cabin: CabinUniform;
@group(0) @binding(10) var t_cabin_mask: texture_2d_array<f32>;
@group(0) @binding(11) var t_cabin_amb: texture_3d<f32>;

fn cabin_ambient(origin: vec3<f32>) -> f32 {
    let uvw = (origin - cabin.amb_min.xyz) / cabin.amb_size.xyz;
    return textureSampleLevel(t_cabin_amb, s_probe, uvw, 0.0).r;
}

// world-environment.js: Hemisphere (dolaylı, ortam ızgarasıyla çarpılır) + Moonlight/Sunlight (doğrudan, cam görünürlüğüyle çarpılır)
fn cabin_irradiance(n: vec3<f32>, pos: vec3<f32>, ibl: vec3<f32>, ao: f32) -> vec3<f32> {
    let hemi = mix(frame.hemi_ground.rgb, frame.hemi_sky.rgb, n.y * 0.5 + 0.5) / 3.14159265;
    var direct = vec3<f32>(0.0);
    if (dot(frame.moon_rgb.rgb, vec3<f32>(1.0)) > 0.0) {
        let l = normalize(frame.moon_dir.xyz);
        direct += frame.moon_rgb.rgb * max(dot(n, l), 0.0) * grid_directional(0u, pos);
    }
    if (dot(frame.sun_rgb.rgb, vec3<f32>(1.0)) > 0.0) {
        let l = frame.sun_dir.xyz;
        direct += frame.sun_rgb.rgb * max(dot(n, l), 0.0) * grid_directional(1u, pos);
    }
    return (hemi + ibl) * ao + direct / 3.14159265;
}

@group(1) @binding(0) var<uniform> mat: CarMaterialUniform;
@group(1) @binding(1) var t_diffuse: texture_2d<f32>;
@group(1) @binding(2) var s_diffuse: sampler;
@group(1) @binding(4) var t_normal: texture_2d<f32>;
@group(1) @binding(5) var t_mr: texture_2d<f32>;

@group(2) @binding(0) var<uniform> xform: CarTransformUniform;
@group(2) @binding(1) var<storage, read> joint_mats: array<mat4x4<f32>>;

struct VsIn {
    @location(0) pos: vec3<f32>,
    @location(1) nrm: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) joints: vec4<u32>,
    @location(4) weights: vec4<f32>,
};

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) world_nrm: vec3<f32>,
    @location(2) uv: vec2<f32>,
};

@vertex
fn vs_main(in: VsIn) -> VsOut {
    let wsum = max(in.weights.x + in.weights.y + in.weights.z + in.weights.w, 1e-5);
    let w = in.weights / wsum;
    let skin =
        joint_mats[in.joints.x] * w.x +
        joint_mats[in.joints.y] * w.y +
        joint_mats[in.joints.z] * w.z +
        joint_mats[in.joints.w] * w.w;
    let lpos = (skin * vec4<f32>(in.pos, 1.0)).xyz;
    let lnrm = normalize((skin * vec4<f32>(in.nrm, 0.0)).xyz);
    let wp = (xform.model * vec4<f32>(lpos, 1.0)).xyz;
    let wn = normalize((xform.model * vec4<f32>(lnrm, 0.0)).xyz);
    var out: VsOut;
    out.clip_pos = frame.view_proj * vec4<f32>(wp, 1.0);
    out.world_pos = wp;
    out.world_nrm = wn;
    out.uv = in.uv;
    return out;
}

@fragment
fn fs_main(in: VsOut, @builtin(front_facing) is_front: bool) -> @location(0) vec4<f32> {
    let tex = textureSample(t_diffuse, s_diffuse, in.uv);
    let albedo = tex.rgb * mat.base_color.rgb;
    let normal_map = textureSample(t_normal, s_diffuse, in.uv).xyz * 2.0 - 1.0;
    let mr = textureSample(t_mr, s_diffuse, in.uv);
    let position_dx = dpdx(in.world_pos);
    let position_dy = dpdy(in.world_pos);
    let uv_dx = dpdx(in.uv);
    let uv_dy = dpdy(in.uv);
    var n = normalize(in.world_nrm);
    // Three.js normal_fragment_begin (çift yüzlü): arka yüz normali çevrilir (map.wgsl ile aynı).
    if (!is_front) { n = -n; }
    if (mat.flags.x > 0.5) {
        let perpendicular_y = cross(position_dy, n);
        let perpendicular_x = cross(n, position_dx);
        let tangent = perpendicular_y * uv_dx.x + perpendicular_x * uv_dy.x;
        let bitangent = perpendicular_y * uv_dx.y + perpendicular_x * uv_dy.y;
        let inverse_scale = inverseSqrt(max(dot(tangent, tangent), dot(bitangent, bitangent)) + 1e-8);
        n = normalize((tangent * normal_map.x + bitangent * normal_map.y) * inverse_scale + n * normal_map.z);
    }
    let v = normalize(frame.camera_pos.xyz - in.world_pos);
    let ndotv = max(dot(n, v), 0.0);
    let rough = clamp(mat.emissive.w * select(1.0, mr.g, mat.flags.y > 0.5), 0.0525, 1.0);
    let metal = clamp(mat.pbr.x * select(1.0, mr.b, mat.flags.y > 0.5), 0.0, 1.0);
    let f0 = mix(vec3<f32>(0.04 * mat.glass_optics.x), albedo, metal);
    let f90 = mix(mat.glass_optics.x, 1.0, metal);

    // Three.js EnvironmentNode uses scene.environmentIntensity when the material has no envMap.
    let rx = mat.detail.w > 0.5 && cabin.params.x > 0.5;
    let cabin_pos = (cabin.world_to_cabin * vec4<f32>(in.world_pos, 1.0)).xyz;
    let ibl = env_diffuse(n) * 0.55;
    var amb = (ibl + world_irradiance(n)) * frame.dark2.x;
    var env_cabin = 1.0;
    var cabin_ao = 1.0;
    if (rx) {
        cabin_ao = cabin_ambient(cabin_pos);
        env_cabin = clamp(pow(ndotv + cabin_ao, exp2(-16.0 * rough - 1.0)) - 1.0 + cabin_ao, 0.0, 1.0);
        amb = cabin_irradiance(n, cabin_pos, ibl, cabin_ao);
    }
    // Three.js bsdfs.glsl.js DFGApprox + multi-scatter IBL specular
    let dfg_r = rough * vec4<f32>(-1.0, -0.0275, -0.572, 0.022) + vec4<f32>(1.0, 0.0425, 1.04, -0.04);
    let dfg_a004 = min(dfg_r.x * dfg_r.x, exp2(-9.28 * ndotv)) * dfg_r.x + dfg_r.y;
    let fab = vec2<f32>(-1.04, 1.04) * dfg_a004 + dfg_r.zw;
    let fss_ess = f0 * fab.x + vec3<f32>(f90 * fab.y);
    let ems = 1.0 - (fab.x + fab.y);
    let favg = f0 + (vec3<f32>(1.0) - f0) * (1.0 / 21.0);
    let ibl_spec_brdf = fss_ess + ems * fss_ess * favg / max(vec3<f32>(1.0) - favg * ems, vec3<f32>(0.001));
    let env = env_spec(n, v, rough) * 0.55 * env_cabin;
    var lit = albedo * (1.0 - metal) * amb + env * ibl_spec_brdf;

    lit += world_lamps(in.world_pos, n, v, albedo * (1.0 - metal), f0, f90, rough, 1.0, rx, cabin_pos);

    return vec4<f32>(lit, 1.0);
}
