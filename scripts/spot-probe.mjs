import { launchChrome } from './browser.mjs';
import fs from 'node:fs';
const OUT = new URL('../outputs/bench/faz2-tour-1212', import.meta.url).pathname;
fs.mkdirSync(OUT, { recursive: true });
const spots = [
  { name: 'alpha01', x: -6020, z: 6160 },
  { name: 'hfts', x: -10800, z: -4600 },
];
const browser = await launchChrome();
try {
  const page = await browser.newPage({ viewport: { width: 1280, height: 720 } });
  page.on('pageerror', e => console.log('PAGEERROR', e.message.slice(0, 200)));
  page.on('console', m => { if (m.type() === 'error') console.log('CONSOLE-ERR', m.text().slice(0, 200)); });
  for (const s of spots) {
    for (const h of [0, 1.57, 3.14, -1.57]) {
      try {
      await page.goto(`http://127.0.0.1:8781/?pos=${s.x},${s.z}&heading=${h}`, { waitUntil: 'domcontentloaded' });
      await page.waitForFunction(() => window.__engine && document.querySelector('#start')?.textContent.trim() === 'Oyna', null, { timeout: 180000 });
      await page.click('#start', { force: true });
      await page.waitForFunction(() => document.body.dataset.mode === 'playing', null, { timeout: 60000 });
      await page.waitForTimeout(7000);
      await page.screenshot({ path: `${OUT}/${s.name}-${h.toFixed(2)}.png` });
      const st = await page.evaluate(() => JSON.stringify({ pos: window.__stats().telemetry.pos }));
      console.log(s.name, h.toFixed(2), st);
      } catch (e) { console.log(s.name, h.toFixed(2), 'FAILED', String(e).slice(0, 160)); }
    }
  }
} finally { await browser.close(); }
console.log('done');
