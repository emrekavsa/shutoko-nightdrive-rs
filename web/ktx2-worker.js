// Basis Universal (ETC1S/UASTC) KTX2 → BC7 / RGBA32 çözücü. Three.js KTX2Loader'ın çalışan koduyla aynı transcoder çağrıları.
let basis;
const BC7_M5 = 7, RGBA32 = 13;

self.onmessage = async ({ data }) => {
  try {
    if (data.type === "init") {
      importScripts(data.script);
      const wasmBinary = await (await fetch(data.wasm)).arrayBuffer();
      basis = await new Promise((resolve) => {
        const module = { wasmBinary, onRuntimeInitialized: () => resolve(module) };
        // eslint-disable-next-line no-undef
        BASIS(module);
      });
      basis.initializeBasis();
      self.postMessage({ type: "ready" });
    } else if (data.type === "transcode") {
      const result = transcode(data.bytes, data.bc);
      self.postMessage({ type: "done", id: data.id, ...result }, [result.data.buffer]);
    }
  } catch (error) {
    self.postMessage({ type: "error", id: data.id, message: String(error?.message ?? error) });
  }
};

function transcode(bytes, bc) {
  const file = new basis.KTX2File(new Uint8Array(bytes));
  try {
    if (!file.isValid()) throw new Error("Geçersiz KTX2 dosyası");
    const hasAlpha = file.getHasAlpha();
    const width = file.getWidth(), height = file.getHeight(), levels = file.getLevels();
    const layers = file.getLayers() || 1;
    if (!width || !height || !levels) throw new Error("Geçersiz KTX2 dokusu");
    const format = bc ? BC7_M5 : RGBA32;
    if (!file.startTranscoding()) throw new Error("KTX2 startTranscoding başarısız");
    const mips = [];
    let first = null;
    for (let mip = 0; mip < levels; mip++) {
      const info = file.getImageLevelInfo(mip, 0, 0);
      if (mip === 0) first = levels > 1 ? [info.origWidth, info.origHeight] : [info.width, info.height];
      const dst = new Uint8Array(file.getImageTranscodedSizeInBytes(mip, 0, 0, format));
      if (!file.transcodeImage(dst, mip, 0, 0, format, 0, -1, -1)) throw new Error("KTX2 transcodeImage başarısız");
      mips.push(dst);
    }
    void layers; void hasAlpha;
    const total = mips.reduce((s, m) => s + m.byteLength, 0);
    const data = new Uint8Array(total);
    let offset = 0;
    for (const m of mips) { data.set(m, offset); offset += m.byteLength; }
    return { w: first[0], h: first[1], mips: levels, bc7: bc, data };
  } finally {
    file.close();
    file.delete();
  }
}
