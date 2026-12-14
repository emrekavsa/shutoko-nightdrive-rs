//! web/driver-loader.js portu: R35 sürücü GLB'si (iskelet, giysi/eldiven mesh'leri, direksiyon ve vites animasyonları).
use crate::car_loader::{glb_parts, hypot, read_accessor, Animations, ImageRef, Track};
use serde_json::{json, Value};
use std::collections::HashMap;

pub const DRIVER_TEX_BASE: u32 = 8000;
pub const DRIVER_LINEAR_TEX_BASE: u32 = 8100;
pub const DRIVER_MAT_BASE: u32 = 8000;

pub trait DriverSink {
    fn add_car_material(&mut self, json: &str);
    fn load_driver_rig(&mut self, json: &str) -> Result<u32, String>;
    fn add_driver_mesh(&mut self, material_id: u32, vertices: &[u8], indices: &[u8]);
}

pub struct DriverParsed {
    gltf: Value,
    views: Vec<Vec<u8>>,
    pub images: Vec<ImageRef>,
}

fn image_index(gltf: &Value, info: &Value) -> Option<usize> {
    let tex = gltf["textures"].get(info["index"].as_u64()? as usize)?;
    tex["extensions"]["EXT_texture_webp"]["source"].as_u64().or_else(|| tex["source"].as_u64()).map(|v| v as usize)
}

pub fn parse_driver(glb: &[u8]) -> Result<DriverParsed, String> {
    let (gltf, views) = glb_parts(glb)?;
    let materials = gltf["materials"].as_array().cloned().unwrap_or_default();
    let (mut srgb, mut linear): (Vec<usize>, Vec<usize>) = (vec![], vec![]);
    let push = |v: &mut Vec<usize>, i: usize| if !v.contains(&i) { v.push(i) };
    for m in &materials {
        if let Some(c) = image_index(&gltf, &m["pbrMetallicRoughness"]["baseColorTexture"]) { push(&mut srgb, c); }
    }
    for m in &materials {
        if let Some(n) = image_index(&gltf, &m["normalTexture"]) { push(&mut linear, n); }
        if let Some(r) = image_index(&gltf, &m["pbrMetallicRoughness"]["metallicRoughnessTexture"]) { push(&mut linear, r); }
    }
    let mut used = srgb.clone();
    for i in &linear { push(&mut used, *i); }
    let mut images = Vec::new();
    for &idx in &used {
        let Some(img) = gltf["images"].get(idx) else { continue };
        let Some(bv) = img["bufferView"].as_u64() else { continue };
        images.push(ImageRef {
            index: idx, name: img["name"].as_str().map(|s| s.to_string()),
            mime: img["mimeType"].as_str().unwrap_or("image/webp").to_string(),
            bytes: views[bv as usize].clone(), srgb: srgb.contains(&idx), linear: linear.contains(&idx),
        });
    }
    Ok(DriverParsed { gltf, views, images })
}

struct DecomposedMat { t: [f64; 3], r: [f64; 4], s: [f64; 3] }

fn decompose_mat4(m: &[f64]) -> DecomposedMat {
    let t = [m[12], m[13], m[14]];
    let mut sx = hypot(&[m[0], m[1], m[2]]);
    let sy = hypot(&[m[4], m[5], m[6]]);
    let sz = hypot(&[m[8], m[9], m[10]]);
    let det = m[0] * (m[5] * m[10] - m[6] * m[9]) - m[4] * (m[1] * m[10] - m[2] * m[9]) + m[8] * (m[1] * m[6] - m[2] * m[5]);
    if det < 0.0 { sx = -sx; }
    let inv = |v: f64| if v != 0.0 { 1.0 / v } else { 0.0 };
    let (ix, iy, iz) = (inv(sx), inv(sy), inv(sz));
    let (r00, r10, r20) = (m[0] * ix, m[1] * ix, m[2] * ix);
    let (r01, r11, r21) = (m[4] * iy, m[5] * iy, m[6] * iy);
    let (r02, r12, r22) = (m[8] * iz, m[9] * iz, m[10] * iz);
    let trace = r00 + r11 + r22;
    let (qx, qy, qz, qw);
    if trace > 0.0 {
        let s = 0.5 / (trace + 1.0).sqrt();
        qw = 0.25 / s; qx = (r21 - r12) * s; qy = (r02 - r20) * s; qz = (r10 - r01) * s;
    } else if r00 > r11 && r00 > r22 {
        let s = 2.0 * (1.0 + r00 - r11 - r22).sqrt();
        qw = (r21 - r12) / s; qx = 0.25 * s; qy = (r01 + r10) / s; qz = (r02 + r20) / s;
    } else if r11 > r22 {
        let s = 2.0 * (1.0 + r11 - r00 - r22).sqrt();
        qw = (r02 - r20) / s; qx = (r01 + r10) / s; qy = 0.25 * s; qz = (r12 + r21) / s;
    } else {
        let s = 2.0 * (1.0 + r22 - r00 - r11).sqrt();
        qw = (r10 - r01) / s; qx = (r02 + r20) / s; qy = (r12 + r21) / s; qz = 0.25 * s;
    }
    let ql = { let l = hypot(&[qx, qy, qz, qw]); if l == 0.0 { 1.0 } else { l } };
    DecomposedMat { t, r: [qx / ql, qy / ql, qz / ql, qw / ql], s: [sx, sy, sz] }
}

