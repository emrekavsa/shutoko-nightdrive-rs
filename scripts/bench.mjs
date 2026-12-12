// Kontrollü GPU/FPS tezgahı (Rust + wgpu portu).
// Gerçek Chrome'u izole profille, sabit pencere/dpr ile, görünmez açar. Oyunu başlatır, kare sınırını kaldırır,
// ısındıktan sonra koşulları (draw_mask) taban koşulların arasına serpiştirip tekrarlar ve medyan raporlar.
//
// Kullanım:  node scripts/bench.mjs [etiket]
// Ortam:     BENCH_URL      (varsayılan http://127.0.0.1:8781/)
//            BENCH_QUERY    ek sorgu, örn "render=native" veya "render=1080"
//            BENCH_W/H/DPR  pencere ve dpr (varsayılan 1440x900 @2)
//            BENCH_SECONDS  koşul başına süre (varsayılan 4)
//            BENCH_ROUNDS   tur sayısı (varsayılan 3)
//            BENCH_CONDS    "32,64,512" gibi maske listesi (varsayılan hepsi)
//            BENCH_DRIVE=1  gazı basılı tut (varsayılan: duran araç, deterministik)
//            BENCH_HEADED=1 gerçek pencereyle aç (headless Chrome'un GPU'su ~3,5x yavaş çıktı; güvenilir ölçüm için bunu kullan)
// Çıktı:     outputs/bench/<etiket>.json + konsol tablosu.
// Not: Aynı anda başka bir sekmede oyun açıksa GPU'yu paylaşırlar ve ölçüm bozulur; ölçerken kapat.
import fs from 'node:fs';
import { createRequire } from 'node:module';

const require = createRequire(import.meta.url);
let chromium;
try { ({ chromium } = require('@playwright/test')); }
catch {
  // Rust projesinde Playwright yok; kardeş Three.js deposundaki kurulumu kullan.
  const sibling = process.env.PLAYWRIGHT_FROM || `${process.env.HOME}/Projects/shutoko-nightdrive/node_modules/@playwright/test`;
  ({ chromium } = require(sibling));
}

const label = process.argv[2] || 'run';
const url = (process.env.BENCH_URL || 'http://127.0.0.1:8781/') + (process.env.BENCH_QUERY ? `?${process.env.BENCH_QUERY}` : '');
const W = Number(process.env.BENCH_W || 1440), H = Number(process.env.BENCH_H || 900), DPR = Number(process.env.BENCH_DPR || 2);
const seconds = Number(process.env.BENCH_SECONDS || 4);
const rounds = Number(process.env.BENCH_ROUNDS || 3);
const drive = process.env.BENCH_DRIVE === '1';
const headed = process.env.BENCH_HEADED === '1';

const ALL = [['R35 opak', 32], ['R35 cam+zemin sisi', 64], ['harita opak', 1], ['trafik', 16], ['gokyuzu', 2], ['bulut', 4],
  ['bloom', 128], ['composite+fxaa', 256], ['fsr', 512], ['ssao/sslr', 2048], ['ayna', 4096]];
const wanted = process.env.BENCH_CONDS ? process.env.BENCH_CONDS.split(',').map(Number) : null;
const conds = wanted ? ALL.filter(([, m]) => wanted.includes(m)) : ALL;

const browser = await chromium.launch({
  channel: 'chrome',
  headless: process.env.BENCH_HEADED !== '1',
  args: ['--enable-unsafe-webgpu', '--enable-gpu', '--disable-gpu-vsync', '--disable-frame-rate-limit',
    '--disable-background-timer-throttling', '--disable-renderer-backgrounding', '--disable-backgrounding-occluded-windows'],
});
const page = await browser.newPage({ viewport: { width: W, height: H }, deviceScaleFactor: DPR });
const errors = [];
page.on('pageerror', (e) => errors.push(String(e).slice(0, 200)));
page.on('console', (m) => { if (m.type() === 'error') errors.push('console: ' + m.text().slice(0, 200)); });

await page.goto(url);
await page.waitForSelector('#start', { state: 'visible', timeout: 180000 });
await page.waitForFunction(() => window.__engine && document.querySelector('#start')?.textContent?.trim() === 'Oyna', null, { timeout: 180000 });
await page.waitForTimeout(1200);
for (let i = 0; i < 6; i++) {
  if (await page.evaluate(() => document.body.dataset.mode === 'playing')) break;
  await page.click('#start', { force: true }).catch(() => {});
  await page.waitForTimeout(2000);
}
await page.waitForFunction(() => document.body.dataset.mode === 'playing', null, { timeout: 120000 });

// Kare hızı sınırını kaldır (varsayılan 120).
const limit = await page.evaluate(() => {
  const s = document.querySelector('#fps-limit');
  if (!s) return null;
  const before = s.value;
  s.value = '0';
  s.dispatchEvent(new Event('change', { bubbles: true }));
  return { before, after: s.value };
});

const env = await page.evaluate(async () => {
  const a = await navigator.gpu?.requestAdapter();
  const info = a?.info ?? {};
  const c = document.querySelector('canvas');
  return { gpu: [info.vendor, info.architecture, info.description].filter(Boolean).join(' '), canvas: [c.width, c.height],
    internal: window.__internalRender ?? null, timestamps: !!a?.features?.has('timestamp-query') };
});
const version = browser.version();

