import { chromium } from '/Users/emrekavsa/Projects/shutoko-nightdrive/node_modules/playwright/index.mjs';
const browser = await chromium.launch({ channel: 'chrome', headless: false,
  args: ['--enable-unsafe-webgpu','--enable-gpu','--disable-background-timer-throttling','--disable-renderer-backgrounding','--disable-backgrounding-occluded-windows'] });
try {
  const page = await browser.newPage({ viewport: { width: 1280, height: 720 } });
  page.on('pageerror', e => console.log('PAGEERROR', e.message.slice(0, 300)));
  page.on('console', m => { if (m.type() === 'error') console.log('CONSOLE-ERR', m.text().slice(0, 300)); });
  await page.goto('http://127.0.0.1:8781/', { waitUntil: 'domcontentloaded' });
  await page.waitForFunction(() => window.__engine && document.querySelector('#start')?.textContent.trim() === 'Oyna', null, { timeout: 180000 });
  await page.click('#start', { force: true });
  await page.waitForFunction(() => document.body.dataset.mode === 'playing', null, { timeout: 120000 });
  console.log('shibaura playing OK');
  // Duraklat → menüye çık → spawn değiştir → Oyna
  await page.keyboard.press('Escape');
  await page.waitForTimeout(1000);
  await page.evaluate(() => document.querySelector('#quit')?.click());
  await page.waitForTimeout(1000);
  const sel = await page.evaluate(() => {
    const s = document.querySelector('#spawn-point');
    return s ? [...s.options].map(o => o.value) : null;
  });
  console.log('spawn options:', JSON.stringify(sel));
  if (sel && sel.length > 1) {
    const target = sel.find(v => v.includes('daishi')) ?? sel[1];
    await page.evaluate((t) => {
      const s = document.querySelector('#spawn-point');
      s.value = t;
      s.dispatchEvent(new Event('change', { bubbles: true }));
    }, target);
    await page.waitForTimeout(500);
    await page.click('#start', { force: true });
    await page.waitForTimeout(15000);
  }
  console.log('STATE', await page.evaluate(() => JSON.stringify({
    mode: document.body.dataset.mode,
    pos: window.__stats ? window.__stats().telemetry.pos : null,
  })));
} finally { await browser.close(); }
