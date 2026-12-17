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
    road: vec4<f32>,
    road_origin: vec4<f32>,
    flame_anim: vec4<f32>,
    remote_hl_pos: vec4<f32>, // xyz = world headlight center, w = power 0.0 / 900.0 / 1700.0
    remote_hl_dir: vec4<f32>, // xyz = forward unit vec, w = half-width
    dbg: vec4<f32>, // ÖLÇÜM (car.wgsl): düzen eşleşmesi için eklendi, bu shader okumaz
    dark2: vec4<f32>, // ?dark: x = gece ortam dolgusu çarpanı (hemisfer/ay/IBL), y = lamba şiddeti; kapalıyken 1.0
    dark3: vec4<f32>, // ?dark: x = kabin ortamı, y = araç dış gövde, z = harita emissive, w = kabine giren lamba (kapalıyken 1)
};

// 1x mirror traffic pipeline sets this to true: skips the 7-tap env_diffuse +
// 5-tap env_spec cone loops (12 cube taps). Analytic sun/moon GGX +
// world_lamps + emissive/brake/headlights stay, so mirror silhouettes and
// car lights are identical.
override TRAFFIC_CHEAP: bool = false;

// world-environment.js: Hemisphere + Moonlight + Sunlight, Three.js difüz BRDF (albedo/π). Işık renk×şiddet CPU'da hazırlanır.
fn world_irradiance(n: vec3<f32>) -> vec3<f32> {
    let h = mix(frame.hemi_ground.rgb, frame.hemi_sky.rgb, n.y * 0.5 + 0.5);
    let m = frame.moon_rgb.rgb * max(dot(n, normalize(frame.moon_dir.xyz)), 0.0);
    let s = frame.sun_rgb.rgb * max(dot(n, frame.sun_dir.xyz), 0.0);
    return (h + m + s) / 3.14159265;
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
    let alpha = rough * rough;
    let a2 = alpha * alpha;
    let h = normalize(l + v);
    let nl = clamp(dot(n, l), 0.0, 1.0);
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



struct TrafficMatUniform {
    base_color: vec4<f32>,   // rgba
    emissive: vec4<f32>,     // rgb, w = roughness
    flags: vec4<f32>,        // x = is_paint, y = is_glass, z = is_brake, w = is_headlight_or_tail
    detail: vec4<f32>,       // x = uv tekrarı, y = karışım miktarı (acMaterialDetail)
};

@group(0) @binding(0) var<uniform> frame: FrameUniform;

@group(1) @binding(0) var<uniform> mat: TrafficMatUniform;
@group(1) @binding(1) var t_diffuse: texture_2d<f32>;
@group(1) @binding(2) var s_diffuse: sampler;
@group(1) @binding(3) var t_detail: texture_2d<f32>;

struct VsIn {
    @location(0) pos: vec3<f32>,
    @location(1) nrm: vec3<f32>,
    @location(2) uv: vec2<f32>,
    // Per-instance mat4 + color_brake
    @location(3) col0: vec4<f32>,
    @location(4) col1: vec4<f32>,
    @location(5) col2: vec4<f32>,
    @location(6) col3: vec4<f32>,
    @location(7) color_brake: vec4<f32>,
};

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) world_nrm: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color_brake: vec4<f32>,
};

@vertex
fn vs_main(in: VsIn) -> VsOut {
    let model = mat4x4<f32>(in.col0, in.col1, in.col2, in.col3);
    let wp = (model * vec4<f32>(in.pos, 1.0)).xyz;
    let wn = normalize((model * vec4<f32>(in.nrm, 0.0)).xyz);
    var out: VsOut;
    out.clip_pos = frame.view_proj * vec4<f32>(wp, 1.0);
    out.world_pos = wp;
    out.world_nrm = wn;
    out.uv = in.uv;
    out.color_brake = in.color_brake;
    return out;
}

fn aces_tonemap(x: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}


