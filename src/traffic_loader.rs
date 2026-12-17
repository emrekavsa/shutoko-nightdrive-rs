//! web/traffic-loader.js portu: trafik filosu (GLB ayrıştırma, malzeme/lamba kovaları, motora model/doku/batch ekleme).
//! KTX2/WebP görüntü çözme (Basis transcoder, createImageBitmap) tarayıcı tarafında kalır; çözülmüş dokular buraya verilir.
use crate::car_loader::{glb_parts, mat4_mul, node_local_matrix, read_accessor, transform_normal, transform_point, Mat};
use serde_json::Value;
use std::collections::HashMap;

pub trait TrafficSink {
    #[allow(clippy::too_many_arguments)]
    fn begin_traffic_model(&mut self, id: &str, mass: f32, max_speed: f32, dynamic: f32, vertices: &[f32], indices: &[f32], vintage: bool) -> u32;
    fn add_traffic_texture(&mut self, model: u32, width: u32, height: u32, mips: u32, bc7: bool, data: &[u8]) -> i32;
    fn add_traffic_detail(&mut self, model: u32, width: u32, height: u32, mips: u32, bc7: bool, data: &[u8]) -> i32;
    #[allow(clippy::too_many_arguments)]
    fn add_traffic_batch(&mut self, model: u32, r: f32, g: f32, b: f32, roughness: f32, is_paint: bool, is_glass: bool, is_brake: bool,
        lamp_kind: u8, texture_index: i32, vertices: &[u8], indices: &[u8], detail_index: i32, detail_amount: f32, detail_repeat: f32);
}

#[derive(Debug)]
pub struct TrafficImage { pub index: usize, pub mime: String, pub name: String, pub bytes: Vec<u8> }

/// traffic-fleet.js applyAcMaterialDetails: KN5 baseColor AO haritası + txDetail.
/// amount/repeat, baz haritayla aynı dosyaysa atlanır (çift çarpım olmasın diye).
#[derive(Debug, Clone, Copy)]
pub struct DetailTex { pub image_idx: usize, pub amount: f32, pub repeat: f32 }

pub struct Bucket {
    mat_idx: usize,
    is_paint: bool,
    is_glass: bool,
    is_brake: bool,
    lamp_kind: u8,
    verts: Vec<f32>,
    idxs: Vec<u32>,
    v_total: u32,
}

pub struct VehiclePlan {
    pub images: Vec<TrafficImage>,
    mat_img: HashMap<usize, usize>,
    buckets: Vec<Bucket>,
    materials: Vec<Value>,
    /// malzeme → AC detay dokusu (görüntü indexi, miktar, UV tekrarı)
    pub detail: HashMap<usize, DetailTex>,
    /// image index → motor doku indeksi (add_traffic_texture dönüşü)
    pub texture_indices: HashMap<usize, i32>,
    /// detail image index → motor doku indeksi (lineer yüklenir)
    pub detail_indices: HashMap<usize, i32>,
    pub model_idx: Option<u32>,
    /// JS groundOffset karşılığı: tekerlek tabanı orijinin altındaysa uygulanan Y yükseltmesi (baked).
    pub ground_offset: f32,
}

fn truthy(v: &Value) -> bool {
    match v { Value::Null => false, Value::Bool(b) => *b, Value::Number(n) => n.as_f64().map(|x| x != 0.0 && !x.is_nan()).unwrap_or(true), Value::String(s) => !s.is_empty(), _ => true }
}

