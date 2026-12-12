//! Trafik filosu: indirme (fleet.json, yol/dönüş verisi, GLB) ve `traffic_loader` ile motora kurma.
//! KTX2/WebP görüntü çözme tarayıcı tarafında (web/traffic-textures.js) kalır.
use crate::map_stream::{fetch_bytes, fetch_raw, js_err};
use crate::traffic_loader::{self, TrafficSink, VehiclePlan};
use crate::Engine;
use serde_json::{json, Value};
use wasm_bindgen::prelude::*;

const FLEET_BASE: &str = "/traffic/srp-093/fleet/";
const BLOCKED: [&str; 1] = ["isuzu-haulerb"];

#[wasm_bindgen]
pub struct TrafficFleet { roads: String, routes: String, fleet: Value }

#[wasm_bindgen]
impl TrafficFleet {
    /// `with_fleet = false`: yalnız yol ve dönüş verisi (spawn değişiminde).
    pub async fn fetch(profile: String, with_fleet: bool) -> Result<TrafficFleet, JsValue> {
        let text = |name: String| async move {
            fetch_raw(&format!("{FLEET_BASE}{name}")).await.map(|b| String::from_utf8_lossy(&b).into_owned())
                .map_err(|e| JsValue::from_str(&format!("Trafik verisi yüklenemedi: {name} ({e})")))
        };
        let roads = text(format!("{profile}.json")).await?;
        let routes = text(format!("{profile}-turns.json")).await?;
        let fleet = if with_fleet {
            let t = text("fleet.json".into()).await?;
            serde_json::from_str(&t).map_err(|e| JsValue::from_str(&format!("fleet.json: {e}")))?
        } else { Value::Null };
        Ok(TrafficFleet { roads, routes, fleet })
    }

    /// Yüklenecek araçların (engelli olmayan, `near` modeli olan) fleet.json dizinleri.
    pub fn vehicle_indices(&self) -> Vec<u32> {
        self.fleet["vehicles"].as_array().map(|v| v.iter().enumerate()
            .filter(|(_, x)| x["near"].as_str().is_some() && !BLOCKED.contains(&x["id"].as_str().unwrap_or("")))
            .map(|(i, _)| i as u32).collect()).unwrap_or_default()
    }

    pub async fn load_vehicle(&self, index: u32) -> Result<TrafficVehicle, JsValue> {
        let vehicle = self.fleet["vehicles"][index as usize].clone();
        let near = vehicle["near"].as_str().ok_or_else(|| JsValue::from_str("near modeli yok"))?.to_string();
        let gzip = self.fleet["gzipModels"].as_array().map(|g| g.iter().any(|x| x == near.as_str())).unwrap_or(false);
        let url = format!("{FLEET_BASE}{near}{}", if gzip { ".gz" } else { "" });
        let bytes = fetch_bytes(&url).await.map_err(|e| JsValue::from_str(&format!("Trafik modeli yüklenemedi: {near} ({e})")))?;
        let plan = traffic_loader::parse_vehicle(&bytes, &vehicle).map_err(|e| JsValue::from_str(&e))?;
        let detail_imgs: std::collections::HashSet<usize> = plan.detail.values().map(|d| d.image_idx).collect();
        let meta = Value::Array(plan.images.iter().map(|i| json!({ "index": i.index, "mime": i.mime,
            "detail": detail_imgs.contains(&i.index) })).collect()).to_string();
        let images = plan.images.iter().map(|i| i.bytes.clone()).collect();
        let _ = js_err;
        Ok(TrafficVehicle { plan, vehicle, meta, images })
    }
}

#[wasm_bindgen]
pub struct TrafficVehicle { plan: VehiclePlan, vehicle: Value, meta: String, images: Vec<Vec<u8>> }

#[wasm_bindgen]
impl TrafficVehicle {
    pub fn id(&self) -> String { self.vehicle["id"].as_str().unwrap_or("").to_string() }
    pub fn images_json(&self) -> String { self.meta.clone() }
    pub fn image_bytes(&self, k: usize) -> Vec<u8> { self.images[k].clone() }
}

impl TrafficSink for Engine {
    fn begin_traffic_model(&mut self, id: &str, m: f32, s: f32, d: f32, v: &[f32], i: &[f32], vin: bool) -> u32 { Engine::begin_traffic_model(self, id, m, s, d, v, i, vin) }
    fn add_traffic_texture(&mut self, model: u32, w: u32, h: u32, mips: u32, bc7: bool, data: &[u8]) -> i32 { Engine::add_traffic_texture(self, model, w, h, mips, bc7, data) }
    fn add_traffic_batch(&mut self, model: u32, r: f32, g: f32, b: f32, rough: f32, p: bool, gl: bool, br: bool, lk: u8, t: i32, v: &[u8], i: &[u8], dt: i32, da: f32, dr: f32) {
        Engine::add_traffic_batch(self, model, r, g, b, rough, p, gl, br, lk, t, v, i, dt, da, dr)
    }
    fn add_traffic_detail(&mut self, model: u32, w: u32, h: u32, mips: u32, bc7: bool, data: &[u8]) -> i32 { Engine::add_traffic_detail_texture(self, model, w, h, mips, bc7, data) }
}

fn srgb_to_linear(c: f64) -> f64 { if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) } }

fn decode_palette(colors: &Value) -> Vec<f32> {
    let mut out = Vec::new();
    for hex in colors.as_array().cloned().unwrap_or_default() {
        let value = u32::from_str_radix(hex.as_str().unwrap_or("0").trim_start_matches('#'), 16).unwrap_or(0);
        for shift in [16, 8, 0] { out.push(srgb_to_linear(((value >> shift) & 255) as f64 / 255.0) as f32); }
    }
    out
}

#[wasm_bindgen]
impl Engine {
    /// Yol ve dönüş verisini yükler; JSON { lanes } döner.
    pub fn traffic_apply_roads(&mut self, fleet: &TrafficFleet) -> Result<String, JsValue> { self.load_traffic_roads(&fleet.roads, &fleet.routes) }

    pub fn traffic_apply_palettes(&mut self, fleet: &TrafficFleet) {
        let (m, v) = (decode_palette(&fleet.fleet["palettes"]["modern"]), decode_palette(&fleet.fleet["palettes"]["vintage"]));
        self.set_traffic_palettes(&m, &v);
    }

    pub fn traffic_begin(&mut self, vehicle: &mut TrafficVehicle) { traffic_loader::begin_model(self, &mut vehicle.plan, &vehicle.vehicle); }

    #[allow(clippy::too_many_arguments)]
    pub fn traffic_add_texture(&mut self, vehicle: &mut TrafficVehicle, image_index: usize, w: u32, h: u32, mips: u32, bc7: bool, data: &[u8]) {
        traffic_loader::add_texture(self, &mut vehicle.plan, image_index, w, h, mips, bc7, data);
    }

    /// AC detay dokusu: lineer-formatla yüklenir (sRGB base'den ayrı), tekrar-sarmalı örneklenir.
    pub fn traffic_add_detail_texture(&mut self, vehicle: &mut TrafficVehicle, image_index: usize, w: u32, h: u32, mips: u32, bc7: bool, data: &[u8]) {
        traffic_loader::add_detail_texture(self, &mut vehicle.plan, image_index, w, h, mips, bc7, data);
    }

    pub fn traffic_finish(&mut self, vehicle: &TrafficVehicle) { traffic_loader::add_batches(self, &vehicle.plan); }
}
