// Same packed pages and sparse fallback as webgpu/light-pages.js.
// Directory and list offsets are scalar indices, lamp payloads use vec4 indices.
@group(0) @binding(1) var<storage, read> grid_meta: array<i32>;
@group(0) @binding(2) var<storage, read> grid_data: array<vec4<f32>>;
// Kabin ızgarası (CPU pişmiş): başlık + lamba başına 4 kayıt + oklüzyon.
// [0]=(sayı,GX,GY,GZ) [1]=min [2]=boyut; blok=124 vec4.
@group(0) @binding(12) var<storage, read> cabin_grid: array<vec4<f32>>;
// ?opt= deneyi (opt = u32(frame.dbg.y); 0 iken varsayılan yol birebir korunur):
// pişmiş kabin oklüzyon atlası (8 x 6 x 216 R8Unorm; dilim 0..15 lamba,
// 16 ay, 17 güneş; katman başına 12 dolgulu dilim). s_probe burada bildirilir
// (car.wgsl'deki aynı bildirim kaldırıldı — tek bildirim kuralı; map/traffic
// s_probe bildirmiyordu, bu dosya sağlar). NOT: frame_bgl'de binding 13 henüz
// yok — Rust tarafı atlas dokusu + bağlama eklemeden pipeline kurulamaz.
@group(0) @binding(4) var s_probe: sampler;
@group(0) @binding(13) var t_cabin_atlas: texture_3d<f32>;

fn grid_f(base: u32, idx: u32) -> f32 {
    let w = cabin_grid[base + idx / 4u];
    return w[idx % 4u];
}

fn grid_at(base: u32, gx: u32, gy: u32, x: u32, y: u32, z: u32) -> f32 {
    return grid_f(base, (z * gy + y) * gx + x);
}

// Ay/güneş oklüzyonu (CPU ızgarası, düğüm başına 1 float; which: 0=ay, 1=güneş).
fn grid_directional(which: u32, cabin_pos: vec3<f32>) -> f32 {
    let hdr = cabin_grid[0];
    let gdims = vec3<f32>(hdr.y, hdr.z, hdr.w);
    let gmin = cabin_grid[1].xyz;
    let gsize = cabin_grid[2].xyz;
    let guvw = (cabin_pos - gmin) / max(gsize, vec3<f32>(1e-6));
    // ?opt=2 (tex): pişmiş atlastan tek tap (dilim 16 ay, 17 güneş).
    if ((u32(frame.dbg.y) & 2u) != 0u) {
        return cabin_atlas_vis(guvw, 16u + which);
    }
    let base = u32(cabin_grid[3].x) + which * 120u;
    return grid_vis(base, guvw, gdims);
}
fn grid_vis(base: u32, uvw: vec3<f32>, gdims: vec3<f32>) -> f32 {
    let gx = u32(gdims.x);
    let gy = u32(gdims.y);
    let gz = u32(gdims.z);
    let p = clamp(uvw, vec3<f32>(0.0), vec3<f32>(1.0)) * (gdims - vec3<f32>(1.0));
    let ix0 = u32(floor(p.x));
    let iy0 = u32(floor(p.y));
    let iz0 = u32(floor(p.z));
    let fx = p.x - f32(ix0);
    let fy = p.y - f32(iy0);
    let fz = p.z - f32(iz0);
    let ix1 = min(ix0 + 1u, gx - 1u);
    let iy1 = min(iy0 + 1u, gy - 1u);
    let iz1 = min(iz0 + 1u, gz - 1u);
    let c00 = mix(grid_at(base, gx, gy, ix0, iy0, iz0), grid_at(base, gx, gy, ix1, iy0, iz0), fx);
    let c10 = mix(grid_at(base, gx, gy, ix0, iy1, iz0), grid_at(base, gx, gy, ix1, iy1, iz0), fx);
    let c01 = mix(grid_at(base, gx, gy, ix0, iy0, iz1), grid_at(base, gx, gy, ix1, iy0, iz1), fx);
    let c11 = mix(grid_at(base, gx, gy, ix0, iy1, iz1), grid_at(base, gx, gy, ix1, iy1, iz1), fx);
    return mix(mix(c00, c10, fy), mix(c01, c11, fy), fz);
}

// Lamba döngüsü başına değişmeyen üçlü-doğrusal kurulum (düğüm indisleri +
// ağırlıklar): alıcı pikselde guvw/gdims sabittir, yalnız taban (b) lambaya
// göre değişir. grid_vis ile bit-eşdeğerdir (aynı sıra, aynı mix zinciri);
// derleyicinin döngü-dışına taşımasını garantilemek için elle ayrıldı.
struct GridInterp {
    gx: u32,
    gy: u32,
    ix0: u32,
    iy0: u32,
    iz0: u32,
    ix1: u32,
    iy1: u32,
    iz1: u32,
    fx: f32,
    fy: f32,
    fz: f32,
}

