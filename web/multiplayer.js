// Multiplayer WebSocket client + adaptive smooth interpolation buffer.
// Binary pose packet v2 (58 bytes = v1 52 bytes + sender clock + sequence):
// [0] u8 type=1 | [1..3) u16 peerId | [3..7) f32 x | [7..11) f32 y | [11..15) f32 z
// [15..19) f32 yaw | [19..23) f32 speed | [23..27) f32 brake | [27..31) f32 steer
// [31..35) f32 pitch | [35..39) f32 roll | [39..43) f32 r | [43..47) f32 g
// [47..51) f32 b | [51] u8 flags | [52..56) u32 senderMs (performance.now, wraps)
// | [56..58) u16 seq  (total 58 bytes; 52-byte v1 still accepted for old clients)

const INTERP_DELAY_DEFAULT_MS = 65;
const INTERP_DELAY_MIN_MS = 30;
const INTERP_DELAY_MAX_MS = 120;
const STALE_TIMEOUT_MS = 3000;
const SEND_INTERVAL_MS = 16; // 60 Hz nominal
const SEND_INTERVAL_CONGESTED_MS = 33; // fall back to 30 Hz when the socket backs up
const SEND_CONGESTION_BYTES = 8192; // ws.bufferedAmount above this => congested
const PACKET_BYTES = 58; // v2 size
const PACKET_BYTES_V1 = 52; // legacy size, still accepted on receive
const RECONNECT_DELAYS_MS = [500, 1000, 2000, 3000, 5000];
const BACKGROUND_TRIM_KEEP = 1; // samples kept per peer when the tab returns
// Respawn/ışınlanma: bundan uzak paketler yumuşatılmaz, anında atlanır.
const TELEPORT_DIST_SQ = 30 * 30;
const TELEPORT_DY = 12;
// Solo odada kare başına tahsis yapmamak için paylaşılan boş dizi.
const EMPTY_REMOTES = new Float32Array(0);
const CONNECT_TIMEOUT_MS = 8000;
const HANDSHAKE_TIMEOUT_MS = 8000;

export function sanitizePlayerName(raw) {
  const cleaned = String(raw ?? "")
    .replace(/[\u0000-\u001f\u007f-\u009f]/g, "")
    .replace(/\s+/g, " ")
    .trim();
  return [...cleaned].slice(0, 16).join("");
}

export function sanitizeRoomCode(raw) {
  return String(raw ?? "").toUpperCase().replace(/[^A-Z0-9]/g, "").slice(0, 4);
}

function wrapAngle(a) {
  let x = a;
  while (x > Math.PI) x -= Math.PI * 2;
  while (x < -Math.PI) x += Math.PI * 2;
  return x;
}

function lerpAngle(a, b, t) {
  return a + wrapAngle(b - a) * t;
}

export class MultiplayerClient {
  constructor() {
    this.ws = null;
    this.connected = false;
    this.roomCode = null;
    this.selfId = 0;
    this.hostId = 0;
    this.rttMs = 0;
    this.peersMeta = new Map(); // id -> { id, name, color }
    this.buffers = new Map(); // id -> Array<{ t, x, y, z, yaw, speed, brake, steer, pitch, roll, r, g, b, flags }>
    this.peerClocks = new Map(); // id -> { lastRaw, unwrapped, lastSeq, offsetMs, hasSeq }
    this.corrections = new Map(); // id -> { dx, dy, dz, t0 } dead-reckoning reconcile offset
    this.interpDelayMs = INTERP_DELAY_DEFAULT_MS;
    this._jitterMs = 4;
    this.reconnecting = false;
    this._lastRoom = null; // { mode: "create"|"join", code, name, skin, settings }
    this._reconnectTimer = null;
    this._reconnectAttempt = 0;
    this._seq = (Math.random() * 65536) | 0;
    this.lastSendAt = 0;
    this.pingTimer = null;
    this.onRoomChange = null;
    this.spawnRequest = 0;
    this.onError = null;
    this._sendBuf = new ArrayBuffer(PACKET_BYTES);
    this._sendView = new DataView(this._sendBuf);
    this._connectPromise = null;
    this._url = null;
    if (typeof document !== "undefined" && document.addEventListener) {
      document.addEventListener("visibilitychange", () => {
        if (!document.hidden) this._resetAfterBackground();
      });
    }
  }

