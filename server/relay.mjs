// Lightweight zero-dependency WebSocket room relay for Shutoko Nightdrive multiplayer.
// Supports room creation/joining, room settings sync (spawn/time/weather/traffic),
// and low-overhead binary state broadcast (up to 60 Hz).
import http from "node:http";
import crypto from "node:crypto";

const PORT = Number(process.env.PORT || process.env.RELAY_PORT || 8782);
const HOST = process.env.RELAY_HOST || (process.env.PORT ? "0.0.0.0" : "127.0.0.1");
const MAX_ROOM_PLAYERS = 12;
const MAX_ROOMS = 200;
const MAX_CONNECTIONS_PER_IP = 16;
const MAX_FRAME_BYTES = 65536;
const PEER_IDLE_TIMEOUT_MS = 30000;
const ALLOWED_ORIGINS = new Set([
  "https://assettokavsa.vercel.app",
  "http://127.0.0.1:8780",
  "http://localhost:8780",
  "http://127.0.0.1:8781",
  "http://localhost:8781",
  "http://127.0.0.1:8783",
  "http://localhost:8783",
  ...(process.env.ALLOWED_ORIGINS ? process.env.ALLOWED_ORIGINS.split(",").map((s) => s.trim()).filter(Boolean) : []),
]);

const rooms = new Map(); // code -> { code, hostId, settings, peers: Map<id, Peer> }
const allPeers = new Set();
const ipCounts = new Map();
let nextPeerId = 1;

function cleanColor(raw, fallback) {
  if (!Array.isArray(raw) || raw.length !== 3) return fallback;
  const out = raw.map(Number);
  return out.every((v) => Number.isFinite(v) && v >= 0 && v <= 1) ? out : fallback;
}

export function cleanPlayerName(raw) {
  const cleaned = String(raw ?? "")
    .replace(/[\u0000-\u001f\u007f-\u009f]/g, "")
    .replace(/\s+/g, " ")
    .trim();
  return [...cleaned].slice(0, 16).join("");
}

function randomCode() {
  const chars = "ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
  let code = "";
  for (let i = 0; i < 4; i++) code += chars[Math.floor(Math.random() * chars.length)];
  return rooms.has(code) ? randomCode() : code;
}

function encodeFrame(opcode, payloadBuf) {
  const len = payloadBuf.length;
  let header;
  if (len < 126) {
    header = Buffer.allocUnsafe(2);
    header[0] = 0x80 | opcode;
    header[1] = len;
  } else if (len < 65536) {
    header = Buffer.allocUnsafe(4);
    header[0] = 0x80 | opcode;
    header[1] = 126;
    header.writeUInt16BE(len, 2);
  } else {
    header = Buffer.allocUnsafe(10);
    header[0] = 0x80 | opcode;
    header[1] = 127;
    header.writeBigUInt64BE(BigInt(len), 2);
  }
  return Buffer.concat([header, payloadBuf]);
}

function sendJson(peer, obj) {
  if (peer.closed || peer.socket.destroyed) return;
  peer.socket.write(encodeFrame(0x1, Buffer.from(JSON.stringify(obj), "utf8")));
}

function sendBinary(peer, buf) {
  if (peer.closed || peer.socket.destroyed) return;
  peer.socket.write(encodeFrame(0x2, buf));
}

function broadcastRoomJson(room, obj, exceptId = null) {
  const frame = encodeFrame(0x1, Buffer.from(JSON.stringify(obj), "utf8"));
  for (const [id, p] of room.peers) {
    if (id !== exceptId && !p.closed && !p.socket.destroyed) p.socket.write(frame);
  }
}

// Yavaş/tıkanık bir alıcıda poz paketleri kuyrukta birikip toplu gelir (araç ışınlanır).
// Gönderme tamponu bu eşiği aşarsa eski poz atılır; bir sonraki paket zaten daha günceldir.
const MAX_POSE_BACKLOG_BYTES = 4096;
function broadcastRoomBinary(room, buf, exceptId) {
  const frame = encodeFrame(0x2, buf);
  for (const [id, p] of room.peers) {
    if (id === exceptId || p.closed || p.socket.destroyed) continue;
    if (p.socket.writableLength > MAX_POSE_BACKLOG_BYTES) continue;
    p.socket.write(frame);
  }
}

