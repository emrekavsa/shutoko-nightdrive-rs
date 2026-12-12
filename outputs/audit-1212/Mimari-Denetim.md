# Shutoko · Mimari denetim · 12 Aralık 2026

JS = shutoko-nightdrive, RS = shutoko-nightdrive-rs. Satırlar inceleme anındaki kaynak konumları. Bu rapor statik denetimdir. “Var” yalnız belirtilen sözleşmenin kodda karşılığını ifade eder. “Açık” çalışırken ölçüm veya ek izleme gerektirir. “JS” yerel JavaScript sorumluluğudur. “Fark” davranış veya yöntem ayrılığıdır. Her fark hata sayılmaz. Kapsam, S001–S034 ve güncel proje kararları ile aşağıdaki ek uygulama kararlarıdır. Alttaki modül dizini işlev eşitliği kanıtı değildir.

**97 denetim satırı** · Fark 14, Var 37, JS 12, Açık 31, Süreç 3

## Görüntü, zaman ve GPU

|Durum|Karar|JS|RS|Bulgu ve açık kontrol|
|---|---|---|---|---|
|Fark|S024 İç boyut|[src/scene.js:1506](/Users/emrekavsa/Projects/shutoko-nightdrive/src/scene.js#L1506)|[web/main.js:142](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/web/main.js#L142)|JS sabit 1920×1080. RS auto genişliği 1920 tutar. 16:10 için %11,1 fazla iç piksel. 16:9 testini açıklamaz. Aynı kamerada render=1080 ile kontrol et.|
|Var|Ana sahnede 4× MSAA|[src/scene.js:265](/Users/emrekavsa/Projects/shutoko-nightdrive/src/scene.js#L265)|[src/renderer.rs:9](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/renderer.rs#L9)|İki yolda da 4 örnek. Aynaları ayrı değerlendir.|
|Fark|S020 Ayna hedefi|[src/render-budget.js:25](/Users/emrekavsa/Projects/shutoko-nightdrive/src/render-budget.js#L25)|[src/renderer.rs:10](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/renderer.rs#L10)|JS High 30 Hz, RS hedefi 60 Hz. Kullanıcı 60 istediği için JS değerini körlemesine geri alma.|
|Fark|Ayna görüş mesafesi|[src/car-model.js:1761](/Users/emrekavsa/Projects/shutoko-nightdrive/src/car-model.js#L1761)|[src/renderer.rs:4947](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/renderer.rs#L4947)|JS High 180 m, RS projeksiyonu 380 m. Gerçek görünen karo ve çizim sayısını karşılaştır.|
|Fark|Ayna takvimi|[src/render-budget.js:31](/Users/emrekavsa/Projects/shutoko-nightdrive/src/render-budget.js#L31)|[src/renderer.rs:4881](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/renderer.rs#L4881)|RS 12 ms üstünde olağan işleri kare başına bire indirir. Üçü görünür ve sürekli 60 FPS ise toplam 60 iş/sn, eşit dağılımda ayna başına yaklaşık 20. Geri dönen yüzeyler istisna.|
|Var|Ayna yüzeyleri|[src/car-model.js:1104](/Users/emrekavsa/Projects/shutoko-nightdrive/src/car-model.js#L1104)|[src/renderer.rs:2363](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/renderer.rs#L2363)|RS iç 512×171 ve yan 384×274. Optik hizalama açık.|
|Var|Kokpit dışı ayna eleme|[src/car-model.js:1737](/Users/emrekavsa/Projects/shutoko-nightdrive/src/car-model.js#L1737)|[src/renderer.rs:4884](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/renderer.rs#L4884)|RS kokpit kontrolü ve görünürlük testi var.|
|Var|S009 S021 WebGPU|[src/webgpu/scene.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/webgpu/scene.js#L1)|[src/renderer.rs:7](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/renderer.rs#L7)|WASM ve wgpu. Three.js zorunlu paket değil.|
|Var|120 seçimi|[src/frame-timing.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/frame-timing.js#L1)|[web/main.js:279](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/web/main.js#L279)|Seçim start_loop satır 1069 ve değişim 453 ile bağlı. Gerçek 120 FPS kanıtı yok.|
|JS|Kare koordinasyonu|[src/main.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/main.js#L1)|[web/main.js:1069](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/web/main.js#L1069)|Zamanlayıcı browser_loop.rs ve frame_clock.rs içinde. browserFrame hâlâ JS.|
|Var|CPU dağılımı|[src/frame-timing.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/frame-timing.js#L1)|[src/frame_clock.rs:34](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/frame_clock.rs#L34)|Kayan örnekler. GPU süresini bundan türetme.|
|Var|FSR 1.0|[src/webgpu/fsr.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/webgpu/fsr.js#L1)|[src/renderer.rs:5723](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/renderer.rs#L5723)|EASU ve RCAS geçişleri var. Kenar keskinliği açık.|
|Var|FXAA|[src/webgpu/fxaa.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/webgpu/fxaa.js#L1)|[src/renderer.rs:6050](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/renderer.rs#L6050)|FXAA çıktısı EASU girdisi.|
|Açık|SSAO|[src/webgpu/ssao.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/webgpu/ssao.js#L1)|[src/shaders/bloom_post.wgsl:290](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/shaders/bloom_post.wgsl#L290)|RS High 16 örnek. JS profilini ve geçiş sırasını ölç.|
|Açık|Islak yol SSLR|[src/webgpu/sslr.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/webgpu/sslr.js#L1)|[src/renderer.rs:2743](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/renderer.rs#L2743)|Detay dokusu bağlı. Kuru ve ıslak izleri karşılaştır.|
|Açık|Pozlama|[src/webgpu/exposure-reduction.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/webgpu/exposure-reduction.js#L1)|[src/shaders/exposure.wgsl:1](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/shaders/exposure.wgsl#L1)|GPU kodu var. Histogram ve adaptasyon zamanı açık.|
|Açık|Lens ve hareket bulanıklığı|[src/webgpu/lens-post.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/webgpu/lens-post.js#L1)|[src/renderer.rs:2739](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/renderer.rs#L2739)|Motion blur hattı var. Tüm lens zinciri için yeterli kanıt yok.|
|Açık|S022 Irradiance geri alımı|[src/render-budget.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/render-budget.js#L1)|[src/renderer.rs:4876](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/renderer.rs#L4876)|Dinamik probe var. Eski bake denemesinin yeniden devreye girdiğine kanıt yok.|

## Harita ve ışık

|Durum|Karar|JS|RS|Bulgu ve açık kontrol|
|---|---|---|---|---|
|Var|S002 SRP|[src/shutoko-map.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/shutoko-map.js#L1)|[web/main.js:181](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/web/main.js#L181)|Güncel hedef 0.9.3. Eski 0.9.1 kaydı tarihsel. Veri ağacını aşağıda kontrol et.|
|JS|Minimap|[src/shutoko-map.js:1075](/Users/emrekavsa/Projects/shutoko-nightdrive/src/shutoko-map.js#L1075)|[web/main.js:204](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/web/main.js#L204)|Manifest kalibrasyonu ve Canvas JS. Üst üste katlarda yön testi açık.|
|Var|Doku üst sınırı|[src/shutoko-map.js:348](/Users/emrekavsa/Projects/shutoko-nightdrive/src/shutoko-map.js#L348)|[src/map_stream.rs:88](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/map_stream.rs#L88)|High 2048 LOD seçimi. Gerçek GPU formatları ayrı.|
|Açık|Görünür aralık çizimi|[src/webgpu/native-map-draw.js:56](/Users/emrekavsa/Projects/shutoko-nightdrive/src/webgpu/native-map-draw.js#L56)|[src/renderer.rs:4466](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/renderer.rs#L4466)|RS indeks aralığı kullanıyor. JS birleştirme oranlarıyla aynı rota boyunca karşılaştır.|
|Açık|Katman ve z sırası|[src/map-layers.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/map-layers.js#L1)|[src/map_layers.rs:1](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/map_layers.rs#L1)|Şeffaflık ve iç içe yolları görüntüyle denetle.|
|Açık|Karo akışı|[src/map-tile-index.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/map-tile-index.js#L1)|[src/map_stream.rs:623](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/map_stream.rs#L623)|Yükleme bütçesi mevcut. Hızlı seyir, uzak başlangıç ve siyah kare regresyonu açık.|
|JS|Kümeli ışık listesi|[src/webgpu/light-pages.js:54](/Users/emrekavsa/Projects/shutoko-nightdrive/src/webgpu/light-pages.js#L54)|[web/vendor/src/light-pages.js:121](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/web/vendor/src/light-pages.js#L121)|İki giriş de 18 m, trimCones ve preserveAlwaysOn kullanıyor. RS web/main.js 1080 çağırıyor. Paketlemeyi taşırken çıktı tamponunu kıyasla.|
|Açık|S004 Gündüz ve tünel|[src/light-regions.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/light-regions.js#L1)|[src/shaders/map.wgsl:364](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/shaders/map.wgsl#L364)|Emissive gün ışığıyla karışıyor. Her bölgenin gerçek lamba konisi ve tünel sürekliliği kanıtlanmadı.|
|Fark|Tavan ve köprü ışını|[src/shutoko-map.js:333](/Users/emrekavsa/Projects/shutoko-nightdrive/src/shutoko-map.js#L333)|[web/world-env.js:111](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/web/world-env.js#L111)|JS görünür geometriyi de sorguluyor. RS input 17 sıfır. src/world_env_wasm.rs 437 ve rain_update.rs içindeki 38 m testleri bu yolda devre dışı. Çarpışma ve akustik sorguları ayrı.|
|Var|Akustik bölge|[src/acoustics.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/acoustics.js#L1)|[web/main.js:153](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/web/main.js#L153)|Bölge verisi Rust motoruna aktarılıyor.|

## Pure ve RainFX

|Durum|Karar|JS|RS|Bulgu ve açık kontrol|
|---|---|---|---|---|
|JS|S001 Config Planner PP|[src/pure-apps.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/pure-apps.js#L1)|[web/main.js:606](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/web/main.js#L606)|Panel ve ayarlar JS. Rust parametrelerinin tümü tek tek izlenmedi.|
|Fark|S024 Kalite seçimi|[src/scene.js:1471](/Users/emrekavsa/Projects/shutoko-nightdrive/src/scene.js#L1471)|[web/vendor/src/pure-apps.js:268](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/web/vendor/src/pure-apps.js#L268)|Panel seçim kaydediyor. web/main.js 606 setQuality boş. Sabit High kararıyla uyumlu bir arayüz gerekli.|
|Var|S004 Açılış|[src/day-cycle.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/day-cycle.js#L1)|[web/world-env.js:69](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/web/world-env.js#L69)|19.10 ve web/main.js 558 Clear. Kayıtlı Planner ile canlı tekrar açık.|
|JS|Saat döngüsü|[src/day-cycle.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/day-cycle.js#L1)|[web/main.js:575](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/web/main.js#L575)|Panel getDayCycle kullanıyor. Motorun tamamını JS sayma.|
|Açık|Pure bulut alanı|[src/pure-clouds-v2.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/pure-clouds-v2.js#L1)|[src/cloud_field.rs:1](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/cloud_field.rs#L1)|Rust modülü ve testleri var. Saat ve hava geçişlerini karşılaştır.|
|Açık|Sis|[src/ground-fog.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/ground-fog.js#L1)|[src/ground_fog.rs:1](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/ground_fog.rs#L1)|Gece, gündüz, tünel örnekleri gerekli.|
|Açık|Şimşek|[src/webgpu/csp-lightning.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/webgpu/csp-lightning.js#L1)|[src/shaders/lightning.wgsl:1](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/shaders/lightning.wgsl#L1)|Fırtına tetik ve pozlama birlikte test edilmeli.|
|Açık|S005 Yağmurlu mod|[src/world-environment.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/world-environment.js#L1)|[src/rain_update.rs:77](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/rain_update.rs#L77)|Şiddet mevcut. Fırtına dışı damla görünürlüğü açık.|
|Fark|S006 Hava ve cam örtüsü|[src/rain-occlusion.js:104](/Users/emrekavsa/Projects/shutoko-nightdrive/src/rain-occlusion.js#L104)|[web/world-env.js:111](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/web/world-env.js#L111)|Render ışını kapalı. Cam ve hava için aynı çatı girişinde ölç.|
|Açık|S007 Bıçak arası su|[src/glass-water.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/glass-water.js#L1)|[src/shaders/windscreen_sim.wgsl:59](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/shaders/windscreen_sim.wgsl#L59)|Süpürme var. Yeniden ıslanma süresini karşılaştır.|
|Fark|S008 CSP yağmur gölgesi|[src/webgpu/scene.js:165](/Users/emrekavsa/Projects/shutoko-nightdrive/src/webgpu/scene.js#L165)|[src/lib.rs:1684](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/lib.rs#L1684)|JS yağmurda ayrı CspRainShadowMap güncelliyor. RS tarafında aynı derinlik dizisi bulunamadı. Rain3D ışını bunun eşdeğeri olarak kabul edilmedi.|
|Fark|S010 Camın fiziksel eksenleri|[src/glass-water.js:263](/Users/emrekavsa/Projects/shutoko-nightdrive/src/glass-water.js#L263)|[src/shaders/windscreen_sim.wgsl:126](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/shaders/windscreen_sim.wgsl#L126)|JS trueAxes kullanıyor. Bu RS geçişinde hız tabanlı akış var. Araç ekseni aktarımı doğrulanamadı.|
|Açık|S011 Örtü geçişi|[src/world-environment.js:221](/Users/emrekavsa/Projects/shutoko-nightdrive/src/world-environment.js#L221)|[src/rain_update.rs:99](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/rain_update.rs#L99)|Tavan sorgusu eksik. Dış yağışın ani kesilmesini ölç.|
|Açık|S012 Açık yol suyu|[src/road-water.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/road-water.js#L1)|[src/renderer.rs:3642](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/renderer.rs#L3642)|Rezervuar güncellemesi var. Yansıma ve birikme açık.|
|Açık|S013 RainFX bütünü|[src/rain3d.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/rain3d.js#L1)|[src/rain3d.rs:1](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/rain3d.rs#L1)|Hacimsel yağış mevcut. Puddle, splash ve hız eğrisi ayrı test edilmeli.|
|Fark|S014 Yan ve arka cam|[src/scene.js:354](/Users/emrekavsa/Projects/shutoko-nightdrive/src/scene.js#L354)|[src/shaders/car.wgsl:204](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/shaders/car.wgsl#L204)|JS GlassRefraction ve GlassRain kullanıyor. RS yan ayna suyu var. Yan ve arka cam atlası ile kırılma zinciri bulunamadı. Kabin kuruluğu açık.|
|Açık|S015 Toz yıkama|[src/glass-rain.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/glass-rain.js#L1)|[src/shaders/windscreen_sim.wgsl:1](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/shaders/windscreen_sim.wgsl#L1)|Her iki tarafta toz miktarından temizlenmeye kadar etkin yol kanıtlanmadı.|
|Var|Silecek seçimi|[src/wiper-mode.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/wiper-mode.js#L1)|[web/main.js:825](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/web/main.js#L825)|0 otomatik. 904 apply_frame girdisi ve 803 depolama mevcut.|

## Araç, sürücü ve fizik

|Durum|Karar|JS|RS|Bulgu ve açık kontrol|
|---|---|---|---|---|
|Var|R35 skin|[src/car-model.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/car-model.js#L1)|[web/main.js:417](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/web/main.js#L417)|Yeniden yükleme ve skin seçimi var. R34 ayrı tarihsel kapsam.|
|Açık|Kaynak cam ve tint|[src/glass-spec.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/glass-spec.js#L1)|[src/car_loader.rs:59](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/car_loader.rs#L59)|Cam verisi okunuyor. İç ve dış kamera opaklığını kıyasla.|
|Açık|Kabin gölgesi|[src/webgpu/cabin-lighting.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/webgpu/cabin-lighting.js#L1)|[src/shaders/cabin_visibility.wgsl:1](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/shaders/cabin_visibility.wgsl#L1)|Kapalı gövde için görünürlük kodu var. Kapı, tavan ve tünel sızıntılarını incele.|
|Açık|LCD arka planı|[src/car-model.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/car-model.js#L1)|[src/shaders/car.wgsl:238](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/shaders/car.wgsl#L238)|Glif örneklemesi ayrı. Mavi zeminin pozlama boyunca sabit kaldığına tek başına kanıt değil.|
|Var|Devir LED eşikleri|[src/car-model.js:677](/Users/emrekavsa/Projects/shutoko-nightdrive/src/car-model.js#L677)|[src/renderer.rs:5694](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/renderer.rs#L5694)|2900, 4500, 5500, 6500, 7000. JS 1650 ve RS 5695 7200 sonrası 12 çarpanlı faz. Halo rengi ve RPM merkezleme açık.|
|JS|Kadran yazımı|[src/car-animations.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/car-animations.js#L1)|[web/main.js:1037](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/web/main.js#L1037)|Değerler instruments.rs içinde, doku güncelleme JS.|
|Fark|Egzoz alevi|[src/exhaust-flames.js:17](/Users/emrekavsa/Projects/shutoko-nightdrive/src/exhaust-flames.js#L17)|[src/shaders/car.wgsl:275](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/shaders/car.wgsl#L275)|DDS dizisi ve Kakimoto düğümü yerine bu shader UV ve sinüsle alev üretiyor. Ses ayrı.|
|Açık|Sürücü klipleri|[src/steering-animation.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/steering-animation.js#L1)|[src/driver.rs:154](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/driver.rs#L154)|İskelet örnekleniyor. Vites ve el hizası açık.|
|Var|S029 Neck FX|[src/neck-basic.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/neck-basic.js#L1)|[src/neck.rs:14](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/neck.rs#L14)|Steering yaw sıfır. BLOOB G ve kayma eğrilerini ayrıca kıyasla.|
|Var|Fizik köprüsü|[src/drive-physics.js:298](/Users/emrekavsa/Projects/shutoko-nightdrive/src/drive-physics.js#L298)|[src/physics.rs:351](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/physics.rs#L351)|İki tarafta da yakıt f[28]. Aşağıda köprü kaynaklarının içerik kontrolü var.|
|Açık|Fizik dinlenme kilidi|[src/rest-hold.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/rest-hold.js#L1)|[src/rest_hold.rs:1](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/rest_hold.rs#L1)|Eğimli yüzey ve yeniden kalkış testi gerekli.|
|Var|S030 Far|[src/gamepad.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/gamepad.js#L1)|[src/gamepad.rs:65](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/gamepad.rs#L65)|D-pad yukarı. Sağ çubuk bakışı canlı kontrol bekliyor.|
|Var|S031 Vites ve korna|[src/gamepad.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/gamepad.js#L1)|[src/gamepad.rs:65](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/gamepad.rs#L65)|A artırma, X azaltma, Y korna satır 69.|
|JS|S032 Menü|[src/ui/gamepad-menu.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/ui/gamepad-menu.js#L1)|[web/main.js:877](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/web/main.js#L877)|Rust yön tuşlarını okuyor. Seçim davranışı JS.|
|Açık|S033 Race|[src/gamepad-tuning.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/gamepad-tuning.js#L1)|[web/vendor/src/gamepad-tuning.js:9](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/web/vendor/src/gamepad-tuning.js#L9)|Race parametresi var. Tüm direksiyon yolu ve fiziksel kol açık.|

## Trafik

|Durum|Karar|JS|RS|Bulgu ve açık kontrol|
|---|---|---|---|---|
|Var|Planner sınırı|[src/traffic.js:5](/Users/emrekavsa/Projects/shutoko-nightdrive/src/traffic.js#L5)|[web/traffic-planner.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/web/traffic-planner.js#L1)|32. RS iç örnek kapasitesi ile UI sınırını karıştırma.|
|Var|Adım ve görüş|[src/traffic.js:7](/Users/emrekavsa/Projects/shutoko-nightdrive/src/traffic.js#L7)|[src/traffic.rs:455](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/traffic.rs#L455)|20 Hz, 500 m çizim, 640 m doğum, 740 m gizleme. JS traffic-fleet.js 500 m.|
|Var|Başlangıç|[src/traffic.js:10](/Users/emrekavsa/Projects/shutoko-nightdrive/src/traffic.js#L10)|[src/traffic.rs:459](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/traffic.rs#L459)|380 m, ilk 28 araç, 40 deneme.|
|Var|Görünür doğum|[src/traffic.js:263](/Users/emrekavsa/Projects/shutoko-nightdrive/src/traffic.js#L263)|[src/traffic.rs:950](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/traffic.rs#L950)|Görüş hacmi testi ve 40 m aynı şerit boşluğu var. Uzak spawn testi açık.|
|Var|Yoğunluk azaltma|[src/traffic.js:12](/Users/emrekavsa/Projects/shutoko-nightdrive/src/traffic.js#L12)|[src/traffic.rs:1281](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/traffic.rs#L1281)|Fazla araç 300 m ötesinde emekliye ayrılıyor.|
|Var|Sebepsiz şerit değişimi kapalı|[src/traffic.js:479](/Users/emrekavsa/Projects/shutoko-nightdrive/src/traffic.js#L479)|[src/traffic.rs:1473](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/traffic.rs#L1473)|JS false ve satır 19 yield kapalı. RS engel veya bitiş arıyor.|
|Var|Şerit geçişi|[src/traffic.js:20](/Users/emrekavsa/Projects/shutoko-nightdrive/src/traffic.js#L20)|[src/traffic.rs:1511](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/traffic.rs#L1511)|24 m taban, 3,2 sn hedef, 85 m üst sınır. Hedef şerit kontrolü RS 1498.|
|Var|Vrak ömrü|[src/traffic-wreck.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/traffic-wreck.js#L1)|[src/traffic_wreck.rs:12](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/traffic_wreck.rs#L12)|12 sn. Korkuluk ve çoklu çarpışma açık.|
|Açık|Kamyon kütlesi|[src/traffic-wreck.js:210](/Users/emrekavsa/Projects/shutoko-nightdrive/src/traffic-wreck.js#L210)|[src/traffic.rs:355](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/traffic.rs#L355)|Modele göre kütle mevcut. Tüm model eşlemelerini sınamak gerekli.|
|Açık|Trafik camları|[src/traffic-fleet.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/traffic-fleet.js#L1)|[src/shaders/traffic.wgsl:180](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/shaders/traffic.wgsl#L180)|Cam bayrağı temel rengi seçiyor. Tüm filo, yakın ve uzak görüntü açık.|
|Açık|Trafik dokuları|[src/traffic-fleet.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/traffic-fleet.js#L1)|[src/traffic_loader.rs:56](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/traffic_loader.rs#L56)|KTX2 ve WebP yolu mevcut. Model başına GPU boyutu kontrol edilmeli.|
|JS|Başlangıç profili|[src/traffic.js:23](/Users/emrekavsa/Projects/shutoko-nightdrive/src/traffic.js#L23)|[web/main.js:326](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/web/main.js#L326)|Profil seçimi JS. Daishi ve Heiwajima rotalarını dene.|

## Ses, arayüz ve dağıtım

|Durum|Karar|JS|RS|Bulgu ve açık kontrol|
|---|---|---|---|---|
|Var|Ses engelleme|[src/scene.js:1534](/Users/emrekavsa/Projects/shutoko-nightdrive/src/scene.js#L1534)|[src/lib.rs:855](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/lib.rs#L855)|İki rüzgâr ve bir teker probu var. web/main.js 980 FMOD tarafına iletiyor. PORT-GAPS kaydı eskimiş.|
|Fark|Motor sesi ve yakıt|[src/fmod-audio.js:629](/Users/emrekavsa/Projects/shutoko-nightdrive/src/fmod-audio.js#L629)|[web/main.js:996](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/web/main.js#L996)|RS motor açık ve yakıt 30 sabit. Gerçek veri src/physics.rs 351 içinde. Sıfır yakıt ve stop testi gerekli.|
|Fark|Gövde sesi|[src/simulation.js:240](/Users/emrekavsa/Projects/shutoko-nightdrive/src/simulation.js#L240)|[web/main.js:994](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/web/main.js#L994)|RS shake sıfır. vendor/src/fmod-audio.js 659 gövde sesini bu değerden hesaplıyor.|
|JS|Ses çıkışı|[src/fmod-audio.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/fmod-audio.js#L1)|[web/vendor/src/fmod-audio.js:629](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/web/vendor/src/fmod-audio.js#L629)|FMOD ve çevresindeki hesaplar ayrılmalı. Harita ve trafik için JS etkin kaynaklarını ayrıca doğrula.|
|JS|S003 Kamera paneli|[src/ui/camera-panel.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/ui/camera-panel.js#L1)|[web/vendor/src/ui/camera-panel.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/web/vendor/src/ui/camera-panel.js#L1)|Panel JS. Sürükleme ve kayıt için yeniden açma testi gerekli.|
|JS|S025 Cihaz müziği|[src/device-music.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/device-music.js#L1)|[web/main.js:6](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/web/main.js#L6)|Cihaz müziği bağlayıcısı yerel JS.|
|JS|S026 Pioneer|[src/device-music.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/device-music.js#L1)|[web/car-textures.js:103](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/web/car-textures.js#L103)|Ekran dokusu JS.|
|Açık|S027 Süre|[src/device-music.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/device-music.js#L1)|[web/vendor/src/device-music.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/web/vendor/src/device-music.js#L1)|Gerçek cihazda geçen ve toplam süreyi doğrula.|
|Açık|S028 Albüm kapağı|[src/device-music.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/device-music.js#L1)|[web/vendor/src/device-music.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/web/vendor/src/device-music.js#L1)|Parça değişiminde kapak ve arka plan testi gerekli.|
|Açık|S018 Açılış|[src/main.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/main.js#L1)|[web/index.html:1](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/web/index.html#L1)|Önbelleksiz yenilemede ilk kareyi test et.|
|Var|S019 Sekme|[src/main.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/main.js#L1)|[web/index.html:7](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/web/index.html#L7)|assettokavsa ve boş favicon.|
|Açık|Araç kataloğu|[src/ui/car-catalog.js:1](/Users/emrekavsa/Projects/shutoko-nightdrive/src/ui/car-catalog.js#L1)|[web/main.js:249](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/web/main.js#L249)|R35 yükleyicisi sabit. Referansın aktif araç seçeneklerini doğrulamadan R34 eksik sayılmadı.|
|Fark|Test bağımsızlığı|—|[scripts/bench.mjs:24](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/scripts/bench.mjs#L24)|Varsayılan Playwright yolu eski checkout altında. İzole test kurulumu gerekli.|
|Süreç|S016 S017 Yayın|—|—|Lisans ve açık dağıtım geçmiş ürün kararları. Rust yayını sınanmadı.|
|Süreç|S023 Teslim|—|—|Performans tüm rota ve ayarlar eşitlenince değerlendirilmeli.|
|Süreç|S034 Gelecek multiplayer|—|—|İlerideki gereksinim. Mevcut portta eksik oyun davranışı sayılmadı.|
|Var|Far gölgeleri|[scene.js:1476](/Users/emrekavsa/Projects/shutoko-nightdrive/src/scene.js#L1476)|[renderer.rs:4617](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/renderer.rs#L4617)|JS castShadow false ve RS run_shadow false. Ayrılmış gölge dokusu aktif çizim demek değildir.|
|Var|Stop ve kuyruk lambaları|[car-model.js:1627](/Users/emrekavsa/Projects/shutoko-nightdrive/src/car-model.js#L1627)|[renderer.rs:4610](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/renderer.rs#L4610)|Fren 130, far açıkken 16 ve kuyruk 40.|
|Var|Genel emissive sınırı|[shutoko-map.js:148](/Users/emrekavsa/Projects/shutoko-nightdrive/src/shutoko-map.js#L148)|[renderer.rs:6281](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/renderer.rs#L6281)|1 altı değişmez. 10 ve 100 sınırlarında 0,35 ve 1,2. Daha yüksekte 3. İsimden bağımsız.|
|Var|Tel çit sınıflaması|[shutoko-map.js:156](/Users/emrekavsa/Projects/shutoko-nightdrive/src/shutoko-map.js#L156)|[renderer.rs:6291](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/renderer.rs#L6291)|Alpha test ve fence, wire, kanaami, _ami desenleri.|
|Var|Lamba başına parlaklık|[webgpu/world-lighting.js:70](/Users/emrekavsa/Projects/shutoko-nightdrive/src/webgpu/world-lighting.js#L70)|[shaders/world_lights.wgsl:70](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/shaders/world_lights.wgsl#L70)|İki shader da ışık katkısını parlaklık / 8 + 1 ile böler.|
|Var|Gündüz lamba maskesi|[webgpu/world-lighting.js:54](/Users/emrekavsa/Projects/shutoko-nightdrive/src/webgpu/world-lighting.js#L54)|[shaders/world_lights.wgsl:51](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/shaders/world_lights.wgsl#L51)|Negatif kaynak kimliği sürekli açık ışıklar içindir. Alan sınıflaması ayrıca açık.|
|Var|Detaylı trafik modeli|[traffic-fleet.js:28](/Users/emrekavsa/Projects/shutoko-nightdrive/src/traffic-fleet.js#L28)|[traffic_glue.rs:41](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/src/traffic_glue.rs#L41)|JS varsayılanı tüm modeller near. Rust near dosyasını yüklüyor.|
|Var|Pioneer boşta|[device-music.js:223](/Users/emrekavsa/Projects/shutoko-nightdrive/src/device-music.js#L223)|[../web/vendor/src/device-music.js:225](/Users/emrekavsa/Projects/shutoko-nightdrive-rs/web/vendor/src/device-music.js#L225)|Parça yokken siyah ekran son referans kararıyla tutarlı.|

## Kaynak kapsamı

- physics/bridge/src · JS 8, RS 8, yalnız JS 0, yalnız RS 0, aynı yolda içerik farkı 0.
- physics/vendor · JS 473, RS 473, yalnız JS 0, yalnız RS 0, aynı yolda içerik farkı 0.
- public/maps · JS 17223, RS 17223, yalnız JS 0, yalnız RS 0, aynı yolda içerik farkı 0.
- public/traffic · JS 141, RS 141, yalnız JS 0, yalnız RS 0, aynı yolda içerik farkı 0.
- public/cars · JS 411, RS 411, yalnız JS 0, yalnız RS 0, aynı yolda içerik farkı 0.

## Test kanıtı

`cargo test --offline --locked --tests` · 68 başarılı, 0 hata. [Test günlüğü](tests.log). Bunlar yerel Rust testleridir. Canlı WebGPU, görsel eşitlik ve FPS doğrulaması içermez. Önceki [sürüş raporu](../bench/solid-cpu-1212.json) 16:9 ekran kullandı.

## Sıradaki kontroller

1. Shibaura ve tünelde 16:9 ile 16:10 ölçümlerini ayır. Ayna başına gerçekleşen yenileme, çizim sayısı ve GPU süresini kaydet. JS 30 ve RS 60 hedefleriyle alınan ölçümleri eşdeğer kabul etme.
2. Çarpışma geometrisi olmayan tavanın altında ve dışında aynı ışınları gönder. Render örtüsü ve cam yağmurunu ayrı kaydet.
3. Yakıt 0 ve motor stop durumunda FMOD running, çarpışmada susp_travel_speed karşılaştır. İki sistemdeki değerler eşleşmeli.
4. Eski proje yolu olmadan temiz derleme, test ve benchmark yap. JS kopyalarını etkin çağrı zincirine göre tek tek taşı.

## Karar dizini

S kodları [eski karar arşivinden](/Users/emrekavsa/Projects/shutoko-nightdrive/Kurallar-Detay.md) gelir. Güncel [proje kuralları](/Users/emrekavsa/Library/Mobile%20Documents/iCloud~md~obsidian/Documents/emreobsidian/projects/shutoko-nightdrive/Kurallar.md) önceliklidir. [Önceki takip tablosu](/Users/emrekavsa/Library/Mobile%20Documents/iCloud~md~obsidian/Documents/emreobsidian/projects/shutoko-nightdrive/Rust-Port-Checklist.md) canlı testler için bağlamdır.

- S001 · S001 Config Planner PP
- S002 · S002 SRP
- S003 · S003 Kamera paneli
- S004 · S004 Gündüz ve tünel, S004 Açılış
- S005 · S005 Yağmurlu mod
- S006 · S006 Hava ve cam örtüsü
- S007 · S007 Bıçak arası su
- S008 · S008 CSP yağmur gölgesi
- S009 · S009 S021 WebGPU
- S010 · S010 Camın fiziksel eksenleri
- S011 · S011 Örtü geçişi
- S012 · S012 Açık yol suyu
- S013 · S013 RainFX bütünü
- S014 · S014 Yan ve arka cam
- S015 · S015 Toz yıkama
- S016 · S016 S017 Yayın
- S017 · S016 S017 Yayın
- S018 · S018 Açılış
- S019 · S019 Sekme
- S020 · S020 Ayna hedefi
- S021 · S009 S021 WebGPU
- S022 · S022 Irradiance geri alımı
- S023 · S023 Teslim
- S024 · S024 İç boyut, S024 Kalite seçimi
- S025 · S025 Cihaz müziği
- S026 · S026 Pioneer
- S027 · S027 Süre
- S028 · S028 Albüm kapağı
- S029 · S029 Neck FX
- S030 · S030 Far
- S031 · S031 Vites ve korna
- S032 · S032 Menü
- S033 · S033 Race
- S034 · S034 Gelecek multiplayer

## JS modül dizini

Aynı adlı vendor dosyası varsa bayt karşılaştırması yapıldı. Kopya yoksa Rust karşılığı hakkında otomatik çıkarım yapılmadı. Dizinde test ve isteğe bağlı yollar bulunabilir.

|JS src|Porttaki JS kopyası|
|---|---|
|acoustics.js|aynı|
|audio.js|—|
|buffered-audio-output.js|aynı|
|cabin-fog.js|—|
|camera-settings.js|değişik|
|car-animations.js|—|
|car-lightmap.js|—|
|car-model.js|—|
|car-wetness.js|—|
|city-textures.js|—|
|clustered-lighting.js|—|
|csp-post.js|—|
|csp-rain.js|aynı|
|csp-source-data.js|aynı|
|day-cycle.js|aynı|
|device-music.js|değişik|
|drive-cameras.js|—|
|drive-physics.js|—|
|driving-view.js|—|
|emissive-mount.js|—|
|emissive-sprites.js|—|
|environment.js|değişik|
|exhaust-flames.js|—|
|fmod-audio.js|değişik|
|fmod-distance-filter.js|aynı|
|frame-timing.js|—|
|fxaa.js|—|
|gamepad-tuning.js|aynı|
|gamepad.js|—|
|glass-pane-mask.js|—|
|glass-rain.js|—|
|glass-refraction.js|—|
|glass-spec.js|—|
|glass-water-shaders.js|—|
|glass-water.js|—|
|gpu-night-exposure.js|—|
|ground-fog.js|—|
|gzip.js|aynı|
|handling.js|—|
|lens-post.js|—|
|lens-stack.js|—|
|light-regions.js|aynı|
|lighting.js|—|
|main.js|—|
|map-atlas.js|—|
|map-dedupe.js|—|
|map-layers.js|—|
|map-texture-array.js|—|
|map-tile-data.js|—|
|map-tile-index.js|—|
|mirror-water.js|—|
|neck-basic.js|—|
|neck-preset.js|—|
|particle-stamp.js|—|
|physics-profile.js|—|
|post-stack-extra.js|—|
|post-stack.js|—|
|pp-filter-profiles.js|aynı|
|pp-filter.js|—|
|pure-apps.js|aynı|
|pure-clouds-v2.js|—|
|pure-runtime.js|aynı|
|pure-weather-definitions.js|aynı|
|pure-weather-dynamics.js|aynı|
|r35-spec.js|—|
|rain-haze.js|—|
|rain-occlusion.js|—|
|rain-particles.js|—|
|rain-puddles.js|—|
|rain-screen-drops.js|—|
|rain-screen-particles.js|—|
|rain-screen.js|—|
|rain-splashes.js|—|
|rain-streaks.js|—|
|rain-streams.js|—|
|rain3d.js|—|
|render-budget.js|—|
|rest-hold.js|—|
|road-audio.js|aynı|
|road-view.js|—|
|road-water.js|—|
|route.js|—|
|scene.js|—|
|shared-tile-decoder.js|—|
|shared-tile-worker.js|—|
|shutoko-map.js|—|
|simulation.js|—|
|smaa.js|—|
|sound-app.js|aynı|
|ssao.js|—|
|sslr.js|—|
|steering-animation.js|—|
|tire-smoke.js|—|
|tokyo-route-data.js|—|
|traffic-fleet.js|—|
|traffic-wreck.js|—|
|traffic.js|—|
|ui/camera-panel.js|aynı|
|ui/car-catalog.js|—|
|ui/environment-panel.js|aynı|
|ui/gamepad-menu.js|aynı|
|ui/hud.js|—|
|ui/popup-drag.js|aynı|
|ui/traffic-planner.js|—|
|vehicle-controls.js|—|
|vehicle.js|—|
|weather-particles.js|—|
|webgpu/bloom.js|—|
|webgpu/cabin-lighting.js|—|
|webgpu/composer.js|—|
|webgpu/compute-exposure.js|—|
|webgpu/csp-lightning.js|—|
|webgpu/csp-rain-shadow.js|—|
|webgpu/emissive.js|—|
|webgpu/exposure-reduction.js|—|
|webgpu/fsr.js|—|
|webgpu/fxaa.js|—|
|webgpu/generated-shaders.js|—|
|webgpu/lens-post.js|—|
|webgpu/light-pages.js|—|
|webgpu/map-texture-upload.js|—|
|webgpu/materials.js|—|
|webgpu/native-map-draw.js|—|
|webgpu/pure-clouds-v2.js|—|
|webgpu/rain-haze.js|—|
|webgpu/rain-screen.js|—|
|webgpu/scene.js|—|
|webgpu/source-pass.js|—|
|webgpu/ssao.js|—|
|webgpu/sslr.js|—|
|webgpu/startup.js|—|
|webgpu/static-map-batch.js|—|
|webgpu/support.js|—|
|webgpu/taau.js|—|
|webgpu/wheel-lights.js|—|
|webgpu/world-lighting.js|—|
|windscreen-drops.js|—|
|windscreen-particles.js|—|
|wiper-audio.js|aynı|
|wiper-mode.js|—|
|world-environment.js|—|