  // Sekme arka plandan dönünce: rAF durduğu için zaman damgaları sıçrar.
  // Yayını ve tamponları sıfırla ki dönüşte eski örnekler ışınlanma üretmesin.
  _resetAfterBackground() {
    this.lastSendAt = 0;
    for (const [id, buf] of this.buffers) {
      if (buf.length > BACKGROUND_TRIM_KEEP) buf.splice(0, buf.length - BACKGROUND_TRIM_KEEP);
    }
    this.corrections.clear();
    this.interpDelayMs = INTERP_DELAY_DEFAULT_MS;
  }

  connect(url = "ws://127.0.0.1:8782") {
    if (!url) return Promise.reject(new Error("Çok oyunculu sunucu adresi ayarlanmamış."));
    if (this._url === url) {
      if (this.ws?.readyState === WebSocket.OPEN) return Promise.resolve();
      if (this._connectPromise) return this._connectPromise;
    }
    if (this.ws || this._connectPromise) this.leave();
    this._url = url;
    // Only retry transport setup. Never replay a room creation or join message.
    const remote = url.startsWith("wss://");
    const pending = new Promise((resolve, reject) => {
      let attempts = 0;
      let timer;
      this._cancelConnect = () => {
        clearTimeout(timer);
        reject(new Error("Bağlantı iptal edildi."));
      };
      const attempt = () => {
        attempts++;
        let ws;
        try { ws = new WebSocket(url); }
        catch { reject(new Error("Geçersiz sunucu adresi.")); return; }
        this.ws = ws;
        ws.binaryType = "arraybuffer";
        const fail = () => {
          if (ws !== this.ws) return;
          clearTimeout(timer);
          this.ws = null;
          try { ws.close(); } catch {}
          if (remote && attempts < 4) {
            timer = setTimeout(attempt, 1500 * attempts);
          } else {
            reject(new Error("Oda sunucusuna bağlanılamadı. Tekrar dene."));
          }
        };
        timer = setTimeout(fail, remote ? 20000 : CONNECT_TIMEOUT_MS);
        ws.onopen = () => {
          if (ws !== this.ws) { ws.close(); return; }
          clearTimeout(timer);
          this.connected = true;
          if (this.pingTimer) clearInterval(this.pingTimer);
          this.pingTimer = setInterval(() => {
            if (this.ws?.readyState === WebSocket.OPEN) {
              this.ws.send(JSON.stringify({ type: "ping", t: performance.now() }));
            }
          }, 2000);
          resolve();
        };
        ws.onerror = () => { if (!this.connected) fail(); };
        ws.onclose = () => {
          if (ws !== this.ws) return;
          if (!this.connected) { fail(); return; }
          const wasInRoom = this.roomCode != null;
          const lastRoom = this._lastRoom;
          this._connectPromise = null;
          this.ws = null;
          this._joinReject?.("Oda bağlantısı kesildi.");
          this.connected = false;
          this._cancelSpawn?.();
          this.roomCode = null;
          this.selfId = 0;
          this.hostId = 0;
          if (this.pingTimer) { clearInterval(this.pingTimer); this.pingTimer = null; }
          this._clearPeerState();
          this.peersMeta.clear();
          if (wasInRoom && lastRoom && this._autoReconnect !== false) {
            this._scheduleReconnect(lastRoom);
            return;
          }
          this.reconnecting = false;
          this.onRoomChange?.({ ...this.status(), disconnected: wasInRoom });
        };
        ws.onmessage = (ev) => { if (ws === this.ws) this._handleMessage(ev.data); };
      };
      attempt();
    });
    this._connectPromise = pending;
    const clear = () => {
      if (this._connectPromise === pending) {
        this._connectPromise = null;
        this._cancelConnect = null;
      }
    };
    pending.then(clear, clear);
    return pending;
  }

  _clearPeerState() {
    this.buffers.clear();
    this.peerClocks.clear();
    this.corrections.clear();
    this.interpDelayMs = INTERP_DELAY_DEFAULT_MS;
    this._jitterMs = 4;
  }

  _cancelReconnect() {
    if (this._reconnectTimer) { clearTimeout(this._reconnectTimer); this._reconnectTimer = null; }
    this.reconnecting = false;
    this._reconnectAttempt = 0;
  }

