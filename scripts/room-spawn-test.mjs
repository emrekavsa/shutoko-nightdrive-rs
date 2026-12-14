// Run with Node 22+ against the local relay. No game assets required.
import assert from "node:assert/strict";
import { MultiplayerClient } from "../web/multiplayer.js";
import { roomSpots } from "../web/room-spawn.js";

const origin = { position: [0, 0, 0], heading: 0 };
const floor = { world_ray(x, y, z, dx, dy, dz, length) {
  if (dy === -1 && dx === 0 && dz === 0 && y >= 0 && y <= length && z >= -3) return y;
  return Infinity;
} };
const spots = roomSpots(floor, origin);
assert.ok(spots.length > 1 && spots.every(p => p[2] >= 0));
assert.deepEqual(roomSpots({ world_ray: () => Infinity }, origin), []);
const url = process.env.ROOM_TEST_URL ?? "ws://127.0.0.1:8782";
const baseRooms = (await fetch(url.replace(/^ws/, "http")).then((r) => r.json())).rooms;
const host = new MultiplayerClient(), guest = new MultiplayerClient();
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function tapJson(ws) {
  const arr = [];
  ws.addEventListener("message", (ev) => {
    if (typeof ev.data === "string") {
      try { arr.push(JSON.parse(ev.data)); } catch {}
    }
  });
  return arr;
}
function tapBinary(ws) {
  const arr = [];
  ws.addEventListener("message", (ev) => {
    const d = ev.data;
    if (d instanceof ArrayBuffer) arr.push(Buffer.from(d));
    else if (ArrayBuffer.isView(d)) arr.push(Buffer.from(d.buffer, d.byteOffset, d.byteLength));
    else if (d && typeof d.arrayBuffer === "function") {
      d.arrayBuffer().then((ab) => arr.push(Buffer.from(ab))).catch(() => {});
    }
  });
  return arr;
}
async function waitUntil(fn, timeout = 1500) {
  const t0 = Date.now();
  while (Date.now() - t0 < timeout) {
    if (fn()) return true;
    await sleep(20);
  }
  return !!fn();
}
function buildTrafficSnapshot(cars, seq = 1, senderMs = 1234) {
  const buf = Buffer.alloc(8 + cars.length * 32);
  buf[0] = 3;
  buf[1] = cars.length;
  buf.writeUInt16LE(seq, 2);
  buf.writeUInt32LE(senderMs, 4);
  cars.forEach((c, i) => {
    const o = 8 + i * 32;
    buf[o] = c.slot;
    buf[o + 1] = c.modelIdx;
    buf[o + 2] = c.r; buf[o + 3] = c.g; buf[o + 4] = c.b;
    buf[o + 5] = c.flags;
    buf.writeUInt16LE(c.spawnGen, o + 6);
    buf.writeFloatLE(c.x, o + 8);
    buf.writeFloatLE(c.y, o + 12);
    buf.writeFloatLE(c.z, o + 16);
    buf.writeFloatLE(c.yaw, o + 20);
    buf.writeInt16LE(c.pitchQ, o + 24);
    buf.writeInt16LE(c.rollQ, o + 26);
    buf.writeInt16LE(c.vxCms, o + 28);
    buf.writeInt16LE(c.vzCms, o + 30);
  });
  return buf;
}
const demoCar = {
  slot: 5, modelIdx: 7, r: 255, g: 10, b: 20, flags: 3, spawnGen: 9,
  x: 100.5, y: 2.25, z: -40.75, yaw: 1.2, pitchQ: 100, rollQ: -200, vxCms: 1500, vzCms: -800,
};
function buildHit(slot, spawnGen, closing, hitX, hitY, hitZ, nxQ = 1000, nzQ = -1000) {
  const buf = Buffer.alloc(24);
  buf[0] = 4;
  buf[1] = slot;
  buf.writeUInt16LE(spawnGen, 2);
  buf.writeFloatLE(closing, 4);
  buf.writeFloatLE(hitX, 8);
  buf.writeFloatLE(hitY, 12);
  buf.writeFloatLE(hitZ, 16);
  buf.writeInt16LE(nxQ, 20);
  buf.writeInt16LE(nzQ, 22);
  return buf;
}

