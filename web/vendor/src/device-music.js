
const helperOrigin = 'http://127.0.0.1:8794';
const validCover = /^data:image\/(?:png|jpeg|webp);base64,[A-Za-z0-9+/]+=*$/;
const controls = [
  { action: 'previous', x: 42 },
  { action: 'toggle', x: 100 },
  { action: 'next', x: 158 },
];
const controlsY = 157;
const screenBlack = [25, 20, 20];
const lightInk = [249, 245, 247];

function artworkColor(image) {
  const canvas = document.createElement('canvas');
  canvas.width = canvas.height = 24;
  const ctx = canvas.getContext('2d', { willReadFrequently: true });
  ctx.drawImage(image, 0, 0, 24, 24);
  const pixels = ctx.getImageData(0, 0, 24, 24).data;
  const buckets = new Map();
  let dominant;
  for (let i = 0; i < pixels.length; i += 4) {
    const r = pixels[i], g = pixels[i + 1], b = pixels[i + 2], alpha = pixels[i + 3] / 255;
    if (alpha < .5) continue;
    const max = Math.max(r, g, b), chroma = max - Math.min(r, g, b);
    const key = (r >> 6) * 16 + (g >> 6) * 4 + (b >> 6);
    const weight = alpha * (.3 + .7 * max / 255) * (1 + 3 * chroma / 255);
    let bucket = buckets.get(key);
    if (!bucket) {
      bucket = { weight: 0, r: 0, g: 0, b: 0 };
      buckets.set(key, bucket);
    }
    bucket.weight += weight;
    bucket.r += r * weight;
    bucket.g += g * weight;
    bucket.b += b * weight;
    if (!dominant || bucket.weight > dominant.weight) dominant = bucket;
  }
  return dominant ? [dominant.r, dominant.g, dominant.b].map(value => value / dominant.weight) : screenBlack;
}

function tint(base, color, amount) {
  return `rgb(${base.map((value, i) => Math.round(value + (color[i] - value) * amount)).join(',')})`;
}

