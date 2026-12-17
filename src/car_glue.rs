//! R35 aracı: varlıkları indirir (car.glb, cam/kaplama/animasyon verisi) ve `car_loader` ile motora kurar.
//! Görüntü çözme / tuval işleri `web/car-textures.js` içinde kalır; buradan dönen özet onları yönlendirir.
use crate::car_loader::{self, Animations, CarInputs, CarSink};
use crate::map_stream::{fetch_bytes, fetch_raw, js_err};
use crate::Engine;
use serde_json::{json, Value};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub struct CarAssets {
    glb: Vec<u8>,
    glass_ext: String,
    glass_pbr: String,
    kn5: Value,
    animations: Animations,
    skins: Value,
    car_meta: Value,
    driver_glb: Vec<u8>,
}

#[wasm_bindgen]
impl CarAssets {
    pub async fn fetch(id: String) -> Result<CarAssets, JsValue> {
        let root = format!("/cars/{id}/");
        let text = |bytes: Vec<u8>| String::from_utf8_lossy(&bytes).into_owned();
        let err = |e: String| JsValue::from_str(&e);
        let glb = fetch_raw(&format!("{root}car.glb")).await.map_err(|_| err("R35 GLB yüklenemedi".into()))?;
        let mut parts = Vec::new();
        for file in ["source/extension/ext_config.ini", "source/extension/pbr.ini", "glass-materials.json"] {
            parts.push(fetch_raw(&format!("{root}{file}")).await.map_err(|_| err(format!("R35 cam verisi yüklenemedi: {file}")))?);
        }
        let kn5: Value = serde_json::from_slice(&parts[2]).map_err(|e| err(format!("glass-materials.json: {e}")))?;
        // Animasyonlar: ACAN arşivi, yoksa eski animations.json
        let animations = match fetch_bytes(&format!("{root}animations.bin.gz")).await {
            Ok(bytes) if bytes.starts_with(&[0x41, 0x43, 0x41, 0x4e]) => car_loader::decode_car_animations(&bytes).map_err(err)?,
            _ => match fetch_raw(&format!("{root}animations.json")).await {
                Ok(bytes) => car_loader::animations_from_json(&serde_json::from_slice(&bytes).unwrap_or(Value::Null)),
                Err(_) => Animations::new(),
            },
        };
        let skins = match fetch_raw(&format!("{root}skins.json")).await { Ok(b) => serde_json::from_slice(&b).unwrap_or(Value::Null), Err(_) => Value::Null };
        let car_meta = match fetch_raw(&format!("{root}car.json")).await { Ok(b) => serde_json::from_slice(&b).unwrap_or(Value::Null), Err(_) => Value::Null };
        let driver_glb = fetch_raw(&format!("{root}driver.glb")).await.map_err(|e| err(format!("driver.glb: {e}")))?;
        let mut parts = parts.into_iter();
        Ok(CarAssets { glb, glass_ext: text(parts.next().unwrap()), glass_pbr: text(parts.next().unwrap()), kn5: kn5["materials"].clone(), animations, skins, car_meta, driver_glb })
    }
}

fn select_skin<'a>(skins: &'a Value, id: Option<&str>) -> Option<&'a Value> {
    let list = skins["skins"].as_array()?;
    id.and_then(|i| list.iter().find(|s| s["id"] == i))
        .or_else(|| skins["default"].as_str().and_then(|d| list.iter().find(|s| s["id"] == d)))
        .or_else(|| list.first())
}

#[wasm_bindgen]
pub struct CarParsed { parsed: Option<car_loader::Parsed>, meta: String, images: Vec<Vec<u8>> }

#[wasm_bindgen]
impl CarParsed {
    /// Kullanılan görüntülerin (index, ad, mime, srgb/linear) listesi.
    pub fn images_json(&self) -> String { self.meta.clone() }
    pub fn image_bytes(&self, i: usize) -> Vec<u8> { self.images[i].clone() }
}

#[wasm_bindgen]
impl CarAssets {
    pub fn parse(&self) -> Result<CarParsed, JsValue> {
        let parsed = car_loader::parse_glb(&self.glb).map_err(|e| JsValue::from_str(&e))?;
        let meta = serde_json::Value::Array(parsed.images.iter().map(|i| json!({ "index": i.index, "name": i.name, "mime": i.mime, "srgb": i.srgb, "linear": i.linear })).collect()).to_string();
        let images = parsed.images.iter().map(|i| i.bytes.clone()).collect();
        Ok(CarParsed { parsed: Some(parsed), meta, images })
    }
}

