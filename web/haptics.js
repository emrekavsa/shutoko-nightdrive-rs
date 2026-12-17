// Gamepad haptics (Gamepad Haptics API, dual-rumble): yalnız çarpışmalar ve kasis/bordür darbeleri.
// Motor devri, lastik kayması, vites geçişi veya sabit yol uğultusu YOKTUR.
// Girdi: Engine::read_haptics (24 float) — bkz. src/lib.rs.
const G = 9.80665;
const clamp01 = (v) => (v <= 0 ? 0 : v >= 1 ? 1 : v);

export class Haptics {
  constructor({ engine, getEnabled = () => true, getStrength = () => 0.7 } = {}) {
    this.engine = engine;
    this.getEnabled = getEnabled;
    this.getStrength = getStrength;
    this.signals = new Float32Array(24);
    this.pad = null;
    this.prev = null;
    this.playingUntil = 0;
    this.collisionCooldown = 0;
    this.scrapeCooldown = 0;
    this.bumpCooldown = 0;
    this.lastSeverity = 0;
    this.lastPulse = null;
    this.pulseCount = 0;
    this.active = false;
    window.addEventListener("blur", () => this.stop());
    document.addEventListener("visibilitychange", () => { if (document.hidden) this.stop(); });
  }

  findPad() {
    try {
      const pads = navigator.getGamepads ? navigator.getGamepads() : [];
      for (const pad of pads) {
        if (!pad || !pad.connected) continue;
        if (pad.mapping && pad.mapping !== "standard") continue;
        const actuator = pad.vibrationActuator;
        if (actuator && typeof actuator.playEffect === "function") return pad;
      }
    } catch {}
    return null;
  }

  play(pad, kind, duration, weak, strong, detail = null) {
    const actuator = pad?.vibrationActuator;
    if (!actuator || typeof actuator.playEffect !== "function") return false;
    const params = {
      startDelay: 0,
      duration: Math.max(1, Math.round(duration)),
      weakMagnitude: clamp01(weak),
      strongMagnitude: clamp01(strong),
    };
    try {
      const result = actuator.playEffect("dual-rumble", params);
      if (result && typeof result.catch === "function") result.catch(() => {});
    } catch { return false; }
    const now = performance.now();
    this.playingUntil = now + params.duration;
    this.lastPulse = { kind, ...params, t: now, ...(detail || {}) };
    (this.history ||= []).push(this.lastPulse); if (this.history.length > 120) this.history.shift();
    this.pulseCount++;
    return true;
  }

  stop() {
    const pad = this.pad || this.findPad();
    this.pad = null;
    if (pad?.vibrationActuator) {
      const actuator = pad.vibrationActuator;
      try {
        if (typeof actuator.reset === "function") {
          const r = actuator.reset();
          if (r && typeof r.catch === "function") r.catch(() => {});
        } else if (typeof actuator.playEffect === "function") {
          const r = actuator.playEffect("dual-rumble", { startDelay: 0, duration: 0, weakMagnitude: 0, strongMagnitude: 0 });
          if (r && typeof r.catch === "function") r.catch(() => {});
        }
      } catch {}
    }
    this.playingUntil = 0;
    this.prev = null;
    this.active = false;
  }

