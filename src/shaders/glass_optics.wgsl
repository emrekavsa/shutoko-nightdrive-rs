// Bağımsız cam suyu optiği portu: `src/glass-water-shaders.js` `waterOpticsShader`
// (satır 391-538) + `src/glass-refraction.js` uniform/çeşitken sözleşmesi
// (satır 87-104, 128-158, 253-290).
//
// Kapsam: rainWindscreen_impl `getWindscreenRainData` + `ksWindscreenFX_new_ps`
// su dalı. Sahne aydınlatması (L.calculate) ve cam baz dokusu bilerek yok:
// referans da bu dosyada onları üretmez.
//
// Bu dosya renderer'a bağlı değil: `renderer.rs` içinde `include_str!` yok,
// pipeline yok; canlı cam yolu mevcut shader'lar olarak kalır. Başka ajan
// `glass_water.wgsl` / `glass_rain.rs` üzerinde çalıştığı için giriş adı özgün
// (`fs_glass_optics`). Mevcut shader'lara dokunulmadı.
//
// Girdi / binding sözleşmesi (host kurarken):
//   @binding(0) water_map    : texture_2d<f32>  // su atlası, 2048² RGBA
//                                               // (b = yükseklik, a = örtü)
//   @binding(1) trace_map    : texture_2d<f32>  // finalizeTraces (x iz,
//                                               // y silecek hafızası,
//                                               // z yoğuşma, w oklüzyon)
//   @binding(2) blurred_map  : texture_2d<f32>  // finalizeBlurred (.r)
//   @binding(3) drop_detail  : texture_2d<f32>  // drops.dds: a damla maskesi,
//                                               // rg normal, LinearMipmapLinear
//                                               // (gerçek doku yok: 1x1 nötr
//                                               // yer tutucu, kapı gerekçesi)
//   @binding(4) scene_tex    : texture_2d<f32>  // çözümlenmiş HDR sahne kopyası
//                                               // (glass_capture_tex, HalfFloat)
//   @binding(5) env_map      : texture_cube<f32>// ortam küpü (probe.capture)
//   @binding(6) s_clamp      : sampler          // Linear + LinearMipmap +
//                                               // ClampToEdge: su/iz/final/
//                                               // sahne/ortam (referans render
//                                               // hedef varsayılanı)
//   @binding(7) u            : GlassOpticsUniform (aşağı bak)
//   @binding(8) s_repeat     : sampler          // Linear + LinearMipmap +
//                                               // Repeat: YALNIZ damla detayı
//                                               // (referans `RepeatWrapping`;
//                                               // detay UV'si 16+ karo taşar)
// Tepe nitelikleri (gerçek pane çorbası, `car_loader::GlassRainPane::proxy_*`):
//   @location(0) position      : vec3<f32> // araç-kök uzayı konum
//   @location(1) normal        : vec3<f32> // araç-kök uzayı normal
//   @location(2) rain_uv       : vec2<f32> // pane kutusu UV (0..1)
//   @location(3) rain_rect     : vec4<f32> // atlas dikdörtgeni (UV uzayı)
//   @location(4) rain_pane_attr: vec4<f32> // physical.xy + kind + slot
// Render sırası (`glass-refraction.js` `render` karşılığı, `renderer.rs`
// `GLASS_WATER_LIVE` arkası): su compute + damga → `water_write` mip zinciri
// → iz (LOD 3.5 su okur) → blur → `trace_read` mip zinciri → final
// (LOD 4.5 iz okur) → `final_read` mip zinciri + HDR `scene_tex` kopyası →
// proxy camlar ana derinliğe karşı `Load` ile çizilir (derinlik testi açık,
// yazma kapalı, polygonOffset -2, DoubleSide) → post zinciri. Başka ajan
// `glass_trace_final.wgsl` düzeltir; bu dosyadaki final okuma
// (`blurred_map`) onun çıkış dokusudur, şeması değişirse bağ yeniden kurulur.
// JS uniform eşlemesi (`glass-refraction.js`):
//   resolution  = uGlassResolution (piksel, örn 1920x1080)
//   scene_rain  = uGlassSceneRain (0..1 yağış şiddeti)
//   fading_inv  = uGlassFadingInv = clamp(100*wetness) (kuru camda 0: detaysız)
//   detail_scale.x = uDropDetailScale = 25/1.5083317 (cam metresi başına karo)
//   camera_world = uGlassCameraWorld (görünümden dünyaya)
// Fragment girdileri (varyantlar, `glMaterials` vertex enjeksiyonu):
//   rain_uv       = vRainUV (pane kutusu UV, 0..1)
//   rain_physical = vRainPhysical (pane fiziksel boy, metre)
//   rain_rect     = vRainRect (atlas dikdörtgeni, UV uzayı)
//   glass_pos     = vGlassPosition (görünüm-uzayı konum)
//   glass_normal  = vGlassNormal (görünüm-uzayı normal, normalMatrix)
// rain_pane varyantı taşınır ama bu pasta okunmaz (iz/silecek dalları atlas
// rect + id yerine doku içeriğinden gelir; pane id'ye göre dal yoktur).
//
// Sayısal sadakat notları:
// - `waterHeight` lod 1.5 öykünmesi: 0.5 texel ofsetli 4 tap ortalamasının
//   max(b, a)'sı; pane rect ölçeği YOK (kaynak `dv = vec2(.0005)` sabitini
//   atlas UV'sinde kullanır, rect ile çarpmaz).
// - `waterScene` kenar kelepçesi: `clamp(uv, pixel, 1-pixel)`.
// - Sahne kırılımı keskinlik terimi `bias -2 + refractionBlur`: bulanık su
//   dışında keskin kalır (`blurPx = exp2(max(0, blur-2))`).
// - Kir (`dirtColor`) 9 tap ağır bulanık sahnedir, `dirtPx = 14`.
// - Çıktı iki `mixLayer` adımıdır: önce su/iz, sonra yoğuşma.

