use crate::dds::parse_dds;
use crate::map::{Frustum, ManifestMaterial};
use crate::traffic::{TrafficInstance, MAX_TRAFFIC_INSTANCES};
use bytemuck::{Pod, Zeroable};
use crate::glass_consumer::{GlassFinalUniform, GlassPaneEntry, GlassTraceUniform};
use glam::{Mat4, Vec3};
use std::collections::{HashMap, HashSet};
use wgpu::util::DeviceExt;

/// R35 egzoz alevi CPU modeli (`src/exhaust-flames.js` zamanlama/zarf/kare
/// seçimi 1:1; DDS doku + SpotLight için gereken tarayıcı/lib çağrıları rapor
/// bölümündedir — bu dosya yalnız saat + uniform paketler).
#[path = "exhaust_flame.rs"]
mod exhaust_flame;

const MSAA_SAMPLES: u32 = 4;
const MIRROR_INTERVAL: f32 = 1.0 / 60.0;
/// WorldReflectionProbe: 64 px küp harita, 'high' kalitede saniyede 10 yüz.
const PROBE_SIZE: u32 = 64;
const PROBE_MIP_COUNT: u32 = 5;
const PROBE_INTERVAL: f32 = 0.1;
const HDR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

#[repr(C)]
#[derive(Clone, Copy, Default, Pod, Zeroable)]
pub struct DayLighting {
    pub sun_dir: [f32; 4],
    pub moon: [f32; 4],
    pub top: [f32; 4],
    pub bottom: [f32; 4],
    pub pollution: [f32; 4],
    pub sun_color: [f32; 4],
    // world-environment.js: HemisphereLight/Moonlight/Sunlight (renk × şiddet, doğrusal)
    pub hemi_sky: [f32; 4],
    pub hemi_ground: [f32; 4],
    pub moon_rgb: [f32; 4],
    pub sun_rgb: [f32; 4],
    // scene.fog (FogExp2): rgb doğrusal renk, w yoğunluk
    pub fog: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct PostUniform {
    texel_size: [f32; 4], // xy = 1/w, 1/h, z = exposure, w = bloom_strength
    profile: [[f32; 4]; 8], // PP Filter profili (bloom_post.wgsl)
    out_size: [f32; 4],     // xy = çıktı (canvas) piksel boyutu (FSR EASU/RCAS)
    gpu_tone_scale: [f32; 4], // exposureScale, contrastScale, lumaSatScale, lumaThrScale
    gpu_flags: [f32; 4],      // gammaScale, gammaOverride, curveDaylight, browserCurveOverrides
    inv_view_proj: [[f32; 4]; 4],
    prev_view_proj: [[f32; 4]; 4],
    camera_pos: [f32; 4],     // xyz = cam pos, w = near
    post_fx: [f32; 4],        // x = rain, y = wet, z = speed_mps, w = fog_density
    fog_color: [f32; 4],      // rgb = fog color, w = 0
    proj: [[f32; 4]; 4],
    inv_proj: [[f32; 4]; 4],
    view: [[f32; 4]; 4],
    cam_world: [[f32; 4]; 4],
    sslr: [f32; 4],        // road wet, road depth, road clock
    sslr_origin: [f32; 4], // RainPuddles pencere orijini xz
    haze_world: [[f32; 4]; 4],
    haze: [f32; 4],
    dark_post: [f32; 4], // ?dark: x = gece ağırlığı (kırmızı halation), 0 = kapalı
    needle_seg: [[f32; 4]; 4], // ?dark ibre halesi: ekran uv'sinde a.xy, b.xy
    needle_w: [[f32; 4]; 4],   // x = a yarı genişlik, y = b yarı genişlik (yükseklik birimi), z = görüş derinliği (m), w = geçerli
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct WaterSimUniform {
    dt_rain_wet_reset: [f32; 4],
    blades: [f32; 4],
    accel: [f32; 4],
}

/// `src/shaders/glass_water.wgsl` `GlassWaterUniform` ile birebir ayni duzen:
/// header 8 x f32 (dt, field_push, carry, fading, fade_normal, fade_fast,
/// reset, wipers) + 3 ön/arka silecek dilimi + 3 eski dilim + 6 pano ataleti.
/// Kaynak: `src/glass-water-shaders.js` `waterStateShader` uniform listesi +
/// `src/glass-water.js` `GlassWater.update` yazim sirasi. `pane_accel` WGSL'de
/// `array<vec4<f32>, 6>` oldugu icin vec2 yerine vec4 tasiyip yalniz `.xy`
/// okunur (w bos).
#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct GlassWaterUniform {
    header: [f32; 8],
    blades: [[f32; 4]; 3],
    old_blades: [[f32; 4]; 3],
    pane_accel: [[f32; 4]; 6],
}

/// Referans `WATER_SIZE` (glass-water-shaders.js: 2048x2048) + `WATER_RECTS`
/// (6 pano tek atlas). Iz/final/optik pass'leri baska ajanlarda; burada yalniz
/// durum pass'i (`step_glass_water`) calisir.
const GLASS_WATER_SIZE: u32 = 2048;
const GLASS_WATER_GROUPS: u32 = GLASS_WATER_SIZE / 8;
/// Canli kapi: `false` iken 2048² dispatch + per-frame kopya kesinlikle calismaz.
/// Acma kosulu (`glass_optics_status` `gateReady`): pane tablosu + proxy corba +
/// damla girdisi + tipli dilim/atalet cercevesi + drop detail + probe — hepsi
/// gercek hatta bagli (2026-12-13 dogrulandi). Buna ragmen kapali tutulur:
/// kalici acma referans A/B + temiz-makine FPS kapisi + on-cam gorunum onayi
/// bekler. Mevcut on-cam `windscreen_sim` yolu bu kapidan etkilenmez.
const GLASS_WATER_LIVE: bool = false;
/// pfxWindscreen damga cizimi (`glass_drops.wgsl` <- `windscreen-drops.js`).
/// CPU `pack()` ciktisi buraya yuklenir; cizim `GLASS_WATER_LIVE` arkasinda
/// state compute'tan sonra `write` dokusuna eklenir. 32768 instance ~2.3 MB
/// (18 float/instance); asan canli sayi sessizce kesilir (pay bicme yok).
pub(crate) const GLASS_DROPS_MAX_INSTANCES: usize = 32768;
/// Park halindeki silecek dilimi: pano disinda (-2), supurme yapmaz.
/// Kaynak: glass-water.js `setRain` ilk degeri `(-2,-2,-2,-2)`.
const GLASS_PARKED_BLADE: [f32; 4] = [-2.0, -2.0, -2.0, -2.0];

/// Tuketici zinciri olculeri. Kaynak: `glass-water.js` `TRACE_SIZE` 1024,
/// `FINAL_SIZE` 2048; iz/final `Rgba8Unorm`, silecek kiri 256x1 `R32Float`.
/// Mip zinciri: su her iki hedefte tam zincir (2048 -> 12 seviye, JS
/// `generateMipmaps: true` x2; C terimi LOD 3.5 `water_write`i okur),
/// izde `trace_read` tam zincir (1024 -> 11 seviye; final 16 tap LOD 4.5 okur),
/// `trace_write` tek mip (JS `LinearFilter`, uretimsiz), final her iki hedefte
/// tam zincir (2048 -> 12 seviye, JS `generateMipmaps: true` x2).
/// Uretim `glass_mip.wgsl` blit zinciriyle `GLASS_WATER_LIVE` arkasinda calisir.
const GLASS_TRACE_SIZE: u32 = 1024;
const GLASS_TRACE_GROUPS: u32 = GLASS_TRACE_SIZE / 8;
const GLASS_FINAL_SIZE: u32 = 2048;
const GLASS_FINAL_GROUPS: u32 = GLASS_FINAL_SIZE / 8;
/// Referans tam mip zinciri derinlikleri (1x1 dahil): 2048 -> 12, 1024 -> 11.
const GLASS_WATER_MIP_COUNT: u32 = 12;
const GLASS_TRACE_MIP_COUNT: u32 = 11;
const GLASS_FINAL_MIP_COUNT: u32 = 12;

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct ExposureInputUniform {
    delta: f32,
    ambient: f32,
    up_visibility: f32,
    interior: f32,
    has_screen: f32,
    has_cube: f32,
    _pad0: f32,
    _pad1: f32,
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct ExposureStateBuf {
    st0: [f32; 4],
    st1: [f32; 4],
    cube_sensor: [f32; 4],
    c0: [f32; 4],
    c1: [f32; 4],
    c2: [f32; 4],
    c3: [f32; 4],
    c4: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Default, Pod, Zeroable)]
pub struct CloudUniform {
    pub wind_mat0: [f32; 4],
    pub wind_mat1: [f32; 4],
    pub wind_alt_mat0: [f32; 4],
    pub wind_alt_mat1: [f32; 4],
    pub mask_boost: [f32; 4],
    pub mask_shift: [f32; 4],
    pub thickness: [f32; 4],
    pub ambient_color: [f32; 4],
    pub sun_color: [f32; 4],
    pub sun_dir: [f32; 4],
    pub wind_mask_offset: [f32; 4],
    pub thunder_dir: [f32; 4],
    pub thunder_color: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct SkyUniform {
    inv_view_proj: [[f32; 4]; 4],
    camera_pos: [f32; 4],
    stars: [f32; 4], // x starBrightness, y nebulaAmount, z/w harita var
    day: DayLighting,
    clouds: CloudUniform,
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct FrameUniform {
    view_proj: [[f32; 4]; 4],
    camera_pos: [f32; 4],
    native_pos: [f32; 4],
    headlight_pos: [f32; 4],
    headlight_dir: [f32; 4],
    car_lamps: [f32; 4],
    sun_dir: [f32; 4],
    sun_color: [f32; 4],
    car_lamps2: [f32; 4], // reverse, turn left, turn right, dash/needles
    car_lamps3: [f32; 4], // rpm, vites LED'leri açık (blink), 0, alev
    car_discs: [f32; 4], // car-model.js brakeDiscs: glow / R35_BRAKE_GLOW_MAX[0] (emissiveIntensity), disk 0..3
    hemi_sky: [f32; 4],
    hemi_ground: [f32; 4],
    moon_dir: [f32; 4],
    moon_rgb: [f32; 4],
    sun_rgb: [f32; 4],
    fog: [f32; 4],
    sky_top: [f32; 4],
    sky_bottom: [f32; 4],
    sky_pollution: [f32; 4],
    weather: [f32; 4], // x = rain, y = wet, z = water_puddles, w = wiper_phase
    shadow_view_proj: [[f32; 4]; 4],
    road: [f32; 4],        // x = uWet (ham), y = uRainWet (depo), z = uRainWater (depo), w = uRoadTime
    road_origin: [f32; 4], // xy = uRainOrigin (256 m ızgarasına oturmuş native konum)
    flame_anim: [f32; 4], // x = kare karışımı, y = kare0 indisi, z = boy ölçeği, w = zarf (egzoz alevi)
    remote_hl_pos: [f32; 4], // xyz = world headlight center, w = power 0.0 / 900.0 / 1700.0
    remote_hl_dir: [f32; 4], // xyz = forward unit vec, w = half-width e.g. 0.6
    dbg: [f32; 4], // ÖLÇÜM: x = draw_mask sayısı (f32, <2^24 tam; car.wgsl u32() ile okur), y = opt_mask (?opt= deney bayrakları), zw = 0
    dark2: [f32; 4], // ?dark: x = gece ortam dolgusu, y = lamba şiddeti, z = LCD rakam, w = panel/düğme/ibre (>0 = ?dark açık)
    dark3: [f32; 4], // ?dark: x = kabin ortamı, y = araç dış gövde, z = harita emissive, w = kabine giren lamba
}


/// Pure SkyCloudV2 (referans src/webgpu/pure-clouds-v2.js): örnekli quad bulutları.
struct CloudsV2 {
    pipeline: wgpu::RenderPipeline,
    pipeline_1x: wgpu::RenderPipeline,
    bgl: wgpu::BindGroupLayout,
    uniform_buf: wgpu::Buffer,
    instance_buf: wgpu::Buffer,
    sampler_atlas: wgpu::Sampler,
    sampler_noise: wgpu::Sampler,
    bind_group: Option<wgpu::BindGroup>,
    count: u32,
}
const CLOUDS_V2_MAX: u64 = 768;
const TRAFFIC_ARG_SLOTS: u32 = 4096;
const CLOUDS_V2_FLOATS: u64 = 32;

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct ShadowUniform {
    view_proj: [[f32; 4]; 4],
    native_pos: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct CarWetUniform {
    params: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct MaterialUniform {
    base_color: [f32; 4],
    emissive: [f32; 4],
    params: [f32; 4],
    detail: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct CarMaterialUniform {
    base_color: [f32; 4],
    emissive: [f32; 4],
    pbr: [f32; 4],
    paint: [f32; 4],
    detail: [f32; 4],
    flags: [f32; 4],
    glass_optics: [f32; 4],
    glass_tint: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct CarTransformUniform {
    model: [[f32; 4]; 4],
    lamps: [f32; 4],
    lamps2: [f32; 4],
    paint: [f32; 4], // rgb = remote paint, w = 1.0 if remote else 0.0
}

fn local_car_xform(model: Mat4) -> CarTransformUniform {
    CarTransformUniform {
        model: model.to_cols_array_2d(),
        lamps: [0.0; 4],
        lamps2: [0.0; 4],
        paint: [0.0; 4],
    }
}

/// Multiplayer remote R35 exterior state (full body + wheels + lamps + paint).
#[derive(Clone)]
pub struct RemoteCarRender {
    pub body: Mat4,
    pub wheels: [Mat4; 4],
    pub lamps: [f32; 4],
    pub lamps2: [f32; 4],
    pub paint: [f32; 3],
    pub skin_id: Option<String>,
}

/// cabin-lighting.js: dünya→kabin matrisi, ortam ızgarası kutusu ve 6 cam düzlemi (3 vec4/cam)
#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct CabinUniform {
    world_to_cabin: [[f32; 4]; 4],
    amb_min: [f32; 4],
    amb_size: [f32; 4],
    params: [f32; 4], // x = cam sayısı (0 = kabin aydınlatması yok)
    planes: [[f32; 4]; 18],
    rects: [[f32; 4]; 6], // pencere maskesinde tam 1.0 olan uv dikdörtgeni (umin, vmin, umax, vmax)
    fill: [[f32; 4]; 17], // [9+2k] ibre k kabin uzayı kök ucu (w=1 geçerli), [10+2k] uç; kare başı yazılır; ?dark: [0] küme xyz, [1] EVC xyz (w=1 geçerli), [2].x = dolgu şiddeti (0 = kapalı), [3] kadran düzlemi merkezi (w=1), [4] kadran normali (sürücüye, w = yanal yarı genişlik), [5..8] kadran i pivotu xyz + yarıçap w (0 = yok)
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct TrafficMatUniform {
    base_color: [f32; 4],
    emissive: [f32; 4],
    flags: [f32; 4],
    detail: [f32; 4], // x = uv tekrarı, y = karışım miktarı (acMaterialDetail)
}

pub struct GpuTrafficBatch {
    pub bind_group: wgpu::BindGroup,
    pub vertex_buffer: wgpu::Buffer,
    pub index_buffer: wgpu::Buffer,
    pub index_count: u32,
}

pub struct GpuTrafficModel {
    pub batches: Vec<GpuTrafficBatch>,
    textures: Vec<wgpu::TextureView>,
}

pub struct TileDrawGroup {
    pub material_id: u32,
    pub index_start: u32,
    pub index_count: u32,
    pub base_vertex: i32,
}

// Indexed ranges are local to each material group, even in a shared tile buffer.
fn map_group_bounds(g: &TileDrawGroup, vertices: &[u8], indices: &[u8]) -> Option<(Vec3, Vec3)> {
    let start = (g.index_start as usize).checked_mul(4)?;
    let len = (g.index_count as usize).checked_mul(4)?;
    let mut lo = Vec3::splat(f32::INFINITY);
    let mut hi = Vec3::splat(f32::NEG_INFINITY);
    for bytes in indices.get(start..start.checked_add(len)?)?.chunks_exact(4) {
        let local = u32::from_le_bytes(bytes.try_into().ok()?);
        let index = usize::try_from(i64::from(local) + i64::from(g.base_vertex)).ok()?;
        let offset = index.checked_mul(48)?;
        let v = Vec3::from_array(bytemuck::pod_read_unaligned(vertices.get(offset..offset.checked_add(12)?)?));
        if !v.is_finite() { return None; }
        lo = lo.min(v);
        hi = hi.max(v);
    }
    (len > 0).then_some((lo, hi))
}

fn map_group_visible(bounds: Option<(Vec3, Vec3)>, origin: Vec3, view: &Frustum) -> bool {
    let Some((lo, hi)) = bounds else { return true };
    // Match map.wgsl vs_main. Pad for floating-point error at SRP coordinates.
    let pad = Vec3::splat(0.05);
    let min = Vec3::new(origin.x - hi.x, lo.y, origin.z - hi.z);
    let max = Vec3::new(origin.x - lo.x, hi.y, origin.z - lo.z);
    view.intersects_aabb(min - pad, max + pad)
}

type MapBundle = std::cell::OnceCell<wgpu::RenderBundle>;

// The index is local to its vertex base. Never quantize positions or reorder triangles.
fn compact_indices(raw: &[u8]) -> Option<Vec<u16>> {
    if raw.len() % 4 != 0 { return None; }
    let mut packed = Vec::with_capacity(raw.len() / 4);
    for word in raw.chunks_exact(4) {
        packed.push(u16::try_from(u32::from_le_bytes(word.try_into().ok()?)).ok()?);
    }
    Some(packed)
}

// shutoko-map.js equivalentMapMaterials, plus the Rust pipeline's depth bias.
// Compare all source fields, including ones the shader does not currently read.
fn canonical_materials(sources: Vec<serde_json::Value>)
    -> Result<(Vec<u32>, HashMap<u32, ManifestMaterial>), serde_json::Error>
{
    let mut signatures = HashMap::new();
    let mut aliases = Vec::with_capacity(sources.len());
    let mut defs = HashMap::new();
    for (id, mut source) in sources.into_iter().enumerate() {
        let id = id as u32;
        let def: ManifestMaterial = serde::Deserialize::deserialize(&source)?;
        let mut canonical = id;
        if !def.transparent && source["depthWrite"] != false
            && source["blendMode"].is_null() && source["animation"].is_null()
        {
            if let Some(fields) = source.as_object_mut() {
                fields.remove("name");
                let signature = (source, is_wire_cutout(&def), is_foliage(&def),
                    def.alpha_test > 0.0 && def.name.starts_with("mat_line"),
                    is_rain_road_material(&def), crate::map_layers::layer_rank(&def.name));
                canonical = *signatures.entry(signature).or_insert(id);
            }
        }
        aliases.push(canonical);
        if canonical == id { defs.insert(id, def); }
    }
    Ok((aliases, defs))
}

pub struct GpuRenderTile {
    pub id: String,
    pub min_native: Vec3,
    pub max_native: Vec3,
    pub vertex_buffer: wgpu::Buffer,
    pub index_buffer: wgpu::Buffer,
    index_format: wgpu::IndexFormat,
    pub groups: Vec<TileDrawGroup>,
    blended: Vec<usize>,
    bundles: Vec<MapBundle>,
    group_bounds: Vec<Option<(Vec3, Vec3)>>,
    partial: Vec<std::cell::OnceCell<Vec<MapBundle>>>,
}

struct GpuMaterial {
    bind_group: wgpu::BindGroup,
    double_sided: bool,
    transparent: bool,
    rank: u8,
    mode: u8,
}

struct GpuCarMaterial {
    lit_surface: Option<bool>,
    solid: bool,
    bind_group: wgpu::BindGroup,
    double_sided: bool,
    transparent: bool,
    is_glass: bool,
    is_mirror: bool,
    is_interior: bool,
    polygon_offset: bool,
    tex_id: i32,
    detail_tex_id: i32,
    normal_tex_id: i32,
    mr_tex_id: i32,
    base_uniform: CarMaterialUniform,
    /// Yerli cmSkin tonsuz taban (`mat.paint.rgb` taşıyıcısından): uzak araç
    /// grupları/yedekleri bunu kullanır, yerli deri/trim/plastik tonu sızmaz.
    /// Gövde (skin3) karışımında kullanılmaz (uzak boya `xform.paint`ten gelir).
    remote_base: [f32; 4],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RemoteTextureSource {
    Peer,
    TransparentBody,
    OriginalBase,
    EmbeddedBase,
    Neutral,
}

fn remote_texture_source(
    id: i32,
    body_main: bool,
    peer: bool,
    original: bool,
    embedded: bool,
    local_override: bool,
    display: bool,
) -> RemoteTextureSource {
    if peer { return RemoteTextureSource::Peer; }
    if body_main { return RemoteTextureSource::TransparentBody; }
    if id < 0 || display { return RemoteTextureSource::Neutral; }
    if original { return RemoteTextureSource::OriginalBase; }
    if embedded && !local_override { return RemoteTextureSource::EmbeddedBase; }
    RemoteTextureSource::Neutral
}

/// Exact remote R35 exterior skin textures (`AOBODY3`, `spoilAO`,
/// `Plate_D`, `caliper_detail`, `metal_detail_rim`, etc.): per-skin
/// texture overrides + per-material bind groups built from them.
pub struct RemoteSkin {
    pub textures: HashMap<u32, (wgpu::Texture, wgpu::TextureView)>,
    pub mat_bind_groups: HashMap<u32, wgpu::BindGroup>,
    /// `build_remote_skin` çalıştıysa true: grup yokluğu "henüz hazır değil"
    /// demektir, "düz boya" değil. `has_remote_skin` yalnız buna bakar; yoksa
    /// yarım yüklenmiş kaplama erken kullanılıp yerli çıkartmalar sızar.
    pub built: bool,
    /// Grupların hangi `car_gen` ile kurulduğu. Yerel araç yeniden kurulunca
    /// (`clear_car`/`build_car`) malzeme kimlikleri değişir; `render()` bu
    /// damgayı görüp aynı kaplamayı sessizce yeniler, yoksa yerli gruplar
    /// uzak arabaya sızar.
    pub built_gen: u64,
}

/// lens-stack.js kalite + hız kapısı (CPU tarafı): `performance` kalitede veya
/// durma noktasındaki kamera (`|hız| < 2 m/s`, shader içi `speed < 2.0` erken
/// çıkışın aynısı) bulanıklık geçişini koşmaz — referansta hareketsizken geçiş
/// atıl (sabit) kaldığı için 0 maliyet.
fn motion_blur_active(enabled: bool, speed_mps: f32) -> bool {
    enabled && speed_mps.abs() >= 2.0
}

/// car-model.js L1459-1460 rearDisplay: `enabled = screenOn && (gear < 0 || screenPage == 3)`.
fn rear_display_enabled(screen_on: bool, reverse: bool, screen_page: i32) -> bool {
    screen_on && (reverse || screen_page == 3)
}

/// car-model.js L1461 müzik katmanı: yalnız ekran güçteyken ve arka kamera
/// akışı alttayken değil (`screenOn && !rearDisplay.enabled`).
fn music_overlay_allowed(screen_on: bool, pioneer_active: bool, rear_enabled: bool) -> bool {
    screen_on && pioneer_active && !rear_enabled
}

// Keep culling and the GPU transform binding indexed by the same part slot.
fn car_slot(group: u8) -> usize {    match group {
        1 | 4..=8 => 1,
        2 | 3 => group as usize,
        30..=33 => group as usize - 26,
        41 => 8,
        34..=39 => group as usize - 25,
        _ => 0,
    }
}

pub struct GpuCarMesh {
    // Vertex-space bounds before the part transform. Skinned driver meshes have none.
    local_bounds: Option<(Vec3, Vec3)>,
    pub material_id: u32,
    pub part_group: u8, // 0 = rigid body, 1 = steering wheel
    pub cockpit_hidden: bool, // true = static R35 part (or descendant), skipped in cockpit main-pass
    pub cockpit_ext_hidden: bool, // true = exterior part hidden in cockpit when `opt_mask & 32` (cull)
    pub vertex_buffer: wgpu::Buffer,
    pub index_buffer: wgpu::Buffer,
    pub index_count: u32,
}

struct MirrorTarget {
    color_view: wgpu::TextureView,
    color_tex: wgpu::Texture,
    depth_view: wgpu::TextureView,
    sky_uniform_buf: wgpu::Buffer,
    sky_bind_group: wgpu::BindGroup,
    frame_uniform_buf: wgpu::Buffer,
    frame_bind_group: wgpu::BindGroup,
    local_pos: Vec3,
    pane_normal: Vec3,
    yaw_offset: f32,
    pitch_offset: f32,
    fov_deg: f32,
    aspect: f32,
}

pub struct Renderer {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    msaa_view: wgpu::TextureView,
    depth_view: wgpu::TextureView,
    hdr_resolve_view: wgpu::TextureView,
    bloom_w: u32,
    bloom_h: u32,
    bloom: BloomChain,

    post_bgl: wgpu::BindGroupLayout,
    post_uniform_buf: wgpu::Buffer,
    post_profile: [[f32; 4]; 8],
    post_debug: [f32; 2], // ölçüm: [FXAA açık, FSR açık]
    post_gpu_tone_scale: [f32; 4],
    post_gpu_flags: [f32; 4],
    exposure_input_buf: wgpu::Buffer,
    exposure_state_buf: wgpu::Buffer,
    exposure_bg: [wgpu::BindGroup; 2],
    exposure_screen_pipeline: wgpu::ComputePipeline,
    exposure_cube_pipeline: wgpu::ComputePipeline,
    exposure_update_pipeline: wgpu::ComputePipeline,
    exposure_meter_timer: f32,
    exposure_staging: wgpu::Buffer,
    exposure_debug: std::sync::Arc<std::sync::Mutex<Vec<f32>>>,
    exposure_debug_pending: std::sync::Arc<std::sync::atomic::AtomicBool>,
    prof: crate::gpu_profiler::GpuProfiler,
    /// Hata ayıklama: ana geçişte atlanacak çizim kategorileri (1 harita, 2 gökyüzü, 4 bulut, 8 şeffaf harita, 16 trafik, 32 araç opak, 64 araç cam/gösterge).
    draw_mask: u32,
    /// Deneysel seçenek maskesi (`?opt=`): `FrameUniform.dbg.y` olarak shader'a
    /// taşınır (`opt_mask as f32`, <2^24 tam). `0` iken varsayılan davranış
    /// birebir korunur; bilinen bitler `web/main.js` yorumunda belgelenir.
    opt_mask: u32,
    /// `?dark=` (yerel deney): gece gösterge kümesi görünümü; dünya/kabin ışığına dokunmaz.
    dark_on: bool,
    dark: [f32; 11], // LCD rakam, panel, ortam, gökyüzü, kabin, pozlama, gama, lamba, gövde, emissive, kabin-lamba
    gauge_fill_pos: [[f32; 4]; 2],
    needle_cabin: [[f32; 4]; 8], // ?dark kadran sızma ışığı: ibre uçları kabin uzayında (kare başı)
    needle_seg_model: [[f32; 8]; 4], // ?dark: ibre uçları (model) a.xyz b.xyz wa wb; wb<=0 geçersiz
    dial_pivots: [[f32; 4]; 4], // ibre pivotları (model, w=1 geçerli)
    dial_axes: [[f32; 3]; 4],
    gauge_fill_k: f32,
    pub traffic_stats: (u64, u32),
    /// INDIRECT_FIRST_INSTANCE destekliyse trafik draw'ları önceden kaydedilmiş paketlerle çalışır.
    traffic_indirect: bool,
    traffic_args_buf: wgpu::Buffer,
    traffic_next_slot: u32,
    /// model → (paket, ilk argüman yuvası); paket kaydedildiği batch sayısına bağlıdır.
    traffic_bundles: Vec<Option<(wgpu::RenderBundle, u32)>>,
    traffic_slot_batches: Vec<usize>,
    traffic_exec: Vec<usize>,
    exposure_debug_on: bool,
    exposure_ambient: f32,
    exposure_up_vis: f32,
    lamps2: [f32; 4],
    /// Egzoz alevi saati (`exhaust_flame::FlameClock`): `lib.rs` JS `update()`
    /// süre kuralını ve zarfı (`attack * release`) hesaplayıp `flame_intensity`
    /// olarak geçirir; bu saat yalnız kareler arası yanma yaşını tutar
    /// (0→pozitif kenarında sıfırlanır — zarf tek yanışta yükselip düştüğü için
    /// kalan-süre `> duration + .01` testi burada çalışmaz).
    flame_clock: exhaust_flame::FlameClock,
    /// HKS EVC / arka ekran güç durumu (`vehicle.js` varsayılanı: açık, sayfa 0).
    /// `car-model.js L1452-1460`: arka `power = screenOn`,
    /// `enabled = screenOn && (geri vites || screenPage == 3)`, müzik katmanı
    /// yalnız `screenOn && !rear.enabled` iken. `lib.rs` henüz geçirmediği için
    /// `set_screen_state` ile sürülür (varsayılan açık = mevcut davranış).
    screen_on: bool,
    screen_page: i32,
    /// lens-stack.js `lensQualityGate` (`performance` → kapalı):
    /// `set_motion_blur_enabled` ile sürülür (varsayılan açık = balanced/high).
    motion_blur_enabled: bool,
    weather_fx: [f32; 4],
    rain_pipeline: wgpu::RenderPipeline,
    smoke_pipeline: wgpu::RenderPipeline,
    rain3d_pipeline: wgpu::RenderPipeline,
    rain3d_bg: wgpu::BindGroup,
    rain3d_uniform: wgpu::Buffer,
    rain3d_pos: wgpu::Buffer,
    rain3d_dir: wgpu::Buffer,
    rain3d_scene: wgpu::Texture,
    hdr_resolve_tex: wgpu::Texture,
    rain3d_count: u32,
    carlight_pipeline: wgpu::RenderPipeline,
    carlight_bg: wgpu::BindGroup,
    carlight_uniform: wgpu::Buffer,
    carlight_tex: wgpu::Texture,
    carlight_on: bool,
    lightning_pipeline: wgpu::RenderPipeline,
    lightning_bg: wgpu::BindGroup,
    lightning_uniform: wgpu::Buffer,
    lightning_on: bool,
    road_bgl: wgpu::BindGroupLayout,
    cabin_buf: wgpu::Buffer,
    cabin_grid_buf: wgpu::Buffer,
    cabin_mask_tex: wgpu::Texture,
    cabin_amb_tex: wgpu::Texture,
    cabin_atlas_tex: wgpu::Texture,
    road_bg: wgpu::BindGroup,
    rain_map_tex: wgpu::Texture,
    rain_map_view: wgpu::TextureView,
    rain_map_sampler: wgpu::Sampler,
    road_detail_view: wgpu::TextureView,
    road_origin: [f32; 2],
    road_ready: f32,
    road_rain: f32,
    wp_pipeline: wgpu::RenderPipeline,
    wp_uniform: wgpu::Buffer,
    wp_points: wgpu::Buffer,
    wp_bg: wgpu::BindGroup,
    wp_draw: [Option<(u32, u32)>; 2],
    gf_pipeline: wgpu::RenderPipeline,
    gf_bgl: wgpu::BindGroupLayout,
    gf_uniform: wgpu::Buffer,
    gf_instances: Option<wgpu::Buffer>,
    gf_volume: wgpu::TextureView,
    gf_sampler: wgpu::Sampler,
    gf_bg: Option<wgpu::BindGroup>,
    gf_count: u32,
    gf_on: bool,
    rain3d_size: (u32, u32),
    smoke_buf: wgpu::Buffer,
    smoke_alive: bool,
    splash_pipeline: wgpu::RenderPipeline,
    splash_uniform: wgpu::Buffer,
    splash_instances: wgpu::Buffer,
    splash_bg: wgpu::BindGroup,
    splash_count: u32,
    shadow_depth_view: wgpu::TextureView,
    shadow_uniform_buf: wgpu::Buffer,
    shadow_bg: wgpu::BindGroup,
    shadow_map_pipeline: wgpu::RenderPipeline,
    shadow_traffic_pipeline: wgpu::RenderPipeline,
    car_wet_pipeline: wgpu::ComputePipeline,
    car_wet_uniform_buf: wgpu::Buffer,
    car_wet_bg: wgpu::BindGroup,
    car_wet_tex_read: wgpu::Texture,
    car_wet_tex_write: wgpu::Texture,
    car_wet_timer: f32,
    shadow_frame: u32,
    shadow_vp_cached: Mat4,
    post_down_first_pipeline: wgpu::RenderPipeline,
    post_down_pipeline: wgpu::RenderPipeline,
    post_up_pipeline: wgpu::RenderPipeline,
    post_composite_pipeline: wgpu::RenderPipeline,
    post_motion_blur_pipeline: wgpu::RenderPipeline,
    post_fxaa_pipeline: wgpu::RenderPipeline,
    post_easu_pipeline: wgpu::RenderPipeline,
    post_rcas_pipeline: wgpu::RenderPipeline,
    fsr_easu_view: wgpu::TextureView,
    fsr_rcas_bg: wgpu::BindGroup,
    prev_view_proj: Mat4,
    post_proj: Mat4,
    sslr: SslrChain,
    sslr_detail_bgl: wgpu::BindGroupLayout,
    sslr_detail_bg: wgpu::BindGroup,
    sslr_clock: f32,
    sslr_last_time: f32,
    road_wet: f32,
    road_wet_res: f32,
    road_water_res: f32,
    road_clock: f32,
    road_seeded: bool,
    haze: HazeChain,
    haze_params: [f32; 5], // x yoğunluk, y mesafe katsayısı, wind x/y/z
    haze_size: (u32, u32),
    haze_noise_bgl: wgpu::BindGroupLayout,
    haze_noise_bg: Option<wgpu::BindGroup>,
    haze_noise_sampler: wgpu::Sampler,
    water_sim_pipeline: wgpu::ComputePipeline,
    water_sim_uniform_buf: wgpu::Buffer,
    water_sim_bg: wgpu::BindGroup,
    water_tex_read: wgpu::Texture,
    water_tex_write: wgpu::Texture,
    water_sim_timer: f32,
    water_old_wiper_phase: f32,
    water_active_sec: f32,
    /// 6 panolu gercek cam suyu durum pass'i (glass_water.wgsl, 2048 atlas).
    /// On-cam `windscreen_sim` yolu aynen kalir; bu ikinci sim yan/arka camlar
    /// + iz/final/optik altyapisidir. Gercek damla girdisi
    /// (`glass_rain.rs`: `impact_crossing`/`impact_radius_mm`,
    /// `drop_env_velocity`, `source_gscale`; kaynak `glass-water.js`
    /// `_collectRainImpacts`/`_stepWindscreenDrops`/`_sourceGScale`) saf
    /// matematik olarak port edildi; `WindscreenParticles` CPU simi
    /// `Engine::step_windscreen` ile gercek pane/iz beslemesinde calisir,
    /// damga cizimi (`glass_drops.wgsl` <- `windscreen-drops.js`) tampon
    /// yuklemesiyle bagli (`upload_glass_drops`); silecek dilimleri +
    /// pane ataleti tipli cerceveyle bagli (`set_glass_water_frame` /
    /// `set_glass_trace_blades` / `set_glass_final_blades` ->
    /// `glass_*_uniform` golgesi; `glass_frame_bound`).
    /// `field_push/carry = 0` (damga hatti gercek; JS `prepare()` sonrasi).
    /// Kapi kapali (`GLASS_WATER_LIVE = false`): uydurma emisyon yok,
    /// bagli cerceve yokken dilimler parkta + atalet sifir, dispatch yok.
    glass_water_pipeline: wgpu::ComputePipeline,
    glass_water_uniform_buf: wgpu::Buffer,
    glass_water_bg: wgpu::BindGroup,
    glass_water_tex_read: wgpu::Texture,
    glass_water_tex_write: wgpu::Texture,
    glass_water_timer: f32,
    glass_water_reset: f32,
    glass_water_active_sec: f32,
    /// pfxWindscreen damga cizimi (`windscreen-drops.js` portu, `glass_drops.wgsl`).
    /// 6 instance tampon (`pack()` duzeni: rect/center/axis/radius/data/misc) +
    /// yuklenen instance sayisi. Tampon guncelleme her zaman serbesttir (saf
    /// veri); cizim `GLASS_WATER_LIVE` arkasinda state compute'tan sonra
    /// `glass_water_tex_write` uzerine eklenir.
    glass_drops_pipeline: wgpu::RenderPipeline,
    glass_drops_rect_buf: wgpu::Buffer,
    glass_drops_center_buf: wgpu::Buffer,
    glass_drops_axis_buf: wgpu::Buffer,
    glass_drops_radius_buf: wgpu::Buffer,
    glass_drops_data_buf: wgpu::Buffer,
    glass_drops_misc_buf: wgpu::Buffer,
    glass_drops_count: u32,
    /// Gercek cam tuketici zinciri (kapali kapi arkasinda): iz birikimi
    /// (1024 `Rgba8Unorm` ping-pong), iz bulaniklastirma, final (2048
    /// `Rgba8Unorm` ping-pong, optigin `blurredTraceMap`'i), 256x1 silecek
    /// kiri (`R32Float`, `Engine::step_windscreen` her adimda gercek
    /// `wiperDirt` ciktisini `set_glass_wiper_dirt` ile yukler; sim
    /// calismadan once sifir),
    /// sahne HDR yakalama (cozunmus HDR kopyasi; `glass-refraction.js`
    /// `render` kopyasinin karsiligi) ve 6 girisli pane tablosu
    /// (`glass_consumer.rs` + `Engine.glass_rain_panes`). Tum dispatch
    /// `GLASS_WATER_LIVE` arkasinda; boru hatlari derleme dogrulamasi icin
    /// baslatmada kurulur.
    glass_trace_pipeline: wgpu::ComputePipeline,
    glass_trace_uniform_buf: wgpu::Buffer,
    glass_trace_bg: wgpu::BindGroup,
    glass_trace_tex_read: wgpu::Texture,
    glass_trace_tex_write: wgpu::Texture,
    glass_trace_blur_pipeline: wgpu::ComputePipeline,
    glass_trace_blur_bg: wgpu::BindGroup,
    glass_final_pipeline: wgpu::ComputePipeline,
    glass_final_uniform_buf: wgpu::Buffer,
    glass_final_bg: wgpu::BindGroup,
    glass_final_tex_read: wgpu::Texture,
    glass_final_tex_write: wgpu::Texture,
    glass_wiper_dirt_tex: wgpu::Texture,
    glass_capture_tex: wgpu::Texture,
    glass_capture_view: wgpu::TextureView,
    glass_pane_buf: wgpu::Buffer,
    glass_pane_count: u32,
    /// Gerçek proxy optik çizimi (`glass-refraction.js` `render` karşılığı):
    /// `glass_optics.wgsl` `vs_glass_optics` + `fs_glass_optics` pipeline'ı,
    /// pane çorbası vertex/index tamponları, optik üniformu ve bağ grubu.
    /// Su/iz/final/HDR dokuları mevcut tüketici hedeflerine bağlanır;
    /// `drop_detail` gerçek `drops.dds` yokluğunda 1x1 nötr yer tutucudur
    /// (kapı gerekçesi, `OPTICS_GATE_ITEMS`); ortam küpü `probe_cube`
    /// görünümüdür. Kurulum derleme doğrulaması içindir; çizim + HDR
    /// yakalama kopyası `GLASS_WATER_LIVE` arkasında kalır.
    glass_optics_pipeline: wgpu::RenderPipeline,
    glass_optics_bgl: wgpu::BindGroupLayout,
    glass_optics_uniform_buf: wgpu::Buffer,
    glass_optics_bg: wgpu::BindGroup,
    glass_optics_pos_buf: wgpu::Buffer,
    glass_optics_nrm_buf: wgpu::Buffer,
    glass_optics_uv_buf: wgpu::Buffer,
    glass_optics_rect_buf: wgpu::Buffer,
    glass_optics_pane_buf: wgpu::Buffer,
    glass_optics_idx_buf: wgpu::Buffer,
    glass_optics_count: u32,
    /// Optik ornekleyiciler (ayri): `s_clamp` su/iz/final/sahne/ortam icin
    /// (`ClampToEdge`, referans render hedef varsayilani; su/iz/sahne okumalari
    /// shader icinde rect/piksel kelepcelidir), `s_repeat` yalniz damla detayi
    /// icin (`RepeatWrapping`, `rainUV*physical*detail_scale` 16+ karo tasmalidir).
    /// Tek ortak `Repeat` sampler iz/sahne kenar taplarini komsu panoya/kopar,
    /// detayda tekrari kapatmak karo dokuyu bozar; bu yuzden ikiye ayrildi.
    glass_optics_sampler_clamp: wgpu::Sampler,
    glass_optics_sampler_repeat: wgpu::Sampler,
    /// Mip zinciri blit hatti (`glass_mip.wgsl`): su/iz/final LOD okumalari
    /// (3.5/4.5) icin `GLASS_WATER_LIVE` arkasinda calisir. Kaynak bag + sampler
    /// ortak; renk hedefi formati ayri oldugu icin iki pipeline
    /// (float: su `Rgba16Float`, unorm: iz/final `Rgba8Unorm`).
    glass_mip_bgl: wgpu::BindGroupLayout,
    glass_mip_float_pipeline: wgpu::RenderPipeline,
    glass_mip_unorm_pipeline: wgpu::RenderPipeline,
    glass_drop_detail_view: wgpu::TextureView,
    /// Gerçek `drops.dds` detayı yüklendi mi (`set_glass_drop_detail` ile
    /// `upload_mipped` zinciri kurulduysa `true`). Kapı gerekçesi buradan okunur.
    glass_drop_detail_real: bool,
    glass_trace_timer: f32,
    glass_trace_reset: f32,
    /// Gerçek çerçeve gölgesi (`Engine::step_windscreen` → tipli arayüz):
    /// `set_glass_water_frame` / `set_glass_trace_blades` /
    /// `set_glass_final_blades` burayı yazar + üniform tamponuna işler.
    /// Kapı kapalıyken dispatch çalışmaz ama tampon/gölge gerçektir
    /// (parkta/sıfır varsayımı yok). `glass_frame_bound` = en az bir kez
    /// sonlu gerçek çerçeve yazıldı (optik kapı girdisi `blade/accel`).
    glass_water_uniform: GlassWaterUniform,
    glass_trace_uniform: GlassTraceUniform,
    glass_final_uniform: GlassFinalUniform,
    glass_frame_bound: bool,

    sky_pipeline: wgpu::RenderPipeline,
    sky_bgl: wgpu::BindGroupLayout,
    sky_sampler: wgpu::Sampler,
    cloud_sampler: wgpu::Sampler,
    sky_stars: [f32; 4],
    sky_clouds: CloudUniform,
    sky_star_view: wgpu::TextureView,
    sky_nebula_view: wgpu::TextureView,
    sky_moon_view: wgpu::TextureView,
    sky_cloud_noise_view: wgpu::TextureView,
    sky_pipeline_1x: wgpu::RenderPipeline,
    sky_uniform_buf: wgpu::Buffer,
    sky_bind_group: wgpu::BindGroup,

    /// (4x MSAA, çift yüzlü, katman sırası 0..=3, mod 0 opak / 1 alpha-to-coverage / 2 karışımlı)
    map_pipelines: HashMap<(bool, bool, u8, u8), wgpu::RenderPipeline>,
    frame_uniform_buf: wgpu::Buffer,
    frame_bind_group: wgpu::BindGroup,

    car_solid: [wgpu::RenderPipeline; 2],
    car_solid_bias: [wgpu::RenderPipeline; 2],
    car_lit: [[wgpu::RenderPipeline; 2]; 2],
    car_lit_bias: [[wgpu::RenderPipeline; 2]; 2],
    car_pipeline_opaque: wgpu::RenderPipeline,
    car_pipeline_double: wgpu::RenderPipeline,
    car_pipeline_opaque_bias: wgpu::RenderPipeline,
    car_pipeline_double_bias: wgpu::RenderPipeline,
    car_pipeline_opaque_1x: wgpu::RenderPipeline,
    car_pipeline_double_1x: wgpu::RenderPipeline,
    car_pipeline_glass: wgpu::RenderPipeline,
    car_pipeline_glass_front: wgpu::RenderPipeline,
    car_pipeline_glass_bias: wgpu::RenderPipeline,
    car_pipeline_glass_front_bias: wgpu::RenderPipeline,
    pioneer_music_active: bool,
    car_mat_bgl: wgpu::BindGroupLayout,
    car_xform_buf_body: wgpu::Buffer,
    car_xform_bg_body: wgpu::BindGroup,
    car_xform_buf_steer: wgpu::Buffer,
    car_xform_bg_steer: wgpu::BindGroup,
    car_xform_buf_rpm: wgpu::Buffer,
    car_xform_bg_rpm: wgpu::BindGroup,
    car_xform_buf_speed: wgpu::Buffer,
    car_xform_bg_speed: wgpu::BindGroup,
    car_xform_buf_fuel: wgpu::Buffer,
    car_xform_bg_fuel: wgpu::BindGroup,
    car_xform_buf_water: wgpu::Buffer,
    car_xform_bg_water: wgpu::BindGroup,
    car_xform_paddles: [(wgpu::Buffer, wgpu::BindGroup); 3],
    car_xform_wipers: [(wgpu::Buffer, wgpu::BindGroup); 2],
    car_xform_wheels: [(wgpu::Buffer, wgpu::BindGroup); 4],
    car_textures: HashMap<u32, (wgpu::Texture, wgpu::TextureView, u32, u32)>,
    // Original GLB texels for IDs replaced by the selected local skin.
    car_base_textures: HashMap<u32, (wgpu::Texture, wgpu::TextureView, u32, u32)>,
    car_local_override_tex_ids: HashSet<u32>,
    // Referanstaki CanvasTexture + LinearFilter (mip yok, anisotropi yok) okumaları: canlı sayaç yazıları ve Pioneer ekranı
    display_tex_ids: HashSet<u32>,
    // direksiyon LED halo'ları (webgpu/wheel-lights.js): (led, malzeme, vertex buffer, vertex sayısı)
    halo_meshes: Vec<(usize, u32, wgpu::Buffer, u32)>,
    halo_pipeline: wgpu::RenderPipeline,
    needle_halo_pipeline: wgpu::RenderPipeline,
    clouds_v2: CloudsV2,
    halo_depth_bg: wgpu::BindGroup,
    display_sampler: wgpu::Sampler,
    car_materials: HashMap<u32, GpuCarMaterial>,
    car_meshes: Vec<GpuCarMesh>,
    /// Pass 5: `part_group == 0` (rijit gövde) opak `car` çizimleri için
    /// önceden kaydedilmiş paketler — [kokpit-dışı, kokpit] (ayrı
    /// `cockpit_hidden` eleme). Hepsi `car_xform_bg_body` + `frame_bind_group`
    /// kullanır; tampon içerikleri `queue.write_buffer` ile güncellendiği için
    /// paket, içerik yerine kaynağı tutar. `car_gen` değişince (`clear_car` /
    /// `add_car_mesh` / `add_car_material`) ya da `draw_mask & 8192` pipeline
    /// seçimini değiştirince geçersizdir; o durumda doğrudan döngüye dönülür.
    /// Kırpma (`outside()`) paket içinde yapılamaz: frustum-dışı gövde
    /// parçaları yine çizilir ama tamamen kırpılır (piksel sonucu aynı).
    car_static_bundles: [Option<wgpu::RenderBundle>; 2],
    car_static_draws: [u32; 2],
    car_static_gen: [u64; 2],
    car_depth_pipelines: [wgpu::RenderPipeline; 2],
    car_depth_bundles: [Option<wgpu::RenderBundle>; 2],
    car_depth_draws: [u32; 2],
    car_depth_gen: [u64; 2],
    car_gen: u64,
    /// Multiplayer uzak R35 dış görünümü (en fazla 11 uzak oyuncu, aynı R35 mesh/doku tamponlarını paylaşır).
    /// Her slotta 5 xform tamponu: [body, wheel_lf, wheel_rf, wheel_lr, wheel_rr].
    remote_car_xforms: Vec<[(wgpu::Buffer, wgpu::BindGroup); 5]>,
    remote_car_bundles: Vec<Option<wgpu::RenderBundle>>,
    remote_car_draws: Vec<u32>,
    remote_car_gen: Vec<u64>,
    remote_car_mats: Vec<RemoteCarRender>,
    remote_car_bundle_skin: Vec<Option<String>>,
    remote_skins: HashMap<String, RemoteSkin>,
    /// Her uzak malzeme için yerel skin'den bağımsız temel doku / nötr yedek grupları.
    remote_fallback_mat_bgs: HashMap<u32, wgpu::BindGroup>,
    remote_hl_pos: [f32; 4],
    remote_hl_dir: [f32; 4],

    driver_pipeline: wgpu::RenderPipeline,
    driver_joints_buf: wgpu::Buffer,
    driver_xform_bg: wgpu::BindGroup,
    driver_meshes: Vec<GpuCarMesh>,

    traffic_pipeline_4x: wgpu::RenderPipeline,
    traffic_pipeline_1x: wgpu::RenderPipeline,
    traffic_mat_bgl: wgpu::BindGroupLayout,
    traffic_instance_buf: wgpu::Buffer,
    traffic_models: Vec<GpuTrafficModel>,

    mirrors: Vec<MirrorTarget>,
    mirror_timers: [f32; 3],
    pub(crate) mirror_bounds: [Option<(Vec3, Vec3)>; 3],
    mirror_visible: [bool; 3],
    mirror_cursor: usize,
    probe_cube: wgpu::Texture,
    probe_filter: wgpu::ComputePipeline,
    probe_filter_groups: Vec<wgpu::BindGroup>,
    probe_timer: f32,
    probe_face: usize,
    probe_anchor: Vec3,
    probe_anchor_native: Vec3,
    probe_primed: u32,
    /// Son prefilter girdileri: tam tur bitse bile prefilter yalnız çapa
    /// >0.5 m hareket ettiyse, aydınlatma/pozlama/hava değiştiyse ya da ilk
    /// turda koşar; aksi halde önceki mip'ler yeniden kullanılır.
    probe_prefilter_done: bool,
    probe_prefilter_anchor: Vec3,
    probe_prefilter_day: DayLighting,
    probe_prefilter_weather: [f32; 4],
    probe_prefilter_exposure: [f32; 2],
    pub mirror_frames: [u32; 3],

    mat_bind_group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    mirror_sampler: wgpu::Sampler,
    white_view: wgpu::TextureView,
    /// 1x1 şeffaf siyah (alfa 0): AOBODY3'siz uzak gövde için yedek doku.
    /// `mix(uzak_boya, doku, 0)` = düz uzak boyası; yerli çıkartma sızmaz.
    transparent_view: wgpu::TextureView,

    textures: HashMap<(String, bool), wgpu::TextureView>,
    material_aliases: Vec<u32>,
    material_defs: HashMap<u32, ManifestMaterial>,
    material_uses: HashMap<u32, usize>,
    materials: HashMap<u32, GpuMaterial>,
    default_material: GpuMaterial,

    pub tiles: HashMap<String, GpuRenderTile>,
    pub last_draw_calls: u32,
    pub last_visible_tiles: u32,
    pub has_bc_compression: bool,
}

impl Renderer {
    #[cfg(target_arch = "wasm32")]
    pub async fn new(canvas: web_sys::HtmlCanvasElement, internal_w: u32, internal_h: u32, grid_meta: &[i32], grid_data: &[f32]) -> Result<Self, String> {
        let (internal_w, internal_h) = (internal_w.clamp(640, 7680), internal_h.clamp(360, 4320));
        let width = canvas.width().max(1);
        let height = canvas.height().max(1);

        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::BROWSER_WEBGPU,
            ..Default::default()
        });
        let surface = instance
            .create_surface(wgpu::SurfaceTarget::Canvas(canvas))
            .map_err(|e| format!("create_surface: {e}"))?;

        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
            })
            .await
            .ok_or("No WebGPU adapter found")?;

        let has_bc_compression = adapter.features().contains(wgpu::Features::TEXTURE_COMPRESSION_BC);
        let mut required_features = wgpu::Features::empty();
        let has_timestamps = adapter.features().contains(wgpu::Features::TIMESTAMP_QUERY);
        if has_timestamps {
            required_features |= wgpu::Features::TIMESTAMP_QUERY;
        }
        let has_indirect_first = adapter.features().contains(wgpu::Features::INDIRECT_FIRST_INSTANCE);
        if has_indirect_first {
            required_features |= wgpu::Features::INDIRECT_FIRST_INSTANCE;
        }
        if has_bc_compression {
            required_features |= wgpu::Features::TEXTURE_COMPRESSION_BC;
        }

        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("shutoko-rs-device"),
                    required_features,
                    required_limits: adapter.limits(),
                    memory_hints: wgpu::MemoryHints::Performance,
                },
                None,
            )
            .await
            .map_err(|e| format!("request_device: {e}"))?;

        let prof = crate::gpu_profiler::GpuProfiler::new(&device, &queue, has_timestamps);
        let traffic_args_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("traffic-indirect-args"), size: TRAFFIC_ARG_SLOTS as u64 * 20,
            usage: wgpu::BufferUsages::INDIRECT | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false,
        });
        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| f.is_srgb())
            .unwrap_or(caps.formats[0]);

        // WebGPU canvases expose a base UNORM format. Present through its
        // sRGB view so the attachment encodes the final linear RGB once.
        let present_format = format.add_srgb_suffix();
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width,
            height,
            present_mode: wgpu::PresentMode::AutoNoVsync,
            alpha_mode: caps.alpha_modes[0],
            view_formats: if present_format != format { vec![present_format] } else { vec![] },
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);

        let (msaa_view, depth_view, hdr_resolve_view, bloom_w, bloom_h, hdr_resolve_tex) =
            create_attachments(&device, internal_w, internal_h);

        // Sky pipeline
        let sky_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sky.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/sky.wgsl").into()),
        });
        let sky_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sky-bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 4,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 5,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 6,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let sky_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("sky-sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let cloud_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("cloud-sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let sky_black = device
            .create_texture_with_data(
                &queue,
                &wgpu::TextureDescriptor {
                    label: Some("sky-black"),
                    size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
                wgpu::util::TextureDataOrder::LayerMajor,
                &[0, 0, 0, 255],
            )
            .create_view(&Default::default());
        let sky_uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("sky-uniform"),
            contents: bytemuck::bytes_of(&SkyUniform {
                inv_view_proj: Mat4::IDENTITY.to_cols_array_2d(),
                camera_pos: [0.0; 4],
                stars: [0.0; 4],
                day: DayLighting::default(),
                clouds: CloudUniform::default(),
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let sky_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sky-bg"),
            layout: &sky_bgl,
            entries: &sky_entries(&sky_uniform_buf, &sky_black, &sky_black, &sky_black, &sky_sampler, &sky_black, &cloud_sampler),
        });
        let sky_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sky-pl"),
            bind_group_layouts: &[&sky_bgl],
            push_constant_ranges: &[],
        });
        let make_sky_pipeline = |samples: u32, label: &str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&sky_pl),
                vertex: wgpu::VertexState {
                    module: &sky_shader,
                    entry_point: Some("vs_main"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &sky_shader,
                    entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: HDR_FORMAT,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: false,
                    depth_compare: wgpu::CompareFunction::LessEqual,
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: samples,
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                multiview: None,
                cache: None,
            })
        };
        let sky_pipeline = make_sky_pipeline(MSAA_SAMPLES, "sky-4x");
        let sky_pipeline_1x = make_sky_pipeline(1, "sky-1x");

        // Shared frame + lights bind group layout
        let frame_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("frame-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::Cube,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 6,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 7,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 8,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 9,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 10,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 11,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D3,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 12,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 13,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D3,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let mat_bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mat-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 6,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });

        let frame_uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("frame-uniform"),
            contents: bytemuck::bytes_of(&FrameUniform {
                view_proj: Mat4::IDENTITY.to_cols_array_2d(),
                camera_pos: [0.0; 4],
                native_pos: [0.0; 4],
                headlight_pos: [0.0; 4],
                headlight_dir: [0.0, 0.0, -1.0, 0.00055],
                car_lamps: [0.0; 4],
                sun_dir: [0.0; 4],
                sun_color: [0.0; 4],
                car_lamps2: [0.0; 4],
                car_lamps3: [0.0; 4],
                car_discs: [0.0; 4],
                hemi_sky: [0.0; 4],
                hemi_ground: [0.0; 4],
                moon_dir: [0.0; 4],
                moon_rgb: [0.0; 4],
                sun_rgb: [0.0; 4],
                fog: [0.0; 4],
                sky_top: [0.0; 4],
                sky_bottom: [0.0; 4],
                sky_pollution: [0.0; 4],
                weather: [0.0; 4],
                shadow_view_proj: Mat4::IDENTITY.to_cols_array_2d(),
                road: [0.0; 4],
                road_origin: [0.0; 4],
                flame_anim: [0.0; 4],
                remote_hl_pos: [0.0; 4],
                remote_hl_dir: [0.0, 0.0, -1.0, 0.6],
                dbg: [0.0; 4],
                dark2: [1.0, 1.0, 1.0, 0.0],
                dark3: [1.0; 4],
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let light_storage_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("world-light-grid-meta"),
            contents: bytemuck::cast_slice(grid_meta),
            usage: wgpu::BufferUsages::STORAGE,
        });
        let light_grid_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("world-light-pages"),
            contents: bytemuck::cast_slice(grid_data),
            usage: wgpu::BufferUsages::STORAGE,
        });
        let probe_cube = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("reflection-probe-cube"),
            size: wgpu::Extent3d { width: PROBE_SIZE, height: PROBE_SIZE, depth_or_array_layers: 6 },
            mip_level_count: PROBE_MIP_COUNT,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: HDR_FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::STORAGE_BINDING,
            view_formats: &[],
        });
        let probe_cube_view = probe_cube.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::Cube),
            ..Default::default()
        });
        let probe_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("reflection-probe-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let probe_filter_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("reflection-probe-filter"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/reflection_probe.wgsl").into()),
        });
        let probe_filter = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("reflection-probe-filter"),
            layout: None,
            module: &probe_filter_shader,
            entry_point: Some("filter_probe"),
            compilation_options: Default::default(),
            cache: None,
        });
        let probe_base_view = probe_cube.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::Cube),
            mip_level_count: Some(1),
            ..Default::default()
        });
        let probe_filter_layout = probe_filter.get_bind_group_layout(0);
        let probe_filter_groups = (1..PROBE_MIP_COUNT)
            .map(|level| {
                let output = probe_cube.create_view(&wgpu::TextureViewDescriptor {
                    dimension: Some(wgpu::TextureViewDimension::D2Array),
                    base_mip_level: level,
                    mip_level_count: Some(1),
                    ..Default::default()
                });
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("reflection-probe-filter-mip"),
                    layout: &probe_filter_layout,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&probe_base_view) },
                        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&probe_sampler) },
                        wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&output) },
                    ],
                })
            })
            .collect();
        // pfxWindscreen 2D ping-pong compute simulation (512x512 RGBA16F, 30 Hz when raining)
        let water_tex_read = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("windscreen-water-read"),
            size: wgpu::Extent3d { width: 512, height: 512, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: HDR_FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let water_tex_write = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("windscreen-water-write"),
            size: wgpu::Extent3d { width: 512, height: 512, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: HDR_FORMAT,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let water_read_view = water_tex_read.create_view(&Default::default());
        let water_write_view = water_tex_write.create_view(&Default::default());
        let water_sim_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("windscreen_sim.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/windscreen_sim.wgsl").into()),
        });
        let water_sim_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("water-sim-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: HDR_FORMAT,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let water_sim_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("water-sim-pl"),
            bind_group_layouts: &[&water_sim_bgl],
            push_constant_ranges: &[],
        });
        let water_sim_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("water-sim-compute"),
            layout: Some(&water_sim_pl),
            module: &water_sim_shader,
            entry_point: Some("step_water"),
            compilation_options: Default::default(),
            cache: None,
        });
        let water_sim_uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("water-sim-u"),
            contents: bytemuck::bytes_of(&WaterSimUniform {
                dt_rain_wet_reset: [0.0; 4],
                blades: [0.0; 4],
                accel: [0.0; 4],
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let water_sim_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("water-sim-bg"),
            layout: &water_sim_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&water_read_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&water_write_view) },
                wgpu::BindGroupEntry { binding: 2, resource: water_sim_uniform_buf.as_entire_binding() },
            ],
        });
        // 6 panolu gercek cam suyu durum simülasyonu (2048 atlas, RGBA16F).
        // Kaynak ölçü/semantik: glass-water-shaders.js WATER_SIZE/WATER_RECTS +
        // glass-water.js GlassWater.update (30 Hz kadans, waterReset, waterFading,
        // parked blade, paneAccel). Iz/final/optik ve damga girdisi kapsam disi.
        // Mip: her iki hedefte tam zincir (JS `generateMipmaps: true` x2, 12 seviye).
        // Ornekleme gorunumleri tam zincirlidir (iz LOD 3.5 `write`i okur);
        // depolama/render gorunumleri mip 0 ile sinirlidir (tek seviye yazar).
        let glass_water_tex_read = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("glass-water-read"),
            size: wgpu::Extent3d { width: GLASS_WATER_SIZE, height: GLASS_WATER_SIZE, depth_or_array_layers: 1 },
            mip_level_count: GLASS_WATER_MIP_COUNT,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: HDR_FORMAT,
            // TEXTURE_BINDING (iz LOD + optik seviye-0) + COPY_DST (ping-pong) +
            // RENDER_ATTACHMENT (mip blit hedefi, tum seviyeler).
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let glass_water_tex_write = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("glass-water-write"),
            size: wgpu::Extent3d { width: GLASS_WATER_SIZE, height: GLASS_WATER_SIZE, depth_or_array_layers: 1 },
            mip_level_count: GLASS_WATER_MIP_COUNT,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: HDR_FORMAT,
            // STORAGE (state compute, mip 0) + RENDER_ATTACHMENT (pfx damga cizimi
            // `glass_drops.wgsl` state sonrasi `write`e ekler + mip blit hedefi) +
            // TEXTURE_BINDING (iz hatti `write`i LOD 3.5 ile ornekler) +
            // COPY_SRC (ping-pong kopya).
            usage: wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        // Ornekleme: tam zincir (LOD 3.5 calisir). Depolama/render: mip 0.
        let glass_water_read_view = glass_water_tex_read.create_view(&Default::default());
        let glass_water_write_sample_view = glass_water_tex_write.create_view(&Default::default());
        let glass_water_write_view = glass_water_tex_write.create_view(&wgpu::TextureViewDescriptor {
            base_mip_level: 0,
            mip_level_count: Some(1),
            ..Default::default()
        });
        let glass_water_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("glass_water.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/glass_water.wgsl").into()),
        });
        let glass_water_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("glass-water-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: HDR_FORMAT,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let glass_water_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("glass-water-pl"),
            bind_group_layouts: &[&glass_water_bgl],
            push_constant_ranges: &[],
        });
        let glass_water_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("glass-water-compute"),
            layout: Some(&glass_water_pl),
            module: &glass_water_shader,
            entry_point: Some("step_glass_water"),
            compilation_options: Default::default(),
            cache: None,
        });
        let glass_water_uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("glass-water-u"),
            contents: bytemuck::bytes_of(&GlassWaterUniform {
                // dt=0, field_push=1, carry=1 (parcacik hatti yokken JS ilk degeri),
                // fading=0, fade_normal=.05/30, fade_fast=.4/30, reset=1, wipers=0.
                header: [0.0, 1.0, 1.0, 0.0, 0.05 / 30.0, 0.4 / 30.0, 1.0, 0.0],
                blades: [GLASS_PARKED_BLADE; 3],
                old_blades: [GLASS_PARKED_BLADE; 3],
                pane_accel: [[0.0; 4]; 6],
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let glass_water_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glass-water-bg"),
            layout: &glass_water_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&glass_water_read_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&glass_water_write_view) },
                wgpu::BindGroupEntry { binding: 2, resource: glass_water_uniform_buf.as_entire_binding() },
            ],
        });
        // Gercek cam tuketici zinciri (kapali kapi arkasinda): iz / bulanik
        // iz / final + silecek kiri + sahne yakalama + pane tablosu.
        // Kaynak: `glass-water.js` hedef/duzen (TRACE 1024, FINAL 2048,
        // `Rgba8Unorm`, kir 256x1 `R32Float`, `NearestFilter`) +
        // `glass-refraction.js` `render` sahne kopyasi. Boru hatlari derleme
        // dogrulamasi icin kurulur; dispatch `GLASS_WATER_LIVE` arkasinda.
        // Henuz bagli degil (kapali kalma gerekceleri): parcacik simi +
        // damga cizimi (baska paket), mip zinciri uretimi (LOD 3.5/4.5
        // kelepcelenir), gercek `wiperDirt`/dilim/atalet girdileri (asagida
        // parkta/sifir), proxy optik cizimi (nitelikli geometri yok).
        let glass_consumer_sampler_lin = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("glass-consumer-lin"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let glass_consumer_sampler_nearest = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("glass-consumer-nearest"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        // Tuketici hedefleri: `trace_read` tam zincir (11 seviye, final LOD 4.5),
        // `trace_write` tek mip (referans `LinearFilter`, uretimsiz),
        // final her iki hedefte tam zincir (12 seviye, JS `generateMipmaps: true`).
        // Ornekleme gorunumleri tam zincir; depolama/render gorunumleri mip 0.
        let mk_consumer_target = |label: &str, size: u32, mips: u32| device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d { width: size, height: size, depth_or_array_layers: 1 },
            mip_level_count: mips,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let glass_trace_tex_read = mk_consumer_target("glass-trace-read", GLASS_TRACE_SIZE, GLASS_TRACE_MIP_COUNT);
        let glass_trace_tex_write = mk_consumer_target("glass-trace-write", GLASS_TRACE_SIZE, 1);
        let glass_final_tex_read = mk_consumer_target("glass-final-read", GLASS_FINAL_SIZE, GLASS_FINAL_MIP_COUNT);
        let glass_final_tex_write = mk_consumer_target("glass-final-write", GLASS_FINAL_SIZE, GLASS_FINAL_MIP_COUNT);
        let glass_trace_read_view = glass_trace_tex_read.create_view(&Default::default());
        let glass_trace_read_store_view = glass_trace_tex_read.create_view(&wgpu::TextureViewDescriptor {
            base_mip_level: 0,
            mip_level_count: Some(1),
            ..Default::default()
        });
        let glass_trace_write_view = glass_trace_tex_write.create_view(&Default::default());
        let glass_final_read_view = glass_final_tex_read.create_view(&Default::default());
        let glass_final_write_view = glass_final_tex_write.create_view(&wgpu::TextureViewDescriptor {
            base_mip_level: 0,
            mip_level_count: Some(1),
            ..Default::default()
        });
        // Silecek kiri: `WindscreenParticles` ciktisi `set_glass_wiper_dirt`
        // ile gerceklenir; sim calismadan once sifir (kirsiz) baslar,
        // Nearest orneklemeli `R32Float`.
        let glass_wiper_dirt_tex = device.create_texture_with_data(
            &queue,
            &wgpu::TextureDescriptor {
                label: Some("glass-wiper-dirt"),
                size: wgpu::Extent3d { width: 256, height: 1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::R32Float,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &vec![0u8; 256 * 4],
        );
        let glass_wiper_dirt_view = glass_wiper_dirt_tex.create_view(&Default::default());
        // Sahne HDR yakalama: cozunmus HDR kopyasi (ic render boyutu).
        // Kaynak: `glass-refraction.js` `capture` (`HalfFloat`, derinliksiz).
        let glass_capture_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("glass-capture"),
            size: wgpu::Extent3d { width: internal_w, height: internal_h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: HDR_FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let glass_capture_view = glass_capture_tex.create_view(&Default::default());
        // Pane tablosu: 6 giris (`glass_consumer.rs`), once etkisiz;
        // `upload_glass_panes` gercek cercevelerle doldurur.
        let glass_pane_init: [GlassPaneEntry; 6] = crate::glass_consumer::default_table();
        let glass_pane_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("glass-pane-table"),
            contents: bytemuck::cast_slice(&glass_pane_init),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let glass_trace_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("glass_trace.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/glass_trace.wgsl").into()),
        });
        let glass_trace_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("glass-trace-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::NonFiltering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 6,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 7,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let glass_trace_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("glass-trace-pl"),
            bind_group_layouts: &[&glass_trace_bgl],
            push_constant_ranges: &[],
        });
        let glass_trace_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("glass-trace-compute"),
            layout: Some(&glass_trace_pl),
            module: &glass_trace_shader,
            entry_point: Some("step_glass_trace"),
            compilation_options: Default::default(),
            cache: None,
        });
        let glass_trace_uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("glass-trace-u"),
            contents: bytemuck::bytes_of(&crate::glass_consumer::trace_uniform_default()),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        // Iz okur: onceki iz + su cifti (ornekleme: tam zincirli `write`
        // LOD 3.5 + `read` seviye-0; depolama: mip 0 `write`) + kir; yazar:
        // iz ciftinin yaz yuzu (mip 0).
        let glass_trace_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glass-trace-bg"),
            layout: &glass_trace_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&glass_trace_read_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&glass_water_write_sample_view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&glass_water_read_view) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&glass_wiper_dirt_view) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::Sampler(&glass_consumer_sampler_lin) },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::Sampler(&glass_consumer_sampler_nearest) },
                wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(&glass_trace_write_view) },
                wgpu::BindGroupEntry { binding: 7, resource: glass_trace_uniform_buf.as_entire_binding() },
            ],
        });
        let glass_trace_blur_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("glass_trace_blur.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/glass_trace_blur.wgsl").into()),
        });
        let glass_trace_blur_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("glass-trace-blur-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
            ],
        });
        let glass_trace_blur_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("glass-trace-blur-pl"),
            bind_group_layouts: &[&glass_trace_blur_bgl],
            push_constant_ranges: &[],
        });
        let glass_trace_blur_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("glass-trace-blur-compute"),
            layout: Some(&glass_trace_blur_pl),
            module: &glass_trace_blur_shader,
            entry_point: Some("step_glass_trace_blur"),
            compilation_options: Default::default(),
            cache: None,
        });
        let glass_trace_blur_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glass-trace-blur-bg"),
            layout: &glass_trace_blur_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&glass_trace_write_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&glass_trace_read_store_view) },
            ],
        });
        let glass_final_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("glass_trace_final.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/glass_trace_final.wgsl").into()),
        });
        let glass_final_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("glass-final-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let glass_final_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("glass-final-pl"),
            bind_group_layouts: &[&glass_final_bgl],
            push_constant_ranges: &[],
        });
        let glass_final_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("glass-final-compute"),
            layout: Some(&glass_final_pl),
            module: &glass_final_shader,
            entry_point: Some("step_glass_trace_final"),
            compilation_options: Default::default(),
            cache: None,
        });
        let glass_final_uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("glass-final-u"),
            contents: bytemuck::bytes_of(&crate::glass_consumer::final_uniform_default()),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let glass_final_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glass-final-bg"),
            layout: &glass_final_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&glass_trace_read_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&glass_final_read_view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&glass_final_write_view) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&glass_consumer_sampler_lin) },
                wgpu::BindGroupEntry { binding: 4, resource: glass_final_uniform_buf.as_entire_binding() },
            ],
        });
        // Gerçek proxy optik çizimi (`glass-refraction.js` `render` + `glMaterials`
        // karşılığı): `glass_optics.wgsl` `vs_glass_optics`/`fs_glass_optics`.
        // Su/iz/final/HDR dokuları mevcut tüketici hedeflerine bağlanır
        // (water=su atlası read, trace=iz read, blurred=final read —
        // `glass-refraction.js` waterMap/traceMap/blurredTraceTexture sırası;
        // `glass_trace_final.wgsl` başka ajandadır, şeması değişirse bağ
        // yeniden kurulur). `drop_detail` gerçek `drops.dds` yokluğunda 1x1
        // nötr yer tutucudur (a=0 maske → detaysız; kapı gerekçesi).
        // Ortam küpü `probe_cube` görünümüdür. Pipeline derleme doğrulaması
        // için kurulur; çizim + HDR yakalama kopyası `GLASS_WATER_LIVE`
        // arkasında kalır. Blend: standart şeffaf (SrcAlpha/OneMinusSrcAlpha);
        // derinlik testi açık, yazma kapalı, polygonOffset -2 (JS ile aynı).
        let glass_optics_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("glass_optics.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/glass_optics.wgsl").into()),
        });
        let glass_optics_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("glass-optics-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 3, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 4, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 5, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::Cube, multisampled: false }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 6, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
                wgpu::BindGroupLayoutEntry { binding: 7, visibility: wgpu::ShaderStages::VERTEX_FRAGMENT, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
                // Yalniz damla detayi (`drop_detail`) tekrarli orneklenir.
                wgpu::BindGroupLayoutEntry { binding: 8, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
            ],
        });
        let glass_optics_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("glass-optics-pl"),
            bind_group_layouts: &[&glass_optics_bgl],
            push_constant_ranges: &[],
        });
        let glass_optics_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("glass-optics"),
            layout: Some(&glass_optics_pl),
            vertex: wgpu::VertexState {
                module: &glass_optics_shader,
                entry_point: Some("vs_glass_optics"),
                buffers: &[
                    wgpu::VertexBufferLayout { array_stride: 12, step_mode: wgpu::VertexStepMode::Vertex, attributes: &[wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 }] },
                    wgpu::VertexBufferLayout { array_stride: 12, step_mode: wgpu::VertexStepMode::Vertex, attributes: &[wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 1 }] },
                    wgpu::VertexBufferLayout { array_stride: 8, step_mode: wgpu::VertexStepMode::Vertex, attributes: &[wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 0, shader_location: 2 }] },
                    wgpu::VertexBufferLayout { array_stride: 16, step_mode: wgpu::VertexStepMode::Vertex, attributes: &[wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 0, shader_location: 3 }] },
                    wgpu::VertexBufferLayout { array_stride: 16, step_mode: wgpu::VertexStepMode::Vertex, attributes: &[wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 0, shader_location: 4 }] },
                ],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &glass_optics_shader,
                entry_point: Some("fs_glass_optics"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: HDR_FORMAT,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, front_face: wgpu::FrontFace::Ccw, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: false,
                depth_compare: wgpu::CompareFunction::LessEqual,
                stencil: Default::default(),
                bias: wgpu::DepthBiasState { constant: -2, slope_scale: -2.0, clamp: 0.0 },
            }),
            multisample: wgpu::MultisampleState { count: 1, mask: !0, alpha_to_coverage_enabled: false },
            multiview: None,
            cache: None,
        });
        let glass_optics_uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("glass-optics-u"),
            contents: bytemuck::bytes_of(&crate::glass_consumer::optics_uniform_default()),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        // 1x1 nötr damla detayı: a=0 (maske yok → detay kapalı), rg=0.5 (düz
        // normal). Gerçek `drops.dds`/`drops-detail.png` yüklenene kadar yer
        // tutucu; kapı gerekçelerinden biridir.
        let glass_drop_detail_tex = device.create_texture_with_data(
            &queue,
            &wgpu::TextureDescriptor {
                label: Some("glass-drop-detail-placeholder"),
                size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &[128, 128, 0, 0],
        );
        let glass_drop_detail_view = glass_drop_detail_tex.create_view(&Default::default());
        // Optik ornekleyiciler (ayri baglar):
        // - `s_clamp`: su/iz/final/sahne/ortam. Referans render hedefleri
        //   `ClampToEdge` varsayilanidir (`glass-water.js` hedeflerinde sargı
        //   ayari yok; `glass-refraction.js` capture ayni). Su okumalari shader
        //   icinde rect'e, sahne okumalari piksele kelepcelidir; iz/final atlas
        //   ici tam texel orneklenir. Ortak `Repeat` burada pano derzinden komsu
        //   panoya ve sahne kenarindan karsiya tasirirdi.
        // - `s_repeat`: yalniz damla detayi. Referans `glass-refraction.js`:
        //   `RepeatWrapping` + `LinearMipmapLinear` (`generateMipmaps: true`);
        //   detay UV'si (`rainUV*physical*detail_scale`, ~16 karo/m) pano disina
        //   tasmak zorundadir, `Clamp` karoyu bozar.
        let glass_optics_sampler_clamp = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("glass-optics-clamp"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let glass_optics_sampler_repeat = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("glass-optics-repeat"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let glass_optics_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glass-optics-bg"),
            layout: &glass_optics_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&glass_water_read_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&glass_trace_read_view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&glass_final_read_view) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&glass_drop_detail_view) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&glass_capture_view) },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(&probe_cube_view) },
                wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::Sampler(&glass_optics_sampler_clamp) },
                wgpu::BindGroupEntry { binding: 7, resource: glass_optics_uniform_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 8, resource: wgpu::BindingResource::Sampler(&glass_optics_sampler_repeat) },
            ],
        });
        // Mip zinciri blit hatti (`glass_mip.wgsl`): su/iz/final LOD okumalari
        // (3.5/4.5) icin. Kaynak bag duzeni ortak (seviye gorunumu + linear
        // sampler); renk hedefi formati ayri oldugu icin iki pipeline kurulur
        // (su `Rgba16Float`, iz/final `Rgba8Unorm`). Derleme dogrulamasi icin
        // kurulur; dispatch `GLASS_WATER_LIVE` arkasinda calisir.
        let glass_mip_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("glass_mip.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/glass_mip.wgsl").into()),
        });
        let glass_mip_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("glass-mip-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let glass_mip_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("glass-mip-pl"),
            bind_group_layouts: &[&glass_mip_bgl],
            push_constant_ranges: &[],
        });
        let make_mip_pipeline = |format: wgpu::TextureFormat, label: &str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&glass_mip_pl),
                vertex: wgpu::VertexState {
                    module: &glass_mip_shader,
                    entry_point: Some("vs_mip"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &glass_mip_shader,
                    entry_point: Some("fs_mip"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            })
        };
        let glass_mip_float_pipeline = make_mip_pipeline(HDR_FORMAT, "glass-mip-float");
        let glass_mip_unorm_pipeline =
            make_mip_pipeline(wgpu::TextureFormat::Rgba8Unorm, "glass-mip-unorm");
        // Proxy pane çorbası tamponları (boş başlar; `upload_glass_proxy` doldurur).
        // 6 pane, gerçek R35 ön camı ~binlerce üçgen; 65536 köşe payı (~2.6 MB).
        const GLASS_OPTICS_MAX_VERTS: u64 = 65536;
        let mk_optics_buf = |label: &str, bytes: u64| device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: bytes,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let glass_optics_pos_buf = mk_optics_buf("glass-optics-pos", GLASS_OPTICS_MAX_VERTS * 12);
        let glass_optics_nrm_buf = mk_optics_buf("glass-optics-nrm", GLASS_OPTICS_MAX_VERTS * 12);
        let glass_optics_uv_buf = mk_optics_buf("glass-optics-uv", GLASS_OPTICS_MAX_VERTS * 8);
        let glass_optics_rect_buf = mk_optics_buf("glass-optics-rect", GLASS_OPTICS_MAX_VERTS * 16);
        let glass_optics_pane_buf = mk_optics_buf("glass-optics-pane", GLASS_OPTICS_MAX_VERTS * 16);
        let glass_optics_idx_buf = mk_optics_buf("glass-optics-idx", GLASS_OPTICS_MAX_VERTS * 4);
        // pfxWindscreen damga cizimi (`windscreen-drops.js` -> `glass_drops.wgsl`).
        // 6 instance tampon `pack()` duzeninde; cizim kapali kapi arkasinda
        // state compute'tan sonra `glass_water_tex_write` uzerine eklenir.
        // Blend JS ile birebir: src ONE / dst ONE_MINUS_SRC_ALPHA (premultiplied).
        let glass_drops_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("glass_drops.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/glass_drops.wgsl").into()),
        });
        let glass_drops_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("glass-drops-pl"),
            bind_group_layouts: &[],
            push_constant_ranges: &[],
        });
        let glass_drops_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("glass-drops"),
            layout: Some(&glass_drops_pl),
            vertex: wgpu::VertexState {
                module: &glass_drops_shader,
                entry_point: Some("vs_main"),
                buffers: &[
                    wgpu::VertexBufferLayout { array_stride: 16, step_mode: wgpu::VertexStepMode::Instance, attributes: &[wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 0, shader_location: 0 }] },
                    wgpu::VertexBufferLayout { array_stride: 8, step_mode: wgpu::VertexStepMode::Instance, attributes: &[wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 0, shader_location: 1 }] },
                    wgpu::VertexBufferLayout { array_stride: 8, step_mode: wgpu::VertexStepMode::Instance, attributes: &[wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 0, shader_location: 2 }] },
                    wgpu::VertexBufferLayout { array_stride: 8, step_mode: wgpu::VertexStepMode::Instance, attributes: &[wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 0, shader_location: 3 }] },
                    wgpu::VertexBufferLayout { array_stride: 16, step_mode: wgpu::VertexStepMode::Instance, attributes: &[wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 0, shader_location: 4 }] },
                    wgpu::VertexBufferLayout { array_stride: 16, step_mode: wgpu::VertexStepMode::Instance, attributes: &[wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 0, shader_location: 5 }] },
                ],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &glass_drops_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: HDR_FORMAT,
                    blend: Some(wgpu::BlendState {
                        color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add },
                        alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add },
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
            depth_stencil: None,
            multisample: wgpu::MultisampleState { count: 1, mask: !0, alpha_to_coverage_enabled: false },
            multiview: None,
            cache: None,
        });
        let mk_drops_buf = |label: &str, bytes: u64| device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: bytes,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let glass_drops_rect_buf = mk_drops_buf("glass-drops-rect", (GLASS_DROPS_MAX_INSTANCES * 16) as u64);
        let glass_drops_center_buf = mk_drops_buf("glass-drops-center", (GLASS_DROPS_MAX_INSTANCES * 8) as u64);
        let glass_drops_axis_buf = mk_drops_buf("glass-drops-axis", (GLASS_DROPS_MAX_INSTANCES * 8) as u64);
        let glass_drops_radius_buf = mk_drops_buf("glass-drops-radius", (GLASS_DROPS_MAX_INSTANCES * 8) as u64);
        let glass_drops_data_buf = mk_drops_buf("glass-drops-data", (GLASS_DROPS_MAX_INSTANCES * 16) as u64);
        let glass_drops_misc_buf = mk_drops_buf("glass-drops-misc", (GLASS_DROPS_MAX_INSTANCES * 16) as u64);
        // 512x512 Headlight SpotLight Shadow Map (scene.js:645)
        let shadow_depth_view = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("headlight-shadow-512"),
                size: wgpu::Extent3d { width: 512, height: 512, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Depth32Float,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("shadow-cmp-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        let shadow_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("shadow.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/shadow.wgsl").into()),
        });
        let shadow_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shadow-bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let shadow_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("shadow-pl"),
            bind_group_layouts: &[&shadow_bgl],
            push_constant_ranges: &[],
        });
        let shadow_uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("shadow-u"),
            contents: bytemuck::bytes_of(&ShadowUniform {
                view_proj: Mat4::IDENTITY.to_cols_array_2d(),
                native_pos: [0.0; 4],
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let shadow_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("shadow-bg"),
            layout: &shadow_bgl,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: shadow_uniform_buf.as_entire_binding() }],
        });
        let shadow_map_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("shadow-map"),
            layout: Some(&shadow_pl),
            vertex: wgpu::VertexState {
                module: &shadow_shader,
                entry_point: Some("vs_map"),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: 48,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 }],
                }],
                compilation_options: Default::default(),
            },
            fragment: None,
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: Some(wgpu::Face::Back),
                front_face: wgpu::FrontFace::Ccw,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: Default::default(),
                bias: wgpu::DepthBiasState { constant: 2, slope_scale: 1.5, clamp: 0.0 },
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        let shadow_traffic_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("shadow-traffic"),
            layout: Some(&shadow_pl),
            vertex: wgpu::VertexState {
                module: &shadow_shader,
                entry_point: Some("vs_traffic"),
                buffers: &[
                    wgpu::VertexBufferLayout {
                        array_stride: 32,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &[wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 }],
                    },
                    wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<TrafficInstance>() as u64,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &[
                            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 0, shader_location: 3 },
                            wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 16, shader_location: 4 },
                        ],
                    },
                ],
                compilation_options: Default::default(),
            },
            fragment: None,
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: Some(wgpu::Face::Back),
                front_face: wgpu::FrontFace::Ccw,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: Default::default(),
                bias: wgpu::DepthBiasState { constant: 2, slope_scale: 1.5, clamp: 0.0 },
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        // 256x256 CarWetness top-down footprint compute map (car-wetness.js)
        let car_wet_tex_read = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("car-wet-read"),
            size: wgpu::Extent3d { width: 256, height: 256, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let car_wet_tex_write = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("car-wet-write"),
            size: wgpu::Extent3d { width: 256, height: 256, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let car_wet_read_view = car_wet_tex_read.create_view(&Default::default());
        let car_wet_write_view = car_wet_tex_write.create_view(&Default::default());
        let car_wet_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("car_wetness.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/car_wetness.wgsl").into()),
        });
        let car_wet_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("car-wet-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let car_wet_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("car-wet-pl"),
            bind_group_layouts: &[&car_wet_bgl],
            push_constant_ranges: &[],
        });
        let car_wet_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("car-wet-compute"),
            layout: Some(&car_wet_pl),
            module: &car_wet_shader,
            entry_point: Some("step_car_wetness"),
            compilation_options: Default::default(),
            cache: None,
        });
        let car_wet_uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("car-wet-u"),
            contents: bytemuck::bytes_of(&CarWetUniform { params: [0.0; 4] }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let car_wet_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("car-wet-bg"),
            layout: &car_wet_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&car_wet_read_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&car_wet_write_view) },
                wgpu::BindGroupEntry { binding: 2, resource: car_wet_uniform_buf.as_entire_binding() },
            ],
        });
        // cabin-lighting.js kaynakları: araç yüklenene kadar cam sayısı 0 (görünürlük 1, ortam 1)
        let cabin_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("cabin-uniform"),
            contents: bytemuck::bytes_of(&CabinUniform {
                world_to_cabin: Mat4::IDENTITY.to_cols_array_2d(),
                amb_min: [0.0; 4],
                amb_size: [1.0; 4],
                params: [0.0; 4],
                planes: [[0.0; 4]; 18],
            rects: [[1.0, 1.0, 0.0, 0.0]; 6],
                fill: [[0.0; 4]; 17],
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let cabin_mask_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("cabin-window-masks"),
            size: wgpu::Extent3d { width: 64, height: 64, depth_or_array_layers: 6 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let cabin_amb_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("cabin-ambient"),
            size: wgpu::Extent3d { width: 12, height: 10, depth_or_array_layers: 16 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let cabin_mask_view = cabin_mask_tex.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() });
        let cabin_amb_view = cabin_amb_tex.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D3), ..Default::default() });
        // Kabin ızgarası: CPU pişmiş lamba kayıtları + oklüzyonlar (tek storage tampon).
        let cabin_grid_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("cabin-grid"),
            size: (crate::cabin_grid::BUF_VEC4S * 16) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // 3D `R8Unorm` kabin atlası: 18 dilim × (8 × 6 × 12) = 8 × 6 × 216.
        let cabin_atlas_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("cabin-atlas"),
            size: wgpu::Extent3d { width: 8, height: 6, depth_or_array_layers: 216 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let cabin_atlas_view = cabin_atlas_tex.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D3), ..Default::default() });
        let frame_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("frame-bg"),
            layout: &frame_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: frame_uniform_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: light_storage_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: light_grid_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&probe_cube_view) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::Sampler(&probe_sampler) },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(&water_read_view) },
                wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(&shadow_depth_view) },
                wgpu::BindGroupEntry { binding: 7, resource: wgpu::BindingResource::Sampler(&shadow_sampler) },
                wgpu::BindGroupEntry { binding: 8, resource: wgpu::BindingResource::TextureView(&car_wet_read_view) },
                wgpu::BindGroupEntry { binding: 9, resource: cabin_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 10, resource: wgpu::BindingResource::TextureView(&cabin_mask_view) },
                wgpu::BindGroupEntry { binding: 11, resource: wgpu::BindingResource::TextureView(&cabin_amb_view) },
                wgpu::BindGroupEntry { binding: 12, resource: cabin_grid_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 13, resource: wgpu::BindingResource::TextureView(&cabin_atlas_view) },
            ],
        });

        // Map pipelines
        let map_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("map.wgsl"),
            source: wgpu::ShaderSource::Wgsl(concat!(include_str!("shaders/map.wgsl"), "\n", include_str!("shaders/world_lights.wgsl")).into()),
        });
        // road-water.js / materials.js roadWaterNodes: pişirilmiş yağmur haritası (512², RGBA8) + puddles.dds detayı
        let road_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("road-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 3, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
            ],
        });
        let rain_map_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("rain-map"),
            size: wgpu::Extent3d { width: 512, height: 512, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &rain_map_tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            &crate::rain_puddles::RainPuddles::neutral_bytes(),
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(512 * 4), rows_per_image: Some(512) },
            wgpu::Extent3d { width: 512, height: 512, depth_or_array_layers: 1 },
        );
        let rain_map_view = rain_map_tex.create_view(&Default::default());
        let rain_map_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("rain-map-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        // road-water.js: puddles.dds yüklenene kadar 1×1 [127,127,127,255]
        let road_detail_view = {
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("road-detail-gray"),
                size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: &tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                &[127, 127, 127, 255],
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4), rows_per_image: Some(1) },
                wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
            );
            tex.create_view(&Default::default())
        };
        let road_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("road-bg"),
            layout: &road_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&rain_map_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&rain_map_sampler) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&road_detail_view) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&cloud_sampler) },
            ],
        });
        let map_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("map-pl"),
            bind_group_layouts: &[&frame_bgl, &mat_bind_group_layout, &road_bgl],
            push_constant_ranges: &[],
        });
        let map_vertex_layout = wgpu::VertexBufferLayout {
            array_stride: 48,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 12, shader_location: 1 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 24, shader_location: 2 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 32, shader_location: 3 },
            ],
        };
        let make_map_pipeline = |cull_mode: Option<wgpu::Face>, samples: u32, rank: u8, mode: u8, label: &str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&map_pl),
                vertex: wgpu::VertexState {
                    module: &map_shader,
                    entry_point: Some("vs_main"),
                    buffers: &[map_vertex_layout.clone()],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &map_shader,
                    entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: HDR_FORMAT,
                        blend: if mode == 2 { Some(wgpu::BlendState::ALPHA_BLENDING) } else { None },
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants: &HashMap::from([
                            ("MAP_MODE".to_string(), if mode == 1 && samples == 1 { 3.0 } else { mode as f64 }),
                            // 1x ayna/prob hatları ucuz yolu izler (map.wgsl `override MAP_CHEAP`);
                            // 4x ana geçiş tam kalitede kalır. Bilinmeyen adlar yoksayılır, bu yüzden
                            // wgsl tarafı inmeden de derlenir.
                            ("MAP_CHEAP".to_string(), if samples == 1 { 1.0 } else { 0.0 }),
                        ]),
                        ..Default::default()
                    },
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    cull_mode,
                    front_face: wgpu::FrontFace::Ccw,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: true,
                    // Three.js varsayılanı LessEqualDepth (aynı derinlikte sonra çizilen kazanır).
                    depth_compare: wgpu::CompareFunction::LessEqual,
                    stencil: Default::default(),
                    // Three.js polygonOffset: factor = -rank, units = -2*rank (src/map-layers.js).
                    bias: wgpu::DepthBiasState { constant: -2 * rank as i32, slope_scale: -(rank as f32), clamp: 0.0 },
                }),
                multisample: wgpu::MultisampleState {
                    count: samples,
                    mask: !0,
                    alpha_to_coverage_enabled: mode == 1 && samples > 1,
                },
                multiview: None,
                cache: None,
            })
        };
        let mut map_pipelines = HashMap::new();
        for four in [true, false] {
            let samples = if four { MSAA_SAMPLES } else { 1 };
            for double in [false, true] {
                let cull = if double { None } else { Some(wgpu::Face::Back) };
                for rank in 0..=3u8 {
                    for mode in [0u8, 1, 4] {
                        // 1x aynalarda alpha-to-coverage yok: mod 1 orada eşikli discard'a (shader modu 3) düşer.
                        map_pipelines.insert((four, double, rank, mode), make_map_pipeline(cull, samples, rank, mode, "map"));
                    }
                    map_pipelines.insert((four, double, rank, 2), make_map_pipeline(cull, samples, rank, 2, "map-blend"));
                }
            }
        }

        // Car pipelines (R35)
        let car_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("car.wgsl"),
            source: wgpu::ShaderSource::Wgsl(concat!(include_str!("shaders/car.wgsl"), "\n", include_str!("shaders/cabin_visibility.wgsl"), "\n", include_str!("shaders/world_lights.wgsl")).into()),
        });
        let car_mat_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("car-mat-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let car_xform_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("car-xform-bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let car_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("car-pl"),
            bind_group_layouts: &[&frame_bgl, &car_mat_bgl, &car_xform_bgl],
            push_constant_ranges: &[],
        });
        let car_vertex_layout = wgpu::VertexBufferLayout {
            array_stride: 32, // pos(12) + nrm(12) + uv(8)
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 12, shader_location: 1 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 24, shader_location: 2 },
            ],
        };
        let car_variant = |solid: bool, receiver: Option<bool>, cull_mode: Option<wgpu::Face>, blend: Option<wgpu::BlendState>, depth_write: bool, samples: u32, bias: wgpu::DepthBiasState, label: &str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&car_pl),
                vertex: wgpu::VertexState {
                    module: &car_shader,
                    entry_point: Some("vs_main"),
                    buffers: &[car_vertex_layout.clone()],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &car_shader,
                    entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: HDR_FORMAT,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants: &HashMap::from([
                            ("SOLID_CAR".to_string(), solid as u8 as f64),
                            ("LIT_SURFACE".to_string(), receiver.is_some() as u8 as f64),
                            ("CABIN_RECEIVER".to_string(), receiver.unwrap_or(false) as u8 as f64),
                        ]),
                        ..Default::default()
                    },
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    cull_mode,
                    front_face: wgpu::FrontFace::Ccw,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: depth_write,
                    depth_compare: wgpu::CompareFunction::LessEqual,
                    stencil: Default::default(),
                    bias,
                }),
                multisample: wgpu::MultisampleState {
                    count: samples,
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                multiview: None,
                cache: None,
            })
        };
        let no_bias = wgpu::DepthBiasState::default();
        // car-model.js L518-520: /^(decal_|vehiclelights_int_lit)/ polygonOffsetFactor = -2, polygonOffsetUnits = -2
        let decal_bias = wgpu::DepthBiasState { constant: -2, slope_scale: -2.0, clamp: 0.0 };
        let car_solid = [Some(wgpu::Face::Back), None].map(|cull|
            car_variant(true, None, cull, None, true, MSAA_SAMPLES, no_bias, "car-solid"));
        let car_solid_bias = [Some(wgpu::Face::Back), None].map(|cull|
            car_variant(true, None, cull, None, true, MSAA_SAMPLES, decal_bias, "car-solid-bias"));
        let car_lit = [false, true].map(|receiver| {
            [Some(wgpu::Face::Back), None].map(|cull| {
                car_variant(true, Some(receiver), cull, None, true, MSAA_SAMPLES, no_bias,
                    if receiver { "car-lit-cabin" } else { "car-lit-exterior" })
            })
        });
        let car_lit_bias = [false, true].map(|receiver| {
            [Some(wgpu::Face::Back), None].map(|cull| {
                car_variant(true, Some(receiver), cull, None, true, MSAA_SAMPLES, decal_bias,
                    if receiver { "car-lit-cabin-bias" } else { "car-lit-exterior-bias" })
            })
        });
        let make_car_pipeline = |cull, blend, write, samples, bias, label|
            car_variant(false, None, cull, blend, write, samples, bias, label);
        let car_pipeline_opaque = make_car_pipeline(Some(wgpu::Face::Back), None, true, MSAA_SAMPLES, no_bias, "car-opaque");
        let car_pipeline_double = make_car_pipeline(None, None, true, MSAA_SAMPLES, no_bias, "car-double");
        let car_pipeline_opaque_bias = make_car_pipeline(Some(wgpu::Face::Back), None, true, MSAA_SAMPLES, decal_bias, "car-opaque-bias");
        let car_pipeline_double_bias = make_car_pipeline(None, None, true, MSAA_SAMPLES, decal_bias, "car-double-bias");
        let car_pipeline_opaque_1x = make_car_pipeline(Some(wgpu::Face::Back), None, true, 1, no_bias, "car-opaque-1x");
        let car_pipeline_double_1x = make_car_pipeline(None, None, true, 1, no_bias, "car-double-1x");
        let car_pipeline_glass = make_car_pipeline(None, Some(wgpu::BlendState::ALPHA_BLENDING), false, MSAA_SAMPLES, no_bias, "car-glass");
        let car_pipeline_glass_front = make_car_pipeline(
            Some(wgpu::Face::Back), Some(wgpu::BlendState::ALPHA_BLENDING), false, MSAA_SAMPLES, no_bias, "car-glass-front",
        );
        let car_pipeline_glass_bias = make_car_pipeline(None, Some(wgpu::BlendState::ALPHA_BLENDING), false, MSAA_SAMPLES, decal_bias, "car-glass-bias");
        let car_pipeline_glass_front_bias = make_car_pipeline(
            Some(wgpu::Face::Back), Some(wgpu::BlendState::ALPHA_BLENDING), false, MSAA_SAMPLES, decal_bias, "car-glass-front-bias",
        );
        // Cockpit car depth prepass (`opt_mask & 16`): color writes off,
        // depth-only `fs_depth`; main-pass opaque draws then pass Early-Z
        // equality (`LessEqual` above) with identical behavior when off.
        let car_depth_pipelines: [wgpu::RenderPipeline; 2] = [Some(wgpu::Face::Back), None].map(|cull| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("car-depth"),
                layout: Some(&car_pl),
                vertex: wgpu::VertexState {
                    module: &car_shader,
                    entry_point: Some("vs_main"),
                    buffers: &[car_vertex_layout.clone()],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &car_shader,
                    entry_point: Some("fs_depth"),
                    targets: &[Some(wgpu::ColorTargetState { format: HDR_FORMAT, blend: None, write_mask: wgpu::ColorWrites::empty() })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    cull_mode: cull,
                    front_face: wgpu::FrontFace::Ccw,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: true,
                    depth_compare: wgpu::CompareFunction::Less,
                    stencil: Default::default(),
                    bias: no_bias,
                }),
                multisample: wgpu::MultisampleState {
                    count: MSAA_SAMPLES,
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                multiview: None,
                cache: None,
            })
        });

        let make_xform_slot = |label: &str| {
            let buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents: bytemuck::bytes_of(&local_car_xform(Mat4::IDENTITY)),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            });
            let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: &car_xform_bgl,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: buf.as_entire_binding() }],
            });
            (buf, bg)
        };
        let (car_xform_buf_body, car_xform_bg_body) = make_xform_slot("car-xform-body");
        let (car_xform_buf_steer, car_xform_bg_steer) = make_xform_slot("car-xform-steer");
        let (car_xform_buf_rpm, car_xform_bg_rpm) = make_xform_slot("car-xform-rpm");
        let (car_xform_buf_speed, car_xform_bg_speed) = make_xform_slot("car-xform-speed");
        let (car_xform_buf_fuel, car_xform_bg_fuel) = make_xform_slot("car-xform-fuel");
        let (car_xform_buf_water, car_xform_bg_water) = make_xform_slot("car-xform-water");
        let car_xform_paddles = [make_xform_slot("car-shift-up"), make_xform_slot("car-shift-down"), make_xform_slot("car-gear-selector")];
        let car_xform_wipers = [make_xform_slot("car-wiper-left"), make_xform_slot("car-wiper-right")];
        let car_xform_wheels = [
            make_xform_slot("car-wheel-lf"),
            make_xform_slot("car-wheel-rf"),
            make_xform_slot("car-wheel-lr"),
            make_xform_slot("car-wheel-rr"),
        ];
        const MAX_REMOTE_CARS: usize = 11;
        let remote_car_xforms: Vec<[(wgpu::Buffer, wgpu::BindGroup); 5]> = (0..MAX_REMOTE_CARS)
            .map(|i| {
                [
                    make_xform_slot(&format!("remote-car-xform-{i}-body")),
                    make_xform_slot(&format!("remote-car-xform-{i}-wlf")),
                    make_xform_slot(&format!("remote-car-xform-{i}-wrf")),
                    make_xform_slot(&format!("remote-car-xform-{i}-wlr")),
                    make_xform_slot(&format!("remote-car-xform-{i}-wrr")),
                ]
            })
            .collect();

        let halo_depth_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("halo-depth-bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Depth,
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: true,
                },
                count: None,
            }],
        });
        let halo_depth_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("halo-depth-bg"),
            layout: &halo_depth_bgl,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&depth_view) }],
        });
        let halo_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("wheel_halo.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/wheel_halo.wgsl").into()),
        });
        let halo_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("halo-pl"),
            bind_group_layouts: &[&frame_bgl, &car_mat_bgl, &car_xform_bgl, &halo_depth_bgl],
            push_constant_ranges: &[],
        });
        let halo_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("wheel-halo"),
            layout: Some(&halo_pl),
            vertex: wgpu::VertexState {
                module: &halo_shader,
                entry_point: Some("vs_main"),
                buffers: &[car_vertex_layout.clone()],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &halo_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: HDR_FORMAT,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: Some(wgpu::Face::Back), ..Default::default() },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        let needle_halo_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("needle_halo.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/needle_halo.wgsl").into()),
        });
        let needle_halo_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("needle-halo-pl"),
            bind_group_layouts: &[&frame_bgl, &car_xform_bgl],
            push_constant_ranges: &[],
        });
        let needle_halo_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("needle-halo"),
            layout: Some(&needle_halo_pl),
            vertex: wgpu::VertexState {
                module: &needle_halo_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &needle_halo_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: HDR_FORMAT,
                    blend: Some(wgpu::BlendState {
                        color: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::One,
                            dst_factor: wgpu::BlendFactor::One,
                            operation: wgpu::BlendOperation::Add,
                        },
                        alpha: wgpu::BlendComponent::OVER,
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: false,
                depth_compare: wgpu::CompareFunction::LessEqual,
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState { count: MSAA_SAMPLES, ..Default::default() },
            multiview: None,
            cache: None,
        });

        let clouds_v2 = {
            let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("clouds_v2.wgsl"),
                source: wgpu::ShaderSource::Wgsl(include_str!("shaders/clouds_v2.wgsl").into()),
            });
            let tex_entry = |binding: u32, dim: wgpu::TextureViewDimension| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: dim, multisampled: false },
                count: None,
            };
            let samp_entry = |binding: u32| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            };
            let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("clouds-v2-bgl"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                        count: None,
                    },
                    tex_entry(1, wgpu::TextureViewDimension::D2),
                    samp_entry(2),
                    tex_entry(3, wgpu::TextureViewDimension::D3),
                    samp_entry(4),
                ],
            });
            let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("clouds-v2-pl"),
                bind_group_layouts: &[&frame_bgl, &bgl],
                push_constant_ranges: &[],
            });
            let attrs = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4, 5 => Float32x4, 6 => Float32x4, 7 => Float32x4];
            let make_clouds_pipeline = |samples: u32, label: &str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pl),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    buffers: &[wgpu::VertexBufferLayout {
                        array_stride: CLOUDS_V2_FLOATS * 4,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &attrs,
                    }],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState { format: HDR_FORMAT, blend: Some(wgpu::BlendState::ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: false,
                    depth_compare: wgpu::CompareFunction::LessEqual,
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState { count: samples, mask: !0, alpha_to_coverage_enabled: false },
                multiview: None,
                cache: None,
            })
            };
            let mk_sampler = |repeat: bool| {
                let mode = if repeat { wgpu::AddressMode::Repeat } else { wgpu::AddressMode::ClampToEdge };
                device.create_sampler(&wgpu::SamplerDescriptor {
                    address_mode_u: mode, address_mode_v: mode, address_mode_w: mode,
                    mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear,
                    mipmap_filter: wgpu::FilterMode::Nearest,
                    ..Default::default()
                })
            };
            CloudsV2 {
                pipeline: make_clouds_pipeline(MSAA_SAMPLES, "clouds-v2"),
                pipeline_1x: make_clouds_pipeline(1, "clouds-v2-1x"),
                bgl,
                uniform_buf: device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("clouds-v2-uniform"), size: 160, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false,
                }),
                instance_buf: device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("clouds-v2-instances"), size: CLOUDS_V2_MAX * CLOUDS_V2_FLOATS * 4, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false,
                }),
                sampler_atlas: mk_sampler(false),
                sampler_noise: mk_sampler(true),
                bind_group: None,
                count: 0,
            }
        };

        // 3D Airborne Rain Streaks pipeline (rain.wgsl, 2600 instanced quads when rain > 0.01)
        let rain_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rain.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/rain.wgsl").into()),
        });
        let rain_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("rain-pl"),
            bind_group_layouts: &[&frame_bgl],
            push_constant_ranges: &[],
        });
        let rain_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("rain-streaks-4x"),
            layout: Some(&rain_pl),
            vertex: wgpu::VertexState {
                module: &rain_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &rain_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: HDR_FORMAT,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: false,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: MSAA_SAMPLES,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview: None,
            cache: None,
        });

        let smoke_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("smoke.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/smoke.wgsl").into()),
        });
        let smoke_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("tire-smoke-4x"),
            layout: Some(&rain_pl),
            vertex: wgpu::VertexState {
                module: &smoke_shader,
                entry_point: Some("vs_main"),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: 16,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &[wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 }],
                }],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &smoke_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: HDR_FORMAT,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: false,
                depth_compare: wgpu::CompareFunction::LessEqual,
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState { count: MSAA_SAMPLES, mask: !0, alpha_to_coverage_enabled: false },
            multiview: None,
            cache: None,
        });
        let smoke_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("tire-smoke-instances"),
            size: 120 * 16,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        // rain3d.js: sahne kopyası + derinlik okuyan damla dörtgenleri (yalnız yağmurda çalışır)
        let rain3d_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rain3d.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/rain3d.wgsl").into()),
        });
        let rain3d_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("rain3d-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Depth, view_dimension: wgpu::TextureViewDimension::D2, multisampled: true },
                    count: None,
                },
            ],
        });
        let rain3d_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("rain3d-pl"),
            bind_group_layouts: &[&rain3d_bgl],
            push_constant_ranges: &[],
        });
        let rain3d_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("rain3d"),
            layout: Some(&rain3d_pl),
            vertex: wgpu::VertexState {
                module: &rain3d_shader,
                entry_point: Some("vs_main"),
                buffers: &[
                    wgpu::VertexBufferLayout { array_stride: 16, step_mode: wgpu::VertexStepMode::Instance, attributes: &[wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 0, shader_location: 0 }] },
                    wgpu::VertexBufferLayout { array_stride: 16, step_mode: wgpu::VertexStepMode::Instance, attributes: &[wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 0, shader_location: 1 }] },
                ],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &rain3d_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState { format: HDR_FORMAT, blend: Some(wgpu::BlendState::ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        let rain3d_uniform = device.create_buffer(&wgpu::BufferDescriptor { label: Some("rain3d-u"), size: 48 * 4, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let rain3d_pos = device.create_buffer(&wgpu::BufferDescriptor { label: Some("rain3d-pos"), size: 1024 * 16, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let rain3d_dir = device.create_buffer(&wgpu::BufferDescriptor { label: Some("rain3d-dir"), size: 1024 * 16, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let rain3d_scene = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("rain3d-scene"),
            size: wgpu::Extent3d { width: internal_w, height: internal_h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: HDR_FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let rain3d_scene_view = rain3d_scene.create_view(&Default::default());
        let rain3d_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rain3d-bg"),
            layout: &rain3d_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: rain3d_uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&rain3d_scene_view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&depth_view) },
            ],
        });

        // Skinned driver pipeline (4-bone GPU skinning, 64 joint matrices)
        let driver_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("driver.wgsl"),
            source: wgpu::ShaderSource::Wgsl(concat!(include_str!("shaders/driver.wgsl"), "\n", include_str!("shaders/cabin_visibility.wgsl"), "\n", include_str!("shaders/world_lights.wgsl")).into()),
        });
        let driver_xform_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("driver-xform-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let driver_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("driver-pl"),
            bind_group_layouts: &[&frame_bgl, &car_mat_bgl, &driver_xform_bgl],
            push_constant_ranges: &[],
        });
        let driver_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("driver-pipeline"),
            layout: Some(&driver_pl),
            vertex: wgpu::VertexState {
                module: &driver_shader,
                entry_point: Some("vs_main"),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: 56, // pos3(12) + nrm3(12) + uv2(8) + joints4u16(8) + weights4f32(16)
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 },
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 12, shader_location: 1 },
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 24, shader_location: 2 },
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Uint16x4, offset: 32, shader_location: 3 },
                        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 40, shader_location: 4 },
                    ],
                }],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &driver_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: HDR_FORMAT,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                cull_mode: None,
                front_face: wgpu::FrontFace::Ccw,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: MSAA_SAMPLES,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview: None,
            cache: None,
        });
        let splash_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("splash.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/splash.wgsl").into()),
        });
        let splash_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("splash-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::VERTEX, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::VERTEX, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: true }, has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let splash_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("splash-pl"), bind_group_layouts: &[&splash_bgl], push_constant_ranges: &[] });
        let splash_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("rain-splashes-4x"),
            layout: Some(&splash_pl),
            vertex: wgpu::VertexState { module: &splash_shader, entry_point: Some("vs_main"), buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &splash_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState { format: HDR_FORMAT, blend: Some(wgpu::BlendState::ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState { format: wgpu::TextureFormat::Depth32Float, depth_write_enabled: false, depth_compare: wgpu::CompareFunction::LessEqual, stencil: Default::default(), bias: Default::default() }),
            multisample: wgpu::MultisampleState { count: MSAA_SAMPLES, mask: !0, alpha_to_coverage_enabled: false },
            multiview: None,
            cache: None,
        });
        let splash_uniform = device.create_buffer(&wgpu::BufferDescriptor { label: Some("splash-u"), size: 80, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let splash_instances = device.create_buffer(&wgpu::BufferDescriptor { label: Some("splash-instances"), size: (crate::rain_splashes::CAPACITY * 32) as u64, usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let splash_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("splash-bg"),
            layout: &splash_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: splash_uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: splash_instances.as_entire_binding() },
            ],
        });
        let init_joints = [Mat4::IDENTITY.to_cols_array_2d(); 64];
        let driver_joints_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("driver-joints"),
            contents: bytemuck::cast_slice(&init_joints),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let driver_xform_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("driver-xform-bg"),
            layout: &driver_xform_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: car_xform_buf_body.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: driver_joints_buf.as_entire_binding() },
            ],
        });

        // Instanced traffic pipelines (4x MSAA main + 1x mirrors)
        let traffic_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("traffic.wgsl"),
            source: wgpu::ShaderSource::Wgsl(concat!(include_str!("shaders/traffic.wgsl"), "\n", include_str!("shaders/world_lights.wgsl")).into()),
        });
        let traffic_mat_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("traffic-mat-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let traffic_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("traffic-pl"),
            bind_group_layouts: &[&frame_bgl, &traffic_mat_bgl],
            push_constant_ranges: &[],
        });
        let traffic_inst_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<TrafficInstance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 0, shader_location: 3 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 16, shader_location: 4 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 32, shader_location: 5 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 48, shader_location: 6 },
                wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 64, shader_location: 7 },
            ],
        };
        let make_traffic_pipeline = |samples: u32, label: &str, prepassed: bool, cheap: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&traffic_pl),
                vertex: wgpu::VertexState {
                    module: &traffic_shader,
                    entry_point: Some("vs_main"),
                    buffers: &[car_vertex_layout.clone(), traffic_inst_layout.clone()],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &traffic_shader,
                    entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: HDR_FORMAT,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants: &HashMap::from([(
                            "TRAFFIC_CHEAP".to_string(),
                            if cheap { 1.0 } else { 0.0 },
                        )]),
                        ..Default::default()
                    },
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    cull_mode: None,
                    front_face: wgpu::FrontFace::Ccw,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    // Ön derinlik geçişinden sonra yalnız en yakın yüzey gölgelenir (piksel sonucu aynı, overdraw yok).
                    depth_write_enabled: !prepassed,
                    depth_compare: if prepassed { wgpu::CompareFunction::LessEqual } else { wgpu::CompareFunction::Less },
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: samples,
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                multiview: None,
                cache: None,
            })
        };
        let traffic_pipeline_4x = make_traffic_pipeline(MSAA_SAMPLES, "traffic-4x", false, false);
        let traffic_pipeline_1x = make_traffic_pipeline(1, "traffic-1x", false, true);
        let traffic_instance_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("traffic-instances"),
            contents: bytemuck::cast_slice(&vec![TrafficInstance::zeroed(); MAX_TRAFFIC_INSTANCES]),
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        });

        // 3x 60 Hz mirrors matched 1-to-1 with Three.js car-model.js (512x171 @ 12 deg, 384x274 @ 62 deg)
        let mirror_specs = [
            (512u32, 171u32, Vec3::new(0.0, 1.18, -0.35), 0.0f32, -0.03f32, 12.0f32),
            (384, 274, Vec3::new(-0.98, 0.92, -0.42), -0.12, -0.02, 62.0),
            (384, 274, Vec3::new(0.98, 0.92, -0.42), 0.12, -0.02, 62.0),
            // 3..9: yansıma probu yüzleri (+X, -X, +Y, -Y, +Z, -Z)
            (PROBE_SIZE, PROBE_SIZE, Vec3::ZERO, 0.0, 0.0, 90.0),
            (PROBE_SIZE, PROBE_SIZE, Vec3::ZERO, 0.0, 0.0, 90.0),
            (PROBE_SIZE, PROBE_SIZE, Vec3::ZERO, 0.0, 0.0, 90.0),
            (PROBE_SIZE, PROBE_SIZE, Vec3::ZERO, 0.0, 0.0, 90.0),
            (PROBE_SIZE, PROBE_SIZE, Vec3::ZERO, 0.0, 0.0, 90.0),
            (PROBE_SIZE, PROBE_SIZE, Vec3::ZERO, 0.0, 0.0, 90.0),
            // 9: Rear_Camera (car-model.js L696: R35 Display_AndroidAuto, 384x192, 85 deg) — yalnız geri viteste çizilir
            (384, 192, Vec3::new(0.2092843, 0.6698895, 2.399819), 0.0, -0.08, 85.0),
        ];
        let mut mirrors = Vec::with_capacity(10);
        for (i, &(mw, mh, local_pos, yaw_offset, pitch_offset, fov_deg)) in mirror_specs.iter().enumerate() {
            let color_tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some(&format!("mirror-color-{i}")),
                size: wgpu::Extent3d { width: mw, height: mh, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: HDR_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let depth_tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some(&format!("mirror-depth-{i}")),
                size: wgpu::Extent3d { width: mw, height: mh, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Depth32Float,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            let m_sky_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("mirror-sky-u"),
                contents: bytemuck::bytes_of(&SkyUniform {
                    inv_view_proj: Mat4::IDENTITY.to_cols_array_2d(),
                    camera_pos: [0.0; 4],
                    stars: [0.0; 4],
                    day: DayLighting::default(),
                    clouds: CloudUniform::default(),
                }),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            });
            let m_sky_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("mirror-sky-bg"),
                layout: &sky_bgl,
                entries: &sky_entries(&m_sky_buf, &sky_black, &sky_black, &sky_black, &sky_sampler, &sky_black, &cloud_sampler),
            });
            let m_frame_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("mirror-frame-u"),
                contents: bytemuck::bytes_of(&FrameUniform {
                    view_proj: Mat4::IDENTITY.to_cols_array_2d(),
                    camera_pos: [0.0; 4],
                    native_pos: [0.0; 4],
                    headlight_pos: [0.0; 4],
                    headlight_dir: [0.0, 0.0, -1.0, 0.00055],
                    car_lamps: [0.0; 4],
                sun_dir: [0.0; 4],
                sun_color: [0.0; 4],
                car_lamps2: [0.0; 4],
                car_lamps3: [0.0; 4],
                car_discs: [0.0; 4],
                hemi_sky: [0.0; 4],
                hemi_ground: [0.0; 4],
                moon_dir: [0.0; 4],
                moon_rgb: [0.0; 4],
                sun_rgb: [0.0; 4],
                fog: [0.0; 4],
                sky_top: [0.0; 4],
                sky_bottom: [0.0; 4],
                sky_pollution: [0.0; 4],
                weather: [0.0; 4],
                shadow_view_proj: Mat4::IDENTITY.to_cols_array_2d(),
                road: [0.0; 4],
                road_origin: [0.0; 4],
                flame_anim: [0.0; 4],
                remote_hl_pos: [0.0; 4],
                remote_hl_dir: [0.0, 0.0, -1.0, 0.6],
                dbg: [0.0; 4],
                dark2: [1.0, 1.0, 1.0, 0.0],
                dark3: [1.0; 4],
                }),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            });
            let m_frame_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("mirror-frame-bg"),
                layout: &frame_bgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: m_frame_buf.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: light_storage_buf.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 2, resource: light_grid_buf.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&probe_cube_view) },
                    wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::Sampler(&probe_sampler) },
                    wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(&water_read_view) },
                    wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(&shadow_depth_view) },
                    wgpu::BindGroupEntry { binding: 7, resource: wgpu::BindingResource::Sampler(&shadow_sampler) },
                    wgpu::BindGroupEntry { binding: 8, resource: wgpu::BindingResource::TextureView(&car_wet_read_view) },
                    wgpu::BindGroupEntry { binding: 9, resource: cabin_buf.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 10, resource: wgpu::BindingResource::TextureView(&cabin_mask_view) },
                    wgpu::BindGroupEntry { binding: 11, resource: wgpu::BindingResource::TextureView(&cabin_amb_view) },
                    wgpu::BindGroupEntry { binding: 12, resource: cabin_grid_buf.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 13, resource: wgpu::BindingResource::TextureView(&cabin_atlas_view) },
                ],
            });
            mirrors.push(MirrorTarget {
                color_view: color_tex.create_view(&Default::default()),
                color_tex,
                depth_view: depth_tex.create_view(&Default::default()),
                sky_uniform_buf: m_sky_buf,
                sky_bind_group: m_sky_bg,
                frame_uniform_buf: m_frame_buf,
                frame_bind_group: m_frame_bg,
                local_pos,
                pane_normal: match i {
                    1 => Vec3::new(0.18, 0.0, 0.98).normalize(),
                    2 => Vec3::new(-0.18, 0.0, 0.98).normalize(),
                    _ => Vec3::Z,
                },
                yaw_offset,
                pitch_offset,
                fov_deg,
                aspect: mw as f32 / mh as f32,
            });
        }

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("map-sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            anisotropy_clamp: 16,
            ..Default::default()
        });
        let display_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("display-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Nearest,
            lod_min_clamp: 0.0,
            lod_max_clamp: 0.0,
            anisotropy_clamp: 1,
            ..Default::default()
        });
        let mirror_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("mirror-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        // HDR Bloom + ACES Composite pipelines
        let post_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("bloom_post.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/bloom_post.wgsl").into()),
        });
        let post_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("post-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: true,
                    },
                    count: None,
                },
            ],
        });
        // GPU Compute Auto-Exposure (1-to-1 with src/webgpu/exposure.wgsl + src/csp-post.js)
        let exposure_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("exposure.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/exposure.wgsl").into()),
        });
        let exposure_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("exposure-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::Cube,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let exposure_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("exposure-pl"),
            bind_group_layouts: &[&exposure_bgl],
            push_constant_ranges: &[],
        });
        let make_exp_compute = |entry: &str, label: &str| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(label),
                layout: Some(&exposure_pl),
                module: &exposure_shader,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let exposure_screen_pipeline = make_exp_compute("measure_screen", "exp-measure-screen");
        let exposure_cube_pipeline = make_exp_compute("measure_cube", "exp-measure-cube");
        let exposure_update_pipeline = make_exp_compute("update_exposure", "exp-update");
        let exposure_input_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("exposure-input"),
            contents: bytemuck::bytes_of(&ExposureInputUniform {
                delta: 0.0, ambient: 0.0, up_visibility: 1.0, interior: 1.0,
                has_screen: 0.0, has_cube: 0.0, _pad0: 0.0, _pad1: 0.0,
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let exposure_state_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("exposure-state"),
            contents: bytemuck::bytes_of(&ExposureStateBuf {
                st0: [0.2, 0.2, 1.0, 0.2],
                st1: [0.2, 0.35, 0.0, 0.0],
                cube_sensor: [0.0; 4],
                c0: [0.0; 4],
                c1: [0.0; 4],
                c2: [0.0; 4],
                c3: [0.0; 4],
                c4: [0.0; 4],
            }),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC,
        });
        let exposure_staging = device.create_buffer(&wgpu::BufferDescriptor { label: Some("exposure-staging"), size: 128, usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let post_uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("post-u"),
            contents: bytemuck::bytes_of(&PostUniform {
                texel_size: [1.0 / bloom_w as f32, 1.0 / bloom_h as f32, 1.35, 0.42],
                profile: [[0.0; 4]; 8],
                out_size: [config.width as f32, config.height as f32, 0.0, 0.0],
                gpu_tone_scale: [1.0, 1.0, 1.0, 1.0],
                gpu_flags: [1.0, 0.0, 0.0, 1.0],
                inv_view_proj: Mat4::IDENTITY.to_cols_array_2d(),
                prev_view_proj: Mat4::IDENTITY.to_cols_array_2d(),
                camera_pos: [0.0, 0.0, 0.0, 0.035],
                post_fx: [0.0; 4],
                fog_color: [0.0; 4],
                proj: Mat4::IDENTITY.to_cols_array_2d(),
                inv_proj: Mat4::IDENTITY.to_cols_array_2d(),
                view: Mat4::IDENTITY.to_cols_array_2d(),
                cam_world: Mat4::IDENTITY.to_cols_array_2d(),
                sslr: [0.0; 4],
                sslr_origin: [0.0; 4],
                haze_world: Mat4::IDENTITY.to_cols_array_2d(),
                haze: [0.0; 4],
                dark_post: [0.0; 4],
                needle_seg: [[0.0; 4]; 4],
                needle_w: [[0.0; 4]; 4],
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let post_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("post-pl"),
            bind_group_layouts: &[&post_bgl],
            push_constant_ranges: &[],
        });
        let make_post_pipeline = |entry: &str, out_fmt: wgpu::TextureFormat, label: &str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&post_pl),
                vertex: wgpu::VertexState {
                    module: &post_shader,
                    entry_point: Some("vs_full"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &post_shader,
                    entry_point: Some(entry),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: out_fmt,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            })
        };
        let post_down_first_pipeline = make_post_pipeline("fs_down_first", HDR_FORMAT, "post-down-first");
        let post_down_pipeline = make_post_pipeline("fs_down", HDR_FORMAT, "post-down");
        let post_up_pipeline = make_post_pipeline("fs_up", HDR_FORMAT, "post-up");
        let post_composite_pipeline = make_post_pipeline("fs_composite", HDR_FORMAT, "post-composite");
        let post_motion_blur_pipeline = make_post_pipeline("fs_motion_blur", HDR_FORMAT, "post-motion-blur");
        let post_fxaa_pipeline = make_post_pipeline("fs_fxaa", wgpu::TextureFormat::Rgba8Unorm, "post-fxaa");
        let post_easu_pipeline = make_post_pipeline("fs_easu", wgpu::TextureFormat::Rgba8Unorm, "post-easu");
        let post_rcas_pipeline = make_post_pipeline("fs_rcas", present_format, "post-rcas");
        // SSLR: trace/composite road-water detail dokusunu (group 1) okur
        let sslr_detail_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sslr-detail-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let sslr_detail_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sslr-detail-bg"),
            layout: &sslr_detail_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&sky_black) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&cloud_sampler) },
            ],
        });
        let post_pl_detail = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("post-detail-pl"),
            bind_group_layouts: &[&post_bgl, &sslr_detail_bgl],
            push_constant_ranges: &[],
        });
        let make_post_pipeline_detail = |entry: &str, label: &str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&post_pl_detail),
                vertex: wgpu::VertexState { module: &post_shader, entry_point: Some("vs_full"), buffers: &[], compilation_options: Default::default() },
                fragment: Some(wgpu::FragmentState {
                    module: &post_shader,
                    entry_point: Some(entry),
                    targets: &[Some(wgpu::ColorTargetState { format: HDR_FORMAT, blend: None, write_mask: wgpu::ColorWrites::ALL })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            })
        };
        // rain-haze.js: 64^3 R8 gürültü hacmi (group 2); entegrasyon 40% çözünürlükte R8Unorm
        let haze_noise_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("haze-noise-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D3,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let haze_noise_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("haze-noise-sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let haze_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("haze-pl"),
            bind_group_layouts: &[&post_bgl, &sslr_detail_bgl, &haze_noise_bgl],
            push_constant_ranges: &[],
        });
        let haze_integrate_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("post-haze-integrate"),
            layout: Some(&haze_pl),
            vertex: wgpu::VertexState { module: &post_shader, entry_point: Some("vs_full"), buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &post_shader,
                entry_point: Some("fs_haze_integrate"),
                targets: &[Some(wgpu::ColorTargetState { format: wgpu::TextureFormat::R8Unorm, blend: None, write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        let haze_apply_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("post-haze-apply"),
            layout: Some(&post_pl),
            vertex: wgpu::VertexState { module: &post_shader, entry_point: Some("vs_full"), buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &post_shader,
                entry_point: Some("fs_haze_apply"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: HDR_FORMAT,
                    blend: Some(wgpu::BlendState {
                        color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::SrcAlpha, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add },
                        alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add },
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        // csp-lightning.js: kameranın 500 m önünde dik bir şerit (puddles.dds gürültüsüyle dal çizgisi)
        let lightning_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("lightning.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/lightning.wgsl").into()),
        });
        let lightning_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("lightning-bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            }],
        });
        let lightning_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("lightning-pl"),
            bind_group_layouts: &[&lightning_bgl, &sslr_detail_bgl],
            push_constant_ranges: &[],
        });
        let lightning_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("lightning-4x"),
            layout: Some(&lightning_pl),
            vertex: wgpu::VertexState { module: &lightning_shader, entry_point: Some("vs_main"), buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &lightning_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState { format: HDR_FORMAT, blend: Some(wgpu::BlendState::ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: false,
                depth_compare: wgpu::CompareFunction::LessEqual,
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState { count: MSAA_SAMPLES, mask: !0, alpha_to_coverage_enabled: false },
            multiview: None,
            cache: None,
        });
        let lightning_uniform = device.create_buffer(&wgpu::BufferDescriptor { label: Some("lightning-u"), size: 32 * 4, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let lightning_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("lightning-bg"),
            layout: &lightning_bgl,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: lightning_uniform.as_entire_binding() }],
        });

        // weather-particles.js: kar/kül nokta listesi
        let wp_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("weather_points.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/weather_points.wgsl").into()),
        });
        let wp_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("weather-points-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::VERTEX, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::VERTEX, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: true }, has_dynamic_offset: false, min_binding_size: None }, count: None },
            ],
        });
        let wp_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("weather-points-pl"), bind_group_layouts: &[&wp_bgl], push_constant_ranges: &[] });
        let wp_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("weather-points-4x"),
            layout: Some(&wp_pl),
            vertex: wgpu::VertexState { module: &wp_shader, entry_point: Some("vs_main"), buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &wp_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState { format: HDR_FORMAT, blend: Some(wgpu::BlendState::ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::PointList, cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState { format: wgpu::TextureFormat::Depth32Float, depth_write_enabled: false, depth_compare: wgpu::CompareFunction::LessEqual, stencil: Default::default(), bias: Default::default() }),
            multisample: wgpu::MultisampleState { count: MSAA_SAMPLES, mask: !0, alpha_to_coverage_enabled: false },
            multiview: None,
            cache: None,
        });
        let wp_uniform = device.create_buffer(&wgpu::BufferDescriptor { label: Some("weather-points-u"), size: 128, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let wp_points = device.create_buffer(&wgpu::BufferDescriptor { label: Some("weather-points"), size: 1100 * 16, usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let wp_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("weather-points-bg"),
            layout: &wp_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wp_uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wp_points.as_entire_binding() },
            ],
        });

        // ground-fog.js: smoke3D hacim gürültülü billboard sis (şeffaf, derinlik testli, yazmasız)
        let gf_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ground_fog.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/ground_fog.wgsl").into()),
        });
        let gf_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ground-fog-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::VERTEX, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: true }, has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D3, multisampled: false }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 3, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
            ],
        });
        let gf_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("ground-fog-pl"), bind_group_layouts: &[&gf_bgl], push_constant_ranges: &[] });
        let gf_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ground-fog-4x"),
            layout: Some(&gf_pl),
            vertex: wgpu::VertexState { module: &gf_shader, entry_point: Some("vs_main"), buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &gf_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState { format: HDR_FORMAT, blend: Some(wgpu::BlendState::ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState { format: wgpu::TextureFormat::Depth32Float, depth_write_enabled: false, depth_compare: wgpu::CompareFunction::LessEqual, stencil: Default::default(), bias: Default::default() }),
            multisample: wgpu::MultisampleState { count: MSAA_SAMPLES, mask: !0, alpha_to_coverage_enabled: false },
            multiview: None,
            cache: None,
        });
        let gf_uniform = device.create_buffer(&wgpu::BufferDescriptor { label: Some("ground-fog-u"), size: 96 * 4, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let gf_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("ground-fog-sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        // makeFallbackVolume(32): hash3 tabanlı yedek hacim (gerçek smoke3D.r8 gelene kadar)
        let gf_volume = {
            let size = 32u32;
            let hash3 = |x: u32, y: u32, z: u32| -> f64 {
                let mut n = (x as i32).wrapping_mul(374761393).wrapping_add((y as i32).wrapping_mul(668265263)).wrapping_add((z as i32).wrapping_mul(-2048145777i32));
                n = (n ^ ((n as u32) >> 13) as i32).wrapping_mul(1274126177);
                (((n ^ ((n as u32) >> 16) as i32) as u32) as f64) / 4294967295.0
            };
            let mut data = vec![0u8; (size * size * size) as usize];
            for z in 0..size {
                for y in 0..size {
                    for x in 0..size {
                        let coarse = hash3(x >> 2, y >> 2, z >> 2);
                        let fine = hash3(x, y, z);
                        data[((z * size + y) * size + x) as usize] = ((coarse * 0.7 + fine * 0.3) * 255.0).round() as u8;
                    }
                }
            }
            Self::create_fog_volume(&device, &queue, size, &data)
        };

        // scene.js carLightMesh: arabanın altında additive yatay şerit; 64×64 float doku CPU'da pişirilir
        let carlight_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("carlight.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/carlight.wgsl").into()),
        });
        let carlight_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("carlight-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                    count: None,
                },
            ],
        });
        let carlight_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("carlight-pl"), bind_group_layouts: &[&carlight_bgl], push_constant_ranges: &[] });
        let additive = wgpu::BlendState {
            color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::SrcAlpha, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
            alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
        };
        let carlight_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("carlight-4x"),
            layout: Some(&carlight_pl),
            vertex: wgpu::VertexState { module: &carlight_shader, entry_point: Some("vs_main"), buffers: &[], compilation_options: Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &carlight_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState { format: HDR_FORMAT, blend: Some(additive), write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState { format: wgpu::TextureFormat::Depth32Float, depth_write_enabled: false, depth_compare: wgpu::CompareFunction::LessEqual, stencil: Default::default(), bias: Default::default() }),
            multisample: wgpu::MultisampleState { count: MSAA_SAMPLES, mask: !0, alpha_to_coverage_enabled: false },
            multiview: None,
            cache: None,
        });
        let carlight_uniform = device.create_buffer(&wgpu::BufferDescriptor { label: Some("carlight-u"), size: 64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let carlight_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("carlight-map"),
            size: wgpu::Extent3d { width: 64, height: 64, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let carlight_view = carlight_tex.create_view(&Default::default());
        let carlight_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("carlight-bg"),
            layout: &carlight_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: carlight_uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&carlight_view) },
            ],
        });

        let haze = make_haze_chain(&device, &post_bgl, &post_uniform_buf, &mirror_sampler, &hdr_resolve_view, &exposure_state_buf, &depth_view, internal_w, internal_h, haze_integrate_pipe, haze_apply_pipe);
        let sslr = make_sslr_chain(&device, &post_bgl, &post_uniform_buf, &mirror_sampler, &hdr_resolve_view, &exposure_state_buf, &depth_view, internal_w, internal_h,
            make_post_pipeline_detail("fs_sslr_trace", "post-sslr-trace"),
            make_post_pipeline("fs_sslr_sample", HDR_FORMAT, "post-sslr-sample"),
            make_post_pipeline("fs_sslr_blur_h", HDR_FORMAT, "post-sslr-blur-h"),
            make_post_pipeline("fs_sslr_blur_v", HDR_FORMAT, "post-sslr-blur-v"),
            make_post_pipeline_detail("fs_sslr_composite", "post-sslr-composite"));
        // No SSAO in this profile. Bind the resolved image directly, or SSLR when wet.
        let exposure_bg = [&hdr_resolve_view, &sslr.hdr_view].map(|source| device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("exposure-bg"),
            layout: &exposure_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(source) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&probe_cube_view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&mirror_sampler) },
                wgpu::BindGroupEntry { binding: 3, resource: exposure_input_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 4, resource: exposure_state_buf.as_entire_binding() },
            ],
        }));
        let bloom = make_bloom_chain(&device, &post_bgl, &post_uniform_buf, &mirror_sampler, &hdr_resolve_view, &sslr.hdr_view, &exposure_state_buf, &depth_view, internal_w, internal_h);
        let (fsr_easu_view, fsr_rcas_bg) = make_fsr_output(&device, &post_bgl, &post_uniform_buf, &mirror_sampler, &hdr_resolve_view, &exposure_state_buf, &depth_view, config.width, config.height);

        let white_tex = device.create_texture_with_data(
            &queue,
            &wgpu::TextureDescriptor {
                label: Some("white-1x1"),
                size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &[255, 255, 255, 255],
        );
        let white_view = white_tex.create_view(&Default::default());
        // Düz-boya yedeği: opak beyazın aksine decal karışımında görünmez.
        let transparent_tex = device.create_texture_with_data(
            &queue,
            &wgpu::TextureDescriptor {
                label: Some("transparent-1x1"),
                size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &[0, 0, 0, 0],
        );
        let transparent_view = transparent_tex.create_view(&Default::default());

        let default_material = build_gpu_material(
            &device,
            &mat_bind_group_layout,
            &sampler,
            &white_view,
            &white_view,
            &white_view,
            &white_view,
            &white_view,
            false,
            false,
            false,
            false,
            &ManifestMaterial {
                name: "default".into(),
                color: [0.65, 0.65, 0.68, 1.0],
                transparent: false,
                alpha_test: 0.0,
                double_sided: false,
                roughness: 0.8,
                emissive_factor: [0.0; 3],
                emissive_map: None,
                emissive_map_linear: false,
                emissive_condition: None,
                normal_map: None,
                normal_strength: 1.0,
                detail_map: None,
                detail_scale: [1.0, 1.0],
                map: None,
                shader: String::new(),
                detail_normal_map: None,
            },
        );

        Ok(Self {
            surface,
            device,
            queue,
            config,
            msaa_view,
            depth_view,
            hdr_resolve_view,
            bloom_w,
            bloom_h,
            bloom,
            post_bgl,
            post_uniform_buf,
            post_profile: [[0.0; 4]; 8],
            post_debug: [1.0, 1.0],
            post_gpu_tone_scale: [1.0; 4],
            post_gpu_flags: [1.0, 0.0, 0.0, 1.0],
            exposure_input_buf,
            exposure_state_buf,
            exposure_bg,
            exposure_screen_pipeline,
            exposure_cube_pipeline,
            exposure_update_pipeline,
            exposure_meter_timer: 0.25,
            exposure_staging,
            exposure_debug: std::sync::Arc::new(std::sync::Mutex::new(vec![0.0; 32])),
            exposure_debug_pending: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            prof,
            draw_mask: 0,
            opt_mask: 63,
            dark_on: false,
            dark: [1.0; 11],
            gauge_fill_pos: [[0.0; 4]; 2],
            needle_cabin: [[0.0; 4]; 8],
            needle_seg_model: [[0.0; 8]; 4],
            dial_pivots: [[0.0; 4]; 4],
            dial_axes: [[0.0; 3]; 4],
            gauge_fill_k: 0.0,
            traffic_stats: (0, 0),
            traffic_indirect: has_indirect_first,
            traffic_args_buf,
            traffic_next_slot: 0,
            traffic_bundles: Vec::new(),
            traffic_slot_batches: Vec::new(),
            traffic_exec: Vec::with_capacity(32),
            exposure_debug_on: false,
            exposure_ambient: 0.0,
            exposure_up_vis: 1.0,
            lamps2: [0.0; 4],
            flame_clock: exhaust_flame::FlameClock::new(),
            screen_on: true,
            screen_page: 0,
            motion_blur_enabled: true,
            weather_fx: [0.0; 4],
            rain_pipeline,
            smoke_pipeline,
            rain3d_pipeline,
            rain3d_bg,
            rain3d_uniform,
            rain3d_pos,
            rain3d_dir,
            rain3d_scene,
            hdr_resolve_tex,
            rain3d_count: 0,
            carlight_pipeline,
            carlight_bg,
            carlight_uniform,
            carlight_tex,
            carlight_on: false,
            lightning_pipeline,
            lightning_bg,
            lightning_uniform,
            lightning_on: false,
            road_bgl,
            cabin_buf,
            cabin_grid_buf,
            cabin_mask_tex,
            cabin_amb_tex,
            cabin_atlas_tex,
            road_bg,
            rain_map_tex,
            rain_map_view,
            rain_map_sampler,
            road_detail_view,
            road_origin: [0.0; 2],
            road_ready: 0.0,
            road_rain: 0.0,
            wp_pipeline,
            wp_uniform,
            wp_points,
            wp_bg,
            wp_draw: [None, None],
            gf_pipeline,
            gf_bgl,
            gf_uniform,
            gf_instances: None,
            gf_volume,
            gf_sampler,
            gf_bg: None,
            gf_count: 0,
            gf_on: false,
            rain3d_size: (internal_w, internal_h),
            smoke_buf,
            smoke_alive: false,
            splash_pipeline,
            splash_uniform,
            splash_instances,
            splash_bg,
            splash_count: 0,
            shadow_depth_view,
            shadow_uniform_buf,
            shadow_bg,
            shadow_map_pipeline,
            shadow_traffic_pipeline,
            car_wet_pipeline,
            car_wet_uniform_buf,
            car_wet_bg,
            car_wet_tex_read,
            car_wet_tex_write,
            car_wet_timer: 0.0,
            shadow_frame: 0,
            shadow_vp_cached: Mat4::IDENTITY,
            post_down_first_pipeline,
            post_down_pipeline,
            post_up_pipeline,
            post_composite_pipeline,
            post_motion_blur_pipeline,
            post_fxaa_pipeline,
            post_easu_pipeline,
            post_rcas_pipeline,
            fsr_easu_view,
            fsr_rcas_bg,
            prev_view_proj: Mat4::IDENTITY,
            post_proj: Mat4::IDENTITY,
            sslr,
            sslr_detail_bgl,
            sslr_detail_bg,
            sslr_clock: 0.0,
            sslr_last_time: 0.0,
            road_wet: 0.0,
            road_wet_res: 0.0,
            road_water_res: 0.0,
            road_clock: 0.0,
            road_seeded: false,
            haze,
            haze_params: [0.0; 5],
            haze_size: ((internal_w as f32 * 0.4).round().max(1.0) as u32, (internal_h as f32 * 0.4).round().max(1.0) as u32),
            haze_noise_bgl,
            haze_noise_bg: None,
            haze_noise_sampler,
            water_sim_pipeline,
            water_sim_uniform_buf,
            water_sim_bg,
            water_tex_read,
            water_tex_write,
            water_sim_timer: 0.0,
            water_old_wiper_phase: 0.0,
            water_active_sec: 0.0,
            glass_water_pipeline,
            glass_water_uniform_buf,
            glass_water_bg,
            glass_water_tex_read,
            glass_water_tex_write,
            glass_water_timer: 0.0,
            glass_water_reset: 1.0,
            glass_water_active_sec: 0.0,
            glass_drops_pipeline,
            glass_drops_rect_buf,
            glass_drops_center_buf,
            glass_drops_axis_buf,
            glass_drops_radius_buf,
            glass_drops_data_buf,
            glass_drops_misc_buf,
            glass_drops_count: 0,
            glass_trace_pipeline,
            glass_trace_uniform_buf,
            glass_trace_bg,
            glass_trace_tex_read,
            glass_trace_tex_write,
            glass_trace_blur_pipeline,
            glass_trace_blur_bg,
            glass_final_pipeline,
            glass_final_uniform_buf,
            glass_final_bg,
            glass_final_tex_read,
            glass_final_tex_write,
            glass_wiper_dirt_tex,
            glass_capture_tex,
            glass_capture_view,
            glass_pane_buf,
            glass_pane_count: 0,
            glass_optics_pipeline,
            glass_optics_bgl,
            glass_optics_uniform_buf,
            glass_optics_bg,
            glass_optics_pos_buf,
            glass_optics_nrm_buf,
            glass_optics_uv_buf,
            glass_optics_rect_buf,
            glass_optics_pane_buf,
            glass_optics_idx_buf,
            glass_optics_count: 0,
            glass_optics_sampler_clamp,
            glass_optics_sampler_repeat,
            glass_mip_bgl,
            glass_mip_float_pipeline,
            glass_mip_unorm_pipeline,
            glass_drop_detail_view,
            glass_drop_detail_real: false,
            glass_trace_timer: 0.0,
            glass_trace_reset: 1.0,
            glass_water_uniform: GlassWaterUniform {
                // Tampon ilk değeriyle aynı (JS `GlassWater` kurucu ilk değeri:
                // `waterFieldPush = 1`, `waterCarry = 1`; drops bağlanınca 0,0).
                header: [0.0, 1.0, 1.0, 0.0, 0.05 / 30.0, 0.4 / 30.0, 1.0, 0.0],
                blades: [GLASS_PARKED_BLADE; 3],
                old_blades: [GLASS_PARKED_BLADE; 3],
                pane_accel: [[0.0; 4]; 6],
            },
            glass_trace_uniform: crate::glass_consumer::trace_uniform_default(),
            glass_final_uniform: crate::glass_consumer::final_uniform_default(),
            glass_frame_bound: false,
            sky_pipeline,
            sky_bgl,
            sky_sampler,
            cloud_sampler,
            sky_stars: [0.0; 4],
            sky_clouds: CloudUniform::default(),
            sky_star_view: sky_black.clone(),
            sky_nebula_view: sky_black.clone(),
            sky_moon_view: sky_black.clone(),
            sky_cloud_noise_view: sky_black,
            sky_pipeline_1x,
            sky_uniform_buf,
            sky_bind_group,
            map_pipelines,
            frame_uniform_buf,
            frame_bind_group,
            car_solid,
            car_solid_bias,
            car_lit,
            car_lit_bias,
            car_pipeline_opaque,
            car_pipeline_double,
            car_pipeline_opaque_bias,
            car_pipeline_double_bias,
            car_pipeline_opaque_1x,
            car_pipeline_double_1x,
            car_pipeline_glass,
            car_pipeline_glass_front,
            car_pipeline_glass_bias,
            car_pipeline_glass_front_bias,
            pioneer_music_active: false,
            car_mat_bgl,
            car_xform_buf_body,
            car_xform_bg_body,
            car_xform_buf_steer,
            car_xform_bg_steer,
            car_xform_buf_rpm,
            car_xform_bg_rpm,
            car_xform_buf_speed,
            car_xform_bg_speed,
            car_xform_buf_fuel,
            car_xform_bg_fuel,
            car_xform_buf_water,
            car_xform_bg_water,
            car_xform_paddles,
            car_xform_wipers,
            car_xform_wheels,
            car_textures: HashMap::new(),
            car_base_textures: HashMap::new(),
            car_local_override_tex_ids: HashSet::new(),
            display_tex_ids: HashSet::new(),
            halo_meshes: Vec::new(),
            halo_pipeline,
            needle_halo_pipeline,
            clouds_v2,
            halo_depth_bg,
            display_sampler,
            car_materials: HashMap::new(),
            car_meshes: Vec::new(),
            car_static_bundles: [None, None],
            car_static_draws: [0, 0],
            car_static_gen: [u64::MAX, u64::MAX],
            car_depth_pipelines,
            car_depth_bundles: [None, None],
            car_depth_draws: [0, 0],
            car_depth_gen: [u64::MAX, u64::MAX],
            car_gen: 0,
            remote_car_xforms,
            remote_car_bundles: (0..MAX_REMOTE_CARS).map(|_| None).collect(),
            remote_car_draws: vec![0; MAX_REMOTE_CARS],
            remote_car_gen: vec![u64::MAX; MAX_REMOTE_CARS],
            remote_car_mats: Vec::new(),
            remote_car_bundle_skin: (0..MAX_REMOTE_CARS).map(|_| None).collect(),
            remote_skins: HashMap::new(),
            remote_fallback_mat_bgs: HashMap::new(),
            remote_hl_pos: [0.0; 4],
            remote_hl_dir: [0.0, 0.0, -1.0, 0.6],
            driver_pipeline,
            driver_joints_buf,
            driver_xform_bg,
            driver_meshes: Vec::new(),
            traffic_pipeline_4x,
            traffic_pipeline_1x,
            traffic_mat_bgl,
            traffic_instance_buf,
            traffic_models: Vec::new(),
            mirrors,
            mirror_bounds: [None; 3],
            mirror_visible: [false; 3],
            mirror_cursor: 0,
            mirror_timers: [MIRROR_INTERVAL, MIRROR_INTERVAL / 3.0, MIRROR_INTERVAL * 2.0 / 3.0],
            probe_cube,
            probe_filter,
            probe_filter_groups,
            probe_timer: 0.0,
            probe_face: 0,
            probe_anchor: Vec3::ZERO,
            probe_anchor_native: Vec3::ZERO,
            probe_primed: 0,
            probe_prefilter_done: false,
            probe_prefilter_anchor: Vec3::ZERO,
            probe_prefilter_day: DayLighting::default(),
            probe_prefilter_weather: [0.0; 4],
            probe_prefilter_exposure: [0.0; 2],
            mirror_frames: [0; 3],
            mat_bind_group_layout,
            sampler,
            mirror_sampler,
            white_view,
            transparent_view,
            textures: HashMap::new(),
            material_aliases: Vec::new(),
            material_defs: HashMap::new(),
            material_uses: HashMap::new(),
            materials: HashMap::new(),
            default_material,
            tiles: HashMap::new(),
            last_draw_calls: 0,
            last_visible_tiles: 0,
            has_bc_compression,
        })
    }

    /// accSSAO görüş uzayı için kamera projeksiyonu (lib.rs her kare).
    pub fn set_post_proj(&mut self, proj: Mat4) {
        self.post_proj = proj;
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        let w = width.max(1);
        let h = height.max(1);
        if self.config.width == w && self.config.height == h {
            return;
        }
        self.config.width = w;
        self.config.height = h;
        self.surface.configure(&self.device, &self.config);
        let (view, bg) = make_fsr_output(&self.device, &self.post_bgl, &self.post_uniform_buf, &self.mirror_sampler, &self.hdr_resolve_view, &self.exposure_state_buf, &self.depth_view, w, h);
        self.fsr_easu_view = view;
        self.fsr_rcas_bg = bg;
        self.set_post_profile(&[]);
        // İç render sabit (render-budget.js FIXED_RENDER_SIZE); yalnız çıktı yüzeyi pencereye göre değişir,
        // son kompozit geçişi sabit görüntüyü yüzeye büyütür (scene.js resize).
    }

    /// 32 float'lık PP Filter profilini (web/preferences.js sırası) post uniform'una yazar.
    pub fn set_mirror_geometry(&mut self, idx: usize, center: Vec3, pane_normal: Vec3) {
        if let Some(m) = self.mirrors.get_mut(idx) {
            m.local_pos = center;
            m.pane_normal = pane_normal.try_normalize().unwrap_or(Vec3::Z);
        }
    }

    pub fn set_lamps2(&mut self, values: [f32; 4]) {
        self.lamps2 = values;
    }

    /// rain-haze.js: [yoğunluk, mesafe katsayısı, rüzgâr x, y, z] (JS tarafında RainHaze.update ile hesaplanır).
    pub fn set_rain_haze(&mut self, params: [f32; 5]) {
        self.haze_params = params;
    }

    /// /presets/csp/rain-haze-noise.bin: 64^3 R8 hacim, doğrusal + tekrar.
    pub fn set_rain_haze_noise(&mut self, bytes: &[u8]) {
        if bytes.len() != 64 * 64 * 64 { return; }
        let tex = self.device.create_texture_with_data(
            &self.queue,
            &wgpu::TextureDescriptor {
                label: Some("haze-noise-volume"),
                size: wgpu::Extent3d { width: 64, height: 64, depth_or_array_layers: 64 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D3,
                format: wgpu::TextureFormat::R8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            bytes,
        );
        let view = tex.create_view(&Default::default());
        self.haze_noise_bg = Some(self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("haze-noise-bg"),
            layout: &self.haze_noise_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.haze_noise_sampler) },
            ],
        }));
    }

    /// Tanı: auto-exposure durum tamponunu (st0..c4, 32 float) CPU'ya okur.
    pub fn set_exposure_debug(&mut self, on: bool) {
        self.exposure_debug_on = on;
    }

    pub fn exposure_debug(&self) -> Vec<f32> {
        self.exposure_debug.lock().unwrap().clone()
    }

    /// tire-smoke.js: 120 parçacık konumu (xyz, pad); canlı parçacık yoksa çizilmez.
    pub fn set_tire_smoke(&mut self, positions: &[[f32; 4]], alive: bool) {
        self.smoke_alive = alive;
        if alive {
            self.queue.write_buffer(&self.smoke_buf, 0, bytemuck::cast_slice(positions));
        }
    }

    /// rain3d.js: damla örnekleri (pos/dir, sahne çerçevesi) + uniform (48 float).
    pub fn set_rain3d(&mut self, count: u32, uniform: &[f32; 48], pos: &[[f32; 4]], dir: &[[f32; 4]]) {
        self.rain3d_count = count;
        if count > 0 {
            self.queue.write_buffer(&self.rain3d_uniform, 0, bytemuck::cast_slice(uniform));
            self.queue.write_buffer(&self.rain3d_pos, 0, bytemuck::cast_slice(&pos[..count as usize]));
            self.queue.write_buffer(&self.rain3d_dir, 0, bytemuck::cast_slice(&dir[..count as usize]));
        }
    }

    fn create_fog_volume(device: &wgpu::Device, queue: &wgpu::Queue, size: u32, data: &[u8]) -> wgpu::TextureView {
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ground-fog-volume"),
            size: wgpu::Extent3d { width: size, height: size, depth_or_array_layers: size },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            data,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(size), rows_per_image: Some(size) },
            wgpu::Extent3d { width: size, height: size, depth_or_array_layers: size },
        );
        tex.create_view(&Default::default())
    }

    fn rebuild_fog_bind_group(&mut self) {
        if let Some(buf) = &self.gf_instances {
            self.gf_bg = Some(self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("ground-fog-bg"),
                layout: &self.gf_bgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: self.gf_uniform.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: buf.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&self.gf_volume) },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&self.gf_sampler) },
                ],
            }));
        }
    }

    /// Zemin sisi billboard sayısı için örnek tamponunu ayırır.
    pub fn init_ground_fog(&mut self, count: usize) {
        if count == 0 {
            return;
        }
        self.gf_instances = Some(self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ground-fog-instances"),
            size: (count * 32) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        }));
        self.gf_count = count as u32;
        self.rebuild_fog_bind_group();
    }

    /// Gerçek smoke3D.r8 (256³) hacmi.
    pub fn set_ground_fog_volume(&mut self, size: u32, data: &[u8]) {
        if data.len() != (size * size * size) as usize {
            return;
        }
        self.gf_volume = Self::create_fog_volume(&self.device, &self.queue, size, data);
        self.rebuild_fog_bind_group();
    }

    /// 32 float: view_proj(16), cam_local(4), color+yoğunluk(4), params(4), origin(4); instances: entry başına 8 f32.
    pub fn set_ground_fog(&mut self, on: bool, uniform: &[f32; 32], instances: Option<&[f32]>) {
        self.gf_on = on && self.gf_bg.is_some();
        if !on {
            return;
        }
        self.queue.write_buffer(&self.gf_uniform, 0, bytemuck::cast_slice(uniform));
        if let (Some(buf), Some(data)) = (&self.gf_instances, instances) {
            self.queue.write_buffer(buf, 0, bytemuck::cast_slice(data));
        }
    }

    /// rain-splashes.js: view_proj + kamera, CPU'da üretilen taç örnekleri (8 f32/örnek).
    pub fn set_splashes(&mut self, view_proj: &[f32; 16], camera: [f32; 3], instances: &[f32], count: usize) {
        self.splash_count = count as u32;
        if count == 0 {
            return;
        }
        let mut u = [0.0f32; 20];
        u[..16].copy_from_slice(view_proj);
        u[16..19].copy_from_slice(&camera);
        self.queue.write_buffer(&self.splash_uniform, 0, bytemuck::cast_slice(&u));
        self.queue.write_buffer(&self.splash_instances, 0, bytemuck::cast_slice(&instances[..count * 8]));
    }

    pub fn road_reservoirs(&self) -> (f32, f32) {
        (self.road_wet_res, self.road_water_res)
    }

    /// weather-particles.js: u = view_proj(16), view_z(4), fog rgb+yoğunluk(4), kar rgb+opaklık(4), kül rgb+opaklık(4), kar sayısı;
    /// points = xyz×(kar 550 + kül 550); görünmeyen kanal çizilmez.
    pub fn set_weather_points(&mut self, u: &[f32; 32], points: &[f32], snow_visible: bool, ash_visible: bool) {
        self.wp_draw = [if snow_visible { Some((0, 550)) } else { None }, if ash_visible { Some((550, 1100)) } else { None }];
        if !snow_visible && !ash_visible {
            return;
        }
        self.queue.write_buffer(&self.wp_uniform, 0, bytemuck::cast_slice(u));
        self.queue.write_buffer(&self.wp_points, 0, bytemuck::cast_slice(points));
    }

    /// rain-puddles.js bake çıktısı: pencere orijini, hazır bayrağı, etkin yağmur; yeni satırları dokuya yazar.
    pub fn apply_rain_map(&mut self, bake: &crate::rain_puddles::GpuBake, rain: f32) {
        self.road_origin = [bake.origin.0 as f32, bake.origin.1 as f32];
        self.road_ready = if bake.ready { 1.0 } else { 0.0 };
        self.road_rain = rain.clamp(0.0, 1.0);
        if bake.reset {
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: &self.rain_map_tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                &crate::rain_puddles::RainPuddles::neutral_bytes(),
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(512 * 4), rows_per_image: Some(512) },
                wgpu::Extent3d { width: 512, height: 512, depth_or_array_layers: 1 },
            );
        }
        if let Some(rows) = &bake.rows {
            let count = (rows.len() / (512 * 4)) as u32;
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: &self.rain_map_tex, mip_level: 0, origin: wgpu::Origin3d { x: 0, y: bake.start as u32, z: 0 }, aspect: wgpu::TextureAspect::All },
                rows,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(512 * 4), rows_per_image: Some(count) },
                wgpu::Extent3d { width: 512, height: count, depth_or_array_layers: 1 },
            );
        }
    }

    /// csp-lightning.js: 32 float (view_proj, merkez, x ekseni, seed/timer/size, ton); false = çizme.
    pub fn set_lightning(&mut self, on: bool, uniform: &[f32; 32]) {
        self.lightning_on = on;
        if on {
            self.queue.write_buffer(&self.lightning_uniform, 0, bytemuck::cast_slice(uniform));
        }
    }

    /// road-water.js update() + rain-puddles.js advanceWetness: depo (16/20 s ve 8/12 s) ve saat.
    pub fn set_road_water(&mut self, wet: f32, water: f32, dt: f32) {
        let (wet, water) = (wet.clamp(0.0, 1.0), water.clamp(0.0, 1.0));
        self.road_wet = wet;
        if wet < 0.002 {
            return;
        }
        let step = dt.clamp(0.0, 0.25);
        if !self.road_seeded {
            self.road_seeded = true;
            self.road_wet_res = wet;
            self.road_water_res = water;
        }
        self.road_clock = (self.road_clock + step) % 1024.0;
        let advance = |cur: f32, to: f32, fill: f32, dry: f32| -> f32 {
            if step <= 0.0 {
                return cur;
            }
            let tau = if to > cur { fill.max(0.001) } else { dry.max(0.001) };
            (to + (cur - to) * (-step / tau).exp()).clamp(0.0, 1.0)
        };
        self.road_wet_res = advance(self.road_wet_res, wet, 16.0, 20.0);
        self.road_water_res = advance(self.road_water_res, water, 8.0, 12.0);
    }

    /// scene.js carLightMesh: görünürlük + model·view_proj.
    pub fn set_draw_mask(&mut self, mask: u32) { self.draw_mask = mask; }
    /// Deneysel seçenek maskesi (`?opt=`): yalnız `FrameUniform.dbg.y`'yi
    /// sürer; `0` iken render davranışı değişmez.
    /// `?dark` gece gösterge kümesi: fill = kadran sızma ışığı şiddeti, gauge = LCD rakam çarpanı,
    /// panel = panel/düğme/ibre emissive çarpanı. Gece ağırlıklı (`1 - daylight`); dünya/kabin ışığı değişmez.
    /// `?dark` gece çarpanları (yalnız ışık, doku/albedo değişmez; gece ağırlıklı, gündüz 1):
    /// k = [rakam, panel, ortam, gökyüzü, kabin, pozlama, gama, lamba, gövde, emissive, kabin-lamba].
    pub fn set_dark(&mut self, on: bool, fill: f32, k: &[f32]) {
        self.gauge_fill_k = if on { fill.max(0.0) } else { 0.0 };
        self.write_cabin_fill();
        self.dark_on = on;
        let lim = [(0.5, 6.0), (0.05, 3.0), (0.02, 1.0), (0.05, 1.0), (0.0, 1.0), (0.1, 1.0), (0.5, 1.0), (0.05, 1.0), (0.05, 1.0), (0.5, 12.0), (0.0, 1.0)];
        for i in 0..11 {
            let v = k.get(i).copied().unwrap_or(1.0);
            self.dark[i] = if v.is_finite() { v.clamp(lim[i].0, lim[i].1) } else { 1.0 };
        }
    }

    pub fn set_opt_mask(&mut self, mask: u32) {
        if (self.opt_mask & (8 | 32)) != (mask & (8 | 32)) {
            // `fast` baytı kokpit statik paket sırasını, `cull` (32) kokpit
            // eleme kümesini değiştirir: statik + depth paketleri bayatlar.
            self.car_static_bundles = [None, None];
            self.car_depth_bundles = [None, None];
        }
        self.opt_mask = mask;
    }
    pub fn gpu_profile(&self, on: bool) { self.prof.set_enabled(on); if on { self.prof.reset(); } }
    pub fn gpu_profile_json(&self) -> String { self.prof.json() }


    pub fn set_car_lightmap(&mut self, on: bool, mvp: &[f32; 16]) {
        self.carlight_on = on;
        if on {
            self.queue.write_buffer(&self.carlight_uniform, 0, bytemuck::cast_slice(mvp));
        }
    }

    /// carLightmap.texture: 64×64 RGBA32F (satır 0 = v 0).
    pub fn set_car_lightmap_data(&mut self, d: &[f32]) {
        if d.len() >= 64 * 64 * 4 {
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: &self.carlight_tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                bytemuck::cast_slice(&d[..64 * 64 * 4]),
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(64 * 16), rows_per_image: Some(64) },
                wgpu::Extent3d { width: 64, height: 64, depth_or_array_layers: 1 },
            );
        }
    }

    pub fn set_road_wet(&mut self, wet: f32) {
        self.road_wet = wet.clamp(0.0, 1.0);
    }

    pub fn set_weather_fx(&mut self, rain: f32, wet: f32, water: f32, wiper_phase: f32) {
        self.weather_fx = [rain.clamp(0.0, 1.0), wet.clamp(0.0, 1.0), water.clamp(0.0, 1.0), wiper_phase];
    }

    /// Islaklık sinyali okuması (`weather_fx[1]`, `render_glass_optics` kuru-cam
    /// kararıyla aynı kaynak): pencere-açık kapısı bu değerle çalışır.
    pub fn weather_wet(&self) -> f32 {
        self.weather_fx[1]
    }

    /// Silecek fazı okuması (`weather_fx[3]`): cam girdi durumu bu değerle çalışır.
    pub fn weather_wiper_phase(&self) -> f32 {
        self.weather_fx[3]
    }

    /// GPU pane tablosunu yazar (6 giris). Cizim/dispatch tetiklemez;
    /// kapali kapi (`GLASS_WATER_LIVE = false`) iken yalniz tampon guncellenir.
    pub fn upload_glass_pane_table(&mut self, entries: &[GlassPaneEntry]) {
        if entries.len() != crate::glass_consumer::GLASS_PANE_COUNT { return; }
        self.queue.write_buffer(&self.glass_pane_buf, 0, bytemuck::cast_slice(entries));
        self.glass_pane_count = entries.len() as u32;
    }

    /// Tuketici durumu (tani): kapali kapi + yuklenen pane sayisi.
    /// `GLASS_WATER_LIVE` yalniz tum gercek girdiler bagli ve dogrulanabilir
    /// oldugunda acilir; su an kapali tutulur (gerekceler `glass_optics_status`).
    pub fn glass_consumer_status(&self) -> String {
        serde_json::json!({
            "live": GLASS_WATER_LIVE,
            "paneCount": self.glass_pane_count,
            "traceSize": GLASS_TRACE_SIZE,
            "finalSize": GLASS_FINAL_SIZE,
            "waterSize": GLASS_WATER_SIZE,
        })
        .to_string()
    }

    /// Tipli cam suyu cercevesi (`Engine::step_windscreen` -> su uniformu).
    /// Kaynak yazim sirasi `glass-water.js` `GlassWater.update` (satir 165-197):
    /// `waterDt` (30 Hz kadans adimi, <=0.25) + `waterFading`
    /// (`1 - min(1, max(0, 100*wetness))`) + `waterWipers` (0/1) + 3 dilim +
    /// 3 eski dilim (pane UV, parkta `-2`) + 6 pane ataleti (pane duzlemi,
    /// `clampAccel` +-25). `reset` bu imzada yoktur: ic `glass_water_reset`
    /// bayragi korunur (JS `waterReset`: ilk kare 1, `elapsed > 1` sarsintida
    /// yeniden 1). `field_push`/`carry`: gercek damga hatti baglidir
    /// (`windscreen_particles` CPU simi + `upload_glass_drops` + `glass_drops`
    /// cizimi; `particle-stamp.js` yedegi yok) -> JS `prepare()` sonrasi gibi
    /// `0, 0` yazilir. Sonlu olmayan girdi reddedilir (tampon/golge degismez,
    /// `false` doner); uydurma tamamlama yok. Kapi kapaliyken dispatch
    /// calismaz ama tampon + golge gercektir.
    pub fn set_glass_water_frame(
        &mut self,
        blades: [[f32; 4]; 3],
        old_blades: [[f32; 4]; 3],
        pane_accel: [[f32; 2]; 6],
        dt: f32,
        fading: f32,
        wipers: f32,
    ) -> bool {
        let finite = |v: f32| v.is_finite();
        if !(finite(dt) && dt > 0.0 && dt <= 0.25 && finite(fading) && finite(wipers))
            || !blades.iter().flatten().all(|v| finite(*v))
            || !old_blades.iter().flatten().all(|v| finite(*v))
            || !pane_accel.iter().flatten().all(|v| finite(*v))
        {
            return false;
        }
        let clamp_a = |v: f32| v.clamp(-25.0, 25.0);
        let mut accel4 = [[0.0f32; 4]; 6];
        for (dst, src) in accel4.iter_mut().zip(pane_accel.iter()) {
            dst[0] = clamp_a(src[0]);
            dst[1] = clamp_a(src[1]);
        }
        let faded = fading.clamp(0.0, 1.0);
        let wip = if wipers > 0.5 { 1.0 } else { 0.0 };
        self.glass_water_uniform = GlassWaterUniform {
            header: [
                dt,
                0.0,
                0.0,
                faded,
                0.05 / 30.0,
                0.4 / 30.0,
                self.glass_water_reset,
                wip,
            ],
            blades,
            old_blades,
            pane_accel: accel4,
        };
        self.queue.write_buffer(
            &self.glass_water_uniform_buf,
            0,
            bytemuck::bytes_of(&self.glass_water_uniform),
        );
        self.glass_frame_bound = true;
        true
    }

    /// Tipli iz dilimleri (gercek silecek cercevesi -> iz uniformu).
    /// Baslik korunur (kadans/reset/fading dispatch'e aittir); yalniz
    /// `blades`/`old_blades` tasinir. Sonlu olmayan girdi reddedilir.
    pub fn set_glass_trace_blades(
        &mut self,
        blades: [[f32; 4]; 3],
        old_blades: [[f32; 4]; 3],
    ) -> bool {
        if !blades.iter().flatten().all(|v| v.is_finite())
            || !old_blades.iter().flatten().all(|v| v.is_finite())
        {
            return false;
        }
        self.glass_trace_uniform.blades = blades;
        self.glass_trace_uniform.old_blades = old_blades;
        self.queue.write_buffer(
            &self.glass_trace_uniform_buf,
            0,
            bytemuck::bytes_of(&self.glass_trace_uniform),
        );
        true
    }

    /// Tipli final dilimleri (iz ile ayni sozlesme -> final uniformu).
    pub fn set_glass_final_blades(
        &mut self,
        blades: [[f32; 4]; 3],
        old_blades: [[f32; 4]; 3],
    ) -> bool {
        if !blades.iter().flatten().all(|v| v.is_finite())
            || !old_blades.iter().flatten().all(|v| v.is_finite())
        {
            return false;
        }
        self.glass_final_uniform.blades = blades;
        self.glass_final_uniform.old_blades = old_blades;
        self.queue.write_buffer(
            &self.glass_final_uniform_buf,
            0,
            bytemuck::bytes_of(&self.glass_final_uniform),
        );
        true
    }

    /// Ortam kupu hazirligi (gercek kaynak): `probe.capture` karsiligi
    /// `probe_cube` en az bir tam 6-yuz turunu bitirince hazirdir
    /// (`probe_primed >= 6`; `exposure` kup okumasi da ayni esigi kullanir).
    pub fn probe_ready(&self) -> bool {
        self.probe_primed >= 6
    }

    /// Bagli cerceve durumu (tani, saf veri): golge basligi + bag bayragi.
    /// Piksel iddiasi yok.
    pub fn glass_frame_status(&self) -> String {
        let h = self.glass_water_uniform.header;
        serde_json::json!({
            "live": GLASS_WATER_LIVE,
            "bound": self.glass_frame_bound,
            "dt": h[0],
            "fieldPush": h[1],
            "carry": h[2],
            "fading": h[3],
            "reset": h[6],
            "wipers": h[7],
            "blades": self.glass_water_uniform.blades.to_vec(),
            "oldBlades": self.glass_water_uniform.old_blades.to_vec(),
            "paneAccel": self.glass_water_uniform.pane_accel.iter().map(|a| [a[0], a[1]]).collect::<Vec<_>>(),
            "probeReady": self.probe_ready(),
        })
        .to_string()
    }

    /// Gerçek proxy pane çorbasını yükler (`car_loader::GlassRainPane::proxy_*`
    /// alanlarının birleşimi). Tampon güncelleme kapıdan bağımsızdır (saf
    /// veri); çizim `GLASS_WATER_LIVE` arkasında kalır. Döner: yüklenen indis
    /// sayısı (0 = çizim yok).
    pub fn upload_glass_proxy(
        &mut self,
        pos: &[[f32; 3]],
        nrm: &[[f32; 3]],
        uv: &[[f32; 2]],
        rect: &[[f32; 4]],
        pane: &[[f32; 4]],
        idx: &[u32],
    ) -> u32 {
        let n = pos.len().min(nrm.len()).min(uv.len()).min(rect.len()).min(pane.len());
        let ni = idx.len().min(n as usize);
        if n == 0 || ni == 0 {
            self.glass_optics_count = 0;
            return 0;
        }
        // Düz dilimlerle yaz (bytemuck: [[f32; N]] → &[f32] yeniden yorumlanır).
        let flat = |v: &[f32], buf: &wgpu::Buffer| self.queue.write_buffer(buf, 0, bytemuck::cast_slice(v));
        flat(bytemuck::cast_slice(&pos[..n]), &self.glass_optics_pos_buf);
        flat(bytemuck::cast_slice(&nrm[..n]), &self.glass_optics_nrm_buf);
        flat(bytemuck::cast_slice(&uv[..n]), &self.glass_optics_uv_buf);
        flat(bytemuck::cast_slice(&rect[..n]), &self.glass_optics_rect_buf);
        flat(bytemuck::cast_slice(&pane[..n]), &self.glass_optics_pane_buf);
        self.queue.write_buffer(&self.glass_optics_idx_buf, 0, bytemuck::cast_slice(&idx[..ni]));
        self.glass_optics_count = ni as u32;
        ni as u32
    }

    /// Gerçek damla detayı (`/presets/csp/drops-detail.png` RGBA'sı; JS tarafı
    /// `createImageBitmap` + `NoColorSpace`, `flipY` yok). Referans
    /// `glass-refraction.js`: `RepeatWrapping` + `LinearMipmapLinear` + tam mip
    /// zinciri (`generateMipmaps: true`); zincir `upload_mipped` ile CPU'da
    /// kurulur, optik bağ grubu gerçek görünüme yeniden bağlanır.
    /// Boyut/uzunluk tutmazsa `Err` döner, bayrak ve yer tutucu korunur.
    pub fn set_glass_drop_detail(&mut self, w: u32, h: u32, rgba: &[u8]) -> Result<(), String> {
        if w == 0 || h == 0 || rgba.len() != (w * h * 4) as usize {
            return Err("glass drop detail size mismatch".into());
        }
        let (_tex, view) = upload_mipped(&self.device, &self.queue, "glass-drop-detail", w, h, rgba, false);
        self.glass_drop_detail_view = view;
        let water_view = self.glass_water_tex_read.create_view(&Default::default());
        let trace_view = self.glass_trace_tex_read.create_view(&Default::default());
        let final_view = self.glass_final_tex_read.create_view(&Default::default());
        let probe_view = self.probe_cube.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::Cube),
            ..Default::default()
        });
        self.glass_optics_bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glass-optics-bg"),
            layout: &self.glass_optics_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&water_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&trace_view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&final_view) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&self.glass_drop_detail_view) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&self.glass_capture_view) },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(&probe_view) },
                wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::Sampler(&self.glass_optics_sampler_clamp) },
                wgpu::BindGroupEntry { binding: 7, resource: self.glass_optics_uniform_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 8, resource: wgpu::BindingResource::Sampler(&self.glass_optics_sampler_repeat) },
            ],
        });
        self.glass_drop_detail_real = true;
        Ok(())
    }

    /// Mip zinciri blit: `tex`in 1..mip_count seviyelerini bir onceki seviyeden
    /// `glass_mip.wgsl` tek linear tap ile uretir (2x kutu ortalamasi).
    /// Sira disi cagrilmaz: su `write` damgadan sonra + iz okumadan once,
    /// `trace_read` blurdan sonra + finalden once, `final_read`/`water_read`
    /// kopyadan sonra. `GLASS_WATER_LIVE` arkasinda calisir.
    fn blit_glass_mips(
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        bgl: &wgpu::BindGroupLayout,
        pipeline: &wgpu::RenderPipeline,
        sampler: &wgpu::Sampler,
        tex: &wgpu::Texture,
        _size: u32,
        mip_count: u32,
    ) {
        for level in 1..mip_count {
            let src_view = tex.create_view(&wgpu::TextureViewDescriptor {
                base_mip_level: level - 1,
                mip_level_count: Some(1),
                ..Default::default()
            });
            let dst_view = tex.create_view(&wgpu::TextureViewDescriptor {
                base_mip_level: level,
                mip_level_count: Some(1),
                ..Default::default()
            });
            let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("glass-mip-bg"),
                layout: bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&src_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(sampler),
                    },
                ],
            });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("glass-mip"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &dst_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &bg, &[]);
            pass.draw(0..3, 0..1);
        }
    }

    /// Proxy optik geçidi (tanı): kapı + yüklenen indis + eksik girdiler.
    /// `GLASS_WATER_LIVE` kapalıyken çizim/HDR kopyası çalışmaz; `missing`
    /// listesi `glass_consumer::OPTICS_GATE_ITEMS` sırasıyla kapıyı kapalı
    /// tutan ilk gerekçeden başlar (hepsi açıkça yazılır, "tamam" denmez).
    pub fn glass_optics_status(&self) -> String {
        // Canlı kodda bağlı olanlar: proxy mesh/UV (yüklenen indis),
        // optics pipeline (kurulu), HDR capture (hedef mevcut), sampler bağları,
        // su/iz/final mip zinciri (`glass_mip.wgsl` blit + render sırası bağlı).
        // Gercek kaynakla izlenenler: dilim/atalet (`glass_frame_bound`,
        // tipli cerceve yazilinca acar), probe (`probe_ready`, 6-yuz turu).
        // `drop detail` `set_glass_drop_detail` ile gerçek
        // `drops-detail.png` RGBA'sı yüklenince açılır.
        let proxy_ok = self.glass_optics_count > 0;
        // Gercek kaynaklar: dilim/atalet = tipli cerceve baglandi mi
        // (`set_glass_water_frame` sonlu veri); probe = en az bir tam 6-yuz
        // turu bitti mi (`probe_ready`). Ikisi de henuz saglanmadiysa kapali
        // kalir; uydurma `true` yok.
        let gate = crate::glass_consumer::optics_gate(&[
            ("proxy mesh", proxy_ok),
            ("rainUV/rect", proxy_ok),
            ("optics pipeline", true),
            ("HDR capture", true),
            ("drop detail", self.glass_drop_detail_real),
            ("mip chain", true),
            ("blade/accel", self.glass_frame_bound),
            ("env probe", self.probe_ready()),
        ]);
        serde_json::json!({
            "live": GLASS_WATER_LIVE,
            "indexCount": self.glass_optics_count,
            "gateReady": gate.ready,
            "missing": gate.missing,
            "missingAll": crate::glass_consumer::OPTICS_GATE_ITEMS.iter().map(|(k, why)| format!("{k}: {why}")).collect::<Vec<_>>(),
        })
        .to_string()
    }

    /// Proxy optik geçişi (`glass-refraction.js` `render` karşılığı).
    /// Sıra: çözülmüş HDR → `glass_capture_tex` kopyası (ekran koordinatı
    /// 1:1 korunur) → proxy camlar ana derinliğe karşı `Load` ile çizilir
    /// (`autoClear = false` karşılığı).
    /// Kapı kapalı (`GLASS_WATER_LIVE = false`) veya proxy boşken veya kuru
    /// camda erken dönülür: kopya + çizim kesinlikle çalışmaz. Kuru-cam kararı
    /// JS ile aynı kaynaktan gelir (`wet` sinyali: `weather_fx[1] > .02`).
    pub fn render_glass_optics(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        view: Mat4,
        view_proj: Mat4,
        car_model: Mat4,
    ) {
        if !GLASS_WATER_LIVE || self.glass_optics_count == 0 {
            return;
        }
        if self.weather_fx[1] <= 0.02 && self.weather_fx[0] <= 0.02 {
            return;
        }
        let (w, h) = (self.rain3d_size.0.max(1), self.rain3d_size.1.max(1));
        self.queue.write_buffer(
            &self.glass_optics_uniform_buf,
            0,
            bytemuck::bytes_of(&crate::glass_consumer::GlassOpticsUniform {
                resolution: [w as f32, h as f32],
                scene_rain: self.weather_fx[0],
                fading_inv: (100.0 * self.weather_fx[1]).clamp(0.0, 1.0),
                detail_scale: [25.0 / 1.5083317, 0.0, 0.0, 0.0],
                view_proj: view_proj.to_cols_array_2d(),
                view: view.to_cols_array_2d(),
                model: car_model.to_cols_array_2d(),
                camera_world: view.inverse().to_cols_array_2d(),
            }),
        );
        // Çözülmüş HDR'nin kopyası (optik `uGlassScene` karşılığı).
        encoder.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo { texture: &self.hdr_resolve_tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyTextureInfo { texture: &self.glass_capture_tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        // Proxy camlar ana geçişin derinlik tamponuna karşı çizilir.
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("glass-optics"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.hdr_resolve_view,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.depth_view,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store }),
                stencil_ops: None,
            }),
            timestamp_writes: self.prof.rp("glass-optics"),
            occlusion_query_set: None,
        });
        pass.set_pipeline(&self.glass_optics_pipeline);
        pass.set_bind_group(0, &self.glass_optics_bg, &[]);
        pass.set_vertex_buffer(0, self.glass_optics_pos_buf.slice(..));
        pass.set_vertex_buffer(1, self.glass_optics_nrm_buf.slice(..));
        pass.set_vertex_buffer(2, self.glass_optics_uv_buf.slice(..));
        pass.set_vertex_buffer(3, self.glass_optics_rect_buf.slice(..));
        pass.set_vertex_buffer(4, self.glass_optics_pane_buf.slice(..));
        pass.set_index_buffer(self.glass_optics_idx_buf.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..self.glass_optics_count, 0, 0..1);
    }

    /// Gercel `wiperDirt` yuklemesi: `WindscreenParticles` sim ciktisi
    /// (256 `R32Float` kir texeli). Tuketici kapisi (`GLASS_WATER_LIVE`) buna
    /// bagli degildir; sim calismadan once doku sifir kalir.
    pub fn set_glass_wiper_dirt(&mut self, dirt: &[f32; 256]) {
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &self.glass_wiper_dirt_tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            bytemuck::cast_slice(dirt),
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(256 * 4), rows_per_image: Some(1) },
            wgpu::Extent3d { width: 256, height: 1, depth_or_array_layers: 1 },
        );
    }

    /// pfxWindscreen `pack()` ciktisini damga instance tamponlarina yukler.
    /// Kaynak duzen `windscreen-drops.js` `update()` + `windscreen-particles.js`
    /// `pack()`: rect/center/axis/radius/data/misc, `velocity_scale = 1.5`
    /// cagiran tarafta (`Engine::step_windscreen`) verilir. Bos dilimler
    /// (`count = 0`) cizim yapmaz. Tampon guncelleme kapidan bagimsizdir;
    /// cizim `GLASS_WATER_LIVE` arkasinda kalir.
    pub fn upload_glass_drops(
        &mut self,
        rect: &[f32],
        center: &[f32],
        axis: &[f32],
        radius: &[f32],
        data: &[f32],
        misc: &[f32],
    ) {
        let n = (center.len() / 2)
            .min(rect.len() / 4)
            .min(axis.len() / 2)
            .min(radius.len() / 2)
            .min(data.len() / 4)
            .min(misc.len() / 4)
            .min(GLASS_DROPS_MAX_INSTANCES);
        if n == 0 {
            self.glass_drops_count = 0;
            return;
        }
        self.queue.write_buffer(&self.glass_drops_rect_buf, 0, bytemuck::cast_slice(&rect[..n * 4]));
        self.queue.write_buffer(&self.glass_drops_center_buf, 0, bytemuck::cast_slice(&center[..n * 2]));
        self.queue.write_buffer(&self.glass_drops_axis_buf, 0, bytemuck::cast_slice(&axis[..n * 2]));
        self.queue.write_buffer(&self.glass_drops_radius_buf, 0, bytemuck::cast_slice(&radius[..n * 2]));
        self.queue.write_buffer(&self.glass_drops_data_buf, 0, bytemuck::cast_slice(&data[..n * 4]));
        self.queue.write_buffer(&self.glass_drops_misc_buf, 0, bytemuck::cast_slice(&misc[..n * 4]));
        self.glass_drops_count = n as u32;
    }

    /// Damga teshisi: yuklenen instance sayisi + kapi. Piksel iddiasi yok.
    pub fn glass_drops_status(&self) -> String {
        serde_json::json!({
            "live": GLASS_WATER_LIVE,
            "count": self.glass_drops_count,
            "max": GLASS_DROPS_MAX_INSTANCES,
        })
        .to_string()
    }

    /// scene.js: starMap (Pure stars-2k) + nebulaMap (makeNebulaTexture); ham RGBA, flipY=false.
    pub fn set_sky_textures(&mut self, sw: u32, sh: u32, stars: &[u8], nw: u32, nh: u32, nebula: &[u8], mw: u32, mh: u32, moon: &[u8]) {
        if sw > 0 && stars.len() >= (sw * sh * 4) as usize {
            self.sky_star_view = upload_mipped(&self.device, &self.queue, "sky-stars", sw, sh, stars, false).1;
            self.sky_stars[2] = 1.0;
        }
        if nw > 0 && nebula.len() >= (nw * nh * 4) as usize {
            self.sky_nebula_view = upload_mipped(&self.device, &self.queue, "sky-nebula", nw, nh, nebula, false).1;
            self.sky_stars[3] = 1.0;
        }
        if mw > 0 && moon.len() >= (mw * mh * 4) as usize {
            // scene.js moonMap: moon-normals.png, NoColorSpace (doğrusal), flipY=false
            self.sky_moon_view = upload_mipped(&self.device, &self.queue, "sky-moon", mw, mh, moon, false).1;
        }
        self.sky_bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sky-bg"),
            layout: &self.sky_bgl,
            entries: &sky_entries(&self.sky_uniform_buf, &self.sky_star_view, &self.sky_nebula_view, &self.sky_moon_view, &self.sky_sampler, &self.sky_cloud_noise_view, &self.cloud_sampler),
        });
        for m in self.mirrors.iter_mut() {
            m.sky_bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("mirror-sky-bg"),
                layout: &self.sky_bgl,
                entries: &sky_entries(&m.sky_uniform_buf, &self.sky_star_view, &self.sky_nebula_view, &self.sky_moon_view, &self.sky_sampler, &self.sky_cloud_noise_view, &self.cloud_sampler),
            });
        }
    }

    /// Pure SkyCloudV2 atlası (RGBA8 2D) ve 3D gürültü (RGBA8) — manifest ölçüleriyle.
    pub fn set_clouds_v2_assets(&mut self, atlas: &[u8], aw: u32, ah: u32, noise: &[u8], nw: u32, nh: u32, nd: u32) -> Result<(), String> {
        if atlas.len() != (aw * ah * 4) as usize || noise.len() != (nw * nh * nd * 4) as usize {
            return Err("clouds-v2 asset size mismatch".into());
        }
        let make = |label: &str, size: wgpu::Extent3d, dim: wgpu::TextureDimension, data: &[u8], w: u32, h: u32| {
            let tex = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label), size, mip_level_count: 1, sample_count: 1, dimension: dim,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST, view_formats: &[],
            });
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: &tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                data,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(h) },
                size,
            );
            tex.create_view(&Default::default())
        };
        let atlas_view = make("clouds-v2-atlas", wgpu::Extent3d { width: aw, height: ah, depth_or_array_layers: 1 }, wgpu::TextureDimension::D2, atlas, aw, ah);
        let noise_view = make("clouds-v2-noise3d", wgpu::Extent3d { width: nw, height: nh, depth_or_array_layers: nd }, wgpu::TextureDimension::D3, noise, nw, nh);
        let c = &mut self.clouds_v2;
        c.bind_group = Some(self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("clouds-v2-bg"),
            layout: &c.bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: c.uniform_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&atlas_view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&c.sampler_atlas) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&noise_view) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::Sampler(&c.sampler_noise) },
            ],
        }));
        Ok(())
    }

    /// Kare başına: `uniforms` = 10 x vec4, `instances` = count x 32 float.
    pub fn set_clouds_v2(&mut self, count: u32, uniforms: &[f32], instances: &[f32]) {
        let n = (count as u64).min(CLOUDS_V2_MAX) as usize;
        if uniforms.len() < 40 || instances.len() < n * CLOUDS_V2_FLOATS as usize { self.clouds_v2.count = 0; return; }
        self.queue.write_buffer(&self.clouds_v2.uniform_buf, 0, bytemuck::cast_slice(&uniforms[..40]));
        if n > 0 {
            self.queue.write_buffer(&self.clouds_v2.instance_buf, 0, bytemuck::cast_slice(&instances[..n * CLOUDS_V2_FLOATS as usize]));
        }
        self.clouds_v2.count = n as u32;
    }

    /// Pure Clouds V2 gürültü dokusu (/presets/csp/puddles.dds) — scene.js loadCloudNoise ile birebir
    pub fn set_cloud_noise_dds(&mut self, bytes: &[u8]) -> Result<(), String> {
        let dds = parse_dds(bytes, false)?;
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("pure-cloud-noise"),
            size: wgpu::Extent3d { width: dds.width, height: dds.height, depth_or_array_layers: 1 },
            mip_level_count: dds.mip_count,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: dds.format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let mut cursor = dds.data_offset;
        let mut w = dds.width;
        let mut h = dds.height;
        for mip in 0..dds.mip_count {
            let bw = w.div_ceil(dds.block_size);
            let bh = h.div_ceil(dds.block_size);
            let bpr = bw * dds.bytes_per_block;
            let mip_bytes = (bpr * bh) as usize;
            if cursor + mip_bytes > bytes.len() { break; }
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &tex,
                    mip_level: mip,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &bytes[cursor..cursor + mip_bytes],
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bpr),
                    rows_per_image: Some(bh),
                },
                wgpu::Extent3d {
                    width: bw * dds.block_size,
                    height: bh * dds.block_size,
                    depth_or_array_layers: 1,
                },
            );
            cursor += mip_bytes;
            w = (w / 2).max(1);
            h = (h / 2).max(1);
        }
        self.sky_cloud_noise_view = tex.create_view(&Default::default());
        self.road_detail_view = self.sky_cloud_noise_view.clone();
        for tile in self.tiles.values_mut() {
            for bundle in &mut tile.bundles { bundle.take(); }
            for cache in &mut tile.partial { cache.take(); }
        }
        self.road_bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("road-bg"),
            layout: &self.road_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&self.rain_map_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.rain_map_sampler) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&self.road_detail_view) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&self.cloud_sampler) },
            ],
        });
        self.sslr_detail_bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sslr-detail-bg"),
            layout: &self.sslr_detail_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&self.sky_cloud_noise_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.cloud_sampler) },
            ],
        });
        self.sky_clouds.thickness[3] = 1.0;
        self.sky_bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sky-bg"),
            layout: &self.sky_bgl,
            entries: &sky_entries(&self.sky_uniform_buf, &self.sky_star_view, &self.sky_nebula_view, &self.sky_moon_view, &self.sky_sampler, &self.sky_cloud_noise_view, &self.cloud_sampler),
        });
        for m in self.mirrors.iter_mut() {
            m.sky_bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("mirror-sky-bg"),
                layout: &self.sky_bgl,
                entries: &sky_entries(&m.sky_uniform_buf, &self.sky_star_view, &self.sky_nebula_view, &self.sky_moon_view, &self.sky_sampler, &self.sky_cloud_noise_view, &self.cloud_sampler),
            });
        }
        Ok(())
    }

    pub fn set_sky_clouds(&mut self, v: &[f32]) {
        if v.len() < 52 { return; }
        let has_noise = self.sky_clouds.thickness[3];
        let v4 = |i: usize| [v[i], v[i + 1], v[i + 2], v[i + 3]];
        self.sky_clouds = CloudUniform {
            wind_mat0: v4(0),
            wind_mat1: v4(4),
            wind_alt_mat0: v4(8),
            wind_alt_mat1: v4(12),
            mask_boost: v4(16),
            mask_shift: v4(20),
            thickness: [v[24], v[25], v[26], has_noise],
            ambient_color: v4(28),
            sun_color: v4(32),
            sun_dir: v4(36),
            wind_mask_offset: v4(40),
            thunder_dir: v4(44),
            thunder_color: v4(48),
        };
    }

    pub fn set_sky_stars(&mut self, star_brightness: f32, nebula_amount: f32) {
        self.sky_stars[0] = star_brightness;
        self.sky_stars[1] = nebula_amount;
    }

    pub fn set_exposure_env(&mut self, ambient: f32, up_visibility: f32) {
        self.exposure_ambient = ambient.max(0.0);
        self.exposure_up_vis = up_visibility.clamp(0.0, 1.0);
    }

    pub fn set_post_debug(&mut self, fxaa: bool, fsr: bool) {
        self.post_debug = [fxaa as u8 as f32, fsr as u8 as f32];
        self.set_post_profile(&[]);
    }

    pub fn set_post_profile(&mut self, values: &[f32]) {
        for (i, value) in values.iter().take(32).enumerate() {
            self.post_profile[i / 4][i % 4] = *value;
        }
        if values.len() >= 36 {
            self.post_gpu_tone_scale = [values[32], values[33], values[34], values[35]];
        }
        if values.len() >= 40 {
            self.post_gpu_flags = [values[36], values[37], values[38], values[39]];
        }
        self.queue.write_buffer(
            &self.post_uniform_buf,
            0,
            bytemuck::bytes_of(&PostUniform {
                texel_size: [1.0 / self.bloom_w as f32, 1.0 / self.bloom_h as f32, 1.35, 0.42],
                profile: self.post_profile,
                out_size: [self.config.width as f32, self.config.height as f32, self.post_debug[0], self.post_debug[1]],
                gpu_tone_scale: self.post_gpu_tone_scale,
                gpu_flags: self.post_gpu_flags,
                inv_view_proj: Mat4::IDENTITY.to_cols_array_2d(),
                prev_view_proj: self.prev_view_proj.to_cols_array_2d(),
                camera_pos: [0.0, 0.0, 0.0, 0.035],
                post_fx: [self.weather_fx[0], self.weather_fx[1], 0.0, 0.0],
                fog_color: [0.0; 4],
                proj: self.post_proj.to_cols_array_2d(),
                inv_proj: self.post_proj.inverse().to_cols_array_2d(),
                view: Mat4::IDENTITY.to_cols_array_2d(),
                cam_world: Mat4::IDENTITY.to_cols_array_2d(),
                sslr: [0.0; 4],
                sslr_origin: [0.0; 4],
                haze_world: Mat4::IDENTITY.to_cols_array_2d(),
                haze: [0.0; 4],
                dark_post: [0.0; 4],
                needle_seg: [[0.0; 4]; 4],
                needle_w: [[0.0; 4]; 4],
            }),
        );
    }

    pub fn internal_height(&self) -> u32 {
        self.rain3d_size.1
    }

    pub fn aspect(&self) -> f32 {
        self.config.width as f32 / self.config.height.max(1) as f32
    }

    pub fn register_materials(&mut self, list: Vec<serde_json::Value>) -> Result<(), serde_json::Error> {
        let (aliases, defs) = canonical_materials(list)?;
        self.tiles.clear();
        self.material_aliases = aliases;
        self.material_defs = defs;
        self.material_uses.clear();
        self.materials.clear();
        self.textures.clear();
        Ok(())
    }

    pub fn mark_car_display_texture(&mut self, id: u32) {
        self.display_tex_ids.insert(id);
    }

    pub fn upload_car_rgba_texture(&mut self, id: u32, width: u32, height: u32, rgba: &[u8], srgb: bool) {
        if width == 0 || height == 0 || rgba.len() < (width * height * 4) as usize {
            return;
        }
        let data = &rgba[..(width * height * 4) as usize];
        // Canlı sayaç yazıları ve Pioneer ekranı (referans: CanvasTexture, LinearFilter, mip yok): tek seviye, yerinde güncelle.
        if self.display_tex_ids.contains(&id) {
            if let Some((existing_tex, _, ew, eh)) = self.car_textures.get(&id) {
                if *ew == width && *eh == height {
                    self.queue.write_texture(
                        wgpu::TexelCopyTextureInfo { texture: existing_tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                        data,
                        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(width * 4), rows_per_image: Some(height) },
                        wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                    );
                    return;
                }
            }
            let tex = self.device.create_texture_with_data(
                &self.queue,
                &wgpu::TextureDescriptor {
                    label: Some(&format!("car-display-{id}")),
                    size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: if srgb { wgpu::TextureFormat::Rgba8UnormSrgb } else { wgpu::TextureFormat::Rgba8Unorm },
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                },
                wgpu::util::TextureDataOrder::LayerMajor,
                data,
            );
            let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
            self.car_textures.insert(id, (tex, view, width, height));
            return;
        }
        let (tex, view) = upload_mipped(&self.device, &self.queue, &format!("car-tex-{id}"), width, height, data, srgb);
        self.car_textures.insert(id, (tex, view, width, height));
    }

    /// Cache an unskinned GLB texture so a remote skin never falls back to local texels.
    pub fn upload_car_base_rgba_texture(&mut self, id: u32, width: u32, height: u32, rgba: &[u8], srgb: bool) {
        if width == 0 || height == 0 || rgba.len() < (width * height * 4) as usize {
            return;
        }
        let data = &rgba[..(width * height * 4) as usize];
        let (tex, view) = upload_mipped(&self.device, &self.queue, &format!("car-base-tex-{id}"), width, height, data, srgb);
        self.car_base_textures.insert(id, (tex, view, width, height));
    }

    pub fn mark_car_local_skin_override(&mut self, id: u32) {
        self.car_local_override_tex_ids.insert(id);
    }

    fn remote_base_texture_view(&self, id: i32) -> Option<&wgpu::TextureView> {
        if id < 0 || self.display_tex_ids.contains(&(id as u32)) {
            return None;
        }
        self.car_base_textures
            .get(&(id as u32))
            .or_else(|| (!self.car_local_override_tex_ids.contains(&(id as u32))).then(|| self.car_textures.get(&(id as u32))).flatten())
            .map(|entry| &entry.1)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_car_material(
        &mut self,
        id: u32,
        base_color: [f32; 4],
        emissive: [f32; 3],
        roughness: f32,
        metallic: f32,
        alpha_test: f32,
        double_sided: bool,
        transparent: bool,
        is_glass: bool,
        decal_mode: f32, // 0 kapalı, 1 skin3 çıkartma (AOBODY3), 2 çıkartma-detay karışımı (corbonHOOD)
        paint_color: [f32; 3],
        tex_id: i32,
        detail_tex_id: i32,
        normal_tex_id: i32,
        mr_tex_id: i32,
        detail_repeat: f32,
        detail_amount: f32,
        is_interior: bool,
        mirror_idx: i32,
        lamp_kind: u8,
        lamp_unmasked: bool,
        unlit: bool,
        glass_optics: [f32; 4],
        glass_tint: [f32; 4],
        cabin_receiver: bool,
        polygon_offset: bool,
    ) {
        let is_mirror = mirror_idx >= 0 && (mirror_idx as usize) < self.mirrors.len();
        let display = tex_id >= 0 && self.display_tex_ids.contains(&(tex_id as u32));
        let (view, samp): (&wgpu::TextureView, &wgpu::Sampler) = if is_mirror {
            (&self.mirrors[mirror_idx as usize].color_view, &self.mirror_sampler)
        } else {
            let v = if tex_id >= 0 {
                self.car_textures.get(&(tex_id as u32)).map(|t| &t.1).unwrap_or(&self.white_view)
            } else {
                &self.white_view
            };
            (v, if display { &self.display_sampler } else { &self.sampler })
        };
        let is_rear_display = detail_tex_id == -9 && self.mirrors.len() > 9;
        let detail_view = if is_rear_display {
            &self.mirrors[9].color_view
        } else if detail_tex_id >= 0 {
            self.car_textures.get(&(detail_tex_id as u32)).map(|t| &t.1).unwrap_or(&self.white_view)
        } else {
            &self.white_view
        };
        let normal_opt = if normal_tex_id >= 0 {
            self.car_textures.get(&(normal_tex_id as u32)).map(|t| &t.1)
        } else {
            None
        };
        let mr_opt = if mr_tex_id >= 0 {
            self.car_textures.get(&(mr_tex_id as u32)).map(|t| &t.1)
        } else {
            None
        };
        let uni = CarMaterialUniform {
            base_color,
            emissive: [emissive[0], emissive[1], emissive[2], roughness],
            pbr: [
                metallic,
                alpha_test,
                decal_mode,
                if is_mirror { (mirror_idx + 1) as f32 } else { 0.0 },
            ],
            paint: [paint_color[0], paint_color[1], paint_color[2], if is_glass { 1.0 } else { 0.0 }],
            detail: [
                detail_repeat.max(1.0),
                if detail_tex_id >= 0 { detail_amount } else { 0.0 },
                if is_interior { 1.0 } else { 0.0 },
                if cabin_receiver { 1.0 } else { 0.0 },
            ],
            flags: [
                if normal_opt.is_some() { 1.0 } else { 0.0 },
                if mr_opt.is_some() { 1.0 } else { 0.0 },
                lamp_kind as f32,
                if is_rear_display {
                    3.0
                } else if unlit && display && transparent {
                    4.0 // Canvas glyphs on the instrument LCDs
                } else if unlit {
                    2.0
                } else if lamp_unmasked {
                    1.0
                } else {
                    0.0
                },
            ],
            glass_optics,
            glass_tint,
        };
        let buf = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(&format!("car-mat-{id}")),
            contents: bytemuck::bytes_of(&uni),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(&format!("car-mat-bg-{id}")),
            layout: &self.car_mat_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(samp) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(detail_view) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(normal_opt.unwrap_or(&self.white_view)) },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(mr_opt.unwrap_or(&self.white_view)) },
            ],
        });
        // Uzak-araç tonsuz taban: car_loader gövde-dışı malzemelerde renksiz
        // tabanı `paint_color` (mat.paint.rgb) ile taşır; shader yerelde onu
        // okumaz. Gövde (decal) ve camda boya/cam anlamı korunur.
        let is_body_decal = decal_mode > 0.5 && decal_mode < 1.5;
        let remote_base = if is_body_decal || is_glass {
            base_color
        } else {
            [paint_color[0], paint_color[1], paint_color[2], base_color[3]]
        };
        self.car_materials.insert(
            id,
            GpuCarMaterial {
                lit_surface: (!is_mirror && !unlit && !is_rear_display).then_some(cabin_receiver),
                solid: alpha_test <= 0.0 && lamp_kind != 15 && !transparent && !is_glass,
                bind_group,
                double_sided,
                transparent: transparent || is_glass,
                is_glass,
                is_mirror,
                is_interior,
                polygon_offset,
                tex_id,
                detail_tex_id,
                normal_tex_id,
                mr_tex_id,
                base_uniform: uni,
                remote_base,
            },
        );
        // Her uzak malzeme kendi yedek grubunu alır; mat.bind_group'a
        // düşmek yerel skin dokularını uzaktaki araca sızdırır.
        if !is_mirror {
            let mut patched = uni;
            patched.base_color = remote_base;
            if is_body_decal { patched.pbr[1] = 0.0; }
            let fallback_main = if is_body_decal { &self.transparent_view } else { self.remote_base_texture_view(tex_id).unwrap_or(&self.white_view) };
            let fallback_detail = if detail_tex_id == -9 { None } else { self.remote_base_texture_view(detail_tex_id) };
            let fallback_normal = self.remote_base_texture_view(normal_tex_id);
            let fallback_mr = self.remote_base_texture_view(mr_tex_id);
            if fallback_detail.is_none() { patched.detail[1] = 0.0; }
            patched.flags[0] = if fallback_normal.is_some() { 1.0 } else { 0.0 };
            patched.flags[1] = if fallback_mr.is_some() { 1.0 } else { 0.0 };
            let fbuf = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(&format!("car-mat-fallback-{id}")),
                contents: bytemuck::bytes_of(&patched),
                usage: wgpu::BufferUsages::UNIFORM,
            });
            let fbg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(&format!("car-mat-fallback-bg-{id}")),
                layout: &self.car_mat_bgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: fbuf.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(fallback_main) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(samp) },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(fallback_detail.unwrap_or(&self.white_view)) },
                    wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(fallback_normal.unwrap_or(&self.white_view)) },
                    wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(fallback_mr.unwrap_or(&self.white_view)) },
                ],
            });
            self.remote_fallback_mat_bgs.insert(id, fbg);
        }
        self.car_gen = self.car_gen.wrapping_add(1);
    }

    /// Remote headlight state for multiplayer visual parity (road/walls/traffic/player car).
    pub fn set_remote_headlight(&mut self, pos: Vec3, dir: Vec3, half_width: f32, power: f32) {
        let d = if dir.length_squared() > 1e-8 { dir.normalize() } else { Vec3::NEG_Z };
        self.remote_hl_pos = [pos.x, pos.y, pos.z, power.max(0.0)];
        self.remote_hl_dir = [d.x, d.y, d.z, half_width.max(0.05)];
    }

    /// Upload one exact remote R35 skin texture (`linear` = Unorm, else sRGB).
    /// Mipmaps match `upload_car_rgba_texture` / `upload_car_rgba_linear`.
    pub fn upload_remote_skin_texture(&mut self, skin_id: &str, tex_id: u32, w: u32, h: u32, data: &[u8], linear: bool) {
        if w == 0 || h == 0 || data.len() < (w * h * 4) as usize {
            return;
        }
        let bytes = &data[..(w * h * 4) as usize];
        let srgb = !linear;
        let (tex, view) = upload_mipped(&self.device, &self.queue, &format!("remote-skin-{skin_id}-{tex_id}"), w, h, bytes, srgb);
        let skin = self.remote_skins.entry(skin_id.to_string()).or_insert_with(|| RemoteSkin {
            textures: HashMap::new(),
            mat_bind_groups: HashMap::new(),
            built: false,
            built_gen: 0,
        });
        skin.textures.insert(tex_id, (tex, view));
        // New texture may unlock more overrides; drop stale groups for this skin.
        skin.mat_bind_groups.clear();
        skin.built = false;
        // Yükleme sürerken de grupları taze tut: kaplama bitmeden atanan
        // uzak araç yerli çıkartma yerine düz boyayla çizilir (kademeli kaplama).
        self.refresh_remote_skin_groups(skin_id);
    }

    /// Rebuild per-material bind groups for a remote skin from the textures
    /// uploaded so far + current car materials. `built` bayrağına dokunmaz:
    /// hem yükleme sırasındaki kademeli yenileme (`upload_remote_skin_texture`,
    /// kaplama bitmeden düz boya) hem de `car_gen` değişimindeki sessiz
    /// yenileme bunu kullanır.
    fn refresh_remote_skin_groups(&mut self, skin_id: &str) {
        let gen = self.car_gen;
        // Collect first to avoid borrow conflicts below.
        let mats: Vec<(u32, CarMaterialUniform, [f32; 4], i32, i32, i32, i32, bool)> = self
            .car_materials
            .iter()
            .filter(|(id, mat)| {
                // The remote render paths draw exterior opaque parts (0,34..40)
                // plus exterior transparent/glass parts (0,40) only.
                self.car_meshes.iter().any(|mesh| {
                    if mesh.material_id != **id { return false; }
                    if matches!(mesh.part_group, 0 | 34..=40)
                        && !mat.is_interior && !mat.is_mirror
                        && !mat.transparent && !mat.is_glass
                    {
                        return true;
                    }
                    matches!(mesh.part_group, 0 | 40)
                        && !mat.is_interior && !mat.is_mirror
                        && (mat.transparent || mat.is_glass)
                })
            })
            .map(|(id, m)| (*id, m.base_uniform, m.remote_base, m.tex_id, m.detail_tex_id, m.normal_tex_id, m.mr_tex_id, m.is_mirror))
            .collect();
        for (mat_id, uni, remote_base, tex_id, detail_tex_id, normal_tex_id, mr_tex_id, is_mirror) in mats {
            if is_mirror {
                continue;
            }
            // Uzak grup her malzemede kurulur; eksik skin-override için
            // aşağıda özgün GLB dokusu (veya güvenli nötr) seçilir.
            let is_body_decal = uni.pbr[2] > 0.5 && uni.pbr[2] < 1.5;
            // Düz-boya yedeğinde alfa kesme kapalı olmalı; yoksa şeffaf
            // doku gövdeyi deler (görünmez uzak araç). Yerli cmSkin tonu ASLA
            // kopyalanmaz: tonsuz `remote_base` kullanılır (deri/trim/plastik
            // yerli tonu uzak arabaya sızmaz).
            let mut patched = uni;
            patched.base_color = remote_base;
            if is_body_decal {
                patched.pbr[2] = 1.0;
                if tex_id < 0 || self.remote_skins.get(skin_id).is_none_or(|s| !s.textures.contains_key(&(tex_id as u32))) {
                    patched.pbr[1] = 0.0;
                }
            }
            let bg = {
                let skin = self.remote_skins.get(skin_id).expect("skin exists");
                let pick = |id: i32| -> &wgpu::TextureView {
                    if id == -9 {
                        // Rear display/mirror content belongs to this client, not the peer.
                        return &self.white_view;
                    }
                    let key = (id >= 0).then_some(id as u32);
                    let peer = key.and_then(|k| skin.textures.get(&k));
                    let original = key.and_then(|k| self.car_base_textures.get(&k));
                    let embedded = key.and_then(|k| self.car_textures.get(&k));
                    match remote_texture_source(
                        id,
                        is_body_decal && id == tex_id,
                        peer.is_some(),
                        original.is_some(),
                        embedded.is_some(),
                        key.is_some_and(|k| self.car_local_override_tex_ids.contains(&k)),
                        key.is_some_and(|k| self.display_tex_ids.contains(&k)),
                    ) {
                        RemoteTextureSource::Peer => &peer.expect("peer source").1,
                        RemoteTextureSource::TransparentBody => &self.transparent_view,
                        RemoteTextureSource::OriginalBase => &original.expect("base source").1,
                        RemoteTextureSource::EmbeddedBase => &embedded.expect("embedded source").1,
                        RemoteTextureSource::Neutral => &self.white_view,
                    }
                };
                let (v_main, v_detail, v_normal, v_mr) = (pick(tex_id), pick(detail_tex_id), pick(normal_tex_id), pick(mr_tex_id));
                let base_has_detail = detail_tex_id >= 0 && self.remote_base_texture_view(detail_tex_id).is_some();
                let remote_has_detail = detail_tex_id >= 0 && skin.textures.contains_key(&(detail_tex_id as u32));
                if detail_tex_id < 0 || detail_tex_id == -9 || (!base_has_detail && !remote_has_detail) { patched.detail[1] = 0.0; }
                let base_has_normal = normal_tex_id >= 0 && self.remote_base_texture_view(normal_tex_id).is_some();
                if normal_tex_id < 0 || (!base_has_normal && !skin.textures.contains_key(&(normal_tex_id as u32))) { patched.flags[0] = 0.0; }
                let base_has_mr = mr_tex_id >= 0 && self.remote_base_texture_view(mr_tex_id).is_some();
                if mr_tex_id < 0 || (!base_has_mr && !skin.textures.contains_key(&(mr_tex_id as u32))) { patched.flags[1] = 0.0; }
                let buf = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some(&format!("remote-skin-{skin_id}-mat-{mat_id}")),
                    contents: bytemuck::bytes_of(&patched),
                    usage: wgpu::BufferUsages::UNIFORM,
                });
                self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some(&format!("remote-skin-{skin_id}-bg-{mat_id}")),
                    layout: &self.car_mat_bgl,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: buf.as_entire_binding() },
                        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(v_main) },
                        wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                        wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(v_detail) },
                        wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(v_normal) },
                        wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(v_mr) },
                    ],
                })
            };
            if let Some(skin) = self.remote_skins.get_mut(skin_id) {
                skin.mat_bind_groups.insert(mat_id, bg);
            }
        }
        if let Some(skin) = self.remote_skins.get_mut(skin_id) {
            skin.built_gen = gen;
        }
    }

    /// Build per-material groups for a remote skin: peer override, original
    /// GLB base texture, untouched embedded base, then neutral. Local-skin
    /// texels are never selected. Missing body AOBODY3 binds transparent so
    /// `mix(remote_paint, tex, 0)` keeps the remote car's flat paint.
    /// Invalidates `remote_car_bundles` so the new skin takes effect.
    pub fn build_remote_skin(&mut self, skin_id: &str) {
        let skin_entry = self.remote_skins.entry(skin_id.to_string()).or_insert_with(|| RemoteSkin {
            textures: HashMap::new(),
            mat_bind_groups: HashMap::new(),
            built: false,
            built_gen: 0,
        });
        skin_entry.mat_bind_groups.clear();
        self.refresh_remote_skin_groups(skin_id);
        if let Some(skin) = self.remote_skins.get_mut(skin_id) {
            skin.built = true;
        }
        for (b, g) in self.remote_car_bundles.iter_mut().zip(self.remote_car_gen.iter_mut()) {
            *b = None;
            // Yeniden kurulumu tembel `car_gen` karşılaştırmasına bırakma:
            // paketler bir sonraki karede mutlaka yeniden yazılır.
            *g = u64::MAX;
        }
    }

    pub fn has_remote_skin(&self, skin_id: &str) -> bool {
        self.remote_skins.get(skin_id).map_or(false, |s| s.built)
    }

    pub fn set_pioneer_music_active(&mut self, active: bool) {
        self.pioneer_music_active = active;
    }

    /// vehicle.js `screenOn`/`screenPage`: arka ekran + müzik katmanı güç kapısı
    /// (car-model.js L1452-1461). Varsayılan açık/sayfa 0 = mevcut davranış.
    pub fn set_screen_state(&mut self, screen_on: bool, screen_page: i32) {
        self.screen_on = screen_on;
        self.screen_page = screen_page;
    }

    /// lens-stack.js `lensQualityGate`: `performance` kalitede motion blur kapalı.
    /// Varsayılan açık (balanced/high). Hız kapısı (`|hız| < 2 m/s`) geçitte CPU
    /// tarafında uygulanır; shader içi `speed < 2.0` erken çıkışı yedekte durur.
    pub fn set_motion_blur_enabled(&mut self, enabled: bool) {
        self.motion_blur_enabled = enabled;
    }

    /// Araç mesh ve malzemelerini temizler (kaplama değişiminde yeniden yükleme için); dokular aynı kimlikle üzerine yazılır.
    /// createR35CabinLighting çıktısını GPU'ya yazar (cam düzlemleri, 64² maske dizisi, 12×10×16 ortam ızgarası).
    pub fn set_cabin_lighting(&mut self, c: Option<&crate::cabin_lighting::CabinLighting>) {
        let mut u = CabinUniform {
            world_to_cabin: Mat4::IDENTITY.to_cols_array_2d(),
            amb_min: [0.0; 4],
            amb_size: [1.0; 4],
            params: [0.0; 4],
            planes: [[0.0; 4]; 18],
            rects: [[1.0, 1.0, 0.0, 0.0]; 6],
            fill: self.cabin_fill(),
        };
        if let Some(c) = c {
            u.amb_min = [c.amb_min[0], c.amb_min[1], c.amb_min[2], 0.0];
            u.amb_size = [c.amb_size[0], c.amb_size[1], c.amb_size[2], 0.0];
            u.params[0] = c.count as f32;
            for (i, v) in c.planes.chunks(4).enumerate().take(18) {
                u.planes[i] = [v[0], v[1], v[2], v[3]];
            }
            for (i, v) in c.rects.chunks(4).enumerate().take(6) {
                u.rects[i] = [v[0], v[1], v[2], v[3]];
            }
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: &self.cabin_mask_tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                &c.masks,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(64), rows_per_image: Some(64) },
                wgpu::Extent3d { width: 64, height: 64, depth_or_array_layers: 6 },
            );
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: &self.cabin_amb_tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                &c.ambient,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(12), rows_per_image: Some(10) },
                wgpu::Extent3d { width: 12, height: 10, depth_or_array_layers: 16 },
            );
        }
        self.queue.write_buffer(&self.cabin_buf, 0, bytemuck::bytes_of(&u));
    }

    fn cabin_fill(&self) -> [[f32; 4]; 17] {
        // Kadran düzlemi: 4 ibre pivotunun ortalaması; normal = devir ibresinin dönme ekseni, sürücüye (+z) çevrili.
        let mut c = [0.0f32; 3];
        let mut nvalid = 0.0f32;
        for p in &self.dial_pivots { if p[3] > 0.5 { for a in 0..3 { c[a] += p[a]; } nvalid += 1.0; } }
        let mut dial_c = [0.0f32; 4];
        let mut dial_n = [0.0f32; 4];
        let ax = self.dial_pivots.iter().position(|p| p[3] > 0.5).map(|i| self.dial_axes[i]);
        if let (true, Some(ax)) = (nvalid > 0.0, ax) {
            dial_c = [c[0] / nvalid, c[1] / nvalid, c[2] / nvalid, 1.0];
            let l = (ax[0] * ax[0] + ax[1] * ax[1] + ax[2] * ax[2]).sqrt().max(1e-6);
            let sg = if ax[2] >= 0.0 { 1.0 } else { -1.0 };
            dial_n = [ax[0] / l * sg, ax[1] / l * sg, ax[2] / l * sg, 0.0];
            // w: kadranların yanal yarı genişliği (pivotların merkezden en uzak x'i), visor ışığının yana sönmesi için.
            dial_n[3] = self.dial_pivots.iter().filter(|p| p[3] > 0.5).map(|p| (p[0] - dial_c[0]).abs()).fold(0.0f32, f32::max);
        }
        // Her kadran: pivot + yarıçap (ibre ucunun pivottan uzaklığı x1.12; ibre bilinmiyorsa 0 = ışık yok).
        let mut discs = [[0.0f32; 4]; 4];
        for k in 0..4 {
            let p = self.dial_pivots[k];
            let n = self.needle_seg_model[k];
            if p[3] > 0.5 && n[7] > 0.0 {
                let la = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
                let lb = (n[3] * n[3] + n[4] * n[4] + n[5] * n[5]).sqrt();
                discs[k] = [p[0], p[1], p[2], la.max(lb) * 1.12];
            }
        }
        let mut f = [[0.0f32; 4]; 17];
        let aspect = self.config.width as f32 / (self.config.height.max(1) as f32);
        f[..9].copy_from_slice(&[self.gauge_fill_pos[0], self.gauge_fill_pos[1], [self.gauge_fill_k, aspect, 0.0, 0.0], dial_c, dial_n, discs[0], discs[1], discs[2], discs[3]]);
        f[9..].copy_from_slice(&self.needle_cabin);
        f
    }

    fn write_cabin_fill(&self) {
        let off = std::mem::offset_of!(CabinUniform, fill) as u64;
        self.queue.write_buffer(&self.cabin_buf, off, bytemuck::bytes_of(&self.cabin_fill()));
    }

    /// Kadran düzlemi ışığı için ibre pivotu ve dönme ekseni (model uzayı).
    pub fn set_needle_dial(&mut self, kind: u8, pivot: [f32; 3], axis: [f32; 3]) {
        if (kind as usize) < 4 {
            self.dial_pivots[kind as usize] = [pivot[0], pivot[1], pivot[2], 1.0];
            self.dial_axes[kind as usize] = axis;
            self.write_cabin_fill();
        }
    }

    /// ?dark ibre halesi için ibre mesh'inin model uzayı uçları ve yarı genişlikleri.
    pub fn set_needle_segment(&mut self, kind: u8, a: [f32; 3], b: [f32; 3], wa: f32, wb: f32) {
        if (kind as usize) < 4 {
            self.needle_seg_model[kind as usize] = [a[0], a[1], a[2], b[0], b[1], b[2], wa, wb.max(1e-5)];
            self.write_cabin_fill();
        }
    }

    /// Gösterge kümesi/EVC konumu (model uzayı) -> kabin dolgu ışığı (yalnız ?dark ile şiddet > 0).
    pub fn set_gauge_anchors(&mut self, cluster: [f32; 3], evc: Option<[f32; 3]>) {
        self.gauge_fill_pos[0] = [cluster[0], cluster[1], cluster[2], 1.0];
        self.gauge_fill_pos[1] = evc.map_or([0.0; 4], |e| [e[0], e[1], e[2], 1.0]);
        self.write_cabin_fill();
    }

    pub fn set_cabin_debug(&mut self, v: f32) { self.queue.write_buffer(&self.cabin_buf, 100, bytemuck::bytes_of(&v)); } // EXP (geçici)

    /// Kabin ızgarası + 3D `R8Unorm` atlas yüklemesi.
    /// `atlas`: `ATLAS_BYTES` (8 × 6 × 216) bayt; boşsa yalnız tampon yazılır.
    pub fn update_cabin_grid(&self, cabin_grid: &[f32], atlas: &[u8]) {
        if !cabin_grid.is_empty() {
            self.queue.write_buffer(&self.cabin_grid_buf, 0, bytemuck::cast_slice(cabin_grid));
        }
        if atlas.len() >= crate::cabin_grid::ATLAS_BYTES {
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: &self.cabin_atlas_tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                &atlas[..crate::cabin_grid::ATLAS_BYTES],
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(8), rows_per_image: Some(6) },
                wgpu::Extent3d { width: 8, height: 6, depth_or_array_layers: 216 },
            );
        }
    }

    pub fn clear_car(&mut self) {
        self.mirror_bounds = [None; 3];
        self.mirror_visible = [false; 3];
        self.car_meshes.clear();
        self.halo_meshes.clear();
        self.car_textures.clear();
        self.car_base_textures.clear();
        self.car_local_override_tex_ids.clear();
        self.remote_fallback_mat_bgs.clear();
        // Skin reloads replace the car, but the driver meshes keep their material IDs.
        let driver_meshes = &self.driver_meshes;
        self.car_materials.retain(|id, _| driver_meshes.iter().any(|mesh| mesh.material_id == *id));
        self.car_gen = self.car_gen.wrapping_add(1);
        // Proxy optik çorbası araçla birlikte düşer (kapı zaten kapalı).
        self.glass_optics_count = 0;
        self.glass_pane_count = 0;
    }

    /// Direksiyon LED halo geometrisi (vertex: pos, nrm, uv; indekssiz).
    pub fn add_wheel_halo(&mut self, led: usize, material_id: u32, vertex_bytes: &[u8]) {
        if vertex_bytes.is_empty() || led > 4 {
            return;
        }
        let vb = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("wheel-halo-vb"),
            contents: vertex_bytes,
            usage: wgpu::BufferUsages::VERTEX,
        });
        self.halo_meshes.push((led, material_id, vb, (vertex_bytes.len() / 32) as u32));
    }

    pub fn add_car_mesh(&mut self, material_id: u32, part_group: u8, vertex_bytes: &[u8], index_bytes: &[u8], cockpit_hidden: bool, cockpit_ext_hidden: bool) {
        if vertex_bytes.is_empty() || index_bytes.is_empty() {
            return;
        }
        let vertex_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("car-vb"),
            contents: vertex_bytes,
            usage: wgpu::BufferUsages::VERTEX,
        });
        let index_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("car-ib"),
            contents: index_bytes,
            usage: wgpu::BufferUsages::INDEX,
        });
        let local_bounds = {
            let mut lo = Vec3::splat(f32::INFINITY);
            let mut hi = Vec3::splat(f32::NEG_INFINITY);
            for vertex in vertex_bytes.chunks_exact(32) {
                let point = Vec3::from_array(bytemuck::pod_read_unaligned(&vertex[..12]));
                lo = lo.min(point);
                hi = hi.max(point);
            }
            (lo.is_finite() && hi.is_finite()).then_some((lo, hi))
        };
        self.car_meshes.push(GpuCarMesh {
            local_bounds,
            material_id,
            part_group,
            cockpit_hidden,
            cockpit_ext_hidden,
            vertex_buffer,
            index_buffer,
            index_count: (index_bytes.len() / 4) as u32,
        });
        self.car_gen = self.car_gen.wrapping_add(1);
    }

    pub fn add_driver_mesh(&mut self, material_id: u32, vertex_bytes: &[u8], index_bytes: &[u8]) {
        if vertex_bytes.is_empty() || index_bytes.is_empty() {
            return;
        }
        let vertex_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("driver-vb"),
            contents: vertex_bytes,
            usage: wgpu::BufferUsages::VERTEX,
        });
        let index_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("driver-ib"),
            contents: index_bytes,
            usage: wgpu::BufferUsages::INDEX,
        });
        self.driver_meshes.push(GpuCarMesh {
            local_bounds: None,
            material_id,
            part_group: 0,
            cockpit_hidden: false,
            cockpit_ext_hidden: false,
            vertex_buffer,
            index_buffer,
            index_count: (index_bytes.len() / 4) as u32,
        });
    }

    pub fn upload_driver_joints(&self, joint_mats: &[[[f32; 4]; 4]; 64]) {
        self.queue.write_buffer(&self.driver_joints_buf, 0, bytemuck::cast_slice(joint_mats));
    }

    pub fn begin_traffic_model(&mut self) -> usize {
        let idx = self.traffic_models.len();
        self.traffic_models.push(GpuTrafficModel { batches: Vec::new(), textures: Vec::new() });
        idx
    }

    pub fn add_traffic_texture(
        &mut self, model_idx: usize, width: u32, height: u32, mip_count: u32, bc7: bool, bytes: &[u8],
    ) -> i32 {
        let Some(model) = self.traffic_models.get_mut(model_idx) else { return -1 };
        let texture = self.device.create_texture_with_data(
            &self.queue,
            &wgpu::TextureDescriptor {
                label: Some("traffic-tex"),
                size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                mip_level_count: mip_count,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: if bc7 { wgpu::TextureFormat::Bc7RgbaUnormSrgb } else { wgpu::TextureFormat::Rgba8UnormSrgb },
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            bytes,
        );
        let index = model.textures.len() as i32;
        model.textures.push(texture.create_view(&Default::default()));
        index
    }

    /// AC detay dokusu: lineer-formatla yüklenir (sRGB base'den ayrı), tekrar-sarmalı örneklenir.
    pub fn add_traffic_detail_texture(&mut self, model_idx: usize, width: u32, height: u32, mip_count: u32, bc7: bool, bytes: &[u8],
    ) -> i32 {
        let Some(model) = self.traffic_models.get_mut(model_idx) else { return -1 };
        let texture = self.device.create_texture_with_data(
            &self.queue,
            &wgpu::TextureDescriptor {
                label: Some("traffic-detail"),
                size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                mip_level_count: mip_count,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: if bc7 { wgpu::TextureFormat::Bc7RgbaUnorm } else { wgpu::TextureFormat::Rgba8Unorm },
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            bytes,
        );
        let index = model.textures.len() as i32;
        model.textures.push(texture.create_view(&Default::default()));
        index
    }

    #[allow(clippy::too_many_arguments)]
    #[allow(clippy::too_many_arguments)]
    pub fn add_traffic_batch(
        &mut self,
        model_idx: usize,
        base_color: [f32; 4],
        roughness: f32,
        is_paint: bool,
        is_glass: bool,
        is_brake: bool,
        lamp_kind: u8, // 0 = none, 1 = tail, 2 = headlight
        texture_index: i32,
        vertex_bytes: &[u8],
        index_bytes: &[u8],
        detail_index: i32,
        detail_amount: f32,
        detail_repeat: f32,
    ) {
        if model_idx >= self.traffic_models.len() || vertex_bytes.is_empty() || index_bytes.is_empty() {
            return;
        }
        let view = self.traffic_models[model_idx].textures.get(texture_index as usize).unwrap_or(&self.white_view);
        let detail_view = if detail_index >= 0 && detail_amount > 0.0 {
            self.traffic_models[model_idx].textures.get(detail_index as usize)
        } else { None }.unwrap_or(&self.white_view);
        let uni = TrafficMatUniform {
            base_color,
            emissive: [0.0, 0.0, 0.0, roughness],
            flags: [
                if is_paint { 1.0 } else { 0.0 },
                if is_glass { 1.0 } else { 0.0 },
                if is_brake { 1.0 } else { 0.0 },
                lamp_kind as f32,
            ],
            detail: [detail_repeat, detail_amount, 0.0, 0.0],
        };
        let mat_buf = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("traffic-mat"),
            contents: bytemuck::bytes_of(&uni),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("traffic-mat-bg"),
            layout: &self.traffic_mat_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: mat_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(detail_view) },
            ],
        });
        let vertex_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("traffic-vb"),
            contents: vertex_bytes,
            usage: wgpu::BufferUsages::VERTEX,
        });
        let index_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("traffic-ib"),
            contents: index_bytes,
            usage: wgpu::BufferUsages::INDEX,
        });
        self.traffic_models[model_idx].batches.push(GpuTrafficBatch {
            bind_group,
            vertex_buffer,
            index_buffer,
            index_count: (index_bytes.len() / 4) as u32,
        });
    }

    pub fn upload_dds_texture(&mut self, path: &str, bytes: &[u8], srgb: bool) -> Result<(), String> {
        if self.textures.contains_key(&(path.to_string(), srgb)) {
            return Ok(());
        }
        let dds = parse_dds(bytes, srgb)?;
        if dds.block_size == 4 && !self.has_bc_compression {
            return Err("Adapter lacks BC texture compression".into());
        }
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some(path),
            size: wgpu::Extent3d { width: dds.width, height: dds.height, depth_or_array_layers: 1 },
            mip_level_count: dds.mip_count,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: dds.format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });

        let mut cursor = dds.data_offset;
        let mut w = dds.width;
        let mut h = dds.height;
        for mip in 0..dds.mip_count {
            let bw = w.div_ceil(dds.block_size);
            let bh = h.div_ceil(dds.block_size);
            let bpr = bw * dds.bytes_per_block;
            let mip_bytes = (bpr * bh) as usize;
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &tex,
                    mip_level: mip,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &bytes[cursor..cursor + mip_bytes],
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bpr),
                    rows_per_image: Some(bh),
                },
                wgpu::Extent3d {
                    width: bw * dds.block_size,
                    height: bh * dds.block_size,
                    depth_or_array_layers: 1,
                },
            );
            cursor += mip_bytes;
            w = (w / 2).max(1);
            h = (h / 2).max(1);
        }

        let view = tex.create_view(&Default::default());
        self.textures.insert((path.to_string(), srgb), view);

        Ok(())
    }

    pub fn upload_map_rgba_texture(&mut self, path: &str, width: u32, height: u32, rgba: &[u8], srgb: bool) {
        if self.textures.contains_key(&(path.to_string(), srgb)) || width == 0 || height == 0 || rgba.len() < (width * height * 4) as usize {
            return;
        }
        let (_, view) = upload_mipped(&self.device, &self.queue, path, width, height, rgba, srgb);
        self.textures.insert((path.to_string(), srgb), view);
    }

    // Each view has its own frame binding. Uniform contents change, draw ranges
    // and material bindings stay valid until the tile or road textures change.
    /// Trafik çizimlerini model başına tek pakete kaydeder (batch başına `draw_indexed_indirect`), kare başına yalnız
    /// argümanları yazar: [index_count, instance_count, first_index, base_vertex, first_instance]. Görünmeyen grup → 0 örnek.
    fn use_indirect(&self) -> bool { self.traffic_indirect && self.draw_mask & 1024 == 0 }

    fn prepare_traffic_bundles(&mut self, ranges: &[(usize, u32, u32)], instances: &[TrafficInstance], frustum: &Frustum) {
        self.traffic_exec.clear();
        self.traffic_stats = (0, 0);
        if !self.use_indirect() { return; }
        if self.traffic_bundles.len() < self.traffic_models.len() {
            self.traffic_bundles.resize_with(self.traffic_models.len(), || None);
        }
        let mut args: Vec<u32> = Vec::with_capacity(64);
        for &(model_idx, start, count) in ranges {
            let Some(tm) = self.traffic_models.get(model_idx) else { continue };
            let n = tm.batches.len();
            if n == 0 { continue; }
            let stale = !matches!(&self.traffic_bundles[model_idx], Some((_, slot)) if self.traffic_slot_batches[*slot as usize] == n);
            if stale {
                if self.traffic_next_slot as usize + n > TRAFFIC_ARG_SLOTS as usize { continue; }
                let slot = self.traffic_next_slot;
                self.traffic_next_slot += n as u32;
                if self.traffic_slot_batches.len() <= slot as usize { self.traffic_slot_batches.resize(slot as usize + 1, 0); }
                self.traffic_slot_batches[slot as usize] = n;
                let mut enc = self.device.create_render_bundle_encoder(&wgpu::RenderBundleEncoderDescriptor {
                    label: Some("traffic-model"),
                    color_formats: &[Some(HDR_FORMAT)],
                    depth_stencil: Some(wgpu::RenderBundleDepthStencil { format: wgpu::TextureFormat::Depth32Float, depth_read_only: false, stencil_read_only: true }),
                    sample_count: MSAA_SAMPLES,
                    multiview: None,
                });
                enc.set_pipeline(&self.traffic_pipeline_4x);
                enc.set_bind_group(0, &self.frame_bind_group, &[]);
                enc.set_vertex_buffer(1, self.traffic_instance_buf.slice(..));
                for (j, b) in tm.batches.iter().enumerate() {
                    enc.set_bind_group(1, &b.bind_group, &[]);
                    enc.set_vertex_buffer(0, b.vertex_buffer.slice(..));
                    enc.set_index_buffer(b.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                    enc.draw_indexed_indirect(&self.traffic_args_buf, (slot as u64 + j as u64) * 20);
                }
                let bundle = enc.finish(&wgpu::RenderBundleDescriptor { label: Some("traffic-model") });
                self.traffic_bundles[model_idx] = Some((bundle, slot));
            }
            let slot = self.traffic_bundles[model_idx].as_ref().map(|(_, s)| *s).unwrap();
            let visible = traffic_group_in_view(instances, start, count, frustum);
            args.clear();
            for b in &tm.batches {
                args.extend_from_slice(&[b.index_count, if visible { count } else { 0 }, 0, 0, start]);
            }
            self.queue.write_buffer(&self.traffic_args_buf, slot as u64 * 20, bytemuck::cast_slice(&args));
            if visible {
                self.traffic_exec.push(model_idx);
                for b in &tm.batches {
                    self.traffic_stats.0 += (b.index_count as u64 / 3) * count as u64;
                    self.traffic_stats.1 += 1;
                }
            }
        }
    }

    // Keep the single cached bundle for fully visible tiles. At a frustum edge,
    // reuse individual group bundles instead of rebuilding a bundle per camera pose.
    fn collect_map<'a>(
        &'a self, view: &Frustum, origin: Vec3, eye: Vec3, slot: usize, frame: &wgpu::BindGroup,
        opaque: &mut Vec<(f32, &'a wgpu::RenderBundle)>,
        blended: &mut Vec<(&'a GpuRenderTile, &'a TileDrawGroup, &'a GpuMaterial)>,
        draws: &mut u32,
    ) -> u32 {
        let mut visible_tiles = 0;
        let mut visible = Vec::new();
        for tile in self.tiles.values() {
            let min = Vec3::new(origin.x - tile.max_native.x, tile.min_native.y, origin.z - tile.max_native.z);
            let max = Vec3::new(origin.x - tile.min_native.x, tile.max_native.y, origin.z - tile.min_native.z);
            if !view.intersects_aabb(min, max) { continue; }
            visible_tiles += 1;
            let fine = !tile.group_bounds.is_empty() && self.draw_mask & 32768 == 0;
            let in_view = |i: usize| !fine || map_group_visible(tile.group_bounds[i], origin, view);
            for &i in &tile.blended {
                if in_view(i) {
                    let g = &tile.groups[i];
                    blended.push((tile, g, &self.materials[&g.material_id]));
                }
            }
            let total = tile.groups.len() - tile.blended.len();
            if total == 0 { continue; }
            let distance = eye.distance_squared(eye.clamp(min, max));
            if fine {
                visible.clear();
                for i in 0..tile.groups.len() {
                    if tile.blended.binary_search(&i).is_err() && in_view(i) { visible.push(i); }
                }
                if visible.is_empty() { continue; }
                if visible.len() < total {
                    let cache = tile.partial[slot].get_or_init(|| {
                        (0..tile.groups.len()).map(|_| MapBundle::new()).collect()
                    });
                    for &i in &visible {
                        let bundle = cache[i].get_or_init(|| self.record_tile(tile, &tile.groups[i..=i], frame, slot == 0));
                        opaque.push((distance, bundle));
                    }
                    *draws += visible.len() as u32;
                    continue;
                }
            }
            let bundle = tile.bundles[slot].get_or_init(|| self.record_tile(tile, &tile.groups, frame, slot == 0));
            opaque.push((distance, bundle));
            *draws += total as u32;
        }
        // Stable ordering preserves equal-depth groups and leaves blended order untouched.
        opaque.sort_by(|a, b| a.0.total_cmp(&b.0));
        visible_tiles
    }

    /// Pass 5: rijit gövde (`part_group == 0`) opak `car` çizimlerini tek
    /// `RenderBundle` olarak önceden kaydeder. Seçim mantığı ana geçişteki
    /// doğrudan döngüyle birebirdir (RPM kapısı yalnız 10..29'u etkiler, 0'ı
    /// etkilemez). `frame` / malzeme / gövde bağ grupları kararlı nesnelerdir
    /// (içerik her kare `write_buffer` ile güncellenir, paket kaynağı tutar).
    /// `draw_mask & 8192` pipeline seçimini değiştirdiği için paket yalnız bu
    /// bit kapalıyken kullanılır (çağıran tarafta korunur).
    fn record_car_static(&self, cockpit_view: bool) -> (wgpu::RenderBundle, u32) {
        let mut enc = self.device.create_render_bundle_encoder(&wgpu::RenderBundleEncoderDescriptor {
            label: Some(if cockpit_view { "car-static-cockpit" } else { "car-static-chase" }),
            color_formats: &[Some(HDR_FORMAT)],
            depth_stencil: Some(wgpu::RenderBundleDepthStencil {
                format: wgpu::TextureFormat::Depth32Float, depth_read_only: false, stencil_read_only: true,
            }),
            sample_count: MSAA_SAMPLES,
            multiview: None,
        });
        enc.set_bind_group(0, &self.frame_bind_group, &[]);
        let mut car_double = None;
        let mut draws = 0u32;
        // `fast` (`opt_mask & 8`): kokpit mesh'lerini R35 gözünden öne-arkaya
        // sırala (erken-Z). Opak önce, şeffaf sonra (bu paket yalnız opak
        // çizer; şeffaf/cam atlanır).
        let mut order: Vec<&GpuCarMesh> = Vec::new();
        if (self.opt_mask & 8) != 0 {
            for m in &self.car_meshes {
                if m.part_group != 0 { continue; }
                if cockpit_view && m.cockpit_hidden { continue; }
                if cockpit_view && (self.opt_mask & 32) != 0 && m.cockpit_ext_hidden { continue; }
                let Some(mat) = self.car_materials.get(&m.material_id) else { continue };
                if mat.transparent || mat.is_glass { continue; }
                order.push(m);
            }
            let eye = Vec3::new(-0.369656, 1.1144, 0.23748);
            let dist2 = |m: &&GpuCarMesh| -> f32 {
                m.local_bounds.map_or(f32::INFINITY, |(lo, hi)| {
                    let c = (lo + hi) * 0.5;
                    (c - eye).length_squared()
                })
            };
            order.sort_by(|a, b| dist2(a).partial_cmp(&dist2(b)).unwrap_or(std::cmp::Ordering::Equal));
            for m in order {
                let Some(mat) = self.car_materials.get(&m.material_id) else { continue };
                let surface = if mat.solid && !mat.polygon_offset { mat.lit_surface } else { None };
                let surface_bias = if mat.solid && mat.polygon_offset { mat.lit_surface } else { None };
                let key = (mat.double_sided, mat.polygon_offset, mat.solid, surface, surface_bias);
                if car_double != Some(key) {
                    enc.set_pipeline(match (mat.double_sided, mat.polygon_offset) {
                        (double, false) if mat.solid => match surface {
                            Some(receiver) => &self.car_lit[receiver as usize][double as usize],
                            None => &self.car_solid[double as usize],
                        },
                        (double, true) if mat.solid => match surface_bias {
                            Some(receiver) => &self.car_lit_bias[receiver as usize][double as usize],
                            None => &self.car_solid_bias[double as usize],
                        },
                        (false, false) => &self.car_pipeline_opaque,
                        (true, false) => &self.car_pipeline_double,
                        (false, true) => &self.car_pipeline_opaque_bias,
                        (true, true) => &self.car_pipeline_double_bias,
                    });
                    car_double = Some(key);
                }
                enc.set_bind_group(1, &mat.bind_group, &[]);
                enc.set_bind_group(2, &self.car_xform_bg_body, &[]);
                enc.set_vertex_buffer(0, m.vertex_buffer.slice(..));
                enc.set_index_buffer(m.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                enc.draw_indexed(0..m.index_count, 0, 0..1);
                draws += 1;
            }
            let label = if cockpit_view { "car-static-cockpit" } else { "car-static-chase" };
            return (enc.finish(&wgpu::RenderBundleDescriptor { label: Some(label) }), draws);
        }
        for m in &self.car_meshes {
            if m.part_group != 0 { continue; }
            if cockpit_view && m.cockpit_hidden { continue; }
            if cockpit_view && (self.opt_mask & 32) != 0 && m.cockpit_ext_hidden { continue; }
            let Some(mat) = self.car_materials.get(&m.material_id) else { continue };
            if mat.transparent || mat.is_glass { continue; }
            let surface = if mat.solid && !mat.polygon_offset { mat.lit_surface } else { None };
            let surface_bias = if mat.solid && mat.polygon_offset { mat.lit_surface } else { None };
            let key = (mat.double_sided, mat.polygon_offset, mat.solid, surface, surface_bias);
            if car_double != Some(key) {
                enc.set_pipeline(match (mat.double_sided, mat.polygon_offset) {
                    (double, false) if mat.solid => match surface {
                        Some(receiver) => &self.car_lit[receiver as usize][double as usize],
                        None => &self.car_solid[double as usize],
                    },
                    (double, true) if mat.solid => match surface_bias {
                        Some(receiver) => &self.car_lit_bias[receiver as usize][double as usize],
                        None => &self.car_solid_bias[double as usize],
                    },
                    (false, false) => &self.car_pipeline_opaque,
                    (true, false) => &self.car_pipeline_double,
                    (false, true) => &self.car_pipeline_opaque_bias,
                    (true, true) => &self.car_pipeline_double_bias,
                });
                car_double = Some(key);
            }
            enc.set_bind_group(1, &mat.bind_group, &[]);
            enc.set_bind_group(2, &self.car_xform_bg_body, &[]);
            enc.set_vertex_buffer(0, m.vertex_buffer.slice(..));
            enc.set_index_buffer(m.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            enc.draw_indexed(0..m.index_count, 0, 0..1);
            draws += 1;
        }
        let label = if cockpit_view { "car-static-cockpit" } else { "car-static-chase" };
        (enc.finish(&wgpu::RenderBundleDescriptor { label: Some(label) }), draws)
    }

    /// Cockpit car depth prepass (`opt_mask & 16`): yalnız solid/dekalsiz
    /// opak statik mesh'ler (`part_group == 0`, `mat.solid`,
    /// `!transparent`, `!is_glass`, `!polygon_offset`). `car_pl` düzeni
    /// gereği grup 1'de malzeme bağ grubu gerekir (`fs_depth` okumasa da).
    fn record_car_depth_static(&self, cockpit_view: bool) -> (wgpu::RenderBundle, u32) {
        let mut enc = self.device.create_render_bundle_encoder(&wgpu::RenderBundleEncoderDescriptor {
            label: Some(if cockpit_view { "car-depth-cockpit" } else { "car-depth-chase" }),
            color_formats: &[Some(HDR_FORMAT)],
            depth_stencil: Some(wgpu::RenderBundleDepthStencil {
                format: wgpu::TextureFormat::Depth32Float, depth_read_only: false, stencil_read_only: true,
            }),
            sample_count: MSAA_SAMPLES,
            multiview: None,
        });
        enc.set_bind_group(0, &self.frame_bind_group, &[]);
        let mut car_double: Option<bool> = None;
        let mut draws = 0u32;
        // `fast` (`opt_mask & 8`): statik paketle aynı önden-arkaya göz sırası.
        let mut order: Vec<&GpuCarMesh> = Vec::new();
        if (self.opt_mask & 8) != 0 {
            for m in &self.car_meshes {
                if m.part_group != 0 { continue; }
                if cockpit_view && m.cockpit_hidden { continue; }
                if cockpit_view && (self.opt_mask & 32) != 0 && m.cockpit_ext_hidden { continue; }
                let Some(mat) = self.car_materials.get(&m.material_id) else { continue };
                if !mat.solid || mat.transparent || mat.is_glass || mat.polygon_offset { continue; }
                order.push(m);
            }
            let eye = Vec3::new(-0.369656, 1.1144, 0.23748);
            let dist2 = |m: &&GpuCarMesh| -> f32 {
                m.local_bounds.map_or(f32::INFINITY, |(lo, hi)| {
                    let c = (lo + hi) * 0.5;
                    (c - eye).length_squared()
                })
            };
            order.sort_by(|a, b| dist2(a).partial_cmp(&dist2(b)).unwrap_or(std::cmp::Ordering::Equal));
            for m in order {
                let Some(mat) = self.car_materials.get(&m.material_id) else { continue };
                if car_double != Some(mat.double_sided) {
                    enc.set_pipeline(&self.car_depth_pipelines[mat.double_sided as usize]);
                    car_double = Some(mat.double_sided);
                }
                enc.set_bind_group(1, &mat.bind_group, &[]);
                enc.set_bind_group(2, &self.car_xform_bg_body, &[]);
                enc.set_vertex_buffer(0, m.vertex_buffer.slice(..));
                enc.set_index_buffer(m.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                enc.draw_indexed(0..m.index_count, 0, 0..1);
                draws += 1;
            }
            let label = if cockpit_view { "car-depth-cockpit" } else { "car-depth-chase" };
            return (enc.finish(&wgpu::RenderBundleDescriptor { label: Some(label) }), draws);
        }
        for m in &self.car_meshes {
            if m.part_group != 0 { continue; }
            if cockpit_view && m.cockpit_hidden { continue; }
            if cockpit_view && (self.opt_mask & 32) != 0 && m.cockpit_ext_hidden { continue; }
            let Some(mat) = self.car_materials.get(&m.material_id) else { continue };
            if !mat.solid || mat.transparent || mat.is_glass || mat.polygon_offset { continue; }
            if car_double != Some(mat.double_sided) {
                enc.set_pipeline(&self.car_depth_pipelines[mat.double_sided as usize]);
                car_double = Some(mat.double_sided);
            }
            enc.set_bind_group(1, &mat.bind_group, &[]);
            enc.set_bind_group(2, &self.car_xform_bg_body, &[]);
            enc.set_vertex_buffer(0, m.vertex_buffer.slice(..));
            enc.set_index_buffer(m.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            enc.draw_indexed(0..m.index_count, 0, 0..1);
            draws += 1;
        }
        let label = if cockpit_view { "car-depth-cockpit" } else { "car-depth-chase" };
        (enc.finish(&wgpu::RenderBundleDescriptor { label: Some(label) }), draws)
    }

    pub fn set_remote_cars(&mut self, cars: &[RemoteCarRender]) {
        let count = cars.len().min(self.remote_car_xforms.len());
        // Yerel araç yeniden kurulduysa (`car_gen` değişti) uzak gruplar bayatlar:
        // aynı kaplamayı güncel malzemelerle sessizce yenile (JS turu gerekmez),
        // yoksa yerli çıkartmalar sızar. İkinci aynı-kaplama aynı karede bedava
        // geçer (yenileme damgayı günceller).
        let gen = self.car_gen;
        for car in cars[..count].iter() {
            if let Some(ref sid) = car.skin_id {
                let stale = self.remote_skins.get(sid).is_some_and(|s| s.built && s.built_gen != gen);
                if stale {
                    self.refresh_remote_skin_groups(sid);
                }
            }
        }
        // Kaplama değişimini aynı karede yakala: tembel yeniden-kurulum
        // denetimine (`car_gen`/paket/skin karşılaştırması) bırakmadan ilgili
        // yuvanın paketini düşür; aksi halde eski kaplama bir karelik de olsa
        // yanlış boyayla çizilebilir. Küçülen kuyruk kalıntı bırakmamalı:
        // yuva sayısı dışındaki paket/skin/çizim kayıtları sıfırlanır, böylece
        // eski bir yuvanın paketi yeni bir eşleşmede asla yeniden kullanılmaz.
        for i in 0..self.remote_car_bundles.len() {
            let want: Option<&str> = if i < count { cars[i].skin_id.as_deref() } else { None };
            if self.remote_car_bundle_skin[i].as_deref() != want {
                if let Some(b) = self.remote_car_bundles.get_mut(i) {
                    *b = None;
                }
                if let Some(s) = self.remote_car_bundle_skin.get_mut(i) {
                    *s = want.map(|s| s.to_string());
                }
                if let Some(d) = self.remote_car_draws.get_mut(i) {
                    *d = 0;
                }
            }
        }
        self.remote_car_mats.clear();
        self.remote_car_mats.extend_from_slice(&cars[..count]);
        for (i, car) in cars[..count].iter().enumerate() {
            let uni = CarTransformUniform {
                model: car.body.to_cols_array_2d(),
                lamps: car.lamps,
                lamps2: car.lamps2,
                paint: [car.paint[0], car.paint[1], car.paint[2], 1.0],
            };
            let bytes = bytemuck::bytes_of(&uni);
            for (buf, _) in self.remote_car_xforms[i].iter() {
                self.queue.write_buffer(buf, 0, bytes);
            }
            // Wheels share lamps/paint but use their own model matrices.
            for (w, (buf, _)) in car.wheels.iter().zip(self.remote_car_xforms[i][1..].iter()) {
                let wuni = CarTransformUniform {
                    model: w.to_cols_array_2d(),
                    lamps: car.lamps,
                    lamps2: car.lamps2,
                    paint: [car.paint[0], car.paint[1], car.paint[2], 1.0],
                };
                self.queue.write_buffer(buf, 0, bytemuck::bytes_of(&wuni));
            }
        }
    }

    fn record_remote_car_opaque(&self, slot: usize, skin_id: Option<&String>) -> (wgpu::RenderBundle, u32) {
        let mut enc = self.device.create_render_bundle_encoder(&wgpu::RenderBundleEncoderDescriptor {
            label: Some("remote-car-opaque"),
            color_formats: &[Some(HDR_FORMAT)],
            depth_stencil: Some(wgpu::RenderBundleDepthStencil {
                format: wgpu::TextureFormat::Depth32Float, depth_read_only: false, stencil_read_only: true,
            }),
            sample_count: MSAA_SAMPLES,
            multiview: None,
        });
        enc.set_bind_group(0, &self.frame_bind_group, &[]);
        let mut car_double = None;
        let mut draws = 0u32;
        for m in &self.car_meshes {
            // Yalnız R35 dış görünümü, tekerlekler ve dış lambalar; ayrıntılı kokpit çizilmez.
            if !matches!(m.part_group, 0 | 34..=40) { continue; }
            let Some(mat) = self.car_materials.get(&m.material_id) else { continue };
            if mat.is_interior { continue; }
            if mat.transparent || mat.is_glass { continue; }
            let surface = if mat.solid && !mat.polygon_offset { mat.lit_surface } else { None };
            let surface_bias = if mat.solid && mat.polygon_offset { mat.lit_surface } else { None };
            let key = (mat.double_sided, mat.polygon_offset, mat.solid, surface, surface_bias);
            if car_double != Some(key) {
                enc.set_pipeline(match (mat.double_sided, mat.polygon_offset) {
                    (double, false) if mat.solid => match surface {
                        Some(receiver) => &self.car_lit[receiver as usize][double as usize],
                        None => &self.car_solid[double as usize],
                    },
                    (double, true) if mat.solid => match surface_bias {
                        Some(receiver) => &self.car_lit_bias[receiver as usize][double as usize],
                        None => &self.car_solid_bias[double as usize],
                    },
                    (false, false) => &self.car_pipeline_opaque,
                    (true, false) => &self.car_pipeline_double,
                    (false, true) => &self.car_pipeline_opaque_bias,
                    (true, true) => &self.car_pipeline_double_bias,
                });
                car_double = Some(key);
            }
            enc.set_bind_group(1, skin_id.and_then(|s| self.remote_skins.get(s)).and_then(|rs| rs.mat_bind_groups.get(&m.material_id)).or_else(|| self.remote_fallback_mat_bgs.get(&m.material_id)).unwrap_or(&mat.bind_group), &[]);
            let xform_idx = match m.part_group {
                36 => 1,
                37 => 2,
                38 => 3,
                39 => 4,
                _ => 0,
            };
            enc.set_bind_group(2, &self.remote_car_xforms[slot][xform_idx].1, &[]);
            enc.set_vertex_buffer(0, m.vertex_buffer.slice(..));
            enc.set_index_buffer(m.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            enc.draw_indexed(0..m.index_count, 0, 0..1);
            draws += 1;
        }
        (enc.finish(&wgpu::RenderBundleDescriptor { label: Some("remote-car-opaque") }), draws)
    }

    fn record_tile(&self, tile: &GpuRenderTile, groups: &[TileDrawGroup], frame: &wgpu::BindGroup, main: bool) -> wgpu::RenderBundle {
        let mut enc = self.device.create_render_bundle_encoder(&wgpu::RenderBundleEncoderDescriptor {
            label: Some("opaque map tile"),
            color_formats: &[Some(HDR_FORMAT)],
            depth_stencil: Some(wgpu::RenderBundleDepthStencil {
                format: wgpu::TextureFormat::Depth32Float, depth_read_only: false, stencil_read_only: true,
            }),
            sample_count: if main { MSAA_SAMPLES } else { 1 },
            multiview: None,
        });
        enc.set_bind_group(0, frame, &[]);
        enc.set_bind_group(2, &self.road_bg, &[]);
        enc.set_vertex_buffer(0, tile.vertex_buffer.slice(..));
        enc.set_index_buffer(tile.index_buffer.slice(..), tile.index_format);
        // Mode-4-first (TBDR Early-Z / HSR): MAP_MODE 4 toplu işleri (alfa
        // testsiz, erken derinlik yazan) MAP_MODE 1 (4x MSAA alpha-to-coverage
        // çit/bitki/yol boyası) ve MAP_MODE 0 (discard kesmelerinden) önce
        // çizilir; Apple M4 TBDR gizli-yüzey temizliği, 4x MSAA örnek başına
        // gölgelemeden önce tıkanan A2C/discard parçalarını eler. Kararlı ve
        // deterministik: (mod sırası, malzeme, özgün sıra).
        let mut order: Vec<usize> = (0..groups.len()).collect();
        order.sort_by_key(|&i| {
            let mat = self.materials.get(&groups[i].material_id).unwrap_or(&self.default_material);
            let mode_rank = match mat.mode {
                4 => 0u8,
                1 => 1,
                0 => 2,
                _ => 3,
            };
            (mode_rank, groups[i].material_id, i)
        });
        let mut active = None;
        for &i in &order {
            let g = &groups[i];
            let mat = self.materials.get(&g.material_id).unwrap_or(&self.default_material);
            if mat.transparent { continue; }
            let key = (main, mat.double_sided, mat.rank, mat.mode);
            if active != Some(key) {
                enc.set_pipeline(&self.map_pipelines[&key]);
                active = Some(key);
            }
            enc.set_bind_group(1, &mat.bind_group, &[]);
            enc.draw_indexed(g.index_start..g.index_start + g.index_count, g.base_vertex, 0..1);
        }
        enc.finish(&wgpu::RenderBundleDescriptor { label: Some(&tile.id) })
    }

    pub fn add_render_tile(
        &mut self,
        id: String,
        bounds: [f32; 6],
        vertex_bytes: &[u8],
        index_bytes: &[u8],
        mut groups: Vec<TileDrawGroup>,
    ) {
        if vertex_bytes.is_empty() || index_bytes.is_empty() || groups.is_empty() {
            return;
        }
        let vertex_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(&id),
            contents: vertex_bytes,
            usage: wgpu::BufferUsages::VERTEX,
        });
        let packed = compact_indices(index_bytes);
        let (index_format, gpu_indices) = match &packed {
            Some(short) => (wgpu::IndexFormat::Uint16, bytemuck::cast_slice(short)),
            None => (wgpu::IndexFormat::Uint32, index_bytes),
        };
        let index_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(&id),
            contents: gpu_indices,
            usage: wgpu::BufferUsages::INDEX,
        });
        self.drop_render_tile(&id);
        for g in &mut groups {
            if let Some(&id) = self.material_aliases.get(g.material_id as usize) {
                g.material_id = id;
            }
            self.ensure_material(g.material_id);
            *self.material_uses.entry(g.material_id).or_default() += 1;
        }
        self.tiles.insert(
            id.clone(),
            GpuRenderTile {
                id,
                min_native: Vec3::new(bounds[0], bounds[1], bounds[2]),
                max_native: Vec3::new(bounds[3], bounds[4], bounds[5]),
                vertex_buffer,
                index_buffer,
                index_format,
                blended: groups.iter().enumerate().filter_map(|(i, g)| {
                    self.materials.get(&g.material_id).filter(|m| m.transparent).map(|_| i)
                }).collect(),
                group_bounds: if groups.len() > 1 {
                    groups.iter().map(|g| map_group_bounds(g, vertex_bytes, index_bytes)).collect()
                } else { Vec::new() },
                partial: (0..=self.mirrors.len()).map(|_| std::cell::OnceCell::new()).collect(),
                bundles: (0..=self.mirrors.len()).map(|_| std::cell::OnceCell::new()).collect(),
                groups,
            },
        );
    }

    pub fn drop_render_tile(&mut self, id: &str) {
        let Some(tile) = self.tiles.remove(id) else { return };
        for group in tile.groups {
            let material = group.material_id;
            if let Some(count) = self.material_uses.get_mut(&material) {
                *count -= 1;
                if *count == 0 {
                    self.material_uses.remove(&material);
                    self.materials.remove(&material);
                }
            }
        }
    }

    pub fn drop_map_texture(&mut self, path: &str, srgb: bool) {
        self.textures.remove(&(path.to_string(), srgb));
    }

    fn ensure_material(&mut self, id: u32) {
        if self.materials.contains_key(&id) {
            return;
        }
        if let Some(def) = self.material_defs.get(&id) {
            let view = def
                .map
                .as_deref()
                .and_then(|p| self.textures.get(&(p.to_string(), true)))
                .unwrap_or(&self.white_view);
            let em_opt = def.emissive_map.as_deref().and_then(|p| self.textures.get(&(p.to_string(), !def.emissive_map_linear)));
            let nm_opt = def.normal_map.as_deref().and_then(|p| self.textures.get(&(p.to_string(), false)));
            let dt_opt = def.detail_map.as_deref().and_then(|p| self.textures.get(&(p.to_string(), true)));
            let dn_opt = def.detail_normal_map.as_deref().and_then(|p| self.textures.get(&(p.to_string(), false)));
            let mat = build_gpu_material(
                &self.device,
                &self.mat_bind_group_layout,
                &self.sampler,
                view,
                em_opt.unwrap_or(&self.white_view),
                nm_opt.unwrap_or(&self.white_view),
                dt_opt.unwrap_or(&self.white_view),
                dn_opt.unwrap_or(&self.white_view),
                em_opt.is_some(),
                nm_opt.is_some(),
                dt_opt.is_some(),
                dn_opt.is_some(),
                def,
            );
            self.materials.insert(id, mat);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        view_proj: Mat4,
        camera_pos: Vec3,
        native_pos: Vec3,
        headlight_pos: Vec3,
        headlight_dir: Vec3,
        headlight_power: f32,
        car_model_matrix: Mat4,
        steer_model_matrix: Mat4,
        rpm_needle_matrix: Mat4,
        speed_needle_matrix: Mat4,
        fuel_needle_matrix: Mat4,
        water_needle_matrix: Mat4,
        paddle_matrices: [Mat4; 3],
        wiper_matrices: [Mat4; 2],
        wheel_matrices: [Mat4; 4],
        engine_rpm: f32,
        speed_mps: f32,
        acc_g: [f32; 2],
        brake_disc_glow: [f32; 4],
        flame_intensity: f32,
        brake_pressed: bool,
        headlight_mode: u8,
        cockpit_view: bool,
        driver_eye: Vec3,
        day: DayLighting,
        light_count: usize,
        traffic_instances: &[TrafficInstance],
        traffic_ranges: &[(usize, u32, u32)],
        cabin_grid: &[f32],
        dt: f32,
        time: f32,
    ) -> Result<(), String> {
        // ?dark gösterge kümesi çarpanları (yalnız gece; gündüz ve ?dark kapalıyken 1). night = 1 - daylight (sun_dir.w).
        let night = if self.dark_on { (1.0 - day.sun_dir[3]).clamp(0.0, 1.0) } else { 0.0 };
        let dk = |i: usize| 1.0 + (self.dark[i] - 1.0) * night;
        let (dk_i, dk_p, dk_a, dk_s) = (dk(0), dk(1), dk(2), dk(3));
        let (dk_c, dk_e, dk_g, dk_l, dk_x, dk_m, dk_cl) = (dk(4), dk(5), dk(6), dk(7), dk(8), dk(9), dk(10));
        let mut day = day;
        // Gökyüzü/ufuk ve sis rengi (sis = ufuk rengi): gökyüzü, sky-IBL probu ve uzak sis birlikte kısılır.
        for v in [&mut day.top, &mut day.bottom, &mut day.fog] {
            v[0] *= dk_s;
            v[1] *= dk_s;
            v[2] *= dk_s;
        }
        if !traffic_instances.is_empty() {
            let n = traffic_instances.len().min(MAX_TRAFFIC_INSTANCES);
            self.queue.write_buffer(
                &self.traffic_instance_buf,
                0,
                bytemuck::cast_slice(&traffic_instances[..n]),
            );
        }
        if !cabin_grid.is_empty() {
            self.update_cabin_grid(cabin_grid, &[]);
        }

        let lights_on = headlight_mode > 0;
        let car_lamps = [
            if brake_pressed { 130.0 } else if lights_on { 16.0 } else { 0.0 },
            if lights_on { 40.0 } else { 0.0 },
            if lights_on { 24.0 } else { 0.0 },
            if headlight_mode == 2 { 36.0 } else { 0.0 },
        ];
        let inv_vp = view_proj.inverse();
        // Egzoz alevi saati (`exhaust_flame::FlameClock`): `lib.rs` JS `update()`
        // kuralıyla zarfı hesaplayıp `flame_intensity` olarak geçirir; burası
        // yalnız 0→pozitif kenarında sıfırlanan yanma yaşını tutar ve boy
        // rampası (`anim.z`) için `flame_anim` paketini kurar.
        let flame_anim = self.flame_clock.update(flame_intensity, dt);
        // car-model.js L1452-1461: arka ekran güç + sayfa kapısı; müzik katmanı
        // yalnız ekran güçteyken ve arka akış kapalıyken (`car.wgsl` else-if
        // önceliğiyle aynı: geri vites akışı müziği ezer).
        let rear_enabled =
            rear_display_enabled(self.screen_on, self.lamps2[0] > 0.5, self.screen_page);
        let music_overlay =
            music_overlay_allowed(self.screen_on, self.pioneer_music_active, rear_enabled);
        // scene.js setQuality: far gölgesi her kalitede kapalı (castShadow=false); gölge geçişi çalışmaz
        let run_shadow = false;
        self.shadow_frame = self.shadow_frame.wrapping_add(1);
        if run_shadow {
            let s_view = Mat4::look_to_rh(headlight_pos, headlight_dir, Vec3::Y);
            let s_proj = Mat4::perspective_rh(72.0f32.to_radians(), 1.6, 0.15, 100.0);
            self.shadow_vp_cached = s_proj * s_view;
        }
        let shadow_vp = if headlight_power > 0.01 { self.shadow_vp_cached } else { Mat4::IDENTITY };
        self.queue.write_buffer(
            &self.sky_uniform_buf,
            0,
            bytemuck::bytes_of(&SkyUniform {
                inv_view_proj: inv_vp.to_cols_array_2d(),
                camera_pos: [camera_pos.x, camera_pos.y, camera_pos.z, 1.0],
                stars: self.sky_stars,
                day,
                clouds: self.sky_clouds,
            }),
        );
        self.queue.write_buffer(
            &self.frame_uniform_buf,
            0,
            bytemuck::bytes_of(&FrameUniform {
                view_proj: view_proj.to_cols_array_2d(),
                camera_pos: [camera_pos.x, camera_pos.y, camera_pos.z, time],
                native_pos: [native_pos.x, native_pos.y, native_pos.z, light_count as f32],
                headlight_pos: [headlight_pos.x, headlight_pos.y, headlight_pos.z, headlight_power],
                headlight_dir: [headlight_dir.x, headlight_dir.y, headlight_dir.z, 0.00042],
                car_lamps,
                sun_dir: day.sun_dir,
                sun_color: day.sun_color,
                car_lamps2: self.lamps2,
                car_lamps3: [engine_rpm, if engine_rpm < 7200.0 || ((time * 12.0) as u32) % 2 != 0 { 1.0 } else { 0.0 }, if music_overlay { 1.0 } else { 0.0 }, flame_intensity],
                car_discs: brake_disc_glow,
                hemi_sky: day.hemi_sky,
                hemi_ground: day.hemi_ground,
                moon_dir: day.moon,
                moon_rgb: day.moon_rgb,
                sun_rgb: day.sun_rgb,
                fog: day.fog,
                sky_top: day.top,
                sky_bottom: day.bottom,
                sky_pollution: day.pollution,
                weather: self.weather_fx,
                shadow_view_proj: shadow_vp.to_cols_array_2d(),
                road: [self.road_wet, self.road_wet_res, self.road_water_res, self.road_clock],
                road_origin: [self.road_origin[0], self.road_origin[1], self.road_rain, self.road_ready],
                flame_anim,
                remote_hl_pos: self.remote_hl_pos,
                remote_hl_dir: self.remote_hl_dir,
                dbg: [self.draw_mask as f32, self.opt_mask as f32, 0.0, 0.0],
                dark2: [dk_a, dk_l, dk_i, if self.dark_on { dk_p } else { 0.0 }],
            dark3: [dk_c, dk_x, dk_m, dk_cl],
            }),
        );
        self.queue.write_buffer(
            &self.car_xform_buf_body,
            0,
            bytemuck::bytes_of(&local_car_xform(car_model_matrix)),
        );
        // cabin-lighting.js worldToCabin: sürülen gövdenin tersi (kabin uzayı = araç-kök uzayı)
        self.queue.write_buffer(
            &self.cabin_buf,
            0,
            bytemuck::bytes_of(&car_model_matrix.inverse().to_cols_array_2d()),
        );
        self.queue.write_buffer(
            &self.car_xform_buf_steer,
            0,
            bytemuck::bytes_of(&local_car_xform(steer_model_matrix)),
        );
        self.queue.write_buffer(
            &self.car_xform_buf_rpm,
            0,
            bytemuck::bytes_of(&local_car_xform(rpm_needle_matrix)),
        );
        self.queue.write_buffer(
            &self.car_xform_buf_speed,
            0,
            bytemuck::bytes_of(&local_car_xform(speed_needle_matrix)),
        );
        self.queue.write_buffer(
            &self.car_xform_buf_fuel,
            0,
            bytemuck::bytes_of(&local_car_xform(fuel_needle_matrix)),
        );
        self.queue.write_buffer(
            &self.car_xform_buf_water,
            0,
            bytemuck::bytes_of(&local_car_xform(water_needle_matrix)),
        );
        for ((buffer, _), matrix) in self.car_xform_paddles.iter().zip(paddle_matrices) {
            self.queue.write_buffer(buffer, 0, bytemuck::bytes_of(&local_car_xform(matrix)));
        }
        for ((buffer, _), matrix) in self.car_xform_wipers.iter().zip(wiper_matrices) {
            self.queue.write_buffer(buffer, 0, bytemuck::bytes_of(&local_car_xform(matrix)));
        }
        for ((buffer, _), matrix) in self.car_xform_wheels.iter().zip(wheel_matrices) {
            self.queue.write_buffer(buffer, 0, bytemuck::bytes_of(&local_car_xform(matrix)));
        }

        let frame = self
            .surface
            .get_current_texture()
            .map_err(|e| format!("get_current_texture: {e}"))?;
        let target_view = frame.texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(self.config.format.add_srgb_suffix()),
            ..Default::default()
        });

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("shutoko-frame"),
            });

        let (mut traffic_tris, mut traffic_batches) = (0u64, 0u32);
        let mut draw_calls = 0u32;

        // Referans scene.js setQuality: far gölgesi her kalitede kapalı (map.wgsl de okumuyor) — boşa draw call harcamasın.
        if false && run_shadow {
            self.queue.write_buffer(
                &self.shadow_uniform_buf,
                0,
                bytemuck::bytes_of(&ShadowUniform {
                    view_proj: shadow_vp.to_cols_array_2d(),
                    native_pos: [native_pos.x, native_pos.y, native_pos.z, 0.0],
                }),
            );
            let s_frustum = Frustum::from_view_proj(shadow_vp);
            let mut spass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("headlight-shadow-pass"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.shadow_depth_view,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                timestamp_writes: self.prof.rp("headlight-shadow-pass"),
                occlusion_query_set: None,
            });
            spass.set_pipeline(&self.shadow_map_pipeline);
            spass.set_bind_group(0, &self.shadow_bg, &[]);
            for tile in self.tiles.values() {
                let min_w = Vec3::new(-tile.max_native.x + native_pos.x, tile.min_native.y, -tile.max_native.z + native_pos.z);
                let max_w = Vec3::new(-tile.min_native.x + native_pos.x, tile.max_native.y, -tile.min_native.z + native_pos.z);
                if !s_frustum.intersects_aabb(min_w, max_w) { continue; }
                spass.set_vertex_buffer(0, tile.vertex_buffer.slice(..));
                spass.set_index_buffer(tile.index_buffer.slice(..), tile.index_format);
                for g in &tile.groups {
                    let mat = self.materials.get(&g.material_id).unwrap_or(&self.default_material);
                    if mat.transparent { continue; }
                    spass.draw_indexed(g.index_start..g.index_start + g.index_count, g.base_vertex, 0..1);
                    draw_calls += 1;
                }
            }
            if !traffic_ranges.is_empty() {
                spass.set_pipeline(&self.shadow_traffic_pipeline);
                spass.set_bind_group(0, &self.shadow_bg, &[]);
                spass.set_vertex_buffer(1, self.traffic_instance_buf.slice(..));
                for &(model_idx, start, count) in traffic_ranges {
                    if !traffic_group_in_view(traffic_instances, start, count, &s_frustum) { continue; }
                    if let Some(tm) = self.traffic_models.get(model_idx) {
                        for b in &tm.batches {
                            spass.set_vertex_buffer(0, b.vertex_buffer.slice(..));
                            spass.set_index_buffer(b.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                            spass.draw_indexed(0..b.index_count, 0, start..start + count);
                            draw_calls += 1;
                        }
                    }
                }
            }
        }

        // 256x256 CarWetness top-down footprint compute pass (30 Hz ONLY when raining/wet; 0 cost when dry)
        if self.weather_fx[0] > 0.002 || self.weather_fx[1] > 0.002 {
            self.car_wet_timer += dt;
            if self.car_wet_timer >= 1.0 / 30.0 {
                self.car_wet_timer = 0.0;
                let fading = if self.weather_fx[0] > 0.02 { 0.0 } else { 1.0 - self.weather_fx[1] };
                self.queue.write_buffer(
                    &self.car_wet_uniform_buf,
                    0,
                    bytemuck::bytes_of(&CarWetUniform {
                        params: [self.weather_fx[0], fading, (speed_mps.abs() / 25.0).min(1.0) * self.weather_fx[2], time],
                    }),
                );
                {
                    let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("car-wetness-256"),
                        timestamp_writes: self.prof.cp("car-wetness-256"),
                    });
                    cpass.set_pipeline(&self.car_wet_pipeline);
                    cpass.set_bind_group(0, &self.car_wet_bg, &[]);
                    cpass.dispatch_workgroups(32, 32, 1);
                }
                encoder.copy_texture_to_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &self.car_wet_tex_write,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::TexelCopyTextureInfo {
                        texture: &self.car_wet_tex_read,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::Extent3d { width: 256, height: 256, depth_or_array_layers: 1 },
                );
            }
        }

        // pfxWindscreen 2D ping-pong compute simulation (30 Hz ONLY when raining or draining; 0 cost when dry)
        if self.weather_fx[0] > 0.002 {
            self.water_active_sec = 4.0;
        } else if self.water_active_sec > 0.0 {
            self.water_active_sec = (self.water_active_sec - dt).max(0.0);
        }
        if self.water_active_sec > 0.0 {
            self.water_sim_timer += dt;
            if self.water_sim_timer >= 1.0 / 30.0 {
                let step_dt = self.water_sim_timer.min(0.05);
                self.water_sim_timer = 0.0;
                let wiper_phase = self.weather_fx[3];
                let wiper_moving = (wiper_phase - self.water_old_wiper_phase).abs() > 0.0005;
                self.queue.write_buffer(
                    &self.water_sim_uniform_buf,
                    0,
                    bytemuck::bytes_of(&WaterSimUniform {
                        dt_rain_wet_reset: [step_dt, self.weather_fx[0], if wiper_moving { 1.0 } else { 0.0 }, 0.0],
                        blades: [self.water_old_wiper_phase, wiper_phase, speed_mps.abs(), time],
                        accel: [acc_g[0] * 3.0, acc_g[1] * 3.0, if self.weather_fx[0] > 0.002 { 0.0 } else { 0.15 }, 0.0],
                    }),
                );
                self.water_old_wiper_phase = wiper_phase;
                {
                    let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("pfx-windscreen-sim"),
                        timestamp_writes: self.prof.cp("pfx-windscreen-sim"),
                    });
                    cpass.set_pipeline(&self.water_sim_pipeline);
                    cpass.set_bind_group(0, &self.water_sim_bg, &[]);
                    cpass.dispatch_workgroups(64, 64, 1);
                }
                encoder.copy_texture_to_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &self.water_tex_write,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::TexelCopyTextureInfo {
                        texture: &self.water_tex_read,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::Extent3d { width: 512, height: 512, depth_or_array_layers: 1 },
                );
            }
        }

        // DEVRE DISI (maliyet kapisi): 6 panolu gercek cam suyu durum pass'i
        // (glass_water.wgsl, 2048 atlas, 30 Hz) `GLASS_WATER_LIVE == false` iken
        // dispatch + kopya + damga cizimi kesinlikle calismaz: sonuc henuz
        // acilma kosulunu saglamiyor (asagidaki kapilar).
        // Gercek girdi matematigi `glass_rain.rs`'te port edildi
        // (`impact_crossing`, `drop_env_velocity`, `source_gscale`;
        // kaynak `glass-water.js` + `windscreen-particles.js`); bagli olan:
        // parcacik simi portu (`windscreen_particles.rs` +
        // `Engine::step_windscreen`) ve atlas damga pass'i (`glass_drops.wgsl`
        // <- `windscreen-drops.js`, `upload_glass_drops` ile beslenir) +
        // tipli su/iz/final cercevesi (`set_glass_water_frame` /
        // `set_glass_trace_blades` / `set_glass_final_blades`: gercek silecek
        // dilimleri + pane ataleti, kapali kapi arkasinda tampona islenir).
        // Kalan baglanti (kapiyi acmadan once): damga detayi (`drops.dds`,
        // `set_glass_drop_detail` ile gercek PNG yuklenir), ortam kubu
        // (`probe.capture` karsiligi `probe_ready`: 6-yuz turu) ve proxy optik
        // cizimi (`glass-refraction.js` `render` karsiligi). Hepsi baglanmadan,
        // kapı gerekçesi (`glass_optics_status`) `ready` demeden kapiyi acma
        // (`GLASS_WATER_LIVE = true`): uydurma emisyon yasak.
        // Yapi gelecekteki gercek entegrasyon icin korunur.
        // On-cam windscreen_sim'e dokunmaz; ikinci ping-pong doku ciftidir.
        // Semantik: glass-water.js GlassWater.update — dt=min(.25, elapsed),
        // elapsed>1 -> waterReset=1, waterFading=1-min(1,max(0,100*wetness)),
        // fade .05/30 + .4/30, field_push/carry=0 (damga hatti gercek),
        // dilimler/atalet bagli cerceve golgesinden (`glass_frame_bound`).
        if GLASS_WATER_LIVE {
            if self.weather_fx[0] > 0.002 {
                self.glass_water_active_sec = 4.0;
            } else if self.glass_water_active_sec > 0.0 {
                self.glass_water_active_sec = (self.glass_water_active_sec - dt).max(0.0);
            }
            if self.glass_water_active_sec > 0.0 {
            self.glass_water_timer += dt;
            if self.glass_water_timer >= 1.0 / 30.0 {
                let elapsed = self.glass_water_timer;
                let step_dt = elapsed.min(0.25);
                self.glass_water_timer = 0.0;
                let wiper_phase = self.weather_fx[3];
                let wiper_moving = (wiper_phase - self.water_old_wiper_phase).abs() > 0.0005;
                let wet = self.weather_fx[1].clamp(0.0, 1.0);
                let fading = 1.0 - (100.0 * wet).clamp(0.0, 1.0);
                let reset = if self.glass_water_reset > 0.5 || elapsed > 1.0 { 1.0 } else { 0.0 };
                // Gercek cerceve baglandiysa gerged dilimler/atalet + damga
                // anahtari (`field_push`/`carry` = 0, drops hatti gercek)
                // golgeden gelir; baglanmadiysa parkta/sifir + yedek (1, 1).
                let (staged_blades, staged_old, staged_accel, staged_push_carry) = if self.glass_frame_bound {
                    let u = &self.glass_water_uniform;
                    (u.blades, u.old_blades, u.pane_accel, (u.header[1], u.header[2]))
                } else {
                    ([GLASS_PARKED_BLADE; 3], [GLASS_PARKED_BLADE; 3], [[0.0; 4]; 6], (1.0, 1.0))
                };
                self.queue.write_buffer(
                    &self.glass_water_uniform_buf,
                    0,
                    bytemuck::bytes_of(&GlassWaterUniform {
                        header: [
                            step_dt,
                            staged_push_carry.0,
                            staged_push_carry.1,
                            fading,
                            0.05 / 30.0,
                            0.4 / 30.0,
                            reset,
                            if wiper_moving { 1.0 } else { 0.0 },
                        ],
                        blades: staged_blades,
                        old_blades: staged_old,
                        pane_accel: staged_accel,
                    }),
                );
                self.glass_water_reset = 0.0;
                {
                    let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("glass-water-sim"),
                        timestamp_writes: self.prof.cp("glass-water-sim"),
                    });
                    cpass.set_pipeline(&self.glass_water_pipeline);
                    cpass.set_bind_group(0, &self.glass_water_bg, &[]);
                    cpass.dispatch_workgroups(GLASS_WATER_GROUPS, GLASS_WATER_GROUPS, 1);
                }
                // pfxWindscreen damga cizimi (`windscreen-drops.js` portu):
                // state compute'tan SONRA `write` uzerine eklenir (JS
                // `GlassWater.update`: quad render, sonra drops.render(write)).
                // `Engine::step_windscreen` pack tamponlarini yukler; burada
                // yalniz kapali kapi arkasinda cizilir.
                if self.glass_drops_count > 0 {
                    // Damga `write`in mip 0 katmanina eklenir (tek seviye yazar).
                    let write_view = self.glass_water_tex_write.create_view(&wgpu::TextureViewDescriptor {
                        base_mip_level: 0,
                        mip_level_count: Some(1),
                        ..Default::default()
                    });
                    let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("glass-drops"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &write_view,
                            resolve_target: None,
                            ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                    });
                    rpass.set_pipeline(&self.glass_drops_pipeline);
                    rpass.set_vertex_buffer(0, self.glass_drops_rect_buf.slice(..));
                    rpass.set_vertex_buffer(1, self.glass_drops_center_buf.slice(..));
                    rpass.set_vertex_buffer(2, self.glass_drops_axis_buf.slice(..));
                    rpass.set_vertex_buffer(3, self.glass_drops_radius_buf.slice(..));
                    rpass.set_vertex_buffer(4, self.glass_drops_data_buf.slice(..));
                    rpass.set_vertex_buffer(5, self.glass_drops_misc_buf.slice(..));
                    rpass.draw(0..6, 0..self.glass_drops_count);
                }
                // Su mip zinciri: damga sonrasi `write`in tam zinciri uretilir
                // (iz C terimi LOD 3.5 buradan okur), sonra ping-pong kopya
                // (`write` mip 0 -> `read` mip 0) + `read` zincir esitleme.
                // Referans: `glass-water.js` su hedefleri `generateMipmaps: true` x2.
                Self::blit_glass_mips(
                    &self.device,
                    &mut encoder,
                    &self.glass_mip_bgl,
                    &self.glass_mip_float_pipeline,
                    &self.glass_optics_sampler_clamp,
                    &self.glass_water_tex_write,
                    GLASS_WATER_SIZE,
                    GLASS_WATER_MIP_COUNT,
                );
                encoder.copy_texture_to_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &self.glass_water_tex_write,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::TexelCopyTextureInfo {
                        texture: &self.glass_water_tex_read,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::Extent3d { width: GLASS_WATER_SIZE, height: GLASS_WATER_SIZE, depth_or_array_layers: 1 },
                );
                Self::blit_glass_mips(
                    &self.device,
                    &mut encoder,
                    &self.glass_mip_bgl,
                    &self.glass_mip_float_pipeline,
                    &self.glass_optics_sampler_clamp,
                    &self.glass_water_tex_read,
                    GLASS_WATER_SIZE,
                    GLASS_WATER_MIP_COUNT,
                );
                // Tuketici zinciri (kapali kapi arkasi): iz -> bulanik iz ->
                // final + sahne HDR yakalama. `GLASS_WATER_LIVE == false`
                // iken bu dal hic calismaz; derleme dogrulamasi icin kurulur.
                // Dilimler/atalet yukaridaki gercek cerceve golgesinden gelir
                // (bagli degilse parkta; uydurma emisyon yok). `wiperDirt`
                // gercek sim ciktisidir (`set_glass_wiper_dirt`).
                // Bagli: su/iz/final mip zinciri uretimi (LOD 3.5/4.5).
                // Dilimler gercek cerceve golgesinden gelir (bagli degilse
                // parkta; uydurma emisyon yok).
                let (trace_blades, trace_old) = if self.glass_frame_bound {
                    (self.glass_trace_uniform.blades, self.glass_trace_uniform.old_blades)
                } else {
                    ([GLASS_PARKED_BLADE; 3], [GLASS_PARKED_BLADE; 3])
                };
                let (final_blades, final_old) = if self.glass_frame_bound {
                    (self.glass_final_uniform.blades, self.glass_final_uniform.old_blades)
                } else {
                    ([GLASS_PARKED_BLADE; 3], [GLASS_PARKED_BLADE; 3])
                };
                self.glass_trace_timer += step_dt;
                let trace_reset = if self.glass_trace_reset > 0.5 || elapsed > 1.0 { 1.0 } else { 0.0 };
                self.queue.write_buffer(
                    &self.glass_trace_uniform_buf,
                    0,
                    bytemuck::bytes_of(&GlassTraceUniform {
                        header: [step_dt, time, trace_reset, 0.4, 0.05, 0.02, 0.005, fading],
                        blades: trace_blades,
                        old_blades: trace_old,
                    }),
                );
                self.queue.write_buffer(
                    &self.glass_final_uniform_buf,
                    0,
                    bytemuck::bytes_of(&GlassFinalUniform {
                        header: [step_dt, 0.4, 0.02, fading, trace_reset, 0.0, 0.0, 0.0],
                        blades: final_blades,
                        old_blades: final_old,
                    }),
                );
                self.glass_trace_reset = 0.0;
                {
                    let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("glass-trace-sim"),
                        timestamp_writes: self.prof.cp("glass-trace-sim"),
                    });
                    cpass.set_pipeline(&self.glass_trace_pipeline);
                    cpass.set_bind_group(0, &self.glass_trace_bg, &[]);
                    cpass.dispatch_workgroups(GLASS_TRACE_GROUPS, GLASS_TRACE_GROUPS, 1);
                }
                {
                    let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("glass-trace-blur"),
                        timestamp_writes: self.prof.cp("glass-trace-blur"),
                    });
                    cpass.set_pipeline(&self.glass_trace_blur_pipeline);
                    cpass.set_bind_group(0, &self.glass_trace_blur_bg, &[]);
                    cpass.dispatch_workgroups(GLASS_TRACE_GROUPS, GLASS_TRACE_GROUPS, 1);
                }
                // Iz mip zinciri: blur `trace_read`in mip 0 katmanini yazar;
                // final 16 tap LOD 4.5 buradan okur. Referans: `traceRead`
                // `generateMipmaps: true` (11 seviye), `traceWrite` tek mip.
                Self::blit_glass_mips(
                    &self.device,
                    &mut encoder,
                    &self.glass_mip_bgl,
                    &self.glass_mip_unorm_pipeline,
                    &self.glass_optics_sampler_clamp,
                    &self.glass_trace_tex_read,
                    GLASS_TRACE_SIZE,
                    GLASS_TRACE_MIP_COUNT,
                );
                {
                    let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("glass-final-sim"),
                        timestamp_writes: self.prof.cp("glass-final-sim"),
                    });
                    cpass.set_pipeline(&self.glass_final_pipeline);
                    cpass.set_bind_group(0, &self.glass_final_bg, &[]);
                    cpass.dispatch_workgroups(GLASS_FINAL_GROUPS, GLASS_FINAL_GROUPS, 1);
                }
                encoder.copy_texture_to_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &self.glass_final_tex_write,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::TexelCopyTextureInfo {
                        texture: &self.glass_final_tex_read,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::Extent3d { width: GLASS_FINAL_SIZE, height: GLASS_FINAL_SIZE, depth_or_array_layers: 1 },
                );
                // Final mip zinciri: referans `finalRead`/`finalWrite`
                // `generateMipmaps: true` (12 seviye). Optik su an yalniz seviye 0
                // okur; zincir parite + olasi LOD tuketimi icin esitlenir.
                Self::blit_glass_mips(
                    &self.device,
                    &mut encoder,
                    &self.glass_mip_bgl,
                    &self.glass_mip_unorm_pipeline,
                    &self.glass_optics_sampler_clamp,
                    &self.glass_final_tex_read,
                    GLASS_FINAL_SIZE,
                    GLASS_FINAL_MIP_COUNT,
                );
                // Sahne HDR yakalama: cozunmus HDR'nin kopyasi (optik
                // `uGlassScene` karsiligi; `glass-refraction.js` `render`).
                // Hedef ic render boyutundadir (`rain3d_size` ile ayni).
                encoder.copy_texture_to_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &self.hdr_resolve_tex,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::TexelCopyTextureInfo {
                        texture: &self.glass_capture_tex,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::Extent3d { width: self.rain3d_size.0, height: self.rain3d_size.1, depth_or_array_layers: 1 },
                );
            }
        }
        }

        let frustum = Frustum::from_view_proj(view_proj);
        self.prepare_traffic_bundles(traffic_ranges, traffic_instances, &frustum);
        let parts = [
            (car_model_matrix, &self.car_xform_bg_body),
            (steer_model_matrix, &self.car_xform_bg_steer),
            (rpm_needle_matrix, &self.car_xform_bg_rpm),
            (speed_needle_matrix, &self.car_xform_bg_speed),
            (fuel_needle_matrix, &self.car_xform_bg_fuel),
            (water_needle_matrix, &self.car_xform_bg_water),
            (paddle_matrices[0], &self.car_xform_paddles[0].1),
            (paddle_matrices[1], &self.car_xform_paddles[1].1),
            (paddle_matrices[2], &self.car_xform_paddles[2].1),
            (wiper_matrices[0], &self.car_xform_wipers[0].1),
            (wiper_matrices[1], &self.car_xform_wipers[1].1),
            (wheel_matrices[0], &self.car_xform_wheels[0].1),
            (wheel_matrices[1], &self.car_xform_wheels[1].1),
            (wheel_matrices[2], &self.car_xform_wheels[2].1),
            (wheel_matrices[3], &self.car_xform_wheels[3].1),
        ];
        let part_views = |vp: Mat4| parts.map(|(model, _)| Frustum::from_view_proj(vp * model));
        let main_views = part_views(view_proj);
        let car_view = &main_views[0];
        let legacy_cull = self.draw_mask & 16384 != 0;
        let outside = |mesh: &GpuCarMesh, views: &[Frustum; 15]| {
            if legacy_cull && !matches!(mesh.part_group, 0 | 40 | 42) { return false; }
            mesh.local_bounds.is_some_and(|(lo, hi)| {
                let pad = if matches!(mesh.part_group, 0 | 40 | 42) { Vec3::ZERO } else { Vec3::splat(0.01) };
                !views[car_slot(mesh.part_group)].intersects_aabb(lo - pad, hi + pad)
            })
        };
        // Staggered 60 Hz mirrors + 10 Hz reflection probe without death-spiral:
        // At 120 Hz, 3 mirrors @ 60 Hz need at most 2 mirror passes/frame; if a frame
        // takes longer (dt > 12 ms), cap to 1 pass/frame so GPU recovers immediately.
        let mut jobs: Vec<usize> = Vec::new();
        let mut probe_cycle_complete = false;
        let max_mirror_jobs: usize = if dt > 0.012 { 1 } else { 2 };
        if !self.car_meshes.is_empty() {
            // car-model.js L1737: chase/dış kamerada aynalar çizilmez; kokpite dönünce hemen yenilenir
            if cockpit_view {
                // Keep the original round-robin slots even when a pass is culled.
                // Unknown bounds are visible. Refresh returning panes before sampling them.
                let start = self.mirror_cursor;
                let mut slots = 0;
                for step in 0..3 {
                    let idx = (start + step) % 3;
                    let visible = self.mirror_bounds[idx]
                        .map_or(true, |(lo, hi)| car_view.intersects_aabb(lo, hi));
                    let returning = visible && !self.mirror_visible[idx];
                    self.mirror_visible[idx] = visible;
                    let timer = &mut self.mirror_timers[idx];
                    *timer += dt;
                    // `fast` (`opt_mask & 8`): yan aynalar (1, 2) 30 Hz'e düşer.
                    let interval = if (self.opt_mask & 8) != 0 && (idx == 1 || idx == 2) {
                        MIRROR_INTERVAL * 2.0
                    } else {
                        MIRROR_INTERVAL
                    };
                    let due = slots < max_mirror_jobs && *timer + 1e-7 >= interval;
                    if due {
                        slots += 1;
                        *timer = (*timer - interval).clamp(0.0, interval);
                    }
                    if returning || (visible && due) {
                        if returning { *timer = 0.0; }
                        self.mirror_frames[idx] += 1;
                        jobs.push(idx);
                    }
                }
                self.mirror_cursor = (start + slots) % 3;
                // Rear_Camera (idx 9): yalnız geri viteste (lamps2[0] > 0.5) çizilir
                if self.lamps2[0] > 0.5 && self.mirrors.len() > 9 {
                    jobs.push(9);
                }
            } else {
                self.mirror_visible = [false; 3];
                self.mirror_timers = [MIRROR_INTERVAL; 3];
            }
            // Capture at 10 Hz after priming, even if the mirrors also have work.
            self.probe_timer += dt;
            if self.probe_primed < 6 || self.probe_timer >= PROBE_INTERVAL {
                self.probe_timer = 0.0;
                // WorldReflectionProbe: sabit çapa — altı yüz de aynı noktadan yakalanır (yüz 0'da çapa yenilenir)
                if self.probe_face == 0 || self.probe_primed == 0 {
                    self.probe_anchor = car_model_matrix.transform_point3(Vec3::new(0.0, 0.9, 0.0));
                    self.probe_anchor_native = native_pos;
                }
                jobs.push(3 + self.probe_face);
                self.probe_face = (self.probe_face + 1) % 6;
                probe_cycle_complete = self.probe_face == 0;
                self.probe_primed = (self.probe_primed + 1).min(6);
            }
        }
        {
            let probe_anchor = self.probe_anchor;
            let probe_anchor_native = self.probe_anchor_native;
            if self.draw_mask & 4096 != 0 { jobs.retain(|j| *j >= 3); } // ÖLÇÜM (geçici): aynaları atla
            for idx in jobs {
                let m = &self.mirrors[idx];
                let (m_pos, m_view, m_proj) = if idx == 0 {
                    // car-model.js L1793-1795: iç dikiz aynası gerçek arka camdan geriye bakar (pitch = -0.03 rad, near = 0.08)
                    let m_pos = car_model_matrix.transform_point3(m.local_pos);
                    let back_local = Vec3::new(0.0, m.pitch_offset.sin(), m.pitch_offset.cos()).normalize();
                    let m_fwd = car_model_matrix.transform_vector3(back_local).normalize();
                    let m_up = car_model_matrix.transform_vector3(Vec3::Y).normalize();
                    (
                        m_pos,
                        Mat4::look_to_rh(m_pos, m_fwd, m_up),
                        // render-budget.js High mirrorFar = 180 (JS ile birebir; gökyüzü fullscreen üçgen, far'dan bağımsız)
                        Mat4::perspective_rh(m.fov_deg.to_radians(), m.aspect, 0.08, 180.0),
                    )
                } else if idx < 3 {
                    // car-model.js L1769-1791: gerçek fiziksel ayna yansıması — sürücünün gözünden ayna merkezine giden bakışın paneNormal düzlemindeki yansıması
                    let m_pos = car_model_matrix.transform_point3(m.local_pos);
                    let mut normal = car_model_matrix.transform_vector3(m.pane_normal).normalize();
                    let eye = car_model_matrix.transform_point3(driver_eye);
                    let mut view = (m_pos - eye).normalize();
                    if normal.dot(view) > 0.0 {
                        normal = -normal;
                    }
                    view -= 2.0 * view.dot(normal) * normal;
                    // car-model.js mirrorAim uses world up and the fixed seat pose.
                    let outward = car_model_matrix.transform_vector3(
                        if m.local_pos.x < 0.0 { -Vec3::X } else { Vec3::X },
                    );
                    let turned = glam::Quat::from_rotation_y(0.01) * view;
                    let sign = if turned.dot(outward) > view.dot(outward) { 1.0 } else { -1.0 };
                    view = glam::Quat::from_rotation_y(sign * 3_f32.to_radians()) * view;
                    if let Some(axis) = view.cross(Vec3::Y).try_normalize() {
                        // (view × up) × view points upward, so pitch down is negative.
                        view = glam::Quat::from_axis_angle(axis, -7_f32.to_radians()) * view;
                    }
                    let m_fwd = view.normalize();
                    (
                        m_pos,
                        Mat4::look_to_rh(m_pos, m_fwd, Vec3::Y),
                        // render-budget.js High mirrorFar = 180 (JS ile birebir)
                        Mat4::perspective_rh(m.fov_deg.to_radians(), m.aspect, 0.08, 180.0),
                    )
                } else if idx == 9 {
                    // Rear_Camera (car-model.js L1196): arka tampondan geriye 85 deg
                    let m_pos = car_model_matrix.transform_point3(m.local_pos);
                    let back_local = Vec3::new(0.0, m.pitch_offset.sin(), m.pitch_offset.cos()).normalize();
                    let m_fwd = car_model_matrix.transform_vector3(back_local).normalize();
                    let m_up = car_model_matrix.transform_vector3(Vec3::Y).normalize();
                    (
                        m_pos,
                        Mat4::look_to_rh(m_pos, m_fwd, m_up),
                        // render-budget.js High mirrorFar = 180 (JS ile birebir).
                        // near 0.01: tampon duvara dayanınca duvar (10 cm içi) kırpılıp
                        // arkası görünüyordu; ayna derinliği Depth32Float olduğundan
                        // dar near'ın hassasiyet maliyeti yok (gerçek geri kameralar ~2 cm).
                        Mat4::perspective_rh(m.fov_deg.to_radians(), m.aspect, 0.01, 180.0),
                    )
                } else {
                    const FACES: [([f32; 3], [f32; 3]); 6] = [
                        ([1.0, 0.0, 0.0], [0.0, -1.0, 0.0]),
                        ([-1.0, 0.0, 0.0], [0.0, -1.0, 0.0]),
                        // RH cameras write top-down render targets. Store the cube
                        // reflected across Y and undo that reflection at lookup.
                        ([0.0, -1.0, 0.0], [0.0, 0.0, -1.0]),
                        ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
                        ([0.0, 0.0, 1.0], [0.0, -1.0, 0.0]),
                        ([0.0, 0.0, -1.0], [0.0, -1.0, 0.0]),
                    ];
                    let (d, u) = FACES[idx - 3];
                    // sabit native çapa, kayan dünya eksenine yeniden oturtulur (wp = -p + native)
                    let pos = probe_anchor + Vec3::new(native_pos.x - probe_anchor_native.x, 0.0, native_pos.z - probe_anchor_native.z);
                    (
                        pos,
                        Mat4::look_to_rh(pos, Vec3::from(d), Vec3::from(u)),
                        Mat4::perspective_rh(std::f32::consts::FRAC_PI_2, 1.0, 0.15, 180.0),
                    )
                };
                let m_vp = m_proj * m_view;
                self.queue.write_buffer(
                    &m.sky_uniform_buf,
                    0,
                    bytemuck::bytes_of(&SkyUniform {
                        inv_view_proj: m_vp.inverse().to_cols_array_2d(),
                        camera_pos: [m_pos.x, m_pos.y, m_pos.z, 1.0],
                        stars: self.sky_stars,
                        day,
                        clouds: self.sky_clouds,
                    }),
                );
                self.queue.write_buffer(
                    &m.frame_uniform_buf,
                    0,
                    bytemuck::bytes_of(&FrameUniform {
                        view_proj: m_vp.to_cols_array_2d(),
                        camera_pos: [m_pos.x, m_pos.y, m_pos.z, time],
                        native_pos: [native_pos.x, native_pos.y, native_pos.z, light_count as f32],
                        headlight_pos: [headlight_pos.x, headlight_pos.y, headlight_pos.z, 0.0],
                        headlight_dir: [headlight_dir.x, headlight_dir.y, headlight_dir.z, 0.0006],
                        car_lamps,
                        sun_dir: day.sun_dir,
                        sun_color: day.sun_color,
                        car_lamps2: self.lamps2,
                        car_lamps3: [engine_rpm, if engine_rpm < 7200.0 || ((time * 12.0) as u32) % 2 != 0 { 1.0 } else { 0.0 }, 0.0, flame_intensity],
                        car_discs: brake_disc_glow,
                        hemi_sky: day.hemi_sky,
                        hemi_ground: day.hemi_ground,
                        moon_dir: day.moon,
                        moon_rgb: day.moon_rgb,
                        sun_rgb: day.sun_rgb,
                        fog: day.fog,
                        sky_top: day.top,
                        sky_bottom: day.bottom,
                        sky_pollution: day.pollution,
                        weather: self.weather_fx,
                        shadow_view_proj: shadow_vp.to_cols_array_2d(),
                        road: [0.0; 4],
                        road_origin: [0.0; 4],
                        flame_anim,
                        remote_hl_pos: self.remote_hl_pos,
                        remote_hl_dir: self.remote_hl_dir,
                        dbg: [self.draw_mask as f32, self.opt_mask as f32, 0.0, 0.0],
                dark2: [dk_a, dk_l, dk_i, if self.dark_on { dk_p } else { 0.0 }],
                    dark3: [dk_c, dk_x, dk_m, dk_cl],
                    }),
                );

                let m_frustum = Frustum::from_view_proj(m_vp);
                let mut mpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("mirror-pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &m.color_view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.01, g: 0.015, b: 0.03, a: 1.0 }),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &m.depth_view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Discard,
                        }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: self.prof.rp("mirror-pass"),
                    occlusion_query_set: None,
                });
                mpass.set_bind_group(0, &m.frame_bind_group, &[]);
                let mut opaque = Vec::new();
                let mut blended: Vec<(&GpuRenderTile, &TileDrawGroup, &GpuMaterial)> = Vec::new();
                self.collect_map(&m_frustum, native_pos, m_pos, idx + 1, &m.frame_bind_group, &mut opaque, &mut blended, &mut draw_calls);
                // Pass 4 (M4 TBDR HSR): map_opaque -> traffic -> car -> sky ->
                // clouds_v2 -> map_blend. Opak geometri önce derinliği yazar;
                // sky/clouds_v2 LessEqual ile tıkanan piksellerde elenir.
                mpass.execute_bundles(opaque.into_iter().map(|(_, bundle)| bundle));
                // Instanced traffic in mirror (opak, derinlik yazar)
                if !traffic_ranges.is_empty() {
                    mpass.set_pipeline(&self.traffic_pipeline_1x);
                    mpass.set_bind_group(0, &m.frame_bind_group, &[]);
                    mpass.set_vertex_buffer(1, self.traffic_instance_buf.slice(..));
                    for &(model_idx, start, count) in traffic_ranges {
                        if !traffic_group_in_view(traffic_instances, start, count, &m_frustum) {
                            continue;
                        }
                        if let Some(tm) = self.traffic_models.get(model_idx) {
                            for b in &tm.batches {
                                mpass.set_bind_group(1, &b.bind_group, &[]);
                                mpass.set_vertex_buffer(0, b.vertex_buffer.slice(..));
                                mpass.set_index_buffer(b.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                                mpass.draw_indexed(0..b.index_count, 0, start..start + count);
                                draw_calls += 1;
                            }
                        }
                    }
                }
                // car-model.js L1809-1815: aynalar aracın kendi gövdesini görür (yan aynada arka çamurluk, iç aynada kabin/arka kanat); yalnız ayna yüzeyleri ve camlar gizlenir
                if (idx < 3 || idx == 9) && !self.car_meshes.is_empty() {
                    mpass.set_bind_group(0, &m.frame_bind_group, &[]);
                    let mut car_double: Option<bool> = None;
                    let mirror_views = part_views(m_vp);
                    // Kendi gövdemiz yalnız aynalarda; geri görüş kamerasında (idx 9) yalnız uzak araçlar.
                    for cm in self.car_meshes.iter().filter(|_| idx < 3) {
                        if outside(cm, &mirror_views) { continue; }
                        if cm.part_group == 40 || cm.part_group == 42 { continue; }
                        // Yan aynalarda (idx 1, 2) direksiyon/ibreler/LED'ler dışarıdan görünmez; gereksiz draw call atlanır.
                        if idx > 0 && ((cm.part_group >= 1 && cm.part_group <= 33) || cm.part_group == 41) { continue; }
                        // İç dikiz aynasında (idx 0) kokpit-içi parçalar ayna kamerasının
                        // arkasında kalır: direksiyon (1), ibreler (2,3,30,31),
                        // vites kulakçıkları (32,33), vites (41), dash LED'leri
                        // (4..8, 10..29). Gövde (0), silecekler (34,35),
                        // tekerlekler (36..39) ve arka cam çerçevesi korunur.
                        // Sürücü mesh'leri zaten hiç çizilmez (ayna kamerasının arkası).
                        if idx == 0 && matches!(cm.part_group, 1..=8 | 10..=33 | 41) { continue; }
                        let Some(mat) = self.car_materials.get(&cm.material_id) else { continue };
                        if mat.is_mirror || mat.transparent || mat.is_glass { continue; }
                        if car_double != Some(mat.double_sided) {
                            mpass.set_pipeline(if mat.double_sided { &self.car_pipeline_double_1x } else { &self.car_pipeline_opaque_1x });
                            car_double = Some(mat.double_sided);
                        }
                        mpass.set_bind_group(1, &mat.bind_group, &[]);
                        let xbg = parts[car_slot(cm.part_group)].1;
                        mpass.set_bind_group(2, xbg, &[]);
                        mpass.set_vertex_buffer(0, cm.vertex_buffer.slice(..));
                        mpass.set_index_buffer(cm.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                        mpass.draw_indexed(0..cm.index_count, 0, 0..1);
                        draw_calls += 1;
                    }
                    // Uzak multiplayer R35 araçları aynalarda da görünsün (1x, yalnız dış görünüm).
                    for (slot, rcar) in self.remote_car_mats.iter().enumerate() {
                        let center = rcar.body.transform_point3(Vec3::new(0.0, 0.7, 0.0));
                        if !m_frustum.intersects_sphere(center, 3.5) { continue; }
                        for cm in &self.car_meshes {
                            if !matches!(cm.part_group, 0 | 36..=40) { continue; }
                            let Some(mat) = self.car_materials.get(&cm.material_id) else { continue };
                            if mat.is_interior || mat.is_mirror || mat.transparent || mat.is_glass { continue; }
                            if car_double != Some(mat.double_sided) {
                                mpass.set_pipeline(if mat.double_sided { &self.car_pipeline_double_1x } else { &self.car_pipeline_opaque_1x });
                                car_double = Some(mat.double_sided);
                            }
                            mpass.set_bind_group(1, rcar.skin_id.as_deref().and_then(|s| self.remote_skins.get(s)).and_then(|rs| rs.mat_bind_groups.get(&cm.material_id)).or_else(|| self.remote_fallback_mat_bgs.get(&cm.material_id)).unwrap_or(&mat.bind_group), &[]);
                            let xform_idx = match cm.part_group {
                                36 => 1,
                                37 => 2,
                                38 => 3,
                                39 => 4,
                                _ => 0,
                            };
                            mpass.set_bind_group(2, &self.remote_car_xforms[slot][xform_idx].1, &[]);
                            mpass.set_vertex_buffer(0, cm.vertex_buffer.slice(..));
                            mpass.set_index_buffer(cm.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                            mpass.draw_indexed(0..cm.index_count, 0, 0..1);
                            draw_calls += 1;
                        }
                    }
                }
                mpass.set_pipeline(&self.sky_pipeline_1x);
                mpass.set_bind_group(0, &m.sky_bind_group, &[]);
                mpass.draw(0..3, 0..1);
                // Pure SkyCloudV2 (1x): LessEqual + yazmasız; tünel/köprü
                // aynalarında opak geometri arkasında kalan bulutlar elenir.
                // `fast` (`opt_mask & 8`): mirror-pass bulutları atlar.
                if self.clouds_v2.count > 0 && (self.opt_mask & 8) == 0 {
                    if let Some(bg) = &self.clouds_v2.bind_group {
                        mpass.set_pipeline(&self.clouds_v2.pipeline_1x);
                        mpass.set_bind_group(0, &m.frame_bind_group, &[]);
                        mpass.set_bind_group(1, bg, &[]);
                        mpass.set_vertex_buffer(0, self.clouds_v2.instance_buf.slice(..));
                        mpass.draw(0..6, 0..self.clouds_v2.count);
                    }
                }
                // Şeffaf harita malzemeleri opaklardan sonra, karışımlı pipeline ile.
                // `fast` (`opt_mask & 8`): mirror-pass karışımlıları atlar.
                mpass.set_bind_group(0, &m.frame_bind_group, &[]);
                if (self.opt_mask & 8) == 0 {
                for (tile, g, mat) in &blended {
                    mpass.set_pipeline(&self.map_pipelines[&(false, mat.double_sided, 0, 2)]);
mpass.set_bind_group(2, &self.road_bg, &[]);
                    mpass.set_vertex_buffer(0, tile.vertex_buffer.slice(..));
                    mpass.set_index_buffer(tile.index_buffer.slice(..), tile.index_format);
                    mpass.set_bind_group(1, &mat.bind_group, &[]);
                    mpass.draw_indexed(g.index_start..g.index_start + g.index_count, g.base_vertex, 0..1);
                    draw_calls += 1;
                }
                }
            }
        }
        if probe_cycle_complete {
            // The car and exposure sample one complete capture at a time.
            for face in 0..6 {
                encoder.copy_texture_to_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &self.mirrors[3 + face].color_tex,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::TexelCopyTextureInfo {
                        texture: &self.probe_cube,
                        mip_level: 0,
                        origin: wgpu::Origin3d { x: 0, y: 0, z: face as u32 },
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::Extent3d { width: PROBE_SIZE, height: PROBE_SIZE, depth_or_array_layers: 1 },
                );
            }
            // Hammersley prefilter (48 tap) yalnız sahne değiştiyse koşar:
            // çapa >0.5 m hareketi, gün ışığı/pozlama/hava değişimi ya da ilk
            // tur. Aksi halde önceki filtreli mip'ler yeniden kullanılır.
            let anchor_moved = !self.probe_prefilter_done
                || self.probe_anchor.distance(self.probe_prefilter_anchor) > 0.5;
            let day_changed = !self.probe_prefilter_done
                || bytemuck::bytes_of(&day) != bytemuck::bytes_of(&self.probe_prefilter_day);
            let weather_changed = !self.probe_prefilter_done
                || self.weather_fx != self.probe_prefilter_weather;
            let exposure_changed = !self.probe_prefilter_done
                || [self.exposure_ambient, self.exposure_up_vis] != self.probe_prefilter_exposure;
            if anchor_moved || day_changed || weather_changed || exposure_changed {
                {
                    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("reflection-probe-prefilter"),
                        timestamp_writes: self.prof.cp("reflection-probe-prefilter"),
                    });
                    pass.set_pipeline(&self.probe_filter);
                    for (index, group) in self.probe_filter_groups.iter().enumerate() {
                        let size = PROBE_SIZE >> (index + 1);
                        pass.set_bind_group(0, group, &[]);
                        pass.dispatch_workgroups(size.div_ceil(8), size.div_ceil(8), 6);
                    }
                }
                self.probe_prefilter_anchor = self.probe_anchor;
                self.probe_prefilter_day = day;
                self.probe_prefilter_weather = self.weather_fx;
                self.probe_prefilter_exposure = [self.exposure_ambient, self.exposure_up_vis];
                self.probe_prefilter_done = true;
            }
        }

        // Main HDR 4x MSAA pass -> resolves into hdr_resolve_view (Rgba16Float)

        let visible_tiles;

        // Ölü MSAA derinlik yükü yok: derinlik yalnız gerçek tüketiciler için saklanır
        // (rain3d / haze / SSLR / motion-blur / kokpit LED halo derinlik örnekler).
        // Tüketici yoksa Discard (4x MSAA resolve bant genişliği korunur).
        let mb_active_for_depth =
            motion_blur_active(self.motion_blur_enabled, speed_mps) && self.draw_mask & 256 == 0;
        let halo_blink_for_depth =
            engine_rpm < 7200.0 || ((time * 12.0) as u32) % 2 != 0;
        let halo_needs_depth = cockpit_view
            && halo_blink_for_depth
            && engine_rpm >= 2900.0
            && !self.halo_meshes.is_empty();
        let need_depth_store = self.rain3d_count > 0
            || self.haze_params[0] > 0.0
            || self.road_wet > 0.002
            || mb_active_for_depth
            || halo_needs_depth;

        // İbre uçlarını ve ekran en-boy oranını main-pass öncesi kabin tamponuna yaz:
        // böylece analitik ibre halesi main-pass içinde 4x MSAA derinlik tamponunu belleğe yazmadan çizilir.
        if self.dark_on && cockpit_view {
            let mats = [rpm_needle_matrix, speed_needle_matrix, fuel_needle_matrix, water_needle_matrix];
            let inv = car_model_matrix.inverse();
            let mut nc = [[0.0f32; 4]; 8];
            for k in 0..4 {
                let n = self.needle_seg_model[k];
                if n[7] <= 0.0 { continue; }
                let m = inv * mats[k];
                let a = m * glam::Vec4::new(n[0], n[1], n[2], 1.0);
                let b = m * glam::Vec4::new(n[3], n[4], n[5], 1.0);
                nc[2 * k] = [a.x, a.y, a.z, 1.0];
                nc[2 * k + 1] = [b.x, b.y, b.z, 1.0];
            }
            if nc != self.needle_cabin {
                self.needle_cabin = nc;
                let off = (std::mem::offset_of!(CabinUniform, fill) + 9 * 16) as u64;
                self.queue.write_buffer(&self.cabin_buf, off, bytemuck::bytes_of(&nc));
            }
            let aspect = self.config.width as f32 / (self.config.height.max(1) as f32);
            let fill2 = [self.gauge_fill_k, aspect, 0.0f32, 0.0f32];
            let off2 = (std::mem::offset_of!(CabinUniform, fill) + 2 * 16) as u64;
            self.queue.write_buffer(&self.cabin_buf, off2, bytemuck::bytes_of(&fill2));
        }

        if !self.remote_car_mats.is_empty() && !self.car_meshes.is_empty() {
            for slot in 0..self.remote_car_mats.len() {
                // Rebuild whenever car_gen OR skin_id changes (her karede String klonu yok).
                let stale = self.remote_car_bundles[slot].is_none()
                    || self.remote_car_gen[slot] != self.car_gen
                    || self.remote_car_bundle_skin[slot] != self.remote_car_mats[slot].skin_id;
                if stale {
                    let want_skin = self.remote_car_mats[slot].skin_id.clone();
                    let (bundle, draws) = self.record_remote_car_opaque(slot, want_skin.as_ref());
                    self.remote_car_bundles[slot] = Some(bundle);
                    self.remote_car_draws[slot] = draws;
                    self.remote_car_gen[slot] = self.car_gen;
                    self.remote_car_bundle_skin[slot] = want_skin;
                }
            }
        }

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("main-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.msaa_view,
                    resolve_target: Some(&self.hdr_resolve_view),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.01, g: 0.015, b: 0.03, a: 1.0 }),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: if need_depth_store { wgpu::StoreOp::Store } else { wgpu::StoreOp::Discard },
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: self.prof.rp("main-pass"),
                occlusion_query_set: None,
            });

            // Opaque near geometry occludes map fragments before shading.
            // Pass 5: rijit gövde (part_group == 0) tek pakette çizilir — ana
            // geçişte ~200+ `car` draw'ı 1 `execute_bundles` çağrısına iner.
            if !self.car_meshes.is_empty() && self.draw_mask & 32 == 0 {
                let bundle_ok = self.draw_mask & 8192 == 0;
                let mut bundled = false;
                if bundle_ok {
                    let slot = usize::from(cockpit_view);
                    // Depth prepass (`opt_mask & 16`): yalnız kokpit görünümünde,
                    // statik paketten hemen önce; solid/dekalsiz opak gövdeyi
                    // `Less` ile yazar, ana opak çizimler `LessEqual` ile geçer.
                    if cockpit_view && (self.opt_mask & 16) != 0 {
                        let depth_stale = self.car_depth_bundles[slot].is_none()
                            || self.car_depth_gen[slot] != self.car_gen;
                        if depth_stale {
                            let (bundle, draws) = self.record_car_depth_static(cockpit_view);
                            self.car_depth_bundles[slot] = Some(bundle);
                            self.car_depth_draws[slot] = draws;
                            self.car_depth_gen[slot] = self.car_gen;
                        }
                        if let Some(bundle) = &self.car_depth_bundles[slot] {
                            pass.set_bind_group(0, &self.frame_bind_group, &[]);
                            pass.execute_bundles(std::iter::once(bundle));
                            draw_calls += self.car_depth_draws[slot];
                        }
                    }
                    let stale = self.car_static_bundles[slot].is_none()
                        || self.car_static_gen[slot] != self.car_gen;
                    if stale {
                        let (bundle, draws) = self.record_car_static(cockpit_view);
                        self.car_static_bundles[slot] = Some(bundle);
                        self.car_static_draws[slot] = draws;
                        self.car_static_gen[slot] = self.car_gen;
                    }
                    if let Some(bundle) = &self.car_static_bundles[slot] {
                        pass.set_bind_group(0, &self.frame_bind_group, &[]);
                        pass.execute_bundles(std::iter::once(bundle));
                        draw_calls += self.car_static_draws[slot];
                        bundled = true;
                    }
                }
                pass.set_bind_group(0, &self.frame_bind_group, &[]);
                let mut car_double = None;
                for m in &self.car_meshes {
                    if bundled && m.part_group == 0 { continue; }
                    if outside(m, &main_views) { continue; }
                    if cockpit_view && m.cockpit_hidden { continue; }
                    if cockpit_view && (self.opt_mask & 32) != 0 && m.cockpit_ext_hidden { continue; }
                    let Some(mat) = self.car_materials.get(&m.material_id) else { continue };
                    if mat.transparent || mat.is_glass { continue; }
                    if m.part_group >= 10 && m.part_group <= 29 {
                        let idx = (m.part_group - 10) as f32;
                        let thresh = 950.0 + idx * (8300.0 - 950.0) / 19.0;
                        if engine_rpm < thresh {
                            continue;
                        }
                    }
                    let surface = if mat.solid && !mat.polygon_offset && self.draw_mask & 8192 == 0 {
                        mat.lit_surface
                    } else { None };
                    // SOLID_CAR + decal_bias: opak decal'lar HSR/erken-Z'yi korur
                    // (Apple M4 TBDR'da !SOLID_CAR discard geri dönüşü yasaktı).
                    let surface_bias = if mat.solid && mat.polygon_offset && self.draw_mask & 8192 == 0 {
                        mat.lit_surface
                    } else { None };
                    let key = (mat.double_sided, mat.polygon_offset, mat.solid, surface, surface_bias);
                    if car_double != Some(key) {
                        pass.set_pipeline(match (mat.double_sided, mat.polygon_offset) {
                            (double, false) if mat.solid => match surface {
                                Some(receiver) => &self.car_lit[receiver as usize][double as usize],
                                None => &self.car_solid[double as usize],
                            },
                            (double, true) if mat.solid => match surface_bias {
                                Some(receiver) => &self.car_lit_bias[receiver as usize][double as usize],
                                None => &self.car_solid_bias[double as usize],
                            },
                            (false, false) => &self.car_pipeline_opaque,
                            (true, false) => &self.car_pipeline_double,
                            (false, true) => &self.car_pipeline_opaque_bias,
                            (true, true) => &self.car_pipeline_double_bias,
                        });
                        car_double = Some(key);
                    }
                    pass.set_bind_group(1, &mat.bind_group, &[]);
                    let xbg = parts[car_slot(m.part_group)].1;
                    pass.set_bind_group(2, xbg, &[]);
                    pass.set_vertex_buffer(0, m.vertex_buffer.slice(..));
                    pass.set_index_buffer(m.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..m.index_count, 0, 0..1);
                    draw_calls += 1;
                }
                // Uzak multiplayer R35 araçları (opak dış görünüm, önceden kaydedilmiş RenderBundle).
                if !self.remote_car_mats.is_empty() {
                    pass.set_bind_group(0, &self.frame_bind_group, &[]);
                    for (slot, rcar) in self.remote_car_mats.iter().enumerate() {
                        let center = rcar.body.transform_point3(Vec3::new(0.0, 0.7, 0.0));
                        if !frustum.intersects_sphere(center, 3.5) { continue; }
                        if let Some(bundle) = &self.remote_car_bundles[slot] {
                            pass.execute_bundles(std::iter::once(bundle));
                            draw_calls += self.remote_car_draws[slot];
                        }
                    }
                }
                // Skinned driver (gloves + suit)
                if !self.driver_meshes.is_empty() {
                    pass.set_pipeline(&self.driver_pipeline);
                    pass.set_bind_group(0, &self.frame_bind_group, &[]);
                    pass.set_bind_group(2, &self.driver_xform_bg, &[]);
                    for m in &self.driver_meshes {
                        let Some(mat) = self.car_materials.get(&m.material_id) else { continue };
                        pass.set_bind_group(1, &mat.bind_group, &[]);
                        pass.set_vertex_buffer(0, m.vertex_buffer.slice(..));
                        pass.set_index_buffer(m.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                        pass.draw_indexed(0..m.index_count, 0, 0..1);
                        draw_calls += 1;
                    }
                }
            }

            // 1. Opaque/cutout map geometry
            pass.set_bind_group(0, &self.frame_bind_group, &[]);
            let mut opaque = Vec::new();
            let mut blended: Vec<(&GpuRenderTile, &TileDrawGroup, &GpuMaterial)> = Vec::new();

            visible_tiles = self.collect_map(&frustum, native_pos, camera_pos, 0, &self.frame_bind_group, &mut opaque, &mut blended, &mut draw_calls);
            if self.draw_mask & 1 == 0 {
                pass.execute_bundles(opaque.into_iter().map(|(_, bundle)| bundle));
            }
            // 2. Instanced traffic (main view, opak): gökyüzü/bulutlardan önce —
            // opak trafik derinliği yazar, sky/clouds_v2 LessEqual ile tıkanan
            // piksellerde elenir (Apple M4 TBDR HSR; piksel sonucu aynı).
            if self.use_indirect() && !self.traffic_exec.is_empty() && self.draw_mask & 16 == 0 {
                // Önceden kaydedilmiş paketler: her kare yalnız küçük bir indirect-argüman tamponu yazılır.
                pass.execute_bundles(self.traffic_exec.iter().filter_map(|&m| self.traffic_bundles[m].as_ref().map(|(b, _)| b)));
            } else if !self.use_indirect() && !traffic_ranges.is_empty() && self.draw_mask & 16 == 0 {
                pass.set_pipeline(&self.traffic_pipeline_4x);
                pass.set_bind_group(0, &self.frame_bind_group, &[]);
                pass.set_vertex_buffer(1, self.traffic_instance_buf.slice(..));
                for &(model_idx, start, count) in traffic_ranges {
                    if !traffic_group_in_view(traffic_instances, start, count, &frustum) {
                        continue;
                    }
                    if let Some(tm) = self.traffic_models.get(model_idx) {
                        for b in &tm.batches {
                            pass.set_bind_group(1, &b.bind_group, &[]);
                            pass.set_vertex_buffer(0, b.vertex_buffer.slice(..));
                            pass.set_index_buffer(b.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                            pass.draw_indexed(0..b.index_count, 0, start..start + count);
                            draw_calls += 1;
                            traffic_tris += (b.index_count as u64 / 3) * count as u64;
                            traffic_batches += 1;
                        }
                    }
                }
            }
            // 3. Sky dome (derinlik LessEqual, yazmasız: yalnız depth == 1.0 pikselleri boyar)
            if self.draw_mask & 2 == 0 {
                pass.set_pipeline(&self.sky_pipeline);
                pass.set_bind_group(0, &self.sky_bind_group, &[]);
                pass.draw(0..3, 0..1);
            }

            // 3.05 Pure SkyCloudV2 örnekli bulutlar (referans renderOrder 1001, derinlik testli, yazmasız)
            if self.clouds_v2.count > 0 && self.draw_mask & 4 == 0 {
                if let Some(bg) = &self.clouds_v2.bind_group {
                    pass.set_pipeline(&self.clouds_v2.pipeline);
                    pass.set_bind_group(0, &self.frame_bind_group, &[]);
                    pass.set_bind_group(1, bg, &[]);
                    pass.set_vertex_buffer(0, self.clouds_v2.instance_buf.slice(..));
                    pass.draw(0..6, 0..self.clouds_v2.count);
                }
            }

            // 3.1 Şeffaf harita malzemeleri (ksPerPixelReflection camları): gökyüzünden sonra, karışımlı (katman ofseti korunur)
            if !blended.is_empty() && self.draw_mask & 8 == 0 {
                pass.set_bind_group(0, &self.frame_bind_group, &[]);
                for (tile, g, mat) in &blended {
                    pass.set_pipeline(&self.map_pipelines[&(true, mat.double_sided, mat.rank, 2)]);
pass.set_bind_group(2, &self.road_bg, &[]);
                    pass.set_vertex_buffer(0, tile.vertex_buffer.slice(..));
                    pass.set_index_buffer(tile.index_buffer.slice(..), tile.index_format);
                    pass.set_bind_group(1, &mat.bind_group, &[]);
                    pass.draw_indexed(g.index_start..g.index_start + g.index_count, g.base_vertex, 0..1);
                    draw_calls += 1;
                }
            }

            // Paketler ve gökyüzü pass durumunu değiştirir; araç çizimleri çerçeve bağlamasını bekler.
            pass.set_bind_group(0, &self.frame_bind_group, &[]);
            if !self.car_meshes.is_empty() && self.draw_mask & 64 == 0 {
                // ground-fog.js (renderOrder -10): cam ve gösterge şeffaflarından önce
                if self.gf_on {
                    if let Some(bg) = &self.gf_bg {
                        pass.set_pipeline(&self.gf_pipeline);
                        pass.set_bind_group(0, bg, &[]);
                        pass.draw(0..6, 0..self.gf_count);
                        draw_calls += 1;
                        pass.set_bind_group(0, &self.frame_bind_group, &[]);
                    }
                }
                // 4. R35 glass / transparent meshes
                let mut glass_double = None;
                for m in &self.car_meshes {
                    if outside(m, &main_views) { continue; }
                    if cockpit_view && m.cockpit_hidden { continue; }
                    let Some(mat) = self.car_materials.get(&m.material_id) else { continue };
                    if !mat.transparent && !mat.is_glass { continue; }
                    if glass_double != Some((mat.double_sided, mat.polygon_offset)) {
                        pass.set_pipeline(match (mat.double_sided, mat.polygon_offset) {
                            (false, false) => &self.car_pipeline_glass_front,
                            (true, false) => &self.car_pipeline_glass,
                            (false, true) => &self.car_pipeline_glass_front_bias,
                            (true, true) => &self.car_pipeline_glass_bias,
                        });
                        glass_double = Some((mat.double_sided, mat.polygon_offset));
                    }
                    if m.part_group >= 10 && m.part_group <= 29 {
                        let idx = (m.part_group - 10) as f32;
                        let thresh = 950.0 + idx * (8300.0 - 950.0) / 19.0;
                        if engine_rpm < thresh {
                            continue;
                        }
                    }
                    pass.set_bind_group(1, &mat.bind_group, &[]);
                    let xbg = parts[car_slot(m.part_group)].1;
                    pass.set_bind_group(2, xbg, &[]);
                    pass.set_vertex_buffer(0, m.vertex_buffer.slice(..));
                    pass.set_index_buffer(m.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..m.index_count, 0, 0..1);
                    draw_calls += 1;
                }
                // Uzak multiplayer R35 camları ve dış şeffaf far/stop lensleri.
                for (slot, rcar) in self.remote_car_mats.iter().enumerate() {
                    let center = rcar.body.transform_point3(Vec3::new(0.0, 0.7, 0.0));
                    if !frustum.intersects_sphere(center, 3.5) { continue; }
                    for m in &self.car_meshes {
                        if !matches!(m.part_group, 0 | 40) { continue; }
                        let Some(mat) = self.car_materials.get(&m.material_id) else { continue };
                        if (!mat.transparent && !mat.is_glass) || mat.is_mirror || mat.is_interior { continue; }
                        if glass_double != Some((mat.double_sided, mat.polygon_offset)) {
                            pass.set_pipeline(match (mat.double_sided, mat.polygon_offset) {
                                (false, false) => &self.car_pipeline_glass_front,
                                (true, false) => &self.car_pipeline_glass,
                                (false, true) => &self.car_pipeline_glass_front_bias,
                                (true, true) => &self.car_pipeline_glass_bias,
                            });
                            glass_double = Some((mat.double_sided, mat.polygon_offset));
                        }
                        pass.set_bind_group(1, rcar.skin_id.as_deref().and_then(|s| self.remote_skins.get(s)).and_then(|rs| rs.mat_bind_groups.get(&m.material_id)).or_else(|| self.remote_fallback_mat_bgs.get(&m.material_id)).unwrap_or(&mat.bind_group), &[]);
                        pass.set_bind_group(2, &self.remote_car_xforms[slot][0].1, &[]);
                        pass.set_vertex_buffer(0, m.vertex_buffer.slice(..));
                        pass.set_index_buffer(m.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                        pass.draw_indexed(0..m.index_count, 0, 0..1);
                        draw_calls += 1;
                    }
                }
                if self.dark_on && cockpit_view && night > 0.001 && self.gauge_fill_pos[0][3] > 0.5 {
                    pass.set_pipeline(&self.needle_halo_pipeline);
                    pass.set_bind_group(0, &self.frame_bind_group, &[]);
                    pass.set_bind_group(1, &self.car_xform_bg_body, &[]);
                    pass.draw(0..24, 0..1);
                    draw_calls += 1;
                }
            }
            // weather-particles.js (renderOrder 3): kar/kül noktaları
            if self.wp_draw.iter().any(|d| d.is_some()) {
                pass.set_pipeline(&self.wp_pipeline);
                pass.set_bind_group(0, &self.wp_bg, &[]);
                for d in self.wp_draw.iter().flatten() {
                    pass.draw(d.0..d.1, 0..1);
                    draw_calls += 1;
                }
            }
            // csp-lightning.js: şeffaf, derinlik testli, yazmasız
            if self.lightning_on {
                pass.set_pipeline(&self.lightning_pipeline);
                pass.set_bind_group(0, &self.lightning_bg, &[]);
                pass.set_bind_group(1, &self.sslr_detail_bg, &[]);
                pass.draw(0..6, 0..1);
                draw_calls += 1;
            }
            // scene.js carLightMesh (renderOrder 3, additive)
            if self.carlight_on {
                pass.set_pipeline(&self.carlight_pipeline);
                pass.set_bind_group(0, &self.carlight_bg, &[]);
                pass.draw(0..6, 0..1);
                draw_calls += 1;
            }
            // tire-smoke.js: Points renderOrder 900 (şeffaf, yağmurdan sonra)
            if self.smoke_alive {
                pass.set_pipeline(&self.smoke_pipeline);
                pass.set_bind_group(0, &self.frame_bind_group, &[]);
                pass.set_vertex_buffer(0, self.smoke_buf.slice(..));
                pass.draw(0..6, 0..120);
                draw_calls += 1;
            }
            // rain-splashes.js (renderOrder 902): taç parçacıkları, duman (900) sonrası
            if self.splash_count > 0 {
                pass.set_pipeline(&self.splash_pipeline);
                pass.set_bind_group(0, &self.splash_bg, &[]);
                pass.draw(0..6, 0..self.splash_count);
                draw_calls += 1;
            }
        }

        // Gerçek proxy optik geçişi (`glass-refraction.js` `render` sırası):
        // ana HDR çözümü → capture kopyası → proxy çizimi → post zinciri.
        // Kapı kapalı (`GLASS_WATER_LIVE = false`) veya proxy boşken erken
        // döner (kopya + çizim kesinlikle çalışmaz); render sırası korunur.
        {
            let optics_view = self.post_proj.inverse() * view_proj;
            self.render_glass_optics(&mut encoder, optics_view, view_proj, car_model_matrix);
        }

        // road-water.js: wet/depth/clock (clock yalnız ıslakken ilerler, mod 1024), RainPuddles.setWindow pencere orijini (256 m ızgara)
        let sslr_wet = self.road_wet;
        let sslr_dt = (time - self.sslr_last_time).clamp(0.0, 0.25);
        self.sslr_last_time = time;
        if sslr_wet >= 0.002 { self.sslr_clock = (self.sslr_clock + sslr_dt) % 1024.0; }
        let sslr_view = self.post_proj.inverse() * view_proj;
        // rain-haze.js: nativeWorld = [-1 0 0 pos.x+wind.x; 0 1 0 wind.y; 0 0 -1 pos.z+wind.z] * camera.matrixWorld
        let haze_world = Mat4::from_cols_array(&[
            -1.0, 0.0, 0.0, 0.0,
            0.0, 1.0, 0.0, 0.0,
            0.0, 0.0, -1.0, 0.0,
            native_pos.x + self.haze_params[2], self.haze_params[3], native_pos.z + self.haze_params[4], 1.0,
        ]) * sslr_view.inverse();
        // ?dark: ibre halesi yalnız kümenin ekran bölgesinde (trafik stop lambalarına bulaşmasın). [gece, uv.x, uv.y, yarıçap(yükseklik birimi)]
        let dark_cluster: [f32; 4] = {
            let mut out = [0.0f32; 4];
            if self.dark_on && cockpit_view && self.gauge_fill_pos[0][3] > 0.5 {
                let p = self.gauge_fill_pos[0];
                let aspect = self.config.width as f32 / (self.config.height.max(1) as f32);
                let proj = |q: Vec3| -> Option<(f32, f32)> {
                    let w = car_model_matrix * glam::Vec4::new(q.x, q.y, q.z, 1.0);
                    let c = view_proj * w;
                    if c.w <= 0.01 { None } else { Some((c.x / c.w * 0.5 + 0.5, 0.5 - c.y / c.w * 0.5)) }
                };
                let base = Vec3::new(p[0], p[1], p[2]);
                if let Some(c0) = proj(base) {
                    let mut r = 0.0f32;
                    for off in [Vec3::new(0.26, 0.0, 0.0), Vec3::new(0.0, 0.26, 0.0), Vec3::new(0.0, 0.0, 0.26)] {
                        if let Some(c1) = proj(base + off) {
                            r = r.max((((c1.0 - c0.0) * aspect).powi(2) + (c1.1 - c0.1).powi(2)).sqrt());
                        }
                    }
                    out = [night, c0.0, c0.1, r.max(0.02)];
                }
            }
            out
        };
        // ?dark ibre halesi: her ibrenin uçlarını ibre matrisiyle (araç dahil) ekrana yansıt.
        let dark_needles: ([[f32; 4]; 4], [[f32; 4]; 4]) = {
            let mut seg = [[0.0f32; 4]; 4];
            let mut wid = [[0.0f32; 4]; 4];
            if dark_cluster[0] > 0.0 {
                let mats = [rpm_needle_matrix, speed_needle_matrix, fuel_needle_matrix, water_needle_matrix];
                let aspect = self.config.width as f32 / (self.config.height.max(1) as f32);
                for k in 0..4 {
                    let n = self.needle_seg_model[k];
                    if n[7] <= 0.0 { continue; }
                    let pa = Vec3::new(n[0], n[1], n[2]);
                    let pb = Vec3::new(n[3], n[4], n[5]);
                    let ca = view_proj * (mats[k] * glam::Vec4::new(pa.x, pa.y, pa.z, 1.0));
                    let cb = view_proj * (mats[k] * glam::Vec4::new(pb.x, pb.y, pb.z, 1.0));
                    if ca.w <= 0.01 || cb.w <= 0.01 { continue; }
                    let ua = (ca.x / ca.w * 0.5 + 0.5, 0.5 - ca.y / ca.w * 0.5);
                    let ub = (cb.x / cb.w * 0.5 + 0.5, 0.5 - cb.y / cb.w * 0.5);
                    let ls = (((ub.0 - ua.0) * aspect).powi(2) + (ub.1 - ua.1).powi(2)).sqrt();
                    let lm = (pb - pa).length().max(1e-5);
                    let sc = ls / lm;
                    seg[k] = [ua.0, ua.1, ub.0, ub.1];
                    wid[k] = [n[6] * sc, n[7] * sc, 0.5 * (ca.w + cb.w), 1.0];
                }
            }
            (seg, wid)
        };
        let (haze_w, haze_h) = self.haze_size;
        // Update per-frame PostUniform (inv_view_proj, prev_view_proj, rain/wet/speed for accSSAO, SSLR, RainHaze, Motion Blur)
        let near = if cockpit_view { 0.035 } else { 0.05 };
        self.queue.write_buffer(
            &self.post_uniform_buf,
            0,
            bytemuck::bytes_of(&PostUniform {
                texel_size: [1.0 / self.bloom_w as f32, 1.0 / self.bloom_h as f32, 1.35, 0.42],
                profile: self.post_profile,
                out_size: [self.config.width as f32, self.config.height as f32, self.post_debug[0], self.post_debug[1]],
                gpu_tone_scale: [self.post_gpu_tone_scale[0] * dk_e, self.post_gpu_tone_scale[1], self.post_gpu_tone_scale[2], self.post_gpu_tone_scale[3]],
                gpu_flags: [self.post_gpu_flags[0] * dk_g, self.post_gpu_flags[1] * dk_g, self.post_gpu_flags[2], self.post_gpu_flags[3]],
                inv_view_proj: inv_vp.to_cols_array_2d(),
                prev_view_proj: self.prev_view_proj.to_cols_array_2d(),
                camera_pos: [camera_pos.x, camera_pos.y, camera_pos.z, near],
                post_fx: [self.weather_fx[0], self.weather_fx[1], speed_mps.abs(), day.fog[3]],
                fog_color: day.fog,
                proj: self.post_proj.to_cols_array_2d(),
                inv_proj: self.post_proj.inverse().to_cols_array_2d(),
                view: sslr_view.to_cols_array_2d(),
                cam_world: sslr_view.inverse().to_cols_array_2d(),
                sslr: [sslr_wet, self.weather_fx[2], self.sslr_clock, 0.0],
                sslr_origin: [(native_pos.x / 256.0).floor() * 256.0, (native_pos.z / 256.0).floor() * 256.0, 0.0, 0.0],
                haze_world: haze_world.to_cols_array_2d(),
                haze: [self.haze_params[0], self.haze_params[1], haze_w as f32, haze_h as f32],
                dark_post: dark_cluster,
                needle_seg: dark_needles.0,
                needle_w: dark_needles.1,
            }),
        );
        self.prev_view_proj = view_proj;

        // HDR Bloom + ACES Filmic Composite -> Motion Blur -> FXAA -> FSR 1.0 -> swapchain
        {
            let run_post = |encoder: &mut wgpu::CommandEncoder, label: &str, out: &wgpu::TextureView, pipe: &wgpu::RenderPipeline, bg: &wgpu::BindGroup| {
                // ÖLÇÜM (geçici): draw_mask 128 bloom, 256 composite+fxaa, 512 fsr, 2048 sslr/ssao geçişlerini atlar
                let skip = (self.draw_mask & 128 != 0 && label.starts_with("bloom"))
                    || (self.draw_mask & 256 != 0 && (label == "post-composite" || label == "post-fxaa"))
                    || (self.draw_mask & 512 != 0 && (label == "post-easu" || label == "post-rcas"));
                if skip { return; }
                let mut p = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some(label),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: out,
                        resolve_target: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: self.prof.rp(label),
                    occlusion_query_set: None,
                });
                p.set_pipeline(pipe);
                p.set_bind_group(0, bg, &[]);
                p.draw(0..3, 0..1);
            };
            // rain3d.js: sahne kopyası okunarak damlalar çözülmüş HDR'ye karışır (haze'den önce)
            if self.rain3d_count > 0 {
                encoder.copy_texture_to_texture(
                    wgpu::TexelCopyTextureInfo { texture: &self.hdr_resolve_tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                    wgpu::TexelCopyTextureInfo { texture: &self.rain3d_scene, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                    wgpu::Extent3d { width: self.rain3d_size.0, height: self.rain3d_size.1, depth_or_array_layers: 1 },
                );
                let mut p = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("rain3d"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &self.hdr_resolve_view,
                        resolve_target: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: self.prof.rp("rain3d"),
                    occlusion_query_set: None,
                });
                p.set_pipeline(&self.rain3d_pipeline);
                p.set_bind_group(0, &self.rain3d_bg, &[]);
                p.set_vertex_buffer(0, self.rain3d_pos.slice(..));
                p.set_vertex_buffer(1, self.rain3d_dir.slice(..));
                p.draw(0..6, 0..self.rain3d_count);
            }
            // webgpu/rain-haze.js: ilk post geçişi (SSLR'den önce); yalnız yoğunluk > 0 ve hacim yüklüyse
            if self.haze_params[0] > 0.0 {
                if let Some(noise_bg) = &self.haze_noise_bg {
                    let mut p = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("haze-integrate"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &self.haze.density_view,
                            resolve_target: None,
                            ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: self.prof.rp("haze-integrate"),
                        occlusion_query_set: None,
                    });
                    p.set_pipeline(&self.haze.integrate_pipe);
                    p.set_bind_group(0, &self.haze.integrate_bg, &[]);
                    p.set_bind_group(1, &self.sslr_detail_bg, &[]);
                    p.set_bind_group(2, noise_bg, &[]);
                    p.draw(0..3, 0..1);
                    drop(p);
                    let mut p = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("haze-apply"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &self.hdr_resolve_view,
                            resolve_target: None,
                            ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: self.prof.rp("haze-apply"),
                        occlusion_query_set: None,
                    });
                    p.set_pipeline(&self.haze.apply_pipe);
                    p.set_bind_group(0, &self.haze.apply_bg, &[]);
                    p.draw(0..3, 0..1);
                }
            }
            // webgpu/sslr.js: yalnız ıslakken (wet > early-out); SSAO'dan önce
            let sslr_active = sslr_wet > 0.002;
            if sslr_active {
                let run_detail = |encoder: &mut wgpu::CommandEncoder, label: &str, out: &wgpu::TextureView, pipe: &wgpu::RenderPipeline, bg: &wgpu::BindGroup| {
                    let mut p = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some(label),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: out,
                            resolve_target: None,
                            ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: self.prof.rp(label),
                        occlusion_query_set: None,
                    });
                    p.set_pipeline(pipe);
                    p.set_bind_group(0, bg, &[]);
                    p.set_bind_group(1, &self.sslr_detail_bg, &[]);
                    p.draw(0..3, 0..1);
                };
                run_detail(&mut encoder, "sslr-trace", &self.sslr.trace_view, &self.sslr.trace_pipe, &self.sslr.trace_bg);
                run_post(&mut encoder, "sslr-sample", &self.sslr.sample_view, &self.sslr.sample_pipe, &self.sslr.sample_bg);
                run_post(&mut encoder, "sslr-blur-h", &self.sslr.blur_a_view, &self.sslr.blur_h_pipe, &self.sslr.blur_h_bg);
                run_post(&mut encoder, "sslr-blur-v", &self.sslr.blur_b_view, &self.sslr.blur_v_pipe, &self.sslr.blur_v_bg);
                run_detail(&mut encoder, "sslr-composite", &self.sslr.hdr_view, &self.sslr.composite_pipe, &self.sslr.composite_bg);
            }
            // csp-post.js / compute-exposure.js: SSAO'dan sonra, bloom/composite'ten önce
            // GPU Compute Auto-Exposure (src/webgpu/compute-exposure.js + src/csp-post.js)
            // Measures screen & probe cube at 4 Hz (0.25s), updates recurrence + Pure LUT coefficients every frame
            {
                self.exposure_meter_timer += dt;
                let do_meter = self.exposure_meter_timer >= 0.25;
                if do_meter {
                    self.exposure_meter_timer = 0.0;
                }
                let has_cube = self.probe_primed >= 6;
                self.queue.write_buffer(
                    &self.exposure_input_buf,
                    0,
                    bytemuck::bytes_of(&ExposureInputUniform {
                        delta: dt.clamp(0.0, 0.05),
                        ambient: self.exposure_ambient,
                        up_visibility: self.exposure_up_vis,
                        interior: if cockpit_view { 1.0 } else { 0.0 },
                        has_screen: 1.0,
                        has_cube: if has_cube { 1.0 } else { 0.0 },
                        _pad0: 0.0,
                        _pad1: 0.0,
                    }),
                );
                let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("gpu-auto-exposure"),
                    timestamp_writes: self.prof.cp("gpu-auto-exposure"),
                });
                cpass.set_bind_group(0, &self.exposure_bg[sslr_active as usize], &[]);
                if do_meter {
                    cpass.set_pipeline(&self.exposure_screen_pipeline);
                    cpass.dispatch_workgroups(1, 1, 1);
                    if has_cube {
                        cpass.set_pipeline(&self.exposure_cube_pipeline);
                        cpass.dispatch_workgroups(1, 1, 1);
                    }
                }
                cpass.set_pipeline(&self.exposure_update_pipeline);
                cpass.dispatch_workgroups(1, 1, 1);
            }
            // Pass 3: kuru havada (bloom_strength <= 0.0001) bloom-down (4x) +
            // bloom-up (3x) atlanır (~0.36 ms); post-composite 1x1 siyah dokuyla
            // (katkı bitsel 0) temiz çalışır. Eski yol (pp-filter kapalı,
            // p[7].z <= 0.5) sabit 0.42 katsayıyla çalıştığı için orada atlama yapılmaz.
            let bloom_strength = self.post_profile[7][0];
            let bloom_active = self.post_profile[7][2] <= 0.5 || bloom_strength > 0.0001;
            let n = self.bloom.down_views.len();
            if bloom_active {
                for i in 0..n {
                    let pipe = if i == 0 { &self.post_down_first_pipeline } else { &self.post_down_pipeline };
                    run_post(&mut encoder, "bloom-down", &self.bloom.down_views[i], pipe, if i == 0 && sslr_active { &self.bloom.wet_down_bg } else { &self.bloom.down_bgs[i] });
                }
                for i in (0..n - 1).rev() {
                    run_post(&mut encoder, "bloom-up", &self.bloom.up_views[i], &self.post_up_pipeline, &self.bloom.up_bgs[i]);
                }
            }
            run_post(&mut encoder, "post-composite", &self.bloom.ldr_view, &self.post_composite_pipeline,
                if bloom_active { &self.bloom.composite_bg[sslr_active as usize] } else { &self.bloom.composite_black_bg[sslr_active as usize] });
            // Direksiyon LED halo'ları (composer.js: ppFilter geçişinden sonra, yalnız kokpitte; webgpu/wheel-lights.js)
            const HALO_RPM: [f32; 5] = [2900.0, 4500.0, 5500.0, 6500.0, 7000.0];
            let halo_blink = engine_rpm < 7200.0 || ((time * 12.0) as u32) % 2 != 0;
            if cockpit_view && halo_blink && engine_rpm >= HALO_RPM[0] && !self.halo_meshes.is_empty() {
                let mut hp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("wheel-halo"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &self.bloom.ldr_view,
                        resolve_target: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: self.prof.rp("wheel-halo"),
                    occlusion_query_set: None,
                });
                hp.set_pipeline(&self.halo_pipeline);
                hp.set_bind_group(0, &self.frame_bind_group, &[]);
                hp.set_bind_group(2, &self.car_xform_bg_steer, &[]);
                hp.set_bind_group(3, &self.halo_depth_bg, &[]);
                for (led, mat_id, vb, count) in &self.halo_meshes {
                    if engine_rpm < HALO_RPM[*led] { continue; }
                    let Some(mat) = self.car_materials.get(mat_id) else { continue };
                    hp.set_bind_group(1, &mat.bind_group, &[]);
                    hp.set_vertex_buffer(0, vb.slice(..));
                    hp.draw(0..*count, 0..1);
                }
            }
            // lens-stack.js sırası: tonemap -> motion blur -> FXAA (DOF R35'te kapalı).
            // CPU kapısı: kalite kapısı kapalıysa veya kamera duruyorsa geçiş
            // koşmaz (0 maliyet); shader içi speed/kokpit/gökyüzü erken çıkışları
            // yedekte durur. Ölçüm maskesi 256 (composite+fxaa) bulanıklığı da atlar.
            let mb_wanted = motion_blur_active(self.motion_blur_enabled, speed_mps)
                && self.draw_mask & 256 == 0;
            if mb_wanted {
                run_post(&mut encoder, "post-motion-blur", &self.bloom.mb_view, &self.post_motion_blur_pipeline, &self.bloom.mb_bg);
            }
            // 4x MSAA varken post-fxaa ince kokpit yazilarini bulandirmamasi icin atlanir (~0.21 ms kazanc).
            // FSR 1.0 (webgpu/fsr.js): EASU 1080p -> canvas (gamma 2.0, RGBA8), RCAS -> ekran
            run_post(&mut encoder, "post-easu", &self.fsr_easu_view, &self.post_easu_pipeline,
                if mb_wanted { &self.bloom.easu_mb_bg } else { &self.bloom.easu_ldr_bg });
            run_post(&mut encoder, "post-rcas", &target_view, &self.post_rcas_pipeline, &self.fsr_rcas_bg);
        }

        let debug_copy = self.exposure_debug_on && !self.exposure_debug_pending.load(std::sync::atomic::Ordering::Relaxed);
        if debug_copy {
            encoder.copy_buffer_to_buffer(&self.exposure_state_buf, 0, &self.exposure_staging, 0, 128);
        }
        self.prof.resolve(&mut encoder);
        self.queue.submit(std::iter::once(encoder.finish()));
        self.prof.read_back();
        if debug_copy {
            self.exposure_debug_pending.store(true, std::sync::atomic::Ordering::Relaxed);
            let store = self.exposure_debug.clone();
            let pending = self.exposure_debug_pending.clone();
            let staging = self.exposure_staging.clone();
            self.exposure_staging.slice(..).map_async(wgpu::MapMode::Read, move |result| {
                if result.is_ok() {
                    let data = staging.slice(..).get_mapped_range();
                    *store.lock().unwrap() = bytemuck::cast_slice::<u8, f32>(&data).to_vec();
                    drop(data);
                    staging.unmap();
                }
                pending.store(false, std::sync::atomic::Ordering::Relaxed);
            });
        }
        frame.present();
        self.last_draw_calls = draw_calls;
        if !self.use_indirect() { self.traffic_stats = (traffic_tris, traffic_batches); }
        self.last_visible_tiles = visible_tiles;
        Ok(())
    }
}

fn create_attachments(
    device: &wgpu::Device,
    width: u32,
    height: u32,
) -> (
    wgpu::TextureView,
    wgpu::TextureView,
    wgpu::TextureView,
    u32,
    u32,
    wgpu::Texture,
) {
    let msaa = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("msaa-hdr"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: MSAA_SAMPLES,
        dimension: wgpu::TextureDimension::D2,
        format: HDR_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let hdr_resolve = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("hdr-resolve"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: HDR_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let depth = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("depth32f"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: MSAA_SAMPLES,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth32Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    (
        msaa.create_view(&Default::default()),
        depth.create_view(&Default::default()),
        hdr_resolve.create_view(&Default::default()),
        (width / 4).max(1),
        (height / 4).max(1),
        hdr_resolve,
    )
}

/// webgpu/sslr.js: trace (yarı çöz.) -> sample -> blur H -> blur V -> composite (tam çöz.), yalnız ıslakken çalışır.
struct SslrChain {
    trace_view: wgpu::TextureView,
    sample_view: wgpu::TextureView,
    blur_a_view: wgpu::TextureView,
    blur_b_view: wgpu::TextureView,
    hdr_view: wgpu::TextureView,
    trace_bg: wgpu::BindGroup,
    sample_bg: wgpu::BindGroup,
    blur_h_bg: wgpu::BindGroup,
    blur_v_bg: wgpu::BindGroup,
    composite_bg: wgpu::BindGroup,
    trace_pipe: wgpu::RenderPipeline,
    sample_pipe: wgpu::RenderPipeline,
    blur_h_pipe: wgpu::RenderPipeline,
    blur_v_pipe: wgpu::RenderPipeline,
    composite_pipe: wgpu::RenderPipeline,
}

#[allow(clippy::too_many_arguments)]
fn make_sslr_chain(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    uni: &wgpu::Buffer,
    sampler: &wgpu::Sampler,
    hdr: &wgpu::TextureView,
    exposure_state: &wgpu::Buffer,
    depth_view: &wgpu::TextureView,
    width: u32,
    height: u32,
    trace_pipe: wgpu::RenderPipeline,
    sample_pipe: wgpu::RenderPipeline,
    blur_h_pipe: wgpu::RenderPipeline,
    blur_v_pipe: wgpu::RenderPipeline,
    composite_pipe: wgpu::RenderPipeline,
) -> SslrChain {
    let mk = |label: &str, w: u32, h: u32| {
        device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: w.max(1), height: h.max(1), depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: HDR_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default())
    };
    let hw = ((width as f32) * 0.5).round() as u32; // SSLR_SCALE 0,5
    let hh = ((height as f32) * 0.5).round() as u32;
    let trace_view = mk("sslr-trace", hw, hh);
    let sample_view = mk("sslr-sample", hw, hh);
    let blur_a_view = mk("sslr-blur-a", hw, hh);
    let blur_b_view = mk("sslr-blur-b", hw, hh);
    let hdr_view = mk("hdr-sslr", width, height);
    let mk_bg = |label: &str, src: &wgpu::TextureView, aux: &wgpu::TextureView| {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(label),
            layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: uni.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(src) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(sampler) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(aux) },
                wgpu::BindGroupEntry { binding: 4, resource: exposure_state.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(depth_view) },
            ],
        })
    };
    SslrChain {
        trace_bg: mk_bg("sslr-trace", hdr, hdr),
        sample_bg: mk_bg("sslr-sample", &trace_view, hdr),
        blur_h_bg: mk_bg("sslr-blur-h", &sample_view, hdr),
        blur_v_bg: mk_bg("sslr-blur-v", &blur_a_view, hdr),
        composite_bg: mk_bg("sslr-composite", hdr, &blur_b_view),
        trace_view,
        sample_view,
        blur_a_view,
        blur_b_view,
        hdr_view,
        trace_pipe,
        sample_pipe,
        blur_h_pipe,
        blur_v_pipe,
        composite_pipe,
    }
}

/// webgpu/rain-haze.js: 40% çözünürlükte yoğunluk integrali (R8Unorm) + HDR sahneye alfa karışımı.
struct HazeChain {
    density_view: wgpu::TextureView,
    integrate_bg: wgpu::BindGroup,
    apply_bg: wgpu::BindGroup,
    integrate_pipe: wgpu::RenderPipeline,
    apply_pipe: wgpu::RenderPipeline,
}

#[allow(clippy::too_many_arguments)]
fn make_haze_chain(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    uni: &wgpu::Buffer,
    sampler: &wgpu::Sampler,
    hdr: &wgpu::TextureView,
    exposure_state: &wgpu::Buffer,
    depth_view: &wgpu::TextureView,
    width: u32,
    height: u32,
    integrate_pipe: wgpu::RenderPipeline,
    apply_pipe: wgpu::RenderPipeline,
) -> HazeChain {
    let w = ((width as f32) * 0.4).round().max(1.0) as u32;
    let h = ((height as f32) * 0.4).round().max(1.0) as u32;
    let density_view = device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("haze-density"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&Default::default());
    let mk_bg = |label: &str, src: &wgpu::TextureView, aux: &wgpu::TextureView| {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(label),
            layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: uni.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(src) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(sampler) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(aux) },
                wgpu::BindGroupEntry { binding: 4, resource: exposure_state.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(depth_view) },
            ],
        })
    };
    HazeChain {
        integrate_bg: mk_bg("haze-integrate", hdr, hdr),
        // uygulama HDR'ye yazar: HDR'yi aynı anda okumamak için aux da yoğunluk hedefi
        apply_bg: mk_bg("haze-apply", &density_view, &density_view),
        density_view,
        integrate_pipe,
        apply_pipe,
    }
}

/// csp-post.js CspBloomPass.setSize (balanced): 4 seviye, ölçek 1/4 (üst sınır 512), her seviye yarıya iner.
struct BloomChain {
    down_views: Vec<wgpu::TextureView>,
    up_views: Vec<wgpu::TextureView>,
    down_bgs: Vec<wgpu::BindGroup>,
    up_bgs: Vec<wgpu::BindGroup>,
    composite_bg: [wgpu::BindGroup; 2],
    composite_black_bg: [wgpu::BindGroup; 2],
    wet_down_bg: wgpu::BindGroup,
    ldr_view: wgpu::TextureView,
    mb_bg: wgpu::BindGroup,
    mb_view: wgpu::TextureView,
    fxaa_bg: wgpu::BindGroup,
    fxaa_mb_bg: wgpu::BindGroup,
    fxaa_view: wgpu::TextureView,
    easu_bg: wgpu::BindGroup,
    easu_ldr_bg: wgpu::BindGroup,
    easu_mb_bg: wgpu::BindGroup,
}

fn make_bloom_chain(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    uni: &wgpu::Buffer,
    sampler: &wgpu::Sampler,
    hdr: &wgpu::TextureView,
    wet: &wgpu::TextureView,
    exposure_state: &wgpu::Buffer,
    depth_view: &wgpu::TextureView,
    width: u32,
    height: u32,
) -> BloomChain {
    let count = 4usize;
    let ratio = (0.25f32).min(512.0 / width as f32).min(512.0 / height as f32);
    let sizes: Vec<(u32, u32)> = (0..count)
        .map(|i| {
            let k = 2f32.powi(i as i32);
            (((width as f32 * ratio / k).ceil() as u32).max(1), ((height as f32 * ratio / k).ceil() as u32).max(1))
        })
        .collect();
    let mk_tex = |label: &str, (w, h): (u32, u32)| {
        device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: HDR_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default())
    };
    let down_views: Vec<_> = sizes.iter().map(|s| mk_tex("bloom-level", *s)).collect();
    let up_views: Vec<_> = sizes.iter().take(count - 1).map(|s| mk_tex("bloom-combine", *s)).collect();
    let mk_bg = |label: &str, src: &wgpu::TextureView, aux: &wgpu::TextureView| {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(label),
            layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: uni.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(src) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(sampler) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(aux) },
                wgpu::BindGroupEntry { binding: 4, resource: exposure_state.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(depth_view) },
            ],
        })
    };
    let down_bgs = (0..count).map(|i| mk_bg("bloom-down", if i == 0 { hdr } else { &down_views[i - 1] }, hdr)).collect();
    let up_bgs = (0..count - 1)
        .map(|i| mk_bg("bloom-up", if i == count - 2 { &down_views[count - 1] } else { &up_views[i + 1] }, &down_views[i]))
        .collect();
    let mk_ldr = |label: &str, format: wgpu::TextureFormat| {
        device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default())
    };
    let wet_down_bg = mk_bg("wet-bloom-down", wet, wet);
    let composite_bg = [hdr, wet].map(|src| mk_bg("post-comp", src, &up_views[0]));
    // Pass 3: bloom atlandığında (strength <= 0.0001) composite bayat doku
    // yerine 1x1 siyah örnekler — katkı bitsel 0 olur, geçişler koşmaz.
    // (wgpu dokuları sıfır-ilklenir, yazma gerekmez.)
    let black_view = device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("bloom-black"),
            size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: HDR_FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&Default::default());
    let composite_black_bg = [hdr, wet].map(|src| mk_bg("post-comp-black", src, &black_view));
    // Preserve linear shadow detail until FXAA encodes gamma-2 for FSR.
    let ldr_view = mk_ldr("post-ldr", HDR_FORMAT);
    let mb_bg = mk_bg("post-mb", &ldr_view, hdr);
    // Bulanık ara hedef doğrusal HDR'de tutulur (8-bit'e kısılsaydı parlak
    // far/alev kuyrukları 1.0'da kırpılırdı); FXAA buradan okuyup gamma-2 kodlar.
    let mb_view = mk_ldr("post-mb-out", HDR_FORMAT);
    let fxaa_bg = mk_bg("post-fxaa", &ldr_view, hdr);
    let fxaa_mb_bg = mk_bg("post-fxaa-mb", &mb_view, hdr);
    let fxaa_view = mk_ldr("post-fxaa-out", wgpu::TextureFormat::Rgba8Unorm);
    let easu_bg = mk_bg("post-easu", &fxaa_view, hdr);
    let easu_ldr_bg = mk_bg("post-easu-ldr", &ldr_view, hdr);
    let easu_mb_bg = mk_bg("post-easu-mb", &mb_view, hdr);
    BloomChain { wet_down_bg, down_views, up_views, down_bgs, up_bgs, composite_bg, composite_black_bg, ldr_view, mb_bg, mb_view, fxaa_bg, fxaa_mb_bg, fxaa_view, easu_bg, easu_ldr_bg, easu_mb_bg }
}

// FSR çıktı hedefi: EASU sonucu (RGBA8, gamma 2.0) ve RCAS'ın bu hedefi okuyan bind group'u.
fn sky_entries<'a>(
    buf: &'a wgpu::Buffer,
    star: &'a wgpu::TextureView,
    nebula: &'a wgpu::TextureView,
    moon: &'a wgpu::TextureView,
    sampler: &'a wgpu::Sampler,
    cloud_noise: &'a wgpu::TextureView,
    cloud_sampler: &'a wgpu::Sampler,
) -> [wgpu::BindGroupEntry<'a>; 7] {
    [
        wgpu::BindGroupEntry { binding: 0, resource: buf.as_entire_binding() },
        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(star) },
        wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(nebula) },
        wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(sampler) },
        wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(cloud_noise) },
        wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::Sampler(cloud_sampler) },
        wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(moon) },
    ]
}

fn encode_mip_srgb(c: f32) -> u8 {
    let e = if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
    (e * 255.0 + 0.5) as u8
}

// Only reuse intervals entirely within one rounded byte. At a transition
// evaluate the original expression with the unquantized average.
fn srgb_mip_table() -> &'static [u8] {
    static TABLE: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| (0..=65536).map(|i| encode_mip_srgb(i as f32 / 65536.0)).collect())
}

#[inline]
fn encode_mip_cached(table: &[u8], avg: f32) -> u8 {
    let i = ((avg * 65536.0) as usize).min(65535);
    if table[i] == table[i + 1] { table[i] } else { encode_mip_srgb(avg) }
}

#[test]
fn mip_srgb_matches_original() {
    let table = srgb_mip_table();
    for i in 0..=1_048_576 {
        let avg = i as f32 / 1_048_576.0;
        assert_eq!(encode_mip_cached(table, avg), encode_mip_srgb(avg));
    }
}

// RGBA8 görüntü + 2x2 kutu filtreli mip zinciri (three: generateMipmaps; sRGB doku doğrusal uzayda ortalanır).
fn write_mipped_into(queue: &wgpu::Queue, tex: &wgpu::Texture, w: u32, h: u32, rgba: &[u8], srgb: bool) {
    let levels = 32 - w.max(h).leading_zeros();
    let to_lin = std::array::from_fn::<_, 256, _>(|i| {
        let c = i as f32 / 255.0;
        if !srgb { c } else if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    });
    let table = srgb.then(srgb_mip_table);
    let (mut cw, mut ch) = (w, h);
    let mut data = std::borrow::Cow::Borrowed(&rgba[..(w * h * 4) as usize]);
    for level in 0..levels {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: tex, mip_level: level, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            &data,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(cw * 4), rows_per_image: Some(ch) },
            wgpu::Extent3d { width: cw, height: ch, depth_or_array_layers: 1 },
        );
        if level + 1 == levels { break; }
        let (nw, nh) = ((cw / 2).max(1), (ch / 2).max(1));
        let mut next = vec![0u8; (nw * nh * 4) as usize];
        for y in 0..nh {
            for x in 0..nw {
                for c in 0..4usize {
                    let at = |xx: u32, yy: u32| data[(((yy.min(ch - 1)) * cw + xx.min(cw - 1)) * 4) as usize + c];
                    let v = |xx: u32, yy: u32| if c == 3 { at(xx, yy) as f32 / 255.0 } else { to_lin[at(xx, yy) as usize] };
                    let avg = (v(2 * x, 2 * y) + v(2 * x + 1, 2 * y) + v(2 * x, 2 * y + 1) + v(2 * x + 1, 2 * y + 1)) * 0.25;
                    next[((y * nw + x) * 4) as usize + c] = if c == 3 || !srgb { (avg * 255.0 + 0.5) as u8 } else { encode_mip_cached(table.unwrap(), avg) };
                }
            }
        }
        data = std::borrow::Cow::Owned(next);
        cw = nw;
        ch = nh;
    }
}

fn upload_mipped(device: &wgpu::Device, queue: &wgpu::Queue, label: &str, w: u32, h: u32, rgba: &[u8], srgb: bool) -> (wgpu::Texture, wgpu::TextureView) {
    let levels = 32 - w.max(h).leading_zeros();
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: levels,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: if srgb { wgpu::TextureFormat::Rgba8UnormSrgb } else { wgpu::TextureFormat::Rgba8Unorm },
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    write_mipped_into(queue, &tex, w, h, rgba, srgb);
    let view = tex.create_view(&Default::default());
    (tex, view)
}

fn make_fsr_output(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    uni: &wgpu::Buffer,
    sampler: &wgpu::Sampler,
    aux: &wgpu::TextureView,
    exposure_state: &wgpu::Buffer,
    depth_view: &wgpu::TextureView,
    width: u32,
    height: u32,
) -> (wgpu::TextureView, wgpu::BindGroup) {
    let view = device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("fsr-easu-out"),
            size: wgpu::Extent3d { width: width.max(1), height: height.max(1), depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&Default::default());
    let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("post-rcas"),
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: uni.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(sampler) },
            wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(aux) },
            wgpu::BindGroupEntry { binding: 4, resource: exposure_state.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(depth_view) },
        ],
    });
    (view, bg)
}

#[allow(clippy::too_many_arguments)]
/// csp-rain.js rainRoadMaterial: /^(?:mat_road_(?!.*(?:tunnel|side))|roadr\d|asphalt(?:_|$))/i, shutoko-map.js wetRoad:
/// şeffaf olmayan ve alphaTest'siz malzeme.
fn is_rain_road_material(def: &ManifestMaterial) -> bool {
    if def.transparent || def.alpha_test > 0.0 {
        return false;
    }
    let n = def.name.to_lowercase();
    if let Some(rest) = n.strip_prefix("mat_road_") {
        let _ = rest;
        return !n.contains("tunnel") && !n.contains("side");
    }
    if let Some(rest) = n.strip_prefix("roadr") {
        return rest.chars().next().map_or(false, |c| c.is_ascii_digit());
    }
    if let Some(rest) = n.strip_prefix("asphalt") {
        return rest.is_empty() || rest.starts_with('_');
    }
    false
}


fn build_gpu_material(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    view: &wgpu::TextureView,
    em_view: &wgpu::TextureView,
    nm_view: &wgpu::TextureView,
    dt_view: &wgpu::TextureView,
    dn_view: &wgpu::TextureView,
    has_em_map: bool,
    has_nm_map: bool,
    has_dt_map: bool,
    has_dn_map: bool,
    def: &ManifestMaterial,
) -> GpuMaterial {
    // shutoko-map.js: emissive yalnız emissiveMap varsa uygulanır (emissive = emissiveFactor * emissiveScale);
    // emissiveMap yoksa emissive Color(0). Manifestte `emissive` bayrağı yok (MeshBasicMaterial dalı çalışmaz).
    let em_scale = if has_em_map { map_emissive_scale(def.emissive_factor) } else { 0.0 };
    let em_base = def.emissive_factor;
    // Tel çit: eşik 0 (ham alfa kapsama); diğer a2c malzemeleri eşikli smoothstep kullanır (shutoko-map.js).
    let wire = is_wire_cutout(def);
    let foliage = is_foliage(def);
    let alpha_test = if wire { 0.0 } else { def.alpha_test };
    let uni = MaterialUniform {
        base_color: def.color,
        emissive: [
            em_base[0] * em_scale,
            em_base[1] * em_scale,
            em_base[2] * em_scale,
            if foliage { 1.0 } else { def.roughness },
        ],
        params: [
            alpha_test,
            if def.map.is_some() { 1.0 } else { 0.0 },
            if has_em_map { 1.0 } else { 0.0 },
            if has_nm_map { def.normal_strength.clamp(0.0, 2.0) } else { 0.0 },
        ],
        detail: [
            def.detail_scale[0].max(0.01),
            def.detail_scale[1].max(0.01),
            // bit0: detailMap, bit1: detailNormalMap, bit2: rainRoadMaterial, bit3: wireCoverage (flatShading + alpha<=0 discard), bit4: foliage (ksTree)
            (has_dt_map as u32
                + 2 * has_dn_map as u32
                + 4 * is_rain_road_material(def) as u32
                + 8 * wire as u32
                + 16 * foliage as u32) as f32,
            // shutoko-map.js nightEmissives: emissiveMap varsa ve koşul ALWAYS_ON / ^BLINK / RAINBOW değilse
            // gece ölçeği uygulanır; taban koşul varsa 0, yoksa DAY_WINDOW_FLOOR 0,12.
            match def.emissive_condition.as_deref() {
                _ if !has_em_map => 1.0,
                Some(c) if c == "ALWAYS_ON" || c.starts_with("BLINK") || c.contains("RAINBOW") => 1.0,
                Some(_) => 0.0,
                None => 0.12,
            },
        ],
    };
    let buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(&def.name),
        contents: bytemuck::bytes_of(&uni),
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(&def.name),
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: buf.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(view) },
            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(sampler) },
            wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(em_view) },
            wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(nm_view) },
            wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(dt_view) },
            wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(dn_view) },
        ],
    });
    GpuMaterial {
        bind_group,
        double_sided: def.double_sided,
        transparent: def.transparent,
        rank: crate::map_layers::layer_rank(&def.name),
        mode: if def.transparent { 2 } else if map_alpha_to_coverage(def) { 1 } else if alpha_test > 0.0 { 0 } else { 4 },
    }
}


/// shutoko-map.js `emissiveScale(name, factor)` (EMISSIVE_CAPS): en parlak kanal sınıra göre kısılır.
fn map_emissive_scale(factor: [f32; 3]) -> f32 {
    let peak = factor[0].max(factor[1]).max(factor[2]).max(1e-6);
    for (limit, cap) in [(1.0_f32, None), (10.0, Some(0.35_f32)), (100.0, Some(1.2)), (f32::INFINITY, Some(3.0))] {
        if peak <= limit {
            return cap.map_or(1.0, |c| (c / peak).min(1.0));
        }
    }
    1.0
}

fn is_wire_cutout(def: &ManifestMaterial) -> bool {
    if def.alpha_test <= 0.0 { return false; }
    let name = def.name.to_ascii_lowercase();
    name.contains("fence") || name.contains("wire") || name.contains("kanaami") || name.match_indices("_ami").any(|(i, m)| {
        let rest = &name[i + m.len()..];
        rest.is_empty() || rest.starts_with('_')
    })
}

fn is_foliage(def: &ManifestMaterial) -> bool {
    if def.alpha_test <= 0.0 { return false; }
    if def.shader == "ksTree" { return true; }
    let name = def.name.to_ascii_lowercase();
    ["tree", "bush", "ikegaki", "syokubutu"].iter().any(|key| {
        name.starts_with(key) || name.match_indices(&format!("_{key}")).next().is_some()
    })
}

/// Reference: alphaToCoverage = wireCoverage || foliage || roadPaint (src/shutoko-map.js).
fn map_alpha_to_coverage(def: &ManifestMaterial) -> bool {
    is_wire_cutout(def) || is_foliage(def) || (def.alpha_test > 0.0 && def.name.starts_with("mat_line"))
}

fn traffic_group_in_view(
    instances: &[TrafficInstance], first: u32, count: u32, frustum: &Frustum,
) -> bool {
    instances[first as usize..(first + count) as usize].iter().any(|instance| {
        let [x, y, z, _] = instance.col3;
        frustum.intersects_sphere(Vec3::new(x, y + 0.8, z), 8.0)
    })
}

#[cfg(test)]
mod car_visibility_tests {
    use super::*;
    #[test]
    fn part_slots_follow_gpu_transforms() {
        let groups = [0, 1, 2, 3, 30, 31, 32, 33, 41, 34, 35, 36, 37, 38, 39];
        for (slot, group) in groups.into_iter().enumerate() {
            assert_eq!(car_slot(group), slot);
        }
        for group in 4..=8 { assert_eq!(car_slot(group), 1); }
        for group in [10, 29, 40, 255] { assert_eq!(car_slot(group), 0); }
    }
}

#[cfg(test)]
mod remote_skin_isolation_tests {
    use super::{remote_texture_source, RemoteTextureSource as S};

    #[test]
    fn peer_skin_precedes_base_and_local_skin_is_never_a_fallback() {
        assert_eq!(remote_texture_source(12, false, true, true, true, true, false), S::Peer);
        assert_eq!(remote_texture_source(12, false, false, true, true, true, false), S::OriginalBase);
        assert_eq!(remote_texture_source(12, false, false, false, true, true, false), S::Neutral);
        assert_eq!(remote_texture_source(12, false, false, false, true, false, false), S::EmbeddedBase);
    }

    #[test]
    fn missing_body_decal_keeps_flat_remote_paint_and_local_displays_are_hidden() {
        assert_eq!(remote_texture_source(12, true, false, false, true, true, false), S::TransparentBody);
        assert_eq!(remote_texture_source(12, true, true, false, false, false, false), S::Peer);
        assert_eq!(remote_texture_source(12, false, false, true, true, false, true), S::Neutral);
        assert_eq!(remote_texture_source(-1, false, false, false, false, false, false), S::Neutral);
    }
}

#[cfg(test)]
mod map_visibility_tests {
    use super::*;

    #[test]
    fn indexed_bounds_respect_both_offsets_and_ignore_unused_vertices() {
        let mut verts = [[0.0f32; 12]; 5];
        for (v, x) in verts.iter_mut().zip([-91., 7., 9., 8., 99.]) { v[0] = x; }
        let indices = [3u32, 3, 3, 2, 0, 1];
        let mut g = TileDrawGroup { material_id: 0, index_start: 3, index_count: 3, base_vertex: 1 };
        let bounds = map_group_bounds(&g, bytemuck::cast_slice(&verts), bytemuck::cast_slice(&indices));
        assert_eq!(bounds, Some((Vec3::X * 7., Vec3::X * 9.)));
        g.base_vertex = 5;
        assert!(map_group_bounds(&g, bytemuck::cast_slice(&verts), bytemuck::cast_slice(&indices)).is_none());
    }

    #[test]
    fn camera_specific_bounds_keep_edges_and_unknown_geometry() {
        let front = Frustum::from_view_proj(Mat4::IDENTITY);
        let other = Frustum::from_view_proj(Mat4::from_translation(Vec3::X * 4.));
        let origin = Vec3::new(-3200., 91., 14000.);
        let p = Vec3::new(-3196., 0., 13999.5);
        assert!(!map_group_visible(Some((p,p)), origin, &front));
        assert!(map_group_visible(Some((p,p)), origin, &other));
        assert!(map_group_visible(Some((p - Vec3::X * 3.,p)), origin, &front));
        assert!(map_group_visible(None, origin, &front));
    }
}

#[cfg(test)]
mod map_packing_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn indices_round_trip_or_keep_wide_buffer() {
        let raw = [0u32, 3, 65535];
        assert_eq!(compact_indices(bytemuck::cast_slice(&raw)).unwrap(), vec![0, 3, 65535]);
        assert!(compact_indices(bytemuck::cast_slice(&[0u32, 65536, 1])).is_none());
    }

    #[test]
    fn sharing_preserves_name_sensitive_and_nonopaque_materials() {
        let (ids, _) = canonical_materials(vec![
            json!({"name":"first"}), json!({"name":"second"}),
            json!({"name":"asphalt"}), json!({"name":"mat_line"}),
            json!({"name":"a","transparent":true}), json!({"name":"b","transparent":true}),
            json!({"name":"a","alphaTest":0.5}), json!({"name":"wire","alphaTest":0.5}),
            json!({"name":"a","depthWrite":false}), json!({"name":"b","depthWrite":false}),
            json!({"name":"a","unknown":true}), json!({"name":"b","unknown":false}),
        ]).unwrap();
        assert_eq!(ids, [0,0,2,3,4,5,6,7,8,9,10,11]);
    }
}

#[cfg(test)]
mod post_parity_tests {
    use super::*;

    #[test]
    fn motion_blur_bypass_matches_reference() {
        // lens-stack.js quality gate + shader `speed < 2.0` erken çıkışı.
        assert!(motion_blur_active(true, 2.0));
        assert!(motion_blur_active(true, -30.0));
        assert!(!motion_blur_active(true, 1.99));
        assert!(!motion_blur_active(true, 0.0));
        assert!(!motion_blur_active(false, 30.0));
    }

    #[test]
    fn rear_display_power_matches_car_model() {
        // car-model.js L1459-1460: enabled = screenOn && (geri || sayfa 3).
        assert!(rear_display_enabled(true, true, 0));
        assert!(rear_display_enabled(true, false, 3));
        assert!(!rear_display_enabled(true, false, 0));
        assert!(!rear_display_enabled(true, false, 2));
        assert!(!rear_display_enabled(false, true, 3));
    }

    #[test]
    fn music_overlay_yields_to_rear_feed_and_power() {
        // car-model.js L1461: screenOn && !rear.enabled iken müzik katmanı.
        assert!(music_overlay_allowed(true, true, false));
        assert!(!music_overlay_allowed(true, true, true));
        assert!(!music_overlay_allowed(false, true, false));
        assert!(!music_overlay_allowed(true, false, false));
    }
}
