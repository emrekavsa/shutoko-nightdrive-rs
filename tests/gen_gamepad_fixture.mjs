// JS GamepadControls referansından sahte pad dizisi → çıktı fixture'ı.
import fs from "fs";
import { reference } from "../scripts/reference.mjs";
const { GamepadControls } = await reference("src/gamepad.js");
let seed = 12345; const rnd = () => (seed = (seed * 1664525 + 1013904223) >>> 0) / 2 ** 32;
const steps = [];
let current = null; Object.defineProperty(globalThis, "navigator", { value: { getGamepads: () => [current] }, configurable: true });
const c = new GamepadControls(); const out = [];
for (let i = 0; i < 400; i++) {
  const mask = Math.floor(rnd() * 65536) & (rnd() < 0.6 ? 0 : 0xffff);
  const axes = [0, 1, 2, 3].map(() => (rnd() < 0.3 ? 0 : rnd() * 2.4 - 1.2));
  const tl = rnd() < 0.4 ? 0 : rnd(), tr = rnd() < 0.4 ? 0 : rnd();
  const enabled = rnd() > 0.1, present = rnd() > 0.05, dz = rnd() < 0.5 ? 0 : rnd() * 0.3, idx = rnd() < 0.9 ? 0 : 1;
  const buttons = Array.from({ length: 17 }, (_, k) => ({ pressed: !!(mask & (1 << k)) && k < 16, value: k === 6 ? tl : k === 7 ? tr : 0 }));
  current = present ? { connected: true, mapping: "standard", index: idx, buttons, axes } : null;
  const r = c.poll(enabled, dz);
  steps.push({ enabled, present, dz, index: idx, mask: mask & 0xffff, axes, tl, tr });
  out.push(r);
}
fs.writeFileSync(new URL("./fixtures/gamepad.json", import.meta.url), JSON.stringify({ steps, out }));
