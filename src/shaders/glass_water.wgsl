// Yan/arka cam dahil alti panolu CSP su durum simulasyon shaderi.
// Kaynak: `src/glass-water-shaders.js` `waterStateShader` (satir 65-236),
// `WATER_SIZE` (2048x2048) + `WATER_RECTS` (6 pano), `RAIN-BEHAVIOR.md`.
// windscreen_sim.wgsl'den farkli olarak bu dosya referans atlas duzenini,
// 21-tap hiz alanini, `uv + v*0.002` tasinimini, `*0.03` yercekimi olcegini,
// `waterCarry`/`waterFieldPush` anahtarlarini ve yalniz on/arka silecekleri korur.
// Yan panolarda (id >= 2.0) silecek yoktur: keep = 1.0.
//
// Kapsam disi (bilerek yok): gelen damga girdisi (pfxWindscreen parcacik pasi
// `windscreen-drops.js` / `particle-stamp.js` yedegi) cagiran tarafa aittir;
// bu pass uretmez, yalniz tasir/surer/siler. Sentetik emisyon terimi yoktur:
// referans `waterStateShader` da emisyonsuzdur, damlalar ayri cizim
// pass'lerinden gelir (gercek girdi matematigi `glass_rain.rs`:
// `impact_crossing`, `drop_env_velocity`, `source_gscale`).
// Iz/final/optik pass'leri (`waterTraceShader`, `waterTraceBlurShader`,
// `waterTraceFinalShader`, `waterOpticsShader`) ayri bilesenlerdir.
// Bu dosya henuz renderer'a bagli degil: `renderer.rs` icinde `include_str!`
// yok, pipeline yok; canli on-cam yolu `windscreen_sim.wgsl` olarak kalir.
//
// Durum (texel basina RGBA16F):
//   r = hiz x (isaretli m/s; +-1.2 clamp)
//   g = hiz y (isaretli m/s; +-1.2 clamp)
//   b = yukseklik (0..1.2, birikmeli su sutunu)
//   a = islaklik/ortu (0..1, silecek supurdugu bandi sifirlar)

struct GlassWaterUniform {
    dt: f32,          // sim adimi (s); JS: waterDt (30 Hz kadansta ~1/30)
    field_push: f32,  // JS: waterFieldPush (parcacik hatti kurulunca 0)
    carry: f32,       // JS: waterCarry (parcacik hatti kurulunca 0)
    fading: f32,      // JS: waterFading = 1 - min(1, max(0, 100*wetness))
    fade_normal: f32, // JS: waterFadeNormal = .05/30
    fade_fast: f32,   // JS: waterFadeFast = .4/30
    reset: f32,       // JS: waterReset (1 = dort kanali da temizle)
    wipers: f32,      // JS: waterWipers (0/1)
    blades: array<vec4<f32>, 3>,      // JS: blade0..2 (pane UV, izdusurulmus)
    old_blades: array<vec4<f32>, 3>,  // JS: oldBlade0..2 (30 Hz anlik goruntu)
    // JS paneAccel0..5 vec2'dir; WGSL uniform dizide vec2 stride (8) 16'ya
    // hizali olmadigindan vec4 tasiyip yalniz .xy kullanilir (w: bos).
    pane_accel: array<vec4<f32>, 6>, // JS: paneAccel0..5 (pane duzlemi, +-25)
};

@group(0) @binding(0) var t_prev: texture_2d<f32>;
@group(0) @binding(1) var t_next: texture_storage_2d<rgba16float, write>;
@group(0) @binding(2) var<uniform> u: GlassWaterUniform;

fn water_hash(p: f32) -> f32 {
    var p3 = fract(vec3<f32>(p) * 0.1031);
    p3 += dot(p3, p3.yzx + 19.19);
    return fract((p3.x + p3.y) * p3.z);
}

fn water_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    var f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    let a = water_hash(i.x + i.y * 57.0);
    let b = water_hash(i.x + 1.0 + i.y * 57.0);
    let c = water_hash(i.x + (i.y + 1.0) * 57.0);
    let d = water_hash(i.x + 1.0 + (i.y + 1.0) * 57.0);
    return mix(mix(a, b, f.x), mix(c, d, f.x), f.y);
}