export function connectDeviceMusic(button, status, onTrack) {
  let connection;
  let watchdog;
  let controlling = false;
  let retryTimer;
  let retryDelay = 5000;
  const maxRetryDelay = 60000;
  const prefKey = 'nightdrive-device-music';
  // Yalnız kullanıcı Ayarlar'dan bağladıysa ('auto') otomatik bağlan; hiç bağlamadıysa hiçbir şey başlamaz.
  const autoAllowed = () => { try { return localStorage.getItem(prefKey) === 'auto'; } catch { return false; } };
  const setPref = value => { try { localStorage.setItem(prefKey, value); } catch {} };

  function stopRetry() {
    clearTimeout(retryTimer);
    retryTimer = undefined;
    retryDelay = 5000;
  }

  function scheduleRetry() {
    if (connection || !autoAllowed() || retryTimer !== undefined || document.hidden) return;
    retryTimer = setTimeout(() => {
      retryTimer = undefined;
      retryDelay = Math.min(retryDelay * 2, maxRetryDelay);
      probeThenStart(true);
    }, retryDelay);
  }

  function disconnect(message, manual = false) {
    clearTimeout(watchdog);
    stopRetry();
    connection?.abort();
    connection = null;
    button.textContent = 'Spotify’ı bağla';
    status.textContent = message;
    onTrack(null);
    if (manual) {
      setPref('off');
    } else if (autoAllowed()) {
      scheduleRetry();
    }
  }

  async function start(quiet = false) {
    if (connection) return;
    const controller = new AbortController();
    connection = controller;
    button.textContent = 'Bağlantıyı kes';
    if (!quiet) status.textContent = 'Yardımcıya bağlanıyor…';
    let cover = null;
    try {
      const response = await fetch(helperOrigin + '/media', {
        targetAddressSpace: 'loopback',
        signal: controller.signal,
        credentials: 'omit',
        redirect: 'error',
      });
      if (!response.ok || !response.body ||
          !response.headers.get('content-type')?.startsWith('application/x-ndjson')) {
        throw new Error('Media stream unavailable');
      }
      stopRetry();
      const reader = response.body.getReader();
      const decoder = new TextDecoder();
      let buffer = '';
      while (connection === controller) {
        clearTimeout(watchdog);
        watchdog = setTimeout(() => disconnect('Müzik bağlantısı kesildi.'), 15000);
        const { done, value } = await reader.read();
        if (done) throw new Error('Media stream closed');
        if (connection !== controller) return;
        buffer += decoder.decode(value, { stream: true });
        let end;
        while ((end = buffer.indexOf('\n')) >= 0) {
          const data = JSON.parse(buffer.slice(0, end));
          buffer = buffer.slice(end + 1);
          const track = data.track;
          status.textContent = data.error ? String(data.error).slice(0, 140) : 'Spotify’a bağlı';
          if (typeof track?.title !== 'string') {
            cover = null;
            onTrack(null);
            continue;
          }
          if (Object.hasOwn(track, 'cover')) {
            cover = typeof track.cover === 'string' && track.cover.length <= 700000 && validCover.test(track.cover)
              ? track.cover : null;
          }
          onTrack({
            title: track.title.slice(0, 160),
            artist: typeof track.artist === 'string' ? track.artist.slice(0, 140) : '',
            cover,
            playing: track.playing === true,
            rate: Number.isFinite(track.rate) ? track.rate : 1,
            duration: Number.isFinite(track.duration) && track.duration > 0 ? track.duration : null,
            position: Number.isFinite(track.position) ? Math.max(0, track.position) : null,
            sampledAt: Number.isFinite(track.sampledAt) ? track.sampledAt : Date.now(),
          });
        }
        if (buffer.length > 750000) throw new Error('Media message too large');
      }
    } catch {
      if (connection === controller) {
        const hint = quiet && !status.textContent
          ? 'Spotify yardımcısı bekleniyor…'
          : 'Spotify masaüstü uygulamasını, yardımcıyı ve tarayıcının yerel bağlantı iznini kontrol et.';
        disconnect(hint);
      }
    }
  }

  button.addEventListener('click', () => {
    if (connection) {
      disconnect('', true);
      return;
    }
    setPref('auto');
    start(false);
  });
  document.addEventListener('visibilitychange', () => { if (!document.hidden) scheduleRetry(); });
  addEventListener('pagehide', () => disconnect(''));

  // Yardımcı açıksa sayfa açılır açılmaz sessizce bağlan; kapalıysa
  // arka planda geri çekilmeli dene (sayfa görünürken). Önce aynı-origin
  // probu sorulur: yardımcı kapalıysa tarayıcı konsoluna ağ hatası
  // düşmeden atlanır (prob 404'leri sessizdir, reddedilen bağlantı değil).
  if (autoAllowed()) probeThenStart(true);

  async function probeThenStart(quiet) {
    if (connection) return;
    try {
      const probe = await fetch('/__music-helper', { credentials: 'omit', redirect: 'error' });
      if (probe.ok) {
        const { up } = await probe.json().catch(() => ({}));
        if (!up) { scheduleRetry(); return; }
      }
      // Prob ucu bu sunucuda yoksa (404) veya ağ hatası varsa: yardımcıyı
      // doğrudan dene. start() başarısız olursa kendi içinde sessizce
      // scheduleRetry ile geri çekilmeli dener (sayfa görünürken).
    } catch { /* doğrudan denemeye düş */ }
    start(quiet);
  }

  return async action => {
    if (!connection || controlling) return false;
    const active = connection;
    controlling = true;
    try {
      const response = await fetch(helperOrigin + '/control/' + action, {
        method: 'POST',
        targetAddressSpace: 'loopback',
        signal: AbortSignal.any([active.signal, AbortSignal.timeout(8000)]),
        credentials: 'omit',
        redirect: 'error',
      });
      return response.ok;
    } catch {
      return false;
    } finally {
      controlling = false;
    }
  };
}

function trackTime(seconds) {
  if (!Number.isFinite(seconds)) return '--:--';
  const whole = Math.floor(seconds);
  return Math.floor(whole / 60) + ':' + String(whole % 60).padStart(2, '0');
}

export class PioneerMusicDisplay {
  constructor() {
    this.canvas = document.createElement('canvas');
    this.canvas.width = 384;
    this.canvas.height = 192;
    this.ctx = this.canvas.getContext('2d');
    this.color = screenBlack;
    this.texture = { needsUpdate: false };
    // 2026-12-10 (Emre): CarPlay görseli sahte duruyordu; parça yokken ekran siyah (kapalı) kalır.
    this.enabled = { value: 1 };
    this.drawIdle();
  }

  // Bağlı değil / parça yok: ekran kapalı görünür (siyah), hiçbir şey çizilmez.
  drawIdle() {
    this.ctx.fillStyle = '#000';
    this.ctx.fillRect(0, 0, 384, 192);
    this.texture.needsUpdate = true;
  }

  setTrack(track) {
    const previous = this.track;
    this.track = track;
    if (!track) {
      this.image = null;
      this.imageSource = null;
      this.color = screenBlack;
      if (previous) this.drawIdle();
      return;
    }
    if (track.cover !== this.imageSource) {
      this.image = null;
      this.color = screenBlack;
      this.imageSource = track.cover;
      if (track.cover) {
        const image = new Image();
        image.onload = () => {
          if (this.imageSource === track.cover && this.track) {
            this.image = image;
            this.color = artworkColor(image);
            this.update(true);
          }
        };
        image.src = track.cover;
      }
    }
    this.update(!previous || previous.title !== track.title || previous.artist !== track.artist ||
      previous.cover !== track.cover || previous.playing !== track.playing || previous.duration !== track.duration);
  }

