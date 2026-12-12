// 512x512 Headlight SpotLight Shadow Map (scene.js:645 — near 0.15, far 100, bias 0.0003)
// Depth-only pass for map tiles and instanced traffic vehicles.

struct ShadowUniform {
    view_proj: mat4x4<f32>,
    native_pos: vec4<f32>,
};

@group(0) @binding(0) var<uniform> shadow: ShadowUniform;

@vertex
fn vs_map(@location(0) pos_native: vec3<f32>) -> @builtin(position) vec4<f32> {
    let world_pos = vec3<f32>(-pos_native.x + shadow.native_pos.x, pos_native.y, -pos_native.z + shadow.native_pos.z);
    return shadow.view_proj * vec4<f32>(world_pos, 1.0);
}

@vertex
fn vs_traffic(
    @location(0) pos: vec3<f32>,
    @location(3) inst_pos_yaw: vec4<f32>,
    @location(4) inst_pitch_roll: vec4<f32>,
) -> @builtin(position) vec4<f32> {
    let yaw = inst_pos_yaw.w;
    let cy = cos(yaw);
    let sy = sin(yaw);
    let cp = cos(inst_pitch_roll.x);
    let sp = sin(inst_pitch_roll.x);
    let p1 = vec3<f32>(pos.x, pos.y * cp - pos.z * sp, pos.y * sp + pos.z * cp);
    let world_pos = vec3<f32>(p1.x * cy + p1.z * sy, p1.y, -p1.x * sy + p1.z * cy) + inst_pos_yaw.xyz;
    return shadow.view_proj * vec4<f32>(world_pos, 1.0);
}
