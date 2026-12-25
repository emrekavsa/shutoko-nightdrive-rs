# Rust portu: eksik/açık işler listesi (takip dosyası)

Tarih: 2026-12-12. Referans: `~/Projects/shutoko-nightdrive` (Three.js). Hedef: bu proje.
Yöntem: referans `src/main.js`'ten ulaşılan 124 modül çıkarıldı (kullanılmayanlar listede yok), her biri Rust karşılığıyla eşlendi. Durum anahtarı:

- `[ ]` yapılmadı / kodda karşılık bulunamadı
- `[~]` kısmen ya da kodu var, referansla yan yana doğrulanmadı
- `[?]` denetlenmedi, bilmiyorum
- `[x]` kapandı (kanıtıyla)

Güven notu: "kodda karşılık yok" derken Rust kaynağında anahtar kelime aradım. Yanlış negatif olabilir; maddeyi kapatmadan önce ilgili dosyaya bakın. Ayrıntılı geçmiş denetim: vault `projects/shutoko-nightdrive/Rust-Port-Checklist.md` (bu liste onu özetler, yerine geçmez).

## 1. Taşıma tamamlandı (bu oturum, kanıtlı)

- [x] Harita akışı, araç, sürücü, trafik yükleyicileri Rust'ta. JS referansla motor çağrı transkripti eşleşti (araç 515, sürücü 10, trafik 33 model + 579 batch + 259 doku hash'i).
- [x] Gamepad yoklaması Rust'ta (`src/gamepad.rs`, 400 rastgele yoklama JS ile eşleşti).
- [x] Rust varsayılan gamepad+müzik ayarı = Emre'nin JS ayarı (2026-12-12):
  steeringSpeed .18, speedSensitivity .13, deadzone .11, returnSpeed .77 (2026-12-25'e
  kadar .07 ve .6; diğerleri JS varsayılanıyla aynı); müzik `auto`. Gamepad varsayılanı artık
  `gamepad-tuning.js`'te, "Varsayılan" düğmesi de aynı değerlere döner.
  Doğrulama: temiz profilde localStorage'a aynen yazılıyor, build ✓.
- [x] Gamepad ≠ JS farkları kapatıldı (2026-12-12, satır-satır karşılaştırma):
  boşta kol artık klavyeyi kesmiyor (`pad.drive` null → klavye yolu; dokununca
  kol devralır, klavye gaz/fren maskesi bridge'de birleşir — JS ile aynı).
  Klavye yön biti (maske 64) artık yalnız A/D oklar/dokunmatikte set ediliyor
  (eskiden koşulsuzdu, kolun devralmasını engelliyordu). Race tuning + script_dt
  her karede canlı değerlerle gönderiliyor (reversal ?csp/?aga/varsayılan 3);
  `drive_step_gamepad` sabitleri (1.0/.35/.75) yerine gerçek ayarlar geçiyor.
  Yoklama/menü/navigate/update zaten birebir idi (400 yoklama testi).
  Çift direksiyon filtresi kaldırıldı: main.js artık echte `shapeGamepadSteering`
  (ölü bölge+gama) kullanıyor; hız/geri-dönüş/yumuşatma yalnız bridge'de (merkez
  çekiş hissi bundan geliyordu). Doğrulama: cargo 40 lib + test ✓, build ✓,
  klavye sürüş 71,8 km/h 0 hata; sanal kol (getGamepads override): başlık
  1.57→-1.07 + 39,4 km/h, 0 hata. Fiziksel kol hissi kullanıcıda doğrulanacak.
- [x] Three.js ve meshoptimizer bağımlılıkları kaldırıldı; eski JS fizik modülleri (10 dosya) çıkarıldı.

## 2. Görsel/render eksikleri (referansta çalışıyor, Rust'ta yok ya da şüpheli)