fn grid_interp(uvw: vec3<f32>, gdims: vec3<f32>) -> GridInterp {
    let gx = u32(gdims.x);
    let gy = u32(gdims.y);
    let gz = u32(gdims.z);
    let p = clamp(uvw, vec3<f32>(0.0), vec3<f32>(1.0)) * (gdims - vec3<f32>(1.0));
    let ix0 = u32(floor(p.x));
    let iy0 = u32(floor(p.y));
    let iz0 = u32(floor(p.z));
    var g: GridInterp;
    g.gx = gx;
    g.gy = gy;
    g.ix0 = ix0;
    g.iy0 = iy0;
    g.iz0 = iz0;
    g.fx = p.x - f32(ix0);
    g.fy = p.y - f32(iy0);
    g.fz = p.z - f32(iz0);
    g.ix1 = min(ix0 + 1u, gx - 1u);
    g.iy1 = min(iy0 + 1u, gy - 1u);
    g.iz1 = min(iz0 + 1u, gz - 1u);
    return g;
}

fn grid_vis_interp(base: u32, g: GridInterp) -> f32 {
    let c00 = mix(grid_at(base, g.gx, g.gy, g.ix0, g.iy0, g.iz0), grid_at(base, g.gx, g.gy, g.ix1, g.iy0, g.iz0), g.fx);
    let c10 = mix(grid_at(base, g.gx, g.gy, g.ix0, g.iy1, g.iz0), grid_at(base, g.gx, g.gy, g.ix1, g.iy1, g.iz0), g.fx);
    let c01 = mix(grid_at(base, g.gx, g.gy, g.ix0, g.iy0, g.iz1), grid_at(base, g.gx, g.gy, g.ix1, g.iy0, g.iz1), g.fx);
    let c11 = mix(grid_at(base, g.gx, g.gy, g.ix0, g.iy1, g.iz1), grid_at(base, g.gx, g.gy, g.ix1, g.iy1, g.iz1), g.fx);
    return mix(mix(c00, c10, g.fy), mix(c01, c11, g.fy), g.fz);
}

// Pişmiş atlas tek-tap oklüzyon (?opt=2, tex): 8 köşeli yazılım interpolasyonu
// yerine donanım üçlü-doğrusal örnekleme. Atlas 8 x 6 x 216, katman başına
// 12 dolgulu dilim (slice 0..15 lamba, 16 ay, 17 güneş).
fn cabin_atlas_vis(guvw: vec3<f32>, slice: u32) -> f32 {
    let ux = (clamp(guvw.x, 0.0, 1.0) * 7.0 + 0.5) / 8.0;
    let uy = (clamp(guvw.y, 0.0, 1.0) * 5.0 + 0.5) / 6.0;
    let uz = (f32(slice) * 12.0 + 1.0 + clamp(guvw.z, 0.0, 1.0) * 9.0 + 0.5) / 216.0;
    return textureSampleLevel(t_cabin_atlas, s_probe, vec3<f32>(ux, uy, uz), 0.0).r;
}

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

// Lamba toplamlarından (irradiance/flux/direction) son difüz+GGX sonucu. world_lamps ve
// world_lamps_topk aynı kuyruğu paylaşır (matematik birebir aynı).
fn lamps_resolve(irradiance: vec3<f32>, flux: vec3<f32>, direction: vec3<f32>, n: vec3<f32>, v: vec3<f32>,
                 diffuse: vec3<f32>, f0: vec3<f32>, f90: f32, rough: f32, spec_scale: f32) -> vec3<f32> {
    let len = length(direction);
    if (len <= 0.00001) { return vec3<f32>(0.0); }
    let l = direction / len;
    let h = (l + v) / max(length(l + v),0.00001);
    let vh = clamp(dot(v,h),0.0,1.0);
    let f = mix(f0,vec3<f32>(f90),exp2((-5.55473 * vh - 6.98316) * vh));
    let nl = clamp(dot(n,l),0.0,1.0);
    // spec_scale==0 (foliage/ksTree): speküler terim zaten +0 olurdu; 2 sqrt + div
    // zinciri (nv/nh/a2/gv/gl) atlanır. +0 toplama bit-eşdeğerdir (sonlu girdide).
    var spec_term = vec3<f32>(0.0);
    if (spec_scale > 0.0) {
        let nv = clamp(dot(n,v),0.0,1.0);
        let nh = clamp(dot(n,h),0.0,1.0);
        let a2 = rough * rough * rough * rough;
        let gv = nl * sqrt(nv * nv * (1.0 - a2) + a2);
        let gl = nv * sqrt(nl * nl * (1.0 - a2) + a2);
        let svis = 0.5 / max(gv + gl,0.000001);
        let d = nh * nh * (a2 - 1.0) + 1.0;
        spec_term = flux * nl * spec_scale * f * svis * a2 / (d*d);
    }
    return (irradiance * diffuse * (1.0 - f) + spec_term) / 3.14159265;
}

