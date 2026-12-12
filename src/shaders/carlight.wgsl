// scene.js carLightMesh: PlaneGeometry(4.6, 1.9) yatay, MeshBasicMaterial(map: carLightmap.texture) Additive, renderOrder 3.
struct U { mvp: mat4x4<f32> };
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var t_map: texture_2d<f32>;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> VsOut {
    var c = array<vec2<f32>, 6>(
        vec2<f32>(-0.5, -0.5), vec2<f32>(0.5, -0.5), vec2<f32>(0.5, 0.5),
        vec2<f32>(-0.5, -0.5), vec2<f32>(0.5, 0.5), vec2<f32>(-0.5, 0.5));
    let q = c[vi];
    // rotateX(-π/2): plane Y -> -Z
    let local = vec3<f32>(q.x * 4.6, 0.0, -q.y * 1.9);
    var o: VsOut;
    o.pos = u.mvp * vec4<f32>(local, 1.0);
    o.uv = q + vec2<f32>(0.5);
    return o;
}

fn texel(x: i32, y: i32) -> vec4<f32> {
    return textureLoad(t_map, vec2<i32>(clamp(x, 0, 63), clamp(y, 0, 63)), 0);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    // LinearFilter, ClampToEdge, DataTexture (satır 0 = v 0)
    let p = in.uv * 64.0 - vec2<f32>(0.5);
    let i = vec2<i32>(floor(p));
    let f = fract(p);
    let a = mix(texel(i.x, i.y), texel(i.x + 1, i.y), f.x);
    let b = mix(texel(i.x, i.y + 1), texel(i.x + 1, i.y + 1), f.x);
    return mix(a, b, f.y);
}
