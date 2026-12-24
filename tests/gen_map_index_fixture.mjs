// node tests/gen_map_index_fixture.mjs > tests/fixtures/map_index.json  (referans: JS map-tile-index.js)
import fs from "fs";
import { reference } from "../scripts/reference.mjs";
const { buildTileIndex, nearbyTiles } = await reference("src/map-tile-index.js");
const m = JSON.parse(fs.readFileSync(new URL("../web/public/maps/srp-093/manifest.json", import.meta.url), "utf8"));
const ids = Object.keys(m.tiles); const tiles = ids.map((id) => ({ id, bounds: m.tiles[id].bounds }));
const index = buildTileIndex(tiles);
let s = 987654321; const rnd = () => ((s = (s * 1664525 + 1013904223) >>> 0) / 4294967296);
const lo = [Infinity, Infinity], hi = [-Infinity, -Infinity];
for (const t of tiles) { lo[0] = Math.min(lo[0], t.bounds[0]); lo[1] = Math.min(lo[1], t.bounds[2]); hi[0] = Math.max(hi[0], t.bounds[3]); hi[1] = Math.max(hi[1], t.bounds[5]); }
const cases = [];
for (let k = 0; k < 400; k++) {
  const p = { x: lo[0] - 200 + rnd() * (hi[0] - lo[0] + 400), z: lo[1] - 200 + rnd() * (hi[1] - lo[1] + 400) };
  const radius = [70, 200, 450, 1050, 1125][k % 5];
  cases.push({ x: p.x, z: p.z, radius, ids: nearbyTiles(index, p, radius).map((t) => ids.indexOf(t.id)) });
}
console.log(JSON.stringify({ bounds: tiles.map((t) => t.bounds), cases }));
