// node tests/gen_car_lightmap_fixture.mjs > tests/fixtures/car_lightmap.json  (JS referansı, değiştirilmeden)
import { reference } from "../scripts/reference.mjs";
const { CarLightmap } = await reference("src/car-lightmap.js");
const r6 = (v) => Math.round(v * 1e6) / 1e6;
const mk = (i, f) => { const t = i / 600; return f(t, i); };
const scen = {
  steady: () => ({ night: 1, wet: 0.4, rain: 0.5, sd: [0.2, 0.9, 0.1], sc: [1, 0.9, 0.8], si: 0.3, ac: [0.05, 0.06, 0.08], ai: 0.4 }),
  sunrise_wet: (t) => ({ night: 1 - t, wet: 0.2 + 0.8 * t, rain: t, sd: [Math.cos(t * 3), Math.sin(t * 3) * 0.9 - 0.3, 0.2], sc: [1, 0.8 + 0.2 * t, 0.6], si: 2 * t, ac: [0.05 + t * 0.2, 0.06, 0.08 + t * 0.1], ai: 0.4 + t }),
  flicker: (t, i) => ({ night: 0.9, wet: 0.5 + 0.0004 * (i % 7), rain: 0.3, sd: [0.1, 0.99, 0.0], sc: [1, 1, 1], si: 0.01 * (i % 5), ac: [0.04, 0.04, 0.05], ai: 0.3 }),
  odd: () => ({ night: 2, wet: -1, rain: 3, sd: [0, 0, 0], sc: [NaN, 1, 1], si: -1, ac: [0.1, 0.1, 0.1], ai: -2 }),
};
const out = { scenarios: [] };
for (const [name, f] of Object.entries(scen)) {
  const lm = new CarLightmap({ size: 64, scale: 0.005, intensity: 0.35 });
  const light = { sunDirection: [0, 1, 0], sunColor: [1, 1, 1], sunIntensity: 0, ambientColor: [0.055, 0.06, 0.08], ambient: { intensity: 0 } };
  const steps = [], bakes = [], ready = [], snaps = [];
  let ver = lm.texture.version, nb = 0;
  for (let i = 0; i < 600; i++) {
    const p = mk(i, f);
    const dt = r6(i % 11 === 0 ? 0.3 : 1 / 60);
    const w = { night: r6(p.night), wet: r6(p.wet), rain: r6(p.rain), sd: p.sd.map(r6), sc: p.sc.map(v => Number.isNaN(v) ? null : r6(v)), si: r6(p.si), ac: p.ac.map(r6), ai: r6(p.ai) };
    steps.push([dt, w]);
    light.night = w.night; light.wet = w.wet; light.rain = w.rain;
    light.sunDirection = w.sd; light.sunColor = w.sc.map(v => v === null ? NaN : v); light.sunIntensity = w.si;
    light.ambientColor = w.ac; light.ambient.intensity = w.ai;
    lm.update(dt, { x: 1, y: 2, z: 3, yaw: 0.5, width: 1.9, length: 4.6 }, light);
    const up = lm.texture.version !== ver; ver = lm.texture.version;
    bakes.push(up ? 1 : 0); ready.push(lm.ready ? 1 : 0);
    if (up) { let s = 0, wt = 0; for (let j = 0; j < lm.data.length; j++) { s += lm.data[j]; wt += lm.data[j] * (1 + j % 5); }
      snaps.push({ step: i, sum: s, weighted: wt, data: nb++ % 4 === 0 ? Buffer.from(lm.data.buffer.slice(0)).toString("base64") : null }); }
  }
  out.scenarios.push({ name, steps, bakes, ready, snaps });
}
process.stdout.write(JSON.stringify(out));
