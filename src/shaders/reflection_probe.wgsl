// Three.js PMREMUtils.ggxConvolution, stored as native cube mips.
@group(0) @binding(0) var source: texture_cube<f32>;
@group(0) @binding(1) var source_sampler: sampler;
@group(0) @binding(2) var filtered: texture_storage_2d_array<rgba16float, write>;

fn cube_direction(uv: vec2<f32>, face: u32) -> vec3<f32> {
    let x = uv.x;
    let y = uv.y;
    switch face {
        case 0u: { return normalize(vec3<f32>(1.0, -y, -x)); }
        case 1u: { return normalize(vec3<f32>(-1.0, -y, x)); }
        case 2u: { return normalize(vec3<f32>(x, 1.0, y)); }
        case 3u: { return normalize(vec3<f32>(x, -1.0, -y)); }
        case 4u: { return normalize(vec3<f32>(x, -y, 1.0)); }
        default: { return normalize(vec3<f32>(-x, -y, -1.0)); }
    }
}

@compute @workgroup_size(8, 8, 1)
fn filter_probe(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(filtered);
    if (any(id.xy >= size)) { return; }

    let uv = (vec2<f32>(id.xy) + 0.5) / vec2<f32>(size) * 2.0 - 1.0;
    let n = cube_direction(uv, id.z);
    let up = select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 0.0, 1.0), abs(n.z) < 0.999);
    let tangent = normalize(cross(up, n));
    let bitangent = cross(n, tangent);

    // Inverse of PMREMUtils.roughnessToMip for the four filtered mip levels.
    let level = log2(f32(textureDimensions(source).x) / f32(size.x));
    let roughness = 1.0 - sqrt(1.0 - level / 4.0);
    let alpha = roughness * roughness;
    let alpha2 = alpha * alpha;
    const SAMPLES = 256u;
    var sum = vec3<f32>(0.0);
    var weight = 0.0;
    for (var i = 0u; i < SAMPLES; i++) {
        let xi = f32(i) / f32(SAMPLES);
        let phi = f32(reverseBits(i)) * (6.28318530718 / 4294967296.0);
        let inv_q = 1.0 / (1.0 - xi + alpha2 * xi);
        let ndotl = (1.0 - xi - alpha2 * xi) * inv_q;
        if (ndotl > 0.0) {
            let sin_theta = 2.0 * alpha * sqrt(xi * (1.0 - xi)) * inv_q;
            let direction = n * ndotl
                + (tangent * cos(phi) + bitangent * sin(phi)) * sin_theta;
            let radiance = textureSampleLevel(source, source_sampler, direction, 0.0).rgb;
            if (all(abs(radiance) <= vec3<f32>(65504.0))) {
                sum += radiance * ndotl;
                weight += ndotl;
            }
        }
    }
    textureStore(filtered, id.xy, id.z, vec4<f32>(sum / max(weight, 1.0), 1.0));
}