await page.evaluate(() => {
  window.__b = { frames: [], cond: 'warm' };
  let last = 0;
  const loop = (t) => {
    if (last) window.__b.frames.push([t - last, window.__b.cond]);
    last = t;
    requestAnimationFrame(loop);
  };
  requestAnimationFrame(loop);
});

if (drive) await page.keyboard.down('KeyW');
await page.waitForTimeout(10000); // ısınma: shader/pipeline, doku akışı, saat hızı oturur

const sample = async (name, mask) => {
  await page.evaluate((m) => { window.__engine.set_draw_mask(m); window.__engine.gpu_profile(false); }, mask);
  await page.waitForTimeout(500); // geçiş karelerini at
  await page.evaluate((c) => { window.__engine.gpu_profile(true); window.__b.cond = c; }, name);
  // read_back async geliyor: ilk kare birikmeden pencereyi başlatma (yoksa örnek boş çıkar).
  await page.evaluate(async () => {
    for (let k = 0; k < 30; k++) {
      if (JSON.parse(window.__engine.gpu_profile_json()).frames >= 1) break;
      await new Promise((r) => setTimeout(r, 100));
    }
  });
  await page.waitForTimeout(seconds * 1000);
  // Pencere sonundaki okuma da geç gelebilir: frames artana kadar kısaca yokla.
  return page.evaluate(async () => {
    const e = window.__engine;
    let j = JSON.parse(e.gpu_profile_json());
    const f0 = j.frames;
    for (let k = 0; k < 20 && j.frames < f0 + 1; k++) {
      await new Promise((r) => setTimeout(r, 100));
      j = JSON.parse(e.gpu_profile_json());
    }
    e.gpu_profile(false);
    const fr = new Float64Array(48); e.read_frame(fr);
    const c = window.__b.cond; window.__b.cond = 'gap';
    const f = window.__b.frames.filter(([, k]) => k === c).map(([d]) => d);
    const g = (k) => (j.passes.find((p) => p[0] === k) || [0, 0])[1];
    const s = [...f].sort((a, b) => a - b);
    const mean = f.reduce((a, b) => a + b, 0) / Math.max(1, f.length);
    return { n: f.length, fps: 1000 / mean, p50: s[s.length >> 1] ?? 0, p95: s[Math.floor(s.length * 0.95)] ?? 0,
      span: g('_gpu-span'), main: g('main-pass'), profFrames: j.frames,
      draws: fr[19] ?? 0, tiles: fr[20] ?? 0, traffic: fr[23] ?? 0 };
  });
};

const acc = { base: [] };
for (const [n] of conds) acc[n] = [];
const seq = [];
for (let r = 0; r < rounds; r++) {
  seq.push(['base', 0]);
  for (const [n, m] of conds) seq.push([n, m]);
  seq.push(['base', 0]);
}
let i = 0;
for (const [n, m] of seq) {
  const s = await sample(n, m);
  acc[n].push(s);
  process.stderr.write(`\r[${++i}/${seq.length}] ${n.padEnd(20)} ${s.fps.toFixed(1)} fps  span ${s.span.toFixed(1)} ms   `);
}
process.stderr.write('\n');
await page.evaluate(() => window.__engine.set_draw_mask(0));
if (drive) await page.keyboard.up('KeyW');
await browser.close();

const med = (a) => { const s = [...a].sort((x, y) => x - y); return s[s.length >> 1] ?? 0; };
const rng = (a) => (a.length ? Math.max(...a) - Math.min(...a) : 0);
const r1 = (v) => +v.toFixed(1), r2 = (v) => +v.toFixed(2);
const base = acc.base;
const bFps = med(base.map((x) => x.fps)), bSpan = med(base.map((x) => x.span)), bMain = med(base.map((x) => x.main));
const noiseSpan = rng(base.map((x) => x.span)), noiseFps = rng(base.map((x) => x.fps));
const rows = Object.entries(acc).map(([name, a]) => {
  const fps = med(a.map((x) => x.fps)), span = med(a.map((x) => x.span)), main = med(a.map((x) => x.main));
  const draws = med(a.map((x) => x.draws ?? 0));
  const dSpan = span - bSpan, dFps = fps - bFps;
  const real = name !== 'base' && (Math.abs(dSpan) > noiseSpan || Math.abs(dFps) > noiseFps);
  return { kosul: name, fps: r1(fps), p50_ms: r2(med(a.map((x) => x.p50))), p95_ms: r2(med(a.map((x) => x.p95))), gpu_ms: r2(span), ana_ms: r2(main),
    cizim: draws,
    d_gpu_ms: name === 'base' ? '' : r2(dSpan), d_fps: name === 'base' ? '' : r1(dFps), anlamli: name === 'base' ? '' : real ? 'evet' : 'gürültü' };
});
const report = { label, headed, url, window: [W, H], dpr: DPR, seconds, rounds, drive, limit, env, chrome: version,
  noise: { base_fps_aralik: r1(noiseFps), base_gpu_ms_aralik: r2(noiseSpan) }, rows, errors: errors.slice(0, 5), raw: acc };
fs.mkdirSync('outputs/bench', { recursive: true });
fs.writeFileSync(`outputs/bench/${label}.json`, JSON.stringify(report, null, 2));
console.log(JSON.stringify({ chrome: version, gpu: env.gpu, canvas: env.canvas, internal: env.internal, limit, noise: report.noise }));
console.table(rows);
if (errors.length) console.log('HATALAR:', errors.slice(0, 5));
