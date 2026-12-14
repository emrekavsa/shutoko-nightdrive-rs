//! Bağımsız cam suyu optiği CPU aynası: `src/glass-water-shaders.js`
//! `waterOpticsShader` (satır 391-538) skaler matematiğinin birebir portu.
//!
//! Kapsam: doku örneklemesi YOK (GPU'da); burada yalnız örneklenmiş texel
//! değerlerinden çıkan saf aritmetik var: remap, su birleşimi, detay katmanı,
//! normal ölçeği, iz/oklüzyon, fresnel, sahne/kir ağırlıkları ve iki `mixLayer`
//! alfa adımı. Vektör/teğet çerçevesi ve küp/sahne örneklemesi WGSL'de
//! (`src/shaders/glass_optics.wgsl`); bu dosya onların sayısal çekirdeğini
//! test edilebilir kılar.
//!
//! Entegrasyon arayüzü (bağlayacak worker için; `lib.rs` değişikliği yok,
//! testler `#[path]` ile içerir):
//! 1. Atlas/iz/final dokularından texel oku (WGSL binding sözleşmesi dosya
//!    başlığında).
//! 2. Bu modüldeki skaler fonksiyonlarla su/iz/alfa terimlerini hesapla.
//! 3. Son birleştirme WGSL `fs_glass_optics`'te; CPU burada piksel üretmez.
//!
//! Bilerek yok: sahne aydınlatması (L.calculate), cam baz dokusu, teğet
//! çerçeve (dpdx/dpdy), küp/sahne doku okumaları. Uydurma piksel iddiası yok.

fn clamp01(v: f64) -> f64 {
    v.max(0.0).min(1.0)
}

/// `waterRemap`: `clamp((v-a)/(b-a),0,1)`.
/// Kaynak: `waterOpticsShader` satır 421-423.
pub fn water_remap(v: f64, a: f64, b: f64) -> f64 {
    clamp01((v - a) / (b - a))
}

/// Yağış örtüsünden gerçek su: `remap(layerRain.a + sceneRain*.2, .45, .75)`.
/// Kaynak: satır 442.
pub fn actual_water(coverage_a: f64, scene_rain: f64) -> f64 {
    water_remap(coverage_a + scene_rain * 0.2, 0.45, 0.75)
}

/// Su birleşimi: `max(actualWater, trail)` (`trail = layerRain.b`).
/// Kaynak: satır 443-444.
pub fn water_combine(actual: f64, trail_b: f64) -> f64 {
    actual.max(trail_b)
}

/// Bulanık iz terimleri: `base = clamp(b*2)/3`, `forced = clamp(b*2-1)`.
/// Kaynak: satır 439-440.
pub fn blurred_terms(blurred_x: f64) -> (f64, f64) {
    (
        clamp01(blurred_x * 2.0) / 3.0,
        clamp01(blurred_x * 2.0 - 1.0),
    )
}

/// Detay çarpanı: `fadingInv * clamp(4-10*max(blurB*.9, blurA)) * (1-wiperG) * (1-rainB)`.
/// Kaynak: satır 449-451.
pub fn detail_mult(
    fading_inv: f64,
    blurred_b: f64,
    blurred_a: f64,
    wiper_g: f64,
    rain_b: f64,
) -> f64 {
    fading_inv * clamp01(4.0 - 10.0 * (blurred_b * 0.9).max(blurred_a))
        * clamp01(1.0 - wiper_g)
        * clamp01(1.0 - rain_b)
}

/// Detay çözümü: `dif` eşiğinden geçen taban + zorlamalı terim.
/// Kaynak: satır 452-455. Döner: `(detail_base_clamped, detail_a)`.
pub fn detail_resolve(
    detail_tex_a: f64,
    mult: f64,
    blurred_base: f64,
    blurred_forced: f64,
) -> (f64, f64) {
    let detail_base = detail_tex_a * mult;
    let dif = (detail_base * 2.0 - (1.0 - clamp01(blurred_base * 6.0 - 1.0)))
        - clamp01(0.3 - blurred_base * 7.0);
    let clamped = clamp01(detail_base * clamp01(dif * 3.0) * 2.0);
    let detail_a = clamped.max(detail_tex_a * blurred_forced * 1.15);
    (clamped, detail_a)
}