try {
  // Empty/short names and invalid room codes are rejected before or at room entry.
  await assert.rejects(() => host.createRoom("", { spawn: "shibaura_pa" }, url), /oyuncu ad/i);
  await assert.rejects(() => host.createRoom("   ", { spawn: "shibaura_pa" }, url), /oyuncu ad/i);
  await assert.rejects(() => host.createRoom("E", { spawn: "shibaura_pa" }, url), /en az 2/i);
  await assert.rejects(() => guest.joinRoom("", "guest", url), /4 haneli/i);
  await assert.rejects(() => guest.joinRoom("AB", "guest", url), /4 haneli/i);

  const room = await host.createRoom("host", { spawn: "shibaura_pa", volume: 0, fps: 60, traffic: true }, url);
  // Duplicate player name in the same room (case-insensitive) is rejected by relay.
  const dup = new MultiplayerClient();
  await assert.rejects(() => dup.joinRoom(room.roomCode, "HOST", url), /zaten var/i);
  assert.equal(dup.connected, false);
  const joined = await guest.joinRoom(room.roomCode, "guest", url);
  const defaultSettings = {
    spawn: "shibaura_pa", timeOfDay: 1300, weather: "BrokenClouds",
    traffic: true, trafficDensity: "normal", playerCollision: true, trafficCollision: true,
  };
  assert.deepEqual(joined.settings, defaultSettings);
  // Explicit traffic:false must still be honored on create.
  const noTraffic = new MultiplayerClient();
  const ntRoom = await noTraffic.createRoom("notraffic", { spawn: "shibaura_pa", traffic: false }, url);
  assert.equal(ntRoom.settings.traffic, false);
  assert.equal(ntRoom.settings.trafficDensity, "normal");
  noTraffic.leave();
  await sleep(50);
  const [a,b] = await Promise.all([host.requestSpawn(spots), guest.requestSpawn(spots)]);
  assert.ok(Math.hypot(a[0]-b[0], a[2]-b[2]) >= 6);
  assert.deepEqual(await Promise.all([host.requestSpawn([a]), guest.requestSpawn([b])]), [a,b]);
  // A pose and the following request on the same socket are processed in order.
  host.sendPose(1000, ...b, 0, 0, 0);
  await host.requestSpawn([a]);
  assert.equal(await guest.requestSpawn(spots), null);
  host.sendPose(1100, ...a, 0, 0, 0);
  await host.requestSpawn([a]);
  assert.deepEqual(await guest.requestSpawn(spots), b);

  // ---- room_settings: host-only enforcement + live broadcast ----
  const hostJson = tapJson(host.ws);
  const guestJson = tapJson(guest.ws);
  const hostBin = tapBinary(host.ws);
  const guestBin = tapBinary(guest.ws);

  // Guest attempt is rejected; host sees no room_settings broadcast.
  hostJson.length = 0; guestJson.length = 0;
  guest.ws.send(JSON.stringify({ type: "room_settings", settings: { timeOfDay: 1 } }));
  await waitUntil(() => guestJson.some((m) => m.type === "error"), 1500);
  const guestErr = guestJson.find((m) => m.type === "error");
  assert.ok(guestErr, "guest room_settings must be rejected");
  assert.match(guestErr.message, /Yalnız oda sahibi/);
  assert.ok(!hostJson.some((m) => m.type === "room_settings"), "rejected guest update must not broadcast");

  // Host update broadcasts to both (including host as ack). Spawn stays fixed after create.
  hostJson.length = 0; guestJson.length = 0;
  host.ws.send(JSON.stringify({ type: "room_settings", settings: {
    spawn: "other_pa", timeOfDay: 900.6, weather: "Clear", traffic: true,
    trafficDensity: "high", playerCollision: false, trafficCollision: true,
  } }));
  await waitUntil(() => hostJson.some((m) => m.type === "room_settings") && guestJson.some((m) => m.type === "room_settings"), 1500);
  const hUpd = hostJson.find((m) => m.type === "room_settings");
  const gUpd = guestJson.find((m) => m.type === "room_settings");
  assert.ok(hUpd && gUpd, "host room_settings must broadcast to both");
  const updatedSettings = {
    spawn: "shibaura_pa", timeOfDay: 901, weather: "Clear",
    traffic: true, trafficDensity: "high", playerCollision: false, trafficCollision: true,
  };
  assert.deepEqual(hUpd.settings, updatedSettings);
  assert.deepEqual(gUpd.settings, updatedSettings);
  assert.equal(hUpd.hostId, host.selfId);

  // ---- type=3 traffic snapshot: guest dropped, host delivered intact ----
  const snap = buildTrafficSnapshot([demoCar, { ...demoCar, slot: 6, x: -5, y: 0, z: 9, yaw: 0 }], 11, 777);
  hostBin.length = 0; guestBin.length = 0;
  guest.ws.send(new Uint8Array(snap));
  await sleep(250);
  assert.equal(hostBin.length, 0, "guest type=3 must be silently dropped");

  hostBin.length = 0; guestBin.length = 0;
  host.ws.send(new Uint8Array(snap));
  await waitUntil(() => guestBin.length >= 1, 1500);
  assert.equal(guestBin.length, 1, "host type=3 must reach guest");
  assert.ok(guestBin[0].equals(snap), "host type=3 must be relayed byte-identical");
  assert.equal(hostBin.length, 0, "host type=3 must not echo to sender");
  await sleep(50); // stay clear of the 30 ms host flood guard

  // ---- type=4 hit impulse: clamped, host-only, gated by trafficCollision ----
  hostBin.length = 0; guestBin.length = 0;
  guest.ws.send(new Uint8Array(buildHit(5, 9, 100, 10, 2, -30)));
  await waitUntil(() => hostBin.length >= 1, 1500);
  assert.equal(hostBin.length, 1, "guest type=4 must reach host");
  const hit = hostBin[0];
  assert.equal(hit.length, 24);
  assert.equal(hit[0], 4);
  assert.equal(hit[1], 5);
  assert.equal(hit.readFloatLE(4), 45, "closing > 45 must clamp to 45");
  assert.equal(hit.readFloatLE(8), 10);
  assert.equal(hit.readFloatLE(12), 2);
  assert.equal(hit.readFloatLE(16), -30);
  assert.equal(guestBin.length, 0, "type=4 must not echo to sender or guests");

  // Dropped when trafficCollision:false.
  hostJson.length = 0; guestJson.length = 0;
  host.ws.send(JSON.stringify({ type: "room_settings", settings: { trafficCollision: false } }));
  await waitUntil(() => guestJson.some((m) => m.type === "room_settings" && m.settings.trafficCollision === false), 1500);
  hostBin.length = 0; guestBin.length = 0;
  guest.ws.send(new Uint8Array(buildHit(5, 9, 10, 10, 2, -30)));
  await sleep(300);
  assert.equal(hostBin.length, 0, "type=4 must be dropped when trafficCollision is false");
  // Restore for migration checks.
  hostJson.length = 0; guestJson.length = 0;
  host.ws.send(JSON.stringify({ type: "room_settings", settings: { trafficCollision: true, timeOfDay: 42, weather: "Rain" } }));
  await waitUntil(() => guestJson.some((m) => m.type === "room_settings" && m.settings.trafficCollision === true), 1500);
  await sleep(50);
  const preLeaveSettings = guestJson.filter((m) => m.type === "room_settings").at(-1).settings;
  assert.equal(preLeaveSettings.timeOfDay, 42);
  hostBin.length = 0; guestBin.length = 0;

  // Host leaves to main menu -> immediate room exit, host transfer to guest, slot [a] freed.
  // peer_left must carry settings so the new host stays in sync.
  const hostTransfer = new Promise((resolve) => {
    guest.onRoomChange = (st) => { if (st.peerCount === 1 && st.isHost) resolve(st); };
  });
  host.leave();
  assert.equal(host.roomCode, null);
  assert.equal(host.connected, false);
  const afterHostLeft = await hostTransfer;
  assert.equal(afterHostLeft.isHost, true);
  await waitUntil(() => guestJson.some((m) => m.type === "peer_left" && m.settings), 1500);
  const peerLeft = guestJson.filter((m) => m.type === "peer_left").at(-1);
  assert.ok(peerLeft, "promoted host must receive peer_left");
  assert.equal(peerLeft.hostId, guest.selfId);
  assert.deepEqual(peerLeft.settings, preLeaveSettings);
  // A new guest joining now gets slot [a] because host's reservation & position were freed immediately.
  const guest2 = new MultiplayerClient();
  const guest2Joined = await guest2.joinRoom(room.roomCode, "guest2", url);
  assert.deepEqual(guest2Joined.settings, preLeaveSettings);
  assert.deepEqual(await guest2.requestSpawn([a]), a);

  // Promoted guest (new host) can send type=3 snapshots and room_settings.
  const guest2Bin = tapBinary(guest2.ws);
  const guest2Json = tapJson(guest2.ws);
  guestBin.length = 0; guest2Bin.length = 0;
  await sleep(60);
  const snap2 = buildTrafficSnapshot([demoCar], 12, 888);
  guest.ws.send(new Uint8Array(snap2));
  await waitUntil(() => guest2Bin.length >= 1, 1500);
  assert.ok(guest2Bin[0].equals(snap2), "promoted host type=3 must reach remaining guest");
  guestJson.length = 0; guest2Json.length = 0;
  guest.ws.send(JSON.stringify({ type: "room_settings", settings: { timeOfDay: 1000 } }));
  await waitUntil(() => guest2Json.some((m) => m.type === "room_settings") && guestJson.some((m) => m.type === "room_settings"), 1500);
  const g2Upd = guest2Json.find((m) => m.type === "room_settings");
  assert.equal(g2Upd.settings.timeOfDay, 1000);
  assert.equal(g2Upd.settings.weather, "Rain");
  guest2.leave();

  // ---- Pose v3 (62-byte rpm/throttle) relay + getPeerAudio round-trip ----
  // Legacy 52-byte (v1) and 58-byte (v2) poses must still relay untouched.
  {
    const probe = new MultiplayerClient();
    try {
      const probeJoined = await probe.joinRoom(room.roomCode, "probe", url);
      assert.ok(probeJoined.roomCode);
      const probeSpot = await probe.requestSpawn(spots);
      assert.ok(Array.isArray(probeSpot), "probe must get a spawn spot");
      const nowFn = () => (typeof performance !== "undefined" && performance.now ? performance.now() : Date.now());

      // Legacy sizes still accepted by relay (sent first so they don't
      // overwrite the v3 audio state asserted below).
      // Chain the hand-built v2 seq off probe's counter, then advance the
      // local counter too so the first real v3 packet is not a duplicate.
      const seqBase = probe._seq & 0xffff;
      const mkLegacy = (len) => {
        const b = Buffer.alloc(len);
        b[0] = 1;
        b.writeFloatLE(11, 3); b.writeFloatLE(2, 7); b.writeFloatLE(31, 11);
        b.writeFloatLE(0.6, 15); b.writeFloatLE(13, 19); b.writeFloatLE(0, 23);
        b.writeFloatLE(0, 27); b.writeFloatLE(0, 31); b.writeFloatLE(0, 35);
        b.writeFloatLE(0.9, 39); b.writeFloatLE(0.9, 43); b.writeFloatLE(0.95, 47);
        b[51] = 0;
        if (len >= 58) { b.writeUInt32LE((nowFn() - 60) >>> 0, 52); b.writeUInt16LE((seqBase + 1) & 0xffff, 56); }
        return b;
      };
      guestBin.length = 0;
      probe.ws.send(new Uint8Array(mkLegacy(58)));
      await waitUntil(() => guestBin.some((b) => b.length === 58 && b[0] === 1), 1500);
      assert.ok(guestBin.some((b) => b.length === 58 && b[0] === 1), "v2 58-byte pose must still relay");
      probe._seq = (seqBase + 1) & 0xffff;
      guestBin.length = 0;
      probe.ws.send(new Uint8Array(mkLegacy(52)));
      await waitUntil(() => guestBin.some((b) => b.length === 52 && b[0] === 1), 1500);
      assert.ok(guestBin.some((b) => b.length === 52 && b[0] === 1), "v1 52-byte pose must still relay");

      // v3 pose with real rpm/throttle via sendPose.
      guestBin.length = 0;
      const sendAt = nowFn();
      probe.lastSendAt = 0;
      probe.sendPose(sendAt, 10, 2, 30, 0.5, 12, 0, 0.1, 0, 0, [0.9, 0.9, 0.95], 0, 4500, 0.7, 0);
      await waitUntil(() => guestBin.some((b) => b.length === 62 && b[0] === 1), 1500);
      const relayedV3 = guestBin.find((b) => b.length === 62 && b[0] === 1);
      assert.ok(relayedV3, "v3 62-byte pose must be relayed to room peer");
      assert.equal(relayedV3.readUInt16LE(58), 4500, "v3 rpm must survive relay");
      assert.equal(relayedV3[60], Math.round(0.7 * 255), "v3 throttle must survive relay");

      // A few more v3 poses so the peer buffer holds consecutive v3 samples.
      for (let i = 1; i <= 3; i++) {
        await sleep(30);
        probe.lastSendAt = 0;
        probe.sendPose(nowFn(), 10 + i, 2, 30 + i, 0.5, 12, 0, 0.1, 0, 0, [0.9, 0.9, 0.95], 0, 4500, 0.7, 0);
      }

      // getPeerAudio round-trip: guest client decoded probe's v3 rpm/throttle.
      await sleep(250);
      guest.sampleRemoteArray(nowFn());
      const audio = guest.getPeerAudio(probe.selfId);
      assert.ok(audio, "getPeerAudio must return audio state for v3 peer");
      assert.ok(Math.abs(audio.rpm - 4500) < 150, `rpm round-trip (got ${audio.rpm})`);
      assert.ok(Math.abs(audio.throttle - 0.7) < 0.08, `throttle round-trip (got ${audio.throttle})`);
      assert.equal(guest.getPeerAudio(9999), null, "unknown peer audio must be null");
    } finally {
      probe.leave();
    }
  }

  // Guest leaves to main menu -> room deleted on relay; fresh room creation after leave() works.
  guest.leave();
  assert.equal(guest.roomCode, null);
  const reentered = await host.createRoom("host2", { spawn: "shibaura_pa" }, url);
  assert.ok(reentered.roomCode && reentered.isHost);
  assert.deepEqual(reentered.settings, defaultSettings);
  host.leave();
  await new Promise((r) => setTimeout(r, 25));
  const health = await fetch(url.replace(/^ws/, "http")).then((r) => r.json());
  assert.equal(health.rooms, baseRooms);
  console.log("Room settings, simultaneous R, occupied slot, immediate host/guest leave and reconnect passed.");
} finally {
  for (const client of [host, guest]) client.leave();
}
