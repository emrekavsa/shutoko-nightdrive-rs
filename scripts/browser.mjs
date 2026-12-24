// Kontrol betikleri için ortak Chrome başlatıcı. Kurulum: npm --prefix scripts ci
// Varsayılan görünmezdir (Emre'nin ekranında pencere açmaz); görmek için HEADED=1.
import { chromium } from 'playwright';

export const launchChrome = () => chromium.launch({
  channel: 'chrome',
  headless: process.env.HEADED !== '1',
  args: ['--enable-unsafe-webgpu', '--enable-gpu', '--disable-background-timer-throttling',
    '--disable-renderer-backgrounding', '--disable-backgrounding-occluded-windows'],
});