/// Bazı modellerde (audi-a4 vb.) far/kuyruk lamba camı pencere camı mesh'inin içinde. Trafik camı opak ve koyu
/// çizildiği için (TrafficFleet.prepareWindow) lambayı örtüyordu. Far/kuyruk lamba üçgenlerine LENS_R'den yakın cam
/// üçgenleri çıkarılır; alttaki lamba mesh'i (doku + gece emissive) görünür. Yalnız-fren (arka cam üçüncü stop) hariç.
const LENS_R: f32 = 0.045;
fn strip_lamp_lens_glass(buckets: &mut [Bucket]) {
    let mut lamp_pts: Vec<[f32; 3]> = Vec::new();
    for b in buckets.iter().filter(|b| !b.is_glass && (b.lamp_kind == 1 || b.lamp_kind == 2)) {
        for t in b.idxs.chunks_exact(3) {
            let p = |i: u32| { let k = i as usize * 8; [b.verts[k], b.verts[k + 1], b.verts[k + 2]] };
            let (a, c, d) = (p(t[0]), p(t[1]), p(t[2]));
            lamp_pts.extend_from_slice(&[a, c, d, [(a[0] + c[0] + d[0]) / 3.0, (a[1] + c[1] + d[1]) / 3.0, (a[2] + c[2] + d[2]) / 3.0]]);
        }
    }
    if lamp_pts.is_empty() { return; }
    for b in buckets.iter_mut().filter(|b| b.is_glass) {
        let verts = &b.verts;
        let mut kept = Vec::with_capacity(b.idxs.len());
        for t in b.idxs.chunks_exact(3) {
            let p = |i: u32| { let k = i as usize * 8; [verts[k], verts[k + 1], verts[k + 2]] };
            let (a, c, d) = (p(t[0]), p(t[1]), p(t[2]));
            let cen = [(a[0] + c[0] + d[0]) / 3.0, (a[1] + c[1] + d[1]) / 3.0, (a[2] + c[2] + d[2]) / 3.0];
            let near = lamp_pts.iter().any(|q| { let (dx, dy, dz) = (q[0] - cen[0], q[1] - cen[1], q[2] - cen[2]); dx * dx + dy * dy + dz * dz < LENS_R * LENS_R });
            if !near { kept.extend_from_slice(t); }
        }
        b.idxs = kept;
    }
}

#[derive(Clone, Copy, PartialEq)]
enum LampRole { None, Tail, BrakeOnly, BrakeMixed, Head, Cover, Generic }

fn contains_ci(hay: &str, needles: &[&str]) -> bool {
    let l = hay.to_ascii_lowercase();
    needles.iter().any(|n| l.contains(n))
}

