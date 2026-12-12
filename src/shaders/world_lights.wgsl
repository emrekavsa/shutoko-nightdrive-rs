// Same packed pages and sparse fallback as webgpu/light-pages.js.
// Directory and list offsets are scalar indices, lamp payloads use vec4 indices.
@group(0) @binding(1) var<storage, read> grid_meta: array<i32>;
@group(0) @binding(2) var<storage, read> grid_data: array<vec4<f32>>;

fn grid_word(i: i32) -> i32 {
    return i32(grid_data[i / 4][i % 4]);
}

fn lamp_offset(cell: vec3<i32>) -> i32 {
    if (grid_meta[3] > 0) {
        let block = (cell >> vec3<u32>(2u)) - vec3<i32>(grid_meta[4],grid_meta[5],grid_meta[6]);
        let size = vec3<i32>(grid_meta[7],grid_meta[8],grid_meta[9]);
        if (any(block < vec3<i32>(0)) || any(block >= size)) { return -1; }
        let page = grid_word((block.z * size.y + block.y) * size.x + block.x);
        if (page == 0) { return -1; }
        let local = cell & vec3<i32>(3);
        let slot = (local.z * 4 + local.y) * 4 + local.x;
        return grid_word(grid_meta[3] + (page - 1) * 64 + slot) - 1;
    }
    let mask = u32(grid_meta[10] - 1);
    let h = vec3<u32>(cell) * vec3<u32>(73856093u,19349663u,83492791u);
    var slot = (h.x ^ h.y ^ h.z) & mask;
    for (var i = 0; i < grid_meta[11]; i++) {
        let entry = grid_data[slot];
        if (entry.w == 0.0) { break; }
        if (all(vec3<i32>(entry.xyz) == cell)) { return i32(entry.w) - 1; }
        slot = (slot + 1u) & mask;
    }
    return -1;
}

// webgpu/world-lighting.js: accumulate diffuse per source, evaluate GGX once.
fn world_lamps(pos: vec3<f32>, n: vec3<f32>, v: vec3<f32>, diffuse: vec3<f32>,
               f0: vec3<f32>, f90: f32, rough: f32, spec_scale: f32,
               receiver: bool, cabin_pos: vec3<f32>) -> vec3<f32> {
    let axes = vec3<f32>(-1.0,1.0,-1.0);
    let native = vec3<f32>(frame.native_pos.x,0.0,frame.native_pos.z) + pos * axes;
    let offset = lamp_offset(vec3<i32>(floor(native / f32(grid_meta[0]))));
    if (offset < 0) { return vec3<f32>(0.0); }
    let base = grid_meta[2] * 4 + offset;
    let count = grid_word(base);
    let weights = vec3<f32>(0.2126,0.7152,0.0722);
    var irradiance = vec3<f32>(0.0);
    var flux = vec3<f32>(0.0);
    var direction = vec3<f32>(0.0);
    var gaps: mat2x3<f32>;
    if (receiver) { gaps = cabin_gaps(cabin_pos); }
    for (var i = 0; i < count; i++) {
        let id = grid_word(base + 1 + i);
        let power = select(clamp(1.0 - frame.sun_dir.w,0.0,1.0),1.0,id < 0);
        if (power <= 0.0) { continue; }
        let source = grid_meta[1] + 3 * select(id,-id-1,id < 0);
        let lamp = grid_data[source];
        let delta = lamp.xyz - native;
        let d2 = dot(delta,delta);
        let ratio = d2 * lamp.w;
        if (ratio >= 1.0) { continue; }
        let dir = delta * inverseSqrt(max(d2,0.000001));
        var cutoff = (1.0 - ratio * ratio) * (1.0 - ratio * ratio);
        let light = grid_data[source+1];
        if (light.w > -1.0) {
            let cone = grid_data[source+2];
            let angle = dot(cone.xyz,-dir);
            if (angle <= cone.w) { continue; }
            cutoff *= smoothstep(cone.w,light.w,angle);
        }
        let world_dir = dir * axes;
        var color = light.rgb * cutoff * power / max(d2,0.01);
        color /= 1.0 + dot(color,weights) / 8.0;
        if (receiver) { color *= cabin_lamp_visibility(cabin_pos,world_dir,sqrt(d2),gaps); }
        irradiance += color * max(dot(n,world_dir),0.0);
        flux += color;
        direction += world_dir * dot(color,weights);
    }
    let len = length(direction);
    if (len <= 0.00001) { return vec3<f32>(0.0); }
    let l = direction / len;
    let h = (l + v) / max(length(l + v),0.00001);
    let vh = clamp(dot(v,h),0.0,1.0);
    let f = mix(f0,vec3<f32>(f90),exp2((-5.55473 * vh - 6.98316) * vh));
    let nl = clamp(dot(n,l),0.0,1.0);
    let nv = clamp(dot(n,v),0.0,1.0);
    let nh = clamp(dot(n,h),0.0,1.0);
    let a2 = rough * rough * rough * rough;
    let gv = nl * sqrt(nv * nv * (1.0 - a2) + a2);
    let gl = nv * sqrt(nl * nl * (1.0 - a2) + a2);
    let vis = 0.5 / max(gv + gl,0.000001);
    let d = nh * nh * (a2 - 1.0) + 1.0;
    return (irradiance * diffuse * (1.0 - f) + flux * nl * spec_scale * f * vis * a2 / (d*d)) / 3.14159265;
}
