// Referans src/webgpu/csp-lightning.js buildLightningMaterial (TSL → WGSL satır satır).
struct LightningU {
    view_proj: mat4x4<f32>,
    center: vec4<f32>,   // xyz
    x_axis: vec4<f32>,   // xyz (rotasyon.y sonrası yerel +X)
    params: vec4<f32>,   // x seed, y timer, z size
    tint: vec4<f32>,
};
@group(0) @binding(0) var<uniform> u: LightningU;
@group(1) @binding(0) var t_noise: texture_2d<f32>;
@group(1) @binding(1) var s_noise: sampler;

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> VsOut {
    // PlaneGeometry(1,1): (-.5,-.5)..(.5,.5), uv = köşe + .5; ölçek (size, -size)
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(-0.5, -0.5), vec2<f32>(0.5, -0.5), vec2<f32>(0.5, 0.5),
        vec2<f32>(-0.5, -0.5), vec2<f32>(0.5, 0.5), vec2<f32>(-0.5, 0.5));
    let c = corners[vi];
    let size = u.params.z;
    let world = u.center.xyz + u.x_axis.xyz * (c.x * size) + vec3<f32>(0.0, c.y * -size, 0.0);
    var out: VsOut;
    out.clip_pos = u.view_proj * vec4<f32>(world, 1.0);
    out.uv = c + vec2<f32>(0.5);
    return out;
}

fn noise_at(p: vec2<f32>) -> vec4<f32> {
    return textureSampleLevel(t_noise, s_noise, p, 0.0);
}

fn perlin(input: vec2<f32>, steps: i32) -> vec4<f32> {
    var p = input;
    var result = vec4<f32>(0.0);
    var mult = 1.0;
    for (var i = 0; i < steps; i = i + 1) {
        result = result + noise_at(p) * mult;
        p = p * vec2<f32>(2.0, 0.5);
        mult = mult * 0.5;
    }
    return result;
}

struct Curve { distance: f32, x_pos: f32 };

fn curve_offset(pin_x: f32, uv_y: f32, base: f32, offset_mult: f32) -> Curve {
    let txn = perlin(vec2<f32>(0.0, uv_y), 4);
    let x_pos = 0.0 + base + abs(txn.x) * offset_mult;
    return Curve(abs(pin_x * 2.0 - x_pos), x_pos);
}

fn l_shape(input: vec2<f32>) -> f32 {
    let seed = u.params.x;
    let timer = u.params.y;
    var pin = input;
    let uv0 = pin.y * 0.05 + 0.17;
    let txn = perlin(vec2<f32>(timer * 0.0002, uv0), 6);
    var s0 = abs(pin.x * 2.0 - txn.x);
    for (var i = 0; i < 4; i = i + 1) {
        let fi = f32(i);
        let y = pin.y;
        let scale = 1.0 + fi;
        let u1 = fract(y * scale);
        let y_floor = floor(y * scale);
        let side = (y_floor - floor(y_floor / 2.0) * 2.0) * 2.0 - 1.0;
        let branch_seed = fract(seed + fi * 0.117 + y_floor * 0.533);
        if (branch_seed > 0.9) {
            let main_c = curve_offset(pin.x, y * (-0.1 * (1.0 + fi * 0.5)) + 0.712, txn.x, u1 * 0.5 * side);
            s0 = min(s0, main_c.distance * (1.0 / (1.0 - u1)));
            for (var j = 0; j < 2; j = j + 1) {
                let fj = f32(j);
                let u2 = fract(u1 * (2.0 + fj));
                let y2 = pin.y;
                let branch_floor = floor(y2 * (1.0 + fj));
                let side2 = (branch_floor - floor(branch_floor / 2.0) * 2.0) * 2.0 - 1.0;
                let branch_chance = fract(seed + fj * 0.495 + branch_floor * 0.717);
                let nested = curve_offset(pin.x, y * (0.2 * (1.0 + fj * 0.5)) + 0.978, main_c.x_pos, u2 * 0.2 * side2);
                if (branch_floor >= 1.0 && branch_chance > 0.8) {
                    s0 = min(s0, nested.distance * (1.0 / (1.0 - u2)));
                }
            }
        }
        pin.y = pin.y + seed * 10.0;
    }
    return s0;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let seed = u.params.x;
    let timer = u.params.y;
    let base_y = in.uv.y;
    let s = l_shape(vec2<f32>(in.uv.x, in.uv.y + seed * 10.0));
    let derivative = abs(dpdx(s)) + abs(dpdy(s));
    let aa = mix(200.0, 1.0 / max(0.001, derivative), 0.5);
    var alpha = clamp(1.2 - s * aa, 0.0, 1.0);
    alpha = alpha * (1.0 - pow(base_y, 20.0)) * pow(clamp(base_y * 3.0, 0.0, 1.0), 4.0) * step(0.01, base_y);
    let glow = pow(clamp(1.2 - s * 40.0, 0.0, 1.0), 2.0) * clamp(base_y * 3.0, 0.0, 1.0) * 0.002;
    alpha = clamp(alpha + glow, 0.0, 1.0);
    let fade = 1.0 - pow(max(timer, 0.000001), 0.01);
    let height_tint = mix(vec3<f32>(1.0), vec3<f32>(1.0 - base_y, base_y, base_y), 0.2);
    let color = u.tint.rgb * height_tint * (max(0.0, fade) * 100.0);
    return vec4<f32>(color, alpha);
}
