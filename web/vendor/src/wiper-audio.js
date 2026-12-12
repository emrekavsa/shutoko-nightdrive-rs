// Prosedurel kabin sesleri: surekli kabin yagmur yatagi, tavan davulu, cam su
// filmi, silecek motoru, supurme surtunmesi ve cam ustu yagmur tikirtisi. FMOD
// bankinin ustune biner; dosya bankasi kullanmaz. Tum dugumler bir kez kurulur;
// update() yalniz AudioParam hedeflerini degistirir ve onceden ayrilmis ses
// havuzundan kisa zarflar tetikler.

const clamp = (value, min, max) => Math.min(max, Math.max(min, value));
const finite = (value, fallback = 0) => (Number.isFinite(value) ? value : fallback);
const TICK_VOICES = 6;
const TICK_FLOOR = 0.0001;
// WEATHER_PRESETS.storm yagmuru (0.5) CSP'nin yazili en yuksek degeri.
const STORM_RAIN = 0.5;
const SWISH_SECONDS = 0.38;
// Kabin yatagi esintisi: cok yavas, yuzde yirmi genlik.
const BED_LFO_HZ = 0.07;
const BED_LFO_DEPTH = 0.2;

// Saf yardimcilar -----------------------------------------------------------

// Yeni bir supurme yalnizca silecek calisirken ve faz ilerlerken baslar.
// Faz geri sarildiginda (kapatma/yuvarlama) veya wipers 0'a dustugunde susar.
export function wiperSweepStarted(previousPhase, phase, wipers, previousWipers = wipers) {
  if (!(wipers > 0)) return false;
  if (!Number.isFinite(previousPhase) || !Number.isFinite(phase)) return false;
  if (previousWipers <= 0) return true;
  return Math.floor(phase) !== Math.floor(previousPhase);
}

// master: volume * playing * mute * gorunurluk kapisi. Katman seviyeleri
// master'a gore degil, tek bir master GainNode'a gore relatif verilir; boylece
// duraklatma sirasinda bekleyen kisa zarflar master 0 iken duyulmaz.
export function cabinLevels({
  volume = 0.55, muted = false, playing = true, hidden = false,
  wipers = 0, rain = 0, exposure = 1, speed = 0,
} = {}) {
  const master = playing && !muted && !hidden ? clamp(finite(volume), 0, 1) : 0;
  const mode = wipers > 1 ? 2 : wipers > 0 ? 1 : 0;
  const rainAmount = clamp(finite(rain) / STORM_RAIN, 0, 1) * clamp(finite(exposure, 1), 0, 1);
  // Cam su filmi yalnizca hareket ederken akar; durusta ses yataga karisir.
  const speedFactor = clamp(finite(speed) / 25, 0, 1);
  return {
    master,
    mode,
    // Cok hafif motor ugultusu; hizli modda hem perde hem düzey biraz artar.
    motor: mode === 2 ? 0.028 : mode === 1 ? 0.022 : 0,
    motorHz: mode === 2 ? 68 : 52,
    // Her supurme basinda kisa filtreli gurultu zarfi.
    swish: mode === 2 ? 0.055 : mode === 1 ? 0.045 : 0,
    // Surekli kabin yatagi: disaridaki yagmurun camdan gecen alcalmis govdesi.
    bed: 0.055 * rainAmount,
    // Tavan sacina vuran damla davulu; yatagin hemen ustunde orta bant.
    roof: 0.022 * rainAmount,
    // Cam uzerinde akan su filmi; hizla artan islik/akis hissi.
    film: 0.010 * rainAmount * speedFactor,
    // Cam ustu ince tikirti: yagmur siddeti ve disari maruziyeti ile olceklenir.
    ticks: 0.045 * rainAmount,
    tickRate: master > 0 ? 55 * Math.pow(rainAmount, 0.7) : 0,
    rain: rainAmount,
    speedFactor,
  };
}

function biquad(ctx, type, frequency, q) {
  const filter = ctx.createBiquadFilter();
  filter.type = type;
  filter.frequency.value = frequency;
  filter.Q.value = q;
  return filter;
}