pub fn parse_vehicle(glb: &[u8], vehicle: &Value) -> Result<VehiclePlan, String> {
    let (gltf, views) = glb_parts(glb)?;
    let materials: Vec<Value> = gltf["materials"].as_array().cloned().unwrap_or_default();
    let mut mat_img: HashMap<usize, usize> = HashMap::new();
    for (i, m) in materials.iter().enumerate() {
        let Some(ti) = m["pbrMetallicRoughness"]["baseColorTexture"]["index"].as_u64() else { continue };
        let tex = &gltf["textures"][ti as usize];
        let img = tex["extensions"]["KHR_texture_basisu"]["source"].as_u64()
            .or_else(|| tex["extensions"]["EXT_texture_webp"]["source"].as_u64())
            .or_else(|| tex["source"].as_u64());
        if let Some(img) = img { mat_img.insert(i, img as usize); }
    }
    // JS: [...new Set(matImg.values())] — Map ekleme sırası (malzeme sırası)
    let mut order: Vec<usize> = Vec::new();
    let mut seen = Vec::new();
    for i in 0..materials.len() { if let Some(&img) = mat_img.get(&i) { if !seen.contains(&img) { seen.push(img); order.push(img); } } }
    // AC detay dokuları da aynı görüntü havuzuna girer (adları stem karşılaştırması için saklanır).
    fn stem(name: &str) -> String {
        let base = name.rsplit('/').next().unwrap_or(name);
        match base.rsplit_once('.') { Some((s, _)) => s.to_lowercase(), None => base.to_lowercase() }
    }
    let mut detail: HashMap<usize, DetailTex> = HashMap::new();
    for (i, m) in materials.iter().enumerate() {
        let d = &m["extras"]["acMaterialDetail"];
        let Some(ti) = d["texture"].as_u64() else { continue };
        let tex = &gltf["textures"][ti as usize];
        let img = tex["extensions"]["KHR_texture_basisu"]["source"].as_u64()
            .or_else(|| tex["extensions"]["EXT_texture_webp"]["source"].as_u64())
            .or_else(|| tex["source"].as_u64());
        let Some(img) = img.map(|v| v as usize) else { continue };
        let Some(&base) = mat_img.get(&i) else { continue };
        let base_nm = gltf["images"][base]["name"].as_str().unwrap_or("");
        let det_nm = d["textureName"].as_str().map(|v| v.to_string())
            .unwrap_or_else(|| gltf["images"][img]["name"].as_str().unwrap_or("").to_string());
        if stem(&det_nm) == stem(base_nm) { continue; }
        let amount = d["amount"].as_f64().map(|v| v.clamp(0.0, 1.0) as f32).unwrap_or(1.0);
        let repeat = d["uvMultiplier"].as_f64().map(|v| v.max(0.001) as f32).unwrap_or(1.0);
        detail.insert(i, DetailTex { image_idx: img, amount, repeat });
    }
    for i in 0..materials.len() {
        if let Some(d) = detail.get(&i) { if !seen.contains(&d.image_idx) { seen.push(d.image_idx); order.push(d.image_idx); } }
    }
    let mut images = Vec::new();
    for idx in order {
        let image = &gltf["images"][idx];
        let bv = image["bufferView"].as_u64().ok_or("görüntü bufferView yok")? as usize;
        images.push(TrafficImage { index: idx, mime: image["mimeType"].as_str().unwrap_or("").to_string(),
            name: image["name"].as_str().unwrap_or("").to_string(), bytes: views[bv].clone() });
    }

    let list = |v: &Value| -> Vec<String> { v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect()).unwrap_or_default() };
    let headlights = list(&vehicle["lights"]["headlights"]);
    let mut rears = list(&vehicle["lights"]["rear"]);
    rears.extend(list(&vehicle["lights"]["rearCombined"]));
    let mut brakes = list(&vehicle["lights"]["brakes"]);
    // Fren lambası tanımı olmayan modeller (alfa-159, beetleboi, isuzu): arka lambalar fren de sayılır.
    if brakes.is_empty() { brakes = rears.clone(); }
    let windows = &vehicle["windows"]["near"];

    let mut buckets: Vec<Bucket> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    struct Ctx<'a> { gltf: &'a Value, views: &'a [Vec<u8>], materials: &'a [Value], headlights: &'a [String], rears: &'a [String], brakes: &'a [String], windows: &'a Value }
    let ctx = Ctx { gltf: &gltf, views: &views, materials: &materials, headlights: &headlights, rears: &rears, brakes: &brakes, windows };

    fn visit(c: &Ctx, node_idx: usize, parent: &Mat, buckets: &mut Vec<Bucket>, index: &mut HashMap<String, usize>, wheel_min: &mut f64) {
        let n = &c.gltf["nodes"][node_idx];
        let name = n["name"].as_str().unwrap_or("");
        let world = mat4_mul(parent, &node_local_matrix(n));
        if let Some(mesh) = n["mesh"].as_u64() {
            for prim in c.gltf["meshes"][mesh as usize]["primitives"].as_array().cloned().unwrap_or_default() {
                let attrs = &prim["attributes"];
                let Some(pos_a) = attrs["POSITION"].as_u64() else { continue };
                let pos: Vec<f32> = read_accessor(c.gltf, c.views, pos_a as usize, false).0.into_iter().map(|v| v as f32).collect();
                let nrm = attrs["NORMAL"].as_u64().map(|a| read_accessor(c.gltf, c.views, a as usize, false).0.into_iter().map(|v| v as f32).collect::<Vec<f32>>());
                let uv = attrs["TEXCOORD_0"].as_u64().map(|a| read_accessor(c.gltf, c.views, a as usize, false).0.into_iter().map(|v| v as f32).collect::<Vec<f32>>());
                let idx = prim["indices"].as_u64().map(|a| read_accessor(c.gltf, c.views, a as usize, false).0.into_iter().map(|v| v as u32).collect::<Vec<u32>>());
                let mat_idx = prim["material"].as_u64().unwrap_or(0) as usize;
                let m = c.materials.get(mat_idx).cloned().unwrap_or(Value::Null);
                let m_name = m["name"].as_str().unwrap_or("");
                let both = format!("{name}{m_name}");
                let window = c.windows.get(m_name).filter(|w| !w.is_null());
                let is_window = window.map(|w| w["meshes"].as_array().map(|a| a.iter().any(|x| x == name)).unwrap_or(true)).unwrap_or(false);
                let is_glass = is_window && m["alphaMode"] == "BLEND";
                let is_paint = !is_window && (truthy(&m["extras"]["trafficPaint"]) || contains_ci(m_name, &["paint", "carpaint", "body", "skin"]));
                // Lamba rolü (3 ajan denetimi): kör "taillight" alt dizgisi yerine açık liste + malzeme izin listesi + hariç tutma.
                let excl = contains_ci(&both, &["reverse", "indicator", "slorange", "fogwhite", "oldhead", "fullbeam", "head_light", "drlin", "chrome", "frame", "rubber_trim", "matte_colors", "numplate", "detail_glass_clear", "blinker", "turnsignals", "plate", "reflector"]);
                let listed_tail = c.rears.iter().any(|h| h == name) || c.brakes.iter().any(|h| h == name);
                let listed_head = c.headlights.iter().any(|h| h == name);
                let lower_name = name.to_ascii_lowercase();
                let role = if is_window || is_paint { LampRole::None }
                    else if name == "brake_top" || (c.rears.is_empty() && name == "Object019") { LampRole::BrakeOnly } // tavan/üçüncü stop: yalnız frende yanar
                    else if c.brakes.iter().any(|h| h == name) && !c.rears.iter().any(|h| h == name) { LampRole::BrakeMixed } // yalnız fren listesindeki parça: alçak = stop (hep yanık), yüksek (tavan/cam) = yalnız frende
                    else if listed_tail { LampRole::Tail }
                    else if listed_head { LampRole::Head }
                    else if lower_name.starts_with("lights_glass") || lower_name.starts_with("llights_glass") || m_name.eq_ignore_ascii_case("lights_glass") { LampRole::Cover }
                    else if contains_ci(&both, &["detail_glass_red"]) { LampRole::Tail }
                    else if c.rears.is_empty() && name == "Object018" { LampRole::Tail } // polis arabası kırmızı arka lensleri
                    else if c.rears.is_empty() && name == "light" { LampRole::Head } // polis arabası ön far
                    else if excl { LampRole::None }
                    else if contains_ci(&both, &["headlight", "front_light"]) { LampRole::Head }
                    else if contains_ci(&both, &["brake"]) && contains_ci(&both, &["light"]) { LampRole::Tail }
                    else if matches!(m_name, "taillight2S" | "taillightst" | "tail_light" | "linred" | "rinred" | "fogred") { LampRole::Tail }
                    else if !c.rears.is_empty() && matches!(name, "light" | "lights" | "lights_a" | "lights_00") { LampRole::Generic }
                    else { LampRole::None };
                if role != LampRole::None {
                    let v_count = pos.len() / 3;
                    let mut v_arr = vec![0f32; v_count * 8];
                    for v in 0..v_count {
                        let [px, py, pz] = transform_point(&world, pos[v * 3] as f64, pos[v * 3 + 1] as f64, pos[v * 3 + 2] as f64);
                        let [nx, ny, nz] = match &nrm { Some(n) => transform_normal(&world, n[v * 3] as f64, n[v * 3 + 1] as f64, n[v * 3 + 2] as f64), None => [0.0, 1.0, 0.0] };
                        v_arr[v * 8] = px as f32; v_arr[v * 8 + 1] = py as f32; v_arr[v * 8 + 2] = pz as f32;
                        v_arr[v * 8 + 3] = nx as f32; v_arr[v * 8 + 4] = ny as f32; v_arr[v * 8 + 5] = nz as f32;
                        v_arr[v * 8 + 6] = uv.as_ref().map(|u| u[v * 2]).unwrap_or(0.0);
                        v_arr[v * 8 + 7] = uv.as_ref().map(|u| u[v * 2 + 1]).unwrap_or(0.0);
                    }
                    let tri_idx: Vec<u32> = match &idx { Some(ix) => ix.clone(), None => (0..v_count as u32).collect() };
                    // groups: 0 = nötr (lamba yok), 1 = arka kuyruk/stop (kırmızı), 2 = ön far (beyaz)
                    let mut groups: [Vec<u32>; 4] = [vec![], vec![], vec![], vec![]]; // 3 = yalnız fren
                    for t in tri_idx.chunks_exact(3) {
                        let zc = (v_arr[t[0] as usize * 8 + 2] + v_arr[t[1] as usize * 8 + 2] + v_arr[t[2] as usize * 8 + 2]) / 3.0;
                        let yc = (v_arr[t[0] as usize * 8 + 1] + v_arr[t[1] as usize * 8 + 1] + v_arr[t[2] as usize * 8 + 1]) / 3.0;
                        let g = match role {
                            LampRole::Tail => if zc > 0.4 && yc > 0.45 { 1 } else { 0 }, // y: alt tampon reflektörleri lamba değil
                            LampRole::BrakeOnly => if zc > 0.4 { 3 } else { 0 },
                            LampRole::BrakeMixed => if zc > 0.4 { if yc > 1.15 { 3 } else if yc > 0.45 { 1 } else { 0 } } else { 0 },
                            LampRole::Head => if zc < -0.4 { 2 } else { 0 },
                            LampRole::Cover => if zc > 0.4 && yc > 0.45 { 1 } else if zc < -1.4 { 2 } else { 0 },
                            LampRole::Generic => if zc > 0.4 && yc > 0.45 { 1 } else if zc < -0.4 { 2 } else { 0 },
                            LampRole::None => 0,
                        };
                        groups[g].extend_from_slice(t);
                    }
                    // Alt tampon reflektörleri hariç hiçbir arka üçgen geçmediyse (alçak şasi / far LOD), z>0.4 yeter.
                    if role == LampRole::Tail && groups[1].is_empty() && !groups[0].is_empty() {
                        let g0 = std::mem::take(&mut groups[0]);
                        for t in g0.chunks_exact(3) {
                            let zc = (v_arr[t[0] as usize * 8 + 2] + v_arr[t[1] as usize * 8 + 2] + v_arr[t[2] as usize * 8 + 2]) / 3.0;
                            if zc > 0.4 { groups[1].extend_from_slice(t); } else { groups[0].extend_from_slice(t); }
                        }
                    }
                    // Genel kümelerde küçük/dar arka grup (plaka lambası gibi) lamba sayılmaz.
                    if role == LampRole::Generic && !groups[1].is_empty() {
                        let (mut xmin, mut xmax) = (f32::MAX, f32::MIN);
                        for &i in &groups[1] { let x = v_arr[i as usize * 8]; xmin = xmin.min(x); xmax = xmax.max(x); }
                        if groups[1].len() / 3 < 8 || xmax - xmin < 0.30 { let small = std::mem::take(&mut groups[1]); groups[0].extend(small); } // lamba sayılmaz ama mesh'ten silinmez
                    }
                    for (g, tris) in groups.iter().enumerate() {
                        if tris.is_empty() { continue; }
                        let lk = if g == 3 { 0 } else { g as u8 };
                        let brake_flag = g == 1 || g == 3;
                        let key = format!("{mat_idx}|{}|{lk}|{}|{}", brake_flag as u8, is_glass as u8, is_paint as u8);
                        let gi = *index.entry(key).or_insert_with(|| { buckets.push(Bucket { mat_idx, is_paint, is_glass, is_brake: brake_flag, lamp_kind: lk, verts: vec![], idxs: vec![], v_total: 0 }); buckets.len() - 1 });
                        let base = buckets[gi].v_total;
                        let b = &mut buckets[gi];
                        b.verts.extend_from_slice(&v_arr);
                        b.idxs.extend(tris.iter().map(|i| i.wrapping_add(base)));
                        b.v_total += v_count as u32;
                    }
                    continue;
                }
                let (is_head, is_tail, is_brake) = (false, false, false);
                let lamp_kind: u8 = if is_head { 2 } else if is_tail { 1 } else { 0 };
                let key = format!("{mat_idx}|{}|{lamp_kind}|{}|{}", is_brake as u8, is_glass as u8, is_paint as u8);
                let bi = *index.entry(key).or_insert_with(|| { buckets.push(Bucket { mat_idx, is_paint, is_glass, is_brake, lamp_kind, verts: vec![], idxs: vec![], v_total: 0 }); buckets.len() - 1 });
                let v_count = pos.len() / 3;
                let base_v = buckets[bi].v_total;
                let mut v_arr = vec![0f32; v_count * 8];
                for v in 0..v_count {
                    let [px, py, pz] = transform_point(&world, pos[v * 3] as f64, pos[v * 3 + 1] as f64, pos[v * 3 + 2] as f64);
                    let [nx, ny, nz] = match &nrm { Some(n) => transform_normal(&world, n[v * 3] as f64, n[v * 3 + 1] as f64, n[v * 3 + 2] as f64), None => [0.0, 1.0, 0.0] };
                    v_arr[v * 8] = px as f32; v_arr[v * 8 + 1] = py as f32; v_arr[v * 8 + 2] = pz as f32;
                    v_arr[v * 8 + 3] = nx as f32; v_arr[v * 8 + 4] = ny as f32; v_arr[v * 8 + 5] = nz as f32;
                    v_arr[v * 8 + 6] = uv.as_ref().map(|u| u[v * 2]).unwrap_or(0.0);
                    v_arr[v * 8 + 7] = uv.as_ref().map(|u| u[v * 2 + 1]).unwrap_or(0.0);
                }
                if contains_ci(&format!("{name} {m_name}"), &["wheel", "tyre", "tire"]) {
                    for v in 0..v_count {
                        let y = v_arr[v * 8 + 1] as f64;
                        if y < *wheel_min { *wheel_min = y; }
                    }
                }
                let i_arr: Vec<u32> = match &idx { Some(ix) => ix.iter().map(|i| i.wrapping_add(base_v)).collect(), None => (0..v_count as u32).map(|k| k + base_v).collect() };
                let b = &mut buckets[bi];
                b.verts.extend_from_slice(&v_arr);
                b.idxs.extend_from_slice(&i_arr);
                b.v_total += v_count as u32;
            }
        }
        for ch in n["children"].as_array().cloned().unwrap_or_default() { visit(c, ch.as_u64().unwrap() as usize, &world, buckets, index, wheel_min); }
    }
    let identity: Mat = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
    let scene = &gltf["scenes"][gltf["scene"].as_u64().unwrap_or(0) as usize];
    let mut wheel_min = f64::INFINITY;
    for r in scene["nodes"].as_array().cloned().unwrap_or_default() { visit(&ctx, r.as_u64().unwrap() as usize, &identity, &mut buckets, &mut index, &mut wheel_min); }
    strip_lamp_lens_glass(&mut buckets);
    // traffic-fleet.js: tekerlek tabanı orijinin altındaysa modeli yukarı al (bazı Isuzu/far modellerde 11-33 cm).
    // Tekerlek bulunamazsa (polis aracı) 0 ile eski davranış korunur.
    let mut ground_offset = if wheel_min.is_finite() && wheel_min.abs() < 0.6 { -wheel_min as f32 } else { 0.0 };
    if ground_offset.abs() < 1e-3 { ground_offset = 0.0; } // milimetre altı: zaten zeminde
    if ground_offset != 0.0 {
        for b in &mut buckets {
            for (i, v) in b.verts.iter_mut().enumerate() { if i % 8 == 1 { *v += ground_offset; } }
        }
    }

    Ok(VehiclePlan { images, mat_img, buckets, materials, detail, texture_indices: HashMap::new(),
        detail_indices: HashMap::new(), model_idx: None, ground_offset })
}

