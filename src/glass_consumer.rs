//! Gerçek cam yağmuru tüketici tablosu: pane geometrisi / UV / atlas kullanımı.
//!
//! Kaynaklar (salt okunur, değiştirme):
//! - `src/rain-particles.js` `PANE_NAMES` (6 pane sırası).
//! - `src/glass-water-shaders.js` `WATER_RECTS` (6 pane, tek 2048² atlas).
//! - `src/glass-rain.js` `makePane` çerçevesi (`center`/`normal`/`horizontal`/
//!   `vertical`/`physicalSize`/`min`) + `glass-rain.js` `add` pane UV'si.
//!
//! Kapsam: bu dosya saf CPU tarafıdır, GPU/pencere/THREE bağımlılığı yoktur.
//! `GlassPaneEntry` dizisi renderer'daki pane tamponuna yüklenir; atlas rect
//! buradaki `WATER_RECTS` kopyasından gelir (parite testi aşağıda +
//! `tests/glass_consumer.rs` `glass_rain.rs` ile karşılaştırır).
//!
//! Bilerek yok (uydurma veri iddiası yok):
//! - Atlas damga çizimi (`windscreen-drops.js` -> `glass_drops.wgsl`):
//!   CPU simi (`windscreen_particles.rs`) `Engine::step_windscreen` ile gerçek
//!   girdide çalışır, `pack()` çıktısı `Renderer::upload_glass_drops` ile
//!   instance tamponlarına yüklenir; çizim `GLASS_WATER_LIVE` arkasında kalır.
//!   `particle-stamp.js` yedek yolu bağlı değil (kaynağı `RainParticles`
//!   snapshot'ıdır, bu sim değil).
//! - Silecek ucu izdüşümü (`projectBlade`), pane ataleti (`paneAccel`),
//!   damga girdisi (`field_push`/`carry`): tipli arayüzle bağlıdır
//!   (`Renderer::set_glass_water_frame` / `set_glass_trace_blades` /
//!   `set_glass_final_blades`; `Engine::step_windscreen` her kadansta gerçek
//!   çerçeve yazar, kapı kapalıyken yalnız tampon/gölge güncellenir).
//!   Tek istisna: gerçek `wiperDirt` sim çıktısı `set_glass_wiper_dirt` ile yüklenir.
//! - Optik proxy çizimi (`glass-refraction.js` `render`): pane başına
//!   `rainRect`/`rainUV`/`rainPhysical` nitelikli proxy geometri
//!   `car_loader::GlassRainPane::proxy_*` alanlarından kurulur
//!   (`upload_glass_proxy`); `glass_optics.wgsl` `vs_glass_optics` +
//!   `fs_glass_optics` pipeline'ı derleme doğrulaması için kurulur, çizim
//!   `GLASS_WATER_LIVE` arkasında kalır (kapı koşulları `OPTICS_GATE_ITEMS`;
//!   `drops.dds` detayı + mip zinciri + gerçek dilim/atalet + probe
//!   tamamlanmadan kapı açılmaz).

use bytemuck::{Pod, Zeroable};

/// Atlas sırası. Kaynak: `src/rain-particles.js` `PANE_NAMES`.
pub const PANE_NAMES: [&str; 6] = [
    "front",
    "back",
    "driver",
    "passenger",
    "driver-quarter",
    "passenger-quarter",
];

/// Altı pane, tek su atlasında. Kaynak: `src/glass-water-shaders.js`
/// `WATER_RECTS` (`[x, y, w, h]`, UV orijinli). Ön/arka üst-alt sol yarı;
/// her yan pane bir sekizliktir. Sağ-üst çeyrek kapalıdır (JS `paneEnabled`).
pub const WATER_RECTS: [(&str, [f64; 4]); 6] = [
    ("front", [0.0, 0.0, 0.5, 0.5]),
    ("back", [0.0, 0.5, 0.5, 0.5]),
    ("driver", [0.5, 0.0, 0.25, 0.25]),
    ("passenger", [0.75, 0.0, 0.25, 0.25]),
    ("driver-quarter", [0.5, 0.25, 0.25, 0.25]),
    ("passenger-quarter", [0.75, 0.25, 0.25, 0.25]),
];

