// node tests/gen_acoustics_fixture.mjs > tests/fixtures/acoustics.json  (referans: JS acoustics.js)
import fs from "fs";
import { reference } from "../scripts/reference.mjs";
const { acousticEnvironment, REVERB_KEYS } = await reference("src/acoustics.js");
import { createRequire } from "module";
const zones = JSON.parse(fs.readFileSync(new URL("../web/public/maps/srp-093/acoustics.json", import.meta.url), "utf8")).zones;
const I = [1,0,0, 0,1,0, 0,0,1], RX = [1,0,0, 0,0,-1, 0,1,0], RZ = [0,-1,0, 1,0,0, 0,0,1];
// Gerçek bölgeler hep 'parking' çıkıyor; tünel/köprü/dönük dalları için sentetik bölgeler.
zones.push(
  { name: "T_TUNNEL", center: [100, 5, 100], halfSize: [4, 3, 90], inverseRotation: I },
  { name: "T_TUNNEL_ROT", center: [-300, 5, 40], halfSize: [90, 4, 3], inverseRotation: RZ },
  { name: "T_TUNNEL_VERT", center: [500, 0, 0], halfSize: [5, 60, 80], inverseRotation: RX },
  { name: "T_OVERPASS", center: [900, 6, 900], halfSize: [8, 3, 12], inverseRotation: I },
  { name: "T_SMALL", center: [-900, 2, 900], halfSize: [0.4, 0.5, 0.6], inverseRotation: I },
  { name: "T_WIDE", center: [0, 8, -900], halfSize: [30, 5, 40], inverseRotation: RX },
);
let s = 123456789; const rnd = () => ((s = (s * 1664525 + 1013904223) >>> 0) / 4294967296);
const points = [];
for (const z of zones) for (let k = 0; k < 12; k++) points.push([0, 1, 2].map((i) => z.center[i] + (rnd() * 2 - 1) * z.halfSize[i] * 1.4));
for (let k = 0; k < 200; k++) points.push([-8000 + rnd() * 6000, rnd() * 60, -8000 + rnd() * 6000]);
const out = points.map((p) => {
  const e = acousticEnvironment(zones, { x: p[0], y: p[1], z: p[2] });
  const idx = e.zone === null ? -1 : zones.findIndex((z) => z.name === e.zone);
  const pr = e.profile;
  return { p, amount: e.amount, idx, kind: pr ? ({ overpass: 0, tunnel: 1, parking: 2 })[pr.kind] : -1,
    dims: pr ? [pr.width, pr.length, pr.height] : null, reverb: pr ? REVERB_KEYS.map((k) => pr[k]) : null };
});
console.log(JSON.stringify({ zones, cases: out }));
