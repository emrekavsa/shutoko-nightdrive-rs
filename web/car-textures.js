// R35 araç yükleme: GLB ayrıştırma, malzeme, düğüm hiyerarşisi ve mesh kovaları Rust'ta (src/car_loader.rs, car_glue.rs).
// Burada yalnız tarayıcı API'si gerektirenler kalır: WebP/AO görüntü çözme, kadran yazı atlası ve canlı tuval dokuları.
import { CarAssets, car_display_specs } from "./pkg/shutoko_rs.js";

const CAR_ID = "bkxhm-nissan-gtr-21-rb-kit";
let assetsPromise = null;
export const getCarAssets = () => loadAssets();
const loadAssets = () => (assetsPromise ??= CarAssets.fetch(CAR_ID).catch((error) => { assetsPromise = null; throw error; }));

let parsedImages = null;
// Mobil bellek sınırı (en uzun kenar, piksel). null = PC: görüntüler eskisi gibi tam boy yüklenir.
let textureLimit = null;
export const limitCarTextures = (pixels) => { textureLimit = pixels; };

// Alfa ve renk ayrı ayrı ortalanır; tuval kullanılmadığı için şeffaf piksellerin rengi bozulmaz.
function fitTexture(image) {
  if (!textureLimit) return image;
  let { width, height, data } = image;
  while (Math.max(width, height) > textureLimit && width > 1 && height > 1) {
    const w = width >> 1, h = height >> 1, out = new Uint8Array(w * h * 4), row = width * 4;
    for (let y = 0, o = 0; y < h; y++) {
      for (let x = 0; x < w; x++) {
        const i = y * 2 * row + x * 8;
        for (let c = 0; c < 4; c++, o++) out[o] = (data[i + c] + data[i + 4 + c] + data[i + row + c] + data[i + row + 4 + c] + 2) >> 2;
      }
    }
    width = w; height = h; data = out;
  }
  return { width, height, data };
}
const remoteSkinPromises = new Map();

// Canvas premultiplies transparent pixels, erasing RGB on the R35 cage and
// exterior AO maps. Copy native WebCodecs planes before any colour conversion.
async function decodeOpaqueAO(blob) {
  if (typeof ImageDecoder === "undefined" || !await ImageDecoder.isTypeSupported(blob.type)) return null;
  const decoder = new ImageDecoder({ data: await blob.arrayBuffer(), type: blob.type });
  try {
    const { image } = await decoder.decode();
    try {
      if (image.format !== "BGRA" && image.format !== "RGBA") return null;
      const width = image.codedWidth;
      const height = image.codedHeight;
      const data = new Uint8Array(width * height * 4);
      await image.copyTo(data, { layout: [{ offset: 0, stride: width * 4 }] });
      for (let i = 0; i < data.length; i += 4) {
        if (image.format === "BGRA") {
          const blue = data[i];
          data[i] = data[i + 2];
          data[i + 2] = blue;
        }
        data[i + 3] = 255;
      }
      return fitTexture({ width, height, data });
    } finally {
      image.close();
    }
  } finally {
    decoder.close();
  }
}

// AOBODY3 (decal coverage: alpha 0 = body paint, 1 = decal) and the other
// remote skin overrides must reach the GPU byte-exact: OffscreenCanvas is
// premultiplied, so drawing then getImageData() rounds/loses RGB on
// semi-transparent decal edges (dark fringes) and destroys fully
// transparent paint-area texels. Decode via WebCodecs and copy the native
// planes without any canvas round-trip, preserving alpha exactly.
// `ext_ao` keeps the opaque-forcing variant above (AO has no alpha).
async function decodeExactRGBA(blob) {
  if (typeof ImageDecoder === "undefined" || !await ImageDecoder.isTypeSupported(blob.type)) return null;
  const decoder = new ImageDecoder({ data: await blob.arrayBuffer(), type: blob.type });
  try {
    const { image } = await decoder.decode();
    try {
      if (image.format !== "BGRA" && image.format !== "RGBA") return null;
      const width = image.codedWidth;
      const height = image.codedHeight;
      const data = new Uint8Array(width * height * 4);
      await image.copyTo(data, { layout: [{ offset: 0, stride: width * 4 }] });
      if (image.format === "BGRA") {
        for (let i = 0; i < data.length; i += 4) {
          const blue = data[i];
          data[i] = data[i + 2];
          data[i + 2] = blue;
        }
      }
      return fitTexture({ width, height, data });
    } finally {
      image.close();
    }
  } finally {
    decoder.close();
  }
}

