import { chromium } from '/Users/emrekavsa/Projects/shutoko-nightdrive/node_modules/playwright/index.mjs';
import fs from 'node:fs';
fs.mkdirSync('/Users/emrekavsa/Projects/shutoko-nightdrive-rs/outputs/bench/faz2-tour-1212', { recursive: true });
const OUT = '/Users/emrekavsa/Projects/shutoko-nightdrive-rs/outputs/bench/faz2-tour-1212';
const stops = [
  { name: 'tunnel', route: true },   // manifest override: shibaura_pa -> tünel girişi
  { name: 'heiwajima', spawn: 'heiwajima_pa_n' },
  { name: 'daishi', spawn: 'daishi_pa' },
];
const browser = await chromium.launch({ channel: 'chrome', headless: false,
  args: ['--enable-unsafe-webgpu','--enable-gpu','--disable-background-timer-throttling','--disable-renderer-backgrounding','--disable-backgrounding-occluded-windows'] });
try {
  for (const s of stops) {
    const page = await browser.newPage({ viewport: { width: 1440, height: 810 }, deviceScaleFactor: 2 });
    page.on('pageerror', e => console.log(s.name, 'PAGEERROR', e.message.slice(0, 200)));
    page.on('console', m => { if (m.type() === 'error') console.log(s.name, 'CONSOLE-ERR', m.text().slice(0, 200)); });
    if (s.route) await page.route('**/maps/srp-093/manifest.json*', async route => {
      const r = await route.fetch(), m = await r.json();
      Object.assign(m.spawns.find(p => p.name === 'shibaura_pa'), { position: [-3218, -21, 14256], heading: 2.15 });
      await route.fulfill({ response: r, json: m });
    });
    await page.goto(`http://127.0.0.1:8781/${s.spawn ? '?spawn=' + s.spawn : ''}`, { waitUntil: 'domcontentloaded' });
    await page.waitForFunction(() => window.__engine && document.querySelector('#start')?.textContent.trim() === 'Oyna', null, { timeout: 180000 });
    await page.click('#start', { force: true });
    await page.waitForFunction(() => document.body.dataset.mode === 'playing', null, { timeout: 120000 });
    await page.waitForTimeout(9000);
    await page.screenshot({ path: `${OUT}/${s.name}-park.png`, scale: 'css' });
    await page.keyboard.down('w');
    await page.waitForTimeout(2000);
    await page.screenshot({ path: `${OUT}/${s.name}-drive1.png` });
    await page.waitForTimeout(4000);
    await page.screenshot({ path: `${OUT}/${s.name}-drive2.png` });
    const st = await page.evaluate(() => JSON.stringify({ kmh: __stats().telemetry.kmh, pos: __stats().telemetry.pos, fps: __stats().fpsLimit }));
    console.log(s.name, st);
    await page.keyboard.up('w');
    await page.close();
  }
} finally { await browser.close(); }
console.log('done');
