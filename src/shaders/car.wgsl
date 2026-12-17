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
    // Egzoz alevi animasyonu (renderer.rs flame_anim = exhaust-flames.js update):
    // x = kare karışımı, y = kare0 indisi, z = boy ölçeği (.4–1), w = zarf.
    // (DDS kare dokuları + SpotLight bağlanana kadar prosedürel çekirdek;
    // gereken tarayıcı/lib çağrıları rapor bölümündedir.)
    // Not: shadow_view_proj/road/road_origin Rust tamponunda bu alanın
    // önündedir; buradaki WGSL bildirimi öneki korur, uzak far alanları
    // Rust ile aynı kuyruk ofsetindedir.
    shadow_view_proj: mat4x4<f32>,
    road: vec4<f32>,
    road_origin: vec4<f32>,
    flame_anim: vec4<f32>,
    remote_hl_pos: vec4<f32>, // xyz = world headlight center, w = power 0.0 / 900.0 / 1700.0
    remote_hl_dir: vec4<f32>, // xyz = forward unit vec, w = half-width
    dbg: vec4<f32>, // ÖLÇÜM: x = draw_mask (f32, tam sayı), yzw = 0 (mask=0 iken davranış birebir aynı)
    dark2: vec4<f32>, // ?dark: x = gece ortam dolgusu çarpanı, y = lamba şiddeti (kapalıyken 1), z = LCD rakam çarpanı, w = panel/düğme/ibre çarpanı (>0 = ?dark açık, 0 = kapalı)
    dark3: vec4<f32>, // ?dark: x = kabin ortamı, y = araç dış gövde, z = harita emissive, w = kabine giren lamba (kapalıyken 1)
};

// world-environment.js: Hemisphere + Moonlight + Sunlight, Three.js difüz BRDF (albedo/π). Işık renk×şiddet CPU'da hazırlanır.
fn world_irradiance(n: vec3<f32>) -> vec3<f32> {
    let h = mix(frame.hemi_ground.rgb, frame.hemi_sky.rgb, n.y * 0.5 + 0.5);
    let m = frame.moon_rgb.rgb * max(dot(n, normalize(frame.moon_dir.xyz)), 0.0);
    let s = frame.sun_rgb.rgb * max(dot(n, frame.sun_dir.xyz), 0.0);
    return (h + m + s) / 3.14159265;
}



struct CarMaterialUniform {
    base_color: vec4<f32>,   // rgba
    emissive: vec4<f32>,     // rgb, w = roughness
    pbr: vec4<f32>,          // x = metallic, y = alpha_test, z = decal_mode (skin3), w = is_mirror
    paint: vec4<f32>,        // rgb = car paint color, w = is_glass
    detail: vec4<f32>,       // x = detail_repeat, y = detail_amount, z = is_interior, w = unused
    flags: vec4<f32>,        // normal map, metallic/roughness map, lamp kind, emission override
    glass_optics: vec4<f32>, // IOR, F0, F90, thickness multiplier
    glass_tint: vec4<f32>,   // profile fix, saturation, diffuse multiplier, stock opacity
};

struct CarTransformUniform {
    model: mat4x4<f32>,
    lamps: vec4<f32>,
    lamps2: vec4<f32>,
    paint: vec4<f32>, // rgb = remote paint, w = 1.0 if remote else 0.0
};

@group(0) @binding(0) var<uniform> frame: FrameUniform;
@group(0) @binding(3) var t_probe: texture_cube<f32>;
// s_probe world_lights.wgsl'de bildirilir (@group(0) @binding(4); tek bildirim kuralı).
@group(0) @binding(5) var t_water: texture_2d<f32>;
@group(0) @binding(8) var t_car_wet: texture_2d<f32>;

// webgpu/cabin-lighting.js: cam izdüşümlü güneş/ay/lamba görünürlüğü ve 12×10×16 ortam ızgarası
struct CabinUniform {
    world_to_cabin: mat4x4<f32>,
    amb_min: vec4<f32>,
    amb_size: vec4<f32>,
    params: vec4<f32>,
    planes: array<vec4<f32>, 18>,
    rects: array<vec4<f32>, 6>,
    fill: array<vec4<f32>, 17>, // ?dark: ibre kümesi / EVC konumu (w=1 geçerli), fill[2].x = şiddet, [3] kadran merkezi (w=1), [4] kadran normali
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
    // ?dark gösterge dolgu ışığı: kümeden/EVC'den kısa menzilli, döngüsüz, yumuşak (sarma difüz). Gece ağırlıklı; şiddet 0 iken yok.
    var fill = vec3<f32>(0.0);
    let fk = cabin.fill[2].x;
    if (fk > 0.0) {
        let night = clamp(1.0 - frame.sun_dir.w, 0.0, 1.0);
        let d0 = cabin.fill[0].xyz - pos;
        let r0 = dot(d0, d0);
        // (eski geniş kırmızı dolgu kapatıldı: tüm torpidoyu kahverengi-kırmızı yıkıyordu; yalnız aşağıdaki dar kenar ışığı kalır)
        let d1 = cabin.fill[1].xyz - pos;
        let r1 = dot(d1, d1);
        fill += vec3<f32>(0.55, 0.75, 1.0) * 0.5 * (max(dot(n, d1 * inverseSqrt(r1 + 1.0e-6)) + 0.35, 0.0) / 1.35) / (r1 + 0.05) * cabin.fill[1].w;
        fill *= fk * 0.02 * night * ao;
    }
    // ?dark: kabin ortamı mutlak çarpan (dark3.x); dünya ortamından bağımsız.
    return ((hemi + ibl) * ao + direct / 3.14159265) * frame.dark3.x + fill;
}

