# Shutoko Nightdrive (Rust + wgpu portu)

Shutoko Nightdrive oyununun Rust + WebGPU (`wgpu`) portu. Three.js referansına
birebir sahne: SRP 0.9.3 haritası, R35 fiziği, trafik, gece/gündüz döngüsü.

## Gereksinimler

- Rust (stable) + `wasm-pack`
- Node.js (web arayüzü için)

## Çalıştırma

```sh
wasm-pack build --target web --out-dir web/pkg
npm --prefix web install
npm --prefix web run build
# ardından dist içeriğini statik sunucuyla yayınla (örn. :8781)
```

Geliştirme sunucusu ve testler için `scripts/` altına bak.

## Notlar

- İç render sabit 1920×1080, 4× MSAA.
- Trafik kuyruk/fren lambaları yalnız gece yanar (`daylight < 0.55`).
- `PORT-GAPS.md`: referanstan bilinen farklar.
