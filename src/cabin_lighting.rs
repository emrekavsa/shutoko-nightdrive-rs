//! webgpu/cabin-lighting.js birebir (CPU kısmı): R35 cam izdüşümleri, 64² yumuşak maske dizisi,
//! 12×10×16 ortam ızgarası ve cam düzlem verisi. Gölgelendirici tarafı car.wgsl / driver.wgsl'dedir.

use std::collections::HashMap;

const EDGE_FADE: f64 = 0.035;
pub const MASK_RES: usize = 64;
pub const AMB_W: usize = 12;
pub const AMB_H: usize = 10;
pub const AMB_D: usize = 16;

type V3 = [f64; 3];
fn sub(a: V3, b: V3) -> V3 { [a[0] - b[0], a[1] - b[1], a[2] - b[2]] }
fn add(a: V3, b: V3) -> V3 { [a[0] + b[0], a[1] + b[1], a[2] + b[2]] }
fn mul(a: V3, s: f64) -> V3 { [a[0] * s, a[1] * s, a[2] * s] }
fn dot(a: V3, b: V3) -> f64 { a[0] * b[0] + a[1] * b[1] + a[2] * b[2] }
fn cross(a: V3, b: V3) -> V3 { [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]] }
fn len_sq(a: V3) -> f64 { dot(a, a) }
/// three.js Vector3.normalize: divideScalar(length || 1)
fn normalize(a: V3) -> V3 {
    let l = len_sq(a).sqrt();
    mul(a, 1.0 / if l == 0.0 { 1.0 } else { l })
}

pub struct Window {
    pub center: V3,
    pub normal: V3,
    pub area: f64,
    pub edges: Vec<[f64; 4]>,
    pub axis: V3,
    pub other: V3,
    pub u_min: f64,
    pub v_min: f64,
    pub width: f64,
    pub height: f64,
}

