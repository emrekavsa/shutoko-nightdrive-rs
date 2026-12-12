// Pure SkyCloudV2: the whole field (simulation, sorting, 32-float instance buffer, lighting) lives in Rust
// (src/cloud_field.rs + src/cloud_lighting.rs). JS only fetches/verifies the two assets and forwards camera scalars.
import { gunzip } from "./vendor/src/gzip.js";

async function fetchVerifiedBytes(entry) {
  const response = await fetch(entry.url);
  if (!response.ok) throw new Error(`Pure clouds asset ${entry.url}: ${response.status}`);
  const raw = await gunzip(new Uint8Array(await response.arrayBuffer()));
  const digest = Array.from(
    new Uint8Array(await crypto.subtle.digest("SHA-256", raw)),
    (b) => b.toString(16).padStart(2, "0"),
  ).join("");
  if (raw.length !== entry.bytes || digest !== entry.sha256) {
    throw new Error(`Pure clouds asset verification failed for ${entry.url}`);
  }
  return raw;
}

export class RustPureCloudsV2 {
  constructor(owner, engine) {
    this.owner = owner;
    this.engine = engine;
    this.ready = false;
    (async () => {
      const response = await fetch("/presets/pure/clouds-v2.json");
      if (!response.ok) throw new Error(`Pure clouds-v2 manifest: ${response.status}`);
      const manifest = await response.json();
      const [atlas, noise3d] = await Promise.all([fetchVerifiedBytes(manifest.atlas), fetchVerifiedBytes(manifest.noise3d)]);
      engine.set_clouds_v2_assets(
        atlas, manifest.atlas.width, manifest.atlas.height,
        noise3d, manifest.noise3d.width, manifest.noise3d.height, manifest.noise3d.depth,
      );
      this.ready = true;
    })().catch((error) => console.warn("Pure SkyCloudV2 assets unavailable:", error));
  }

  attachToProbe() {}

  update(dt, world, eye, pos) {
    if (!this.ready) return;
    world.rs.update_clouds(this.engine, dt, eye.x, eye.y, eye.z, pos?.x ?? 0, pos?.z ?? 0);
  }
}
