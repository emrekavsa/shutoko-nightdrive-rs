// Cam optiği skaler referans fixture'ı: `src/glass-water-shaders.js`
// `waterOpticsShader` satır 421-535'teki saf aritmetiğin JS Math ile
// doğrudan değerlendirmesi. Rastgele değil; kuru/ıslak/silecek/yoğuşma
// uçlarını kapsayan sabit vakalar.
import fs from "fs";

const clamp = (v, a, b) => Math.min(b, Math.max(a, v));
const remap = (v, a, b) => clamp((v - a) / (b - a), 0, 1);
const actualWater = (a, rain) => remap(a + rain * 0.2, 0.45, 0.75);
const waterCombine = (actual, trail) => Math.max(actual, trail);
const blurredTerms = (x) => [clamp(x * 2, 0, 1) / 3, clamp(x * 2 - 1, 0, 1)];
const detailMult = (fi, bb, ba, wg, rb) =>
  fi * clamp(4 - 10 * Math.max(bb * 0.9, ba), 0, 1) * clamp(1 - wg, 0, 1) * clamp(1 - rb, 0, 1);
function detailResolve(ta, mult, base, forced) {
  const db = ta * mult;
  const dif = (db * 2 - (1 - clamp(base * 6 - 1, 0, 1))) - clamp(0.3 - base * 7, 0, 1);
  const clamped = clamp(db * clamp(dif * 3, 0, 1) * 2, 0, 1);
  return [clamped, Math.max(clamped, ta * forced * 1.15)];
}
const normalScale = (a) => 0.1 + 0.9 * clamp(a, 0, 1);
const facing = (nx, ny) => Math.sqrt(clamp(1 - (nx * nx + ny * ny), 0, 1));
function wiperTrace(wr, w, bx, wg, ba, rb) {
  const mixed = wr + (1 - wr) * ((0.6 + (0.4 - 0.6) * clamp(w, 0, 1)) * clamp(bx * 8 - 0.8, 0, 1) * clamp(1 - wg, 0, 1));
  return clamp(mixed - ((0.2 + (0 - 0.2) * clamp(2.5 - ba * 10, 0, 1)) * clamp(1 - rb * 5, 0, 1)), 0, 1);
}
function occlusion(ra, rb, wa) {
  return [
    clamp(1 - ra * 4 * clamp(1 - rb * 4, 0, 1), 0, 1),
    0.5 + 0.5 * ((0.5 + 0.5 * wa) * clamp(wa * 2.5 - 0.5, 0, 1)),
    0.95 * (0.5 + 0.5 * wa),
  ];
}
const refrBlur = (bx, ra) => bx * bx * (3 + 2 * ra);
const blurPx = (b) => Math.pow(2, Math.max(0, b - 2));
function fresnel(f, wo) {
  const fr = clamp(Math.pow(1 - f, 3), 0, 1) * 0.5 + (0.2 + (0 - 0.2) * wo);
  return [fr, Math.max(fr, wo), 0.5 + 0.5 * wo];
}
const waterAlpha = (w, am) => clamp(w * 2 - 1, 0, 1) * am;
const mixAlpha = (a, t) => a + (1 - a) * clamp(t, 0, 1);

const cases = [
  { coverage: 0.0, rain: 0.0, trail: 0.0, blurX: 0.0, blurB: 0.0, blurA: 0.0, fading: 0.0, detailA: 0.0, wiperG: 0.0, wiperR: 0.0, wiperA: 0.0, rainA: 0.0, nx: 0.0, ny: 0.0 },
  { coverage: 0.5, rain: 0.6, trail: 0.2, blurX: 0.3, blurB: 0.25, blurA: 0.35, fading: 1.0, detailA: 0.8, wiperG: 0.0, wiperR: 0.1, wiperA: 0.2, rainA: 0.4, nx: 0.3, ny: -0.2 },
  { coverage: 0.9, rain: 1.0, trail: 0.8, blurX: 0.7, blurB: 0.6, blurA: 0.5, fading: 1.0, detailA: 1.0, wiperG: 0.4, wiperR: 0.5, wiperA: 0.9, rainA: 0.8, nx: 0.1, ny: 0.1 },
  { coverage: 0.75, rain: 0.2, trail: 0.0, blurX: 0.15, blurB: 0.1, blurA: 0.9, fading: 0.5, detailA: 0.3, wiperG: 1.0, wiperR: 0.9, wiperA: 1.0, rainA: 0.1, nx: -0.5, ny: 0.4 },
  { coverage: 0.45, rain: 0.45, trail: 0.45, blurX: 0.5, blurB: 0.5, blurA: 0.5, fading: 0.8, detailA: 0.5, wiperG: 0.2, wiperR: 0.2, wiperA: 0.5, rainA: 0.45, nx: 0.7, ny: 0.7 },
];

const out = cases.map((c) => {
  const actual = actualWater(c.coverage, c.rain);
  const water = waterCombine(actual, c.trail);
  const [base, forced] = blurredTerms(c.blurX);
  const mult = detailMult(c.fading, c.blurB, c.blurA, c.wiperG, c.trail);
  const [dBase, dA] = detailResolve(c.detailA, mult, base, forced);
  const waterAfterDetail = water + (1 - water) * dA;
  const [wt] = [wiperTrace(c.wiperR, water, c.blurX, c.wiperG, c.blurA, c.trail)];
  const [wo, occ, refrOcc] = occlusion(c.rainA, c.trail, c.wiperA);
  const rb = refrBlur(c.blurX, c.rainA);
  const bp = blurPx(rb);
  const [fr, am, gate] = fresnel(facing(c.nx, c.ny), wo);
  const wa = waterAlpha(waterAfterDetail, am);
  return { ...c, actual, water, base, forced, mult, dBase, dA, waterAfterDetail, wt, wo, occ, refrOcc, rb, bp, fr, am, gate, wa,
    traceAlpha: mixAlpha(wa, wt), finalAlphaDry: mixAlpha(mixAlpha(wa, wt), 0.0) };
});

fs.writeFileSync(new URL("./fixtures/glass_optics.json", import.meta.url), JSON.stringify({ cases: out }));
console.log(`wrote ${out.length} cases`);
