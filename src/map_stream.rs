//! web/map-loader.js portu: SRP harita akışı. İndirme ve çözme (fetch, gzip, meshopt) arka planda asenkron çalışır;
//! motoru değiştiren her şey (doku yükleme, karo ekleme, çarpışma yayımlama) kare başına `update`/`pump` içinde
//! eşzamanlı yapılır. Böylece `Engine` hiçbir `await` boyunca ödünç tutulmaz.
use crate::map_tiles::{parse_map_tile, restore_tile_positions, tile_block, tile_stride, TileIndex, TileRef};
use crate::{meshopt, Engine};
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
/// iPhone Lite (Jetsam): 512 LOD her dokuda mevcut (manifest: 512→474, 1024→171, 2048→18).
/// Doku belleği ~16 kat, karo alanı ~4 kat düşer.
const LITE_RENDER_RADIUS: f64 = 550.0;
const LITE_RETAIN_RADIUS: f64 = LITE_RENDER_RADIUS + 50.0;
const LITE_COLLISION_CACHE_BYTES: usize = 8 * 1024 * 1024;
const LITE_RENDER_SLOTS: usize = 2;
const LITE_TEXTURE_CAP: u32 = 512;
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

/// shutoko-map.js texturePath(): üst sınırı aşan dokular için varsa LOD yolu.
fn apply_texture_lods(m: &mut Manifest, cap: u32) {
    let (dims, lods) = (&m.texture_dimensions, &m.texture_lods);
    let pick = |path: &str| -> String {
        if let Some(size) = dims.get(path) {
            if size.iter().copied().max().unwrap_or(0) > cap {
                return lods.get(path).and_then(|l| l.get(&cap.to_string())).cloned().unwrap_or_else(|| path.to_string());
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
    /// iPhone sekmeleri Jetsam ile ölür: yarıçap/doku/önbellek bütçeleri kısılır (vendor JS'e dokunmadan,
    /// Rust tarafı UA + ?lite ile kendi karar verir).
    lite: bool,
}

type Shared = Rc<RefCell<Inner>>;

#[wasm_bindgen]
pub struct MapStream { inner: Shared }

impl Inner {
    fn near(&self, x: f64, z: f64, radius: f64) -> Vec<usize> { self.index.nearby(x, z, radius) }

    fn render_radius(&self) -> f64 { if self.lite { LITE_RENDER_RADIUS } else { RENDER_RADIUS } }
    fn retain_radius(&self) -> f64 { if self.lite { LITE_RETAIN_RADIUS } else { RETAIN_RADIUS } }
    fn render_slots(&self) -> usize { if self.lite { LITE_RENDER_SLOTS } else { RENDER_SLOTS } }
    fn collision_cache_max(&self) -> usize { if self.lite { LITE_COLLISION_CACHE_BYTES } else { COLLISION_CACHE_BYTES } }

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
        while uploads < 3 {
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

    fn stream_update(&mut self, engine: &mut Engine, x: f64, z: f64, heading: f64, speed: f64, now: f64, spawns: &mut Spawns) {
        let keep: HashSet<usize> = self.near(x, z, self.retain_radius()).into_iter().collect();
        self.render_wanted = keep.clone();
        self.drop_unwanted_render(engine, &keep);
        let available = self.render_slots().saturating_sub(self.pending_renders());
        if available > 0 {
            let mut candidates: Vec<usize> = self.near(x, z, self.render_radius()).into_iter().filter(|t| {
                self.tiles[*t].render.is_some() && !self.render.contains_key(t) && !self.is_pending(*t)
                    && !(self.render_retries.get(t).copied().unwrap_or(0.0) > now)
            }).collect();
            if speed.abs() > 8.0 {
                let fx = heading.sin() * speed.signum();
                let fz = heading.cos() * speed.signum();
                let weight = 0.6 * (speed.abs() / 25.0).min(1.0);
                let rank = |t: &usize| {
                    let b = &self.tiles[*t].bounds;
                    let (dx, dz) = ((b[0] + b[3]) / 2.0 - x, (b[2] + b[5]) / 2.0 - z);
                    dx.hypot(dz) - weight * (dx * fx + dz * fz)
                };
                candidates.sort_by(|a, b| rank(a).partial_cmp(&rank(b)).unwrap());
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
        while self.pending_renders() < self.render_slots() {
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
        while self.collision_cache_bytes > self.collision_cache_max() {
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
        let lite = Self::device_lite();
        let text = fetch_raw(&format!("{base}manifest.json")).await.map_err(|e| JsValue::from_str(&e))?;
        let mut manifest: Manifest = serde_json::from_slice(&text)
            .map_err(|e| JsValue::from_str(&format!("Geçersiz SRP harita kataloğu: {e}")))?;
        apply_texture_lods(&mut manifest, if lite { LITE_TEXTURE_CAP } else { TEXTURE_CAP });
        let tiles: Vec<TileInfo> = manifest.tiles.0.iter().enumerate().map(|(i, (id, t))| TileInfo {
            id: id.clone(), track_id: i as u32 + 1, bounds: t.bounds,
            render: t.render.clone(), collision: t.collision.clone(), positions: t.positions.clone(),
        }).collect();
        let index = TileIndex::new(tiles.iter().map(|t| TileRef { bounds: t.bounds }).collect());
        let gzip_dds = manifest.delivery.as_ref().map(|d| d.gzip_dds).unwrap_or(false);
        Ok(MapStream { inner: Rc::new(RefCell::new(Inner {
            base, manifest, tiles, index, gzip_dds,
            render: HashMap::new(), decoding: HashSet::new(), awaiting_tex: Vec::new(), ready_to_add: VecDeque::new(),
            render_wanted: HashSet::new(), render_retries: HashMap::new(), textures: HashMap::new(),
            tex_done: VecDeque::new(), decode_done: VecDeque::new(),
            active_collision: Vec::new(), collision_cache: VecDeque::new(), collision_cache_bytes: 0,
            collision_center: None, collision_job: None, next_job_id: 0, retry_collision_at: 0.0, collision_revision: 0,
            prepare: PrepareJob::default(), last_error: None,
            lite,
        })) })

    /// iPhone/iPad sekmeleri dar bellekli: ?lite=1 her cihazda zorlar.
    fn device_lite() -> bool {
        let window = match web_sys::window() { Some(w) => w, None => return false };
        if let Ok(search) = window.location().search() {
            if search.contains("lite") { return true; }
        }
        let nav = window.navigator();
        let ua = nav.user_agent().unwrap_or_default();
        if ua.contains("iPhone") || ua.contains("iPad") || ua.contains("iPod") { return true; }
        // Masaüstü kılıklı iPad: dokunmatik Mac.
        let desktop_ipad = nav.platform().map(|p| p == "MacIntel").unwrap_or(false)
            && nav.max_touch_points() > 1;
        if desktop_ipad { return true; }
        false
    }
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
        let keep: HashSet<usize> = i.near(x, z, self.retain_radius()).into_iter().collect();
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