const DIAL_L: f32 = 0.6; // gece kadran disklerinin ortalama parlaklığı (Emre 2026-12-17: kırmızı sızma dört kez kısıldı, 7.0 → 3.5 → 2.0 → 1.0 → 0.6)
const NEEDLE_L: f32 = 0.05;
const DIAL_SPEC_K: f32 = 0.28;
const DIAL_SPEC_EXP: f32 = 24.0; // ?dark ibre sızma ışığı (ölçümle ayarlanır)
@group(1) @binding(0) var<uniform> mat: CarMaterialUniform;
@group(1) @binding(1) var t_diffuse: texture_2d<f32>;
@group(1) @binding(2) var s_diffuse: sampler;
@group(1) @binding(3) var t_detail: texture_2d<f32>;
@group(1) @binding(4) var t_normal: texture_2d<f32>;
@group(1) @binding(5) var t_mr: texture_2d<f32>;

@group(2) @binding(0) var<uniform> xform: CarTransformUniform;

struct VsIn {
    @location(0) pos: vec3<f32>,
    @location(1) nrm: vec3<f32>,
    @location(2) uv: vec2<f32>,
};

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) world_nrm: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) local_pos: vec3<f32>,
};

@vertex
fn vs_main(in: VsIn) -> VsOut {
    let wp = (xform.model * vec4<f32>(in.pos, 1.0)).xyz;
    let wn = normalize((xform.model * vec4<f32>(in.nrm, 0.0)).xyz);
    var out: VsOut;
    out.clip_pos = frame.view_proj * vec4<f32>(wp, 1.0);
    out.world_pos = wp;
    out.world_nrm = wn;
    out.uv = in.uv;
    out.local_pos = in.pos;
    return out;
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

fn dusk_env_sample(r: vec3<f32>) -> vec3<f32> {
    let h = clamp(r.y, 0.0, 1.0);
    let horizon = vec3<f32>(0.24, 0.18, 0.20);
    let zenith = vec3<f32>(0.035, 0.045, 0.080);
    let ground = vec3<f32>(0.035, 0.040, 0.052);
    let sky = mix(horizon, zenith, pow(h, 0.5));
    return select(ground, sky, r.y >= 0.0);
}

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

// Uzak multiplayer farı (map.wgsl ile aynı SpotLight modeli, hafif difüz):
// R35 gövdesi arkadaşının farlarıyla da aydınlanır.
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
    return max(total, 0.0);
}


// mirror-water.js (CSP accRainMirrorDrops_ps): 4-octave moving raindrop field for side mirrors
fn m_cell(id: vec2<f32>, seed: f32) -> vec4<f32> {
    var p3 = fract(vec3<f32>(id.x + seed * 37.1, id.y + seed * 17.3, seed + id.x * 3.7) * 0.1031);
    p3 += dot(p3, p3.yzx + 19.19);
    return fract(vec4<f32>((p3.x + p3.y) * p3.z, (p3.x + p3.z) * p3.y, (p3.y + p3.z) * p3.x, p3.x + p3.y + p3.z));
}