// webgpu/world-lighting.js: accumulate diffuse per source, evaluate GGX once.
fn world_lamps(pos: vec3<f32>, n: vec3<f32>, v: vec3<f32>, diffuse: vec3<f32>,
               f0: vec3<f32>, f90: f32, rough: f32, spec_scale: f32,
               receiver: bool, cabin_pos: vec3<f32>) -> vec3<f32> {
    let axes = vec3<f32>(-1.0,1.0,-1.0);
    let native = vec3<f32>(frame.native_pos.x,0.0,frame.native_pos.z) + pos * axes;
    let weights = vec3<f32>(0.2126,0.7152,0.0722);
    var irradiance = vec3<f32>(0.0);
    var flux = vec3<f32>(0.0);
    var direction = vec3<f32>(0.0);
    // Kabin ızgarası: CPU top-K + pişmiş oklüzyon (pencere testi yok).
    let grid_cnt = u32(cabin_grid[0].x);
    let opt = u32(frame.dbg.y); // ?opt= deney bayrakları (0 = varsayılan yol)
    if (receiver && grid_cnt > 0u) {
        let gdims = vec3<f32>(cabin_grid[0].y, cabin_grid[0].z, cabin_grid[0].w);
        let gmin = cabin_grid[1].xyz;
        let gsize = cabin_grid[2].xyz;
        let guvw = (cabin_pos - gmin) / max(gsize, vec3<f32>(1e-6));
        // Döngü-değişmezi: indis/ağırlık kurulumu fragment başına 1 kez.
        let gi = grid_interp(guvw, gdims);
        // ?opt=1 (k8): lamba döngüsü ilk 8'e kesilir.
        var lamp_n = grid_cnt;
        if ((opt & 1u) != 0u) {
            lamp_n = min(grid_cnt, 8u);
        }
        for (var k = 0u; k < lamp_n; k = k + 1u) {
            let b = 4u + k * 124u;
            let pr = cabin_grid[b];
            let cp = cabin_grid[b + 1u];
            if (cp.w <= 0.0) { continue; }
            // Siyah lamba: color (ve tüm katkılar) zaten +0 olurdu; d2/cutoff/oklüzyon öncesi ele (bit-eşdeğer).
            if (dot(cp.rgb, weights) <= 0.0) { continue; }
            let delta = pr.xyz - native;
            let d2 = dot(delta, delta);
            let ratio = d2 * pr.w;
            if (ratio >= 1.0) { continue; }
            let dir = delta * inverseSqrt(max(d2, 0.000001));
            let rr = 1.0 - ratio * ratio;
            var cutoff = rr * rr;
            let cd = cabin_grid[b + 2u];
            let ca = cabin_grid[b + 3u];
            if (ca.x > -1.0) {
                let angle = dot(cd.xyz, -dir);
                if (angle <= ca.y) { continue; }
                cutoff *= smoothstep(ca.y, ca.x, angle);
            }
            let world_dir = dir * axes;
            // Tam-sıfır oklüzyon: renk ölçeği kurulmadan önce ele; katkılar
            // (irradiance/flux/direction) zaten +0/-0 olurdu, atlama bit-eşdeğerdir.
            // ?opt=2 (tex): 8 köşe yazılım interpolasyonu yerine atlas tek-tap (dilim k = lamba k).
            var cvis = grid_vis_interp(b + 4u, gi);
            if ((opt & 2u) != 0u) {
                cvis = cabin_atlas_vis(guvw, k);
            }
            if (cvis == 0.0) { continue; }
            var color = cp.rgb * cutoff * cp.w / max(d2, 0.01);
            color *= frame.dark2.y; // ?dark lamba şiddeti (1.0 = değişmez)
            color /= 1.0 + dot(color, weights) / 8.0;
            color *= cvis;
            irradiance += color * max(dot(n, world_dir), 0.0);
            flux += color;
            direction += world_dir * dot(color, weights);
        }
    } else {
    let offset = lamp_offset(vec3<i32>(floor(native / f32(grid_meta[0]))));
    if (offset < 0) { return vec3<f32>(0.0); }
    let base = grid_meta[2] * 4 + offset;
    let count = grid_word(base);
    var gaps: mat2x3<f32>;
    if (receiver) { gaps = cabin_gaps(cabin_pos); }
    // Güneş filtresi lamba bağımsız: döngü dışına alındı (bit-eşdeğer).
    let day_dim = clamp(1.0 - frame.sun_dir.w, 0.0, 1.0);
    for (var i = 0; i < count; i++) {
        let id = grid_word(base + 1 + i);
        let power = select(day_dim, 1.0, id < 0);
        if (power <= 0.0) { continue; }
        let source = grid_meta[1] + 3 * select(id,-id-1,id < 0);
        let lamp = grid_data[source];
        let delta = lamp.xyz - native;
        let d2 = dot(delta,delta);
        let ratio = d2 * lamp.w;
        if (ratio >= 1.0) { continue; }
        let dir = delta * inverseSqrt(max(d2,0.000001));
        let rr = 1.0 - ratio * ratio;
        var cutoff = rr * rr;
        let light = grid_data[source+1];
        // Sönük lamba rengi: color (ve tüm katkılar) zaten +0 olurdu;
        // koni/smoothstep/tonemap öncesi ele (bit-eşdeğer).
        if (dot(light.rgb, weights) <= 0.0) { continue; }
        if (light.w > -1.0) {
            let cone = grid_data[source+2];
            let angle = dot(cone.xyz,-dir);
            if (angle <= cone.w) { continue; }
            cutoff *= smoothstep(cone.w,light.w,angle);
        }
        let world_dir = dir * axes;
        // Tam-sıfır görünürlük: renk ölçeğiyle aynı sırada çarpılacağı için
        // (önce tonemap böleni, sonra görünürlük) atlama bit-eşdeğerdir.
        var vis = 1.0;
        if (receiver) {
            vis = cabin_lamp_visibility(cabin_pos, world_dir, sqrt(d2), gaps);
            if (vis == 0.0) { continue; }
        }
        var color = light.rgb * cutoff * power / max(d2,0.01);
        color *= frame.dark2.y; // ?dark lamba şiddeti (1.0 = değişmez)
        color /= 1.0 + dot(color,weights) / 8.0;
        if (receiver) { color *= vis; }
        irradiance += color * max(dot(n,world_dir),0.0);
        flux += color;
        direction += world_dir * dot(color,weights);
    }
    }
    return lamps_resolve(irradiance, flux, direction, n, v, diffuse, f0, f90, rough, spec_scale);
}