fn water_blade_t(p: vec2<f32>, blade: vec4<f32>) -> f32 {
    let ab = blade.zw - blade.xy;
    return clamp(dot(p - blade.xy, ab) / max(dot(ab, ab), 0.000001), 0.0, 1.0);
}

fn water_rubber(p: vec2<f32>, blade: vec4<f32>) -> f32 {
    let d = length(p - mix(blade.xy, blade.zw, water_blade_t(p, blade)));
    // Kaynak: cekirdek .004, sacak .012 ve 1/3 kapsama.
    let core = 1.0 - step(0.004, d);
    let fringe = (1.0 - step(0.012, d)) * (1.0 - core);
    return max(core, fringe * 0.33);
}

fn water_cross(a: vec2<f32>, b: vec2<f32>) -> f32 {
    return a.x * b.y - a.y * b.x;
}

fn water_triangle(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>, c: vec2<f32>) -> f32 {
    let x = water_cross(b - a, p - a);
    let y = water_cross(c - b, p - b);
    let z = water_cross(a - c, p - c);
    let has_area = step(0.000001, abs(water_cross(b - a, c - a)));
    return has_area * max(step(0.0, min(x, min(y, z))), step(max(x, max(y, z)), 0.0));
}

fn water_sweep(p: vec2<f32>, old_blade: vec4<f32>, blade: vec4<f32>) -> f32 {
    let area = water_triangle(p, old_blade.xy, old_blade.zw, blade.zw)
        + water_triangle(p, old_blade.xy, blade.zw, blade.xy);
    let swept = step(0.5, area);
    return max(swept, water_rubber(p, blade));
}

fn load_prev(coord: vec2<i32>, dims: vec2<i32>) -> vec4<f32> {
    let c = clamp(coord, vec2<i32>(0), dims - vec2<i32>(1));
    return textureLoad(t_prev, c, 0);
}

fn sample_prev_bilinear(uv: vec2<f32>, dims: vec2<i32>) -> vec4<f32> {
    let f = clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0)) * vec2<f32>(dims - vec2<i32>(1));
    let i0 = vec2<i32>(floor(f));
    let t = f - vec2<f32>(i0);
    let a = load_prev(i0, dims);
    let b = load_prev(i0 + vec2<i32>(1, 0), dims);
    let c = load_prev(i0 + vec2<i32>(0, 1), dims);
    let d = load_prev(i0 + vec2<i32>(1, 1), dims);
    return mix(mix(a, b, t.x), mix(c, d, t.x), t.y);
}

// 5x5 cekirdekten dort (±2,±2) kose cikar = 21 tap; atlas disina tasmaz.
// Kaynak: waterAt() pane rect icine 1 texel ic payla clamp'ler.
fn water_at(uv: vec2<f32>, rect: vec4<f32>, dims: vec2<i32>) -> vec4<f32> {
    let texel = vec2<f32>(1.0) / vec2<f32>(dims);
    let lo = rect.xy + texel;
    let hi = rect.xy + rect.zw - texel;
    return sample_prev_bilinear(clamp(uv, lo, hi), dims);
}

