// 1-to-1 WGSL compute port of CSP pfxWindscreen (src/glass-water-shaders.js: waterStateShader)
// Persisted state per texel (512x512 RGBA16F):
//   r = velocity x (signed, clamped +-1.2)
//   g = velocity y (signed, clamped +-1.2)
//   b = water height (0..1.2, accumulated droplets/rivulets)
//   a = wetness cover (0..1, wiped clean by wiper blades)

struct WaterSimUniform {
    dt_rain_wet_reset: vec4<f32>, // x = dt, y = rain, z = wiper_on, w = reset
    blades: vec4<f32>,            // x = old_phase, y = new_phase, z = speed_mps, w = time
    accel: vec4<f32>,             // xy = car inertia accel in pane space, z = fading, w = 0
};

@group(0) @binding(0) var t_prev: texture_2d<f32>;
@group(0) @binding(1) var t_next: texture_storage_2d<rgba16float, write>;
@group(0) @binding(2) var<uniform> u: WaterSimUniform;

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

fn blade_t(p: vec2<f32>, blade: vec4<f32>) -> f32 {
    let ab = blade.zw - blade.xy;
    return clamp(dot(p - blade.xy, ab) / max(dot(ab, ab), 1e-6), 0.0, 1.0);
}

fn blade_rubber(p: vec2<f32>, blade: vec4<f32>) -> f32 {
    let d = length(p - mix(blade.xy, blade.zw, blade_t(p, blade)));
    let core = 1.0 - step(0.008, d);
    let fringe = (1.0 - step(0.020, d)) * (1.0 - core);
    return max(core, fringe * 0.33);
}

fn cross2(a: vec2<f32>, b: vec2<f32>) -> f32 {
    return a.x * b.y - a.y * b.x;
}

fn tri_in(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>, c: vec2<f32>) -> f32 {
    let x = cross2(b - a, p - a);
    let y = cross2(c - b, p - b);
    let z = cross2(a - c, p - c);
    let has_area = step(1e-6, abs(cross2(b - a, c - a)));
    return has_area * max(step(0.0, min(x, min(y, z))), step(max(x, max(y, z)), 0.0));
}

fn blade_sweep(p: vec2<f32>, old_b: vec4<f32>, new_b: vec4<f32>) -> f32 {
    let area = tri_in(p, old_b.xy, old_b.zw, new_b.zw) + tri_in(p, old_b.xy, new_b.zw, new_b.xy);
    return max(step(0.5, area), blade_rubber(p, new_b));
}