pub fn begin_model<S: TrafficSink>(sink: &mut S, plan: &mut VehiclePlan, vehicle: &Value) {
    let f = |k: &str| vehicle[k].as_f64().unwrap_or(0.0) as f32;
    let arr = |v: &Value| -> Vec<f32> { v.as_array().map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect()).unwrap_or_default() };
    let idx = sink.begin_traffic_model(vehicle["id"].as_str().unwrap_or(""), f("mass"), f("maxSpeed"), f("dynamic"),
        &arr(&vehicle["shape"]["vertices"]), &arr(&vehicle["shape"]["indices"]), vehicle["vintage"].as_bool().unwrap_or(false));
    plan.model_idx = Some(idx);
}

pub fn add_detail_texture<S: TrafficSink>(sink: &mut S, plan: &mut VehiclePlan, image_index: usize, w: u32, h: u32, mips: u32, bc7: bool, data: &[u8]) {
    let model = plan.model_idx.expect("begin_model çağrılmadı");
    let t = sink.add_traffic_detail(model, w, h, mips, bc7, data);
    plan.detail_indices.insert(image_index, t);
}

pub fn add_texture<S: TrafficSink>(sink: &mut S, plan: &mut VehiclePlan, image_index: usize, w: u32, h: u32, mips: u32, bc7: bool, data: &[u8]) {
    let model = plan.model_idx.expect("begin_model çağrılmadı");
    let t = sink.add_traffic_texture(model, w, h, mips, bc7, data);
    plan.texture_indices.insert(image_index, t);
}

