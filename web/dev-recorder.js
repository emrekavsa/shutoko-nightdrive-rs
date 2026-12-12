// Yalnız geliştirme: yükleyicilerin motora yaptığı çağrıları kaydeder (JS ↔ Rust yükleyici karşılaştırması için).
const fnv = (bytes) => { let h = 0xcbf29ce484222325n; for (const b of bytes) { h ^= BigInt(b); h = (h * 0x100000001b3n) & 0xffffffffffffffffn; } return h.toString(16); };
const digest = (v) => {
  if (ArrayBuffer.isView(v)) return `T${v.constructor.name}:${v.length}:${fnv(new Uint8Array(v.buffer, v.byteOffset, v.byteLength))}`;
  if (typeof v === "number") return Number.isInteger(v) ? v : Math.fround(v);
  return v;
};
export function recordEngine(engine, label) {
  const log = (window.__rec ??= {})[label] = [];
  return new Proxy(engine, {
    get(target, key) {
      const value = target[key];
      if (typeof value !== "function" || typeof key !== "string") return value;
      return (...args) => {
        const out = value.apply(target, args);
        log.push([key, args.map(digest)]);
        return out;
      };
    },
  });
}