async function decodeCarRGBA(blob) {
  const bmp = await createImageBitmap(blob);
  try {
    const maxD = textureLimit ?? 4096;
    const scale = Math.min(1, maxD / Math.max(bmp.width, bmp.height));
    const w = Math.max(1, Math.round(bmp.width * scale));
    const h = Math.max(1, Math.round(bmp.height * scale));
    const oc = new OffscreenCanvas(w, h);
    const ctx = oc.getContext("2d");
    ctx.drawImage(bmp, 0, 0, w, h);
    return { width: w, height: h, data: ctx.getImageData(0, 0, w, h).data };
  } finally {
    bmp.close();
  }
}


async function uploadImages(engine, assets, parsed, skinId) {
  const images = JSON.parse(parsed.images_json());
  const overrides = JSON.parse(assets.skin_overrides(skinId)) ?? {};
  await Promise.all(images.map(async (image, k) => {
    const imgIdx = image.index;
    const stem = image.name?.split("/").pop().replace(/\.[^.]+$/, "").toLowerCase();
    const override = stem ? overrides?.[stem] : null;
    const originalBlob = new Blob([parsed.image_bytes(k)], { type: image.mime || "image/webp" });
    let blob;
    let hasLocalOverride = false;
    if (override) {
      const replaced = await fetch(override).catch(() => null);
      if (replaced?.ok) {
        blob = await replaced.blob();
        hasLocalOverride = true;
      }
    }
    if (!blob) blob = originalBlob;
    if (hasLocalOverride) {
      try {
        if (image.srgb) engine.mark_car_local_skin_override(imgIdx);
        if (image.linear) engine.mark_car_local_skin_override(imgIdx + 4000);
        // AOBODY3 is only used by the body-decal slot, whose correct missing-peer
        // behavior is transparent flat paint; keeping its huge 4K base copy wastes VRAM.
        if (stem !== "aobody3") {
          const base = (stem === "int_cage_ao" || stem === "ext_ao")
            ? await decodeOpaqueAO(originalBlob).catch(() => null)
            : null;
          const exact = await decodeExactRGBA(originalBlob).catch(() => null);
          const decoded = base ?? exact ?? await decodeCarRGBA(originalBlob);
          if (image.srgb) engine.upload_car_base_rgba_texture(imgIdx, decoded.width, decoded.height, decoded.data);
          if (image.linear) engine.upload_car_base_rgba_linear(imgIdx + 4000, decoded.width, decoded.height, decoded.data);
        }
      } catch {}
    }
    if (!override && (stem === "int_cage_ao" || stem === "ext_ao")) {
      const ao = await decodeOpaqueAO(blob).catch(() => null);
      if (ao) { engine.upload_car_rgba_texture(imgIdx, ao.width, ao.height, ao.data); return; }
    }
    try {
      const decoded = await decodeCarRGBA(blob);
      if (image.srgb) engine.upload_car_rgba_texture(imgIdx, decoded.width, decoded.height, decoded.data);
      if (image.linear) engine.upload_car_rgba_linear(imgIdx + 4000, decoded.width, decoded.height, decoded.data);
    } catch {}
  }));
}