- [~] **Yan ve arka cam yağmuru + GlassRefraction geçişi (2026-12-13, bağlı ama kapı kapalı).** Referans: `glass-refraction.js` (scene.js:354, ana geçişten sonra), `glass-water.js`, `glass-rain.js` (4 ayrı cam paneli), `windscreen-drops.js`, `windscreen-particles.js`, `rain-screen*.js`. Rust: 6 panolu `glass_water.wgsl` (2048 atlas) + `glass_trace.wgsl` (1024) + `glass_trace_blur.wgsl` + `glass_trace_final.wgsl` (2048) + `glass_optics.wgsl` (proxy) + `glass_mip.wgsl` (tam zincir 12/11/12) + `glass_drops.wgsl` kurulu; `set_glass_water_frame` / `set_glass_trace_blades` / `set_glass_final_blades` tipli arayüzüyle gerçek silecek dilimi + pane ataleti her kadansta tampona yazılıyor (`bound: true`, canlı doğrulandı); `upload_glass_panes` araba yüklenirken pane tablosu (6 pane) + proxy çorbası (6510 indis) yüklüyor; pencere-açık kapısı gerçek açıklıklarla sim girdisinde; probe hazırlığı gerçek (`probe_ready`, 6-yüz turu); `drops-detail.png` gerçekten yükleniyor. Kapı tanısı `gateReady: true`, `GLASS_WATER_LIVE = false` korunuyor; geçici `true` validasyonunda 0 WebGPU hatası (`outputs/bench/glass-smoke-1213-live/`). Kalıcı açma için açık: referans A/B (şu an 8780 kapalı) + temiz-makine FPS kapısı + ön-cam görünüm onayı. Yağmur smoke: Rain override'ta `fading 0`, silecek `1`, ~50 bin canlı damla, 0 hata (`outputs/bench/glass-smoke-1213/`).
- [ ] **CSP RainFX gölge dizisi** (`webgpu/csp-rain-shadow.js`, 1024x1024x2 derinlik, 42 m ortografik). `rain3d.rs` içinde karşılık bulunamadı. Vault notu: referansın kendisi de bunu tam eşlememiş (native slice/projeksiyon açık).
- [ ] **Egzoz alevi**: referans gerçek DDS dokusu (`x0..x8.dds`) + `Kakimoto_N1_1` çapa + `SpotLight` kullanıyor. Rust: prosedürel `lamp_kind 15` shader'ı. (Checklist: açık.)
- [?] **Lens yığını** (`lens-stack.js`, `lens-post.js` 774 satır): referans motion blur + CSP lens kuruyor, DOF kapalı. Rust'ta PP filtre ve bloom var; lens/motion blur karşılığı denetlenmedi.
- [?] **Exposure reduction** (`webgpu/exposure-reduction.js`) ve `gpu-night-exposure.js`: Rust'ta GPU pozlama var (`exposure.wgsl`), referansla pozlama farkı ≈%0,5 ölçüldü (yalnız Daishi 19:10). Diğer sahneler açık.
- [~] **Gökyüzü / bulut / bloom** yan yana: yalnız birkaç saat/hava örneği sayısal eşleşti. Tam A/B açık.
- [~] **Yağmur sistemi**: Rain3D, RainHaze, puddle, splash, CarLightmap portlu; yan-yana senaryo doğrulaması yok. RainStreams/Streaks referansta devre dışı (port gerekmiyor).
- [x/gerekmez] TAAU (yalnız `?upscale=taau`, varsayılan FSR), SMAA (kimse import etmiyor), emissive overlay (2 kaynak, görünmez).

Açık görsel maddeler (checklist kodları): A3 dış kamera cam/tint, A4 cam optiği (IOR/film), A5 aynalar, B6 `corbonHOOD`, B7 araç aydınlatma parlaklığı ("çok karanlık" notu), B8 jant/lastik/fren dokuları, B10 plaka ve 5 şeffaf malzeme, C6 silecek+yağmur birikmesi.

## 3. Harita