struct GlassOpticsUniform {
    resolution: vec2<f32>,
    scene_rain: f32,
    fading_inv: f32,
    detail_scale: vec4<f32>,
    view_proj: mat4x4<f32>,
    view: mat4x4<f32>,
    model: mat4x4<f32>,
    camera_world: mat4x4<f32>,
};

@group(0) @binding(0) var water_map: texture_2d<f32>;
@group(0) @binding(1) var trace_map: texture_2d<f32>;
@group(0) @binding(2) var blurred_map: texture_2d<f32>;
@group(0) @binding(3) var drop_detail: texture_2d<f32>;
@group(0) @binding(4) var scene_tex: texture_2d<f32>;
@group(0) @binding(5) var env_map: texture_cube<f32>;
@group(0) @binding(6) var s_clamp: sampler;
@group(0) @binding(7) var<uniform> u: GlassOpticsUniform;
@group(0) @binding(8) var s_repeat: sampler;

fn optics_remap(v: f32, a: f32, b: f32) -> f32 {
    return clamp((v - a) / (b - a), 0.0, 1.0);
}

// Atlas canlı hedeftir ve tam mip zinciri taşır (`glass_mip.wgsl` blit,
// LOD 3.5/4.5 iz/final okumaları için). Optik yine de bilinçli seviye-0 okur:
// referans `waterOpticsShader` su atlasını `textureLod(..., 0)` + küçük
// bilinear tap gruplarıyla öykünür (`lod 1.5/2.5` yeniden inşası); burada
// `s_clamp` + rect kelepçesi aynı sözleşmeyi korur.
fn optics_water_sample(uv: vec2<f32>, rect: vec4<f32>) -> vec4<f32> {
    let edge = vec2<f32>(1.0 / 2048.0);
    return textureSampleLevel(water_map, s_clamp, clamp(uv, rect.xy + edge, rect.xy + rect.zw - edge), 0.0);
}

// accRainWindscreen_finalize_ps: h = max(yükseklik b, örtü a), lod 1.5 yerine
// 0.5 texel ofsetli 4 tap ortalaması.
fn optics_water_height(uv: vec2<f32>, rect: vec4<f32>) -> f32 {
    let o = 0.5 / 2048.0;
    let s0 = optics_water_sample(uv + vec2<f32>(o, o), rect);
    let s1 = optics_water_sample(uv + vec2<f32>(-o, o), rect);
    let s2 = optics_water_sample(uv + vec2<f32>(o, -o), rect);
    let s3 = optics_water_sample(uv + vec2<f32>(-o, -o), rect);
    let s = (s0 + s1 + s2 + s3) * 0.25;
    return max(s.b, s.a);
}

