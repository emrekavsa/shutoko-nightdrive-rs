//! web/map-loader.js portu: SRP harita akışı. İndirme ve çözme (fetch, gzip, meshopt) arka planda asenkron çalışır;
//! motoru değiştiren her şey (doku yükleme, karo ekleme, çarpışma yayımlama) kare başına `update`/`pump` içinde
//! eşzamanlı yapılır. Böylece `Engine` hiçbir `await` boyunca ödünç tutulmaz.
use crate::map_tiles::{parse_map_tile, restore_tile_positions, tile_block, tile_stride, TileIndex, TileRef};
use crate::{acoustics, meshopt, Engine};
use serde::Deserialize;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::{spawn_local, JsFuture};

const RENDER_RADIUS: f64 = 1050.0;
const RETAIN_RADIUS: f64 = RENDER_RADIUS + 75.0;
const COLLISION_RADIUS: f64 = 200.0;
const COLLISION_CACHE_BYTES: usize = 16 * 1024 * 1024;
const RETRY_DELAY_MS: f64 = 1000.0;
const RENDER_SLOTS: usize = 4;
const TEXTURE_CAP: u32 = 2048;
/// Kare başına en fazla bu kadar karo/çarpışma grubu motora yüklenir (JS yieldTask ile aynı amaç: ani takılma yok).
const UPLOADS_PER_PUMP: usize = 1;

// ---------------------------------------------------------------- manifest

struct TileInfo {
    id: String,
    track_id: u32,
    bounds: [f64; 6],
    render: Option<String>,
    collision: Option<String>,
    positions: Option<String>,
}

#[derive(Deserialize, Clone, Default)]
struct Material {
    map: Option<String>,
    #[serde(rename = "normalMap")] normal_map: Option<String>,
    #[serde(rename = "emissiveMap")] emissive_map: Option<String>,
    #[serde(rename = "emissiveMapLinear")] emissive_map_linear: Option<bool>,
    #[serde(rename = "detailMap")] detail_map: Option<String>,
    #[serde(rename = "detailNormalMap")] detail_normal_map: Option<String>,
    #[serde(rename = "roughnessMap")] roughness_map: Option<String>,
    #[serde(rename = "metalnessMap")] metalness_map: Option<String>,
    #[serde(rename = "aoMap")] ao_map: Option<String>,
    #[serde(rename = "alphaMap")] alpha_map: Option<String>,
}

#[derive(Deserialize)]
struct Delivery {
    #[serde(default, rename = "gzipDds")] gzip_dds: bool,
}

/// Anahtar sırasını koruyarak `tiles` nesnesini okur (JS Object.entries sırası: trackId = sıra + 1).
struct OrderedTiles(Vec<(String, RawTile)>);
#[derive(Deserialize)]
struct RawTile {
    bounds: [f64; 6],
    render: Option<String>,
    collision: Option<String>,
    positions: Option<String>,
}
impl<'de> Deserialize<'de> for OrderedTiles {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = OrderedTiles;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { f.write_str("tiles") }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut m: A) -> Result<OrderedTiles, A::Error> {
                let mut out = Vec::new();
                while let Some((k, v)) = m.next_entry::<String, RawTile>()? { out.push((k, v)); }
                Ok(OrderedTiles(out))
            }
        }
        d.deserialize_map(V)
    }
}

#[derive(Deserialize)]
struct Manifest {
    materials: Vec<Material>,
    tiles: OrderedTiles,
    #[serde(default, rename = "textureDimensions")] texture_dimensions: HashMap<String, Vec<u32>>,
    #[serde(default, rename = "textureLods")] texture_lods: HashMap<String, HashMap<String, String>>,
    delivery: Option<Delivery>,
}

/// shutoko-map.js texturePath(): üst sınırı aşan dokular için varsa 2048 LOD yolu.
fn apply_texture_lods(m: &mut Manifest) {
    let (dims, lods) = (&m.texture_dimensions, &m.texture_lods);
    let pick = |path: &str| -> String {
        if let Some(size) = dims.get(path) {
            if size.iter().copied().max().unwrap_or(0) > TEXTURE_CAP {
                return lods.get(path).and_then(|l| l.get(&TEXTURE_CAP.to_string())).cloned().unwrap_or_else(|| path.to_string());
            }
        }
        path.to_string()
    };
    for mat in &mut m.materials {
        for slot in [&mut mat.map, &mut mat.normal_map, &mut mat.roughness_map, &mut mat.metalness_map, &mut mat.ao_map,
            &mut mat.detail_map, &mut mat.emissive_map, &mut mat.alpha_map, &mut mat.detail_normal_map] {
            if let Some(p) = slot { *slot = Some(pick(p)); }
        }
    }
}

fn material_textures(m: &Material) -> Vec<(String, bool)> {
    let mut v = Vec::new();
    for (p, srgb) in [
        (&m.map, true),
        (&m.emissive_map, !m.emissive_map_linear.unwrap_or(false)),
        (&m.detail_map, true),
        (&m.normal_map, false),
        (&m.detail_normal_map, false),
    ] {
        if let Some(p) = p { if !p.is_empty() { v.push((p.clone(), srgb)); } }
    }
    v
}

fn texture_key(path: &str, srgb: bool) -> String {
    format!("{path}|{}", if srgb { "srgb" } else { "linear" })
}

/// shutoko-map.js `buildTunnelPortals` birebir: tünel akustik kutularından portal çiftleri.
/// Dünya eksenleri `inverseRotation` satırlarıdır (birim).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TunnelPortal {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub nx: f64,
    pub nz: f64,
    pub half_len: f64,
    pub half_w: f64,
    pub half_h: f64,
}

pub fn tunnel_portals_from_zones(zones: &[acoustics::Zone]) -> Vec<TunnelPortal> {
    let mut portals = Vec::new();
    for zone in zones {
        if acoustics::profile(zone).kind != acoustics::Kind::Tunnel {
            continue;
        }
        let r = &zone.inverse_rotation;
        let c = &zone.center;
        let h = &zone.half_size;
        let axes = [[r[0], r[1], r[2]], [r[3], r[4], r[5]], [r[6], r[7], r[8]]];
        let mut vertical = 0usize;
        for i in 1..3 {
            if axes[i][1].abs() > axes[vertical][1].abs() {
                vertical = i;
            }
        }
        let horiz: Vec<usize> = (0..3).filter(|i| *i != vertical).collect();
        let (li, wi) = if 2.0 * h[horiz[0]] >= 2.0 * h[horiz[1]] {
            (horiz[0], horiz[1])
        } else {
            (horiz[1], horiz[0])
        };
        let (nx, nz) = (axes[li][0], axes[li][2]);
        let nl = nx.hypot(nz);
        // Negatif/bozuk kutularda fail-open: kutu atlanır.
        if !(nl > 0.5) || !(h[li] > 0.0) || !(h[wi] > 0.0) {
            continue;
        }
        portals.push(TunnelPortal {
            x: c[0],
            y: c[1],
            z: c[2],
            nx: nx / nl,
            nz: nz / nl,
            half_len: h[li],
            half_w: h[wi],
            half_h: h[vertical],
        });
    }
    portals
}