/// Kaynak ölçüler: `glass-water-shaders.js` `WATER_SIZE`, `glass-water.js`
/// `TRACE_SIZE`, `FINAL_SIZE`.
pub const GLASS_WATER_SIZE: u32 = 2048;
pub const GLASS_TRACE_SIZE: u32 = 1024;
pub const GLASS_FINAL_SIZE: u32 = 2048;
/// Atlas slot sayısı.
pub const GLASS_PANE_COUNT: usize = 6;

/// Park halindeki silecek dilimi: pane dışında (-2), süpürme yapmaz.
/// Kaynak: `glass-water.js` `setRain` ilk değeri `(-2,-2,-2,-2)`.
pub fn parked_blade() -> [f32; 4] {
    [-2.0, -2.0, -2.0, -2.0]
}

/// Yuva → pane adı. Sıra dışı yuva `""` döner (etkisiz giriş).
pub fn pane_name_for_slot(slot: usize) -> &'static str {
    PANE_NAMES.get(slot).copied().unwrap_or("")
}

/// Pane adı → atlas yuvası. Kaynak: `WATER_RECTS` anahtar sırası değil,
/// `PANE_NAMES` sırasıdır (ikisi de aynı dizilimdir).
pub fn pane_index_for(name: &str) -> Option<usize> {
    PANE_NAMES.iter().position(|n| *n == name)
}

/// Pane adı → atlas dikdörtgeni (`[x, y, w, h]`). Bilinmeyen ad `None`
/// (uydurma rect yok; giriş etkisiz yazılır).
pub fn atlas_rect_for(name: &str) -> Option<[f64; 4]> {
    WATER_RECTS
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, r)| *r)
}

/// GPU pane tablosu girişi: 7 x vec4 = 112 bayt, 16 bayt hizalı.
/// `center.w` = etkin bayrağı (1/0), `normal.w` = pane yuvası,
/// `meta.x` = yan-pane bayrağı, `meta.y` = yuva.
#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub struct GlassPaneEntry {
    pub center: [f32; 4],
    pub normal: [f32; 4],
    pub horizontal: [f32; 4],
    pub vertical: [f32; 4],
    /// `physicalSize.xy`, `min.xy` (pane sınırlayıcı kutu, metre).
    pub geo: [f32; 4],
    /// Atlas dikdörtgeni (`xy` + `zw`, UV uzayı).
    pub rect: [f32; 4],
    pub meta: [f32; 4],
}

impl GlassPaneEntry {
    pub fn enabled(&self) -> bool {
        self.center[3] > 0.5
    }
}

/// Etkisiz giriş: tamamı sıfır (çizim/örnekleme yapmaz).
pub fn disabled_entry(slot: usize) -> GlassPaneEntry {
    GlassPaneEntry {
        center: [0.0, 0.0, 0.0, 0.0],
        normal: [0.0, 0.0, 1.0, slot as f32],
        horizontal: [1.0, 0.0, 0.0, 0.0],
        vertical: [0.0, 1.0, 0.0, 0.0],
        geo: [0.0, 0.0, 0.0, 0.0],
        rect: [0.0, 0.0, 0.0, 0.0],
        meta: [0.0, slot as f32, 0.0, 0.0],
    }
}

