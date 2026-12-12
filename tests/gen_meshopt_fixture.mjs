// node tests/gen_meshopt_fixture.mjs > tests/fixtures/meshopt.json
// Gerçek varlıklar (glb bufferView'ları + harita karoları) üretim (wasm) çözücüsüyle çözülür; FNV-1a 64 özetleri saklanır.
import fs from "fs"; import path from "path"; import zlib from "zlib";
import { MeshoptDecoder } from "/Users/emrekavsa/Projects/shutoko-nightdrive-rs/web/node_modules/meshoptimizer/meshopt_decoder.module.js";
await MeshoptDecoder.ready;
const root = "/Users/emrekavsa/Projects/shutoko-nightdrive-rs/web/public/";
const fnv = (b) => { let h = 0xcbf29ce484222325n; for (const x of b) { h ^= BigInt(x); h = (h * 0x100000001b3n) & 0xffffffffffffffffn; } return h.toString(16); };
const out = { glb: [], tiles: [] };
const glbs = []; const walk = (d) => { for (const f of fs.readdirSync(d, { withFileTypes: true })) { const p = path.join(d, f.name); if (f.isDirectory()) walk(p); else if (/\.glb$/.test(f.name)) glbs.push(p); } };
walk(root + "cars"); walk(root + "traffic");
glbs.sort();
for (const f of glbs) {
  const b = fs.readFileSync(f); const jl = b.readUInt32LE(12); const j = JSON.parse(b.subarray(20, 20 + jl).toString());
  const bin = b.subarray(20 + jl + 8);
  j.bufferViews.forEach((bv, vi) => {
    const mo = bv.extensions?.EXT_meshopt_compression; if (!mo) return;
    const src = bin.subarray(mo.byteOffset || 0, (mo.byteOffset || 0) + mo.byteLength);
    const o = new Uint8Array(mo.count * mo.byteStride);
    MeshoptDecoder.decodeGltfBuffer(o, mo.count, mo.byteStride, src, mo.mode, mo.filter || "NONE");
    out.glb.push({ file: path.relative(root, f), off: 20 + jl + 8 + (mo.byteOffset || 0), len: mo.byteLength, count: mo.count, stride: mo.byteStride, mode: mo.mode, filter: mo.filter || "NONE", hash: fnv(o) });
  });
}
const manifest = JSON.parse(fs.readFileSync(root + "maps/srp-093/manifest.json", "utf8"));
const ids = Object.keys(manifest.tiles); 
const gun = (p) => { const b = fs.readFileSync(root + "maps/srp-093/" + p); return b[0] === 0x1f ? zlib.gunzipSync(b) : b; };
for (const id of ids.filter((_, i) => i % Math.ceil(ids.length / 6) === 0)) {
  const t = manifest.tiles[id];
  for (const kind of ["render", "collision"]) {
    if (!t[kind]) continue;
    const bytes = gun(t[kind]); const v = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength); const end = 8 + v.getUint32(4, true);
    const header = JSON.parse(new TextDecoder().decode(bytes.subarray(8, end))); const data = bytes.subarray(end);
    if (header.encoding !== "meshopt" || header.sharedPositions) continue;
    const stride = kind === "render" ? 48 : 12;
    header.groups.slice(0, 3).forEach((g, gi) => {
      const vs = data.subarray(g.vertexOffset, g.vertexOffset + g.vertexBytes), is = data.subarray(g.indexOffset, g.indexOffset + g.indexBytes);
      const vo = new Uint8Array(g.vertices * stride), io = new Uint8Array(g.indices * 4);
      MeshoptDecoder.decodeGltfBuffer(vo, g.vertices, stride, vs, "ATTRIBUTES", "NONE"); MeshoptDecoder.decodeGltfBuffer(io, g.indices, 4, is, "INDICES", "NONE");
      out.tiles.push({ id, kind, gi, file: t[kind], vOff: g.vertexOffset, vLen: g.vertexBytes, vCount: g.vertices, vStride: stride, vHash: fnv(vo), iOff: g.indexOffset, iLen: g.indexBytes, iCount: g.indices, iHash: fnv(io), hdrEnd: end });
    });
  }
}
console.log(JSON.stringify(out));