export async function ensureRemoteSkin(engine, skinId) {
  if (!skinId) return;
  try {
    if (engine.has_remote_skin?.(skinId)) return;
  } catch {}
  if (remoteSkinPromises.has(skinId)) {
    await remoteSkinPromises.get(skinId);
    return;
  }
  const task = (async () => {
    const assets = await loadAssets();
    if (!parsedImages) {
      const parsed = assets.parse();
      parsedImages = JSON.parse(parsed.images_json());
    }
    let overrides = {};
    try {
      overrides = JSON.parse(assets.skin_overrides(skinId)) ?? {};
    } catch {
      overrides = {};
    }
    if (!overrides) overrides = {};
    const skipStems = new Set(["int_trim1", "leather", "leather2", "leather_3"]);
    const jobs = [];
    for (const image of parsedImages) {
      const stem = image.name?.split("/").pop().replace(/\.[^.]+$/, "").toLowerCase();
      if (!stem || skipStems.has(stem)) continue;
      const override = overrides[stem];
      if (!override) continue;
      jobs.push((async () => {
        const replaced = await fetch(override);
        if (!replaced.ok) throw new Error(`Remote skin texture fetch failed: ${stem} (${replaced.status})`);
        const blob = await replaced.blob();
        let w, h, data;
        if (stem === "ext_ao") {
          const ao = await decodeOpaqueAO(blob);
          if (!ao) throw new Error(`Remote skin AO decode failed: ${stem}`);
          w = ao.width;
          h = ao.height;
          data = ao.data;
        } else {
          // Byte-exact WebCodecs path first (no canvas premultiplication,
          // which rounds/loses RGB on semi-transparent AOBODY3 decal edges);
          // OffscreenCanvas fallback only where WebCodecs is unavailable.
          const exact = await decodeExactRGBA(blob).catch(() => null);
          if (exact) {
            w = exact.width;
            h = exact.height;
            data = exact.data;
          } else {
            try {
              const bmp = await createImageBitmap(blob);
              const maxD = textureLimit ?? 4096;
              const scale = Math.min(1, maxD / Math.max(bmp.width, bmp.height));
              w = Math.max(1, Math.round(bmp.width * scale));
              h = Math.max(1, Math.round(bmp.height * scale));
              const oc = new OffscreenCanvas(w, h);
              const ctx = oc.getContext("2d");
              ctx.drawImage(bmp, 0, 0, w, h);
              data = ctx.getImageData(0, 0, w, h).data;
              bmp.close();
            } catch {
              throw new Error(`Remote skin texture decode failed: ${stem}`);
            }
          }
        }
        if (image.srgb) engine.upload_remote_skin_rgba(skinId, image.index, w, h, data, false);
        if (image.linear) engine.upload_remote_skin_rgba(skinId, image.index + 4000, w, h, data, true);
      })());
    }
    // `Promise.all([])` anında çözülür; sıfır override'lı skinler (örn.
    // red-2) yine build edilir. Gerçek upload hatasında build'i işaretleme:
    // sonraki skin isteği başarısız dokuları yeniden deneyebilsin.
    await Promise.all(jobs);
    engine.build_remote_skin(skinId);
  })();
  remoteSkinPromises.set(skinId, task);
  try {
    await task;
  } finally {
    remoteSkinPromises.delete(skinId);
  }
}

export async function loadR35Car(engine, options = {}) {
  const assets = await loadAssets();
  const parsed = assets.parse();
  parsedImages ??= JSON.parse(parsed.images_json());
  // Malzemeler dokuları oluşturulurken bağlar: önce görüntüler, yazı atlası ve kadran dokuları yüklenir.
  const [fonts] = await Promise.all([loadDisplayFonts(), uploadImages(engine, assets, parsed, options.skinId)]);
  uploadHaloAtlas(engine);
  const specs = JSON.parse(car_display_specs());
  const prepared = specs.map((spec) => {
    engine.mark_car_display_texture(spec.textureId);
    const canvas = new OffscreenCanvas(spec.width, spec.height);
    const context = canvas.getContext("2d", { willReadFrequently: true });
    const font = spec.anchor === "STEER_13" ? fonts[1] : fonts[0];
    const display = { spec, textureId: spec.textureId, canvas, context, font, value: null };
    drawDisplay(engine, display, spec.initial);
    return display;
  });
  const build = engine.build_car(assets, parsed, options.skinId ?? undefined);
  const meta = JSON.parse(build.meta_json());
  dashDisplays = [];
  for (const { index } of meta.displays) dashDisplays[index] = prepared[index];
  pioneerNavTexId = meta.navTexture ?? -1;
  return { meshes: meta.meshes, drawBatches: meta.drawBatches, textures: meta.textures };
}