/// shutoko-map.js `isOccluded` birebir: tünel arkasında kalan uzak karoları eleyen muhafazakâr test.
/// Yalnız 150 m dışı yükleme adaylarına uygulanır; şüphede fail-open (false).
/// `player_y` bilinmiyorsa (`None`) fail-open: yükseklik olmadan yanlış eleme yapılmaz.
/// Canlı akış telemetriden gerçek `y` verir (`Some`); `None` yalnız test/köprü yoludur.
pub fn tile_occluded(
    bounds: [f64; 6],
    player_x: f64,
    player_y: Option<f64>,
    player_z: f64,
    portals: &[TunnelPortal],
) -> bool {
    if portals.is_empty() {
        return false;
    }
    let (cx, cy, cz) = ((bounds[0] + bounds[3]) / 2.0, (bounds[1] + bounds[4]) / 2.0, (bounds[2] + bounds[5]) / 2.0);
    let (dx, dz) = (cx - player_x, cz - player_z);
    if dx * dx + dz * dz < 150.0 * 150.0 {
        return false;
    }
    let radius = (bounds[3] - bounds[0])
        .hypot(bounds[4] - bounds[1])
        .hypot(bounds[5] - bounds[2])
        / 2.0;
    for pt in portals {
        let s = (player_x - pt.x) * pt.nx + (player_z - pt.z) * pt.nz;
        if s.abs() <= pt.half_len {
            continue;
        }
        let t = (cx - pt.x) * pt.nx + (cz - pt.z) * pt.nz;
        if (t < 0.0) == (s < 0.0) || t.abs() - radius <= pt.half_len {
            continue;
        }
        let lx = (cx - pt.x) - t * pt.nx;
        let lz = (cz - pt.z) - t * pt.nz;
        if lx * lx + lz * lz > (pt.half_w + radius) * (pt.half_w + radius) {
            continue;
        }
        let Some(py) = player_y else {
            // Yükseklik bilinmiyor: eleme yapma (fail-open).
            continue;
        };
        if (py - pt.y).abs() > pt.half_h + 30.0 {
            continue;
        }
        if (cy - pt.y).abs() > pt.half_h + radius {
            continue;
        }
        return true;
    }
    false
}

/// shutoko-map.js `flowX/flowZ` yumuşatması birebir:
/// `flow += ((pos - prev)/dt - flow) * min(1, dt*2)`.
/// İlk karede veya `dt<=0` iken JS `else` kolu akışı sıfırlar (bayat yönle
/// öncelik verilmez); `has_prev` ilk karede `false` gelir.
fn smooth_flow(
    flow_x: f64,
    flow_z: f64,
    prev_x: f64,
    prev_z: f64,
    prev_now: f64,
    x: f64,
    z: f64,
    now: f64,
    has_prev: bool,
) -> (f64, f64) {
    if !has_prev {
        return (0.0, 0.0);
    }
    let dt = ((now - prev_now) / 1000.0).max(0.0);
    if dt <= 0.0 {
        return (0.0, 0.0);
    }
    let k = (dt * 2.0).min(1.0);
    (
        flow_x + ((x - prev_x) / dt - flow_x) * k,
        flow_z + ((z - prev_z) / dt - flow_z) * k,
    )
}

/// shutoko-map.js akış ağırlığı birebir: `dist - 0.6*min(1, flowSpeed/25) * ileri-izdüşüm`.
/// `flow` JS'teki yumuşatılmış (`flowX/flowZ`) hız vektörüdür; `heading` değil.
pub fn flow_rank(tile_cx: f64, tile_cz: f64, x: f64, z: f64, flow_x: f64, flow_z: f64) -> f64 {
    let (dx, dz) = (tile_cx - x, tile_cz - z);
    let dist = dx.hypot(dz);
    let flow_speed = flow_x.hypot(flow_z);
    if flow_speed <= 8.0 || dist == 0.0 {
        return dist;
    }
    let weight = 0.6 * (flow_speed / 25.0).min(1.0);
    dist - weight * (dx * flow_x + dz * flow_z) / flow_speed
}

// ---------------------------------------------------------------- tarayıcı yardımcıları

fn window() -> web_sys::Window { web_sys::window().expect("window") }

fn now_ms() -> f64 { window().performance().map(|p| p.now()).unwrap_or(0.0) }

pub(crate) fn js_err(e: JsValue) -> String { e.as_string().unwrap_or_else(|| format!("{e:?}")) }

pub(crate) async fn fetch_response(url: &str) -> Result<web_sys::Response, String> {
    let resp: web_sys::Response = JsFuture::from(window().fetch_with_str(url)).await.map_err(js_err)?.unchecked_into();
    if !resp.ok() { return Err(format!("SRP: {url} (HTTP {})", resp.status())); }
    Ok(resp)
}

pub(crate) async fn fetch_raw(url: &str) -> Result<Vec<u8>, String> {
    let resp = fetch_response(url).await?;
    let buf = JsFuture::from(resp.array_buffer().map_err(js_err)?).await.map_err(js_err)?;
    Ok(js_sys::Uint8Array::new(&buf).to_vec())
}

/// Tarayıcının yerel (iş parçacığı dışı) gzip açıcısı; büyük DDS dokularında ana iş parçacığını yormaz.
async fn gunzip_native(bytes: Vec<u8>) -> Result<Vec<u8>, String> {
    if bytes.len() < 2 || bytes[0] != 0x1f || bytes[1] != 0x8b { return Ok(bytes); }
    let arr = js_sys::Uint8Array::from(bytes.as_slice());
    let blob = web_sys::Blob::new_with_u8_array_sequence(&js_sys::Array::of1(&arr)).map_err(js_err)?;
    let ctor = js_sys::Reflect::get(&js_sys::global(), &"DecompressionStream".into()).map_err(js_err)?;
    let ds = js_sys::Reflect::construct(&ctor.unchecked_into::<js_sys::Function>(), &js_sys::Array::of1(&"gzip".into())).map_err(js_err)?;
    let piped = js_sys::Reflect::get(&blob.stream(), &"pipeThrough".into()).map_err(js_err)?
        .unchecked_into::<js_sys::Function>().call1(&blob.stream(), &ds).map_err(js_err)?;
    let resp = web_sys::Response::new_with_opt_readable_stream(Some(&piped.unchecked_into())).map_err(js_err)?;
    let buf = JsFuture::from(resp.array_buffer().map_err(js_err)?).await.map_err(js_err)?;
    Ok(js_sys::Uint8Array::new(&buf).to_vec())
}

