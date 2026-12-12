// Signed distance from the receiving pixel to each window is independent of the lamp.
fn cabin_gaps(origin: vec3<f32>) -> mat2x3<f32> {
    let a = cabin.planes[0]; let b = cabin.planes[3]; let c = cabin.planes[6];
    let d = cabin.planes[9]; let e = cabin.planes[12]; let f = cabin.planes[15];
    return mat2x3<f32>(
        vec3<f32>(a.w - dot(a.xyz, origin), b.w - dot(b.xyz, origin), c.w - dot(c.xyz, origin)),
        vec3<f32>(d.w - dot(d.xyz, origin), e.w - dot(e.xyz, origin), f.w - dot(f.xyz, origin)));
}

fn cabin_window(i: u32, origin: vec3<f32>, dir: vec3<f32>, gap: f32, distance: f32) -> f32 {
    let outward = dot(cabin.planes[i * 3u].xyz, dir);
    let t = gap / max(outward, 0.001);
    if (outward <= 0.001 || t <= 0.0 || t >= distance) { return 0.0; }
    let hit = vec4<f32>(origin + dir * t, 1.0);
    let uv = vec2<f32>(dot(cabin.planes[i * 3u + 1u], hit), dot(cabin.planes[i * 3u + 2u], hit));
    if (any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0))) { return 0.0; }
    let r = cabin.rects[i];
    if (cabin.params.y < 0.5 && all(uv >= r.xy) && all(uv <= r.zw)) { return 1.0; }
    return textureSampleLevel(t_cabin_mask, s_probe, uv, i, 0.0).r;
}

fn cabin_lamp_visibility(origin: vec3<f32>, world_dir: vec3<f32>, distance: f32, gaps: mat2x3<f32>) -> f32 {
    let dir = (cabin.world_to_cabin * vec4<f32>(world_dir, 0.0)).xyz;
    // Unused slots have zero normals, so they fail the outward test.
    var visible = cabin_window(0u, origin, dir, gaps[0].x, distance);
    visible = max(visible, cabin_window(1u, origin, dir, gaps[0].y, distance));
    visible = max(visible, cabin_window(2u, origin, dir, gaps[0].z, distance));
    visible = max(visible, cabin_window(3u, origin, dir, gaps[1].x, distance));
    visible = max(visible, cabin_window(4u, origin, dir, gaps[1].y, distance));
    visible = max(visible, cabin_window(5u, origin, dir, gaps[1].z, distance));
    return visible;
}

fn cabin_visibility(origin: vec3<f32>, world_dir: vec3<f32>, distance: f32) -> f32 {
    return cabin_lamp_visibility(origin, world_dir, distance, cabin_gaps(origin));
}