/// connectedWindows: eş konumlu köşeleri kaynak (1e-4 yuvarlama), üçgenleri birleştir; ≥3 noktalı bileşenler.
pub fn connected_windows(positions: &[f64], indices: Option<&[u32]>) -> Vec<Vec<V3>> {
    let count = positions.len() / 3;
    let points: Vec<V3> = (0..count).map(|i| [positions[i * 3], positions[i * 3 + 1], positions[i * 3 + 2]]).collect();
    let mut parent: Vec<usize> = (0..count).collect();
    fn root(parent: &mut Vec<usize>, mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    let mut join = |parent: &mut Vec<usize>, a: usize, b: usize| {
        let rb = root(parent, b);
        let ra = root(parent, a);
        parent[rb] = ra;
    };
    let mut welded: HashMap<[i64; 3], usize> = HashMap::new();
    for (i, p) in points.iter().enumerate() {
        // JS: Math.round(value * 10000) (yarım değerler +∞'a yuvarlanır)
        let key = [(p[0] * 10000.0 + 0.5).floor() as i64, (p[1] * 10000.0 + 0.5).floor() as i64, (p[2] * 10000.0 + 0.5).floor() as i64];
        if let Some(&first) = welded.get(&key) {
            join(&mut parent, i, first);
        } else {
            welded.insert(key, i);
        }
    }
    let total = indices.map(|x| x.len()).unwrap_or(count);
    let mut i = 0;
    while i < total {
        let at = |k: usize| indices.map(|x| x[k] as usize).unwrap_or(k);
        let a = at(i);
        join(&mut parent, a, at(i + 1));
        join(&mut parent, a, at(i + 2));
        i += 3;
    }
    let mut order: Vec<usize> = Vec::new();
    let mut groups: HashMap<usize, Vec<V3>> = HashMap::new();
    for (i, p) in points.iter().enumerate() {
        let c = root(&mut parent, i);
        groups.entry(c).or_insert_with(|| {
            order.push(c);
            Vec::new()
        });
        groups.get_mut(&c).unwrap().push(*p);
    }
    order.into_iter().map(|c| groups.remove(&c).unwrap()).filter(|g| g.len() >= 3).collect()
}

fn turn(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

fn hull(points: &mut Vec<[f64; 2]>) -> Vec<[f64; 2]> {
    points.sort_by(|a, b| a[0].partial_cmp(&b[0]).unwrap().then(a[1].partial_cmp(&b[1]).unwrap()));
    let chain = |list: &[[f64; 2]]| {
        let mut result: Vec<[f64; 2]> = Vec::new();
        for &p in list {
            while result.len() >= 2 && turn(result[result.len() - 2], result[result.len() - 1], p) <= 1e-8 {
                result.pop();
            }
            result.push(p);
        }
        result.pop();
        result
    };
    let mut out = chain(points);
    points.reverse();
    out.extend(chain(points));
    out
}

pub fn window_plane(points: &[V3], cabin_center: V3) -> Option<Window> {
    let mut center = [0.0; 3];
    for p in points {
        center = add(center, *p);
    }
    let center = mul(center, 1.0 / points.len() as f64);
    let offsets: Vec<V3> = points.iter().map(|p| sub(*p, center)).collect();
    let mut longest = offsets[0];
    for p in &offsets[1..] {
        if len_sq(*p) > len_sq(longest) {
            longest = *p;
        }
    }
    let axis = normalize(longest);
    let mut largest = [0.0; 3];
    for p in &offsets {
        let c = cross(axis, *p);
        if len_sq(c) > len_sq(largest) {
            largest = c;
        }
    }
    let mut normal = normalize(largest);
    if dot(normal, sub(center, cabin_center)) < 0.0 {
        normal = mul(normal, -1.0);
    }
    let other = cross(normal, axis);
    let mut flat: Vec<[f64; 2]> = offsets.iter().map(|p| [dot(*p, axis), dot(*p, other)]).collect();
    let outline = hull(&mut flat);
    if outline.len() < 3 {
        return None;
    }
    let mut area = 0.0;
    let mut edges = Vec::with_capacity(outline.len());
    for (i, p) in outline.iter().enumerate() {
        let next = outline[(i + 1) % outline.len()];
        area += p[0] * next[1] - p[1] * next[0];
        let inward = normalize(add(mul(axis, p[1] - next[1]), mul(other, next[0] - p[0])));
        let on_edge = add(add(center, mul(axis, p[0])), mul(other, p[1]));
        edges.push([inward[0], inward[1], inward[2], -dot(inward, on_edge)]);
    }
    let fold = |f: fn(f64, f64) -> f64, init: f64, k: usize| outline.iter().fold(init, |a, p| f(a, p[k]));
    let u_min = fold(f64::min, f64::INFINITY, 0) - EDGE_FADE;
    let v_min = fold(f64::min, f64::INFINITY, 1) - EDGE_FADE;
    let width = fold(f64::max, f64::NEG_INFINITY, 0) + EDGE_FADE - u_min;
    let height = fold(f64::max, f64::NEG_INFINITY, 1) + EDGE_FADE - v_min;
    Some(Window { center, normal, area: area * 0.5, edges, axis, other, u_min, v_min, width, height })
}

fn js_round(v: f64) -> f64 {
    (v + 0.5).floor()
}

pub fn window_masks(windows: &[Window]) -> Vec<u8> {
    let mut data = vec![0u8; MASK_RES * MASK_RES * windows.len()];
    for (layer, w) in windows.iter().enumerate() {
        for y in 0..MASK_RES {
            for x in 0..MASK_RES {
                let point = add(
                    add(w.center, mul(w.axis, w.u_min + w.width * (x as f64 + 0.5) / MASK_RES as f64)),
                    mul(w.other, w.v_min + w.height * (y as f64 + 0.5) / MASK_RES as f64),
                );
                let mut distance = f64::INFINITY;
                for e in &w.edges {
                    distance = distance.min(point[0] * e[0] + point[1] * e[1] + point[2] * e[2] + e[3]);
                }
                let t = ((distance + EDGE_FADE) / (2.0 * EDGE_FADE)).clamp(0.0, 1.0);
                data[x + MASK_RES * (y + MASK_RES * layer)] = js_round(255.0 * t * t * (3.0 - 2.0 * t)) as u8;
            }
        }
    }
    data
}

/// Her katmanda yalnız 255 texel'lerden oluşan en büyük eksen-hizalı dikdörtgen (histogram yöntemi).
/// Bilinear örnekleme texel merkezleri [x0, x1] içindeyken yalnız bu texel'leri okur → sonuç tam 1.0.
/// Boş dikdörtgen: umin > umax (hiçbir uv eşleşmez).
pub fn solid_rects(masks: &[u8], layers: usize) -> Vec<f32> {
    let mut out = Vec::with_capacity(layers * 4);
    for layer in 0..layers {
        let m = &masks[layer * MASK_RES * MASK_RES..(layer + 1) * MASK_RES * MASK_RES];
        let mut heights = [0usize; MASK_RES];
        let mut best = (0usize, 0usize, 0usize, 0usize, 0usize); // alan, x0, x1, y0, y1
        for y in 0..MASK_RES {
            for x in 0..MASK_RES {
                heights[x] = if m[x + MASK_RES * y] == 255 { heights[x] + 1 } else { 0 };
            }
            for x0 in 0..MASK_RES {
                let mut h = usize::MAX;
                for x1 in x0..MASK_RES {
                    h = h.min(heights[x1]);
                    if h == 0 { break; }
                    let area = h * (x1 - x0 + 1);
                    if area > best.0 { best = (area, x0, x1, y + 1 - h, y); }
                }
            }
        }
        if best.0 == 0 {
            out.extend([1.0, 1.0, 0.0, 0.0]);
        } else {
            let r = MASK_RES as f32;
            out.extend([(best.1 as f32 + 0.5) / r, (best.3 as f32 + 0.5) / r, (best.2 as f32 + 0.5) / r, (best.4 as f32 + 0.5) / r]);
        }
    }
    out
}

pub fn ambient_grid(windows: &[Window], min: V3, size: V3) -> Vec<u8> {
    let mut data = vec![0u8; AMB_W * AMB_H * AMB_D];
    for z in 0..AMB_D {
        for y in 0..AMB_H {
            for x in 0..AMB_W {
                let point = add(
                    [
                        (x as f64 + 0.5) / AMB_W as f64 * size[0],
                        (y as f64 + 0.5) / AMB_H as f64 * size[1],
                        (z as f64 + 0.5) / AMB_D as f64 * size[2],
                    ],
                    min,
                );
                let mut open = 0.0;
                for w in windows {
                    let offset = sub(w.center, point);
                    let d2 = len_sq(offset).max(0.001);
                    let cosine = (dot(w.normal, offset) / d2.sqrt()).max(0.0);
                    open += w.area * cosine / (d2 + w.area / std::f64::consts::PI);
                }
                data[x + AMB_W * (y + AMB_H * z)] = js_round(255.0 * (0.36 + 0.59 * (open / std::f64::consts::PI).min(1.0))) as u8;
            }
        }
    }
    data
}

#[derive(Clone)]
pub struct CabinLighting {
    pub planes: Vec<f32>,
    /// Her pencere için maskenin tam 1.0 olduğu en büyük dikdörtgen (uv: umin, vmin, umax, vmax); içinde örnekleme gerekmez.
    pub rects: Vec<f32>,
    pub masks: Vec<u8>,
    pub ambient: Vec<u8>,
    pub amb_min: [f32; 3],
    pub amb_size: [f32; 3],
    pub count: usize,
}

/// createR35CabinLighting: dört cam düğümünün (araç-kök uzayı) üçgen ağlarından.
pub fn build(meshes: &[(Vec<f64>, Option<Vec<u32>>)]) -> Option<CabinLighting> {
    let mut components: Vec<Vec<V3>> = Vec::new();
    for (positions, indices) in meshes {
        components.extend(connected_windows(positions, indices.as_deref()));
    }
    if components.is_empty() {
        return None;
    }
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for p in components.iter().flatten() {
        for k in 0..3 {
            min[k] = min[k].min(p[k]);
            max[k] = max[k].max(p[k]);
        }
    }
    let center = mul(add(min, max), 0.5);
    let windows: Vec<Window> = components.iter().filter_map(|c| window_plane(c, center)).filter(|w| w.area > 0.01).collect();
    if windows.len() != 6 {
        return None;
    }
    let mut amb_min = sub(min, [0.1, 0.25, 0.15]);
    let amb_max = add(max, [0.1, 0.25, 0.15]);
    amb_min[1] -= 0.65;
    let amb_size = sub(amb_max, amb_min);
    let mut planes = Vec::with_capacity(windows.len() * 12);
    for w in &windows {
        let n = w.normal;
        planes.extend([n[0] as f32, n[1] as f32, n[2] as f32, dot(n, w.center) as f32]);
        let a = mul(w.axis, 1.0 / w.width);
        planes.extend([a[0] as f32, a[1] as f32, a[2] as f32, ((-dot(w.axis, w.center) - w.u_min) / w.width) as f32]);
        let o = mul(w.other, 1.0 / w.height);
        planes.extend([o[0] as f32, o[1] as f32, o[2] as f32, ((-dot(w.other, w.center) - w.v_min) / w.height) as f32]);
    }
    let masks = window_masks(&windows);
    let rects = solid_rects(&masks, windows.len());
    Some(CabinLighting {
        planes,
        rects,
        masks,
        ambient: ambient_grid(&windows, amb_min, amb_size),
        amb_min: [amb_min[0] as f32, amb_min[1] as f32, amb_min[2] as f32],
        amb_size: [amb_size[0] as f32, amb_size[1] as f32, amb_size[2] as f32],
        count: windows.len(),
    })
}