/// Normal ölçeği: `mix(.1, 1, actualWater)` (kuru camda zayıf normal).
/// Kaynak: satır 464.
pub fn normal_map_scale(actual: f64) -> f64 {
    0.1 + (1.0 - 0.1) * clamp01(actual)
}

/// Yüzey paylaşımı: `sqrt(clamp(1-dot(n,n)))`.
/// Kaynak: satır 468.
pub fn facing_share(nx: f64, ny: f64) -> f64 {
    (clamp01(1.0 - (nx * nx + ny * ny))).sqrt()
}

/// Silecek izi güncelleme: karışım + temizleme kesintisi.
/// Kaynak: satır 488-489.
pub fn wiper_trace_update(
    wiper_r: f64,
    water: f64,
    blurred_x: f64,
    wiper_g: f64,
    blurred_a: f64,
    rain_b: f64,
) -> f64 {
    let mixed = wiper_r + (1.0 - wiper_r)
        * ((0.6 + (0.4 - 0.6) * clamp01(water))
            * clamp01(blurred_x * 8.0 - 0.8)
            * clamp01(1.0 - wiper_g));
    clamp01(
        mixed
            - ((0.2 + (0.0 - 0.2) * clamp01(2.5 - blurred_a * 10.0))
                * clamp01(1.0 - rain_b * 5.0)),
    )
}

/// Oklüzyon üçlüsü: `(wiperOcclusion, occlusion, refractionOcclusion)`.
/// Kaynak: satır 491-494.
pub fn occlusion_terms(rain_a: f64, rain_b: f64, wiper_a: f64) -> (f64, f64, f64) {
    let wiper_occlusion = clamp01(1.0 - rain_a * 4.0 * clamp01(1.0 - rain_b * 4.0));
    let occlusion = 0.5 + (1.0 - 0.5) * ((0.5 + 0.5 * wiper_a) * clamp01(wiper_a * 2.5 - 0.5));
    let refraction_occlusion = 0.95 * (0.5 + 0.5 * wiper_a);
    (wiper_occlusion, occlusion, refraction_occlusion)
}

/// Kırılım bulanıklığı: `pow(blur, 2) * mix(3, 5, rainA)`.
/// Kaynak: satır 494.
pub fn refraction_blur(blurred_x: f64, rain_a: f64) -> f64 {
    blurred_x * blurred_x * (3.0 + (5.0 - 3.0) * rain_a)
}

/// Bulanık yarıçap: `exp2(max(0, blur-2))` (ıslak değilse keskin).
/// Kaynak: satır 507.
pub fn blur_px(refr_blur: f64) -> f64 {
    (0.0f64.max(refr_blur - 2.0)).exp2()
}

/// Fresnel + alfa kapısı: `(fresnel, alpha_mult, reflection_gate)`.
/// Kaynak: satır 499, 523-525.
pub fn fresnel_terms(facing: f64, wiper_occlusion: f64) -> (f64, f64, f64) {
    let fresnel = clamp01((1.0 - facing).powi(3)) * 0.5 + (0.2 + (0.0 - 0.2) * wiper_occlusion);
    let alpha_mult = fresnel.max(wiper_occlusion);
    let reflection_gate = 0.5 + (1.0 - 0.5) * wiper_occlusion;
    (fresnel, alpha_mult, reflection_gate)
}

/// Su alfası: `clamp(water*2-1) * alphaMult`.
/// Kaynak: satır 528.
pub fn water_alpha(water: f64, alpha_mult: f64) -> f64 {
    clamp01(water * 2.0 - 1.0) * alpha_mult
}

/// `mixLayer` alfa adımı: `mix(a, 1, t)`.
/// Kaynak: satır 531, 534 (iki kez: iz, sonra yoğuşma).
pub fn mix_layer_alpha(a: f64, t: f64) -> f64 {
    a + (1.0 - a) * clamp01(t)
}

/// 6 tap sahne kırılımı ağırlığı: `(2*c0 + c1..c4)/6`.
/// Kaynak: satır 508-510.
pub fn scene_refraction_avg(c0: f64, taps: [f64; 4]) -> f64 {
    (c0 * 2.0 + taps[0] + taps[1] + taps[2] + taps[3]) / 6.0
}

/// 9 tap kir ortalaması: `sum/9`.
/// Kaynak: satır 513-517.
pub fn dirt_avg(taps: [f64; 9]) -> f64 {
    taps.iter().sum::<f64>() / 9.0
}