fn m_noise(p_in: vec2<f32>, seed: f32) -> vec4<f32> {
    let p = p_in * 4.0 + vec2<f32>(seed * 17.0);
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = m_cell(i, seed);
    let b = m_cell(i + vec2<f32>(1.0, 0.0), seed);
    let c = m_cell(i + vec2<f32>(0.0, 1.0), seed);
    let d = m_cell(i + vec2<f32>(1.0, 1.0), seed);
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn m_octave(base: vec2<f32>, amp: f32, rain: f32, seed: f32) -> vec2<f32> {
    let n = m_noise(base * vec2<f32>(amp, amp * 0.05), seed).x * 8.0;
    let i = floor(n);
    let f = fract(n);
    let j = i + 1.0;
    let c1 = base * vec2<f32>(20.0 * amp, amp) + vec2<f32>(sin(3.0 * i), cos(7.0 * i));
    let c2 = base * vec2<f32>(20.0 * amp, amp) + vec2<f32>(sin(3.0 * j), cos(7.0 * j));
    let a = m_noise(c1, seed);
    let b = m_noise(c2, seed);
    let t = clamp((f - 0.1 * dot(a - b, vec4<f32>(1.0)) - 0.2) * (5.0 / 3.0), 0.0, 1.0);
    let s = t * t * (3.0 - 2.0 * t);
    let w = mix(a.w, b.w, s) * (0.7 + 0.3 * pow(clamp(rain, 0.0, 1.0), 0.4));
    return vec2<f32>(clamp((w - 0.6) * 10.0, 0.0, 1.0), s);
}

// Opaque surfaces never discard, allowing early depth rejection.
override SOLID_CAR: bool = false;
// Only ordinary opaque, lit surfaces use the two specialized pipelines.
override LIT_SURFACE: bool = false;
override CABIN_RECEIVER: bool = false;

@fragment
fn fs_main(in: VsOut, @builtin(front_facing) is_front: bool) -> @location(0) vec4<f32> {
    // ÖLÇÜM: draw_mask bitleri (u32(f32) ile; mask=0 iken tüm kapılar açık = eski davranış).
    let dbg = u32(frame.dbg.x);
    let opt = u32(frame.dbg.y); // ?opt= deney bayrakları (0 iken varsayılan yol birebir aynı)
    let tex = textureSample(t_diffuse, s_diffuse, in.uv);

    // Remote car: mirrors stay dark (no live mirror passes for FPS).
    if (xform.paint.w > 0.5 && !LIT_SURFACE && mat.pbr.w > 0.5) {
        return vec4<f32>(0.012, 0.012, 0.015, 1.0);
    }
    // Live mirror surface: sample HDR mirror render target directly (+ MirrorWater on side mirrors when raining)
    if (!LIT_SURFACE && mat.pbr.w > 0.5) {
        var muv = vec2<f32>(1.0 - in.uv.x, 1.0 - in.uv.y);
        let rain = frame.weather.x;
        // mat.pbr.w: 1 = interior_Mirror (kuru kalır), 2/3 = yan aynalar (yağmur alır)
        if (mat.pbr.w > 1.5 && rain > 0.002) {
            let seed = mat.pbr.w * 3.1;
            var ruv = vec2<f32>(in.uv.x * 4.0, -in.uv.y);
            ruv.y -= 0.5 * ((frame.camera_pos.w * 0.35) % 64.0);
            let o1 = m_octave(ruv, 0.127, rain, seed);
            let o2 = m_octave(ruv, 0.371, rain, seed);
            let o3 = m_octave(ruv, 1.139, rain, seed);
            let o4 = m_octave(ruv, 3.371, rain, seed);
            let noise = 0.35 * (o1.x + o1.y * o2.x + o1.y * o3.x + o1.y * o1.y * o4.x);
            let gate = smoothstep(0.0, 0.05, rain);
            let drop_a = clamp(noise * (1.0 + rain) * gate, 0.0, 0.85);
            let refract_off = vec2<f32>(o2.y - 0.5, o3.y - 0.5) * 0.025 * drop_a;
            let sharp = textureSample(t_diffuse, s_diffuse, clamp(muv + refract_off, vec2<f32>(0.002), vec2<f32>(0.998))).rgb;
            let blur = (
                textureSample(t_diffuse, s_diffuse, clamp(muv + vec2<f32>(0.014, 0.024), vec2<f32>(0.002), vec2<f32>(0.998))).rgb +
                textureSample(t_diffuse, s_diffuse, clamp(muv + vec2<f32>(-0.014, 0.024), vec2<f32>(0.002), vec2<f32>(0.998))).rgb +
                textureSample(t_diffuse, s_diffuse, clamp(muv + vec2<f32>(0.014, -0.024), vec2<f32>(0.002), vec2<f32>(0.998))).rgb +
                textureSample(t_diffuse, s_diffuse, clamp(muv + vec2<f32>(-0.014, -0.024), vec2<f32>(0.002), vec2<f32>(0.998))).rgb
            ) * 0.25;
            let col = mix(sharp, blur + frame.sky_top.rgb * 0.12, drop_a * 0.65) * vec3<f32>(0.7230, 0.7913, 0.8550);
            return vec4<f32>(col, 1.0);
        }
        // car-model.js: MeshBasicMaterial({color: 0xdde6ee, toneMapped:false, map: hedef}) — sRGB 0xdde6ee doğrusal çarpan
        let col = textureSample(t_diffuse, s_diffuse, muv).rgb * vec3<f32>(0.7230, 0.7913, 0.8550);
        return vec4<f32>(col, 1.0);
    }

    // The projected LCD digits can be only a few pixels high. Integrate
    // glyph coverage across the pixel, preserving straight alpha for blending.
    if (!SOLID_CAR && mat.flags.w == 4.0) {
        let dx = dpdx(in.uv);
        let dy = dpdy(in.uv);
        var coverage = 0.0;
        var color = vec3<f32>(0.0);
        for (var y = 0; y < 4; y++) {
            for (var x = 0; x < 4; x++) {
                let offset = (vec2<f32>(f32(x), f32(y)) + 0.5) / 4.0 - 0.5;
                let glyph = textureSampleLevel(t_diffuse, s_diffuse, in.uv + dx * offset.x + dy * offset.y, 0.0);
                coverage += glyph.a;
                color += glyph.rgb * glyph.a;
            }
        }
        let alpha = coverage / 16.0;
        if (alpha < mat.pbr.y) { discard; }
        return vec4<f32>(color / coverage * mat.emissive.rgb, alpha); // LCD rakamları: canlıdaki renk (Emre 2026-12-17)
    }

    let alpha = tex.a * mat.base_color.a;
    if (!SOLID_CAR && mat.pbr.y > 0.0 && alpha < mat.pbr.y) {
        discard;
    }

    if (!LIT_SURFACE && mat.flags.w > 2.5) {
        // interior_nav (car-model.js L1233, webgpu/materials.js L375): displayUv = fract(vMapUv)
        // display_sampler ClampToEdge olduğu için [0,1] dışındaki GLB UV'leri fract() ile sarılır.
        let nav_uv = fract(in.uv);
        if (frame.car_lamps2.x > 0.5) {
            let rcol = textureSample(t_detail, s_diffuse, nav_uv).rgb;
            return vec4<f32>(rcol * 0.85, 1.0);
        }
        if (frame.car_lamps3.z > 0.5) {
            let pcol = textureSample(t_diffuse, s_diffuse, nav_uv).rgb;
            return vec4<f32>(pcol * 0.85, 1.0);
        }
    } else if (!LIT_SURFACE && mat.flags.w > 1.5) {
        var pc = tex.rgb * mat.emissive.rgb;
        // Gece panel çarpanı (dark2.w); LCD/vites mavi zemini canlıdaki renk ve parlaklıkta kalır (Emre 2026-12-17).
        if (frame.dark2.w > 0.0 && !(pc.b > 2.5 * max(pc.r, pc.g))) { pc *= frame.dark2.w; }
        return vec4<f32>(pc, alpha);
    }
    // Exhaust backfire flames (lamp_kind == 15): 0 cost when not firing.
    // exhaust-flames.js update(): zarf + boy ölçeği CPU'da (flame_anim),
    // şerit daralması `y * (.25 + .75 * sin(pi * along))` (L27) burada
    // radyal alfa olarak uygulanır (düz quad geometri korunur).
    if (!SOLID_CAR && u32(mat.flags.z) == 15u) {
        let fl = frame.car_lamps3.w;
        if (fl <= 0.005) { discard; }
        let anim = frame.flame_anim;
        let along = clamp(in.uv.x, 0.0, 1.0);
        // Dinamik boy: `length = LSIZE * SIZE_MULT * (.4 + .6 * envelope)` (L48)
        if (along > anim.z) { discard; }
        let span = clamp(along / max(anim.z, 0.001), 0.0, 1.0);
        let taper = 0.25 + 0.75 * sin(3.14159265 * span);
        let radial = abs(in.uv.y * 2.0 - 1.0) / max(taper, 0.05);
        let flicker = 0.78 + 0.22 * sin(frame.camera_pos.w * 75.0 + along * 14.0);
        let core = (1.0 - smoothstep(0.0, 0.55, radial)) * (1.0 - smoothstep(0.0, 0.38, along));
        let plume = (1.0 - smoothstep(0.0, 0.95, radial)) * smoothstep(0.0, 0.12, along) * (1.0 - smoothstep(0.25, 1.0, along));
        let col = vec3<f32>(0.45, 0.72, 1.0) * core * 6.5 + vec3<f32>(1.0, 0.38, 0.06) * plume * 4.2;
        let a = clamp((core + plume) * fl * flicker, 0.0, 1.0);
        if (a < 0.01) { discard; }
        return vec4<f32>(col * fl * flicker, a);
    }
    var n = normalize(in.world_nrm);
    // Three.js normal_fragment_begin (çift yüzlü): arka yüz normali çevrilir (map.wgsl ile aynı).
    if (!is_front) { n = -n; }
    if (mat.flags.x > 0.5 && (dbg & 524288u) == 0u) {
        let nm_tex = textureSample(t_normal, s_diffuse, in.uv);
        let mn = normalize(nm_tex.xyz * 2.0 - 1.0);
        n = perturb_normal(n, in.world_pos, in.uv, mn);
    }
    let v = normalize(frame.camera_pos.xyz - in.world_pos);
    let ndotv = max(dot(n, v), 0.0);

    // CSP smGlass opacity and the stock Kunos diffuse alpha from webgpu/materials.js.
    var opacity = alpha;
    let glass = !LIT_SURFACE && mat.paint.w > 0.5;
    let sm_glass = glass && mat.glass_optics.x > 0.0;
    if (glass) {
        opacity = tex.a * mat.glass_tint.w;
        if (sm_glass) {
            let cos_v = clamp(abs(dot(n, v)), 0.0, 1.0);
            let ior = mat.glass_optics.x;
            let fresnel = mix(mat.glass_optics.y, mat.glass_optics.z, pow(1.0 - cos_v, 5.0));
            let grazing = step(0.5, mat.glass_tint.x / max(cos_v, 1e-6));
            let reflectance = pow(clamp(fresnel * (1.0 + grazing), 0.0, 1.0), 1.8);
            let v_alpha = tex.a * 0.99;
            let depth = pow(clamp(v_alpha - pow(v_alpha, 4.0), 0.0, 1.0), 0.84) * 0.61;
            let thickness = depth * mat.glass_optics.w / max(1.0 - tex.a, 1e-7);
            let cos_t = sqrt(max(0.0, 1.0 - (1.0 - cos_v * cos_v) / (ior * ior)));
            let absorbed = 1.0 - exp(-thickness / max(cos_t, 0.001));
            opacity = clamp(absorbed + (1.0 - absorbed) * reflectance + grazing, 0.0, 1.0);
        }
    }

    // Body paint (skin3 black metallic * AO map) or standard diffuse.
    // Remote R35'ler peer pose rengini (xform.paint, w = 1) kullanır. Decal
    // bayrağı (mat.pbr.z) yerli kaplama seçiminden bağımsızdır: car_loader
    // skin3 için her zaman 1 yazar, build_remote_skin uzak gövde grubunda 1'e
    // zorlar (AOBODY3'süz kaplamada şeffaf yedek dokuyla düz boya). Böylece
    // uzak boya, yerli oyuncu hangi kaplamayı seçerse seçsin aynı karışımdan
    // geçer: alfa 0 gövde boyası, 1 çıkartma (materials.js decalMode).
    var albedo: vec3<f32>;
    let is_remote_paint = xform.paint.w > 0.5;
    if (mat.pbr.z > 0.5 && mat.pbr.z < 1.5) {
        // Skin AOBODY3 çıkartma-only (alfa = kapsam): alfa 0 gövde boyası, 1 çıkartma (materials.js decalMode)
        let body_paint = select(mat.paint.rgb, xform.paint.rgb, is_remote_paint);
        albedo = mix(body_paint, tex.rgb, tex.a);
    } else {
        albedo = tex.rgb * mat.base_color.rgb;
    }

    if (sm_glass) {
        let luminance = dot(albedo, vec3<f32>(0.2126, 0.7152, 0.0722));
        albedo = mix(vec3<f32>(luminance), albedo, mat.glass_tint.y) * mat.glass_tint.z;
    }

    // AC txDetail / acMaterialDetail in sRGB space (smooth suede grain matching map093-1.png)
    if (mat.detail.y > 0.001 && (dbg & 524288u) == 0u) {
        let d_tex = textureSample(t_detail, s_diffuse, in.uv * mat.detail.x);
        let base_srgb = pow(max(albedo, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2));
        let det_srgb = pow(max(d_tex.rgb, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2));
        // car-model.js applyAcMaterialDetail: mix(base, clamp(base*detail*2), amount)
        let mixed_srgb = mix(base_srgb, clamp(base_srgb * det_srgb * 2.0, vec3<f32>(0.0), vec3<f32>(1.0)), mat.detail.y);
        albedo = pow(max(mixed_srgb, vec3<f32>(0.0)), vec3<f32>(2.2));
        if (mat.pbr.z > 1.5) {
            // corbonHOOD (materials.js acDecalOverDetail): alfa 0 karbon detayı, 1 çıkartma
            let decal_srgb = pow(max(tex.rgb, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2));
            albedo = pow(max(mix(clamp(det_srgb, vec3<f32>(0.0), vec3<f32>(1.0)), decal_srgb, tex.a), vec3<f32>(0.0)), vec3<f32>(2.2));
        }
    }

    let is_interior = mat.detail.z > 0.5;
    // Generic-named dashboard/gauge materials still belong to the cabin when
    // their mesh is a cabin-light receiver. Keep player headlights out of them.
    let is_cabin_surface = is_interior || mat.detail.w > 0.5;
    var rough = mat.emissive.w;
    var metal = mat.pbr.x;
    if (mat.flags.y > 0.5 && (dbg & 524288u) == 0u) {
        let mr_tex = textureSample(t_mr, s_diffuse, in.uv);
        rough = rough * mr_tex.g;
        metal = metal * mr_tex.b;
    }
    rough = clamp(rough, 0.06, 1.0);
    metal = clamp(metal, 0.0, 1.0);
    // RainFX araç dış gövde ıslaklığı: 256x256 üstten CarWetness haritasından (car-wetness.js)
    let wet_body = frame.weather.y;
    if (!is_interior && !glass && wet_body > 0.001 && (dbg & 524288u) == 0u) {
        let cuv = clamp(vec2<f32>(in.local_pos.x / 2.0 + 0.5, in.local_pos.z / 4.6 + 0.5), vec2<f32>(0.0), vec2<f32>(1.0));
        let map_wet = textureSampleLevel(t_car_wet, s_diffuse, cuv, 0.0).r;
        let w = max(map_wet, wet_body * 0.5);
        rough = mix(rough, 0.04, w * 0.78);
    }
    // RainFX ön cam & yan cam damlaları: gerçek 2B ping-pong pfxWindscreen simülasyon dokusundan (t_water)
    if (glass && frame.weather.x > 0.002) {
        let wuv = clamp(in.uv, vec2<f32>(0.002), vec2<f32>(0.998));
        let ws = textureSampleLevel(t_water, s_diffuse, wuv, 0.0);
        let h_c = ws.b;
        let wet_c = ws.a;
        if (h_c > 0.015 || wet_c > 0.05) {
            let eps = 1.0 / 512.0;
            let h_x = textureSampleLevel(t_water, s_diffuse, clamp(wuv + vec2<f32>(eps, 0.0), vec2<f32>(0.002), vec2<f32>(0.998)), 0.0).b;
            let h_y = textureSampleLevel(t_water, s_diffuse, clamp(wuv + vec2<f32>(0.0, eps), vec2<f32>(0.002), vec2<f32>(0.998)), 0.0).b;
            let grad = vec2<f32>(h_x - h_c, h_y - h_c) * 18.0;
            let drop_k = clamp(h_c * 1.4, 0.0, 1.0);
            n = normalize(n + vec3<f32>(grad.x, grad.y, 0.0) * 0.45);
            opacity = clamp(opacity + drop_k * 0.34 + wet_c * 0.06, 0.0, 0.94);
            rough = mix(rough, 0.03, clamp(drop_k + wet_c * 0.5, 0.0, 1.0));
        }
    }

    let has_surface = !glass && mat.glass_optics.w > 0.5;
    let spec_k = select(1.0, mat.glass_optics.x, has_surface);
    let f0 = mix(vec3<f32>(0.04 * spec_k), albedo, metal);
    let f90 = mix(spec_k, 1.0, metal);
    // Three.js bsdfs.glsl.js DFGApprox + multi-scatter IBL specular (mat siyah deri/plastikte (1-rough)^2 gibi %98 öldürmez, yağlı da parlamaz).
    // Dolaylı speküler cam-dışı opaklarda (glass_optics.w > 1.5) zaten +0'dır
    // (orijinal select): DFG + env_spec küp örneklemesi yalnızca sonuç
    // kullanıldığında koşar (bit-eşdeğer atlama).
    var ibl_spec_brdf = vec3<f32>(0.0);
    var need_indirect_spec = glass || mat.glass_optics.w <= 1.5;
    // ?opt=8 (fast): mat iç yüzeyde (plastik/alkantara, rough > 0.65) DFG +
    // env_spec atlanır (difüz sokak lambası katkısı korunur).
    if ((opt & 8u) != 0u && is_interior && rough > 0.65) {
        need_indirect_spec = false;
    }
    if (need_indirect_spec) {
        let dfg_r = rough * vec4<f32>(-1.0, -0.0275, -0.572, 0.022) + vec4<f32>(1.0, 0.0425, 1.04, -0.04);
        let dfg_a004 = min(dfg_r.x * dfg_r.x, exp2(-9.28 * ndotv)) * dfg_r.x + dfg_r.y;
        let fab = vec2<f32>(-1.04, 1.04) * dfg_a004 + dfg_r.zw;
        let fss_ess = f0 * fab.x + vec3<f32>(f90 * fab.y);
        let ems = 1.0 - (fab.x + fab.y);
        let favg = f0 + (vec3<f32>(1.0) - f0) * (1.0 / 21.0);
        let fms_ems = ems * fss_ess * favg / max(vec3<f32>(1.0) - favg * ems, vec3<f32>(0.001));
        ibl_spec_brdf = fss_ess + fms_ems;
    }

    // cabin-lighting.js: kabin alıcıları için ortam ızgarası (AO) + three computeSpecularOcclusion; diğer iç yüzeylerde eski kısma
    let rx = select(mat.detail.w > 0.5, CABIN_RECEIVER, LIT_SURFACE) && cabin.params.x > 0.5;
    // Pass 5: dünya→kabin dönüşümü yalnız alıcı piksellerde koşar (175 lamba
    // döngüsüz piksellerde 4x4 mat-vec ALU tasarrufu). world_lamps cabin_pos'u
    // yalnız receiver == true iken okur, o da rx ile aynı koşuldur.
    var cabin_pos = vec3<f32>(0.0);
    if (rx) {
        cabin_pos = (cabin.world_to_cabin * vec4<f32>(in.world_pos, 1.0)).xyz;
    }
    // car-model.js:523 tüm malzemelerde envMapIntensity 0.42 (cam dahil, iç/dış
    // ayrımı yok) × world-environment.js:71 sahne 0.55. Rust probu sahne
    // çarpanını (0.55) uygular; malzeme çarpanı (0.42) burada uygulanır.
    // İç mekân kısması (0.12) yalnız opak iç yüzeyler içindir, camlar hariç.
    // Aynı-spawn A/B (shibaura_pa): 1.0 cam yansıması JS'e göre ~2.4× sütlü perde veriyordu.
    var env_cabin = select(select(1.0, 0.42, glass), 0.12, is_interior && !glass);
    var cabin_ao = 1.0;
    if (rx) {
        cabin_ao = cabin_ambient(cabin_pos);
        env_cabin = clamp(pow(ndotv + cabin_ao, exp2(-16.0 * rough - 1.0)) - 1.0 + cabin_ao, 0.0, 1.0);
    }
    // Three.js materialEnvIntensity uses the scene multiplier for envNode materials
    // without their own envMap. Roof trim suppresses indirect specular in materials.js.
    // env_spec küp örneklemesi de yukarıdaki kapıyla aynı koşulda atlanır.
    var indirect_specular = vec3<f32>(0.0);
    if (need_indirect_spec && (dbg & 131072u) == 0u) {
        let env = env_spec(n, v, rough) * 0.55 * env_cabin;
        indirect_specular = env * ibl_spec_brdf;
    }
    // ÖLÇÜM 1048576: ortam difüzünü atla (env_diffuse + world_irradiance); dallanma uniform, mask=0 iken birebir aynı.
    var ibl = vec3<f32>(0.0);
    var amb = vec3<f32>(0.0);
    if ((dbg & 1048576u) == 0u) {
        ibl = env_diffuse(n) * 0.55;
        amb = (ibl + world_irradiance(n)) * frame.dark2.x;
        if (rx) { amb = cabin_irradiance(n, cabin_pos, ibl, cabin_ao); }
    }
    // ?dark: araç DIŞ gövdesi gece ek kısma (dark3.y); kabin alıcısı değişmez.
    let ext_k = select(frame.dark3.y, 1.0, rx);
    var lit = (albedo * (1.0 - metal) * amb + indirect_specular) * ext_k;
    // KHR_materials_clearcoat: ikinci, pürüzsüz yansıma katmanı (F0 0.04, kabinde kısık)
    // ÖLÇÜM 131072: clearcoat bloğunu atla (katkı yok). ?opt=4 (no_cc): aynı blok atlanır.
    if (has_surface && mat.glass_optics.y > 0.001 && (dbg & 131072u) == 0u && (opt & 4u) == 0u) {
        let cc_rough = max(mat.glass_optics.z, 0.03);
        let cc_f = 0.04 + 0.96 * pow(1.0 - ndotv, 5.0);
        let cc_dfg = cc_rough * vec4<f32>(-1.0, -0.0275, -0.572, 0.022) + vec4<f32>(1.0, 0.0425, 1.04, -0.04);
        let cc_a004 = min(cc_dfg.x * cc_dfg.x, exp2(-9.28 * ndotv)) * cc_dfg.x + cc_dfg.y;
        let cc_brdf = dot(vec2<f32>(0.04, 1.0), vec2<f32>(-1.04, 1.04) * cc_a004 + cc_dfg.zw);
        let cc_ao = cabin_ao;
        let coat = mat.glass_optics.y;
        lit = lit * (1.0 - coat * cc_f) + coat * env_spec(n, v, cc_rough) * 0.55 * cc_ao * cc_brdf * ext_k;
    }

    // Camda lamba döngüsü yok: yansıma + tint baskın, difüz lamba katkısı
    // pikselde görünmez; tam PBR camda ~2,3 ms yakıyordu (A/B temiz).
    // Pass 5: mat iç yüzeyler (Alcantara/plastik, rough > 0.65) 175 lambalı
    // GGX speküler kuyruğu atlar; difüz sokak lambası katkısı korunur.
    if (!glass && (dbg & 65536u) == 0u) {
        let lamp_spec = select(1.0, 0.0, is_interior && rough > 0.65);
        // Yerel araç dış gövdesi: CPU'dan gelen en güçlü K lamba (hücre yürüyüşü yok). 2097152 = eski yol (kıyas).
        if (!rx && xform.paint.w <= 0.5 && cabin_grid[0].x > 0.5 && (dbg & 2097152u) == 0u) {
            lit += world_lamps_topk(in.world_pos, n, v, albedo * (1.0 - metal), f0, f90, rough, lamp_spec) * ext_k;
        } else {
            lit += world_lamps(in.world_pos, n, v, albedo * (1.0 - metal), f0, f90, rough, lamp_spec, rx, cabin_pos) * select(1.0, frame.dark3.w, rx || is_interior);
        }
    }
    // Yerel aracın kendi farları: arkadaşının R35'ini ve dış gövdesini aydınlatır.
    // Kokpit alıcılarına far girmez: bazı gösterge malzemelerinin GLB adı genel
    // olduğundan hem kabin alıcısı hem malzeme adı sınıflandırmasını kullan.
    // ÖLÇÜM 262144: iki far irradiance bloğunu atla.
    if (!is_cabin_surface && frame.headlight_pos.w > 0.01 && (dbg & 262144u) == 0u) {
        let lfwd = normalize(frame.headlight_dir.xyz);
        let lright = normalize(cross(lfwd, vec3<f32>(0.0, 1.0, 0.0)));
        let le = headlight_irradiance_at(in.world_pos, n, frame.headlight_pos.xyz, lfwd, lright, frame.hemi_ground.w, frame.headlight_pos.w);
        lit += albedo * (1.0 - metal) * (le / 3.14159265);
    }
    // Uzak multiplayer farı: arkadaşının farları bu R35'i de aydınlatır (kokpit hariç).
    if (!is_cabin_surface && frame.remote_hl_pos.w > 0.01 && (dbg & 262144u) == 0u) {
        let rfwd = normalize(frame.remote_hl_dir.xyz);
        let rright = normalize(cross(rfwd, vec3<f32>(0.0, 1.0, 0.0)));
        let re = headlight_irradiance_at(in.world_pos, n, frame.remote_hl_pos.xyz, rfwd, rright, frame.remote_hl_dir.w, frame.remote_hl_pos.w);
        lit += albedo * (1.0 - metal) * (re / 3.14159265);
    }

    let lamp = u32(mat.flags.z);
    if (lamp > 0u) {
        let mask = select(tex.rgb, vec3<f32>(1.0), mat.flags.w > 0.5);
        var k = 0.0;
        if (lamp <= 4u) {
            k = select(frame.car_lamps[lamp - 1u], xform.lamps[lamp - 1u], xform.paint.w > 0.5);
        } else if (lamp <= 8u) {
            k = select(frame.car_lamps2[lamp - 5u], xform.lamps2[lamp - 5u], xform.paint.w > 0.5);
            // ?dark: gösterge kümesi aydınlatması (lamp 8) gece far durumundan bağımsız hep yanar (dark2.w > 0 = ?dark açık).
            if (lamp == 8u && frame.dark2.w > 0.0) { k = max(k, 10.0 * clamp(1.0 - frame.sun_dir.w, 0.0, 1.0)); }
        } else if (lamp >= 20u && lamp <= 23u) {
            // car-model.js brakeDiscs: emissiveIntensity = glow / R35_BRAKE_GLOW_MAX[0]
            k = frame.car_discs[lamp - 20u];
        } else {
            // direksiyon vites LED'leri (car-model.js wheelShiftLeds: 2900/4500/5500/6500/7000 rpm)
            let thr = array<f32, 5>(2900.0, 4500.0, 5500.0, 6500.0, 7000.0);
            k = select(0.0, 1.0, frame.car_lamps3.y > 0.5 && frame.car_lamps3.x >= thr[lamp - 9u]);
        }
        var gem = mask * mat.emissive.rgb * k;
        // Gece panel çarpanı (dark2.w) lamp 8'e; LCD/vites mavi zemini canlıdaki renk ve parlaklıkta kalır (Emre 2026-12-17).
        if (lamp == 8u && frame.dark2.w > 0.0 && !(gem.b > 2.5 * max(gem.r, gem.g))) { gem *= frame.dark2.w; }
        // ?dark: kırmızı ibreler referanstaki gibi parlar (doygun parlak kırmızı + bloom'a yakıt).
        let dk_night = clamp(1.0 - frame.sun_dir.w, 0.0, 1.0);
        if (lamp == 8u && frame.dark2.w > 0.0 && dk_night > 0.001 && mat.emissive.r > 1.001 && gem.r > 2.0 * gem.g) { // yalnız ibre mesh'leri (loader emissive*1.002)
            gem = gem.r * vec3<f32>(5.0, 0.11, 0.045) * dk_night;
        }
        lit += gem;
    } else {
        lit += tex.rgb * mat.emissive.rgb;
    }
    // (?dark küme silüet kenar ışığı kaldırıldı: Emre'nin ekranında kalın bordo bant gibi duruyordu.)
    // ?dark: kadran arka aydınlatmasının küme kapağı içine sızması. Her kadran, gerçek yarıçaplı, sürücüye bakan yaygın
    // bir ışık diski: E ≈ L·R²·cosθe·cosθr/(d²+R²) (disk biçim faktörü yaklaşımı; yakında sınırlı, uzakta 1/d²).
    // Böylece yalnız kadranları gören yüzeyler ışık alır: kapak ağzının alt kenarı, kadran çevresi halkaları/konileri;
    // kadran düzlemindeki arka panel (cosθe≈0), arkadaki ve kapak dışındaki yüzeyler (direksiyon, düğmeler) almaz.
    if (frame.dark2.w > 0.0 && frame.sun_dir.w < 0.5 && (is_interior || rx) && !glass && cabin.fill[3].w > 0.5 && cabin.fill[2].x > 0.0) {
        let cp = (cabin.world_to_cabin * vec4<f32>(in.world_pos, 1.0)).xyz;
        // Kaba kutu: kabinin geri kalanı döngülere girmesin (performans).
        if (all(abs(cp - cabin.fill[3].xyz - vec3<f32>(-0.03, 0.02, 0.055)) < vec3<f32>(0.17, 0.12, 0.095))) {
        let nc = normalize((cabin.world_to_cabin * vec4<f32>(n, 0.0)).xyz);
        let dax = cabin.fill[4].xyz;
        // Disk örnekleme: merkez + 0.65R'de 6 nokta (krom çerçevenin iç eğimi yakın kenardan ışık alsın). Küçük kadranların
        // görsel merkezi pivotun ~9.5 mm, hız kadranınki ~3.3 mm solunda (GLB ölçümü).
        let du = normalize(cross(dax, vec3<f32>(0.0, 1.0, 0.0)));
        let dv = cross(dax, du);
        var ff = 0.0;
        var fs = 0.0; // parlak yansıma (krom çerçeve yayları: referansta kadran çevresinde yalnız yanlarda parlayan yaylar)
        let vc = normalize((cabin.world_to_cabin * vec4<f32>(v, 0.0)).xyz);
        for (var k = 0; k < 4; k++) {
            let dk = cabin.fill[5 + k];
            if (dk.w <= 0.0) { continue; }
            // Işıyan yüz pivotun ~7 mm gerisinde; yüz yarıçapı büyüklerde ~ibre ucu, küçüklerde 18 mm (GLB ölçümü).
            let shift = select(select(0.0, 0.0033, k == 1), 0.0095, k >= 2);
            let c0 = dk.xyz + vec3<f32>(-shift, 0.0, 0.0) - dax * 0.007;
            let rr = dk.w * select(0.9, 0.73, k >= 2);
            let r2 = rr * rr;
            for (var i = 0; i < 7; i++) {
                var q = c0;
                if (i > 0) {
                    let a = f32(i - 1) * 1.0471976;
                    q = c0 + (du * cos(a) + dv * sin(a)) * (0.65 * rr);
                }
                let dl = q - cp;
                let d2 = dot(dl, dl);
                let ld = dl * inverseSqrt(d2 + 1.0e-8);
                // Krom çerçeveler (5-13 mm çıkıntı) kadran düzlemine yatık açılı ışığı keser: yan duvarlara sızma ince kalır.
                let ce = smoothstep(0.2, 0.6, dot(dax, -ld)) * dot(dax, -ld);
                let cr = max(dot(nc, ld), 0.0);
                let g = ce * cr * (r2 / 7.0) / (d2 + 0.09 * r2);
                ff += g;
                fs += g * pow(max(dot(nc, normalize(ld + vc)), 0.0), DIAL_SPEC_EXP);
            }
        }
        // İbreler (kırmızı, parlak): her ibre 4 noktasal ışık; yumuşatma 1 cm. Kırmızı sızmaların asıl kaynağı.
        var fn_ = 0.0;
        for (var k = 0; k < 4; k++) {
            let na = cabin.fill[9 + 2 * k];
            if (na.w < 0.5) { continue; }
            let nb = cabin.fill[10 + 2 * k].xyz;
            let len = length(nb - na.xyz);
            for (var i = 0; i < 4; i++) {
                let q = mix(na.xyz, nb, (f32(i) + 0.5) * 0.25);
                let dl = q - cp;
                let d2 = dot(dl, dl);
                let ld = dl * inverseSqrt(d2 + 1.0e-8);
                let ce = clamp(dot(dax, -ld) + 0.25, 0.0, 1.0);
                let cr = max(dot(nc, ld), 0.0);
                fn_ += ce * cr * len * 0.25 / (d2 + 1.0e-4);
            }
        }
        // Kapak hacmi (GLB ölçümü, kadran merkezine göre kabin uzayı): x[-0.176,+0.116], y[-0.075,+0.115], z[-0.03,+0.125];
        // direksiyon z>=+0.152 dışarıda kalır. Kadran düzleminin arkası almaz.
        let rc = cp - cabin.fill[3].xyz;
        let dz = dot(rc, dax);
        let hood = smoothstep(-0.018, -0.012, dz)
            * smoothstep(-0.19, -0.172, rc.x) * (1.0 - smoothstep(0.112, 0.13, rc.x))
            * smoothstep(-0.09, -0.07, rc.y) * (1.0 - smoothstep(0.112, 0.125, rc.y))
            * (1.0 - smoothstep(0.125, 0.145, rc.z));
        // Kapağın dış ön yüzü (sürücüye bakan, ağız düzleminin önünde) kadranları göremez.
        let outer = smoothstep(0.08, 0.10, rc.z) * smoothstep(0.3, 0.6, dot(nc, dax));
        let dn = clamp(1.0 - frame.sun_dir.w, 0.0, 1.0) * (1.0 - outer);
        let e_dial = (vec3<f32>(1.0, 0.16, 0.28) * DIAL_L * ff + vec3<f32>(1.0, 0.06, 0.04) * NEEDLE_L * fn_) * cabin.fill[2].x * hood * dn;
        // Albedo 0.08'de kırpılır (açık renkli küçük parçalar sıcak leke yapmasın); krom çerçeveler (metal) de pürüzlü
        // yansımayla aynı düzeyde alır (referansta kadran çevresi krom yaylar kırmızı parlıyor).
        lit += min(albedo, vec3<f32>(0.08)) * e_dial * (1.0 - 0.5 * smoothstep(0.5, 0.85, abs(nc.x))); // yan duvarlar: referansta ince, sönük şerit
        // Yan duvarlar (normali yanal) yalnız dağınık alır; yansıma ağız altı ve çerçevelerde.
        let ks = DIAL_SPEC_K * (0.04 + 0.5 * metal) * (1.0 - smoothstep(0.5, 0.85, abs(nc.x)));
        lit += vec3<f32>(1.0, 0.16, 0.28) * (DIAL_L * ks * fs * cabin.fill[2].x) * hood * dn;
        }
    }
    return vec4<f32>(lit, opacity);
}

@fragment
fn fs_depth() {}
