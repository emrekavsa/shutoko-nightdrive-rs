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
  assert.deepEqual(joined.settings, { spawn: "shibaura_pa", timeOfDay: 1300, weather: "BrokenClouds", traffic: false });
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

  // Host leaves to main menu -> immediate room exit, host transfer to guest, slot [a] freed.
  const hostTransfer = new Promise((resolve) => {
    guest.onRoomChange = (st) => { if (st.peerCount === 1 && st.isHost) resolve(st); };
  });
  host.leave();
  assert.equal(host.roomCode, null);
  assert.equal(host.connected, false);
  const afterHostLeft = await hostTransfer;
  assert.equal(afterHostLeft.isHost, true);
  // A new guest joining now gets slot [a] because host's reservation & position were freed immediately.
  const guest2 = new MultiplayerClient();
  await guest2.joinRoom(room.roomCode, "guest2", url);
  assert.deepEqual(await guest2.requestSpawn([a]), a);
  guest2.leave();

  // Guest leaves to main menu -> room deleted on relay; fresh room creation after leave() works.
  guest.leave();
  assert.equal(guest.roomCode, null);
  const reentered = await host.createRoom("host2", { spawn: "shibaura_pa" }, url);
  assert.ok(reentered.roomCode && reentered.isHost);
  host.leave();
  await new Promise((r) => setTimeout(r, 25));
  const health = await fetch(url.replace(/^ws/, "http")).then((r) => r.json());
  assert.equal(health.rooms, baseRooms);
  console.log("Room settings, simultaneous R, occupied slot, immediate host/guest leave and reconnect passed.");
} finally {
  for (const client of [host, guest]) client.leave();
}