#[wasm_bindgen]
pub struct CarBuild { meta: String }

#[wasm_bindgen]
impl CarBuild {
    pub fn meta_json(&self) -> String { self.meta.clone() }
}

impl CarSink for Engine {
    fn add_car_material(&mut self, json: &str) { let _ = Engine::add_car_material(self, json); }
    fn add_car_mesh(&mut self, material_id: u32, part_group: u8, v: &[u8], i: &[u8], cockpit_hidden: bool, cockpit_ext_hidden: bool) { Engine::add_car_mesh_full(self, material_id, part_group, v, i, cockpit_hidden, cockpit_ext_hidden) }
    fn set_paddle_clip(&mut self, slot: usize, json: &str) { let _ = Engine::set_paddle_clip(self, slot, json); }
    fn set_wiper_clip(&mut self, side: usize, json: &str) { let _ = Engine::set_wiper_clip(self, side, json); }
    fn set_wheel_node(&mut self, idx: usize, parent: &[f32], world: &[f32]) { Engine::set_wheel_node(self, idx, parent, world) }
    fn set_steer_pivot(&mut self, x: f32, y: f32, z: f32) { Engine::set_steer_pivot(self, x, y, z) }
    fn set_steer_axis(&mut self, x: f32, y: f32, z: f32) { Engine::set_steer_axis(self, x, y, z) }
    fn set_needle_pivot(&mut self, kind: u8, x: f32, y: f32, z: f32) { Engine::set_needle_pivot(self, kind, x, y, z) }
    fn set_needle_axis(&mut self, kind: u8, x: f32, y: f32, z: f32) { Engine::set_needle_axis(self, kind, x, y, z) }
    fn cabin_add_window(&mut self, positions: &[f64], indices: &[u32]) { Engine::cabin_add_window(self, positions, indices) }
    fn cabin_build(&mut self) -> bool { Engine::cabin_build(self) }
    fn set_headlight_anchors(&mut self, l: [f32; 3], r: [f32; 3]) { Engine::set_headlight_anchors(self, l[0], l[1], l[2], r[0], r[1], r[2]) }
    fn set_gauge_anchors(&mut self, cluster: [f32; 3], evc: Option<[f32; 3]>) { self.renderer.set_gauge_anchors(cluster, evc) }
    fn set_needle_segment(&mut self, kind: u8, a: [f32; 3], b: [f32; 3], wa: f32, wb: f32) { self.renderer.set_needle_segment(kind, a, b, wa, wb) }
    fn set_needle_dial(&mut self, kind: u8, pivot: [f32; 3], axis: [f32; 3]) { self.renderer.set_needle_dial(kind, pivot, axis) }
    fn set_mirror_bounds(&mut self, idx: usize, min: [f32; 3], max: [f32; 3]) { Engine::set_mirror_bounds(self, idx, min[0], min[1], min[2], max[0], max[1], max[2]) }
    fn set_mirror_geometry(&mut self, idx: u32, c: [f32; 3], n: [f32; 3]) { Engine::set_mirror_geometry(self, idx, c[0], c[1], c[2], n[0], n[1], n[2]) }
    fn add_wheel_halo(&mut self, led: u32, material_id: u32, vertices: &[u8]) { Engine::add_wheel_halo(self, led, material_id, vertices) }
    fn invalidate_instruments(&mut self) { Engine::invalidate_instruments(self) }
    fn mark_car_display_texture(&mut self, id: u32) { Engine::mark_car_display_texture(self, id) }
    fn upload_blank_nav(&mut self, id: u32, w: u32, h: u32) {
        let mut blank = vec![0u8; (w * h * 4) as usize];
        for p in blank.chunks_exact_mut(4) { p[3] = 255; }
        Engine::upload_car_rgba_texture(self, id, w, h, &blank)
    }
}

