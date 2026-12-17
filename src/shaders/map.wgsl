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
    road: vec4<f32>,        // x = uWet, y = uRainWet, z = uRainWater, w = uRoadTime
    road_origin: vec4<f32>, // xy = uRainOrigin
    flame_anim: vec4<f32>,
    remote_hl_pos: vec4<f32>, // xyz = world headlight center, w = power 0.0 / 900.0 / 1700.0
    remote_hl_dir: vec4<f32>, // xyz = forward unit vec, w = half-width
    dbg: vec4<f32>, // x = draw_mask (car.wgsl ile aynı düzen), y = opt_mask (?opt=; opt&8 fast IBL burada okunur)
    dark2: vec4<f32>, // ?dark: x = gece ortam dolgusu çarpanı (hemisfer/ay/IBL), y = lamba şiddeti; kapalıyken 1.0
    dark3: vec4<f32>, // ?dark: x = kabin ortamı, y = araç dış gövde, z = harita emissive, w = kabine giren lamba (kapalıyken 1)
};

// world-environment.js: Hemisphere + Moonlight + Sunlight, Three.js difüz BRDF (albedo/π). Işık renk×şiddet CPU'da hazırlanır.
// moon_l çağıran tarafta 1 kez normalize edilir, burada tekrarlanmaz (bit-eşdeğer, 1 inverseSqrt kârı).
fn world_irradiance(n: vec3<f32>, moon_l: vec3<f32>) -> vec3<f32> {
    let h = mix(frame.hemi_ground.rgb, frame.hemi_sky.rgb, n.y * 0.5 + 0.5);
    let m = frame.moon_rgb.rgb * max(dot(n, moon_l), 0.0);
    let s = frame.sun_rgb.rgb * max(dot(n, frame.sun_dir.xyz), 0.0);
    return (h + m + s) / 3.14159265;
}


struct MaterialUniform {
    base_color: vec4<f32>,   // rgba
    emissive: vec4<f32>,     // rgb = emissiveFactor, w = roughness
    params: vec4<f32>,       // x = alpha_test, y = has_map, z = has_emissive_map, w = normal_strength
    detail: vec4<f32>,       // xy = detail_scale, z = has_detail_map, w = daylight emissive floor
};

// 0 opak/kesme (discard), 1 alpha-to-coverage (çit, bitki, yol boyası), 2 karışımlı (şeffaf harita malzemeleri), 3 eşikli kesme (1x aynalar)
override MAP_MODE: u32 = 0u;
// 1x ayna geçişleri (384x274 / 512x171): normal-map perturb, env_spec 5-tap
// koni ve speküler BRDF (ay/güneş/far GGX) atlanır; difüz albedo, IBL difüz,
// world_lamps, emissive tabela ve sis korunur.
override MAP_CHEAP: bool = false;

@group(0) @binding(0) var<uniform> frame: FrameUniform;
@group(0) @binding(6) var t_shadow: texture_depth_2d;
@group(0) @binding(7) var s_shadow: sampler_comparison;

@group(1) @binding(0) var<uniform> mat: MaterialUniform;
@group(1) @binding(1) var t_diffuse: texture_2d<f32>;
@group(1) @binding(2) var s_diffuse: sampler;
@group(1) @binding(3) var t_emissive: texture_2d<f32>;
@group(1) @binding(4) var t_normal: texture_2d<f32>;
@group(1) @binding(5) var t_detail: texture_2d<f32>;
@group(1) @binding(6) var t_detail_normal: texture_2d<f32>;

// road-water.js / materials.js roadWaterNodes: pişirilmiş yağmur haritası ve puddles.dds detayı
@group(2) @binding(0) var t_rain_map: texture_2d<f32>;
@group(2) @binding(1) var s_rain_map: sampler;
@group(2) @binding(2) var t_road_detail: texture_2d<f32>;
@group(2) @binding(3) var s_road_detail: sampler;

const NZN_FLOOR: f32 = 0.00392549;

fn road_decode_nzn(v: f32) -> f32 {
    if (v <= 0.0) { return 0.0; }
    return clamp((v - NZN_FLOOR) / (1.0 - NZN_FLOOR), 0.0, 1.0);
}