function sanitizeRoomSettings(raw, prev = null, isCreate = false) {
  return {
    spawn: isCreate
      ? (typeof raw?.spawn === "string" && raw.spawn ? raw.spawn.slice(0, 64) : "shibaura_pa")
      : prev.spawn,
    timeOfDay: Number.isFinite(raw?.timeOfDay)
      ? Math.max(0, Math.min(1439, Math.round(raw.timeOfDay)))
      : (prev ? prev.timeOfDay : 1300),
    weather: typeof raw?.weather === "string" && raw.weather
      ? raw.weather.slice(0, 32)
      : (prev ? prev.weather : "BrokenClouds"),
    traffic: typeof raw?.traffic === "boolean" ? raw.traffic : (prev ? prev.traffic : true),
    trafficDensity: ["low", "normal", "high"].includes(raw?.trafficDensity)
      ? raw.trafficDensity
      : (prev ? prev.trafficDensity : "normal"),
    playerCollision: typeof raw?.playerCollision === "boolean"
      ? raw.playerCollision
      : (prev ? prev.playerCollision : true),
    trafficCollision: typeof raw?.trafficCollision === "boolean"
      ? raw.trafficCollision
      : (prev ? prev.trafficCollision : true),
  };
}

function roomRoster(room) {
  return [...room.peers.values()].map((p) => ({ id: p.id, name: p.name, color: p.color, skin: p.skin }));
}

function leaveRoom(peer) {
  if (!peer.roomCode) return;
  const room = rooms.get(peer.roomCode);
  peer.roomCode = null;
  peer.spot = peer.position = null;
  peer.reservations.clear();
  if (!room) return;
  room.peers.delete(peer.id);
  if (room.peers.size === 0) {
    rooms.delete(room.code);
    return;
  }
  if (room.hostId === peer.id) {
    room.hostId = room.peers.keys().next().value;
  }
  broadcastRoomJson(room, { type: "peer_left", id: peer.id, hostId: room.hostId, peers: roomRoster(room), settings: room.settings });
}

