// Trafik filosu: GLB ayrıştırma, kovalar ve motora ekleme Rust'ta (src/traffic_loader.rs, traffic_glue.rs).
// Burada yalnız tarayıcı gerektirenler kalır: Basis KTX2 çözme (worker) ve WebP çözme.
import { TrafficFleet } from "./pkg/shutoko_rs.js";
import basisScript from "./vendor/basis/basis_transcoder.js?url&no-inline";
import basisWasm from "./vendor/basis/basis_transcoder.wasm?url&no-inline";

class Ktx2Pool {
  constructor(count = 2) {
    this.next = 0;
    this.pending = new Map();
    this.id = 0;
    this.workers = Array.from({ length: count }, () => {
      const worker = new Worker(new URL("./ktx2-worker.js", import.meta.url));
      worker.ready = new Promise((resolve, reject) => {
        worker.onmessage = ({ data }) => {
          if (data.type === "ready") resolve();
          else if (data.type === "error" && data.id === undefined) reject(new Error(data.message));
          else {
            const entry = this.pending.get(data.id);
            this.pending.delete(data.id);
            if (data.type === "error") entry.reject(new Error(data.message)); else entry.resolve(data);
          }
        };
      });
      worker.postMessage({ type: "init", script: new URL(basisScript, location.href).href, wasm: new URL(basisWasm, location.href).href });
      return worker;
    });
  }

  async transcode(bytes, bc) {
    const worker = this.workers[this.next++ % this.workers.length];
    await worker.ready;
    const id = this.id++;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      worker.postMessage({ type: "transcode", id, bytes, bc }, [bytes.buffer]);
    });
  }

  dispose() { for (const worker of this.workers) worker.terminate(); }
}

async function decodeTexture(image, bytes, pool, bc) {
  if (image.mime === "image/ktx2") return pool.transcode(bytes, bc);
  const bitmap = await createImageBitmap(new Blob([bytes], { type: image.mime }));
  try {
    const { width: w, height: h } = bitmap;
    const context = new OffscreenCanvas(w, h).getContext("2d");
    context.drawImage(bitmap, 0, 0);
    return { w, h, mips: 1, bc7: false, data: context.getImageData(0, 0, w, h).data };
  } finally {
    bitmap.close();
  }
}

export function trafficProfileForSpawn(spawnName) {
  return /^(heiwajima|daishi)/.test(spawnName) ? "daishi_pa" : "tatsumi_pa";
}

export async function loadTrafficRoads(engine, spawnName) {
  const profile = trafficProfileForSpawn(spawnName);
  const fleet = await TrafficFleet.fetch(profile, false);
  return { lanes: JSON.parse(engine.traffic_apply_roads(fleet)).lanes, profile };
}

export async function loadTrafficSystem(engine, spawnName) {
  const profile = trafficProfileForSpawn(spawnName);
  const fleet = await TrafficFleet.fetch(profile, true);
  const roadInfo = JSON.parse(engine.traffic_apply_roads(fleet));
  engine.traffic_apply_palettes(fleet);
  const bc = engine.has_bc_compression();
  const pool = new Ktx2Pool(2);
  const textures = { images: 0, ktx2: 0 };
  const loaded = [];
  try {
    // Bound simultaneous GLBs and preserve the fleet's GPU registration order.
    const indices = Array.from(fleet.vehicle_indices());
    for (let i = 0; i < indices.length; i += 3) {
      const batch = await Promise.all(indices.slice(i, i + 3).map(index => fleet.load_vehicle(index)));
      for (const vehicle of batch) {
        const images = JSON.parse(vehicle.images_json());
        const decoded = await Promise.all(images.map((image, k) => decodeTexture(image, vehicle.image_bytes(k), pool, bc)));
        textures.ktx2 += decoded.filter((texture) => texture.bc7).length;
        textures.images += decoded.length;
        engine.traffic_begin(vehicle);
        decoded.forEach((texture, k) => {
          if (images[k].detail) engine.traffic_add_detail_texture(vehicle, images[k].index, texture.w, texture.h, texture.mips, texture.bc7, texture.data);
          else engine.traffic_add_texture(vehicle, images[k].index, texture.w, texture.h, texture.mips, texture.bc7, texture.data);
        });
        engine.traffic_finish(vehicle);
        loaded.push(vehicle.id());
      }
    }
  } finally {
    pool.dispose();
  }
  return { lanes: roadInfo.lanes, profile, loaded, textures };
}