fn road_remap(x: f32, a: f32, b: f32, c: f32, d: f32) -> f32 {
    return c + (d - c) * ((x - a) / (b - a));
}

fn road_lerp_inv_sat(x: f32, a: f32, b: f32) -> f32 {
    return clamp(road_remap(x, a, b, 0.0, 1.0), 0.0, 1.0);
}

// materials.js rainCalculateNode: x = damp, y = wetness, z = water
fn road_rain_calculate(scene_rain: f32, scene_wet: f32, scene_water: f32, ao: f32, puddle_value: f32, relief_value: f32, racing_line: f32) -> vec3<f32> {
    let exponent = mix(1.15, 0.85, mix(0.5, clamp(relief_value, 0.0, 1.0), clamp(scene_wet * 10.0, 0.0, 1.0)));
    var wet = pow(clamp(scene_wet, 0.0, 1.0), exponent);
    let water = pow(clamp(scene_water, 0.0, 1.0), exponent);
    let line_offset = -clamp(racing_line, -1.0, 1.0);
    wet = clamp(wet + line_offset * mix(0.005, 1.0, road_remap(wet, 0.012, 1.2, 0.0, 1.0)), 0.0, 1.0);
    let puddle = clamp(puddle_value + line_offset * 0.03, 0.0, 1.0);
    // Tamsayı-üs pow'lar yerine çarpımlar (görsel eşdeğer, daha az ALU).
    let omw = 1.0 - water;
    let omw2 = omw * omw;
    let omw4 = omw2 * omw2;
    let threshold = mix(omw4 * omw4, omw2, water);
    let force = (puddle - threshold) * 2.5 - water * 0.1;
    let tiny = puddle * 40.0 / (puddle * 40.0 + 1.0);
    let gen = mix(tiny, 1.0, mix(0.3, 0.5, wet));
    let rain_c = clamp(scene_rain, 0.0, 1.0);
    let failed = mix(tiny * 0.25, 1.0, rain_c * rain_c);
    let thickness = (gen * 0.5 + failed * 0.4) * wet;
    var damp = mix(clamp(wet * 100.0, 0.0, 1.0) * mix(1.0, 1.2, tiny), 1.0, road_remap(thickness, 0.0, 0.1, 0.0, 1.0));
    var wetness = road_remap(thickness, 0.0, 0.5, 0.0, 1.0);
    var water_out = road_remap(thickness, 0.5, 1.0, 0.0, 1.0);
    damp = max(damp, force * 20.0 + mix(2.0, 0.5, water) * clamp(water * 20.0, 0.0, 1.0));
    wetness = max(wetness, force * 20.0 + mix(0.0, -1.0, water));
    water_out = max(water_out, force);
    damp = clamp(damp, 0.0, 1.0) * road_lerp_inv_sat(ao, 0.1, 0.2);
    let ao_k = road_lerp_inv_sat(ao, 0.2, 0.5);
    let ao_k2 = ao_k * ao_k;
    let ao_k4 = ao_k2 * ao_k2;
    wetness = clamp(wetness, 0.0, 1.0) * ao_k4 * ao_k4;
    water_out = clamp(water_out, 0.0, 1.0) * road_lerp_inv_sat(ao, 0.1, 0.5);
    return vec3<f32>(damp, wetness, water_out);
}

struct VsIn {
    @location(0) pos: vec3<f32>,
    @location(1) nrm: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) col: vec4<f32>,
};

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) world_nrm: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) vcol: vec4<f32>,
};

@vertex
fn vs_main(in: VsIn) -> VsOut {
    // SRP map root is rotated by PI around Y (x -> -x, z -> -z) and offset by +native_pos.
    let wp = vec3<f32>(
        -in.pos.x + frame.native_pos.x,
        in.pos.y,
        -in.pos.z + frame.native_pos.z
    );
    let wn = normalize(vec3<f32>(-in.nrm.x, in.nrm.y, -in.nrm.z));
    var out: VsOut;
    out.clip_pos = frame.view_proj * vec4<f32>(wp, 1.0);
    out.world_pos = wp;
    out.world_nrm = wn;
    out.uv = in.uv;
    out.vcol = in.col;
    return out;
}

