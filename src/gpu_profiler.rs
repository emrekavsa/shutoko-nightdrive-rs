//! Geçiş başına GPU süresi (WebGPU `timestamp-query`). Kapalıyken sıfır maliyet: `rp()/cp()` None döner.
//! Chrome zaman damgalarını 100 µs'ye yuvarlar; ms ölçeğindeki geçişler için yeterlidir.
//!
//! Platform notu (2026-12-12, Chrome/Metal ölçümü): `beginningOfPassWriteIndex` değerleri karedeki
//! tüm geçişler için komut tamponu başına çöküyor (~frame start), yalnız `endOfPassWriteIndex`
//! gerçek bitiş anını veriyor. Bu yüzden geçiş maliyeti `end[i] - end[i-1]` ile türetilir; ilk
//! geçişin süresi kendi başlangıç damgasından hesaplanır. Bu, sıralı tek encoder varsayımıyla
//! gerçek GPU maliyetini verir (aradaki bekleme dahil).
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::sync::{atomic::{AtomicBool, Ordering}, Arc, Mutex};

const MAX_PASSES: u32 = 96;

pub struct GpuProfiler {
    query_set: Option<wgpu::QuerySet>,
    resolve: Option<wgpu::Buffer>,
    staging: Option<wgpu::Buffer>,
    enabled: Cell<bool>,
    used: Cell<u32>,
    labels: RefCell<Vec<String>>,
    pending: Arc<AtomicBool>,
    period_ns: f32,
    /// label → (üstel ortalama ms, son ms, bu karedeki geçiş sayısı)
    stats: Arc<Mutex<BTreeMap<String, (f64, f64, u32)>>>,
    frames: Arc<Mutex<u32>>,
    /// Son okunan karenin ham damgaları: (etiket, başlangıç ms, bitiş ms).
    raw: std::sync::Arc<Mutex<Vec<(String, f64, f64)>>>,
}

