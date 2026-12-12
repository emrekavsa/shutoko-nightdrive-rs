// SPDX-License-Identifier: GPL-3.0-or-later
// Wheel skid behavior follows rustyAC's CarAudio::update_skids. The shared
// contact voices below use original synthesized samples, since the local mixer
// template does not include AC's stock impact and scrape recordings.
const clamp = (value, min, max) => Math.min(max, Math.max(min, value));

export function wheelSkid(wheel, speed, surfaceGrip, averageLoad) {
  if (!wheel || wheel.load <= 0 || surfaceGrip < .9) return { volume: 0, pitch: .1 };
  const locks = (speed > 1 || Math.abs(wheel.angularVelocity) > 8) && Math.abs(wheel.slipRatio) > .8;
  if (locks) return { volume: clamp(speed * .18, 0, 1), pitch: 1.2 };
  if (speed <= 1 || wheel.ndSlip < .5) return { volume: 0, pitch: .1 };
  const blend = clamp((wheel.ndSlip - .5) / 6, 0, 1);
  const loadFactor = Math.max(.2, wheel.load / Math.max(.01, averageLoad));
  return { volume: clamp(blend * 2.5 * loadFactor, 0, 1), pitch: Math.min(1.2, .75 + blend * .8) };
}

function contactBuffer(context, duration, impact) {
  const buffer = context.createBuffer(1, Math.ceil(context.sampleRate * duration), context.sampleRate);
  const samples = buffer.getChannelData(0);
  let random = 0x4a21bc, low = 0;
  for (let i = 0; i < samples.length; i++) {
    random = (Math.imul(random, 1664525) + 1013904223) >>> 0;
    const noise = random / 2147483648 - 1;
    low += .25 * (noise - low);
    const time = i / context.sampleRate;
    samples[i] = impact
      ? Math.exp(-time * 13) * (noise * .45 + low * .55 + Math.sin(2 * Math.PI * (85 * time - 25 * time * time)) * .55)
      : (noise - low * .9) * (.6 + .2 * Math.sin(time * 83) + .15 * Math.sin(time * 137));
  }
  return buffer;
}

export class ContactAudio {
  constructor(context) {
    this.context = context;
    this.master = context.createGain();
    this.master.gain.value = 0;
    this.master.connect(context.destination);
    this.scrapes = Array.from({ length: 3 }, () => ({ lastContact: -Infinity }));
    this.hits = [-Infinity, -Infinity, -Infinity];
  }

  place(pan, position, listener) {
    const origin = listener?.position ?? listener;
    const x = position.x - (origin?.x ?? 0);
    const y = position.y - (origin?.y ?? 0);
    const z = position.z - (origin?.z ?? 0);
    const forward = listener?.forward, up = listener?.up;
    const right = forward && up
      ? x * (forward.y * up.z - forward.z * up.y)
        + y * (forward.z * up.x - forward.x * up.z)
        + z * (forward.x * up.y - forward.y * up.x)
      : x;
    const distance = Math.hypot(x, y, z);
    pan.pan.value = clamp(right / Math.max(1, distance), -1, 1);
    return 1 / (1 + distance * .13);
  }

  impact(category, speed, point, listener, now) {
    if (now - this.hits[category] < .15) return;
    this.hits[category] = now;
    this.impactBuffer ??= contactBuffer(this.context, .36, true);
    const source = this.context.createBufferSource();
    const filter = this.context.createBiquadFilter();
    const gain = this.context.createGain();
    const pan = this.context.createStereoPanner();
    const strength = clamp(Math.sqrt(speed / 95), .04, 1);
    source.buffer = this.impactBuffer;
    source.playbackRate.value = 1.16 - strength * .37;
    filter.type = 'lowpass';
    filter.frequency.value = [2400, 1500, 1950][category] + strength * 1300;
    gain.gain.value = strength * .66 * this.place(pan, point, listener);
    source.connect(filter).connect(gain).connect(pan).connect(this.master);
    source.onended = () => { source.disconnect(); filter.disconnect(); gain.disconnect(); pan.disconnect(); };
    source.start();
  }

  scrape(category, state, contact, listener, now) {
    if (contact?.scrape > 1) {
      state.lastContact = now;
      state.speed = contact.scrape;
      state.point = contact.position;
    }
    const fade = 1 - clamp(now - state.lastContact, 0, 1);
    if (!state.source && fade <= 0) return;
    if (!state.source) {
      const ctx = this.context;
      this.scrapeBuffer ??= contactBuffer(ctx, 1.1, false);
      state.source = ctx.createBufferSource();
      state.filter = ctx.createBiquadFilter();
      state.gain = ctx.createGain();
      state.pan = ctx.createStereoPanner();
      state.source.buffer = this.scrapeBuffer;
      state.source.loop = true;
      state.filter.type = 'bandpass';
      state.filter.Q.value = .9;
      state.gain.gain.value = 0;
      state.source.connect(state.filter).connect(state.gain).connect(state.pan).connect(this.master);
      state.source.start();
    }
    if (fade <= 0) {
      this.stopScrape(state);
      return;
    }
    const speed = clamp(state.speed / 25, 0, 1);
    const distance = this.place(state.pan, state.point, listener);
    state.filter.frequency.setTargetAtTime([1000, 620, 760][category] + 1900 * speed, now, .035);
    state.gain.gain.setTargetAtTime(fade * speed * .28 * distance, now, .022);
  }

  stopScrape(state) {
    if (!state.source) return;
    state.source.stop();
    state.source.disconnect();
    state.filter.disconnect();
    state.gain.disconnect();
    state.pan.disconnect();
    state.source = null;
  }

  update(contacts, listener, volume) {
    const now = this.context.currentTime;
    this.master.gain.setTargetAtTime(volume, now, .012);
    for (let category = 0; category < 3; category++) {
      const state = this.scrapes[category];
      if (volume === 0) {
        state.lastContact = -Infinity;
        this.stopScrape(state);
        continue;
      }
      const contact = contacts?.[category];
      // RustyAC converts closing km/h to the event's impact_speed scale.
      if (contact?.closing >= 2 / 3.6) this.impact(category, contact.closing, contact.position, listener, now);
      this.scrape(category, state, contact, listener, now);
    }
  }

  dispose() {
    for (const state of this.scrapes) this.stopScrape(state);
    this.master.disconnect();
  }
}