// WorldReflectionProbe (scene.environment, environmentIntensity 0.55). PMREM yerine koni örnekleme (car.wgsl ile aynı).
fn probe_basis(n: vec3<f32>) -> mat3x3<f32> {
    let up = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(n.y) > 0.95);
    let t = normalize(cross(up, n));
    let b = cross(n, t);
    return mat3x3<f32>(t, b, n);
}
// world-environment.js decorateMapMaterial: harita malzemeleri yalnız GÖKYÜZÜ ortamını yansıtır (yerel yakalama yok).
fn probe_sample(d: vec3<f32>) -> vec3<f32> {
    let h = clamp(d.y, 0.0, 1.0);
    let down = clamp(1.0 - d.y, 0.0, 1.0);
    return mix(frame.sky_bottom.rgb, frame.sky_top.rgb, pow(h, 0.45)) + frame.sky_pollution.rgb * sqrt(down * down * (3.0 - 2.0 * down));
}
fn env_spec(r: vec3<f32>, rough: f32) -> vec3<f32> {
    let m = probe_basis(r);
    let k = rough * 1.1;
    var sum = probe_sample(r) * 2.0;
    sum += probe_sample(normalize(r + (m[0] + m[1]) * k * 0.7));
    sum += probe_sample(normalize(r + (m[0] - m[1]) * k * 0.7));
    sum += probe_sample(normalize(r + (-m[0] + m[1]) * k * 0.7));
    sum += probe_sample(normalize(r + (-m[0] - m[1]) * k * 0.7));
    return sum / 6.0;
}
fn env_diffuse(n: vec3<f32>) -> vec3<f32> {
    let m = probe_basis(n);
    var sum = probe_sample(n) * 3.0;
    for (var i = 0; i < 6; i = i + 1) {
        let a = f32(i) * 1.0471976;
        let d = normalize(n * 0.7 + (m[0] * cos(a) + m[1] * sin(a)) * 0.7);
        sum += probe_sample(d);
    }
    return sum / 9.0;
}

// Three.js BRDF_GGX: D_GGX · V_GGX_SmithCorrelated · F_Schlick (nl ile çarpım çağıran tarafta).
fn ggx_spec(n: vec3<f32>, v: vec3<f32>, l: vec3<f32>, f0: f32, rough: f32) -> f32 {
    let nl0 = clamp(dot(n, l), 0.0, 1.0);
    // Arka-yüz/sıfır-katkı erken çıkışı: çağıranlar sonucu nl (veya nl içeren e) ile çarparak
    // +0 toplardı; erken 0 dönüşü bit-eşdeğerdir, 2 sqrt + pow atlanır.
    if (nl0 <= 0.0) { return 0.0; }
    let alpha = rough * rough;
    let a2 = alpha * alpha;
    let h = normalize(l + v);
    let nl = nl0;
    let nv = clamp(abs(dot(n, v)), 1e-4, 1.0);
    let nh = clamp(dot(n, h), 0.0, 1.0);
    let vh = clamp(dot(v, h), 0.0, 1.0);
    let gv = nl * sqrt(a2 + (1.0 - a2) * nv * nv);
    let gl = nv * sqrt(a2 + (1.0 - a2) * nl * nl);
    let vis = 0.5 / max(gv + gl, 1e-6);
    let denom = nh * nh * (a2 - 1.0) + 1.0;
    let d = a2 / (3.14159265 * denom * denom);
    let f = f0 + (1.0 - f0) * pow(1.0 - vh, 5.0);
    return f * vis * d;
}

fn perturb_normal(n: vec3<f32>, wp: vec3<f32>, uv: vec2<f32>, map_n: vec3<f32>) -> vec3<f32> {
    let dp1 = dpdx(wp);
    let dp2 = dpdy(wp);
    let duv1 = dpdx(uv);
    let duv2 = dpdy(uv);
    let dp2perp = cross(dp2, n);
    let dp1perp = cross(n, dp1);
    let t = dp2perp * duv1.x + dp1perp * duv2.x;
    let b = dp2perp * duv1.y + dp1perp * duv2.y;
    let invmax = inverseSqrt(max(dot(t, t), dot(b, b)) + 1e-8);
    return normalize(t * (map_n.x * invmax) + b * (map_n.y * invmax) + n * map_n.z);
}


