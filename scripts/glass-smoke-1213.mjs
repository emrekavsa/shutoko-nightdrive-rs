// Cam suyu tipli cerceve + yagmur/silecek smoke (2026-12-13).
// Kullanim: node scripts/glass-smoke-1213.mjs [spawn]
// Cikti: outputs/bench/glass-smoke-1213/ (durum JSON'lari + kuru/yagmur kareleri).
// Kapi (GLASS_WATER_LIVE) kapali kalir; dogrulanan: 0 WebGPU/JS hatasi,
// tipli cerceve tampona isleniyor (bound), pencere kapisi + probe gercek
// kaynaklarla raporlaniyor, yagmurda damla simi canlaniyor.
import { chromium } from '/Users/emrekavsa/Projects/shutoko-nightdrive/node_modules/playwright/index.mjs';
import fs from 'node:fs';

const spawn = process.argv[2] || 'shibaura_pa';
const outDir = 'outputs/bench/glass-smoke-1213';
fs.mkdirSync(outDir, { recursive: true });

const errors = [];
const browser = await chromium.launch({ channel: 'chrome', headless: false,
  args: ['--enable-unsafe-webgpu', '--enable-gpu', '--disable-background-timer-throttling',
    '--disable-renderer-backgrounding', '--disable-backgrounding-occluded-windows'] });
try {
  const page = await browser.newPage({ viewport: { width: 1280, height: 720 } });
  page.on('pageerror', e => errors.push('PAGEERROR ' + e.message.slice(0, 300)));
  page.on('console', m => { if (m.type() === 'error') errors.push('CONSOLE ' + m.text().slice(0, 300)); });
  await page.goto(`http://127.0.0.1:8781/?spawn=${spawn}`, { waitUntil: 'domcontentloaded' });
  await page.waitForFunction(() => window.__engine && document.querySelector('#start')?.textContent.trim() === 'Oyna', null, { timeout: 180000 });
  await page.click('#start', { force: true });
  await page.waitForTimeout(20000);

  const read = () => page.evaluate(() => JSON.stringify({
    frame: JSON.parse(window.__engine.glass_frame_status()),
    optics: JSON.parse(window.__engine.glass_optics_status()),
    consumer: JSON.parse(window.__engine.glass_consumer_status()),
    inputs: JSON.parse(window.__engine.glass_inputs_status()),
    windscreen: JSON.parse(window.__engine.windscreen_status()),
    stats: (() => { try { const s = window.__stats(); return { fps: s.fps, mean: s.mean, p95: s.p95, kmh: s.telemetry.speed }; } catch { return null; } })(),
  }));
  const dry = JSON.parse(await read());
  fs.writeFileSync(`${outDir}/dry.json`, JSON.stringify(dry, null, 1));
  await page.screenshot({ path: `${outDir}/dry.png` });

  // Yagmur smoke: gercek hava kaynagi (Pure Planner override; panel ile ayni
  // yol: `pureApps.setWeatherOverride`). Silecek otomatik
  // (rain > 0.08 -> update_wipers rate 0.85).
  await page.evaluate(() => window.__pureApps.setWeatherOverride('Rain'));
  await page.waitForTimeout(30000);
  const wet = JSON.parse(await read());
  fs.writeFileSync(`${outDir}/rain.json`, JSON.stringify(wet, null, 1));
  await page.screenshot({ path: `${outDir}/rain.png` });

  fs.writeFileSync(`${outDir}/errors.json`, JSON.stringify(errors, null, 1));
  console.log('DRY', JSON.stringify({ bound: dry.frame.bound, probe: dry.frame.probeReady, opticsMissing: dry.optics.missing, windAlive: dry.windscreen.alive, fps: dry.stats?.fps }));
  console.log('RAIN', JSON.stringify({ bound: wet.frame.bound, fading: wet.frame.fading, wipers: wet.frame.wipers, windAlive: wet.windscreen.alive, emitted: wet.windscreen.emitted, opticsMissing: wet.optics.missing, fps: wet.stats?.fps }));
  console.log('ERRORS', errors.length, errors.slice(0, 10));
} finally { await browser.close(); }