// scene.js createHeadlights: iki SpotLight (x=±0.6, y=0.65, z=-2), 0xdcecff, decay 1.5, mesafe 150, penumbra 0.65,
// düşük 900 cd / 0.27 rad, uzun 1700 cd / 0.40 rad (Three.js getDistanceAttenuation + getSpotAttenuation).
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
                let falloff = 1.0 / max(pow(dist, 1.5), 0.01);
                let r4 = pow(dist / 150.0, 4.0);
                let window = pow(clamp(1.0 - r4, 0.0, 1.0), 2.0);
                total += power * spot * falloff * window * max(dot(n, ldir), 0.0);
            }
        }
    }
    return total;
}

fn headlight_irradiance(world_pos: vec3<f32>, n: vec3<f32>, fwd: vec3<f32>, right: vec3<f32>, power: f32) -> f32 {
    return headlight_irradiance_at(world_pos, n, frame.headlight_pos.xyz, fwd, right, frame.hemi_ground.w, power);
}

@fragment
fn fs_main(in: VsOut, @builtin(front_facing) is_front: bool) -> @location(0) vec4<f32> {
    let tex = textureSample(t_diffuse, s_diffuse, in.uv);
    // Three.js normal_fragment_begin (çift yüzlü): arka yüz normali çevrilir (map.wgsl ile aynı).
    let n = normalize(in.world_nrm) * select(-1.0, 1.0, is_front);
    let v = normalize(frame.camera_pos.xyz - in.world_pos);
    let ndotv = max(dot(n, v), 0.0);

    // TrafficFleet.prepareWindow replaces blended cabin glazing with opaque,
    // untextured glazing. Source opaque windows and lamp covers keep their textures.
    var albedo = select(tex.rgb * mat.base_color.rgb, mat.base_color.rgb, mat.flags.y > 0.5);
    if (mat.flags.x > 0.5) {
        albedo *= in.color_brake.rgb;
    }

    // KN5 acMaterialDetail (traffic-fleet.js applyAcMaterialDetails): AO tabanı sRGB uzayında
    // gerçek renkle çarpılır. JS: mix(OETF(base), clamp(OETF(base)*detay*2), miktar) + EOTF.
    // Burada car.wgsl ile aynı gama 2.2 yaklaşıklığı kullanılır.
    if (mat.detail.y > 0.001) {
        let d_tex = textureSample(t_detail, s_diffuse, in.uv * mat.detail.x);
        let base_srgb = pow(max(albedo, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2));
        let det_srgb = pow(max(d_tex.rgb, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2));
        let mixed_srgb = mix(base_srgb, clamp(base_srgb * det_srgb * 2.0, vec3<f32>(0.0), vec3<f32>(1.0)), mat.detail.y);
        albedo = pow(max(mixed_srgb, vec3<f32>(0.0)), vec3<f32>(2.2));
    }

    // traffic-fleet.js: malzeme MeshStandard (metalness yok, kaynak pürüzlülüğü), harita ile aynı Three.js PBR
    let rough = clamp(mat.emissive.w, 0.08, 1.0);
    let f0 = 0.04;
    let ndotv_c = clamp(dot(n, v), 0.0, 1.0);
    var lit = albedo * world_irradiance(n) * frame.dark2.x;
    if (!TRAFFIC_CHEAP) {
        lit += albedo * (env_diffuse(n) * 0.55) * frame.dark2.x;
    }
    let fres = f0 + (max(1.0 - rough, f0) - f0) * pow(1.0 - ndotv_c, 5.0);
    if (!TRAFFIC_CHEAP) {
        lit += env_spec(reflect(-v, n), rough) * 0.55 * fres;
    }
    let moon_l = normalize(frame.moon_dir.xyz);
    // Sıfır-katkı eleme (bit-eşdeğer): sönük ışık / arka-yüz terimleri zaten
    // +0 toplardı (rough>=0.08 → ggx_spec sonlu); atlama sonucu değiştirmez.
    if (dot(frame.moon_rgb.rgb, vec3<f32>(1.0)) > 0.0 && dot(n, moon_l) > 0.0) {
        lit += frame.moon_rgb.rgb * max(dot(n, moon_l), 0.0) * ggx_spec(n, v, moon_l, f0, rough);
    }
    if (dot(frame.sun_rgb.rgb, vec3<f32>(1.0)) > 0.0 && dot(n, frame.sun_dir.xyz) > 0.0) {
        lit += frame.sun_rgb.rgb * max(dot(n, frame.sun_dir.xyz), 0.0) * ggx_spec(n, v, frame.sun_dir.xyz, f0, rough);
    }

    // Oyuncu farları (map.wgsl ile aynı SpotLight modeli)
    if (frame.headlight_pos.w > 0.01) {
        let fwd = normalize(frame.headlight_dir.xyz);
        let right = normalize(cross(fwd, vec3<f32>(0.0, 1.0, 0.0)));
        let e = min(headlight_irradiance(in.world_pos, n, fwd, right, frame.headlight_pos.w) * 0.55, 8.0);
        lit += albedo * (e / 3.14159265);
        let hl_l = normalize(frame.headlight_pos.xyz - in.world_pos);
        lit += e * ggx_spec(n, v, hl_l, f0, rough);
    }
    // Uzak multiplayer farı (900 / 1700 cd).
    if (frame.remote_hl_pos.w > 0.01) {
        let rfwd = normalize(frame.remote_hl_dir.xyz);
        let rright = normalize(cross(rfwd, vec3<f32>(0.0, 1.0, 0.0)));
        let re = min(headlight_irradiance_at(in.world_pos, n, frame.remote_hl_pos.xyz, rfwd, rright, frame.remote_hl_dir.w, frame.remote_hl_pos.w) * 0.55, 8.0);
        lit += albedo * (re / 3.14159265);
        let rhl_l = normalize(frame.remote_hl_pos.xyz - in.world_pos);
        lit += re * ggx_spec(n, v, rhl_l, f0, rough);
    }

    lit += world_lamps(in.world_pos, n, v, albedo, vec3<f32>(f0), 1.0, rough, 1.0, false, vec3<f32>(0.0));

    // Headlights / taillights / brake lights
    // traffic-fleet.js lampIntensity: fren yalnız frende; far/kuyruk yalnız gece (daylight<0.55).
    // Renk tonu referansla aynı (#fff2dc / #ff2417); şiddet bilinçli artırıldı: 1.3
    // o mesafede (10-30m) okunmuyordu (JS A/B: jsref-*.png). Fren/kuyruk oranı (2x) korundu.
    var em = mat.emissive.rgb;
    let night = frame.sun_dir.w < 0.55;
    if (mat.flags.z > 0.5) {
        if (in.color_brake.w > 0.5) { em += vec3<f32>(10.0, 0.176, 0.086); }
        // Fren lens parçası gece frende değilken de kuyruk lambası olarak yanar (yoksa araç arkası lambasız görünür).
        else if (night && mat.flags.w > 0.5) { em += vec3<f32>(5.0, 0.088, 0.043); } // flags.w=1: kuyruk+stop; 0: yalnız fren (üçüncü stop)
    } else if (night && mat.flags.w > 1.5) {
        em += vec3<f32>(1.3, 1.1543, 0.9304);
    } else if (night && mat.flags.w > 0.5) {
        em += vec3<f32>(5.0, 0.088, 0.043);
    }
    lit *= pow(max(frame.dark3.y, 0.01), 0.6); // ?dark: trafik gövdesi gece kısma (gündüz/kapalı = 1)
    lit += em;

    let depth = 1.0 / in.clip_pos.w;
    let fog_f = 1.0 - exp(-(frame.fog.w * frame.fog.w) * depth * depth);
    let final_col = mix(lit, frame.fog.rgb, fog_f);
    return vec4<f32>(final_col, 1.0);
}

// Exterior surfaces receive world lamps without cabin occlusion.
fn cabin_gaps(origin: vec3<f32>) -> mat2x3<f32> { return mat2x3<f32>(); }
fn cabin_lamp_visibility(origin: vec3<f32>, dir: vec3<f32>, dist: f32, gaps: mat2x3<f32>) -> f32 { return 1.0; }