// scene.js createHeadlights/alignSourceHeadlights: iki SpotLight, renk (1,1,1), decay 1.5, mesafe 150, penumbra 0.65,
// düşük 900 cd / 0.27 rad, uzun 1700 cd / 0.40 rad (Three.js getDistanceAttenuation + getSpotAttenuation).
// setQuality: castShadow her kalitede kapalı, bu yüzden far gölgesi yok.
fn headlight_irradiance_at(world_pos: vec3<f32>, n: vec3<f32>, origin: vec3<f32>, fwd: vec3<f32>, right: vec3<f32>, half_w: f32, power: f32) -> f32 {
    let high = power > 1200.0;
    let angle = select(0.27, 0.40, high);
    let cone_cos = cos(angle);
    let pen_cos = cos(angle * 0.35);
    var total = 0.0;
    for (var s = 0; s < 2; s = s + 1) {
        let side = select(-half_w, half_w, s == 1);
        let lpos = origin + right * side;
        let to_frag = world_pos - lpos;
        let dist = length(to_frag);
        if (dist > 0.05 && dist < 150.0) {
            let ldir = -to_frag / dist;
            let spot = smoothstep(cone_cos, pen_cos, dot(-ldir, fwd));
            if (spot > 0.0) {
                // pow(dist,1.5) = dist*sqrt(dist), (d/150)^4 = q²²: genel pow
                // yerine dallanmasız çarpımlar (tonemap+LDR kuantada aynı).
                let falloff = 1.0 / max(dist * sqrt(dist), 0.01);
                let q = dist * (1.0 / 150.0);
                let q2 = q * q;
                let r4 = q2 * q2;
                let w = clamp(1.0 - r4, 0.0, 1.0);
                let window = w * w;
                total += power * spot * falloff * window * max(dot(n, ldir), 0.0);
            }
        }
    }
    if (total <= 0.0) { return 0.0; }
    return total;
}

fn headlight_irradiance(world_pos: vec3<f32>, n: vec3<f32>, fwd: vec3<f32>, right: vec3<f32>, power: f32) -> f32 {
    return headlight_irradiance_at(world_pos, n, frame.headlight_pos.xyz, fwd, right, frame.hemi_ground.w, power);
}