pub fn add_batches<S: TrafficSink>(sink: &mut S, plan: &VehiclePlan) {
    let model = plan.model_idx.expect("begin_model çağrılmadı");
    for b in &plan.buckets {
        let m = plan.materials.get(b.mat_idx).cloned().unwrap_or(Value::Null);
        let pbr = &m["pbrMetallicRoughness"];
        let bc: Vec<f64> = if b.is_glass { vec![0.035, 0.045, 0.055, 1.0] } else {
            pbr["baseColorFactor"].as_array().map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect()).unwrap_or_else(|| vec![0.7, 0.7, 0.72, 1.0])
        };
        let tex = plan.mat_img.get(&b.mat_idx).and_then(|i| plan.texture_indices.get(i)).copied().unwrap_or(-1);
        let (dtex, damount, drepeat) = plan.detail.get(&b.mat_idx)
            .and_then(|d| plan.detail_indices.get(&d.image_idx).map(|t| (*t, d.amount, d.repeat)))
            .unwrap_or((-1, 0.0, 1.0));
        let vb: Vec<u8> = b.verts.iter().flat_map(|f| f.to_le_bytes()).collect();
        let ib: Vec<u8> = b.idxs.iter().flat_map(|f| f.to_le_bytes()).collect();
        sink.add_traffic_batch(model, bc[0] as f32, bc[1] as f32, bc[2] as f32,
            if b.is_glass { 0.7 } else { pbr["roughnessFactor"].as_f64().unwrap_or(0.4) as f32 },
            b.is_paint, b.is_glass, b.is_brake, b.lamp_kind, tex, &vb, &ib,
            dtex, damount, drepeat);
    }
}

