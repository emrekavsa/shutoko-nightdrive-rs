# FAZ 1 — Gerçek GPU pass maliyetleri (2026-12-12, interim)

Hedef: draw call düşüşü FPS'e yansımadı → yanlış darboğazda vakit kaybetmemek için
gerçek GPU sürelerini çıkar. Tezgâh: `scripts/bench.mjs` (interleaved base, medyan,
gürültü aralığı) + `gpu_profile_json` (timestamp-query, Chrome/Metal begin-collapse
düzeltmeli) + `?render=WxH` (ölçüme özel, ürüne dokunmaz).

Makine: Apple Metal 3, headed Chrome 158, 1440×810 @2, internal 1920×1200, limit 0 (uncapped).
UYARI: 40 dk'lık seans boyunca base 53,2 → 50,8 fps geriledi (ısıl yük kayması).
Karşılaştırma yalnız aynı oturum içi interleaved deltalar üzerinden geçerli.

## 1. Pass tablosu (Shibaura park, `nd-prof`, 2 örnek)

| Pass | @380 (önce) | @180 (sonra) |
|---|---|---|
| `_gpu-span` | 18,2 | 17,7–17,9 |
| `main-pass` | 13,9–14,1 | 13,4–13,5 |
| `mirror-pass` | 2,2–2,3 (n=1) | 1,8–1,9 (n=1–2) |
| post zinciri (easu+composite+bloom+rcas+fxaa) | ~2,0 | ~2,0 |
| `reflection-probe-prefilter` | 0,3–1,8 (10 Hz) | 0,4–0,5 |
| `gpu-auto-exposure` | ~0,0 | ~0,0 |

Ana bulgu: **main-pass ~14 ms = karenin %77'si.** Aynalar ~2, post ~2, probe ~1.

## 2. Çözünürlük ölçeği (fragment mı, vertex mi?)

| Internal | base fps | frame | span | main |
|---|---|---|---|---|
| 1920×1200 (2,30 Mpx) | ~50,8 | 19,8 ms | 19,1 | 15,6 |
| 960×540 (0,52 Mpx) | ~118 | 8,5 ms | 8,5 | 5,1 |
| 320×180 (0,058 Mpx) | ~163 | 6,1 ms | 6,0 | 3,6 |

Fit (span): **~13,6 ms piksel-ölçekli + ~5,5 ms sabit taban.**
Taban = vertex işleme + pass/bin maliyeti + present + CPU. MSAA 4× ve PBR kalite
kilitli olduğundan piksel tarafında kırmızı çizgisiz kaldıraç YOK.

## 3. Grup A/B (aynı oturum içi, 4 tur → en güvenilir)

`gpu-full-1212` (4 rounds, base gürültü ±2,5 fps):

| Kapatılan | Δfps | Δspan | Δmain | p95 notu |
|---|---|---|---|---|
| harita opak (1) | **+13,6** | −4,4 ms | −5,4 ms | p95 34 (hitch sürüyor) |
| R35 opak (32) | +6,5 | +0,2 | −0,1 | **p95 36→21 (hitch bitti)** |
| trafik (16) | +3,5 | −1,7 ms | −1,1 ms | p95 36 (sürüyor) |
| aynalar (4096) | +4,0 | +1,2 | +0,2 | **p95 36→22 (hitch bitti)** |