let dashDisplays = [];
let pioneerNavTexId = -1;
let pioneerCanvasCtx = null;

export function updatePioneerScreen(engine, sourceCanvas) {
  if (pioneerNavTexId < 0 || !sourceCanvas) return;
  const w = sourceCanvas.width || 384, h = sourceCanvas.height || 192;
  if (!pioneerCanvasCtx || pioneerCanvasCtx.canvas.width !== w || pioneerCanvasCtx.canvas.height !== h) {
    const oc = new OffscreenCanvas(w, h);
    pioneerCanvasCtx = oc.getContext("2d", { willReadFrequently: true });
  }
  pioneerCanvasCtx.clearRect(0, 0, w, h);
  pioneerCanvasCtx.drawImage(sourceCanvas, 0, 0, w, h);
  const rgba = pioneerCanvasCtx.getImageData(0, 0, w, h).data;
  engine.upload_car_rgba_texture(pioneerNavTexId, w, h, rgba);
}

// car-model.js wheelHaloAtlas: 64x64, 2x2 hücre; her hücrede yarıçaplı degrade halo + bulanık çekirdek.
const HALO_TEX_ID = 9500;
function uploadHaloAtlas(engine) {
  const canvas = new OffscreenCanvas(64, 64);
  const context = canvas.getContext("2d", { willReadFrequently: true });
  const centres = [[16, 16], [48, 16], [16, 48], [48, 48]];
  const coreColours = [[255, 255, 248], [255, 250, 14], [226, 255, 8], [143, 255, 233]];
  const haloColours = [[245, 35, 10], [255, 231, 6], [48, 255, 13], [70, 255, 220]];
  context.clearRect(0, 0, 64, 64);
  for (const [index, [x, y]] of centres.entries()) {
    const gradient = context.createRadialGradient(x, y, 0, x, y, 16);
    const colour = haloColours[index].join(",");
    gradient.addColorStop(0, `rgba(${colour}, .76)`);
    gradient.addColorStop(0.42, `rgba(${colour}, .46)`);
    gradient.addColorStop(0.72, `rgba(${colour}, .19)`);
    gradient.addColorStop(1, `rgba(${colour}, 0)`);
    context.fillStyle = gradient;
    context.fillRect(x - 16, y - 16, 32, 32);
    context.filter = "blur(1.12px)";
    context.fillStyle = `rgba(${coreColours[index].join(",")}, 1)`;
    context.fillRect(x - 4.8, y - 4.8, 9.6, 9.6);
    context.filter = "none";
  }
  // Model UVs extend down to V = -24. Use the repeating mipmapped sampler, even though the atlas is canvas-generated.
  engine.upload_car_rgba_linear(HALO_TEX_ID, 64, 64, context.getImageData(0, 0, 64, 64).data); // referans: NoColorSpace
}