pub(crate) async fn fetch_bytes(url: &str) -> Result<Vec<u8>, String> {
    gunzip_native(fetch_raw(url).await?).await
}

async fn yield_now() {
    let promise = js_sys::Promise::new(&mut |resolve, _| {
        let _ = window().set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, 0);
    });
    let _ = JsFuture::from(promise).await;
}

struct Rgba { width: u32, height: u32, data: Vec<u8> }

async fn decode_image(url: &str) -> Result<Rgba, String> {
    let resp = fetch_response(url).await?;
    let blob: web_sys::Blob = JsFuture::from(resp.blob().map_err(js_err)?).await.map_err(js_err)?.unchecked_into();
    let bitmap: web_sys::ImageBitmap = JsFuture::from(window().create_image_bitmap_with_blob(&blob).map_err(js_err)?)
        .await.map_err(js_err)?.unchecked_into();
    let (w, h) = (bitmap.width(), bitmap.height());
    let canvas = web_sys::OffscreenCanvas::new(w, h).map_err(js_err)?;
    let ctx: web_sys::OffscreenCanvasRenderingContext2d =
        canvas.get_context("2d").map_err(js_err)?.ok_or("2d bağlam yok")?.unchecked_into();
    ctx.draw_image_with_image_bitmap(&bitmap, 0.0, 0.0).map_err(js_err)?;
    let data = ctx.get_image_data(0.0, 0.0, w as f64, h as f64).map_err(js_err)?.data().0;
    bitmap.close();
    Ok(Rgba { width: w, height: h, data })
}

// ---------------------------------------------------------------- durum

struct DecGroup { material: u32, indices: u32, category: u32, vertex_bytes: Vec<u8>, index_bytes: Vec<u8> }

enum TexState { Loading, Ready, Failed(String) }

struct TexRes { path: String, srgb: bool, count: u32, state: TexState }

enum TexPayload { Dds(Vec<u8>), Rgba(Rgba) }

struct PendingRender { tile: usize, initial: bool, keys: Vec<String>, groups: Vec<DecGroup> }

struct CollisionTile { track_id: u32, size: usize }

struct ApplyState { cursor: usize, next: Vec<(usize, CollisionTile)>, uploaded: Vec<u32> }

struct CollisionJob {
    id: u32,
    position: (f64, f64),
    wanted: Vec<usize>,
    results: HashMap<usize, Result<Vec<DecGroup>, String>>,
    pending: usize,
    apply: Option<ApplyState>,
    /// prepare() için: uygulama kare başına sınırlanmaz.
    eager: bool,
}

#[derive(Default)]
struct PrepareJob {
    active: bool,
    position: (f64, f64),
    collision_started: bool,
    collision_done: bool,
    warm: VecDeque<usize>,
    error: Option<String>,
}

/// Arka plan görevlerinin motordan bağımsız çalışması için dışarı verilen istekler (borrow dışında başlatılır).
#[derive(Default)]
struct Spawns { decode: Vec<(usize, bool)>, textures: Vec<(String, String, bool)>, collision: Vec<(u32, usize)> }

struct Inner {
    base: String,
    manifest: Manifest,
    tiles: Vec<TileInfo>,
    index: TileIndex,
    gzip_dds: bool,
    /// shutoko-map.js `buildTunnelPortals`: akustik tünel kutularından portal çiftleri.
    /// Boşken `isOccluded` fail-open (false) — JS ile aynı.
    portals: Vec<TunnelPortal>,
    /// shutoko-map.js akış yumuşatması (`flowX/flowZ`): aynı karede gidilen yön,
    /// `heading` değil. `stream_update` içinde `smooth_flow` ile beslenir.
    flow_x: f64,
    flow_z: f64,
    prev_x: f64,
    prev_z: f64,
    prev_now: f64,
    has_prev: bool,

    render: HashMap<usize, Vec<String>>,
    decoding: HashSet<usize>,
    awaiting_tex: Vec<PendingRender>,
    ready_to_add: VecDeque<PendingRender>,
    render_wanted: HashSet<usize>,
    render_retries: HashMap<usize, f64>,
    textures: HashMap<String, TexRes>,
    tex_done: VecDeque<(String, Result<TexPayload, String>)>,
    decode_done: VecDeque<(usize, bool, Result<Vec<DecGroup>, String>)>,

    active_collision: Vec<(usize, CollisionTile)>,
    collision_cache: VecDeque<(usize, CollisionTile)>,
    collision_cache_bytes: usize,
    collision_center: Option<(f64, f64)>,
    collision_job: Option<CollisionJob>,
    next_job_id: u32,
    retry_collision_at: f64,
    collision_revision: u32,

    prepare: PrepareJob,
    last_error: Option<String>,
}

type Shared = Rc<RefCell<Inner>>;

#[wasm_bindgen]
pub struct MapStream { inner: Shared }

impl Inner {
    fn near(&self, x: f64, z: f64, radius: f64) -> Vec<usize> { self.index.nearby(x, z, radius) }

    fn pending_renders(&self) -> usize { self.decoding.len() + self.awaiting_tex.len() + self.ready_to_add.len() }

    fn retain_texture(&mut self, path: &str, srgb: bool, spawns: &mut Spawns) -> String {
        let key = texture_key(path, srgb);
        let res = self.textures.entry(key.clone()).or_insert_with(|| {
            spawns.textures.push((key.clone(), path.to_string(), srgb));
            TexRes { path: path.to_string(), srgb, count: 0, state: TexState::Loading }
        });
        res.count += 1;
        key
    }

    fn release_textures(&mut self, engine: &mut Engine, keys: &[String]) {
        for key in keys {
            let drop_now = match self.textures.get_mut(key) {
                Some(res) => { res.count = res.count.saturating_sub(1); res.count == 0 }
                None => false,
            };
            if drop_now {
                if let Some(res) = self.textures.remove(key) {
                    engine.renderer.drop_map_texture(&res.path, res.srgb);
                }
            }
        }
    }

    fn start_render_decode(&mut self, tile: usize, initial: bool, spawns: &mut Spawns) {
        self.decoding.insert(tile);
        spawns.decode.push((tile, initial));
    }

