import { chromium } from '/Users/emrekavsa/Projects/shutoko-nightdrive/node_modules/playwright/index.mjs';
const spawn = process.argv[2] || 'daishi_pa';
const browser = await chromium.launch({ channel: 'chrome', headless: false,
  args: ['--enable-unsafe-webgpu','--enable-gpu','--disable-background-timer-throttling','--disable-renderer-backgrounding','--disable-backgrounding-occluded-windows'] });
try {
  const page = await browser.newPage({ viewport: { width: 1280, height: 720 } });
  page.on('pageerror', e => console.log('PAGEERROR', e.message.slice(0, 300)));
  page.on('console', m => { if (m.type() === 'error' || m.text().includes(' Sıfırlama') || m.text().includes('drive_init')) console.log('CONSOLE', m.type(), m.text().slice(0, 300)); });
  await page.goto(`http://127.0.0.1:8781/?spawn=${spawn}`, { waitUntil: 'domcontentloaded' });
  await page.waitForFunction(() => window.__engine && document.querySelector('#start')?.textContent.trim() === 'Oyna', null, { timeout: 180000 });
  await page.click('#start', { force: true });
  await page.waitForTimeout(15000);
  const st = await page.evaluate(() => JSON.stringify({
    mode: document.body.dataset.mode,
    toast: document.querySelector('#toast')?.textContent ?? document.querySelector('.toast')?.textContent ?? null,
    pos: window.__stats ? window.__stats().telemetry.pos : null,
  }));
  console.log('STATE', st);
} finally { await browser.close(); }
