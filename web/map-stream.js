// Harita akışının tamamı Rust'ta (src/map_stream.rs: karo indeksi, indirme, gzip/meshopt çözme, doku sayacı,
// çarpışma yayımı). Bu dosya yalnız tarayıcı zamanlayıcısını ve eski MapStreamer API'sini köprüler.
import { MapStream } from "./pkg/shutoko_rs.js";

export class MapStreamer {
  static async create(engine, base = "/maps/srp-093/") {
    return new MapStreamer(engine, await MapStream.create(base));
  }

  constructor(engine, stream) {
    this.engine = engine;
    this.stream = stream;
    this.preparing = null;
  }

  // Aktif yükleme sürerken ana döngüden bağımsız ilerlet (spawn değişimi / R sıfırlaması).
  prepare(position) {
    this.stream.prepare_begin(position.x, position.z);
    const stream = this.stream, engine = this.engine;
    const token = {};
    this.preparing = token;
    const run = new Promise((resolve, reject) => {
      const tick = () => {
        if (this.preparing !== token) { resolve(); return; }
        stream.update(engine, position.x, position.z, 0, 0, false);
        const status = stream.prepare_status();
        if (status === 1) resolve();
        else if (status === 2) { const message = stream.last_error(); stream.prepare_cancel(); reject(new Error(message)); }
        else setTimeout(tick, 8);
      };
      tick();
    });
    const clear = () => { if (this.preparing === token) this.preparing = null; };
    run.then(clear, clear);
    return run;
  }

  update(position, heading, speed, stream = true) {
    if (this.preparing) return;
    this.stream.update(this.engine, position.x, position.z, heading, speed, stream);
  }

  collisionReady(position) { return this.stream.collision_ready(position.x, position.z); }

  get pendingCollision() {
    if (!this.stream.collision_busy()) return null;
    return new Promise((resolve) => {
      const poll = () => (this.stream.collision_busy() ? setTimeout(poll, 8) : resolve());
      poll();
    });
  }

  stats() { return JSON.parse(this.stream.stats_json()); }
}

// Yalnız oyun arayüzünün okuduğu alanlar (ışıklar, başlangıç noktaları, minimap, çapa) için hafif katalog okuması.
// Karolar, malzemeler ve doku LOD'ları Rust'ta (MapStream.create) ayrıştırılır.
export async function readManifest(base = "/maps/srp-093/") {
  const response = await fetch(base + "manifest.json");
  if (!response.ok) throw new Error(`SRP: manifest.json (HTTP ${response.status})`);
  const manifest = await response.json();
  if (!Array.isArray(manifest.materials) || !manifest.tiles || !Array.isArray(manifest.spawns)) {
    throw new Error("Geçersiz SRP harita kataloğu");
  }
  return manifest;
}