#[cfg(test)]
mod truck_regression {
    use super::*;

    fn load_plan(path: &str) -> VehiclePlan {
        let raw = std::fs::read(path).unwrap();
        let bytes = if path.ends_with(".gz") { gunzip(&raw) } else { raw };
        let vehicle = serde_json::json!({ "id": "test", "shape": { "vertices": [], "indices": [] } });
        parse_vehicle(&bytes, &vehicle).expect(path)
    }

    const ISUZU: &[&str] = &[
        // Oyunun gerçekten yükledikleri (.gz = KTX2 varyantlar).
        "web/public/traffic/srp-093/fleet/isuzu-npr-near.glb.gz",
        "web/public/traffic/srp-093/fleet/isuzu-tanker-near.glb.gz",
        "web/public/traffic/srp-093/fleet/isuzu-flatbed-near.glb.gz",
        "web/public/traffic/srp-093/fleet/isuzu-hauler-near.glb.gz",
    ];

    fn gunzip(bytes: &[u8]) -> Vec<u8> {
        crate::gzip::gunzip(bytes).expect("gzip çözülmedi")
    }

    #[test]
    fn all_fleet_vehicles_have_taillights() {
        let fleet: Value = serde_json::from_slice(&std::fs::read("web/public/traffic/srp-093/fleet/fleet.json").unwrap()).unwrap();
        for v in fleet["vehicles"].as_array().unwrap() {
            let id = v["id"].as_str().unwrap_or("");
            for k in ["near", "far"] {
                let f = format!("web/public/traffic/srp-093/fleet/{}.gz", v[k].as_str().unwrap_or(""));
                let Ok(raw) = std::fs::read(&f) else { continue };
                let plan = parse_vehicle(&gunzip(&raw), v).unwrap();
                let tail: usize = plan.buckets.iter().filter(|b| b.lamp_kind == 1).map(|b| b.idxs.len() / 3).sum();
                assert!(tail > 0, "{id} ({k}) has no taillight triangles");
            }
        }
    }