#[wasm_bindgen]
impl Engine {
    /// `loadR35Car` (JS) karşılığı: tüm malzeme/mesh/bağlantı çağrılarını yapar; görüntü ve tuval işleri için özet döner.
    pub fn build_car(&mut self, assets: &CarAssets, parsed: &mut CarParsed, skin_id: Option<String>) -> Result<CarBuild, JsValue> {
        let skin = select_skin(&assets.skins, skin_id.as_deref());
        let inputs = CarInputs { glass_ext: &assets.glass_ext, glass_pbr: &assets.glass_pbr, kn5: &assets.kn5, animations: &assets.animations, skin };
        let r = car_loader::load_car(self, &inputs, parsed.parsed.take().ok_or_else(|| JsValue::from_str("R35 GLB zaten kuruldu"))?).map_err(|e| JsValue::from_str(&e))?;
        // Altı pane render için korunur + tüketici tamponlarına yüklenir
        // (saf veri; çizim `GLASS_WATER_LIVE` arkasında kalır).
        self.glass_rain_panes = r.glass_panes.clone();
        self.upload_glass_panes();
        // Silecek lastik uçları üretim izdüşümü için korunur (GPU'ya dokunmaz).
        self.wiper_blades = r.wiper_blades.clone();
        let meta = json!({
            "meshes": r.meshes, "drawBatches": r.draw_batches, "textures": r.textures,
            "needsHalo": r.needs_halo, "navTexture": r.nav_texture, "overrides": r.skin_overrides,
            "displays": r.displays.iter().map(|d| json!({
                "index": d.index, "textureId": d.texture_id, "name": d.name, "anchor": d.anchor, "align": d.align,
                "initial": d.initial, "width": d.width_px, "height": d.height_px })).collect::<Vec<_>>(),
        }).to_string();
        let _ = js_err;
        Ok(CarBuild { meta })
    }
}

#[wasm_bindgen]
pub fn car_display_specs() -> String {
    Value::Array(car_loader::display_refs().iter().map(|d| json!({
        "index": d.index, "textureId": d.texture_id, "name": d.name, "anchor": d.anchor, "align": d.align,
        "initial": d.initial, "width": d.width_px, "height": d.height_px })).collect()).to_string()
}

#[wasm_bindgen]
impl CarAssets {
    /// Seçili kaplamanın doku değişimleri (stem -> url) JSON.
    pub fn skin_overrides(&self, skin_id: Option<String>) -> String {
        select_skin(&self.skins, skin_id.as_deref()).map(|s| s["overrides"].to_string()).unwrap_or_else(|| "null".into())
    }
}

#[wasm_bindgen]
pub struct DriverParsed { parsed: crate::driver_loader::DriverParsed, meta: String, images: Vec<Vec<u8>> }

#[wasm_bindgen]
impl DriverParsed {
    pub fn images_json(&self) -> String { self.meta.clone() }
    pub fn image_bytes(&self, i: usize) -> Vec<u8> { self.images[i].clone() }
}

#[wasm_bindgen]
impl CarAssets {
    pub fn parse_driver(&self) -> Result<DriverParsed, JsValue> {
        let parsed = crate::driver_loader::parse_driver(&self.driver_glb).map_err(|e| JsValue::from_str(&e))?;
        let meta = Value::Array(parsed.images.iter().map(|i| json!({ "index": i.index, "srgb": i.srgb, "linear": i.linear })).collect()).to_string();
        let images = parsed.images.iter().map(|i| i.bytes.clone()).collect();
        Ok(DriverParsed { parsed, meta, images })
    }
}

impl crate::driver_loader::DriverSink for Engine {
    fn add_car_material(&mut self, json: &str) { let _ = Engine::add_car_material(self, json); }
    fn load_driver_rig(&mut self, json: &str) -> Result<u32, String> { Engine::load_driver_rig(self, json).map_err(js_err) }
    fn add_driver_mesh(&mut self, m: u32, v: &[u8], i: &[u8]) { Engine::add_driver_mesh(self, m, v, i) }
}

#[wasm_bindgen]
impl Engine {
    /// `loadR35Driver` karşılığı; JSON { joints, meshes } döner.
    pub fn build_driver(&mut self, assets: &CarAssets, parsed: &DriverParsed) -> Result<String, JsValue> {
        let r = crate::driver_loader::load_driver(self, &parsed.parsed, &assets.car_meta, &assets.animations).map_err(|e| JsValue::from_str(&e))?;
        Ok(json!({ "joints": r.joints, "meshes": r.meshes }).to_string())
    }
}