    fn drop_unwanted_render(&mut self, engine: &mut Engine, keep: &HashSet<usize>) {
        let gone: Vec<usize> = self.render.keys().copied().filter(|t| !keep.contains(t)).collect();
        for t in gone {
            engine.renderer.drop_render_tile(&self.tiles[t].id);
            if let Some(keys) = self.render.remove(&t) { self.release_textures(engine, &keys); }
        }
    }

    fn start_collision_job(&mut self, pos: (f64, f64), eager: bool, spawns: &mut Spawns) -> Result<(), String> {
        let wanted: Vec<usize> = self.near(pos.0, pos.1, COLLISION_RADIUS).into_iter().filter(|t| self.tiles[*t].collision.is_some()).collect();
        if wanted.is_empty() { return Err("Seçili SRP noktasının yakınında çarpışma karosu bulunamadı".into()); }
        self.next_job_id += 1;
        let id = self.next_job_id;
        let missing: Vec<usize> = wanted.iter().copied()
            .filter(|t| !self.active_collision.iter().any(|(a, _)| a == t) && !self.collision_cache.iter().any(|(a, _)| a == t)).collect();
        for t in &missing { spawns.collision.push((id, *t)); }
        self.collision_job = Some(CollisionJob { id, position: pos, wanted, results: HashMap::new(), pending: missing.len(), apply: None, eager });
        Ok(())
    }
}

fn f32_vec(bytes: &[u8]) -> Vec<f32> { bytes.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect() }
fn u32_vec(bytes: &[u8]) -> Vec<u32> { bytes.chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect() }

// ---------------------------------------------------------------- arka plan görevleri

async fn decode_tile(shared: Shared, tile: usize, kind: &'static str) -> Result<Vec<DecGroup>, String> {
    let (path, positions_path, base) = {
        let i = shared.borrow();
        let t = &i.tiles[tile];
        (if kind == "render" { t.render.clone() } else { t.collision.clone() }, t.positions.clone(), i.base.clone())
    };
    let path = path.ok_or("karo dosyası yok")?;
    let bytes = fetch_bytes(&format!("{base}{path}")).await?;
    let (header, data) = parse_map_tile(&bytes)?;
    if header.kind != kind { return Err(format!("SRP karo biçimi geçersiz: {path}")); }
    let compressed = match header.encoding.as_deref() {
        Some("meshopt") => true,
        None => false,
        Some(other) => return Err(format!("SRP kodlaması: {other}")),
    };
    let mut positions: Option<Vec<u8>> = None;
    if header.shared_positions {
        let pp = positions_path.ok_or_else(|| format!("SRP ortak konum tablosu eksik: {path}"))?;
        let dict = fetch_bytes(&format!("{base}{pp}")).await?;
        if dict.len() < 5 { return Err(format!("SRP ortak konum tablosu geçersiz: {path}")); }
        let count = u32::from_le_bytes(dict[0..4].try_into().unwrap()) as usize;
        if count == 0 || count * 12 > 32 * 1024 * 1024 { return Err(format!("SRP ortak konum sayısı geçersiz: {path}")); }
        positions = Some(meshopt::decode_gltf_buffer(count, 12, &dict[4..], "ATTRIBUTES", "NONE").map_err(|e| e.0.to_string())?);
    }
    let stride = tile_stride(kind);
    let packed_stride = stride - if positions.is_some() { 8 } else { 0 };
    let mut out = Vec::with_capacity(header.groups.len());
    for group in &header.groups {
        // Ana iş parçacığında çözülen her grup arasında nefes ver (JS'te meshopt işçilerindeydi).
        yield_now().await;
        let (vertices, indices) = (group.vertices as usize, group.indices as usize);
        if indices % 3 != 0 { return Err(format!("SRP geometri sayıları geçersiz: {path}")); }
        let v = tile_block(data, &header, group, false)?;
        let ix = tile_block(data, &header, group, true)?;
        let (packed, index_bytes) = if compressed {
            (meshopt::decode_gltf_buffer(vertices, packed_stride, v, "ATTRIBUTES", "NONE").map_err(|e| e.0.to_string())?,
             meshopt::decode_gltf_buffer(indices, 4, ix, "INDICES", "NONE").map_err(|e| e.0.to_string())?)
        } else {
            (v.to_vec(), ix.to_vec())
        };
        let vertex_bytes = if let Some(dict) = &positions {
            let mut full = vec![0u8; vertices * stride];
            restore_tile_positions(&mut full, &packed, dict, stride)?;
            full
        } else {
            packed
        };
        if vertex_bytes.len() != vertices * stride || index_bytes.len() != indices * 4 {
            return Err(format!("SRP geometri uzunluğu geçersiz: {path}"));
        }
        out.push(DecGroup { material: group.material, indices: group.indices, category: group.category, vertex_bytes, index_bytes });
    }
    Ok(out)
}

fn run_spawns(shared: &Shared, spawns: Spawns) {
    let (base, packed) = { let i = shared.borrow(); (i.base.clone(), i.gzip_dds) };
    for (tile, initial) in spawns.decode {
        let s = shared.clone();
        spawn_local(async move {
            let r = decode_tile(s.clone(), tile, "render").await;
            s.borrow_mut().decode_done.push_back((tile, initial, r));
        });
    }
    for (key, path, _srgb) in spawns.textures {
        let s = shared.clone();
        let url = format!("{base}{path}");
        spawn_local(async move {
            let r: Result<TexPayload, String> = async {
                if path.to_ascii_lowercase().ends_with(".dds") {
                    let u = if packed { format!("{url}.gz") } else { url };
                    Ok(TexPayload::Dds(fetch_bytes(&u).await?))
                } else {
                    Ok(TexPayload::Rgba(decode_image(&url).await?))
                }
            }.await;
            s.borrow_mut().tex_done.push_back((key, r));
        });
    }
    for (job, tile) in spawns.collision {
        let s = shared.clone();
        spawn_local(async move {
            let r = decode_tile(s.clone(), tile, "collision").await;
            let mut i = s.borrow_mut();
            if let Some(j) = i.collision_job.as_mut() {
                if j.id == job { j.results.insert(tile, r); j.pending = j.pending.saturating_sub(1); }
            }
        });
    }
}

// ---------------------------------------------------------------- kare başı işleme