  update(force = false) {
    if (!this.track) return;
    const { position, duration, sampledAt, playing, rate } = this.track;
    let seconds = position;
    if (seconds !== null) {
      if (playing) seconds += Math.max(0, Date.now() - sampledAt) / 1000 * rate;
      seconds = Math.max(0, Math.min(duration ?? Infinity, seconds));
    }
    const whole = seconds === null ? null : Math.floor(seconds);
    if (force || whole !== this.drawnSecond) {
      this.drawnSecond = whole;
      this.draw(seconds);
    }
  }

  draw(seconds) {
    const ctx = this.ctx;
    const { title, artist, playing, duration } = this.track;
    const gradient = ctx.createLinearGradient(0, 0, 384, 192);
    gradient.addColorStop(0, tint(screenBlack, this.color, .39));
    gradient.addColorStop(1, tint([13, 14, 18], this.color, .10));
    ctx.fillStyle = gradient;
    ctx.fillRect(0, 0, 384, 192);
    ctx.save();
    ctx.beginPath();
    ctx.roundRect(16, 16, 112, 112, 12);
    ctx.clip();
    ctx.fillStyle = tint([45, 40, 45], this.color, .22);
    ctx.fillRect(16, 16, 112, 112);
    if (this.image) {
      const scale = 112 / Math.max(this.image.width, this.image.height);
      const w = this.image.width * scale, h = this.image.height * scale;
      ctx.drawImage(this.image, 16 + (112 - w) / 2, 16 + (112 - h) / 2, w, h);
    } else {
      ctx.fillStyle = '#e8d6ea';
      ctx.font = '600 60px system-ui';
      ctx.fillText('♫', 47, 90);
    }
    ctx.restore();
    const left = 147, right = 365;
    ctx.fillStyle = '#fff8ff';
    ctx.font = '700 25px system-ui';
    this.drawLine(title, left, 52);
    ctx.fillStyle = '#d9c8dc';
    ctx.font = '600 17px system-ui';
    this.drawLine(artist, left, 76);
    const width = right - left;
    ctx.fillStyle = tint([90, 86, 95], this.color, .34);
    ctx.fillRect(left, 93, width, 5);
    if (seconds !== null && duration !== null) {
      ctx.fillStyle = tint(lightInk, this.color, .32);
      ctx.fillRect(left, 93, width * seconds / duration, 5);
    }
    ctx.fillStyle = '#e7d8e8';
    ctx.font = '600 14px system-ui';
    ctx.fillText(trackTime(seconds), left, 117);
    const length = trackTime(duration);
    ctx.fillText(length, right - ctx.measureText(length).width, 117);
    for (const { action, x } of controls) this.drawControl(action, x, playing);
    this.texture.needsUpdate = true;
  }

  controlAt(u, v) {
    if (!this.track || Math.abs(v * this.canvas.height - controlsY) > 22) return null;
    return controls.find(button => Math.abs(u * this.canvas.width - button.x) <= 26)?.action ?? null;
  }

  drawControl(action, x, playing) {
    const ctx = this.ctx;
    ctx.save();
    ctx.translate(x, controlsY);
    const primary = action === 'toggle';
    ctx.fillStyle = primary ? tint(lightInk, this.color, .28) : tint([57, 52, 60], this.color, .24);
    ctx.beginPath();
    ctx.roundRect(-26, -21, 52, 42, 14);
    ctx.fill();
    ctx.fillStyle = primary ? '#271c2e' : '#fff3ff';
    if (primary && playing) {
      ctx.fillRect(-8, -10, 5, 20);
      ctx.fillRect(3, -10, 5, 20);
    } else {
      if (action === 'previous') ctx.scale(-1, 1);
      ctx.beginPath();
      ctx.moveTo(-7, -10);
      ctx.lineTo(11, 0);
      ctx.lineTo(-7, 10);
      ctx.fill();
      if (!primary) ctx.fillRect(10, -9, 3, 18);
    }
    ctx.restore();
  }

  drawLine(value, x, y) {
    const ctx = this.ctx;
    const width = 364 - x;
    if (ctx.measureText(value).width <= width) {
      ctx.fillText(value, x, y);
      return;
    }
    const letters = Array.from(value);
    while (letters.length && ctx.measureText(letters.join('') + '…').width > width) letters.pop();
    ctx.fillText(letters.join('') + '…', x, y);
  }
}