fn make_blade(pivot: vec2<f32>, phase: f32, r_inner: f32, r_outer: f32) -> vec4<f32> {
    let sweep = abs(sin(phase * 3.14159265));
    let ang = mix(0.18, 1.82, sweep);
    let dir = vec2<f32>(cos(ang), -sin(ang));
    return vec4<f32>(pivot + dir * r_inner, pivot + dir * r_outer);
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

@compute @workgroup_size(8, 8, 1)
fn step_water(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = vec2<i32>(textureDimensions(t_prev));
    let coord = vec2<i32>(gid.xy);
    if (coord.x >= dims.x || coord.y >= dims.y) { return; }

    if (u.dt_rain_wet_reset.w > 0.5) {
        textureStore(t_next, coord, vec4<f32>(0.0));
        return;
    }

    let dt = clamp(u.dt_rain_wet_reset.x, 0.0, 0.05);
    let rain = u.dt_rain_wet_reset.y;
    let wiper_on = u.dt_rain_wet_reset.z;
    let uv = (vec2<f32>(coord) + 0.5) / vec2<f32>(dims);

    // 1. 9-tap velocity field smoothing (accRainWindscreen_velocity_ps)
    var vel_acc = vec2<f32>(0.0);
    var wsum = 0.0;
    for (var dy = -1; dy <= 1; dy = dy + 1) {
        for (var dx = -1; dx <= 1; dx = dx + 1) {
            let s = load_prev(coord + vec2<i32>(dx, dy), dims);
            let w = mix(0.1, 1.0, s.a);
            vel_acc += s.xy * w;
            wsum += w;
        }
    }
    var vel = vel_acc / max(wsum, 1e-5);
    let move_speed = length(vel);

    // 2. Advection (accRainWindscreen_move_ps: uv + vel * 0.002)
    let uv2 = clamp(uv + vel * 0.0035, vec2<f32>(0.002), vec2<f32>(0.998));
    let moved = sample_prev_bilinear(uv2, dims);
    var height = moved.b;
    var wet = moved.a;
    vel = moved.xy;

    // 3. Gravity + airflow + inertia (mobile droplets >= 0.55 run down/up glass)
    let mobile = step(0.55, height);
    let airflow = -min(u.blades.z * 0.16, 6.0);
    let force = vec2<f32>(0.0, 9.81 + airflow) + u.accel.xy;
    vel = clamp(vel + force * mobile * dt * 0.04, vec2<f32>(-1.2), vec2<f32>(1.2));

    // 4. Two-rate noisy drying (accRainWindscreen_waterFade_ps)
    let n = water_noise(uv * 2.2);
    let nt = clamp(n * 30.0 - 10.0, 0.0, 1.0);
    let fade = mix(0.0012, 0.0055, nt) * dt * 30.0;
    height = min(max(height - fade, 0.0), 1.0 - u.accel.z);
    wet = clamp(wet * 1.06 - 0.035, 0.0, 1.0);
    wet = max(wet - 0.006 * (1.0 - min(move_speed, 1.0)), 0.0);

    // 5. Incoming raindrop emission (pfxWindscreen)
    if (rain > 0.002) {
        let cell_scale = 28.0;
        let cell = floor(uv * cell_scale);
        let local = fract(uv * cell_scale);
        let frame_seed = floor(u.blades.w * 20.0);
        let h1 = water_hash(cell.x * 13.7 + cell.y * 91.3 + frame_seed * 17.1);
        let h2 = water_hash(cell.x * 41.1 + cell.y * 23.9 + frame_seed * 31.7);
        let h3 = water_hash(cell.x * 7.3 + cell.y * 59.1 + frame_seed * 53.3);
        let prob = clamp(rain * 0.055, 0.0, 0.09);
        if (h1 < prob) {
            let center = vec2<f32>(0.25 + h2 * 0.5, 0.25 + h3 * 0.5);
            let r = 0.14 + h2 * 0.20;
            let d = length(local - center);
            if (d < r) {
                let drop_h = (1.0 - d / r) * (0.55 + 0.55 * rain);
                height = min(1.2, max(height, drop_h));
                wet = max(wet, 0.85);
            }
        }
    }

    // 6. Wiper blade sweep clearing (R35 dual front blades)
    if (wiper_on > 0.5) {
        let old_b0 = make_blade(vec2<f32>(0.22, 0.98), u.blades.x, 0.08, 0.62);
        let new_b0 = make_blade(vec2<f32>(0.22, 0.98), u.blades.y, 0.08, 0.62);
        let old_b1 = make_blade(vec2<f32>(0.68, 0.98), u.blades.x, 0.08, 0.60);
        let new_b1 = make_blade(vec2<f32>(0.68, 0.98), u.blades.y, 0.08, 0.60);
        let wipe = max(blade_sweep(uv2, old_b0, new_b0), blade_sweep(uv2, old_b1, new_b1));
        let rub = max(blade_rubber(uv, new_b0), blade_rubber(uv, new_b1));
        let keep = 1.0 - max(wipe, rub);
        height *= keep;
        wet *= keep;
        vel *= keep;
    }

    height *= smoothstep(0.002, 0.012, height);
    textureStore(t_next, coord, vec4<f32>(vel.x, vel.y, clamp(height, 0.0, 1.2), clamp(wet, 0.0, 1.0)));
}