// Yerel arabanın DIŞ gövdesi: CPU'da her karede seçilen en güçlü K lamba (kabin ızgarası
// kayıtları, cabin_grid.rs). Hücre yürüyüşü ve depolama okuması yok; oklüzyon yok (dış yüzey).
// Formüller hücre yolunun aynısı; fark yalnız K'nın dışındaki zayıf lambaların (~%10) atılması.
fn world_lamps_topk(pos: vec3<f32>, n: vec3<f32>, v: vec3<f32>, diffuse: vec3<f32>,
                    f0: vec3<f32>, f90: f32, rough: f32, spec_scale: f32) -> vec3<f32> {
    let axes = vec3<f32>(-1.0,1.0,-1.0);
    let native = vec3<f32>(frame.native_pos.x,0.0,frame.native_pos.z) + pos * axes;
    let weights = vec3<f32>(0.2126,0.7152,0.0722);
    var irradiance = vec3<f32>(0.0);
    var flux = vec3<f32>(0.0);
    var direction = vec3<f32>(0.0);
    let grid_cnt = u32(cabin_grid[0].x);
    // ?opt=1 (k8): dış gövde top-K döngüsü ilk 8'e kesilir.
    var lamp_n = grid_cnt;
    if ((u32(frame.dbg.y) & 1u) != 0u) {
        lamp_n = min(grid_cnt, 8u);
    }
    for (var k = 0u; k < lamp_n; k = k + 1u) {
        let b = 4u + k * 124u;
        let pr = cabin_grid[b];
        let cp = cabin_grid[b + 1u];
        if (cp.w <= 0.0) { continue; }
        if (dot(cp.rgb, weights) <= 0.0) { continue; }
        let delta = pr.xyz - native;
        let d2 = dot(delta, delta);
        let ratio = d2 * pr.w;
        if (ratio >= 1.0) { continue; }
        let dir = delta * inverseSqrt(max(d2, 0.000001));
        let rr = 1.0 - ratio * ratio;
        var cutoff = rr * rr;
        let ca = cabin_grid[b + 3u];
        if (ca.x > -1.0) {
            let cd = cabin_grid[b + 2u];
            let angle = dot(cd.xyz, -dir);
            if (angle <= ca.y) { continue; }
            cutoff *= smoothstep(ca.y, ca.x, angle);
        }
        let world_dir = dir * axes;
        var color = cp.rgb * cutoff * cp.w / max(d2, 0.01);
        color *= frame.dark2.y; // ?dark lamba şiddeti (1.0 = değişmez)
        color /= 1.0 + dot(color, weights) / 8.0;
        irradiance += color * max(dot(n, world_dir), 0.0);
        flux += color;
        direction += world_dir * dot(color, weights);
    }
    return lamps_resolve(irradiance, flux, direction, n, v, diffuse, f0, f90, rough, spec_scale);
}
