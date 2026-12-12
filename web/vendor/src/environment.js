import { rainWeather } from './csp-rain.js';
import { CSP_WEATHER_DEFINITIONS, PURE_PLANNER_WEATHER_BY_NAME, PURE_WEATHER_DEFINITIONS } from './pure-weather-definitions.js';

export const NIGHT_RENDER = {
  exposure: 0.95,
  bloomStrength: 0.055,
  bloomRadius: 0.12,
  bloomThreshold: 2.2,
  openFog: 0.0007,
  tunnelFog: 0.0028,
};

function sourceWeatherPreset(definition, family = "Pure LCS") {
  const fields = definition.fields;
  const plannerName = definition.id.replace(/([a-z])([A-Z])/g, "$1_$2").toLowerCase();
  const planner = PURE_PLANNER_WEATHER_BY_NAME[definition.id]?.fields
    ?? PURE_PLANNER_WEATHER_BY_NAME[plannerName.split("_").map((part) => part[0].toUpperCase() + part.slice(1)).join("")]?.fields
    ?? PURE_PLANNER_WEATHER_BY_NAME.NoClouds.fields;
  const clouds = Number(fields.clouds ?? 0);
  const sourceProfile = { family, id: definition.id, fields, sourceFields: definition.sourceFields };
  return {
    ...rainWeather(planner.rain, clouds, fields.fog),
    sourceType: family === "CSP WeatherFX" ? `CSP:${definition.id}` : definition.id,
    rain: planner.rain, wet: planner.wet, water: planner.water,
    rainAmountDynamic: true, rainWetnessDynamic: true, rainWaterDynamic: true,
    humidityDynamic: true, mistDynamic: true, tempAirDynamic: true, tempRoadDynamic: true,
    rainProbability: planner.rainProbability, rainVariance: planner.rainVariance,
    wind: planner.wind, humidity: planner.humidity, mist: planner.mist,
    sun: planner.sun, tempAir: planner.tempAir, tempRoad: planner.tempRoad,
    coverage: clouds, clouds, cloudBright: 1, star: 1,
    pollution: Number(fields.pollution ?? 0), nebula: 0,
    fog: Number(fields.fog ?? 0), clear: Number(fields.clear ?? 1),
    cloudsDensity: Number(fields.cloudsDensity ?? 0),
    saturation: Number(fields.saturation ?? 1), thunder: Number(fields.thunder ?? 0),
    overcast: Number(fields.overcast ?? 0), badness: Number(fields.badness ?? 0),
    snow: Number(fields.snow_amount ?? fields.snow ?? 0),
    snowSize: Number(fields.snow_size ?? 0), snowRainMix: Number(fields.snow_rain_mix ?? 0),
    ash: Number(fields.ash_amount ?? 0), ashSize: Number(fields.ash_size ?? 0),
    tint: Array.isArray(fields.tint) ? [...fields.tint] : [1, 1, 1],
    pollutionTint: Array.isArray(fields.pollution_tint) ? [...fields.pollution_tint] : [1, 1, 1],
    ambientMod: Number(fields.ambi_mod ?? 0), sourceProfile,
    ...(family === "Pure LCS" ? { pure: sourceProfile } : {}),
  };
}

const pureWeatherPresets = Object.fromEntries(PURE_WEATHER_DEFINITIONS.map((definition) => [definition.id, sourceWeatherPreset(definition)]));
const cspWeatherPresets = Object.fromEntries(CSP_WEATHER_DEFINITIONS.map((definition) => [`CSP:${definition.id}`, sourceWeatherPreset(definition, "CSP WeatherFX")]));
const WEATHER_ALIASES = { clear: "Clear", cloudy: "BrokenClouds", nebula: "Nebula", rain: "Rain", storm: "Thunderstorm" };
export function normalizeWeatherName(name) { return WEATHER_ALIASES[name] || name; }
const weatherLabel = id => id.replace(/([a-z])([A-Z])/g, "$1 $2").replace(/^No Clouds$/, "No clouds");
export const PURE_WEATHER_OPTIONS = PURE_WEATHER_DEFINITIONS.map(({ id }) => ({ value: id, label: `${weatherLabel(id)} · Pure LCS` }));
export const CSP_WEATHER_OPTIONS = CSP_WEATHER_DEFINITIONS.map(({ id }) => ({ value: `CSP:${id}`, label: `${weatherLabel(id)} · CSP WeatherFX` }));
export const WEATHER_PRESETS = {
  ...pureWeatherPresets,
  ...cspWeatherPresets,
  Nebula: { ...pureWeatherPresets.NoClouds, nebula: 1 },
  ...Object.fromEntries(Object.entries(WEATHER_ALIASES).map(([legacy, canonical]) => [
    legacy, canonical === "Nebula" ? { ...pureWeatherPresets.NoClouds, nebula: 1 } : pureWeatherPresets[canonical],
  ])),
};

// Deterministik yıldız-tozu (nebula) katmanı: tohumlu value-noise fbm,
// x'te periyodik (dikişsiz equirect), gece göğüne ek ışıma olarak eklenir.
export function makeNebulaTexture(width = 512, height = 256) {
  let seed = 1337;
  const rand = () => (seed = (seed * 1664525 + 1013904223) >>> 0) / 4294967296;
  const perm = [...Array(256).keys()];
  for (let i = 255; i > 0; i--) { const j = (rand() * (i + 1)) | 0;[perm[i], perm[j]] = [perm[j], perm[i]]; }
  const lattice = (ix, iy) => perm[((ix & 255) + perm[iy & 255]) & 255] / 255;
  const smooth = t => t * t * (3 - 2 * t);
  // x periyodu 8 hücre: [0,1) u 8 tekrara denk gelir, dikişsiz sarar.
  const noise = (x, y) => {
    const ix = Math.floor(x), iy = Math.floor(y), fx = smooth(x - ix), fy = smooth(y - iy);
    const a = lattice(ix, iy), b = lattice(ix + 1, iy), c = lattice(ix, iy + 1), d = lattice(ix + 1, iy + 1);
    return a + (b - a) * fx + (c - a) * fy + (a - b - c + d) * fx * fy;
  };
  const canvas = document.createElement('canvas');
  canvas.width = width; canvas.height = height;
  const ctx = canvas.getContext('2d');
  const image = ctx.createImageData(width, height);
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const u = (x / width) * 8, v = y / height * 4;
      const fbm = noise(u, v) * .55 + noise(u * 2 + 13, v * 2 + 7) * .27 + noise(u * 4 + 31, v * 4 + 17) * .18;
      const shaped = Math.pow(Math.max(0, fbm - .42) / .58, 1.6);
      const band = Math.max(0, 1 - Math.abs(fbm - .62) * 4);
      const i = (y * width + x) * 4;
      image.data[i] = shaped * (40 + band * 90);
      image.data[i + 1] = shaped * (30 + band * 40);
      image.data[i + 2] = shaped * (90 + band * 60);
      image.data[i + 3] = 255;
    }
  }
  ctx.putImageData(image, 0, 0);
  const texture = { image: canvas };
  return texture;
}