/// Bir pane çerçevesinden GPU girişi.
///
/// Kaynak: `glass-rain.js` `makePane` dönüşü + `WATER_RECTS`. `rect`
/// pane adına göre atlas tablasından gelir; bilinmeyen ad ya da geçersiz
/// fiziksel boyut etkisiz giriş üretir (sıfır rect ile örnekleme yapılmaz).
#[allow(clippy::too_many_arguments)]
pub fn entry_from_frame(
    slot: usize,
    name: &str,
    side: Option<&str>,
    center: [f64; 3],
    normal: [f64; 3],
    horizontal: [f64; 3],
    vertical: [f64; 3],
    physical_size: [f64; 2],
    min: [f64; 2],
) -> GlassPaneEntry {
    let rect = atlas_rect_for(name);
    let valid = rect.is_some()
        && physical_size[0] > 1e-4
        && physical_size[1] > 1e-4
        && center.iter().all(|v| v.is_finite())
        && normal.iter().all(|v| v.is_finite());
    if !valid {
        return disabled_entry(slot);
    }
    let rect = rect.unwrap_or([0.0; 4]);
    let f = |v: f64| v as f32;
    GlassPaneEntry {
        center: [f(center[0]), f(center[1]), f(center[2]), 1.0],
        normal: [f(normal[0]), f(normal[1]), f(normal[2]), slot as f32],
        horizontal: [f(horizontal[0]), f(horizontal[1]), f(horizontal[2]), 0.0],
        vertical: [f(vertical[0]), f(vertical[1]), f(vertical[2]), 0.0],
        geo: [
            f(physical_size[0]),
            f(physical_size[1]),
            f(min[0]),
            f(min[1]),
        ],
        rect: [f(rect[0]), f(rect[1]), f(rect[2]), f(rect[3])],
        meta: [
            if side.is_some() { 1.0 } else { 0.0 },
            slot as f32,
            0.0,
            0.0,
        ],
    }
}

/// Altı yuvalık etkisiz tablo (renderer ilk yüklemesi).
pub fn default_table() -> [GlassPaneEntry; 6] {
    [
        disabled_entry(0),
        disabled_entry(1),
        disabled_entry(2),
        disabled_entry(3),
        disabled_entry(4),
        disabled_entry(5),
    ]
}

/// `glass_trace.wgsl` `GlassTraceUniform` ile birebir aynı düzen:
/// 8 x f32 başlık (`dt`, `time`, `reset`, `fade_fast`, `fade_normal`,
/// `fade_slow`, `fade_extra_slow`, `fading`) + 3 ön/arka silecek dilimi +
/// 3 eski dilim. Kaynak: `glass-water.js` `traceUniforms` yazım sırası.
#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub struct GlassTraceUniform {
    pub header: [f32; 8],
    pub blades: [[f32; 4]; 3],
    pub old_blades: [[f32; 4]; 3],
}

/// Kapalı kapı varsayılanı: `dt = 0`, `reset = 1`, silecekler parkta.
/// Hızlar JS ham değerleridir (`traceFadeFast = .4` vb.; `/30`'a bölünmez).
pub fn trace_uniform_default() -> GlassTraceUniform {
    GlassTraceUniform {
        header: [0.0, 0.0, 1.0, 0.4, 0.05, 0.02, 0.005, 0.0],
        blades: [parked_blade(); 3],
        old_blades: [parked_blade(); 3],
    }
}

/// `glass_trace_final.wgsl` `GlassFinalUniform` ile birebir aynı düzen:
/// 8 x f32 başlık (`dt`, `fade_fast`, `fade_slow`, `fading`, `reset`,
/// 3 x yedek) + 3 silecek dilimi + 3 eski dilim.
/// Kaynak: `glass-water.js` `finalUniforms` yazım sırası.
#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub struct GlassFinalUniform {
    pub header: [f32; 8],
    pub blades: [[f32; 4]; 3],
    pub old_blades: [[f32; 4]; 3],
}

/// Kapalı kapı varsayılanı: `dt = 0`, `reset = 1`, silecekler parkta.
pub fn final_uniform_default() -> GlassFinalUniform {
    GlassFinalUniform {
        header: [0.0, 0.4, 0.02, 0.0, 1.0, 0.0, 0.0, 0.0],
        blades: [parked_blade(); 3],
        old_blades: [parked_blade(); 3],
    }
}