fn optics_scene(uv: vec2<f32>, pixel: vec2<f32>) -> vec3<f32> {
    return textureSampleLevel(scene_tex, s_clamp, clamp(uv, pixel, vec2<f32>(1.0) - pixel), 0.0).rgb;
}

struct GlassOpticsIn {
    @builtin(position) frag_coord: vec4<f32>,
    @location(0) rain_uv: vec2<f32>,
    @location(1) rain_physical: vec2<f32>,
    @location(2) rain_rect: vec4<f32>,
    @location(3) rain_pane: f32,
    @location(4) glass_pos: vec3<f32>,
    @location(5) glass_normal: vec3<f32>,
};

// Gerçek proxy tepe hattı (`glass-refraction.js` `glMaterials` vertex
// enjeksiyonu karşılığı):
//   vRainRect=rainRect; vRainUV=uv; vRainPhysical=rainPane.xy;
//   vRainPane=rainPane.z; vGlassPosition=(modelViewMatrix*vec4(position,1.)).xyz;
//   vGlassNormal=normalMatrix*normal;
// Konum/normal araç-kök uzayında bake edilmiştir; `model` proxy'nin
// `matrixWorld` karşılığıdır (createEntries: proxy.matrix.copy(mesh.matrixWorld)).
// `view` ile görünüm uzayına taşınır (referans modelViewMatrix).
struct GlassOpticsVertexIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) rain_uv: vec2<f32>,
    @location(3) rain_rect: vec4<f32>,
    @location(4) rain_pane_attr: vec4<f32>,
};

@vertex
fn vs_glass_optics(inp: GlassOpticsVertexIn) -> GlassOpticsIn {
    let world = u.model * vec4<f32>(inp.position, 1.0);
    let view_pos = u.view * world;
    // Rigid araç: normal matris = view*model üst 3x3 (ölçek yok sayılır).
    let view_n = normalize((u.view * u.model * vec4<f32>(inp.normal, 0.0)).xyz);
    var out: GlassOpticsIn;
    out.frag_coord = u.view_proj * world;
    out.rain_uv = inp.rain_uv;
    out.rain_physical = inp.rain_pane_attr.xy;
    out.rain_rect = inp.rain_rect;
    out.rain_pane = inp.rain_pane_attr.z;
    out.glass_pos = view_pos.xyz;
    out.glass_normal = view_n;
    return out;
}

