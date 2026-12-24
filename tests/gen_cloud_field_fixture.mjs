// JS referansından (shutoko-nightdrive/src/pure-clouds-v2.js, değiştirilmeden) PureCloudField fixture'ı üretir.
//   node tests/gen_cloud_field_fixture.mjs > tests/fixtures/cloud_field.json
// Her adımın params değeri 6 ondalığa yuvarlanır; hem JS hem Rust aynı JSON sayılarını kullanır.
import { reference } from "../scripts/reference.mjs";
const { PureCloudField, FLOATS_PER_CLOUD } = await reference("src/pure-clouds-v2.js");

const r6 = (v) => Math.round(v * 1e6) / 1e6;
const base = { clouds: 0.5, cloudsDensity: 0.2, humidity: 0.5, clear: 0.6, overcast: 0.1, fog: 0.05, sunDirY: 0.5,
  windKph: 10, windDirection: 90, cameraX: 0, cameraY: 1.5, cameraZ: 0, cloudsMult: 1 };
const KEYS = Object.keys(base);

// Her senaryo: ad, tohum, adım sayısı, dt, (i) => params düzeltmeleri
const scenarios = [
  { name: "clear", seed: 20261202, steps: 300, dt: 1 / 60, f: () => ({ clouds: 0.01, clear: 1, sunDirY: 0.6 }) },
  { name: "partly_day_drive", seed: 20261202, steps: 900, dt: 1 / 60, f: (i) => ({ clouds: 0.45, cloudsDensity: 0.15, windKph: 18, windDirection: 70, cameraX: i * 1.1, cameraZ: i * 0.4, sunDirY: 0.7 }) },
  { name: "rain", seed: 20261202, steps: 900, dt: 1 / 60, f: (i) => ({ clouds: 0.9, cloudsDensity: 0.6, humidity: 0.9, clear: 0.1, overcast: 0.8, fog: 0.5, windKph: 40, windDirection: 200, sunDirY: 0.35, cameraX: -i * 0.8, cameraZ: i * 0.2 }) },
  { name: "thunderstorm", seed: 20261202, steps: 900, dt: 1 / 60, f: (i) => ({ clouds: 1, cloudsDensity: 0.9, humidity: 1, clear: 0, overcast: 1, fog: 0.6, windKph: 80, windDirection: 305, sunDirY: 0.25, cameraX: i * 0.5, cameraZ: -i * 0.9 }) },
  { name: "night", seed: 20261202, steps: 900, dt: 1 / 60, f: (i) => ({ clouds: 0.7, cloudsDensity: 0.3, clear: 0.4, overcast: 0.3, sunDirY: -0.55, windKph: 25, windDirection: 10, cameraX: i * 1.4 }) },
  { name: "sunrise", seed: 20261202, steps: 1200, dt: 1 / 20, f: (i) => ({ clouds: 0.6, cloudsDensity: 0.25, clear: 0.5, overcast: 0.4, sunDirY: -0.4 + (i / 1200) * 0.8, windKph: 12, windDirection: 135, cameraX: i * 0.3 }) },
  { name: "weather_transition", seed: 20261202, steps: 1500, dt: 1 / 30, f: (i) => {
    const t = i / 1500;
    return { clouds: 0.05 + 0.95 * t, cloudsDensity: 0.9 * t, humidity: 0.3 + 0.6 * t, clear: 1 - t, overcast: t * t, fog: 0.6 * t,
      windKph: 5 + 70 * t, windDirection: 360 * t * 1.5, sunDirY: Math.sin(t * 6), cameraX: i * 0.7, cameraY: 1.5 + 2500 * t, cameraZ: i * 0.2, cloudsMult: Math.max(0, Math.min(1, 2 - (1.5 + 2500 * t) / 2000)) };
  } },
  // Hızlı sürüş: 280 hücre eşiği (eviction) + hücre geçişleri
  { name: "long_drift_eviction", seed: 20261202, steps: 1500, dt: 0.1, f: (i) => ({ clouds: 0.8, cloudsDensity: 0.4, clear: 0.2, overcast: 0.5, fog: 0.1, sunDirY: 0.4, windKph: 60, windDirection: 250, cameraX: i * 40, cameraZ: -i * 25 }) },
  { name: "other_seed_dt_clamp", seed: 12345, steps: 400, dt: 0.37, f: (i) => ({ clouds: 0.75, cloudsDensity: 0.1, clear: 0.3, windKph: 200, windDirection: 359.5, sunDirY: 0.0, cameraX: i * 3, cameraZ: i * -2 }) },
];

const b64 = (arr) => Buffer.from(new Uint8Array(arr.buffer, arr.byteOffset, arr.byteLength)).toString("base64");
const out = { floatsPerCloud: FLOATS_PER_CLOUD, scenarios: [] };
for (const s of scenarios) {
  const field = new PureCloudField(s.seed);
  const steps = [], counts = [], sums = [], weighted = [], snaps = [];
  const snapAt = new Set([0, Math.floor(s.steps * 0.25), Math.floor(s.steps * 0.6), s.steps - 1]);
  for (let i = 0; i < s.steps; i++) {
    const p = { ...base, ...s.f(i) };
    for (const k of KEYS) p[k] = r6(p[k]);
    const dt = r6(s.dt);
    steps.push([dt, ...KEYS.map((k) => p[k])]);
    const n = field.update(dt, p);
    counts.push(n);
    let sum = 0, w = 0;
    const d = field.instanceData;
    for (let j = 0; j < n * FLOATS_PER_CLOUD; j++) { sum += d[j]; w += d[j] * (1 + (j % 7)); }
    sums.push(sum); weighted.push(w);
    if (snapAt.has(i)) snaps.push({ step: i, data: b64(d.slice(0, n * FLOATS_PER_CLOUD)) });
  }
  out.scenarios.push({ name: s.name, seed: s.seed, keys: KEYS, steps, counts, sums, weighted, snaps,
    cells: field.cells.size, statics: field.staticClouds.length });
}
process.stdout.write(JSON.stringify(out));
