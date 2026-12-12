# D14 satır-satır: shutoko-map.js + map-layers.js → Rust (2026-12-12)

## map-layers.js → map_layers.rs: BİREBİR
- 106/106 rank girdisi script ile doğrulandı (0 fark, 0 eksik).
- Formül: factor=-rank, units=-2rank iki tarafta da aynı (`renderer.rs:1654` + shader depth bias).

## Malzeme sistemi: eşdeğer + 1 sapma
- `equivalentMapMaterials` ↔ `canonical_materials`: atlama koşulları aynı
  (transparent/depthWrite/blendMode/animation), imza aynı (isWireCutout,
  isFoliage, mat_line+alphaTest, rainRoad, name-siz properties).
- **Sapma (kayıtlı, koda dokunulmadı):** RS imzaya `layer_rank` ekler, JS eklemez.
  Manifestte imzası çakışıp rankı farklı 7 grup var (516 alias grubundan):
  jimen_02(3)/_sh(0), mj_deguchi(1)/_y(0), tnl_box tama_lgt1(2)/kuko_n(0),
  tnl_box lgt1(1)/diğerleri(0), mj_honsen(1)/_y(0), ya_bunki_2_s(1)/.001(0),
  mat_collision_mesh(1)/tokyu(0). JS kanonik (düşük id) rankı hepsine uygular,
  RS her birine kendi rankını verir.
- Hüküm: rank tablosu geometri-taraması niyetidir; JS kaybı aliasing yan etkisi
  gibi duruyor. Kanıt görseli olmadan (JS kapalı) davranış değiştirilmedi —
  "tahminle düzeltme" yasağı. JS açılınca bu 7 yüzeyde yan-yana flicker
  karşılaştırması yapılacak. Tünel tur kareleri temiz.

## Streaming politikası: eşdeğer (2 mikro-fark not edildi)
- Yarıçaplar: want 1050 / keep 1125 (JS high 900+150 / +75) ✓, collision 200 ✓,
  refresh eşiği 64 ✓, slot 4 ✓, collisionReady(70)/roadReady(35) JS-köprü tarafında.
- Mikro-fark 1: JS akış-yön önceliği yumuşatılmış hız vektörü (flowX/flowZ,
  k=min(1,dt*2)), RS anlık heading×işaret. Sabit sürüşte eşit; viraj/geçişte
  sıralama farklı olabilir — görsel etkisi beklenmez, kod değişikliği yok.
- Mikro-fark 2: JS tünel-portalı konservatif occlusion ile >150 m adayları
  yüklemez (fail-open); RS hepsini yükler (derinlikte elenir, yalnız vertex
  maliyeti). Sıfır görsel riskli küçük kazanç adayı — ölçülmeden eklenmedi.

## Doku yolu
- sRGB ataması birebir (map/detail/emissive!linear → srgb; normal/detay-normal → linear).
- `?dedupe=1` JS'te de kapalı (ölçüde kazanç yok) → RS dedupe-suzluğu parity.
- `?atlas=N` pilot, varsayılan kapalı → RS'te yokluğu parity. Texture-array
  batching yalnız çizim-birleştirme (FAZ1: draw duyarsız) → port dışı.
- Animasyonlu emissive (`animation.flags&16`): manifestte 0 malzeme → ölü yol.