@fragment
fn fs_glass_optics(inp: GlassOpticsIn) -> @location(0) vec4<f32> {
    let rect = inp.rain_rect;
    let atlas = rect.xy + inp.rain_uv * rect.zw;
    let layer_rain = optics_water_sample(atlas, rect);
    let o3 = 3.0 / 2048.0;
    let layer_blurred = (layer_rain
        + optics_water_sample(atlas + vec2<f32>(o3, 0.0), rect)
        + optics_water_sample(atlas - vec2<f32>(o3, 0.0), rect)
        + optics_water_sample(atlas + vec2<f32>(0.0, o3), rect)
        + optics_water_sample(atlas - vec2<f32>(0.0, o3), rect)) * 0.2;
    let layer_wiper = textureSampleLevel(trace_map, s_clamp, atlas, 0.0);
    let layer_blurred_x = textureSampleLevel(blurred_map, s_clamp, atlas, 0.0).r;
    let blurred_base = clamp(layer_blurred_x * 2.0, 0.0, 1.0) / 3.0;
    let blurred_forced = clamp(layer_blurred_x * 2.0 - 1.0, 0.0, 1.0);

    let actual_water = optics_remap(layer_rain.a + u.scene_rain * 0.2, 0.45, 0.75);
    let trail = layer_rain.b;
    var water = max(actual_water, trail);

    // Detay katmanı (_txRainDetail = rain_fx/drops.dds): a damla maskesi, rg normal.
let detail = textureSampleLevel(drop_detail, s_repeat, inp.rain_uv * inp.rain_physical * u.detail_scale.x, 0.0);
    var detail_mult = u.fading_inv * clamp(4.0 - 10.0 * max(layer_blurred.b * 0.9, layer_blurred.a), 0.0, 1.0);
    detail_mult = detail_mult * clamp(1.0 - layer_wiper.g, 0.0, 1.0);
    detail_mult = detail_mult * clamp(1.0 - layer_rain.b, 0.0, 1.0);
    var detail_base = detail.a * detail_mult;
    let dif = (detail_base * 2.0 - mix(1.0, 0.0, clamp(blurred_base * 6.0 - 1.0, 0.0, 1.0)))
        - clamp(0.3 - blurred_base * 7.0, 0.0, 1.0);
    detail_base = clamp(detail_base * clamp(dif * 3.0, 0.0, 1.0) * 2.0, 0.0, 1.0);
    let detail_a = max(detail_base, detail.a * blurred_forced * 1.15);

    // Finalize normali: n = 0.5 - 1.1*(h(+d) - h(-d)); impl `n*2-1` çözer.
    // CSP sabit ofseti atlas UV'sindedir; pane rect ile ölçeklenmez.
    let dv = vec2<f32>(0.0005);
    let dh = vec2<f32>(
        optics_water_height(atlas + vec2<f32>(dv.x, 0.0), rect) - optics_water_height(atlas - vec2<f32>(dv.x, 0.0), rect),
        optics_water_height(atlas + vec2<f32>(0.0, dv.y), rect) - optics_water_height(atlas - vec2<f32>(0.0, dv.y), rect)
    );
    var normal_map_value = dh * -2.2 * mix(0.1, 1.0, actual_water);
    normal_map_value = mix(normal_map_value, detail.xy * 2.0 - vec2<f32>(1.0), detail_a * (1.0 - water));
    water = mix(water, 1.0, detail_a);

    let facing_share = sqrt(clamp(1.0 - dot(normal_map_value, normal_map_value), 0.0, 1.0));
    // Pane'in kendi görünüm konumu + yerel UV'lerinden teğet çatısı
    // (araba başına txOcclusion normal atlası yerine).
    let view_ray = normalize(inp.glass_pos);
    var normal_l = normalize(inp.glass_normal);
    normal_l = normal_l * sign(dot(normal_l, -view_ray));
    let uv_x = dpdx(inp.rain_uv);
    let uv_y = dpdy(inp.rain_uv);
    let dx = dpdx(inp.glass_pos);
    let dy = dpdy(inp.glass_pos);
    let orientation = sign(uv_x.x * uv_y.y - uv_x.y * uv_y.x);
    var tangent = (dx * uv_y.y - dy * uv_x.y) * orientation;
    var bitangent = (dy * uv_x.x - dx * uv_y.x) * orientation;
    tangent = tangent / max(length(tangent), 0.000001);
    bitangent = bitangent / max(length(bitangent), 0.000001);
    let water_normal = normalize(tangent * normal_map_value.x + bitangent * normal_map_value.y + normal_l * facing_share);

    let fake_side = normalize(cross(vec3<f32>(0.0, 1.0, 0.0), normal_l));
    let fake_up = normalize(cross(normal_l, fake_side));
    let fake_refraction = vec2<f32>(-dot(fake_side, water_normal), dot(fake_up, water_normal));

    var wiper_trace = layer_wiper.r;
    wiper_trace = mix(wiper_trace, 1.0, mix(0.6, 0.4, water) * clamp(layer_blurred_x * 8.0 - 0.8, 0.0, 1.0) * (1.0 - layer_wiper.g));
    wiper_trace = clamp(wiper_trace - mix(0.2, 0.0, clamp(2.5 - layer_blurred.a * 10.0, 0.0, 1.0) * clamp(1.0 - layer_rain.b * 5.0, 0.0, 1.0)), 0.0, 1.0);
    let condensation = layer_wiper.b;
    let wiper_occlusion = clamp(1.0 - layer_rain.a * 4.0 * clamp(1.0 - layer_rain.b * 4.0, 0.0, 1.0), 0.0, 1.0);
    let occlusion = mix(0.5, 1.0, (0.5 + 0.5 * layer_wiper.a) * clamp(layer_wiper.a * 2.5 - 0.5, 0.0, 1.0));
    let refraction_occlusion = 0.95 * (0.5 + 0.5 * layer_wiper.a);
    let refraction_blur = pow(layer_blurred_x, 2.0) * mix(3.0, 5.0, layer_rain.a);

    // ksWindscreenFX_new_ps, APPLY_RAIN dalı.
    let pixel = vec2<f32>(1.0) / u.resolution;
    let ss_uv = inp.frag_coord.xy * pixel;
    let fresnel_base = clamp(pow(1.0 - facing_share, 3.0), 0.0, 1.0) * 0.5;
    let refraction_dir = normalize(mix(view_ray, -water_normal, 0.5 * (1.0 - facing_share)));
    let reflection = reflect(view_ray, water_normal);
    let reflection_dir = normalize((u.camera_world * vec4<f32>(normalize(mix(reflection, water_normal, 0.7)), 0.0)).xyz);
    let reflection_color = textureSample(env_map, s_clamp, reflection_dir).rgb;
    let env_refraction = textureSample(env_map, s_clamp, normalize((u.camera_world * vec4<f32>(refraction_dir, 0.0)).xyz)).rgb * 0.7;
    // Kaynak önceki kareyi bias -2 + refractionBlur ile okur: ıslak değilse keskin.
    let refracted_uv = ss_uv + fake_refraction * mix(0.25, 0.5, clamp(u.scene_rain, 0.0, 1.0));
    let blur_px = exp2(max(0.0, refraction_blur - 2.0));
    let scene_refraction = (optics_scene(refracted_uv, pixel) * 2.0
        + optics_scene(refracted_uv + vec2<f32>(blur_px, 0.0) * pixel, pixel)
        + optics_scene(refracted_uv - vec2<f32>(blur_px, 0.0) * pixel, pixel)
        + optics_scene(refracted_uv + vec2<f32>(0.0, blur_px) * pixel, pixel)
        + optics_scene(refracted_uv - vec2<f32>(0.0, blur_px) * pixel, pixel)) / 6.0;
    var refraction_color = mix(env_refraction, scene_refraction, optics_remap(facing_share, 0.3, 0.4));
    // sampleBicubicFixed(txPrevFrame, ssUV, 4): ağır bulanık sahne.
    let dirt_px = 14.0;
    let dirt_color = (optics_scene(ss_uv, pixel)
        + optics_scene(ss_uv + vec2<f32>(dirt_px, 0.0) * pixel, pixel)
        + optics_scene(ss_uv - vec2<f32>(dirt_px, 0.0) * pixel, pixel)
        + optics_scene(ss_uv + vec2<f32>(0.0, dirt_px) * pixel, pixel)
        + optics_scene(ss_uv - vec2<f32>(0.0, dirt_px) * pixel, pixel)
        + optics_scene(ss_uv + vec2<f32>(dirt_px, dirt_px) * pixel, pixel)
        + optics_scene(ss_uv + vec2<f32>(dirt_px, -dirt_px) * pixel, pixel)
        + optics_scene(ss_uv + vec2<f32>(dirt_px, -dirt_px) * pixel, pixel)
        + optics_scene(ss_uv + vec2<f32>(-dirt_px, dirt_px) * pixel, pixel)) / 9.0;

    refraction_color = refraction_color * refraction_occlusion;
    var reflection_col = reflection_color * occlusion;
    var dirt_col = dirt_color * occlusion;

    var fresnel = fresnel_base + mix(0.2, 0.0, wiper_occlusion);
    reflection_col = reflection_col * mix(0.5, 1.0, wiper_occlusion);
    let alpha_mult = max(fresnel, wiper_occlusion);

    let water_color = mix(refraction_color, reflection_col, fresnel);
    var water_alpha = clamp(water * 2.0 - 1.0, 0.0, 1.0) * alpha_mult;
    // mixLayer(waterColor, waterAlpha, dirtColor, trace)
    let trace_alpha = mix(water_alpha, 1.0, wiper_trace);
    let mixed_color = mix(water_color * water_alpha, dirt_col, wiper_trace) / max(trace_alpha, 0.000001);
    water_alpha = trace_alpha;
    // mixLayer(resultColor, resultAlpha, dirtColor, condensation)
    let final_alpha = mix(water_alpha, 1.0, condensation);
    let final_color = mix(mixed_color * water_alpha, dirt_col, condensation) / max(final_alpha, 0.000001);
    return vec4<f32>(final_color, final_alpha);
}
