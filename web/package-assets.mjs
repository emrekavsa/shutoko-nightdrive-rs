import fs from "node:fs";
import path from "node:path";
import { gzip, gunzipSync } from "node:zlib";
import { promisify } from "node:util";

const compress = promisify(gzip);

// Mirror TrafficFleet::load_vehicle. Keep every near model, including disabled
// vehicles, so a fleet policy change does not require a packaging change.
export async function packageAssets(root, out) {
  const fleetDir = "traffic/srp-093/fleet";
  const map = "maps/srp-093";
  const read = file => fs.readFileSync(path.join(root, file), "utf8");
  const fleet = JSON.parse(read(fleetDir + "/fleet.json"));
  const packed = new Set(fleet.gzipModels);
  const models = new Set(fleet.vehicles.filter(v => v.near)
    .map(v => v.near + (packed.has(v.near) ? ".gz" : "")));
  if (!models.size) throw new Error("Empty traffic fleet");
  for (const file of models) fs.accessSync(path.join(root, fleetDir, file));

  const textures = map + "/textures";
  const manifest = map + "/manifest.json";
  const jobs = [];
  fs.cpSync(root, out, { recursive: true, filter(src) {
    const file = path.relative(root, src).split(path.sep).join("/");
    if (file === "cars/r34" || file === manifest) return false;
    if (file.startsWith(fleetDir + "/") && /\.glb(\.gz)?$/.test(file))
      return models.has(path.basename(file));
    if (file.startsWith(textures + "/") && file.endsWith(".dds")) {
      jobs.push(file);
      return false;
    }
    return true;
  }});
  if (!jobs.length) throw new Error("Missing SRP textures");
  const count = jobs.length;
  async function worker() {
    while (jobs.length) {
      const file = jobs.pop();
      const raw = fs.readFileSync(path.join(root, file));
      const data = await compress(raw, { level: 6 });
      if (!gunzipSync(data).equals(raw)) throw new Error(file);
      fs.writeFileSync(path.join(out, file + ".gz"), data);
    }
  }
  await Promise.all(Array.from({ length: 4 }, worker));
  const meta = JSON.parse(read(manifest));
  meta.delivery = { ...meta.delivery, gzipDds: true };
  fs.writeFileSync(path.join(out, manifest), JSON.stringify(meta));
  const mobileDir = path.join(out, map, "mobile");
  fs.mkdirSync(mobileDir, { recursive: true });
  fs.writeFileSync(path.join(mobileDir, "manifest.json"), JSON.stringify(mobileManifest(meta)));
  console.log('Verified DDS files:', count, 'Traffic models:', models.size);
}

// Telefon/tablet kataloğu: aynı karolar, ama malzemeler zaten var olan 512'lik LOD dokularını gösterir.
// Taban ".../mobile/" olduğu için yollar bir üst klasördeki aynı dosyalara çıkar; yeni doku üretilmez.
export function mobileManifest(meta, cap = 512) {
  const slots = ["map", "normalMap", "emissiveMap", "detailMap", "detailNormalMap", "roughnessMap", "metalnessMap", "aoMap", "alphaMap"];
  const pick = file => {
    const size = Math.max(...(meta.textureDimensions[file] ?? [0]));
    const lods = meta.textureLods[file];
    return "../" + ((size > cap && (lods?.[cap] ?? lods?.[1024])) || file);
  };
  const materials = meta.materials.map(source => {
    const material = { ...source };
    for (const slot of slots) if (material[slot]) material[slot] = pick(material[slot]);
    return material;
  });
  const tiles = Object.fromEntries(Object.entries(meta.tiles).map(([id, tile]) => {
    const out = { bounds: tile.bounds };
    for (const key of ["render", "collision", "positions"]) if (tile[key]) out[key] = "../" + tile[key];
    return [id, out];
  }));
  return { ...meta, materials, tiles, textureDimensions: {}, textureLods: {} };
}
