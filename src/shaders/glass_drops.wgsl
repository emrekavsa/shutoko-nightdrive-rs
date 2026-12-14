// pfxWindscreen damga cizimi: `src/windscreen-drops.js` WindscreenDrops birebir portu.
// Yedek `src/particle-stamp.js` degil: CPU kaynagi `windscreen_particles.rs`
// (pfxWindscreen boncuk simi) oldugu icin bu pass onun `pack()` ciktisini cizer.
// particle-stamp yalniz RainParticles snapshot damgasidir (CSP yedek yol,
// `GlassWater` drops kurulamazsa); burada baglanmaz.
//
// Vertex (`material.vertexNode`): side = velocity yonu (axis), up = dikey
// (axis.y, -axis.x); paneUv = center + (axis*corner.x*radius.x +
// up*corner.y*radius.y) * aspect; atlasUv = rect.xy + paneUv * rect.zw;
// clip = (atlasUv.x*2-1, 1-atlasUv.y*2, 0, 1). aspect pane UV kutusunun iki
// eksenidir (`misc.zw`, `glass-rain.js` `_paneAspect`).
//
// Fragment (`material.fragmentNode`): noise'lu disk, plateau yukseklik 1 +
// yumusak kenar, RG = velocity*10 (isaretli, pack'te -v*scale), B = yogunluk,
// A = 1; hepsi rim fade ile carpilmis (premultiplied). Blend: src ONE,
// dst ONE_MINUS_SRC_ALPHA (`CustomBlending`, depthTest/Write kapali, cift yon).
// Cikis `glass_water` atlasina (RGBA16F) yazilir; state compute'tan SONRA,
// ayni `write` dokusuna, temizlemeden eklenir (`render(..., clear:false)`
// sematigi; kapali kapi arkasinda cagrilmaz).
//
// Baglanti: `renderer.rs` instanced render pipeline (6 instance buffer:
// rect/center/axis/radius/data/misc) + `Engine::step_windscreen` pack beslemesi
// (`pane_rects` = WATER_RECTS slot sirasi, `velocity_scale` = 1.5 JS
// `WindscreenDrops.update` varsayilani). Canli kapi (`GLASS_WATER_LIVE) kapali:
// iz/final/optik + mip zinciri + damga detayi (`drops.dds`) + ortam kubu henuz
// bagli degil.

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) tex: vec2<f32>,
    @location(1) data: vec4<f32>,
    @location(2) seed_size: vec2<f32>,
};

@vertex
fn vs_main(
    @builtin(vertex_index) vid: u32,
    @location(0) rect: vec4<f32>,
    @location(1) center: vec2<f32>,
    @location(2) axis: vec2<f32>,
    @location(3) radius: vec2<f32>,
    @location(4) data: vec4<f32>,
    @location(5) misc: vec4<f32>,
) -> VsOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(1.0, -1.0),
        vec2<f32>(-1.0, 1.0),
        vec2<f32>(-1.0, 1.0),
        vec2<f32>(1.0, -1.0),
        vec2<f32>(1.0, 1.0),
    );
    let corner = corners[vid % 6u];
    let aspect = misc.zw;
    let up = vec2<f32>(axis.y, -axis.x);
    let pane_uv = center + (axis * (corner.x * radius.x) + up * (corner.y * radius.y)) * aspect;
    let atlas_uv = rect.xy + pane_uv * rect.zw;
    var out: VsOut;
    out.clip = vec4<f32>(atlas_uv.x * 2.0 - 1.0, 1.0 - atlas_uv.y * 2.0, 0.0, 1.0);
    out.tex = corner;
    out.data = data;
    out.seed_size = vec2<f32>(misc.x, misc.y);
    return out;
}

fn drops_hash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453123);
}

fn drops_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (vec2<f32>(3.0) - f * 2.0);
    let a = drops_hash(i);
    let b = drops_hash(i + vec2<f32>(1.0, 0.0));
    let c = drops_hash(i + vec2<f32>(0.0, 1.0));
    let d = drops_hash(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let splash = in.data.w;
    let n = drops_noise(in.tex * mix(0.1, 0.5, splash) * 1.5 + vec2<f32>(in.seed_size.x * 131.7));
    let t = in.tex * mix(0.8, 1.4 + splash, n);
    if (dot(t, t) >= 1.0) {
        discard;
    }
    let distance = length(t) * in.seed_size.y;
    let split = mix(0.5, 0.2, splash);
    let a0 = 1.0 - split;
    let rim = clamp(1.0 - (distance - a0) / split, 0.0, 1.0);
    let halo = clamp(2.0 - distance, 0.0, 1.0) * 0.2 * (1.0 - splash);
    let inner = clamp(1.0 + (distance - a0) / split, 0.0, 1.0);
    let fade = max(rim, halo) * mix(1.0, inner, splash);
    return vec4<f32>(in.data.y, in.data.z, in.data.x, 1.0) * fade;
}
