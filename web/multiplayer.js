// Multiplayer WebSocket client + 65 ms smooth interpolation buffer.
// Binary state packet (52 bytes):
// [0] u8 type=1 | [1..3) u16 peerId | [3..7) f32 x | [7..11) f32 y | [11..15) f32 z
// [15..19) f32 yaw | [19..23) f32 speed | [23..27) f32 brake | [27..31) f32 steer
// [31..35) f32 pitch | [35..39) f32 roll | [39..43) f32 r | [43..47) f32 g
// [47..51) f32 b | [51] u8 flags  (total 52 bytes)

const INTERP_DELAY_MS = 65;
const STALE_TIMEOUT_MS = 3000;
const SEND_INTERVAL_MS = 33; // 30 Hz
const PACKET_BYTES = 52;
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
    this.lastSendAt = 0;
    this.pingTimer = null;
    this.onRoomChange = null;
    this.spawnRequest = 0;
    this.onError = null;
    this._sendBuf = new ArrayBuffer(PACKET_BYTES);
    this._sendView = new DataView(this._sendBuf);
    this._connectPromise = null;
    this._url = null;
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
          this._connectPromise = null;
          this.ws = null;
          this._joinReject?.("Oda bağlantısı kesildi.");
          this.connected = false;
          this._cancelSpawn?.();
          this.roomCode = null;
          this.selfId = 0;
          this.hostId = 0;
          if (this.pingTimer) { clearInterval(this.pingTimer); this.pingTimer = null; }
          this.buffers.clear();
          this.peersMeta.clear();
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

  async createRoom(rawName, settings, url) {
    const name = sanitizePlayerName(rawName);
    if (!name) throw new Error("Önce oyuncu adını gir.");
    if ([...name].length < 2) throw new Error("Oyuncu adı en az 2 karakter olmalı.");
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
    this.buffers.clear();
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
      peers: [...this.peersMeta.values()],
    };
  }

  sendPose(now, x, y, z, yaw, speed, brake, steer = 0, pitch = 0, roll = 0, color = [0.9, 0.9, 0.95], flags = 0) {
    if (!this.roomCode || this.ws?.readyState !== WebSocket.OPEN) return;
    if (now - this.lastSendAt < SEND_INTERVAL_MS) return;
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
    this.ws.send(this._sendBuf);
  }

  // Returns packed Float32Array [x, y, z, yaw, speed, brake, steer, pitch, roll, r, g, b, flags, id] for Engine::set_remote_players
  sampleRemoteArray(now) {
    if (!this.roomCode || this.buffers.size === 0) return EMPTY_REMOTES;
    const renderTime = now - INTERP_DELAY_MS;
    // Drop peers that stopped sending so silent drops vanish instead of freezing.
    for (const [id, buf] of this.buffers) {
      if (id !== this.selfId && buf.length > 0 && now - buf[buf.length - 1].t > STALE_TIMEOUT_MS) {
        this.buffers.delete(id);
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
        // Slight dead-reckoning (max 200 ms). Paket native koordinatta: ileri = (+sin(yaw), +cos(yaw))
        // (dünya x'i render'da native x'in negatifidir; heading = atan2(f16, f18)).
        const dt = Math.min(0.2, Math.max(0, (renderTime - latest.t) / 1000));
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
      out[o++] = x; out[o++] = y; out[o++] = z; out[o++] = yaw;
      out[o++] = speed; out[o++] = brake; out[o++] = steer; out[o++] = pitch;
      out[o++] = roll; out[o++] = r; out[o++] = g; out[o++] = b;
      out[o++] = flags; out[o++] = id;
    }
    return out;
  }

  _handleMessage(data) {
    if (data instanceof ArrayBuffer) {
      if (data.byteLength < PACKET_BYTES) return;
      const v = new DataView(data);
      if (v.getUint8(0) !== 1) return;
      const id = v.getUint16(1, true);
      if (id === this.selfId) return;
      const sample = {
        t: performance.now(),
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
        if (dx * dx + dz * dz > TELEPORT_DIST_SQ || Math.abs(dy) > TELEPORT_DY) buf.length = 0;
      }
      // Varış zamanı jitter'lı (TCP birleştirme, kare takılması): bir paketin zaman damgasını
      // önceki damgadan nominal gönderim aralığı kadar sonraya koy, varışa yalnız yavaşça yaklaştır.
      // Böylece toplu gelen paketler aynı ana yığılıp konum sıçraması üretmez.
      if (prev && buf.length) {
        const nominal = prev.t + SEND_INTERVAL_MS;
        const arrival = sample.t;
        sample.t = Math.abs(arrival - nominal) > 150 ? arrival : nominal + (arrival - nominal) * 0.15;
        if (sample.t <= prev.t) sample.t = prev.t + 1;
      }
      buf.push(sample);
      if (buf.length > 16) buf.shift();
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
      this.peersMeta.clear();
      for (const p of msg.peers || []) this.peersMeta.set(p.id, p);
      this.buffers.clear();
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
