// Three.js'in yerine geçen küçük veri kapları. Hesap Rust'ta; burada yalnız alan adları (r/g/b, x/y/z) ve
// referans arayüzünün kullanılan yüzeyi korunur (pure-apps, ppFilter, bulutlar, main.js okur).
export class Color {
  constructor(r = 1, g = 1, b = 1) {
    if (g === undefined || (typeof r === "number" && arguments.length === 1)) { this.r = this.g = this.b = 1; this.setHex(r); return; }
    this.r = r; this.g = g; this.b = b;
  }
  set(r, g, b) { this.r = r; this.g = g; this.b = b; return this; }
  setRGB(r, g, b) { this.r = r; this.g = g; this.b = b; return this; }
  // Three.js `Color(hex)` sRGB → doğrusal çevirir (ColorManagement açıkken); aynı eğri.
  setHex(hex) {
    const lin = (v) => (v < 0.04045 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4));
    this.r = lin(((hex >> 16) & 255) / 255); this.g = lin(((hex >> 8) & 255) / 255); this.b = lin((hex & 255) / 255);
    return this;
  }
  fromArray(a) { this.r = a[0]; this.g = a[1]; this.b = a[2]; return this; }
  copy(c) { this.r = c.r; this.g = c.g; this.b = c.b; return this; }
}
export class Vector2 {
  constructor(x = 0, y = 0) { this.x = x; this.y = y; }
  set(x, y) { this.x = x; this.y = y; return this; }
}
export class Vector3 {
  constructor(x = 0, y = 0, z = 0) { this.x = x; this.y = y; this.z = z; }
  set(x, y, z) { this.x = x; this.y = y; this.z = z; return this; }
  fromArray(a) { this.x = a[0]; this.y = a[1]; this.z = a[2]; return this; }
  copy(v) { this.x = v.x; this.y = v.y; this.z = v.z; return this; }
  length() { return Math.hypot(this.x, this.y, this.z); }
  normalize() { const l = this.length() || 1; this.x /= l; this.y /= l; this.z /= l; return this; }
  multiplyScalar(k) { this.x *= k; this.y *= k; this.z *= k; return this; }
}
export class Vector4 {
  constructor(x = 0, y = 0, z = 0, w = 1) { this.x = x; this.y = y; this.z = z; this.w = w; }
  set(x, y, z, w) { this.x = x; this.y = y; this.z = z; this.w = w; return this; }
}
// Kamera: yalnız konum + bakış yönü (Rust kamerasının yansıması).
export class CameraProxy {
  constructor() { this.position = new Vector3(); this.direction = new Vector3(0, 0, -1); }
  lookAt(x, y, z) {
    const dx = x - this.position.x, dy = y - this.position.y, dz = z - this.position.z, l = Math.hypot(dx, dy, dz) || 1;
    this.direction.set(dx / l, dy / l, dz / l);
  }
  updateMatrixWorld() {}
  getWorldPosition(out) { return out.copy(this.position); }
  getWorldDirection(out) { return out.copy(this.direction); }
}
export const hemisphereLight = (sky, ground, intensity) => ({ color: new Color().setHex(sky), groundColor: new Color().setHex(ground), intensity, position: new Vector3() });
export const directionalLight = (hex, intensity) => ({ color: new Color().setHex(hex), intensity, position: new Vector3() });
export const fogExp2 = (hex, density) => ({ color: new Color().setHex(hex), density });
