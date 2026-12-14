import { normalizeCameraSettings } from "./vendor/src/camera-settings.js";
import { PP_FILTER_CATALOG, DEFAULT_PP_FILTER } from "./vendor/src/pp-filter-profiles.js";

// Referans oyunun localStorage anahtarları. Geliştirme sunucusunda Emre'nin kayıtlı ayarları (web/.local) ilk açılışta
// bu anahtarlara bir kez yazılır; üretim paketinde böyle bir dosya ya da uç nokta yoktur.
const KEYS = {
  camera: "nightdrive-camera-settings",
  general: "nightdrive-settings",
  traffic: "nightdrive-traffic",
  pure: "pure-browser-apps-359",
  skin: "nightdrive-car-skin:bkxhm-nissan-gtr-21-rb-kit",
  spawn: "shutoko.spawn",
  wipers: "nightdrive-wiper-mode",
};
const MIGRATION = "nightdrive-reference-import-2026-12";
// Açılış talimatı (2026-12-13): 21:40 ve BrokenClouds; tarayıcıda kalmış saat/hava (timeOfDay, weather) bilerek okunmaz.
export const STARTUP_TIME_OF_DAY = 21 * 60 + 40;

const raw = (key) => { try { return localStorage.getItem(key); } catch { return null; } };
const stored = (key) => { try { return JSON.parse(raw(key)) ?? {}; } catch { return {}; } };

export function saveCamera(camera) {
  try { localStorage.setItem(KEYS.camera, JSON.stringify(camera)); } catch {}
}

export async function loadPreferences() {
  if (import.meta.env.DEV && !raw(MIGRATION)) {
    try {
      const response = await fetch("/__nightdrive/dev-preferences");
      const reference = response.ok ? await response.json() : {};
      for (const key of Object.values(KEYS)) {
        const value = reference[key];
        if (value !== undefined) localStorage.setItem(key, typeof value === "string" ? value : JSON.stringify(value));
      }
      localStorage.setItem(MIGRATION, "1");
    } catch (error) { console.warn("Yerel ayarlar yüklenemedi", error); }
  }
  return {
    camera: normalizeCameraSettings(stored(KEYS.camera)),
    general: stored(KEYS.general),
    traffic: stored(KEYS.traffic),
    pure: stored(KEYS.pure),
    spawn: raw(KEYS.spawn),
    skin: raw(KEYS.skin),
    wipers: raw(KEYS.wipers),
  };
}

function temperatureTint(kelvin) {
  // src/pp-filter.js ile aynı sıcaklık dönüşümü.
  const rgb = (value) => {
    const t = Math.max(1000, Math.min(40000, Number(value) || 6500)) / 100;
    const color = t <= 66
      ? [255, 99.4708025861 * Math.log(t) - 161.1195681661, t <= 19 ? 0 : 138.5177312231 * Math.log(t - 10) - 305.044792731]
      : [329.698727446 * (t - 60) ** -0.1332047592, 288.1221695283 * (t - 60) ** -0.0755148492, 255];
    return color.map((channel) => Math.max(0, Math.min(255, channel)) / 255);
  };
  const neutral = rgb(6500);
  return rgb(kelvin).map((channel, i) => channel / Math.max(0.001, neutral[i]));
}

// Seçili PP Filter profilini (varsayılan: PureLIFE EVO GTS Performance) ve Pure/PP ayarlarını bloom_post.wgsl'in
// 32 float'lık profil dizisine çevirir. Sıra: 0-12 eğri, 13 pozlama, 14 gamma, 15 kontrast, 16 doygunluk, 17 vinyet,
// 18 sepya, 19 ton, 20-22 sıcaklık rengi, 23 sRGB geçişi, 24-27 luma, 28 bloom, 29 kaynak pozlama, 30 etkin.
import { NightExposure, pureNightParameters } from "./vendor/src/pure-runtime.js";

function sampleExposureLut(rows, value, column) {
  if (!rows?.length) return 0;
  const x = Math.max(rows[0][0], Math.min(rows.at(-1)[0], value));
  for (let i = 1; i < rows.length; i++) {
    if (x <= rows[i][0]) { const a = rows[i - 1], b = rows[i], t = (x - a[0]) / Math.max(1e-6, b[0] - a[0]); return a[column] + (b[column] - a[column]) * t; }
  }
  return rows.at(-1)[column];
}

let postRuntime = null;
/** Referans pp-filter.js setRuntime + world-environment.js pozlama zinciri: her kare, pozlamaya göre profil dizisini yeniden kurar. */
export function refreshPostRuntime(state, live) { postRuntime?.(state, live); }
export const nightExposure = new NightExposure();