- [~] D6/D21 tünel, açık yol, üst üste katlarda sürüş doğrulaması. İlk tur 2026-12-12:
  tünelde 72 km/h sürüşte siyah ekran/ışık patlaması yok, Heiwajima/Daishi PA
  renderları temiz (`outputs/bench/faz2-tour-1212/REPORT.md`, 9 kare, 0 hata).
  PA spawn'larında araç çit/gişe dibinde kalıyor (devir ~8000, hız 0) — manifest
  iki projede aynı, JS parity varsayıldı, yan-yana açık.
- [x] D11 harita ışıkları ve ışık konileri (2026-12-12, satır-satır): `world_lamps`
  JS `world-lighting.js` ile birebir eşleşti — koordinat, hücre/sayfa/hash arama,
  count döngüsü, ALWAYS_ON/güç (`1-daylight`, smoothstep iki tarafta aynı + ref
  testi), koni testi+smoothstep, Reinhard /8, kabin görünürlüğü çağrısı, GGX
  (F_Schlick/SmithCorrelated/D), Lambert/π. n/v dünya-uzayı, f0=0.04 (metalness
  hep 0), spec_on=foliage. Emissive tabanlar: yok→1.0, ALWAYS_ON/BLINK/RAINBOW→1.0,
  koşullu→0, koşulsuz→0.12 (DAY_WINDOW_FLOOR); roughnessMap manifestte 0/3150.
  Izgara çıktısı zaten `lightgrid-1212.txt` ile birebir. Tünel sürüş karelerinde
  keskin geçiş yok (faz2-tour). Referans: `outputs/bench/faz2-tour-1212/`. D12 harita sesleri/görünürlük.
- [x] D13 minimap (2026-12-12): formül birebir (240×140, scale .055, heading+π,
  kalibrasyon, ok). `minimap.png` stilize siyah rota haritası (havadan foto değil);
  canvas çıktısı doğrulandı (rota çizgileri + kırmızı ok). RS'te yalnız resimsiz
  fallback yok — resim pakette olduğundan ölü yol. Üst-üste-kat yön testi D6 ile
  açık.
- [~] D14 `shutoko-map.js`, `map-layers.js` satır satır (2026-12-12): katman 106/106 birebir;
  streaming yarıçap/slot/eşik/sRGB birebir; dedupe/atlas opt-in kapalılığı parity;
  animasyonlu emissive manifestte 0. 2 mikro-fark not edildi (akış-yön yumuşatma,
  portal-occlusion yükleme) + 1 kayıtlı sapma: 7 karışık-rank alias grubunda RS
  rankı korur, JS kanonik rankı yayar. Davranış değişikliği yok — JS yan-yana
  flicker karşılaştırması açık. Detay: `outputs/bench/faz2-map-1212.md`.
- [~] D4 2.810 doku: manifestte çözümsüz referans 0; 6+ canlı oturumda doku yükleme
  hatası yok; tur kareleri temiz. Tek-tek 2810 görsel = JS piksel kıyasına kaldı.
- [x] D7 şeffaf malzemeler (2026-12-12): Heiwajima PA bölgesine gidildi — cam cephe
  + mağaza vitrini (iç mekân görünüyor) düzgün blend, artefakt yok
  (`faz2-tour-1212/alpha01-*.png`, 4 yön). mat_heiwajima_alpha01 tek karoda
  (-24_24, 180 vert); mat_HF_TS_a 27 karoda, aynı kod yolu. JS yan-yana açık.
- [~] D10 `detailNormalMap`: kod yolu bağlı (UDN karışım + güç + RG-dönüşüm),
  6 malzeme (vexXenon tabelalar 475 karoda) turlarda düzgün görünüyor.
  Piksel-düzey JS kıyası açık.