  // Bağlantı kopunca aynı odaya/aynı isimle dönmeyi dene.
  // Relay aynı isimli ölü peer'ı zaten tahliye ediyor; oda boşaldıysa
  // kurucu aynı ayarlarla yeni oda açar (yeni kod onRoomChange ile duyurulur).
  _scheduleReconnect(lastRoom) {
    this._cancelReconnect();
    this.reconnecting = true;
    this.onRoomChange?.({ ...this.status(), roomCode: lastRoom.code, reconnecting: true });
    const attempt = async () => {
      if (!this.reconnecting) return;
      const n = this._reconnectAttempt++;
      try {
        await this.connect(this._url);
        if (!this.reconnecting) return;
        if (lastRoom.mode === "join") {
          await this.joinRoom(lastRoom.code, lastRoom.name, this._url, lastRoom.skin);
        } else {
          try {
            await this.joinRoom(lastRoom.code, lastRoom.name, this._url, lastRoom.skin);
          } catch (joinErr) {
            if (!this.reconnecting) return;
            if (!/bulunamadı/.test(joinErr?.message ?? "")) throw joinErr;
            await this.createRoom(lastRoom.name, lastRoom.settings, this._url);
          }
        }
        this._cancelReconnect();
      } catch {
        if (!this.reconnecting) return;
        if (this._reconnectAttempt >= RECONNECT_DELAYS_MS.length + 3) {
          this._cancelReconnect();
          this._lastRoom = null;
          this.onRoomChange?.({ ...this.status(), disconnected: true });
          return;
        }
        const delay = RECONNECT_DELAYS_MS[Math.min(n, RECONNECT_DELAYS_MS.length - 1)];
        this._reconnectTimer = setTimeout(attempt, delay);
      }
    };
    this._reconnectTimer = setTimeout(attempt, RECONNECT_DELAYS_MS[0]);
  }

