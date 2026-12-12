// R35 sürücü: GLB ayrıştırma, iskelet ve mesh'ler Rust'ta (src/driver_loader.rs). Burada yalnız WebP görüntü çözme kalır.
import { getCarAssets } from "./car-textures.js";

const DRIVER_TEX_BASE = 8000;
const DRIVER_LINEAR_TEX_BASE = 8100;

export async function loadR35Driver(engine) {
  const assets = await getCarAssets();
  const parsed = assets.parse_driver();
  const images = JSON.parse(parsed.images_json());
  await Promise.all(images.map(async (image, k) => {
    const blob = new Blob([parsed.image_bytes(k)], { type: "image/webp" });
    try {
      const bmp = await createImageBitmap(blob);
      const w = bmp.width, h = bmp.height;
      const ctx = new OffscreenCanvas(w, h).getContext("2d");
      ctx.drawImage(bmp, 0, 0);
      const data = ctx.getImageData(0, 0, w, h).data;
      bmp.close();
      if (image.srgb) engine.upload_car_rgba_texture(DRIVER_TEX_BASE + image.index, w, h, data);
      if (image.linear) engine.upload_car_rgba_linear(DRIVER_LINEAR_TEX_BASE + image.index, w, h, data);
    } catch {}
  }));
  return JSON.parse(engine.build_driver(assets, parsed));
}