function handleMessage(peer, opcode, payload) {
  if (opcode === 0x8) {
    peer.closed = true;
    peer.socket.end();
    return;
  }
  if (opcode === 0x9) {
    if (!peer.closed && !peer.socket.destroyed) peer.socket.write(encodeFrame(0xA, payload));
    return;
  }
  if (opcode === 0x2) {
    // Binary state frame (62-byte v3, 58-byte v2 with sender clock + seq, or 52-byte v1):
    // stamp peer.id into bytes [1..3) and relay to room.
    // Binary traffic snapshot (type 3, host -> guests) and hit impulse (type 4, guest -> host)
    // are handled below before the pose path.
    if (!peer.roomCode || payload.length < 1) return;
    const room = rooms.get(peer.roomCode);
    if (!room) return;
    const frameType = payload[0];
    if (frameType === 3) {
      if (peer.id !== room.hostId) return;
      if (payload.length < 8) return;
      const n = payload[1];
      if (n > 32) return;
      if (payload.length !== 8 + n * 32) return;
      for (let i = 0; i < n; i++) {
        const o = 8 + i * 32;
        const slot = payload[o];
        if (slot >= 53) return;
        const x = payload.readFloatLE(o + 8);
        const y = payload.readFloatLE(o + 12);
        const z = payload.readFloatLE(o + 16);
        const yaw = payload.readFloatLE(o + 20);
        if (!Number.isFinite(x) || !Number.isFinite(y) || !Number.isFinite(z) || !Number.isFinite(yaw)) return;
        if (Math.abs(x) >= 1e6 || Math.abs(y) >= 1e6 || Math.abs(z) >= 1e6) return;
      }
      const now = Date.now();
      if (peer.lastTrafficMs != null && now - peer.lastTrafficMs < 30) return;
      peer.lastTrafficMs = now;
      const frame = encodeFrame(0x2, payload);
      for (const [id, p] of room.peers) {
        if (id === peer.id || p.closed || p.socket.destroyed) continue;
        if (p.socket.writableLength > 8192) continue;
        p.socket.write(frame);
      }
      return;
    }
    if (frameType === 4) {
      if (peer.id === room.hostId) return;
      if (peer.spot == null) return;
      if (!room.settings.traffic || !room.settings.trafficCollision) return;
      if (payload.length !== 24) return;
      const slot = payload[1];
      if (slot >= 53) return;
      const closing = payload.readFloatLE(4);
      const hitX = payload.readFloatLE(8);
      const hitY = payload.readFloatLE(12);
      const hitZ = payload.readFloatLE(16);
      if (!Number.isFinite(closing) || !Number.isFinite(hitX) || !Number.isFinite(hitY) || !Number.isFinite(hitZ)) return;
      if (Math.abs(hitX) >= 1e6 || Math.abs(hitY) >= 1e6 || Math.abs(hitZ) >= 1e6) return;
      const now = Date.now();
      if (peer.hitTokens == null) {
        peer.hitTokens = 16;
        peer.hitTs = now;
      } else {
        const elapsed = Math.max(0, (now - peer.hitTs) / 1000);
        peer.hitTokens = Math.min(16, peer.hitTokens + elapsed * 12);
        peer.hitTs = now;
      }
      if (peer.hitTokens < 1) return;
      peer.hitTokens -= 1;
      const out = Buffer.from(payload);
      out.writeFloatLE(Math.max(0, Math.min(45, closing)), 4);
      const host = room.peers.get(room.hostId);
      if (!host || host.closed || host.socket.destroyed) return;
      if (host.socket.writableLength > 8192) return;
      host.socket.write(encodeFrame(0x2, out));
      return;
    }
    if (payload.length !== 52 && payload.length !== 58 && payload.length !== 62) return;
    if (!peer.spot || payload[0] !== 1) return;
    const position = [3, 7, 11].map(offset => payload.readFloatLE(offset));
    if (!position.every((v) => Number.isFinite(v) && Math.abs(v) < 1e6)) return;
    if (![15, 19, 23, 27, 31, 35, 39, 43, 47].every((offset) => Number.isFinite(payload.readFloatLE(offset)))) return;
    peer.position = position;
    const out = Buffer.from(payload);
    out.writeUInt16LE(peer.id & 0xffff, 1);
    broadcastRoomBinary(room, out, peer.id);
    return;
  }
  if (opcode !== 0x1) return;
  let msg;
  try {
    msg = JSON.parse(payload.toString("utf8"));
  } catch {
    return;
  }
  if (msg.type === "ping") {
    sendJson(peer, { type: "pong", t: msg.t });
    return;
  }
  if (msg.type === "spawn") {
    const room = rooms.get(peer.roomCode);
    if (!room || msg.code !== room.code || !Array.isArray(msg.spots)) return;
    // Reservations belong to the connection, not roster order or host role.
    // An occupied reset point must never silently turn into another slot.
    const region = msg.region ?? room.settings.spawn;
    if (typeof region !== "string" || region.length > 64) return;
    const reserved = peer.reservations.get(region);
    const candidates = reserved ? [reserved] : msg.spots.slice(0, 25);
    const others = [...room.peers.values()].filter(p => p !== peer);
    const blocked = (a, b) => b && Math.hypot(a[0] - b[0], a[2] - b[2]) < 6;
    const spot = candidates.find(a => Array.isArray(a) && a.length === 3 && a.every(Number.isFinite)
      && !others.some(p => blocked(a, p.position) || [...p.reservations.values()].some(b => blocked(a, b))));
    if (spot) {
      peer.spot = spot;
      if (peer.reservations.size < 16) peer.reservations.set(region, spot);
    }
    sendJson(peer, { type: "spawn_result", request: msg.request, spot: spot ?? null });
    return;
  }
  if (msg.type === "create") {
    const name = cleanPlayerName(msg.name);
    if ([...name].length < 2) {
      sendJson(peer, { type: "error", message: "Oyuncu adı en az 2 karakter olmalı." });
      return;
    }
    if (rooms.size >= MAX_ROOMS && !peer.roomCode) {
      sendJson(peer, { type: "error", message: "Sunucu oda kapasitesi dolu." });
      return;
    }
    leaveRoom(peer);
    const code = randomCode();
    peer.name = name;
    peer.color = cleanColor(msg.color, [0.9, 0.9, 0.95]);
    peer.skin = typeof msg.skin === "string" ? msg.skin.slice(0, 48) : "";
    const room = {
      code,
      hostId: peer.id,
      settings: sanitizeRoomSettings(msg.settings, null, true),
      peers: new Map([[peer.id, peer]]),
    };
    rooms.set(code, room);
    peer.roomCode = code;
    sendJson(peer, { type: "joined", code, id: peer.id, hostId: room.hostId, settings: room.settings, peers: roomRoster(room) });
    return;
  }
  if (msg.type === "join") {
    const name = cleanPlayerName(msg.name);
    if ([...name].length < 2) {
      sendJson(peer, { type: "error", message: "Oyuncu adı en az 2 karakter olmalı." });
      return;
    }
    const code = String(msg.code || "").trim().toUpperCase();
    if (!/^[A-Z0-9]{4}$/.test(code)) {
      sendJson(peer, { type: "error", message: "4 haneli oda kodunu gir." });
      return;
    }
    const room = rooms.get(code);
    if (!room) {
      sendJson(peer, { type: "error", message: `Oda bulunamadı: ${code}` });
      return;
    }
    if (room.peers.size >= MAX_ROOM_PLAYERS) {
      sendJson(peer, { type: "error", message: "Oda dolu (maks. 12 oyuncu)" });
      return;
    }
    const lowerName = name.toLocaleLowerCase("tr-TR");
    for (const existing of [...room.peers.values()]) {
      if (existing.id !== peer.id && existing.name.toLocaleLowerCase("tr-TR") === lowerName) {
        // Unclean disconnect + fast rejoin: evict the stale half-open entry
        // instead of rejecting the reconnect. Live peers keep name protection.
        const stale = existing.closed || existing.socket.destroyed || Date.now() - existing.lastSeen > 10000;
        if (!stale) {
          sendJson(peer, { type: "error", message: `Bu odada "${name}" adında bir oyuncu zaten var.` });
          return;
        }
        if (room.hostId === existing.id) room.hostId = peer.id;
        room.peers.delete(existing.id);
        existing.roomCode = null;
        try { existing.socket.destroy(); } catch {}
        broadcastRoomJson(room, { type: "peer_left", id: existing.id, hostId: room.hostId, peers: roomRoster(room) });
      }
    }
    leaveRoom(peer);
    peer.name = name;
    peer.color = cleanColor(msg.color, [0.85, 0.88, 0.95]);
    peer.skin = typeof msg.skin === "string" ? msg.skin.slice(0, 48) : "";
    room.peers.set(peer.id, peer);
    peer.roomCode = code;
    sendJson(peer, { type: "joined", code, id: peer.id, hostId: room.hostId, settings: room.settings, peers: roomRoster(room) });
    broadcastRoomJson(room, { type: "peer_joined", peer: { id: peer.id, name: peer.name, color: peer.color, skin: peer.skin }, peers: roomRoster(room) }, peer.id);
    return;
  }
  if (msg.type === "skin") {
    peer.skin = String(msg.skin || "").slice(0, 48);
    const room = rooms.get(peer.roomCode);
    if (!room) return;
    broadcastRoomJson(room, { type: "peer_skin", id: peer.id, skin: peer.skin, peers: roomRoster(room) }, peer.id);
    return;
  }
  if (msg.type === "room_settings") {
    const room = rooms.get(peer.roomCode);
    if (!room || peer.id !== room.hostId) {
      sendJson(peer, { type: "error", message: "Yalnız oda sahibi oda ayarlarını değiştirebilir." });
      return;
    }
    room.settings = sanitizeRoomSettings(msg.settings, room.settings, false);
    broadcastRoomJson(room, { type: "room_settings", hostId: room.hostId, settings: room.settings });
    return;
  }
  if (msg.type === "leave") {
    leaveRoom(peer);
    sendJson(peer, { type: "left" });
  }
}