Önceki turlar (2'şer round): harita +14,3/+4,7/+2,6 · ayna +10,1/+3,8/+8,5 ·
trafik +9,0/+3,1 · R35 +2,7. İşaret hep pozitif, büyüklük makine yüküyle oynuyor.
En stabil kaldıraç: **aynalar** (4 ölçümde de ilk 2'de).

Maske-off, pikselleri gökyüzüne bıraktığı için ALT SINIR ölçer (gerçek grup
maliyeti ≥ ölçülen). Bu yüzden harita +13,6 bile muhafazakâr tarafta.

## 4. Draw call ↔ GPU ilişkisi (ÖLDÜ)

`gpu-full-1212` ham örnekleri: draws 342 iken span 13,9–20,5; draws 919 iken
16,8. **Korelasyon yok.** Per-draw maliyeti ≈ 0. Grup culling (1329→537 draws,
+1 fps) ve karo-arası batching bu veriyle KAPANDI: CPU zaten 0,5 ms, GPU
draw sayısına duyarsız. (Detay: `map-group-1212/REPORT.md`.)

## 5. p95 hitch = yük davranışı, bug değil

p95 ~36 ms ≈ 2× p50. R35 veya aynalar kapatılınca p95 21–22'ye düşüyor =
compositor deadline kaçırma (aşırı yükte kuyruk), periyodik iş değil.
Yük düşünce kendiliğinden düzeliyor; ayrı av YOK.

## 6. Uygulanan parity düzeltmesi: ayna far 380 → 180

- Kaynak: JS `render-budget.js` High `mirrorFar: 180` (+rate 30). RS 380 uydurmaydı.
- Kırmızı çizgi: ayna 60 Hz + kalite korundu (rate'e dokunulmadı, yalnız far).
  Probe zaten 180 + 10 Hz = JS ile birebir (doğrulandı, dokunulmadı).
- Güvenlik: RS gökyüzü fullscreen üçgen (far-bağımsız) + JS de gökyüzünü ayrı
  2400 far ile çiziyor → 180 far gökyüzünü kesmez. Kokpit ekran görüntüsü
  (`mirror-far-180/cockpit-180.png`): aynalarda içerik var, FPS 56.
- Ölçüm: mirror-pass 2,3 → 1,8 ms (~−0,5 ms), span −0,4 ms. Mütevazı ama
  risksiz ve referansla birebir.
- Açık: JS (8782) ile yan-yana uzak-içerik karşılaştırması (JS dev kapalıydı).

## 7. JS batching karşılaştırması (FAZ 1.2 → hüküm)

- JS `StaticMapBatch`: karo başına frustum-cull + AYNI malzemenin bitişik index
  aralıklarını tek `drawIndexed`'te birleştirir (`updateStaticRanges`).
  `NativeMapBatch`: aynı pass içinde statik aralıklarla çizer.
- RS: karo başına 1 bundle (grup başına draw), kısmi karoda grup-bundle'ları.
- Hüküm: §4 kanıtıyla draw birleştirmenin FPS getirisi ~0 (CPU 0,5 ms, GPU
  draw-duyarsız). Karo-arası mega-buffer = büyük refactor + ~0 kazanç →
  **ertelendi, kanıtıyla.** Karo-içi bitişik aynı-malzeme birleştirme de
  `base_vertex` farkı yüzünden index-rewrite gerektirir, aynı gerekçeyle değmez.

## 8. S024 iç boyut hükmü

RS 1920×1200 (16:10 aspect-doğru), JS sabit 1920×1080. 16:10 ekranda %11 fazla
piksel gerçek ama aspect'i doğru tutuyor; JS 16:10'da anamorfik esnetiyor.
Tasarım kararı olarak KORUNDU (birebir ≠ bozuk aspect'i kopyalamak).
`?render=1080` ölçüm anahtarı duruyor.

## 9. FAZ 1.6–1.9 kapanış (2026-12-12, kod değişikliği yok)

- **Işık ızgarası (1.6):** `scripts/lightgrid-check.mjs` — 20.636 lamba ile referans
  `buildWebGpuLightGrid` vs vendored kopya: meta + 2.697.144 float **birebir aynı**
  (`outputs/bench/lightgrid-1212.txt`: IDENTICAL). Rust'a giden tampon JS ile aynı.
  Faz 6'da Rust'a taşınırken bu script tampon kıyas standardı olacak.
- **Kopya/target taraması (1.9):** kare başına koşulsuz kopya YOK (car-wetness,
  windscreen-sim, rain3d yağmur-kapılı; probe 10 Hz; exposure yalnız debug).
  Ölü `headlight-shadow-pass` (`if false`) + 512² shadow dokusu yalnız açılış
  maliyeti (~MB mertebesi); frame_bgl binding 6 + map.wgsl `t_shadow` bildirimiyle
  örülü olduğundan söküm layout riski > kazanç → dokunulmadı, kayıtlı.
- **Fragment/post (1.7–1.8):** post zinciri ~2 ms, ana darboğaz değil; derin JS
  post-parity karşılaştırması Faz 4'ün işi (roadmap). Toggles: bloom/composite/
  fxaa/fsr gürültü bandında, ssao tek turda +7 fps (izlenecek).
- **Sonuç:** FAZ 1 ölçüm hedefi kapandı. Kırmızı çizgisiz kaldıraç yok;
  120 Hz yolu = main fragment (PBR+MSAA) + 5,5 ms taban, ikisi de kilitli/kırmızı
  çizgili. Bu rapor Faz 2+ kararlarının dayanağı.

## Sonraki

- Ayna rate (60 Hz) kırmızı çizgi → dokunulmaz. JS yan-yana (8782) ilk fırsatta.
- Tezgâh iyileştirmeleri kalıcı: profiler poll-until-frames, draws/tiles/traffic
  sütunları, `lightgrid-check.mjs`, `?render=` merdiveni.

- Mirror/probe: far parity tamam; rate (60 Hz) kırmızı çizgi → dokunulmaz.
- Kalan ~13 ms main-pass fragmenti ve ~5 ms taban için kırmızı çizgisiz
  kaldıraç bulunamadı → FAZ 1 ölçüm hedefi tamam, kalan iş FAZ 2+ (harita/ışık
  içerik parity'si) ve 120 Hz yol haritası için bu rapor referans olacak.
- Tezgâh iyileştirmeleri (kalıcı): profiler poll-until-frames, draws/tiles/
  traffic sütunları `scripts/bench.mjs`'e işlendi.