  async createRoom(rawName, settings, url) {
    const name = sanitizePlayerName(rawName);
    if (!name) throw new Error("Önce oyuncu adını gir.");
    if ([...name].length < 2) throw new Error("Oyuncu adı en az 2 karakter olmalı.");
    this._lastRoom = { mode: "create", code: null, name, skin: settings?.skin || "", settings };
    await this.connect(url);
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        cleanup();
        this.leave();
        reject(new Error("Oda sunucusu yanıt vermedi."));
      }, HANDSHAKE_TIMEOUT_MS);
      const onJoined = (st) => { cleanup(); resolve(st); };
      const onErr = (msg) => { cleanup(); if (!this.roomCode && this.ws) this.leave(); reject(new Error(msg)); };
      const cleanup = () => {
        clearTimeout(timer);
        this._joinResolve = null;
        this._joinReject = null;
      };
      this._joinResolve = onJoined;
      this._joinReject = onErr;
      this.ws.send(JSON.stringify({ type: "create", name, settings, skin: settings?.skin || "" }));
    });
  }

  async joinRoom(rawCode, rawName, url, skin = "") {
    const name = sanitizePlayerName(rawName);
    if (!name) throw new Error("Önce oyuncu adını gir.");
    if ([...name].length < 2) throw new Error("Oyuncu adı en az 2 karakter olmalı.");
    const code = sanitizeRoomCode(rawCode);
    if (code.length !== 4) throw new Error("4 haneli oda kodunu gir.");
    this._lastRoom = { mode: "join", code, name, skin };
    await this.connect(url);
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        cleanup();
        this.leave();
        reject(new Error("Oda sunucusu yanıt vermedi."));
      }, HANDSHAKE_TIMEOUT_MS);
      const onJoined = (st) => { cleanup(); resolve(st); };
      const onErr = (msg) => { cleanup(); if (!this.roomCode && this.ws) this.leave(); reject(new Error(msg)); };
      const cleanup = () => {
        clearTimeout(timer);
        this._joinResolve = null;
        this._joinReject = null;
      };
      this._joinResolve = onJoined;
      this._joinReject = onErr;
      this.ws.send(JSON.stringify({ type: "join", code, name, skin }));
    });
  }

  sendSkin(skinId) {
    if (this.roomCode && this.ws?.readyState === WebSocket.OPEN) {
      this.ws.send(JSON.stringify({ type: "skin", skin: String(skinId || "") }));
    }
  }

  requestSpawn(spots, region) {
    if (!this.roomCode || this.ws?.readyState !== WebSocket.OPEN) return Promise.reject(new Error("Oda bağlantısı kesildi."));
    this._cancelSpawn?.();
    const request = ++this.spawnRequest;
    return new Promise((resolve, reject) => {
      const finish = (spot, error) => {
        clearTimeout(timer);
        this._spawnResult = this._cancelSpawn = null;
        if (error) reject(new Error(error));
        else resolve(spot);
      };
      this._cancelSpawn = () => finish(null, "Başlangıç isteği iptal edildi.");
      const timer = setTimeout(() => finish(null, "Oda sunucusu yanıt vermedi."), 5000);
      this._spawnResult = msg => {
        if (msg.request === request) finish(msg.spot);
      };
      this.ws.send(JSON.stringify({ type: "spawn", code: this.roomCode, request, region, spots }));
    });
  }

  leave() {
    this._cancelConnect?.();
    this._cancelConnect = null;
    this._cancelReconnect();
    this._lastRoom = null;
    this._cancelSpawn?.();
    const joinReject = this._joinReject;
    this._joinResolve = this._joinReject = null;
    this._connectPromise = null;
    if (this.pingTimer) { clearInterval(this.pingTimer); this.pingTimer = null; }
    const ws = this.ws;
    this.ws = null;
    if (ws) {
      if (ws.readyState === WebSocket.OPEN) {
        try { ws.send(JSON.stringify({ type: "leave" })); } catch {}
      }
      try { ws.close(); } catch {}
    }
    this.connected = false;
    this.roomCode = null;
    this.selfId = 0;
    this.hostId = 0;
    this._clearPeerState();
    this.peersMeta.clear();
    joinReject?.("Odadan ayrıldın.");
    this.onRoomChange?.(this.status());
  }

  status() {
    return {
      connected: this.connected,
      roomCode: this.roomCode,
      selfId: this.selfId,
      hostId: this.hostId,
      isHost: this.roomCode != null && this.selfId === this.hostId,
      peerCount: this.peersMeta.size,
      rttMs: Math.round(this.rttMs),
      interpDelayMs: Math.round(this.interpDelayMs),
      jitterMs: +this._jitterMs.toFixed(1),
      reconnecting: this.reconnecting,
      peers: [...this.peersMeta.values()],
    };
  }

  sendPose(now, x, y, z, yaw, speed, brake, steer = 0, pitch = 0, roll = 0, color = [0.9, 0.9, 0.95], flags = 0) {
    if (!this.roomCode || this.ws?.readyState !== WebSocket.OPEN) return;
    // Tıkanık sokette 60 Hz ısrar etmek kuyruğu şişirir; eşiğin üstünde 30 Hz'e in.
    const congested = typeof this.ws.bufferedAmount === "number" && this.ws.bufferedAmount > SEND_CONGESTION_BYTES;
    const interval = congested ? SEND_INTERVAL_CONGESTED_MS : SEND_INTERVAL_MS;
    if (now - this.lastSendAt < interval) return;
    this.lastSendAt = now;
    const v = this._sendView;
    v.setUint8(0, 1);
    v.setUint16(1, this.selfId & 0xffff, true);
    v.setFloat32(3, x, true);
    v.setFloat32(7, y, true);
    v.setFloat32(11, z, true);
    v.setFloat32(15, yaw, true);
    v.setFloat32(19, speed, true);
    v.setFloat32(23, brake, true);
    v.setFloat32(27, steer, true);
    v.setFloat32(31, pitch, true);
    v.setFloat32(35, roll, true);
    v.setFloat32(39, color[0], true);
    v.setFloat32(43, color[1], true);
    v.setFloat32(47, color[2], true);
    v.setUint8(51, flags & 0xff);
    v.setUint32(52, now >>> 0, true); // gönderen saati (u32 ms, sarmalı)
    this._seq = (this._seq + 1) & 0xffff;
    v.setUint16(56, this._seq, true);
    this.ws.send(this._sendBuf);
  }

  // Returns packed Float32Array [x, y, z, yaw, speed, brake, steer, pitch, roll, r, g, b, flags, id] for Engine::set_remote_players
  sampleRemoteArray(now) {
    if (!this.roomCode || this.buffers.size === 0) return EMPTY_REMOTES;
    const renderTime = now - this.interpDelayMs;
    // Drop peers that stopped sending so silent drops vanish instead of freezing.
    for (const [id, buf] of this.buffers) {
      if (id !== this.selfId && buf.length > 0 && now - buf[buf.length - 1].t > STALE_TIMEOUT_MS) {
        this.buffers.delete(id);
        this.peerClocks.delete(id);
        this.corrections.delete(id);
      }
    }
    let count = 0;
    for (const [id, buf] of this.buffers) {
      if (id !== this.selfId && buf.length > 0) count++;
    }
    if (count === 0) return EMPTY_REMOTES;
    // Single fixed-size allocation per frame (no intermediate JS array).
    const out = new Float32Array(count * 14);
    let o = 0;
    for (const [id, buf] of this.buffers) {
      if (id === this.selfId || buf.length === 0) continue;
      const latest = buf[buf.length - 1];
      while (buf.length >= 2 && buf[1].t <= renderTime) buf.shift();
      let x, y, z, yaw, speed, brake, steer, pitch, roll, r, g, b, flags;
      if (buf.length >= 2 && buf[0].t <= renderTime && buf[1].t >= renderTime) {
        const a = buf[0], c = buf[1];
        const span = Math.max(1, c.t - a.t);
        const alpha = (renderTime - a.t) / span;
        const lerp = (u, w) => u + (w - u) * alpha;
        x = lerp(a.x, c.x);
        y = lerp(a.y, c.y);
        z = lerp(a.z, c.z);
        yaw = lerpAngle(a.yaw, c.yaw, alpha);
        speed = lerp(a.speed, c.speed);
        brake = lerp(a.brake, c.brake);
        steer = lerp(a.steer, c.steer);
        pitch = lerp(a.pitch, c.pitch);
        roll = lerp(a.roll, c.roll);
        r = c.r; g = c.g; b = c.b; flags = c.flags;
      } else if (buf.length >= 2 && renderTime < buf[0].t) {
        // Geçmiş yetersiz (yeni katılım/ışınlanma sonrası): öne atlamak yerine en eski örnekte bekle.
        const a = buf[0];
        x = a.x; y = a.y; z = a.z; yaw = a.yaw; speed = a.speed; brake = a.brake; steer = a.steer;
        pitch = a.pitch; roll = a.roll; r = a.r; g = a.g; b = a.b; flags = a.flags;
      } else {
        // Kısa kesintide ileri tahmin (max 500 ms). Paket native koordinatta: ileri = (+sin(yaw), +cos(yaw))
        // (dünya x'i render'da native x'in negatifidir; heading = atan2(f16, f18)).
        const dt = Math.min(0.5, Math.max(0, (renderTime - latest.t) / 1000));
        x = latest.x + Math.sin(latest.yaw) * latest.speed * dt;
        y = latest.y;
        z = latest.z + Math.cos(latest.yaw) * latest.speed * dt;
        yaw = latest.yaw;
        speed = latest.speed;
        brake = latest.brake;
        steer = latest.steer;
        pitch = latest.pitch;
        roll = latest.roll;
        r = latest.r; g = latest.g; b = latest.b; flags = latest.flags;
      }
      // Yeni paket sonrası ani sıçrama yerine ~100 ms yumuşak toparlanma:
      // alımda hesaplanan (tahmin - gerçek) farkı üstel sönümle ekle.
      const corr = this.corrections.get(id);
      if (corr) {
        const k = Math.exp(-(now - corr.t0) / 100);
        if (k < 0.02) this.corrections.delete(id);
        else { x += corr.dx * k; y += corr.dy * k; z += corr.dz * k; }
      }
      out[o++] = x; out[o++] = y; out[o++] = z; out[o++] = yaw;
      out[o++] = speed; out[o++] = brake; out[o++] = steer; out[o++] = pitch;
      out[o++] = roll; out[o++] = r; out[o++] = g; out[o++] = b;
      out[o++] = flags; out[o++] = id;
    }
    return out;
  }

  _handleMessage(data) {
    if (data instanceof ArrayBuffer) {
      if (data.byteLength !== PACKET_BYTES && data.byteLength !== PACKET_BYTES_V1) return;
      const v = new DataView(data);
      if (v.getUint8(0) !== 1) return;
      const id = v.getUint16(1, true);
      if (id === this.selfId) return;
      const isV2 = data.byteLength === PACKET_BYTES;
      const arrival = performance.now();
      let sampleT = arrival;
      if (isV2) {
        // Sıra no: yinelenen/eski paketi at (16 bit sarmal-güvenli).
        const seq = v.getUint16(56, true);
        const rawMs = v.getUint32(52, true);
        let clk = this.peerClocks.get(id);
        if (!clk) {
          clk = { lastRaw: rawMs, unwrapped: rawMs, lastSeq: (seq - 1) & 0xffff, offsetMs: 0, init: false, lastArrival: 0, lastUnwrapped: 0 };
          this.peerClocks.set(id, clk);
        }
        const seqFwd = (seq - clk.lastSeq) & 0xffff;
        if (seqFwd === 0) return; // yinelenen
        if (seqFwd > 0x8000) return; // eski/sıra dışı
        clk.lastSeq = seq;
        // u32 sarmalını aç.
        let dRaw = rawMs - clk.lastRaw;
        if (dRaw < -0x80000000) dRaw += 0x100000000;
        else if (dRaw > 0x80000000) dRaw -= 0x100000000;
        if (clk.init && dRaw >= 0 && dRaw < 60000) clk.unwrapped += dRaw;
        else if (!clk.init) clk.unwrapped = rawMs;
        clk.lastRaw = rawMs;
        // Gönderen saati -> alıcı saati: min-RTT/min-ofset süzgeci.
        // rawOfset = varış - gönderen; minimumu yol gecikmesindeki düşüşü,
        // yavaş sürüklenme payı rota/kilit değişimini izler.
        const rawOffset = arrival - clk.unwrapped;
        if (!clk.init) { clk.offsetMs = rawOffset; clk.init = true; }
        else if (rawOffset < clk.offsetMs) clk.offsetMs = rawOffset; // hızlı saldırı
        else clk.offsetMs += Math.min(0.05, (rawOffset - clk.offsetMs) * 0.002); // yavaş bırakma
        // Jitter (RFC 3550 tarzı): gönderim aralığı ile varış aralığı farkı.
        if (clk.lastArrival > 0) {
          const dSend = clk.unwrapped - clk.lastUnwrapped;
          const dArr = arrival - clk.lastArrival;
          if (dSend >= 0 && dSend < 1000 && dArr >= 0 && dArr < 1000) {
            const dev = Math.abs(dArr - dSend);
            this._jitterMs += (dev - this._jitterMs) / 16;
          }
        }
        clk.lastArrival = arrival;
        clk.lastUnwrapped = clk.unwrapped;
        sampleT = clk.unwrapped + clk.offsetMs;
        // Uyarlanabilir enterpolasyon gecikmesi: 30..120 ms, yavaş artar yavaş düşer.
        const target = Math.min(INTERP_DELAY_MAX_MS, Math.max(INTERP_DELAY_MIN_MS, 25 + this._jitterMs * 3));
        if (target > this.interpDelayMs) this.interpDelayMs = Math.min(target, this.interpDelayMs + 1.0);
        else this.interpDelayMs = Math.max(target, this.interpDelayMs - 0.15);
      }
      const sample = {
        t: sampleT,
        x: v.getFloat32(3, true),
        y: v.getFloat32(7, true),
        z: v.getFloat32(11, true),
        yaw: v.getFloat32(15, true),
        speed: v.getFloat32(19, true),
        brake: v.getFloat32(23, true),
        steer: v.getFloat32(27, true),
        pitch: v.getFloat32(31, true),
        roll: v.getFloat32(35, true),
        r: v.getFloat32(39, true),
        g: v.getFloat32(43, true),
        b: v.getFloat32(47, true),
        flags: v.getUint8(51),
      };
      let buf = this.buffers.get(id);
      if (!buf) { buf = []; this.buffers.set(id, buf); }
      // Respawn/ışınlanma: eski izleri at, yumuşatma yerine anında atla.
      const prev = buf[buf.length - 1];
      if (prev) {
        const dx = sample.x - prev.x, dy = sample.y - prev.y, dz = sample.z - prev.z;
        if (dx * dx + dz * dz > TELEPORT_DIST_SQ || Math.abs(dy) > TELEPORT_DY) {
          buf.length = 0;
          this.corrections.delete(id);
        }
      }
      const tail = buf[buf.length - 1];
      if (isV2) {
        // Gönderen saati tekdüzeliği: sıra dışı varışı tekdüzeleştir, geriye gitmeyi engelle.
        if (tail && sample.t <= tail.t) sample.t = tail.t + 0.5;
        // Toplu gelen paketler gönderen aralığıyla dizildiği için ek yaymaya gerek yok.
        // Ölçülen aralık uçuksa (yol değişimi) zaman çizgisini varışa yaklaştır.
        if (tail && tail.t > 0 && Math.abs(sample.t - tail.t - SEND_INTERVAL_MS) > 150) {
          sample.t = tail.t + SEND_INTERVAL_MS + (sample.t - tail.t - SEND_INTERVAL_MS) * 0.15;
          if (sample.t <= tail.t) sample.t = tail.t + 0.5;
        }
        // Dead-reckoning uzlaşması: örnekleme anı son örneği çoktan geçtiyse
        // (tahminle gidiyorduk), (tahmin - gerçek) farkını ~100 ms'de sönümlenecek
        // düzeltme olarak sakla; ani sıçrama olmaz.
        if (tail) {
          const rt = arrival - this.interpDelayMs;
          if (rt >= sample.t - 5 && sample.t > tail.t) {
            const dt = (sample.t - tail.t) / 1000;
            if (dt > 0.02 && dt < 1.0) {
              const px = tail.x + Math.sin(tail.yaw) * tail.speed * dt;
              const pz = tail.z + Math.cos(tail.yaw) * tail.speed * dt;
              const cx = px - sample.x, cz = pz - sample.z;
              if (Math.abs(cx) + Math.abs(cz) > 0.05 && Math.abs(cx) + Math.abs(cz) < 12) {
                this.corrections.set(id, { dx: cx, dy: 0, dz: cz, t0: arrival });
              }
            }
          }
        }
      } else if (tail && buf.length) {
        // v1 eski istemci: varış zamanını nominal aralığa yavaşça yaklaştır.
        const nominal = tail.t + 33;
        sample.t = Math.abs(arrival - nominal) > 150 ? arrival : nominal + (arrival - nominal) * 0.15;
        if (sample.t <= tail.t) sample.t = tail.t + 1;
      }
      buf.push(sample);
      if (buf.length > 24) buf.shift();
      return;
    }
    let msg;
    try { msg = JSON.parse(data); } catch { return; }
    if (msg.type === "spawn_result") { this._spawnResult?.(msg); return; }
    if (msg.type === "pong") {
      this.rttMs = performance.now() - msg.t;
      this.onRoomChange?.(this.status());
    } else if (msg.type === "joined") {
      this.roomCode = msg.code;
      this.selfId = msg.id;
      this.hostId = msg.hostId;
      if (this._lastRoom) this._lastRoom.code = msg.code;
      this._clearPeerState();
      this.peersMeta.clear();
      for (const p of msg.peers || []) this.peersMeta.set(p.id, p);
      const st = { ...this.status(), settings: msg.settings };
      this._joinResolve?.(st);
      this.onRoomChange?.(st);
    } else if (msg.type === "peer_joined") {
      this.peersMeta.clear();
      for (const p of msg.peers || []) this.peersMeta.set(p.id, p);
      this.onRoomChange?.(this.status());
    } else if (msg.type === "peer_left") {
      this.hostId = msg.hostId;
      this.buffers.delete(msg.id);
      this.peerClocks.delete(msg.id);
      this.corrections.delete(msg.id);
      this.peersMeta.clear();
      for (const p of msg.peers || []) this.peersMeta.set(p.id, p);
      this.onRoomChange?.(this.status());
    } else if (msg.type === "peer_skin") {
      this.peersMeta.clear();
      for (const p of msg.peers || []) this.peersMeta.set(p.id, p);
      this.onRoomChange?.(this.status());
    } else if (msg.type === "error") {
      this._joinReject?.(msg.message);
      this.onError?.(msg.message);
    }
  }
}