export class CabinAudio {
  constructor(ctx) {
    this.ctx = ctx;
    this.previousPhase = undefined;
    this.previousWipers = 0;
    this.tickClock = 0;
    this.tickIndex = 0;
    this.previousMode = -1;

    this.master = ctx.createGain();
    this.master.gain.value = 0;
    this.master.connect(ctx.destination);

    // Silecek motoru: alcak frekansli sinus + bir oktav ustu ucgen tini.
    // Lowpass motorun govdesini yumusatir, yuksek harmonikleri keser.
    this.motorFilter = biquad(ctx, 'lowpass', 240, 0.8);
    this.motorFilter.connect(this.master);
    this.motor = ctx.createGain();
    this.motor.gain.value = 0;
    this.motor.connect(this.motorFilter);
    this.motorSine = ctx.createOscillator();
    this.motorSine.type = 'sine';
    this.motorSine.frequency.value = 52;
    this.motorSine.connect(this.motor);
    this.motorHarmonic = ctx.createOscillator();
    this.motorHarmonic.type = 'triangle';
    this.motorHarmonic.frequency.value = 104;
    this.harmonic = ctx.createGain();
    this.harmonic.gain.value = 0.35;
    this.motorHarmonic.connect(this.harmonic).connect(this.motor);
    this.motorSine.start();
    this.motorHarmonic.start();

    // Tek seferlik deterministik gurultu bankasi (2 sn, dongulu).
    const sampleRate = finite(ctx.sampleRate, 48000);
    const buffer = ctx.createBuffer(1, Math.max(1, Math.floor(sampleRate * 2)), sampleRate);
    const data = buffer.getChannelData(0);
    let seed = 0x2545f491;
    for (let i = 0; i < data.length; i++) {
      seed = (seed * 1664525 + 1013904223) >>> 0;
      data[i] = seed / 2147483648 - 1;
    }
    this.noise = buffer;

    // Supurme surtunmesi: bandpass frekansi asagi-yukari suzulen tek zarf.
    this.swishFilter = biquad(ctx, 'bandpass', 900, 0.9);
    this.swishGain = ctx.createGain();
    this.swishGain.gain.value = 0;
    this.swishFilter.connect(this.swishGain).connect(this.master);
    this.swishSource = this.noiseSource(0.9);
    this.swishSource.connect(this.swishFilter);

    // Cam ustu yagmur: yuksek geciren + alcak geciren ile boguk ince tikir.
    this.tickHigh = biquad(ctx, 'highpass', 1600, 0.7);
    this.tickLow = biquad(ctx, 'lowpass', 3800, 0.6);
    this.tickHigh.connect(this.tickLow).connect(this.master);
    this.tickVoices = [];
    for (let i = 0; i < TICK_VOICES; i++) {
      const gain = ctx.createGain();
      gain.gain.value = 0;
      gain.connect(this.tickHigh);
      const source = this.noiseSource(0.85 + i * 0.07);
      source.connect(gain);
      this.tickVoices.push({ gain, source });
    }

    // Surekli kabin yagmuru: tek dongulu gurultu kaynagi uc banda ayrilir.
    // Disaridaki yagmurun camdan gecen alcalmis govdesi (bed).
    this.rainSource = this.noiseSource(0.6);
    this.bedFilter = biquad(ctx, 'lowpass', 520, 0.7);
    this.bedGain = ctx.createGain();
    this.bedGain.gain.value = 0;
    this.rainSource.connect(this.bedFilter).connect(this.bedGain).connect(this.master);

    // Tavan davulu: 180-480 Hz bandi, damlalarin saca vuran orta frekansi.
    this.roofFilter = biquad(ctx, 'bandpass', 294, 0.98);
    this.roofGain = ctx.createGain();
    this.roofGain.gain.value = 0;
    this.rainSource.connect(this.roofFilter).connect(this.roofGain).connect(this.master);

    // Cam su filmi: 1.4-4.2 kHz bandi; hiz arttikca akan su islisi belirginlesir.
    this.filmFilter = biquad(ctx, 'bandpass', 2425, 0.87);
    this.filmGain = ctx.createGain();
    this.filmGain.gain.value = 0;
    this.rainSource.connect(this.filmFilter).connect(this.filmGain).connect(this.master);

    // 0.07 Hz esinti: yatak seviyesine yuzde yirmi genlikte binerek nefes verir.
    this.bedLfo = ctx.createOscillator();
    this.bedLfo.type = 'sine';
    this.bedLfo.frequency.value = BED_LFO_HZ;
    this.bedLfoDepth = ctx.createGain();
    this.bedLfoDepth.gain.value = 0;
    this.bedLfo.connect(this.bedLfoDepth);
    this.bedLfoDepth.connect(this.bedGain.gain);
    this.bedLfo.start();
  }

  noiseSource(rate) {
    const source = this.ctx.createBufferSource();
    source.buffer = this.noise;
    source.loop = true;
    source.playbackRate.value = rate;
    source.start();
    return source;
  }

