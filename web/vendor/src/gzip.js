import { inflate } from "pako";

// Tarayıcı DecompressionStream desteklemiyorsa (eski Safari/WebKit) pako ile
// aynı gzip çıktısını üretir. Girdi gzip değilse olduğu gibi döner.
let dsOk = typeof DecompressionStream !== "undefined";

export async function gunzip(bytes) {
  if (bytes[0] !== 0x1f || bytes[1] !== 0x8b) return bytes;
  if (dsOk) {
    try {
      return new Uint8Array(
        await new Response(new Blob([bytes]).stream().pipeThrough(new DecompressionStream("gzip"))).arrayBuffer(),
      );
    } catch {
      dsOk = false;
    }
  }
  return inflate(bytes);
}