impl Inner {
    fn pump(&mut self, engine: &mut Engine, x: f64, z: f64, heading: f64, speed: f64, now: f64, update_streaming: bool, spawns: &mut Spawns) {
        // 1) biten doku indirmelerini motora yükle
        let mut uploads = 0;
        // Drain more completed textures during loading only. Keep the driving budget.
        let limit = if self.prepare.active { 12 } else { 3 };
        while uploads < limit {
            let Some((key, result)) = self.tex_done.pop_front() else { break };
            uploads += 1;
            let Some(res) = self.textures.get_mut(&key) else { continue };
            res.state = match result {
                Ok(TexPayload::Dds(bytes)) => match engine.renderer.upload_dds_texture(&res.path, &bytes, res.srgb) {
                    Ok(()) => TexState::Ready,
                    Err(e) => TexState::Failed(e),
                },
                Ok(TexPayload::Rgba(img)) => {
                    engine.renderer.upload_map_rgba_texture(&res.path, img.width, img.height, &img.data, res.srgb);
                    TexState::Ready
                }
                Err(e) => TexState::Failed(e),
            };
        }

        // 2) çözülen render karoları → doku sayacı
        while let Some((tile, initial, result)) = self.decode_done.pop_front() {
            self.decoding.remove(&tile);
            match result {
                Ok(groups) => {
                    let groups: Vec<DecGroup> = groups.into_iter().filter(|g| g.indices > 0).collect();
                    let mut keys: Vec<String> = Vec::new();
                    let mut seen = HashSet::new();
                    let mut bad = None;
                    for g in &groups {
                        match self.manifest.materials.get(g.material as usize) {
                            None => { bad = Some(format!("SRP malzemesi eksik: {}/{}", self.tiles[tile].id, g.material)); break; }
                            Some(m) => for (p, srgb) in material_textures(m) {
                                if seen.insert(texture_key(&p, srgb)) { keys.push(self.retain_texture(&p, srgb, spawns)); }
                                else { self.retain_texture(&p, srgb, spawns); keys.push(texture_key(&p, srgb)); }
                            }
                        }
                    }
                    // Aynı doku bir karoda birden çok malzemede geçerse JS tek sayaç tutar; burada da tekilleştir.
                    let mut uniq = Vec::new();
                    let mut set = HashSet::new();
                    for k in keys { if set.insert(k.clone()) { uniq.push(k); } else if let Some(r) = self.textures.get_mut(&k) { r.count = r.count.saturating_sub(1); } }
                    if let Some(msg) = bad {
                        self.release_textures(engine, &uniq);
                        self.fail_render(tile, initial, msg, now);
                    } else {
                        self.awaiting_tex.push(PendingRender { tile, initial, keys: uniq, groups });
                    }
                }
                Err(e) => self.fail_render(tile, initial, e, now),
            }
        }

        // 3) dokuları tamamlanan karolar
        let mut still = Vec::new();
        for p in std::mem::take(&mut self.awaiting_tex) {
            let mut failed = None;
            let mut all_ready = true;
            for k in &p.keys {
                match self.textures.get(k).map(|r| &r.state) {
                    Some(TexState::Failed(e)) => { failed = Some(e.clone()); break; }
                    Some(TexState::Ready) => {}
                    _ => all_ready = false,
                }
            }
            if let Some(e) = failed {
                // Başarısız dokunun sahipliğini bırak (JS: hepsi settle olduktan sonra release).
                if p.keys.iter().all(|k| !matches!(self.textures.get(k).map(|r| &r.state), Some(TexState::Loading))) {
                    self.release_textures(engine, &p.keys);
                    self.fail_render(p.tile, p.initial, e, now);
                } else { still.push(p); }
            } else if all_ready { self.ready_to_add.push_back(p); } else { still.push(p); }
        }
        self.awaiting_tex = still;

        // 4) motora ekle (ilk yükleme sınırsız, canlı akışta kare başına UPLOADS_PER_PUMP)
        let mut added = 0;
        while let Some(p) = self.ready_to_add.front() {
            if !p.initial && added >= UPLOADS_PER_PUMP { break; }
            let p = self.ready_to_add.pop_front().unwrap();
            if !p.initial && !self.render_wanted.contains(&p.tile) {
                self.release_textures(engine, &p.keys);
                continue;
            }
            let total_v: usize = p.groups.iter().map(|g| g.vertex_bytes.len()).sum();
            let total_i: usize = p.groups.iter().map(|g| g.index_bytes.len()).sum();
            let (mut v, mut ix) = (Vec::with_capacity(total_v), Vec::with_capacity(total_i));
            let mut draws = Vec::with_capacity(p.groups.len());
            for g in &p.groups {
                draws.push(crate::renderer::TileDrawGroup {
                    material_id: g.material,
                    index_start: (ix.len() / 4) as u32,
                    index_count: g.indices,
                    base_vertex: (v.len() / 48) as i32,
                });
                v.extend_from_slice(&g.vertex_bytes);
                ix.extend_from_slice(&g.index_bytes);
            }
            let t = &self.tiles[p.tile];
            let b = t.bounds;
            engine.renderer.add_render_tile(t.id.clone(), [b[0] as f32, b[1] as f32, b[2] as f32, b[3] as f32, b[4] as f32, b[5] as f32], &v, &ix, draws);
            self.render.insert(p.tile, p.keys);
            self.render_retries.remove(&p.tile);
            added += 1;
        }

        // 5) ön yükleme (spawn değişimi/sıfırlama)
        self.pump_prepare(engine, now, spawns);

        // 6) çarpışma işi
        self.pump_collision(engine, now, spawns);

        // 7) canlı akış (yalnız ön yükleme yokken ve çağıran izin veriyorsa)
        if update_streaming && !self.prepare.active {
            self.stream_update(engine, x, z, heading, speed, now, spawns);
        }
    }

    fn fail_render(&mut self, tile: usize, initial: bool, msg: String, now: f64) {
        self.last_error = Some(msg.clone());
        self.render_retries.insert(tile, now + RETRY_DELAY_MS);
        if initial && self.prepare.active { self.prepare.error = Some(msg); }
    }