  /**
   * Her karede bir kez çağrılır.
   * active: sürüş sırasında ve gamepad aktifken true (main.js: playing && padDrive != null).
   */
  update(dt, { active = false } = {}) {
    const now = performance.now();
    const enabled = !!this.getEnabled();
    const ok = active && enabled && !document.hidden && document.hasFocus?.() !== false;
    const pad = ok ? this.findPad() : null;
    if (!pad) {
      if (this.active || this.playingUntil > now) this.stop();
      this.prev = null;
      return;
    }
    this.pad = pad;
    this.active = true;
    const dtPhys = Math.min(0.06, Math.max(0.004, Number.isFinite(dt) ? dt : 1 / 60));
    const strength = Math.max(0, Math.min(1, Number(this.getStrength()) || 0));
    const s = this.signals;
    this.engine.read_haptics(s);

    this.collisionCooldown = Math.max(0, this.collisionCooldown - dtPhys * 1000);
    this.scrapeCooldown = Math.max(0, this.scrapeCooldown - dtPhys * 1000);
    this.bumpCooldown = Math.max(0, this.bumpCooldown - dtPhys * 1000);

    // 1) Çarpışmalar: fizik temasları (araba/duvar/nesne), trafik backstop'u ve yatay hız değişimi (delta-v).
    const closing = Math.max(s[13], s[15], s[17], s[20]);
    const scrape = Math.max(s[14], s[16], s[18]);
    const severityClosing = closing > 2.5 ? clamp01((closing -2.5) / 45) : 0;
    const vx = s[21], vz = s[23];
    let dvG = 0;
    if (this.prev) {
      const ax = (vx - this.prev.vx) / dtPhys;
      const az = (vz - this.prev.vz) / dtPhys;
      dvG = Math.hypot(ax, az) / G;
    }
    this.prev = { vx, vz };
    const severityDv = dvG > 2.8 ? clamp01((dvG - 2.8) / 5.5) : 0;
    const severity = Math.max(severityClosing, severityDv);

    let fired = false;
    if (severity > 0 && strength > 0 && this.collisionCooldown <= 0) {
      const duration = 80 + 170 * severity;
      const strong = (0.28 + 0.72 * severity) * strength;
      const weak = (0.05 + 0.30 * severity) * strength;
      fired = this.play(pad, "collision", duration, weak, strong, { closing: +closing.toFixed(2), scrape: +scrape.toFixed(2), dvG: +dvG.toFixed(2), severity: +severity.toFixed(3), severityClosing: +severityClosing.toFixed(3), severityDv: +severityDv.toFixed(3), s: Array.from(s) });
      if (fired) {
        this.collisionCooldown = Math.max(130, duration * 0.85);
        this.scrapeCooldown = Math.max(this.scrapeCooldown, 100);
        this.bumpCooldown = Math.max(this.bumpCooldown, 110);
        this.lastSeverity = severity;
      }
    }

    // Duvara sürtünme: kısa, zayıf, aralıklı darbeler (sabit uğultu değil).
    if (!fired && severity < 0.12 && scrape > 0.5 && strength > 0 && this.scrapeCooldown <= 0 && now >= this.playingUntil) {
      const weak = (0.10 + Math.min(0.22, scrape * 0.02)) * strength;
      if (this.play(pad, "scrape", 70, weak, 0, { scrape: +scrape.toFixed(2), s: Array.from(s) })) this.scrapeCooldown = 110;
    }

    // 2) Kasis / bordür / genleşme derzi: dikey gövde ivmesi veya süspansiyon hızı sıçraması → kısa zayıf motor darbesi.
    if (!fired && now >= this.playingUntil && strength > 0 && this.bumpCooldown <= 0) {
      const ag = Math.abs(s[19]);
      const dLeft = Math.max(Math.abs(s[9]), Math.abs(s[11]));
      const dRight = Math.max(Math.abs(s[10]), Math.abs(s[12]));
      const damper = Math.max(dLeft, dRight);
      let intensity = 0;
      if (ag >= 2.0) intensity = Math.max(intensity, clamp01((ag - 1.7) / 3.0));
      if (damper >= 1.7) intensity = Math.max(intensity, clamp01((damper - 1.45) / 1.8));
      if (intensity > 0) {
        // Hangi tarafın süspansiyonu daha çok çalıştıysa şiddet ondan gelir (sol: FL/RL, sağ: FR/RR).
        const side = dLeft > dRight * 1.15 ? 1 : dRight > dLeft * 1.15 ? 2 : 0;
        const duration = 38 + 32 * intensity;
        const weak = (0.22 + 0.58 * intensity) * strength;
        if (this.play(pad, "bump", duration, weak, 0, { ag: +ag.toFixed(2), damper: +damper.toFixed(2), intensity: +intensity.toFixed(3), s: Array.from(s) })) {
          this.lastPulse.side = side;
          this.bumpCooldown = 55;
        }
      }
    }
  }
}