    /// JS groundOffset karşılığı: tekerlek tabanı orijinin altındaysa model yukarı alınır.
    #[test]
    fn isuzu_wheels_above_ground() {
        for f in ISUZU {
            let plan = load_plan(f);
            eprintln!("{f} offset={}", plan.ground_offset);
            assert!(
                plan.ground_offset >= 0.0 && plan.ground_offset < 0.6,
                "{f}: tekerlek ofseti sınır dışı: {}",
                plan.ground_offset
            );
        }
    }

    /// JS applyAcMaterialDetail karşılığı: KN5 base AO + txDetail eşleşir, görüntü havuzdadır.
    #[test]
    fn isuzu_ac_detail_mapped() {
        for f in ISUZU {
            let plan = load_plan(f);
            assert!(!plan.detail.is_empty(), "{f}: acMaterialDetail eşleşmedi");
            for (mat, d) in &plan.detail {
                assert!((0.0..=1.0).contains(&d.amount), "{f}: miktar aralık dışı");
                assert!(d.repeat >= 0.001, "{f}: tekrar geçersiz");
                assert!(
                    plan.images.iter().any(|i| i.index == d.image_idx && !i.bytes.is_empty()),
                    "{f}: detay görüntüsü yüklenemedi (mat {mat})"
                );
            }
        }
    }
}