const server = http.createServer((req, res) => {
  res.writeHead(200, { "content-type": "application/json", "x-content-type-options": "nosniff" });
  res.end(JSON.stringify({ ok: true, rooms: rooms.size }));
});

server.on("upgrade", (req, socket) => {
  const key = req.headers["sec-websocket-key"];
  const origin = req.headers.origin;
  const ip = String(req.headers["x-forwarded-for"] || socket.remoteAddress || "unknown").split(",")[0].trim();
  const isLoopback = ip === "127.0.0.1" || ip === "::1" || ip === "::ffff:127.0.0.1";
  if (!key || (origin ? !ALLOWED_ORIGINS.has(origin) : !isLoopback)) {
    socket.write("HTTP/1.1 403 Forbidden\r\n\r\n");
    socket.destroy();
    return;
  }
  const activeForIp = ipCounts.get(ip) || 0;
  if (activeForIp >= MAX_CONNECTIONS_PER_IP) {
    socket.write("HTTP/1.1 429 Too Many Requests\r\n\r\n");
    socket.destroy();
    return;
  }
  ipCounts.set(ip, activeForIp + 1);
  // Poz paketleri Nagle gecikmesine takılmasın; ölü bağlantıyı TCP seviyesinde de fark et.
  socket.setNoDelay(true);
  socket.setKeepAlive(true, 15000);
  const accept = crypto.createHash("sha1").update(`${key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11`).digest("base64");
  socket.write(
    "HTTP/1.1 101 Switching Protocols\r\n" +
    "Upgrade: websocket\r\n" +
    "Connection: Upgrade\r\n" +
    `Sec-WebSocket-Accept: ${accept}\r\n\r\n`
  );

  const peer = { id: nextPeerId++, ip, reservations: new Map(), socket, name: "", color: [0.9, 0.9, 0.95], roomCode: null, closed: false, lastSeen: Date.now() };
  allPeers.add(peer);
  let buf = Buffer.alloc(0);

  socket.on("data", (chunk) => {
    peer.lastSeen = Date.now();
    if (buf.length + chunk.length > MAX_FRAME_BYTES * 2) {
      socket.destroy();
      return;
    }
    buf = Buffer.concat([buf, chunk]);
    while (buf.length >= 2) {
      const b0 = buf[0];
      const b1 = buf[1];
      const opcode = b0 & 0x0f;
      const masked = (b1 & 0x80) !== 0;
      if (!masked) {
        socket.destroy();
        return;
      }
      let len = b1 & 0x7f;
      let offset = 2;
      if (len === 126) {
        if (buf.length < 4) return;
        len = buf.readUInt16BE(2);
        offset = 4;
      } else if (len === 127) {
        if (buf.length < 10) return;
        len = Number(buf.readBigUInt64BE(2));
        offset = 10;
      }
      if (len > MAX_FRAME_BYTES) {
        socket.destroy();
        return;
      }
      const need = offset + 4 + len;
      if (buf.length < need) return;
      const mask = buf.subarray(offset, offset + 4);
      const payload = Buffer.allocUnsafe(len);
      for (let i = 0; i < len; i++) payload[i] = buf[offset + 4 + i] ^ mask[i & 3];
      buf = buf.subarray(need);
      handleMessage(peer, opcode, payload);
    }
  });

  let cleaned = false;
  const cleanup = () => {
    if (cleaned) return;
    cleaned = true;
    peer.closed = true;
    allPeers.delete(peer);
    const left = (ipCounts.get(ip) || 1) - 1;
    if (left <= 0) ipCounts.delete(ip);
    else ipCounts.set(ip, left);
    leaveRoom(peer);
  };
  peer.cleanup = cleanup;
  socket.on("close", cleanup);
  socket.on("error", cleanup);
});

setInterval(() => {
  const cutoff = Date.now() - PEER_IDLE_TIMEOUT_MS;
  for (const peer of allPeers) {
    if (peer.lastSeen < cutoff) {
      peer.cleanup();
      try { peer.socket.destroy(); } catch {}
    }
  }
}, 10000).unref();

server.listen(PORT, HOST, () => {
  console.log(`[shutoko-relay] ws://${HOST}:${PORT}`);
});