// accRainWindscreen_velocity_ps: agirlik lerp(0.1, 1, a).
fn water_velocity(uv: vec2<f32>, rect: vec4<f32>, dims: vec2<i32>) -> vec2<f32> {
    let texel = vec2<f32>(1.0) / vec2<f32>(dims);
    var acc = vec2<f32>(0.0);
    var wsum = 0.0;
    var s: vec4<f32>;
    s = water_at(uv + vec2<f32>(-2.0, 0.0) * texel, rect, dims);
    acc += s.xy * mix(0.1, 1.0, s.a); wsum += mix(0.1, 1.0, s.a);
    s = water_at(uv + vec2<f32>(-2.0, -1.0) * texel, rect, dims);
    acc += s.xy * mix(0.1, 1.0, s.a); wsum += mix(0.1, 1.0, s.a);
    s = water_at(uv + vec2<f32>(-2.0, 1.0) * texel, rect, dims);
    acc += s.xy * mix(0.1, 1.0, s.a); wsum += mix(0.1, 1.0, s.a);
    s = water_at(uv + vec2<f32>(-1.0, -2.0) * texel, rect, dims);
    acc += s.xy * mix(0.1, 1.0, s.a); wsum += mix(0.1, 1.0, s.a);
    s = water_at(uv + vec2<f32>(-1.0, -1.0) * texel, rect, dims);
    acc += s.xy * mix(0.1, 1.0, s.a); wsum += mix(0.1, 1.0, s.a);
    s = water_at(uv + vec2<f32>(-1.0, 0.0) * texel, rect, dims);
    acc += s.xy * mix(0.1, 1.0, s.a); wsum += mix(0.1, 1.0, s.a);
    s = water_at(uv + vec2<f32>(-1.0, 1.0) * texel, rect, dims);
    acc += s.xy * mix(0.1, 1.0, s.a); wsum += mix(0.1, 1.0, s.a);
    s = water_at(uv + vec2<f32>(-1.0, 2.0) * texel, rect, dims);
    acc += s.xy * mix(0.1, 1.0, s.a); wsum += mix(0.1, 1.0, s.a);
    s = water_at(uv + vec2<f32>(0.0, -2.0) * texel, rect, dims);
    acc += s.xy * mix(0.1, 1.0, s.a); wsum += mix(0.1, 1.0, s.a);
    s = water_at(uv + vec2<f32>(0.0, -1.0) * texel, rect, dims);
    acc += s.xy * mix(0.1, 1.0, s.a); wsum += mix(0.1, 1.0, s.a);
    s = water_at(uv + vec2<f32>(0.0, 0.0) * texel, rect, dims);
    acc += s.xy * mix(0.1, 1.0, s.a); wsum += mix(0.1, 1.0, s.a);
    s = water_at(uv + vec2<f32>(0.0, 1.0) * texel, rect, dims);
    acc += s.xy * mix(0.1, 1.0, s.a); wsum += mix(0.1, 1.0, s.a);
    s = water_at(uv + vec2<f32>(0.0, 2.0) * texel, rect, dims);
    acc += s.xy * mix(0.1, 1.0, s.a); wsum += mix(0.1, 1.0, s.a);
    s = water_at(uv + vec2<f32>(1.0, -2.0) * texel, rect, dims);
    acc += s.xy * mix(0.1, 1.0, s.a); wsum += mix(0.1, 1.0, s.a);
    s = water_at(uv + vec2<f32>(1.0, -1.0) * texel, rect, dims);
    acc += s.xy * mix(0.1, 1.0, s.a); wsum += mix(0.1, 1.0, s.a);
    s = water_at(uv + vec2<f32>(1.0, 0.0) * texel, rect, dims);
    acc += s.xy * mix(0.1, 1.0, s.a); wsum += mix(0.1, 1.0, s.a);
    s = water_at(uv + vec2<f32>(1.0, 1.0) * texel, rect, dims);
    acc += s.xy * mix(0.1, 1.0, s.a); wsum += mix(0.1, 1.0, s.a);
    s = water_at(uv + vec2<f32>(1.0, 2.0) * texel, rect, dims);
    acc += s.xy * mix(0.1, 1.0, s.a); wsum += mix(0.1, 1.0, s.a);
    s = water_at(uv + vec2<f32>(2.0, -1.0) * texel, rect, dims);
    acc += s.xy * mix(0.1, 1.0, s.a); wsum += mix(0.1, 1.0, s.a);
    s = water_at(uv + vec2<f32>(2.0, 0.0) * texel, rect, dims);
    acc += s.xy * mix(0.1, 1.0, s.a); wsum += mix(0.1, 1.0, s.a);
    s = water_at(uv + vec2<f32>(2.0, 1.0) * texel, rect, dims);
    acc += s.xy * mix(0.1, 1.0, s.a); wsum += mix(0.1, 1.0, s.a);
    return acc / max(wsum, 0.00001);
}