@fragment
fn fs_main(in: VsOut, @builtin(front_facing) is_front: bool) -> @location(0) vec4<f32> {
    let tex = textureSample(t_diffuse, s_diffuse, in.uv);
    let alpha = tex.a * mat.base_color.a * in.vcol.a;
    let detail_flags = u32(mat.detail.z + 0.5);
    let wire_cutout = (detail_flags & 8u) != 0u;
    let foliage = (detail_flags & 16u) != 0u;
    let alpha_width = max(fwidth(alpha), 1e-4);
    var out_alpha = 1.0;
    if (MAP_MODE == 1u) {
        // shutoko-map.js: wireCoverage'ta alpha <= 0 discard; eşik varsa smoothstep, yoksa ham alfa kapsama
        if (wire_cutout && alpha <= 0.0) { discard; }
        out_alpha = select(clamp(alpha, 0.0, 1.0), smoothstep(mat.params.x, mat.params.x + alpha_width, alpha), mat.params.x > 0.0);
    } else if (MAP_MODE == 3u) {
        // 1x aynalar: a2c yok, eşikli kesme (tel çitte eşik 0 ise 0.5)
        if (alpha < select(0.5, mat.params.x, mat.params.x > 0.0)) { discard; }
    } else if (MAP_MODE != 4u) {
        // Mode 4 has no alpha test, allowing early depth writes.
        // Three.js NodeMaterial discards alpha equal to the cutoff too.
        if (mat.params.x > 0.0 && alpha <= mat.params.x) { discard; }
        if (MAP_MODE == 2u) { out_alpha = clamp(alpha, 0.0, 1.0); }
    }

    var albedo = tex.rgb * mat.base_color.rgb * in.vcol.rgb;
    if ((detail_flags & 1u) != 0u) {
        let dt_tex = textureSample(t_detail, s_diffuse, in.uv * mat.detail.xy);
        // shutoko-map.js L461: diffuseColor.rgb *= texture2D(sourceDetail, vMapUv * sourceDetailScale).rgb * 2.0
        albedo = albedo * (dt_tex.rgb * 2.0);
    }
    let v = normalize(frame.camera_pos.xyz - in.world_pos);
    var n: vec3<f32>;
    if (wire_cutout) {
        // shutoko-map.js L435: flatShading: wireCoverage — bozuk/sıfır tel çit normalleri yerine yüzey normali
        let fnrm = cross(dpdx(in.world_pos), dpdy(in.world_pos));
        let flen = length(fnrm);
        n = select(normalize(in.world_nrm), fnrm / flen, flen > 1e-8);
        if (dot(n, v) < 0.0) { n = -n; }
    } else {
        n = normalize(in.world_nrm);
        // shutoko-map.js L451: foliage (ksTree) hariç çift yüzlü arka yüz normali çevrilir
        if (!foliage && !is_front) { n = -n; }
    }
    let geo_n = n;
    // MAP_CHEAP (1x aynalar): geometri normali yeterlidir; normal-map doku
    // okuma + perturb (dpdu/dpdv) atlanır, difüz/ışık aynen korunur.
    if (!MAP_CHEAP && mat.params.w > 0.001) {
        let nm_tex = textureSample(t_normal, s_diffuse, in.uv);
        var mn = nm_tex.xyz * 2.0 - 1.0;
        // Reconstruct Z for BC5 RG normal maps (where B channel is 0 -> mn.z == -1)
        if (nm_tex.b < 0.05) {
            mn.z = sqrt(max(1.0 - dot(mn.xy, mn.xy), 0.0));
        }
        if ((detail_flags & 2u) != 0u) {
            // materials.js: temel normal + detay normal karışımı (UDN benzeri), sonra güç uygulanır
            let dn = textureSample(t_detail_normal, s_diffuse, in.uv * mat.detail.xy);
            let dxy = dn.rg * 2.0 - 1.0;
            let detail = vec3<f32>(dxy, sqrt(max(0.0, 1.0 - dot(dxy, dxy)))) * vec3<f32>(-1.0, -1.0, 1.0);
            let base = mn + vec3<f32>(0.0, 0.0, 1.0);
            mn = normalize(base * dot(base, detail) / max(base.z, 0.0001) - detail);
        }
        mn = normalize(vec3<f32>(mn.xy * mat.params.w, max(mn.z, 0.05)));
        n = perturb_normal(n, in.world_pos, in.uv, mn);
    }

    var rough = clamp(mat.emissive.w, 0.08, 1.0);
    let spec_on = select(1.0, 0.0, foliage);
    var f0 = 0.04; // map malzemelerinde metalness yok (manifest: yalnız roughness)
    // materials.js roadWaterNodes (WebGPU yolu): tek pişmiş harita okuması + rainCalculate, hazır değilken havza yedeği,
    // puddles.dds ile akış/dalgacık. Düzlük ve normal GEOMETRİ normalinden gelir.
    var road_film = 0.0;
    var road_stand = 0.0;
    var road_runoff = 0.0;
    var road_ripple = vec2<f32>(0.0);
    if ((detail_flags & 4u) != 0u && frame.road.x > 0.002) {
        let gn = geo_n;
        let flatness = smoothstep(0.986, 0.999, abs(gn.y));
        let origin = frame.road_origin.xy;
        let native = origin - in.world_pos.xz;
        let rain_uv = (in.world_pos.xz - origin) / 256.0;
        let inside = rain_uv.x >= 0.0 && rain_uv.x <= 1.0 && rain_uv.y >= 0.0 && rain_uv.y <= 1.0;
        let sampled = textureSampleLevel(t_rain_map, s_rain_map, rain_uv, 0.0).rgb;
        // NEUTRAL_RAIN: encodeNzn(0), encodeNzn(.5), encodeNzn(.5) (/255)
        let neutral = vec3<f32>(1.0, 128.0, 128.0) / 255.0;
        let texel = select(neutral, sampled, inside);
        let baked = road_rain_calculate(
            frame.road_origin.z, frame.road.y, frame.road.z, 1.0,
            road_decode_nzn(texel.r) * flatness, road_decode_nzn(texel.g), road_decode_nzn(texel.b) * 2.0 - 1.0);
        let basin = 0.52 * sin(native.x * 0.29 + native.y * 0.12) + 0.31 * sin(native.y * 0.37 - native.x * 0.16) + 0.17 * sin(native.x * 0.62 - native.y * 0.41);
        let fallback_water = smoothstep(0.36, 0.81, basin) * flatness * frame.road.z;
        let active_map = frame.road_origin.w > 0.5;
        road_film = select(frame.road.y, baked.y, active_map);
        road_stand = select(fallback_water, baked.z, active_map);
        let down = gn.xz / max(length(gn.xz), 0.04);
        let time = frame.road.w;
        let channels = vec2<f32>(dot(native, vec2<f32>(-down.y, down.x)) * 1.75, dot(native, down) * 0.08 + time * 0.16);
        road_runoff = textureSampleLevel(t_road_detail, s_road_detail, channels, 0.0).g * (1.0 - flatness) * frame.road.y;
        let ripple_uv = native * 0.13 + vec2<f32>(time * 0.055, -time * 0.037);
        road_ripple = (textureSampleLevel(t_road_detail, s_road_detail, ripple_uv, 0.0).rg - vec2<f32>(0.5)) * (road_stand * 0.16 + road_runoff * 0.033);
        albedo = albedo * (1.0 - road_film * 0.30 - road_stand * 0.15 - road_runoff * 0.075);
        let film_rough = mix(rough, min(rough, 0.33), road_film);
        rough = mix(film_rough, min(film_rough, 0.065), road_stand);
        let wet_normal = normalize(gn + vec3<f32>(road_ripple.x, 0.0, road_ripple.y));
        let blend = clamp(road_stand * 0.92 + step(0.000001, dot(road_ripple, road_ripple)) * 0.3, 0.0, 0.96);
        n = normalize(mix(n, wet_normal, blend));
    }
    let ndotv = clamp(dot(n, v), 0.0, 1.0);

    let daylight = frame.sun_dir.w;
    // Ay yönü fragment başına 1 kez normalize edilir; world_irradiance ile paylaşılır (bit-eşdeğer).
    let moon_l = normalize(frame.moon_dir.xyz);
    // ?opt=8 (fast): gece (sun_dir.w < 0.1) veya mat yüzeyde (rough > 0.78)
    // ana geçişte de 1-tap gökyüzü IBL (MAP_CHEAP yolu).
    let fast_path = (u32(frame.dbg.y) & 8u) != 0u && (daylight < 0.1 || rough > 0.78);
    // Hemisfer + ay + güneş, artı scene.environment (IBL, environmentIntensity 0.55).
    // MAP_CHEAP (1x aynalar): tek-tap gökyüzü IBL; 7-tap env_diffuse (6 sin/cos + 7 tap) atlanır.
    var ibl: vec3<f32>;
    if (MAP_CHEAP || fast_path) {
        ibl = probe_sample(n) * 0.55;
    } else {
        ibl = env_diffuse(n) * 0.55;
    }
    var lit = albedo * (world_irradiance(n, moon_l) + ibl) * frame.dark2.x;
    // IBL speküler (Schlick, pürüzlülük payıyla) + doğrudan ay/güneş GGX (ksTree/foliage speküler kapalı)
    // Sıfır-katkı eleme (bit-eşdeğer): spec_on==0 / ışık sönük / arka-yüz
    // terimleri zaten +0 toplardı; env_spec ve ggx_spec sonlu girdide
    // sonludur (rough>=0.065), atlama sonucu değiştirmez.
    // MAP_CHEAP (1x aynalar): speküler döngü (env_spec 5-tap koni + 2 GGX)
    // atlanır; difüz albedo, world_lamps difüz, emissive ve sis aynen korunur
    // (IBL difüz yukarıda tek-tap gökyüzü örneklemesine iner).
    // ?opt=8 fast_path: ana geçişte de aynı ucuz yol izlenir.
    if (!MAP_CHEAP && !fast_path && spec_on > 0.5) {
        // (1-ndotv)^5: genel pow yerine çarpımlar (Schlick fresneli; tonemap+LDR kuantada aynı).
        let fres_vh = 1.0 - ndotv;
        let fres_q = fres_vh * fres_vh;
        let fres = f0 + (max(1.0 - rough, f0) - f0) * fres_q * fres_q * fres_vh;
        lit += env_spec(reflect(-v, n), rough) * 0.55 * fres * spec_on;
        // NDL bir kez hesaplanır; guard zaten >0 gerektirdiğinden max() bit-eşdeğerdir.
        let moon_ndl = dot(n, moon_l);
        if (dot(frame.moon_rgb.rgb, vec3<f32>(1.0)) > 0.0 && moon_ndl > 0.0) {
            lit += frame.moon_rgb.rgb * moon_ndl * ggx_spec(n, v, moon_l, f0, rough) * spec_on;
        }
        let sun_ndl = dot(n, frame.sun_dir.xyz);
        if (dot(frame.sun_rgb.rgb, vec3<f32>(1.0)) > 0.0 && sun_ndl > 0.0) {
            lit += frame.sun_rgb.rgb * sun_ndl * ggx_spec(n, v, frame.sun_dir.xyz, f0, rough) * spec_on;
        }
    }

    // Oyuncu farları: scene.js SpotLight x2 (alignSourceHeadlights rengi beyaz, gölgesiz)
    if (frame.headlight_pos.w > 0.01) {
        let fwd = normalize(frame.headlight_dir.xyz);
        let right = normalize(cross(fwd, vec3<f32>(0.0, 1.0, 0.0)));
        let e = headlight_irradiance(in.world_pos, n, fwd, right, frame.headlight_pos.w);
        let hl_color = vec3<f32>(1.0);
        lit += albedo * hl_color * (e / 3.14159265);
        // MAP_CHEAP (1x aynalar): far difüzü korunur, GGX speküler atlanır.
        // e==0 veya foliage (spec 0) iken terim zaten +0 olurdu (bit-eşdeğer); normalize+GGX atlanır.
        if (!MAP_CHEAP && e > 0.0 && spec_on > 0.5) {
            let hl_l = normalize(frame.headlight_pos.xyz - in.world_pos);
            lit += hl_color * e * ggx_spec(n, v, hl_l, f0, rough) * spec_on;
        }
    }
    // Uzak multiplayer farı: en yakın ışıklı uzak R35 (900 / 1700 cd).
    if (frame.remote_hl_pos.w > 0.01) {
        let rfwd = normalize(frame.remote_hl_dir.xyz);
        let rright = normalize(cross(rfwd, vec3<f32>(0.0, 1.0, 0.0)));
        let re = headlight_irradiance_at(in.world_pos, n, frame.remote_hl_pos.xyz, rfwd, rright, frame.remote_hl_dir.w, frame.remote_hl_pos.w);
        lit += albedo * (re / 3.14159265);
        if (!MAP_CHEAP && re > 0.0 && spec_on > 0.5) {
            let rhl_l = normalize(frame.remote_hl_pos.xyz - in.world_pos);
            lit += re * ggx_spec(n, v, rhl_l, f0, rough) * spec_on;
        }
    }

    lit += world_lamps(in.world_pos, n, v, albedo, vec3<f32>(f0), 1.0, rough, spec_on, false, vec3<f32>(0.0));

    // Emissive: 717 Tokyo buildings, highway signs, tunnel lights (emissiveMap when present)
    let emissive_scale = mix(1.0, mat.detail.w, daylight);
    if (mat.params.z > 0.5) {
        let em_tex = textureSample(t_emissive, s_diffuse, in.uv);
        lit += em_tex.rgb * mat.emissive.rgb * emissive_scale * frame.dark3.z; // ?dark ampul/tabela/pencere
    }

    // three FogExp2: 1 − exp(−(yoğunluk·derinlik)²), derinlik = görüş uzayı z
    let depth = 1.0 / in.clip_pos.w;
    let fog_f = 1.0 - exp(-(frame.fog.w * frame.fog.w) * depth * depth);
    let final_col = mix(lit, frame.fog.rgb, fog_f);
    return vec4<f32>(final_col, out_alpha);
}

// Exterior surfaces receive world lamps without cabin occlusion.
fn cabin_gaps(origin: vec3<f32>) -> mat2x3<f32> { return mat2x3<f32>(); }
fn cabin_lamp_visibility(origin: vec3<f32>, dir: vec3<f32>, dist: f32, gaps: mat2x3<f32>) -> f32 { return 1.0; }