    fn stream_update(&mut self, engine: &mut Engine, x: f64, z: f64, _heading: f64, _speed: f64, now: f64, spawns: &mut Spawns) {
        // shutoko-map.js akış yumuşatması (yön `heading` değil, aynı karede gidilen yöndür).
        (self.flow_x, self.flow_z) = smooth_flow(
            self.flow_x, self.flow_z,
            self.prev_x, self.prev_z, self.prev_now,
            x, z, now, self.has_prev,
        );
        self.has_prev = true;
        self.prev_x = x;
        self.prev_z = z;
        self.prev_now = now;
        let keep: HashSet<usize> = self.near(x, z, RETAIN_RADIUS).into_iter().collect();
        self.render_wanted = keep.clone();
        self.drop_unwanted_render(engine, &keep);
        let available = RENDER_SLOTS.saturating_sub(self.pending_renders());
        if available > 0 {
            let (flow_x, flow_z) = (self.flow_x, self.flow_z);
            // Yükseklik motor telemetrisinden gelir (JS `position.y || 0`); `update`
            // imzasında ayrı `y` yoktur ama fizik adımı her karede telemetriyi tazeler.
            let player_y = engine.physics.telemetry.native_pos.y as f64;
            let portals = &self.portals;
            let mut candidates: Vec<usize> = self.near(x, z, RENDER_RADIUS).into_iter().filter(|t| {
                self.tiles[*t].render.is_some() && !self.render.contains_key(t) && !self.is_pending(*t)
                    && !(self.render_retries.get(t).copied().unwrap_or(0.0) > now)
                    // Tünel arkası uzak karolar yüklenmez (şüphede fail-open).
                    && !tile_occluded(self.tiles[*t].bounds, x, Some(player_y), z, portals)
            }).collect();
            if flow_x.hypot(flow_z) > 8.0 && candidates.len() > 1 {
                candidates.sort_by(|a, b| {
                    let rank = |t: &usize| {
                        let bounds = self.tiles[*t].bounds;
                        flow_rank((bounds[0] + bounds[3]) / 2.0, (bounds[2] + bounds[5]) / 2.0, x, z, flow_x, flow_z)
                    };
                    rank(a).partial_cmp(&rank(b)).unwrap()
                });
            }
            for t in candidates.into_iter().take(available) { self.start_render_decode(t, false, spawns); }
        }
        let far = self.collision_center.map(|c| (x - c.0).hypot(z - c.1) > 64.0).unwrap_or(true);
        if self.collision_job.is_none() && !(self.retry_collision_at > now) && far {
            if let Err(e) = self.start_collision_job((x, z), false, spawns) {
                self.last_error = Some(e);
                self.retry_collision_at = now + RETRY_DELAY_MS;
            }
        }
    }

    fn is_pending(&self, tile: usize) -> bool {
        self.decoding.contains(&tile) || self.awaiting_tex.iter().any(|p| p.tile == tile) || self.ready_to_add.iter().any(|p| p.tile == tile)
    }

    fn pump_prepare(&mut self, engine: &mut Engine, now: f64, spawns: &mut Spawns) {
        if !self.prepare.active || self.prepare.error.is_some() { return; }
        let (px, pz) = self.prepare.position;
        if !self.prepare.collision_started {
            self.prepare.collision_started = true;
            if let Err(e) = self.start_collision_job((px, pz), true, spawns) { self.prepare.error = Some(e); }
            return;
        }
        if !self.prepare.collision_done {
            if self.collision_job.is_none() && self.collision_center.is_some() && self.last_collision_ok(px, pz) {
                self.prepare.collision_done = true;
                self.prepare.warm = self.near(px, pz, 450.0).into_iter()
                    .filter(|t| self.tiles[*t].render.is_some() && !self.render.contains_key(t) && !self.is_pending(*t)).collect();
            }
            return;
        }
        while self.pending_renders() < RENDER_SLOTS {
            let Some(t) = self.prepare.warm.pop_front() else { break };
            self.start_render_decode(t, true, spawns);
        }
        if self.prepare.warm.is_empty() && self.pending_renders() == 0 {
            self.prepare.active = false;
            self.collision_revision += 0;
        }
        let _ = (engine, now);
    }

    fn last_collision_ok(&self, px: f64, pz: f64) -> bool {
        self.collision_center.map(|c| (c.0 - px).abs() < 1e-9 && (c.1 - pz).abs() < 1e-9).unwrap_or(false)
    }

    fn pump_collision(&mut self, engine: &mut Engine, now: f64, spawns: &mut Spawns) {
        let _ = spawns;
        let Some(job) = self.collision_job.as_mut() else { return };
        if job.pending > 0 { return; }
        // Çözümde hata var mı?
        if let Some((_, Err(e))) = job.results.iter().find(|(_, r)| r.is_err()) {
            let e = e.clone();
            self.collision_job = None;
            self.last_error = Some(e.clone());
            self.retry_collision_at = now + RETRY_DELAY_MS;
            if self.prepare.active { self.prepare.error = Some(e); }
            return;
        }
        let job_eager = job.eager;
        if job.apply.is_none() { job.apply = Some(ApplyState { cursor: 0, next: Vec::new(), uploaded: Vec::new() }); }
        let mut budget = if job_eager { usize::MAX } else { UPLOADS_PER_PUMP };
        loop {
            let job = self.collision_job.as_mut().unwrap();
            let apply = job.apply.as_mut().unwrap();
            if apply.cursor >= job.wanted.len() { break; }
            let tile = job.wanted[apply.cursor];
            let retained = self.active_collision.iter().position(|(t, _)| *t == tile).map(|i| (true, i))
                .or_else(|| self.collision_cache.iter().position(|(t, _)| *t == tile).map(|i| (false, i)));
            if let Some((active, i)) = retained {
                let ct = if active { &self.active_collision[i].1 } else { &self.collision_cache[i].1 };
                apply.next.push((tile, CollisionTile { track_id: ct.track_id, size: ct.size }));
                apply.cursor += 1;
                continue;
            }
            if budget == 0 { return; }
            budget -= 1;
            let groups = job.results.remove(&tile).and_then(|r| r.ok()).unwrap_or_default();
            let track_id = self.tiles[tile].track_id;
            apply.uploaded.push(track_id);
            let mut size = 0usize;
            let mut err = None;
            for g in &groups {
                if g.indices == 0 { continue; }
                if g.category != 1 && g.category != 2 { err = Some(format!("SRP çarpışma kategorisi geçersiz: {}", self.tiles[tile].id)); break; }
                let (v, i) = (f32_vec(&g.vertex_bytes), u32_vec(&g.index_bytes));
                if let Err(e) = engine.physics.add_collision_group(track_id, &v, &i, g.category) { err = Some(e); break; }
                size += g.vertex_bytes.len() + g.index_bytes.len();
            }
            if let Some(e) = err {
                let uploaded = std::mem::take(&mut self.collision_job.as_mut().unwrap().apply.as_mut().unwrap().uploaded);
                for t in uploaded { engine.physics.drop_collision_tile(t); }
                self.collision_job = None;
                self.last_error = Some(e.clone());
                self.retry_collision_at = now + RETRY_DELAY_MS;
                if self.prepare.active { self.prepare.error = Some(e); }
                return;
            }
            let job = self.collision_job.as_mut().unwrap();
            let apply = job.apply.as_mut().unwrap();
            if size > 0 { apply.next.push((tile, CollisionTile { track_id, size })); }
            apply.cursor += 1;
        }
        // yayımla
        let job = self.collision_job.take().unwrap();
        let apply = job.apply.unwrap();
        let ids: Vec<u32> = apply.next.iter().map(|(_, t)| t.track_id).collect();
        let publish = if ids.is_empty() { Err("SRP çarpışma dünyasına boş karo listesi verildi".to_string()) } else { engine.physics.publish_collision_tiles(&ids) };
        if let Err(e) = publish {
            for t in apply.uploaded { engine.physics.drop_collision_tile(t); }
            self.last_error = Some(e.clone());
            self.retry_collision_at = now + RETRY_DELAY_MS;
            if self.prepare.active { self.prepare.error = Some(e); }
            return;
        }
        let next = apply.next;
        let removed: Vec<(usize, CollisionTile)> = std::mem::take(&mut self.active_collision).into_iter()
            .filter(|(id, _)| !next.iter().any(|(n, _)| n == id)).collect();
        for (id, t) in removed { self.collision_cache_bytes += t.size; self.collision_cache.push_back((id, t)); }
        for (id, _) in &next {
            if let Some(i) = self.collision_cache.iter().position(|(c, _)| c == id) {
                let (_, t) = self.collision_cache.remove(i).unwrap();
                self.collision_cache_bytes = self.collision_cache_bytes.saturating_sub(t.size);
            }
        }
        self.active_collision = next;
        self.collision_center = Some(job.position);
        self.collision_revision += 1;
        while self.collision_cache_bytes > COLLISION_CACHE_BYTES {
            let Some((_, t)) = self.collision_cache.pop_front() else { break };
            self.collision_cache_bytes = self.collision_cache_bytes.saturating_sub(t.size);
            engine.physics.drop_collision_tile(t.track_id);
        }
    }
}

