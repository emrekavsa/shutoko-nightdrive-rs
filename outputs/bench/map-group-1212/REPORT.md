# Harita grup görünürlük optimizasyonu — kalıcı rapor (2026-12-12)

Kaynak: `/private/tmp/nd-mapvis*` + `/private/tmp/nd-mapfinal*` (bu klasöre arşivlendi).
Tezgâh: headed Chrome, 1440×810 @2, limit 120, 9 sn ısınma, maske dönüşümlü A/B (2,05 sn örnek).
Maske: `32768` = grup culling KAPALI, `0` = grup culling AÇIK (`renderer.rs:4543`).

## Shibaura PA (park, [-4789.1, 25.3, 8.8])

| Koşul | medyan fps | p50 | draw |
|---|---|---|---|
| mapvis, culling KAPALI | ~56,9 (58.6 / 58.1 / 55.9 / 55.7) | ~17,4 ms | 1329 |
| mapvis, culling AÇIK | ~59,2 (59.7 / 59.3 / 59.1 / 58.3) | ~17,0 ms | 537 |
| mapfinal, culling KAPALI | ~55,8 (57.0 / 56.1 / 55.1 / 55.6) | ~17,9 ms | 1329 (1511 bir örnekte) |
| mapfinal, culling AÇIK | ~56,9 (57.3 / 57.5 / 56.5 / 55.5) | ~17,4 ms | 537 |

CPU: ~0,4–0,5 ms (rahat). Sürüş sonrası final: kmh 0,1, cpuFrame p50/p95 3,6/4,4 ms.

## Tünel ([-3218.4, -21.9, 14255.2] override)

| Koşul | medyan fps | p50 | draw |
|---|---|---|---|
| mapvis, culling KAPALI | ~71,6 | ~14,0 ms | ~504–566 |
| mapvis, culling AÇIK | ~71,7 | ~13,9 ms | ~483–535 |
| mapfinal, culling KAPALI | ~64,2 | ~15,6 ms | ~504–552 |
| mapfinal, culling AÇIK | ~63,9 | ~15,6 ms | ~468–534 |

Sürüş sonrası final: kmh 71,7, cpuFrame p50/p95 2,9/3,7 ms.

## Sonuç

- Shibaura: draw call 1329 → 537 (%60 azalma), fps ~55,8 → ~56,9 (+%2). CPU büyük ölçüde rahatladı.
- Tünel: fps 64,2 → 63,9 — anlamlı kazanç YOK (tünelde grup sayısı az, culling iş yapmıyor).
- **Draw call düşüşü FPS'e aynı oranda yansımadı → darboğaz draw call sayısında değil, GPU'da.**
  Bir sonraki adım (FAZ 1.3): `gpu_profile_json` ile gerçek pass maliyetlerini çıkar; `scripts/bench.mjs`
  tezgâhı + `set_draw_mask` bitleriyle grup grup A/B (R35 opak=32, harita=1, gökyüzü=2, bulut=4,
  trafik=16, cam=64, bloom=128, composite+fxaa=256, fsr=512, ayna=4096).
- UYARI: mapvis↔mapfinal arası mutlak fps farkı (tünel ~71 vs ~64) makine yükü kaymasıdır;
  karşılaştırma yalnız aynı oturum içinde geçerli. Oturumlar arası mutlak sayı kıyaslama.

## Dosyalar

- `mapvis-park.log`, `mapvis-tunnel.log`, `mapfinal-park.log`, `mapfinal-tunnel.log`: ham A/B satırları
- `mapvis.mjs`, `mapfinal.mjs`: ölçüm senaryoları (aradaki tek fark sürüş sonrası bekleme/screenshot)
- `mapfinal-build.log`, `mapfinal-test.log`: `cargo test` + build kanıtı
- `full/`: tam boy ekran görüntüleri (maske 0 / 32768, park + tünel)
- `*-drive.png`, `*.small.png`: sürüş karesi + küçük önizlemeler
- Ekran görüntüleri (park-0 vs park-32768) piksel düzeyinde eşleşiyor: culling görseli bozmuyor.