impl GpuProfiler {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, supported: bool) -> Self {
        let mk = supported.then(|| {
            let bytes = MAX_PASSES as u64 * 2 * 8;
            (
                device.create_query_set(&wgpu::QuerySetDescriptor { label: Some("gpu-prof"), ty: wgpu::QueryType::Timestamp, count: MAX_PASSES * 2 }),
                device.create_buffer(&wgpu::BufferDescriptor { label: Some("gpu-prof-resolve"), size: bytes,
                    usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC, mapped_at_creation: false }),
                device.create_buffer(&wgpu::BufferDescriptor { label: Some("gpu-prof-staging"), size: bytes,
                    usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false }),
            )
        });
        let (query_set, resolve, staging) = match mk { Some((a, b, c)) => (Some(a), Some(b), Some(c)), None => (None, None, None) };
        Self {
            query_set, resolve, staging, enabled: Cell::new(false), used: Cell::new(0), labels: RefCell::new(Vec::new()),
            pending: Arc::new(AtomicBool::new(false)), period_ns: queue.get_timestamp_period(),
            stats: Arc::new(Mutex::new(BTreeMap::new())), frames: Arc::new(Mutex::new(0)),
            raw: Arc::new(Mutex::new(Vec::new())),
        }
    }
    pub fn supported(&self) -> bool { self.query_set.is_some() }
    pub fn set_enabled(&self, on: bool) { self.enabled.set(on && self.supported()); }

    fn slot(&self, label: &str) -> Option<(u32, u32)> {
        if !self.enabled.get() || self.pending.load(Ordering::Relaxed) { return None; }
        let n = self.used.get();
        if n >= MAX_PASSES { return None; }
        self.used.set(n + 1);
        self.labels.borrow_mut().push(label.to_string());
        Some((n * 2, n * 2 + 1))
    }
    pub fn rp(&self, label: &str) -> Option<wgpu::RenderPassTimestampWrites<'_>> {
        let (b, e) = self.slot(label)?;
        Some(wgpu::RenderPassTimestampWrites { query_set: self.query_set.as_ref()?, beginning_of_pass_write_index: Some(b), end_of_pass_write_index: Some(e) })
    }
    pub fn cp(&self, label: &str) -> Option<wgpu::ComputePassTimestampWrites<'_>> {
        let (b, e) = self.slot(label)?;
        Some(wgpu::ComputePassTimestampWrites { query_set: self.query_set.as_ref()?, beginning_of_pass_write_index: Some(b), end_of_pass_write_index: Some(e) })
    }

    /// Kare sonunda, `queue.submit`'ten önce.
    pub fn resolve(&self, encoder: &mut wgpu::CommandEncoder) {
        let n = self.used.get();
        if n == 0 { return; }
        let (Some(qs), Some(rb), Some(sb)) = (&self.query_set, &self.resolve, &self.staging) else { return };
        encoder.resolve_query_set(qs, 0..n * 2, rb, 0);
        encoder.copy_buffer_to_buffer(rb, 0, sb, 0, n as u64 * 16);
    }

    /// `queue.submit`'ten sonra: okuma isteği, sonuçlar geri çağrıda toplanır.
    pub fn read_back(&self) {
        let n = self.used.get();
        let labels: Vec<String> = std::mem::take(&mut *self.labels.borrow_mut());
        self.used.set(0);
        if n == 0 { return; }
        let Some(sb) = &self.staging else { return };
        self.pending.store(true, Ordering::Relaxed);
        let (staging, pending, stats, frames, raw_sink, period) = (sb.clone(), self.pending.clone(), self.stats.clone(), self.frames.clone(), self.raw.clone(), self.period_ns as f64);
        sb.slice(..n as u64 * 16).map_async(wgpu::MapMode::Read, move |res| {
            if res.is_ok() {
                let view = staging.slice(..n as u64 * 16).get_mapped_range();
                let t: &[u64] = bytemuck::cast_slice(&view);
                let mut frame: BTreeMap<String, (f64, u32)> = BTreeMap::new();
                // begin damgaları platformda komut tamponu başına çöküyor; bitişler gerçek.
                // Bazı compute geçişleri (ör. auto-exposure) ana geçişle eşzamanlı koşup sıra dışı
                // bitebiliyor; baseline'ı geri sarmadan maksimum bitişten ilerlet.
                let mut prev_end: Option<u64> = t.first().copied().filter(|v| *v > 0);
                let first_begin = t.first().copied().filter(|v| *v > 0);
                let origin = first_begin.unwrap_or(0);
                let mut raw_rows: Vec<(String, f64, f64)> = Vec::with_capacity(labels.len());
                let mut last_end = 0u64;
                for (i, l) in labels.iter().enumerate() {
                    let begin = t[i * 2];
                    let end = t[i * 2 + 1];
                    if end == 0 {
                        continue;
                    }
                    let from = prev_end.unwrap_or(begin);
                    let ms = if end > from { (end - from) as f64 * period / 1e6 } else { 0.0 };
                    prev_end = Some(end.max(from));
                    last_end = last_end.max(end);
                    raw_rows.push((l.clone(), begin.saturating_sub(origin) as f64 * period / 1e6, end.saturating_sub(origin) as f64 * period / 1e6));
                    let en = frame.entry(l.clone()).or_insert((0.0, 0));
                    en.0 += ms;
                    en.1 += 1;
                }
                if last_end > 0 {
                    let lo = first_begin.unwrap_or(t[0]);
                    if last_end > lo {
                        frame.insert("_gpu-span".to_string(), ((last_end - lo) as f64 * period / 1e6, 1));
                    }
                }
                *raw_sink.lock().unwrap() = raw_rows;
                drop(view);
                let mut s = stats.lock().unwrap();
                for (l, (ms, c)) in frame {
                    let e = s.entry(l).or_insert((ms, ms, c));
                    e.0 += (ms - e.0) * 0.05;
                    e.1 = ms;
                    e.2 = c;
                }
                *frames.lock().unwrap() += 1;
            }
            staging.unmap();
            pending.store(false, Ordering::Relaxed);
        });
    }

    pub fn json(&self) -> String {
        let s = self.stats.lock().unwrap();
        let rows: Vec<String> = s.iter().map(|(k, v)| format!("[{:?},{:.3},{:.3},{}]", k, v.0, v.1, v.2)).collect();
        let raw: Vec<String> = self.raw.lock().unwrap().iter().map(|(l, b, e)| format!("[{:?},{:.3},{:.3}]", l, b, e)).collect();
        format!("{{\"supported\":{},\"frames\":{},\"passes\":[{}],\"last\":[{}]}}", self.supported(), *self.frames.lock().unwrap(), rows.join(","), raw.join(","))
    }
    pub fn reset(&self) {
        self.stats.lock().unwrap().clear();
        *self.frames.lock().unwrap() = 0;
    }
}