// Supurulen suyu memba hiziyla tasiyan sirt birikimi. Kaynak: waterPush().
fn water_push(p: vec2<f32>, rect: vec4<f32>, old_blade: vec4<f32>, blade: vec4<f32>, dims: vec2<i32>) -> vec3<f32> {
    let t = water_blade_t(p, blade);
    let tip = mix(blade.xy, blade.zw, t);
    let old_tip = mix(old_blade.xy, old_blade.zw, t);
    let advance = tip - old_tip;
    let travel = length(advance);
    let dist = length(p - tip);
    if (travel < 0.0001 || dist < 0.004 || dist > 0.016) {
        return vec3<f32>(0.0);
    }
    let dir = advance / travel;
    if (dot(p - tip, dir) <= 0.0) {
        return vec3<f32>(0.0);
    }
    let edge = (1.0 - smoothstep(0.008, 0.016, dist)) * smoothstep(0.0, 0.006, travel);
    var caught = water_at(rect.xy + mix(old_tip, tip, 0.35) * rect.zw, rect, dims).b;
    caught = max(caught, water_at(rect.xy + mix(old_tip, tip, 0.70) * rect.zw, rect, dims).b);
    return vec3<f32>(vec2<f32>(0.0, 0.30) - dir * 0.28, min(0.22, caught * 0.35) * edge);
}

fn pane_rect(uv: vec2<f32>) -> vec4<f32> {
    var rect = vec4<f32>(0.0, 0.0, 0.5, 0.5);
    if (uv.x < 0.5 && uv.y >= 0.5) {
        rect.y = 0.5;
    }
    if (uv.x >= 0.5) {
        rect = vec4<f32>(0.5, 0.0, 0.25, 0.25);
        if (uv.x >= 0.75) {
            rect.x = 0.75;
        }
        if (uv.y >= 0.25) {
            rect.y = 0.25;
        }
    }
    return rect;
}

fn pane_id(uv: vec2<f32>) -> f32 {
    var id = 0.0;
    if (uv.x < 0.5 && uv.y >= 0.5) {
        id = 1.0;
    }
    if (uv.x >= 0.5) {
        id = 2.0;
        if (uv.x >= 0.75) {
            id = 3.0;
        }
        if (uv.y >= 0.25) {
            id = 4.0;
        }
        if (uv.y >= 0.25 && uv.x >= 0.75) {
            id = 5.0;
        }
    }
    return id;
}

fn pane_accel_for(id: f32) -> vec2<f32> {
    if (id < 0.5) {
        return u.pane_accel[0].xy;
    }
    if (id < 1.5) {
        return u.pane_accel[1].xy;
    }
    if (id < 2.5) {
        return u.pane_accel[2].xy;
    }
    if (id < 3.5) {
        return u.pane_accel[3].xy;
    }
    if (id < 4.5) {
        return u.pane_accel[4].xy;
    }
    return u.pane_accel[5].xy;
}