// ---------------------------------------------------------------- wasm yüzeyi

#[wasm_bindgen]
impl MapStream {
    /// `base`: "/maps/srp-093/". Manifesti kendisi indirir (tarayıcı önbelleği JS okumasıyla paylaşılır).
    pub async fn create(base: String) -> Result<MapStream, JsValue> {
        let text = fetch_raw(&format!("{base}manifest.json")).await.map_err(|e| JsValue::from_str(&e))?;
        let mut manifest: Manifest = serde_json::from_slice(&text)
            .map_err(|e| JsValue::from_str(&format!("Geçersiz SRP harita kataloğu: {e}")))?;
        apply_texture_lods(&mut manifest);
        let tiles: Vec<TileInfo> = manifest.tiles.0.iter().enumerate().map(|(i, (id, t))| TileInfo {
            id: id.clone(), track_id: i as u32 + 1, bounds: t.bounds,
            render: t.render.clone(), collision: t.collision.clone(), positions: t.positions.clone(),
        }).collect();
        let index = TileIndex::new(tiles.iter().map(|t| TileRef { bounds: t.bounds }).collect());
        let gzip_dds = manifest.delivery.as_ref().map(|d| d.gzip_dds).unwrap_or(false);
        Ok(MapStream { inner: Rc::new(RefCell::new(Inner {
            base, manifest, tiles, index, gzip_dds,
            portals: Vec::new(),
            flow_x: 0.0, flow_z: 0.0, prev_x: 0.0, prev_z: 0.0, prev_now: 0.0, has_prev: false,
            render: HashMap::new(), decoding: HashSet::new(), awaiting_tex: Vec::new(), ready_to_add: VecDeque::new(),
            render_wanted: HashSet::new(), render_retries: HashMap::new(), textures: HashMap::new(),
            tex_done: VecDeque::new(), decode_done: VecDeque::new(),
            active_collision: Vec::new(), collision_cache: VecDeque::new(), collision_cache_bytes: 0,
            collision_center: None, collision_job: None, next_job_id: 0, retry_collision_at: 0.0, collision_revision: 0,
            prepare: PrepareJob::default(), last_error: None,
        })) })
    }

    /// Her kare çağrılır: biten indirmeleri motora yükler, canlı akışı (`stream`) ve ön yüklemeyi yürütür.
    /// `stream = false` ise (başlangıç noktası hazırlanırken) yalnız ön yükleme ve yüklemeler ilerler.
    pub fn update(&self, engine: &mut Engine, x: f64, z: f64, heading: f64, speed: f64, stream: bool) {
        let now = now_ms();
        let mut spawns = Spawns::default();
        self.inner.borrow_mut().pump(engine, x, z, heading, speed, now, stream, &mut spawns);
        run_spawns(&self.inner, spawns);
    }

    /// Spawn çevresini bekleyen ön yükleme: çarpışma yayımlanır, 450 m içindeki render karoları yüklenir.
    pub fn prepare_begin(&self, x: f64, z: f64) {
        let mut i = self.inner.borrow_mut();
        let keep: HashSet<usize> = i.near(x, z, RETAIN_RADIUS).into_iter().collect();
        i.render_wanted = keep;
        i.collision_job = None;
        i.collision_center = None;
        i.prepare = PrepareJob { active: true, position: (x, z), ..Default::default() };
    }

    /// 0 = sürüyor, 1 = bitti, 2 = hata (`last_error`).
    pub fn prepare_status(&self) -> u32 {
        let i = self.inner.borrow();
        if i.prepare.error.is_some() { 2 } else if i.prepare.active { 0 } else { 1 }
    }

    pub fn last_error(&self) -> String {
        let i = self.inner.borrow();
        i.prepare.error.clone().or_else(|| i.last_error.clone()).unwrap_or_default()
    }

    /// shutoko-map.js `buildTunnelPortals` girdisi: `acoustics.json` içeriği.
    /// `set_acoustic_zones_json` ile beslenir; boşken `isOccluded` fail-open (false) — JS ile aynı.
    pub fn set_acoustic_zones_json(&self, json: &str) -> Result<String, JsValue> {
        let zones = acoustics::parse_zones(json);
        let portals = tunnel_portals_from_zones(&zones);
        let count = portals.len();
        self.inner.borrow_mut().portals = portals;
        Ok(format!("{{\"portals\":{count}}}"))
    }

    pub fn prepare_cancel(&self) { self.inner.borrow_mut().prepare = PrepareJob::default(); }