fn f64s(v: &Value) -> Option<Vec<f64>> { v.as_array().map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect()) }

struct TrackSpec { node: usize, track_frames: Vec<[f32; 10]> }

fn driver_tracks(anims: &Animations, by_name: &HashMap<String, Vec<usize>>, clip: Option<&str>, moving_only: bool) -> Vec<Value> {
    let mut out = Vec::new();
    let Some(tracks) = clip.and_then(|c| anims.get(c)) else { return out };
    for track in tracks {
        let Some(first) = track.frames.first() else { continue };
        let Some(&node) = by_name.get(&track.name).and_then(|v| v.first()) else { continue };
        if !track.name.starts_with("DRIVER:") { continue; }
        if moving_only && !track.frames.iter().any(|f| f.iter().zip(first.iter()).any(|(a, b)| ((*a as f64) - (*b as f64)).abs() > 1e-6)) { continue; }
        let n = track.frames.len();
        let times: Vec<f64> = (0..n).map(|i| if n > 1 { i as f64 / (n - 1) as f64 } else { 0.0 }).collect();
        for (path, range) in [("rotation", 0..4), ("translation", 4..7), ("scale", 7..10)] {
            let values: Vec<f64> = track.frames.iter().flat_map(|f| f[range.clone()].iter().map(|v| *v as f64).collect::<Vec<_>>()).collect();
            out.push(json!({ "node": node, "path": path, "times": times, "values": values }));
        }
    }
    let _ = TrackSpec { node: 0, track_frames: vec![] };
    let _ = Track::default();
    out
}

pub struct DriverResult { pub joints: u32, pub meshes: usize }