/// `glass_optics.wgsl` `GlassOpticsUniform` ile birebir aynı düzen:
/// `resolution`/`scene_rain`/`fading_inv`/`detail_scale` parite çekirdeği
/// (`glass-refraction.js` `common` karşılığı) + tepe üniformaları
/// (`view_proj`, `view`, `model`, `camera_world`).
///
/// Kaynak eşleşmesi:
/// - `resolution` = `uGlassResolution` (iç render piksel boyutu)
/// - `scene_rain` = `uGlassSceneRain` (`Engine.weather_fx[0]`, ham yağış)
/// - `fading_inv` = `uGlassFadingInv` (`clamp(100*wetness)`, kuru camda 0)
/// - `detail_scale.x` = `uDropDetailScale` (`25/1.5083317`, cam metresi başına)
/// - `camera_world` = `uGlassCameraWorld` (görünümden dünyaya)
/// - `model` = proxy mesh'in araç-kök dünyası (`proxy.matrixWorld` karşılığı;
///   `createEntries`'te `proxy.matrix.copy(mesh.matrixWorld)`)
/// - `view`/`view_proj` = `modelViewMatrix` + kırpma karşılığı
///   (`vGlassPosition=(modelViewMatrix*vec4(position,1)).xyz`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub struct GlassOpticsUniform {
    pub resolution: [f32; 2],
    pub scene_rain: f32,
    pub fading_inv: f32,
    pub detail_scale: [f32; 4],
    pub view_proj: [[f32; 4]; 4],
    pub view: [[f32; 4]; 4],
    pub model: [[f32; 4]; 4],
    pub camera_world: [[f32; 4]; 4],
}

/// Kapalı kapı varsayılanı: 1x1 hedef, kuru cam (`scene_rain = 0`,
/// `fading_inv = 0` → detaysız), birim matrisler.
pub fn optics_uniform_default() -> GlassOpticsUniform {
    let ident = [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ];
    GlassOpticsUniform {
        resolution: [1.0, 1.0],
        scene_rain: 0.0,
        fading_inv: 0.0,
        detail_scale: [25.0 / 1.5083317, 0.0, 0.0, 0.0],
        view_proj: ident,
        view: ident,
        model: ident,
        camera_world: ident,
    }
}

/// Kapı açma koşulu raporu (tüketici tanısı): `GLASS_WATER_LIVE` yalnız tüm
/// girdiler gerçek ve doğrulanabilir olduğunda açılır. Her madde
/// `glass-refraction.js` `render` hattındaki karşılığıyla birlikte listelenir;
/// `ready=false` olan her madde kapıyı kapalı tutar.
pub struct GlassOpticsGate {
    pub ready: bool,
    pub missing: &'static str,
}

/// Gerçek proxy çizim + HDR yakalama + doku/sampler geçidi.
/// `false` = kapı kapalı tutulur, gerekçe `missing` içinde.
pub fn optics_gate(items: &[(&'static str, bool)]) -> GlassOpticsGate {
    for (name, ok) in items {
        if !ok {
            return GlassOpticsGate {
                ready: false,
                missing: name,
            };
        }
    }
    GlassOpticsGate {
        ready: true,
        missing: "",
    }
}

/// Proxy optik çizimin kapalı kalma gerekçeleri (canlı koddaki sırayla).
/// `glass-refraction.js` `render` + `GlassWater` hedef/düzen karşılıkları
/// parantez içinde. Hepsi `true` olmadan `GLASS_WATER_LIVE` açılmaz.
pub const OPTICS_GATE_ITEMS: [(&str, &str); 8] = [
    ("proxy mesh", "gerçek pane üçgen çorbası (createEntries: mesh.geometry)"),
    ("rainUV/rect", "nitelikli vertex: rainUV + rainRect + rainPane (glMaterials)"),
    ("optics pipeline", "waterOpticsShader gövdeli proxy material (onBeforeCompile)"),
    ("HDR capture", "çözülmüş HDR kopyası (capture: HalfFloat, derinliksiz)"),
    ("drop detail", "CSP drops.dds detayı (LinearMipmapLinear + Repeat)"),
    ("mip chain", "su/iz LOD okumaları (LOD 3.5/4.5) için mip zinciri"),
    ("blade/accel", "gerçek silecek dilimi + pane ataleti (projectBlade/paneAccel)"),
    ("env probe", "ortam küpü yakalama tamamlanmış (probe.capture)"),
];