    pub fn collision_ready(&self, x: f64, z: f64) -> bool {
        let i = self.inner.borrow();
        let close: Vec<usize> = i.near(x, z, 70.0).into_iter().filter(|t| i.tiles[*t].collision.is_some()).collect();
        !close.is_empty() && close.iter().all(|t| i.active_collision.iter().any(|(id, _)| id == t))
    }

    pub fn collision_busy(&self) -> bool { self.inner.borrow().collision_job.is_some() }

    pub fn stats_json(&self) -> String {
        let i = self.inner.borrow();
        format!("{{\"collisionRevision\":{},\"activeCollision\":{},\"render\":{},\"pending\":{},\"textures\":{},\"lastError\":{}}}",
            i.collision_revision, i.active_collision.len(), i.render.len(), i.pending_renders(),
            i.textures.len(), serde_json::to_string(&i.last_error).unwrap_or_else(|_| "null".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tunnel_zone(center: [f64; 3], half: [f64; 3]) -> acoustics::Zone {
        // Kimlik rotasyonu: eksenler dünya eksenleriyle aynı.
        acoustics::Zone {
            name: "tunnel".into(),
            center,
            half_size: half,
            inverse_rotation: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
        }
    }

    /// Portal türetme: en uzun yatay eksen portal ekseni olur (JS `buildTunnelPortals`).
    #[test]
    fn tunnel_portal_derives_longest_horizontal_axis() {
        // 200 m uzun (x), 8 m geniş (z), 6 m yüksek (y): tünel sayılır (uzunluk>=60, oran>=3).
        let zones = vec![tunnel_zone([100.0, 5.0, 50.0], [100.0, 3.0, 4.0])];
        let portals = tunnel_portals_from_zones(&zones);
        assert_eq!(portals.len(), 1);
        let portal = portals[0];
        assert!((portal.nx - 1.0).abs() < 1e-9, "uzun eksen x olmalı");
        assert!(portal.nz.abs() < 1e-9);
        assert!((portal.half_len - 100.0).abs() < 1e-9);
        assert!((portal.half_w - 4.0).abs() < 1e-9);
        assert!((portal.half_h - 3.0).abs() < 1e-9);
    }

    /// Tünel olmayan kutudan portal çıkmaz (park/üstgeçit fail-open).
    #[test]
    fn non_tunnel_zone_yields_no_portal() {
        let zones = vec![tunnel_zone([0.0, 0.0, 0.0], [5.0, 3.0, 5.0])];
        assert!(tunnel_portals_from_zones(&zones).is_empty());
    }

    /// Portal arkasındaki uzak karo elenir; 150 m içi ve portal önü elenmez.
    #[test]
    fn occluded_tile_behind_tunnel_portal() {
        // Portal: merkez (0,0,0), eksen +x, yarı-uzunluk 50, yarı-genişlik 6, yarı-yükseklik 4.
        let portals = vec![TunnelPortal {
            x: 0.0, y: 0.0, z: 0.0, nx: 1.0, nz: 0.0,
            half_len: 50.0, half_w: 6.0, half_h: 4.0,
        }];
        // Oyuncu portalın batısında (x=-100), karo doğuda 300 m ötede ve eksende.
        let far: [f64; 6] = [290.0, -5.0, -5.0, 310.0, 5.0, 5.0];
        assert!(tile_occluded(far, -100.0, Some(0.0), 0.0, &portals));
        // 150 m içi elenmez.
        let near: [f64; 6] = [-10.0, -5.0, -5.0, 10.0, 5.0, 5.0];
        assert!(!tile_occluded(near, -100.0, Some(0.0), 0.0, &portals));
        // Portalın önündeki karo (aynı taraf) elenmez.
        let front: [f64; 6] = [-310.0, -5.0, -5.0, -290.0, 5.0, 5.0];
        assert!(!tile_occluded(front, -100.0, Some(0.0), 0.0, &portals));
        // Yandan kaçık karo (yanal ofset > halfW + yarıçap) elenmez.
        let side: [f64; 6] = [290.0, -5.0, 95.0, 310.0, 5.0, 105.0];
        assert!(!tile_occluded(side, -100.0, Some(0.0), 0.0, &portals));
    }

    /// Yükseklik bilinmiyorsa fail-open (yanlış eleme yok).
    #[test]
    fn occlusion_without_height_is_fail_open() {
        let portals = vec![TunnelPortal {
            x: 0.0, y: 0.0, z: 0.0, nx: 1.0, nz: 0.0,
            half_len: 50.0, half_w: 6.0, half_h: 4.0,
        }];
        let far: [f64; 6] = [290.0, -5.0, -5.0, 310.0, 5.0, 5.0];
        assert!(!tile_occluded(far, -100.0, None, 0.0, &portals));
    }

    /// Akış ağırlığı: gidiş yönündeki karo öne çekilir, arkadaki itilir (JS `rank`).
    #[test]
    fn flow_rank_prefers_forward_tiles() {
        // 20 m/s doğu akışı: doğudaki karo (300) batıdakinden (300) önce gelmeli.
        let ahead = flow_rank(300.0, 0.0, 0.0, 0.0, 20.0, 0.0);
        let behind = flow_rank(-300.0, 0.0, 0.0, 0.0, 20.0, 0.0);
        assert!(ahead < 300.0, "gidiş yönü öne çekilmeli: {ahead}");
        assert!(behind > 300.0, "ters yön itilmeli: {behind}");
        // Durgun akışta (<8 m/s) ağırlık yok.
        assert!((flow_rank(300.0, 0.0, 0.0, 0.0, 5.0, 0.0) - 300.0).abs() < 1e-9);
    }

    /// Akış yumuşatma: ilk karede ve `dt<=0` iken sıfırlanır (JS `else` kolu),
    /// normal karede `k=min(1, dt*2)` ile hıza yaklaşır.
    #[test]
    fn smooth_flow_resets_on_first_and_stale_frame() {
        assert_eq!(smooth_flow(9.0, 3.0, 0.0, 0.0, 0.0, 10.0, 0.0, 1000.0, false), (0.0, 0.0));
        // Aynı milisaniye içinde ikinci kare: bayat yönle öncelik verilmez.
        assert_eq!(smooth_flow(9.0, 3.0, 0.0, 0.0, 1000.0, 10.0, 0.0, 1000.0, true), (0.0, 0.0));
        // 0,5 sn'de 10 m doğu: k=1 → akış ölçülen hıza oturur.
        let (fx, fz) = smooth_flow(0.0, 0.0, 0.0, 0.0, 1000.0, 10.0, 0.0, 1500.0, true);
        assert!((fx - 20.0).abs() < 1e-9, "akış hıza oturmalı: {fx}");
        assert!(fz.abs() < 1e-9);
    }
}