pub fn load_driver<S: DriverSink>(sink: &mut S, parsed: &DriverParsed, car_meta: &Value, anims: &Animations) -> Result<DriverResult, String> {
    let DriverParsed { gltf, views, .. } = parsed;
    let materials = gltf["materials"].as_array().cloned().unwrap_or_default();
    for (i, m) in materials.iter().enumerate() {
        let pbr = &m["pbrMetallicRoughness"];
        let color = image_index(gltf, &pbr["baseColorTexture"]);
        let normal = image_index(gltf, &m["normalTexture"]);
        let mr = image_index(gltf, &pbr["metallicRoughnessTexture"]);
        let base_color: Vec<f64> = f64s(&pbr["baseColorFactor"]).unwrap_or_else(|| vec![1.0; 4]);
        sink.add_car_material(&json!({
            "id": DRIVER_MAT_BASE + i as u32,
            "base_color": base_color,
            "emissive": [0, 0, 0],
            "roughness": pbr["roughnessFactor"].as_f64().unwrap_or(1.0),
            "metallic": pbr["metallicFactor"].as_f64().unwrap_or(0.0),
            "alpha_test": 0, "double_sided": true, "transparent": false, "is_glass": false, "decal_mode": false,
            "paint_color": [0, 0, 0],
            "tex_id": color.map(|c| (DRIVER_TEX_BASE as usize + c) as i64).unwrap_or(-1),
            "normal_tex_id": normal.map(|c| (DRIVER_LINEAR_TEX_BASE as usize + c) as i64).unwrap_or(-1),
            "mr_tex_id": mr.map(|c| (DRIVER_LINEAR_TEX_BASE as usize + c) as i64).unwrap_or(-1),
            "glass_optics": [m["extensions"]["KHR_materials_specular"]["specularFactor"].as_f64().unwrap_or(1.0), 0, 0, 1],
            "detail_tex_id": -1, "detail_repeat": 1, "detail_amount": 0,
            "is_interior": true, "cabin_receiver": true, "mirror_idx": -1,
        }).to_string());
    }

    let nodes_json = gltf["nodes"].as_array().cloned().unwrap_or_default();
    let mut parent_of = vec![-1i64; nodes_json.len()];
    for (i, n) in nodes_json.iter().enumerate() {
        for c in n["children"].as_array().cloned().unwrap_or_default() { parent_of[c.as_u64().unwrap() as usize] = i as i64; }
    }
    struct Node { parent: i64, t: Vec<f64>, r: Vec<f64>, s: Vec<f64> }
    let mut nodes: Vec<Node> = nodes_json.iter().enumerate().map(|(i, n)| {
        let (mut t, mut r, mut s) = (f64s(&n["translation"]).unwrap_or(vec![0.0; 3]), f64s(&n["rotation"]).unwrap_or(vec![0.0, 0.0, 0.0, 1.0]), f64s(&n["scale"]).unwrap_or(vec![1.0; 3]));
        if let Some(m) = f64s(&n["matrix"]) { let d = decompose_mat4(&m); t = d.t.to_vec(); r = d.r.to_vec(); s = d.s.to_vec(); }
        Node { parent: parent_of[i], t, r, s }
    }).collect();

    let mut by_name: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, n) in nodes_json.iter().enumerate() {
        if let Some(name) = n["name"].as_str().filter(|s| !s.is_empty()) { by_name.entry(name.to_string()).or_default().push(i); }
    }
    // car-model.js `driverConfig.hideObjects`: gizli düğüm görünmezdir
    // (R35 car.json: DRIVER:HELMET, DRIVER:GEO_Driver_FACE). JS önce tam adı,
    // sonra `:ad` ile biteni arar; alt ağaçla birlikte gizlenir. Burada mesh
    // yüklemesi atlanır (görünmez mesh GPU'ya çıkmaz).
    let driver = &car_meta["driver"];
    let hide: Vec<String> = driver["hideObjects"].as_array().cloned().unwrap_or_default()
        .iter().filter_map(|v| v.as_str().map(|s| s.to_string())).collect();
    let mut hidden = vec![false; nodes_json.len()];
    for (i, n) in nodes_json.iter().enumerate() {
        let name = n["name"].as_str().unwrap_or("");
        if hide.iter().any(|h| name == h || name.ends_with(&format!(":{h}"))) {
            hidden[i] = true;
        }
    }
    for i in 0..nodes_json.len() {
        let mut p = parent_of[i];
        while p >= 0 {
            if hidden[p as usize] {
                hidden[i] = true;
                break;
            }
            p = parent_of[p as usize];
        }
    }
    if let Some(base_pose) = driver["basePose"].as_object() {
        for (name, entries) in base_pose {
            let mats: Vec<Value> = if entries.get(0).map(|e| e.is_array()).unwrap_or(false) { entries.as_array().cloned().unwrap() } else { vec![entries.clone()] };
            let indices = by_name.get(name).cloned().unwrap_or_default();
            for i in 0..indices.len().min(mats.len()) {
                let Some(m) = f64s(&mats[i]).filter(|m| m.len() == 16) else { continue };
                let d = decompose_mat4(&m);
                let n = &mut nodes[indices[i]];
                n.t = d.t.to_vec(); n.r = d.r.to_vec(); n.s = d.s.to_vec();
            }
        }
    }

    let mut skin_offsets: Vec<usize> = vec![];
    let (mut joint_nodes, mut inv_bind): (Vec<u64>, Vec<f64>) = (vec![], vec![]);
    for skin in gltf["skins"].as_array().cloned().unwrap_or_default() {
        skin_offsets.push(joint_nodes.len());
        let ibm = skin["inverseBindMatrices"].as_u64().map(|a| read_accessor(gltf, views, a as usize, true).0);
        for (j, jn) in skin["joints"].as_array().cloned().unwrap_or_default().iter().enumerate() {
            joint_nodes.push(jn.as_u64().unwrap());
            match &ibm {
                Some(m) => inv_bind.extend_from_slice(&m[j * 16..j * 16 + 16]),
                None => inv_bind.extend_from_slice(&[1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]),
            }
        }
    }

    let shift = &driver["shift"];
    let moving_only = driver["basePose"].as_bool().unwrap_or(false) || driver["basePose"].is_object() || driver["basePose"].is_array();
    let clip_name = |v: &Value| v.as_str().map(|s| s.to_string());
    let steer_clip = driver["steer"]["clip"].as_str().filter(|s| !s.is_empty()).unwrap_or("steer").to_string();
    let up = clip_name(&shift["upClip"]);
    let down = clip_name(&shift["downClip"]);
    let num = |v: &Value| v.as_f64().filter(|x| *x != 0.0);
    let rig = json!({
        "nodes": nodes.iter().map(|n| json!({ "parent": n.parent, "t": n.t, "r": n.r, "s": n.s })).collect::<Vec<_>>(),
        "joint_nodes": joint_nodes,
        "inv_bind": inv_bind,
        "steer_lock": driver["steer"]["lock"].as_f64().filter(|x| *x != 0.0).unwrap_or(360.0),
        "steer_duration": 1,
        "neck_node": by_name.get("DRIVER:RIG_Nek").and_then(|v| v.first()),
        "steer_tracks": driver_tracks(anims, &by_name, Some(&steer_clip), false),
        "shift_up": driver_tracks(anims, &by_name, up.as_deref(), moving_only),
        "shift_down": driver_tracks(anims, &by_name, down.as_deref(), moving_only),
        "shift_timing": [
            (num(&shift["positiveTimeMs"]).unwrap_or(150.0) / 1000.0).max(0.001),
            (num(&shift["staticTimeMs"]).unwrap_or(0.0) / 1000.0).max(0.0),
            (num(&shift["negativeTimeMs"]).unwrap_or(150.0) / 1000.0).max(0.001),
            (shift["blendTimeMs"].as_f64().unwrap_or(100.0) / 1000.0).max(0.001),
        ],
    });
    let joints = sink.load_driver_rig(&rig.to_string())?;

    let mut mesh_count = 0usize;
    for (node_idx, n) in nodes_json.iter().enumerate() {
        // hideObjects: gizli düğümün mesh'i yüklenmez (car-model.js visible=false karşılığı).
        if hidden[node_idx] {
            continue;
        }
        let (Some(mesh), Some(skin)) = (n["mesh"].as_u64(), n["skin"].as_u64()) else { continue };
        let j_off = skin_offsets.get(skin as usize).copied().unwrap_or(0) as f64;
        for prim in gltf["meshes"][mesh as usize]["primitives"].as_array().cloned().unwrap_or_default() {
            let a = &prim["attributes"];
            let (Some(pos_a), Some(joints_a)) = (a["POSITION"].as_u64(), a["JOINTS_0"].as_u64()) else { continue };
            let pos: Vec<f32> = read_accessor(gltf, views, pos_a as usize, true).0.into_iter().map(|v| v as f32).collect();
            let nrm = a["NORMAL"].as_u64().map(|x| read_accessor(gltf, views, x as usize, true).0);
            let uv = a["TEXCOORD_0"].as_u64().map(|x| read_accessor(gltf, views, x as usize, true).0);
            let jnt = read_accessor(gltf, views, joints_a as usize, true).0;
            let wgt = read_accessor(gltf, views, a["WEIGHTS_0"].as_u64().ok_or("WEIGHTS_0 yok")? as usize, true).0;
            let idx = prim["indices"].as_u64().map(|x| read_accessor(gltf, views, x as usize, true).0);
            let v_count = pos.len() / 3;
            let mut v_buf = vec![0u8; v_count * 56];
            let put_f = |buf: &mut [u8], o: usize, v: f64| buf[o..o + 4].copy_from_slice(&(v as f32).to_le_bytes());
            for v in 0..v_count {
                let o = v * 56;
                for k in 0..3 { put_f(&mut v_buf, o + k * 4, pos[v * 3 + k] as f64); }
                for k in 0..3 { put_f(&mut v_buf, o + 12 + k * 4, nrm.as_ref().map(|n| n[v * 3 + k]).unwrap_or(if k == 1 { 1.0 } else { 0.0 })); }
                for k in 0..2 { put_f(&mut v_buf, o + 24 + k * 4, uv.as_ref().map(|u| u[v * 2 + k]).unwrap_or(0.0)); }
                for k in 0..4 {
                    let j = (jnt[v * 4 + k] + j_off).min(63.0) as u16;
                    v_buf[o + 32 + k * 2..o + 34 + k * 2].copy_from_slice(&j.to_le_bytes());
                }
                for k in 0..4 { put_f(&mut v_buf, o + 40 + k * 4, wgt[v * 4 + k]); }
            }
            let i_arr: Vec<u32> = match &idx { Some(ix) => ix.iter().map(|v| *v as u32).collect(), None => (0..v_count as u32).collect() };
            let i_bytes: Vec<u8> = i_arr.iter().flat_map(|v| v.to_le_bytes()).collect();
            sink.add_driver_mesh(DRIVER_MAT_BASE + prim["material"].as_u64().unwrap_or(0) as u32, &v_buf, &i_bytes);
            mesh_count += 1;
        }
    }
    Ok(DriverResult { joints, meshes: mesh_count })
}