@compute @workgroup_size(8, 8, 1)
fn step_glass_water(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = vec2<i32>(textureDimensions(t_prev));
    let coord = vec2<i32>(gid.xy);
    if (coord.x >= dims.x || coord.y >= dims.y) {
        return;
    }
    if (u.reset > 0.5) {
        textureStore(t_next, coord, vec4<f32>(0.0));
        return;
    }

    let dt = u.dt;
    let uv = (vec2<f32>(coord) + 0.5) / vec2<f32>(dims);
    let rect = pane_rect(uv);
    let id = pane_id(uv);
    let pane_uv = (uv - rect.xy) / rect.zw;
    let texel = vec2<f32>(1.0) / vec2<f32>(dims);
    let inset = texel;

    // --- hiz / tasi ------------------------------------------------------
    // Kaynak: 21-tap alan hizi surer; saklanan hiz, tasinan hizdir.
    var vel = water_velocity(uv, rect, dims);
    let move_speed = length(vel);
    // accRainWindscreen_move_ps: ornekleme hizin ilerisinde (uv + v*0.002),
    // geriye iz surme degil.
    let uv2 = clamp(uv + vel * 0.002, rect.xy + inset, rect.xy + rect.zw - inset);
    let moved = sample_prev_bilinear(uv2, dims);
    var height = moved.b;
    var wet = moved.a;
    vel = moved.xy;
    // Alan membayi gosterdigi icin yercekimi/atalet +down/+a girer.
    let mobile = step(0.62, height);
    let pane_a = pane_accel_for(id);
    vel += (vec2<f32>(0.0, 9.81) + pane_a) * mobile * dt * 0.03 * u.field_push;
    vel = clamp(vel, vec2<f32>(-1.2), vec2<f32>(1.2));

    // --- waterFade --------------------------------------------------------
    // 30 Hz adim basina iki hizli gurultulu kuruma; waterDt hizdisinda orani korur.
    let n = water_noise(pane_uv * 2.2);
    let t = clamp(n * 30.0 - 10.0, 0.0, 1.0);
    let fade = mix(u.fade_normal, u.fade_fast, t) * dt * 30.0;
    height = min(max(height - fade, 0.0), 1.0 - u.fading);

    // --- islaklik ortusu ---------------------------------------------------
    // move_ps alfa: sat(a*1.08-0.04) eksi hiz bagimli film kaybi.
    wet = clamp(wet * 1.08 - 0.04, 0.0, 1.0);
    wet = max(wet - 0.005 * (1.0 - min(move_speed, 1.0)), 0.0);
    // previous.w = 0 ve previous.xy = 0 tasiyici: kapsam ve hiz bu cercevede
    // cizilen parcaciklara aittir; carry=1 yalniz parcaciksiz yedek damgada kalir.
    wet *= u.carry;
    vel *= u.carry;

    // --- silecek -----------------------------------------------------------
    // Tasinan kaynagi sil. On (id 0): iki bacak; arka (id 1): tek bacak.
    // Yan/dortlu panolarda (id >= 2) kaynak silecek yoktur.
    let source_uv = (uv2 - rect.xy) / rect.zw;
    var wipe = 0.0;
    var rubber = 0.0;
    var pushed = vec3<f32>(0.0);
    if (u.wipers > 0.5 && id < 0.5) {
        wipe = max(
            water_sweep(source_uv, u.old_blades[0], u.blades[0]),
            water_sweep(source_uv, u.old_blades[1], u.blades[1])
        );
        rubber = max(
            water_rubber(pane_uv, u.blades[0]),
            water_rubber(pane_uv, u.blades[1])
        );
        let left = water_push(pane_uv, rect, u.old_blades[0], u.blades[0], dims);
        let right = water_push(pane_uv, rect, u.old_blades[1], u.blades[1], dims);
        if (left.z >= right.z) {
            pushed = left;
        } else {
            pushed = right;
        }
    }
    if (u.wipers > 0.5 && id > 0.5 && id < 1.5) {
        wipe = water_sweep(source_uv, u.old_blades[2], u.blades[2]);
        rubber = water_rubber(pane_uv, u.blades[2]);
        pushed = water_push(pane_uv, rect, u.old_blades[2], u.blades[2], dims);
    }
    let keep = 1.0 - max(wipe, rubber);
    height *= keep;
    wet *= keep;
    vel *= keep;
    let ridge = pushed.z * (1.0 - rubber);
    if (ridge > height) {
        height = ridge;
        wet = max(wet, ridge);
        vel = pushed.xy;
    }

    // Sayisal tuy: filtre kenari boncuk sayilmaz; iz dusuk yukseklikte yasar.
    height *= smoothstep(0.002, 0.012, height);
    height = clamp(height, 0.0, 1.2);
    wet = clamp(wet, 0.0, 1.0);
    vel = clamp(vel, vec2<f32>(-1.2), vec2<f32>(1.2));
    // Atlasta kullanilmayan sag-ust ceyrek kapali (JS paneEnabled).
    let pane_on = 1.0 - step(0.5, uv.x) * step(0.5, uv.y);
    textureStore(t_next, coord, vec4<f32>(vel.x, vel.y, height, wet) * pane_on * (1.0 - u.reset));
}