// Seçili PP Filter profilini (varsayılan: PureLIFE EVO GTS Performance) ve Pure/PP ayarlarını bloom_post.wgsl'in
// 32 float'lık profil dizisine çevirir. Sıra: 0-12 eğri, 13 pozlama, 14 gamma, 15 kontrast, 16 doygunluk, 17 vinyet,
// 18 sepya, 19 ton, 20-22 sıcaklık rengi, 23 sRGB geçişi, 24-27 luma, 28 bloom, 29 kaynak pozlama, 30 etkin, 31 glare eşiği.
export async function applyPostProfile(engine, pure) {
  const catalog = PP_FILTER_CATALOG.find(({ id }) => id === pure.pp?.filter) ?? PP_FILTER_CATALOG.find(({ id }) => id === DEFAULT_PP_FILTER);
  const response = await fetch(catalog.url);
  if (!response.ok) throw new Error(`PP Filter yüklenemedi: ${catalog.name}`);
  const profile = await response.json();
  const pp = pure.pp ?? {};
  const cfg = pure.config ?? {};
  const color = profile.color ?? {};
  const percent = (value) => (Number.isFinite(value) ? value : 100) / 100;
  const storedAdjustments = {
    exposure: percent(pp.exposure) * percent(pp.brightness),
    contrast: percent(pp.contrast),
    gamma: percent(pp.gamma),
    saturation: percent(pp.saturation),
    vignette: percent(pp.vignette),
    lumaSaturation: percent(pp.lumaSaturation),
    lumaThreshold: percent(pp.lumaThreshold),
    lumaMidpoint: (pp.lumaMidpoint ?? 50) / 100,
    lumaInvert: pp.lumaInvert,
    lumaThresholdInvert: pp.lumaThresholdInvert,
    hue: pp.hue ?? 0,
    temperature: pp.colorTemperature ?? color.color_temp ?? 6500,
    sRGBConversion: pp.sRGBConversion ?? 1,
    sRGBGamma: percent(pp.sRGBGamma),
    curve: pp.curve ?? {},
  };
  const storedBloom = 0.012 * percent(cfg.bloom) * percent(pp.spiceBloom);
  const build = (
    { value = 0.2, interior = true, tunnel = 0, daylight = 0 } = {},
    { browserAdjustments, bloomStrength = storedBloom } = {},
  ) => {
    // Pure Apps emits normalized values, including the Scene exposure blend.
    const adjustments = { ...storedAdjustments, ...browserAdjustments };
    const transfer = 1 + (adjustments.sRGBGamma - 1) * adjustments.sRGBConversion;
    const hdrScale = value * (0.95 / 0.2);
    const parameters = pureNightParameters(value, { interior, tunnel });
    const curve = { ...profile.curve, ...adjustments.curve };
    if (catalog.id === "pure") for (const key of Object.keys(curve)) if (Number.isFinite(curve[key]) && key in parameters) curve[key] = parameters[key] + (curve[key] - parameters[key]) * daylight;
    const runtime = profile.runtime ?? {};
    const lut = runtime.exposureGammaLut;
    let gamma = runtime.gamma ?? parameters.gamma;
    if (lut?.length) {
      const exposure = hdrScale * (0.2 / 0.95), sun = Math.max(0, Math.min(1, daylight));
      const stage = sampleExposureLut(lut, exposure, 1), high = sampleExposureLut(lut, exposure, 2);
      gamma = (1.6 + (1.55 - 1.6) * sun) * (1 - stage) + 1.5 * stage;
      gamma = gamma * (1 - high) + 1.4 * high;
    }
    const exposureScale = adjustments.exposure * (color.brightness ?? 1);
    const contrastScale = adjustments.contrast * (color.contrast ?? 1);
    const gammaScale = adjustments.gamma;
    const gammaOverride = (runtime.gamma != null || lut?.length) ? gamma * gammaScale : 0;
    const curveDaylight = catalog.id === "pure" ? Math.max(0, Math.min(1, daylight)) : 0;
    const browserCurveOverrides = (profile.toneMappingMode?.startsWith("Uchimura-AgX") || Object.keys(adjustments.curve).length > 0) ? 1 : 0;
    engine.set_post_profile(Float32Array.from([
      curve.P, curve.a, curve.m, curve.l, curve.c, curve.b, curve.gain,
      curve.agx_mix, curve.agx_mix_exp, curve.agx_slope, curve.agx_power, curve.agx_sat, curve.agx_sat_dependency,
      hdrScale * exposureScale, gamma * gammaScale, parameters.contrast * contrastScale,
      (color.saturation ?? 1) * adjustments.saturation * (catalog.id === "pure" ? 0.9375 : 1),
      (profile.vignette ?? 0) * adjustments.vignette, color.sepia ?? 0, adjustments.hue * Math.PI / 180,
      ...temperatureTint(adjustments.temperature), transfer,
      parameters.lumaSaturation * adjustments.lumaSaturation, parameters.lumaThreshold * adjustments.lumaThreshold, adjustments.lumaMidpoint,
      Number(Boolean(adjustments.lumaInvert) !== Boolean(adjustments.lumaThresholdInvert)),
      bloomStrength, hdrScale / (0.95 / 0.2), 1, parameters.glareThreshold,
      exposureScale, contrastScale, adjustments.lumaSaturation, adjustments.lumaThreshold,
      gammaScale, gammaOverride, curveDaylight, browserCurveOverrides,
    ]));
  };
  postRuntime = build;
  build();
  return catalog.id;
}