- [~] Z-fighting (2026-12-12): tarayıcı girdileri iki tarafta da aynı (geometri,
  106/106 rank, offset formülü) → tarama sonucu aynı; TEK fark 7 karışık-rank
  alias grubu (D14'te kayıtlı). Canlı JS flicker karşılaştırması açık; ayrı
  tarama koşmaya gerek yok.
- [x] **Uzak spawn'lar**: 2026-12-12'de doğrulandı — daishi/heiwajima_n/yoyogi direkt
  yüklemede + menüden Shibaura→Daishi geçişinde `playing`, hata yok, araç spawn
  konumunda. Eski "drive_init kod 1" kaydı mevcut build'de üretilemiyor (çözülmüş).
  Kanıt: `scripts/spawn-probe.mjs`, `scripts/spawn-switch-probe.mjs`. R-sıfırlama +
  sürüş turu FAZ 2 görsel turuna taşındı.

## 4. Trafik

- [~] G1 enkaz (12 sn silme) bir Chrome örneğinde doğrulandı; G2 filo/sıra eşleşti; G4 trafik paneli denetlenmedi; G5 AI kararları, detay malzemeleri, aydınlatma; G6 roll işareti ölçüldü ama gözle doğrulanmadı.
- [ ] `traffic-planner` arayüzü hâlâ JS (ağırlıklı DOM).

## 5. Ses

- [ ] H2 harita ve trafik sesleri.
- [x] Spotify/cihaz müziği otomatik bağlanma (2026-12-12, Emre şikâyeti): her açılışta
  ayarlara girip elle bağlamak gerekiyordu. Kök neden: `/__music-helper` probu
  hiçbir RS sunucusunda yoktu (JS vite config'inde vardı), prob 404 yiyip sessizce
  ölüyordu. Çözüm: JS `shutoko-music-probe` middleware'i birebir portlandı
  (`web/vite.config.js`, yardımcı otomatik başlatma dahil, Origin 8781) + prob ucu
  yoksa/bozuksa doğrudan denemeye düşen istemci yedeği (`vendor/device-music.js`).
  Doğrulama: sıfır profille açılışta tıklamasız "Spotify'a bağlı", 0 hata.
- [ ] Ses oklüzyonu (`audioOcclusion`): Rust'ta yok, referans yalnız kısmen kullanıyor. Denetle.
- [~] FMOD sarmalayıcısı, `CabinAudio`, `ContactAudio`, silecek sesi JS'te. Hesap ve FMOD çağrıları iç içe; Rust'a taşımanın kazancı yok, gerekçesiyle JS'te kalacak. Bu oturumda yalnız iki küçük import değişti, ses headless sessiz modda dinlenmedi.

## 6. Arayüz ve girdi

- [ ] Araç kataloğu (`ui/car-catalog.js`): Rust'ta tek araç (R35), skin seçimi `preferences.js` içinde.
- [ ] Performans panelinde GPU timestamp pass satırları yok.
- [ ] Fiziksel Xbox kolu ile gerçek basış testi yapılmadı (Rust gamepad yoklaması sentetik veriyle doğrulandı).
- [ ] E5 120 FPS sınırı, E6 silecek 0 ayarı bağlı değil (checklist).
- [ ] F3 Pure High alanları (ambient 87, sun 64, fog 149, cloud density 200, ...) bağlı mı doğrulanmadı.

## 7. Performans (hedef 120 FPS, kalite düşmeden)

- [~] **Optimizasyon turu (2026-12-13, devam ediyor).** Yöntem: kare-içi GPU span + çift sayaçlı interleaved tezgâh (`scripts/bench-full.mjs`, rAF + __stats + span, gürültü aralıklı). Taban (park, kokpit, 1440×900@2): ~16,2 ms span. Kapananlar:
  - Kabin lamba görünürlüğü CPU ızgarası (`src/cabin_grid.rs`): pencere testleri fragmentten CPU'ya (top-32 + 8×6×10 ızgara + ay/güneş). ~-3,4 ms. Gece/gündüz A/B temiz.
  - Camda `world_lamps` yok (~-2,5 ms, PA + tünel A/B temiz).
  - EASU düz-alan kısayolu (~-0,3 ms, A/B temiz).
  - FSR 1.0 denetimi: birebir port (limit 0.1875, keskinlik 0.2, sıra FXAA→EASU→RCAS, gama tutarlı), sorun yok. FSR 2/3: büyük entegrasyon (hareket vektörleri + haftalar), ertelendi.
  - Trafik uzak kuadları denendi ve **geri alındı** (plakayı kapatıyordu); sade mesh ışığı kaldı.
  - Tezgâh dersi: tekil ölçümler ve rAF sayacı güvenilmez (tavan + ısınma); span + interleaved esas.

- [ ] **120 FPS hedefine ulaşılmadı.** FAZ 1 GPU raporu: `outputs/bench/gpu-faz1-1212.md` (2026-12-12).
  Pass tablosu (Shibaura, timestamp): main ~14 ms (%77), ayna ~2,3→1,8 ms, post ~2 ms,
  probe ~1 ms (10 Hz), exposure ~0. Çözünürlük fiti: ~13,6 ms piksel + ~5,5 ms sabit taban.
  Draw↔span korelasyonu YOK (draw kaldıracı kapandı). p95 ~36 ms = yük davranışı, bug değil.
  Ayna far 380→180 JS parity düzeltmesi uygulandı (mirror-pass −0,5 ms, 60 Hz korundu).
  Harita grup culling arşivi: `outputs/bench/map-group-1212/REPORT.md` (draw 1329→537, +~1 fps; tünelde yok).
  Kalan main fragment + taban için kırmızı çizgisiz kaldıraç bulunamadı.
- [ ] `cabin_visibility` (car.wgsl) ≈3 ms: kayıpsız adaylardan en büyüğü.
- [ ] J3 p50 ≤ 8,5 ms (gerçek GPU), J4 5 dakikalık sürüşte sıfır WebGPU hatası, J5 Windows'ta ölçüm.
- [ ] **Doku boyutu** (kullanıcı sordu, port sonrasına ertelendi): 1,17 GB; 30 kullanılmayan dosya (5 MB), 5 kopya grup (2 MB), 366 opak DXT3 → DXT1 (~35 MB), gzip oranı ~0,46. Diske yarayan 26 orijinal >2048 (255 MB) yüklenmiyor.

## 8. JS'te kalanlar (tarayıcı yapıştırıcısı mı, taşınabilir mi)

| Parça | Satır | Durum |
|---|---|---|
| `main.js` ana döngü, HUD, panel bağlama | 1.080 | Taşınabilir kısmı var (karar mantığı); DOM kalır. |
| FMOD sarmalayıcı + ses dosyaları | ~1.900 | Kalacak (FMOD JS API'si). |
| `pure-apps`, `environment`, panel/ui | ~1.000 | Veri tablosu + DOM; taşımanın kazancı yok. |
| `preferences`, `traffic-planner` | ~260 | DOM/localStorage. |
| `world-env`, `world-frame`, `clouds-v2` köprüleri | ~400 | Rust hesabını eski nesne şekline çeviren köprü; `pure-apps`/ppFilter JS olduğu sürece kalır. |
| Doku çözme (WebP, KTX2 worker, canvas) | ~400 | Zorunlu tarayıcı API'si. |

## 9. Geliştirme borçları

- [ ] Geçici draw-mask/profiler debug kodunu renderer'dan temizle; `window.__nd` DEV kancası, `dev-recorder.js` ve `?rec` bağlantısı (yalnız DEV).
- [x] DEV `?pos=` akışı onarıldı (2026-12-12, yalnız DEV, oyuncu etkisi yok): Oyna/R artık `__devSpawn` konumunu koruyor (önceden menü spawnına dönüyordu); startup `init_drive` hatası gerçek mesajla loading ekranında gösteriliyor (önce "Hata: undefined" + takılma). Yol-dışı `?pos=` → temiz hata ekranı (kod 1).
- [ ] Meshopt filtre yolları test edilmedi (şu an hiçbir varlık kullanmıyor).
- [ ] Piksel piksel referans karşılaştırması yok (transkript + ekran görüntüsüyle doğrulandı).
- [ ] Vault notları (`Rust-Port-Checklist.md`, `Last-Session.md`, Threads, receipt) bu oturumun işleri için güncellenmedi. `Last-Session.md` 3.061 karakter, sınır 3.000: `python3 beyin.py companion-compact` önerildi.
- [ ] Hiçbir şey commit edilmedi, proje git deposu değil (silinen dosyaların yedeği scratchpad'de).

## Performans ölçümü (2026-12-12, Browser paneli, 2048×1536)
- Taban ≈ 19 ms (≈ 51 FPS), GPU'ya bağlı; CPU 0,3 ms. Makine yüküne göre 19–26 ms oynar, karşılaştırmalar aynı oturumda yapılmalı.
- Sahne çizimi ≈ 10 ms: araç opak ≈ 4,5, cam ≈ 3, harita ≈ 1,6. Aynalar ve son işlem ≈ 0–2 ms.
- Kabin ışık görünürliği (`cabin_visibility`) ≈ 3 ms; asıl maliyet `world_lamps` içindeki lamba başı çağrıda (kapatınca ≈ −8 ms, güneş/ay terimi ≈ 0).
- Denenen, kazanç YOK (geri alındı): araç derinlik ön geçişi (Equal), cabin_visibility döngü açma + erken çıkış.
- Açık fikirler: lamba görünürlüğünü piksel başına bir kez hesaplamak (API değişimi car/driver.wgsl), kabin içi lamba listesini CPU'da süzmek.
- **JS referans karşılaştırması (aynı pane, aynı oturum, 2026-12-12):** JS 16,8 ms (≈60 FPS, JS paneli: ana kamera GPU 13,8 ms, aynalar GPU 5,5 ms) — Rust 23,9 ms (≈42 FPS). Rust GPU'da JS'ten ~7 ms yavaş: port kaynaklı regresyon. Algoritma (cabin_visibility, receiver seçimi) JS ile aynı; fark başka yerde (draw call/pipeline/MSAA çözümü/alan başına maliyet) aranmalı.
- **Regresyon aramasının ilk turu (JS'te aynı parçalar kapatılarak, aynı pane):** JS araç kapalı → 15,3 → 8,3 ms (tavan; araç ≥ 7 ms, Rust araç ≈ 7,5 ms: eşit). JS harita ≈ 2,2 ms (Rust 1,6). JS gökyüzü ve bulut ≈ 0 (Rust ile aynı). Yani fark araç/harita/gökyüzünde DEĞİL; kalan "diğer" kısımda (aynalar, MSAA çözümü, bloom/son işlem, sabit geçiş maliyeti). 8,3 ms ekran tavanı yüzünden ikisinde de alt sınır görülemiyor. Rust'ın timestamp profilleyicisi bu makinede anlamsız değer veriyor (her geçiş ≈ 19 ms).
- **DÜZELTME (aynı gün, sakin makine oturumu):** önceki "Rust JS'ten 7 ms yavaş" sonucu makine yükü kaymasıydı (24 ms ölçümü yüklü döneme denk geldi). Sakin dönemde Rust 16,6–17,0 ms, JS 16,0–16,8 ms: **paritede**. Kabin aydınlatması (cabin_visibility, lamba başına) kapatılınca Rust 11,7–12,5 ms, JS ≤8,8 ms (tavan); maliyeti iki tarafta da var (~4–8 ms). Yani port regresyonu yok; 120 FPS için iki sürümde de ortak yük (kabin ışık görünürlüğü ≈ 4–8 ms + araç) küçültülmeli. Ölçümde makine yükü ±%50 oynuyor: karşılaştırma yalnız art arda aynı dakikada geçerli.
