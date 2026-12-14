import assert from "node:assert/strict";
import { MultiplayerClient } from "../web/multiplayer.js";

// Simulate a slow relay without contacting a live room or waiting a minute.
const sockets = [];
const timers = new Map();
globalThis.setTimeout = (fn, ms) => { timers.set(fn, ms); return fn; };
globalThis.clearTimeout = fn => timers.delete(fn);
globalThis.WebSocket = class {
  static OPEN = 1;
  constructor() { sockets.push(this); this.readyState = 0; }
  close() { this.readyState = 3; this.onclose(); }
};
function fire(ms) {
  const fn = [...timers.keys()].find(key => timers.get(key) === ms);
  assert.ok(fn);
  timers.delete(fn);
  fn();
}
const client = new MultiplayerClient();
const url = "wss://relay.invalid";
const first = client.connect(url);
assert.equal(client.connect(url), first);
fire(20000);
fire(1500);
sockets[0].onerror();
sockets[1].readyState = 1;
sockets[1].onopen();
await first;
assert.equal(client.connected, true);
client.leave();

const pending = client.connect(url);
sockets.at(-1).onerror();
client.leave();
await assert.rejects(pending, /iptal/);
assert.equal(timers.size, 0);
const retry = client.connect(url);
for (let n = 1; n <= 4; n++) {
  sockets.at(-1).onerror();
  if (n < 4) fire(1500 * n);
}
await assert.rejects(retry, /bağlanılamadı/);
assert.equal(timers.size, 0);
assert.equal(client.ws, null);
console.log("Relay timeout, retry, cancellation and retry limit passed.");