  update(dt, state = {}) {
    if (!this.ctx) return;
    const now = finite(this.ctx.currentTime);
    const step = clamp(finite(dt), 0, 0.1);
    const levels = cabinLevels(state);
    this.master.gain.setTargetAtTime(levels.master, now, 0.06);

    // Surekli katmanlar master'in altinda; yagmur ve hiz degisimini yumusak izler.
    // Esinti derinligi yatak seviyesine oranli oldugu icin yuzde yirmi sabit kalir.
    this.bedGain.gain.setTargetAtTime(levels.bed, now, 0.18);
    this.bedLfoDepth.gain.setTargetAtTime(levels.bed * BED_LFO_DEPTH, now, 0.18);
    this.roofGain.gain.setTargetAtTime(levels.roof, now, 0.18);
    this.filmGain.gain.setTargetAtTime(levels.film, now, levels.film > 0 ? 0.15 : 0.35);

    // Motor: calisirken hizli, dururken (0 hedefi) daha uzun sonum.
    this.motor.gain.setTargetAtTime(levels.motor, now, levels.motor > 0 ? 0.12 : 0.3);
    if (levels.mode !== this.previousMode) {
      this.previousMode = levels.mode;
      this.motorSine.frequency.setTargetAtTime(levels.motorHz, now, 0.15);
      this.motorHarmonic.frequency.setTargetAtTime(levels.motorHz * 2, now, 0.15);
    }

    // Supurme baslangici: wiperPhase'in tamsayi kismi degistiginde bir kez.
    const wipers = finite(state.wipers);
    const phase = state.wiperPhase;
    if (levels.master > 0 && levels.swish > 0 && wiperSweepStarted(this.previousPhase, phase, wipers, this.previousWipers))
      this.playSwish(now, levels.swish);
    this.previousPhase = Number.isFinite(phase) ? phase : undefined;
    this.previousWipers = wipers;

    // Cam tikirtisi: yagmura gore hizli, havuzdan sirayla.
    if (levels.tickRate > 0 && levels.ticks > 0) {
      this.tickClock += step * levels.tickRate;
      for (let fired = 0; this.tickClock >= 1 && fired < 3; fired++) {
        this.tickClock -= 1;
        this.playTick(now, step, levels.ticks);
      }
      // Uzun kare/tab gecikmesinden sonra yigin halinde tikirti uretme.
      if (this.tickClock > 2) this.tickClock = 0;
    } else {
      this.tickClock = 0;
    }
  }

  playSwish(now, level) {
    const start = now + 0.005;
    const gain = this.swishGain.gain;
    gain.cancelScheduledValues(start);
    gain.setValueAtTime(TICK_FLOOR, start);
    gain.linearRampToValueAtTime(level, start + 0.045);
    gain.exponentialRampToValueAtTime(TICK_FLOOR, start + SWISH_SECONDS);
    const frequency = this.swishFilter.frequency;
    frequency.cancelScheduledValues(start);
    frequency.setValueAtTime(700, start);
    frequency.linearRampToValueAtTime(2100, start + 0.15);
    frequency.linearRampToValueAtTime(680, start + SWISH_SECONDS);
  }

  playTick(now, step, level) {
    const voice = this.tickVoices[this.tickIndex++ % this.tickVoices.length];
    const start = now + Math.random() * Math.min(step, 0.012);
    const peak = level * (0.45 + Math.random() * 0.55);
    const tail = 0.025 + Math.random() * 0.045;
    const gain = voice.gain.gain;
    gain.cancelScheduledValues(start);
    gain.setValueAtTime(TICK_FLOOR, start);
    gain.linearRampToValueAtTime(peak, start + 0.003);
    gain.exponentialRampToValueAtTime(TICK_FLOOR, start + 0.003 + tail);
  }

  dispose() {
    for (const oscillator of [this.motorSine, this.motorHarmonic, this.bedLfo])
      try { oscillator.stop(); } catch {}
    try { this.swishSource.stop(); } catch {}
    try { this.rainSource.stop(); } catch {}
    for (const voice of this.tickVoices) try { voice.source.stop(); } catch {}
    try { this.master.disconnect(); } catch {}
    this.ctx = null;
  }
}

// Web Audio desteklenmiyorsa veya dugum kurulumu basarisizsa sessizce cik.
export function createCabinAudio(ctx) {
  if (!ctx || typeof ctx.createGain !== 'function' || typeof ctx.createBuffer !== 'function') return null;
  try {
    return new CabinAudio(ctx);
  } catch (error) {
    console.warn('Prosedurel kabin sesi kurulamadi:', error?.message || error);
    return null;
  }
}
