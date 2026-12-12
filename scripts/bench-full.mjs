// Rust'a ozel tam olcum: tum draw_mask kosullari, cift metre (rAF + __stats),
// kare-ici GPU span, gürültü aralığı, git hash. Sakin makinede çalıştır.
// Kullanim: node scripts/bench-full.mjs [etiket]
// Cikti: outputs/bench/<etiket>.json + konsol tablosu.
import fs from 'node:fs';
import { execSync } from 'node:child_process';
import { createRequire } from 'node:module';

const require = createRequire(import.meta.url);
let chromium;
try { ({ chromium } = require('@playwright/test')); }
catch {
  const sibling = process.env.PLAYWRIGHT_FROM || `${process.env.HOME}/Projects/shutoko-nightdrive/node_modules/@playwright/test`;
  ({ chromium } = require(sibling));
}

const label = process.argv[2] || 'run';
const url = (process.env.BENCH_URL || 'http://127.0.0.1:8781/') + (process.env.BENCH_QUERY ? `?${process.env.BENCH_QUERY}` : '');
const W = Number(process.env.BENCH_W || 1440), H = Number(process.env.BENCH_H || 900), DPR = Number(process.env.BENCH_DPR || 2);
const seconds = Number(process.env.BENCH_SECONDS || 5);
const rounds = Number(process.env.BENCH_ROUNDS || 3);
const drive = process.env.BENCH_DRIVE === '1';
const chase = process.env.BENCH_CHASE === '1';

let gitHash = '';
try { gitHash = execSync('git rev-parse --short HEAD', { cwd: new URL('.', import.meta.url).pathname }).toString().trim(); } catch {}

const CONDS = [
  ['R35 opak', 32], ['R35 cam+sis', 64], ['harita opak', 1], ['trafik', 16],
  ['gokyuzu', 2], ['bulut', 4], ['bloom', 128], ['composite+fxaa', 256],
  ['fsr', 512], ['ssao/sslr', 2048], ['ayna', 4096], ['indirect-kapali', 1024],
];

const browser = await chromium.launch({
  channel: 'chrome', headless: false,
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
if (chase) { await page.keyboard.press('Tab'); await page.waitForTimeout(1000); }
if (drive) await page.keyboard.down('KeyW');
await page.waitForTimeout(10000); // isinma

const med = (a) => { const s = [...a].sort((x, y) => x - y); return s[s.length >> 1] ?? 0; };

const sample = async (name, mask) => {
  await page.evaluate((m) => { window.__engine.set_draw_mask(m); window.__engine.gpu_profile(true); }, mask);
  await page.waitForTimeout(1000); // gecis karelerini at
  const r = await page.evaluate((secs) => new Promise((res) => {
    const dts = [];
    let last = performance.now();
    const stats = [];
    const loop = () => {
      const now = performance.now();
      dts.push(now - last); last = now;
      if (now - t0 < secs * 1000) requestAnimationFrame(loop);
      else res({ dts, stats: null });
    };
    const t0 = performance.now();
    const statTimer = setInterval(() => {
      try { stats.push(window.__stats().fps); } catch {}
      if (performance.now() - t0 > secs * 1000) clearInterval(statTimer);
    }, 250);
    window.__benchStats = stats;
    requestAnimationFrame(loop);
  }), seconds);
  const rafFps = 1000 / (dtsMean(r.dts));
  const stats = await page.evaluate(() => window.__benchStats || []);
  const spans = await page.evaluate(() => {
    try {
      const j = JSON.parse(window.__engine.gpu_profile_json());
      const g = (k) => (j.passes.find((p) => p[0] === k) || [0, 0])[1];
      return { span: g('_gpu-span'), main: g('main-pass'), mirror: g('mirror-pass'), comp: g('post-composite'), fxaa: g('post-fxaa'), easu: g('post-easu'), rcas: g('post-rcas'), bloomUp: g('bloom-up') };
    } catch { return {}; }
  });
  await page.evaluate(() => window.__engine.gpu_profile(false));
  return { name, mask, n: r.dts.length, rafFps, statsMed: med(stats), spans };
};

function dtsMean(dts) {
  const s = [...dts].sort((a, b) => a - b).slice(1, -1);
  return s.reduce((a, b) => a + b, 0) / Math.max(1, s.length);
}

const acc = {};
const seq = [];
for (let i = 0; i < rounds; i++) {
  seq.push(['base', 0]);
  for (const c of CONDS) seq.push(c);
  seq.push(['base', 0]);
}
let n = 0;
for (const [nm, m] of seq) {
  const s = await sample(nm, m);
  (acc[nm] = acc[nm] || []).push(s);
  process.stderr.write(`\r[${++n}/${seq.length}] ${nm.padEnd(16)} rAF ${s.rafFps.toFixed(1)} stats ${s.statsMed.toFixed(1)} span ${(s.spans.span ?? 0).toFixed(1)}   `);
}
process.stderr.write('\n');
await page.evaluate(() => window.__engine.set_draw_mask(0));
if (drive) await page.keyboard.up('KeyW');

const out = { label, gitHash, url, viewport: [W, H, DPR], seconds, rounds, drive, chase,
  errors, conds: {} };
for (const [nm] of [['base', 0], ...CONDS]) {
  const a = acc[nm] || [];
  const mm = (f) => med(a.map(f));
  out.conds[nm] = {
    rafFps: mm((s) => s.rafFps), statsFps: mm((s) => s.statsMed),
    span: mm((s) => s.spans.span ?? 0), main: mm((s) => s.spans.main ?? 0),
    mirror: mm((s) => s.spans.mirror ?? 0), easu: mm((s) => s.spans.easu ?? 0),
    n: a.length,
  };
}
const b = out.conds.base;
console.log('\nEtiket:', label, '| git:', gitHash, '| taban rAF:', b.rafFps.toFixed(1), '| stats:', b.statsFps.toFixed(1), '| span:', b.span.toFixed(2));
console.log('kosul             rAF    stats  span   main   | d_raf  d_span');
for (const [nm] of CONDS) {
  const c = out.conds[nm];
  console.log(`${nm.padEnd(16)} ${c.rafFps.toFixed(1).padStart(6)} ${c.statsFps.toFixed(1).padStart(6)} ${c.span.toFixed(2).padStart(6)} ${c.main.toFixed(2).padStart(6)} | ${((c.rafFps - b.rafFps) >= 0 ? '+' : '') + (c.rafFps - b.rafFps).toFixed(1).padStart(5)} ${(c.span - b.span).toFixed(2).padStart(6)}`);
}
fs.mkdirSync('outputs/bench', { recursive: true });
fs.writeFileSync(`outputs/bench/${label}.json`, JSON.stringify(out, null, 1));
console.log('yazildi: outputs/bench/' + label + '.json');
await browser.close();