function loadDisplayFonts() {
  const root = "/cars/bkxhm-nissan-gtr-21-rb-kit/fonts/";
  return Promise.all(["digital_big", "e92_mid"].map(async (name) => {
    const [imageFile, layout] = await Promise.all([fetch(root + name + ".png"), fetch(root + name + ".txt")]);
    if (!imageFile.ok || !layout.ok) throw new Error(`R35 gösterge yazı tipi yüklenemedi: ${name}`);
    const bitmap = await createImageBitmap(await imageFile.blob());
    const image = new OffscreenCanvas(bitmap.width, bitmap.height);
    const context = image.getContext("2d", { willReadFrequently: true });
    context.drawImage(bitmap, 0, 0);
    bitmap.close();
    const pixels = context.getImageData(0, 0, image.width, image.height);
    for (let i = 0; i < pixels.data.length; i += 4) {
      const brightness = Math.max(pixels.data[i], pixels.data[i + 1], pixels.data[i + 2]);
      pixels.data[i + 3] = Math.min(pixels.data[i + 3], brightness);
    }
    context.putImageData(pixels, 0, 0);
    const edges = (await layout.text()).trim().split(/\s+/).map((value) => Math.round(Number(value) * image.width));
    // The digital atlas has fixed-width cells. In particular, "1" occupies
    // only the two segments at the right edge. Centre the ink in the gear dial.
    const gearCenters = new Map();
    let digitTop = image.height;
    if (name === "digital_big") {
      for (const character of "0123456789NR") {
        const index = character.charCodeAt(0) - 32;
        const left = edges[index];
        const right = edges[index + 1];
        let min = right, max = left;
        for (let y = 0; y < image.height; y++) {
          for (let x = left; x < right; x++) {
            if (pixels.data[4 * (y * image.width + x) + 3] < 128) continue;
            if (character !== "N" && character !== "R") digitTop = Math.min(digitTop, y);
            min = Math.min(min, x);
            max = Math.max(max, x);
          }
        }
        if (max >= min) gearCenters.set(character, (min + max + 1) / 2 - left);
      }
    }
    // The bottom kPa row meets the LCD bezel. Use the blank top margin
    // of the source digits so their lower segments stay inside the panel.
    if (digitTop === image.height) digitTop = 0;
    return { image, edges, gearCenters, digitTop };
  }));
}

function drawDisplay(engine, display, value) {
  const text = String(value);
  if (text === display.value) return;
  display.value = text;
  const { spec, canvas, context, font, textureId } = display;
  context.clearRect(0, 0, canvas.width, canvas.height);
  const glyphs = Array.from(text, (character) => {
    const index = character.charCodeAt(0) - 32;
    const left = font.edges[index];
    return [left, font.edges[index + 1] - left];
  });
  if (glyphs.every(([left, width]) => Number.isFinite(left) && width > 0)) {
    const sourceWidth = glyphs.reduce((sum, [, width]) => sum + width, 0);
    const scale = Math.min((canvas.width - 12) / sourceWidth, canvas.height / font.image.height);
    let x = spec.align === "RIGHT" ? canvas.width - sourceWidth * scale - 6
      : spec.align === "CENTER" ? (canvas.width - sourceWidth * scale) / 2 : 6;
    if (spec.name === "GEAR" && font.gearCenters.has(text)) {
      x = canvas.width / 2 - font.gearCenters.get(text) * scale;
    }
    const height = font.image.height * scale;
    const y = (canvas.height - height) / 2 - (spec.name === "EVC_BOOST" ? font.digitTop * scale : 0);
    context.imageSmoothingEnabled = true;
    context.imageSmoothingQuality = "high";
    for (const [left, width] of glyphs) {
      context.drawImage(font.image, left, 0, width, font.image.height, x, y, width * scale, height);
      x += width * scale;
    }
  } else {
    context.font = "bold 204px monospace";
    context.textBaseline = "middle";
    context.textAlign = spec.align === "RIGHT" ? "right" : "center";
    context.fillStyle = "white";
    const x = spec.align === "RIGHT" ? canvas.width - 12 : canvas.width / 2;
    context.fillText(text, x, canvas.height / 2, canvas.width - 24);
  }
  engine.upload_car_rgba_texture(textureId, canvas.width, canvas.height, context.getImageData(0, 0, canvas.width, canvas.height).data);
}

// Keep the original indices even when the selected model lacks an anchor.
export function updateDigitalDash(engine, index, text) {
  const display = dashDisplays[index];
  if (display) drawDisplay(engine, display, text);
}
