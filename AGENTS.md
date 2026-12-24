# Shutoko Nightdrive Rust + wgpu Portu — Ajan Kuralları

Bu repo oyunun ana sürümüdür (Rust + `wgpu` -> WASM). Eski Three.js sürümü bırakıldı ve yerelde tutulmaz; karşılaştırma gerekirse kodu özel `shutoko-nightdrive` deposunun `arsiv/son-hal-20261224` dalından, ham RE dosyalarını aynı deponun Releases bölümünden indir. Bundan sonra küçük değişiklikler yapılacak (Emre, 2026-12-24).

## Zorunlu İlkeler
1. **Beyin ve referans kararlarına doğrudan uyum:** Beyin kasasındaki (`/Users/emrekavsa/Library/Mobile Documents/iCloud~md~obsidian/Documents/emreobsidian/projects/shutoko-nightdrive/Kurallar.md`, kararlar ve notlar) önceden alınmış **tüm kullanıcı kararlarına, optimizasyonlarına ve tercihlerine saygı duy** ve Emre'nin tekrar söylemesini beklemeden doğrudan uygula.
2. **Tahmin / basitleştirilmiş taklit yasak:** Referans kodda zaten yazılı olan sistemleri (UI, Neck FX, harita materyal kanalları, 3D ClusteredLighting, `cockpitHidden`, R35 PBR/animasyon/cam, Pure 3.59, PP Filter, FSR 1.0, trafik AI/enkaz, RainFX) kafadan basitleştirip uydurma; kaynak dosyayı birebir oku ve 1'e 1 portla (veya doğrudan bağla).
3. **Proaktif yan yana doğrulama:** Her değişiklik sonunda `wasm-pack build --target web --out-dir web/pkg` ile derle, canlı Chrome WebGPU ekran görüntüsü + FPS/CPU/p50/p95 ölçümü al (FPS ölçümü yalnız Emre "başla" deyince) ve önceki sürümle yan yana karşılaştır; fark/bug varsa Emre söylemeden kapat.
4. **"Birebir" demeden önce açık eksikleri yaz:** Herhangi bir sistem veya genel port için "birebir" / "tamam" demeden önce kapalı olmayan her parçayı açıkça listele; eksik varken birebir deme.
## Zorunlu 5-Kapılı Doğrulama Pipeline'ı (2026-12-12)
Emre'nin eksikleri veya hataları tek tek söylemesini beklemek yasaktır. Tam roadmap: `/Users/emrekavsa/Library/Mobile Documents/iCloud~md~obsidian/Documents/emreobsidian/projects/shutoko-nightdrive/Rust-Port-Roadmap.md`. Her faz/parça şu 5 kapıdan geçmeden `[x]` işaretlenmez:
1. **Satır satır kaynak karşılaştırması:** Referans JS/WGSL sabitleri, formülleri, koordinat uzayları (dünya / araba yerel / native) ve birimleri Rust karşılığıyla karşılaştır; elle uydurulmuş her sabiti silip kaynak değerle değiştir.
2. **Otomatik sayısal / telemetri kontrolü:** Koordinat uzayı, birim, ses 3D dinleyici mesafesi, trafik roll/spawn/enkaz ve kamera matrisi sözleşmelerini script ile ölç.
3. **Yan-yana canlı görsel karşılaştırma:** Aynı spawn, saat (`21:40`) ve kamerada değişiklik öncesi ve sonrası Chrome WebGPU ekran görüntüsünü arka planda (headless) çekip farkları kendin çıkar. Eski sürümle karşılaştırma gerekiyorsa arşiv dalını kullan.
4. **Sıfır hata + FPS kapısı:** `wasm-pack build --target web --out-dir web/pkg` + `npm --prefix web run build` + Chrome WebGPU `ERRORS: 0` + FPS / `cpuMs` regresyon kontrolü.
5. **Dürüst kayıt:** Kapalı olmayan her parçayı açıkça yaz; `Rust-Port-Checklist.md`, `Rust-Port-Roadmap.md`, `Last-Session.md` ve Beyin `receipt` güncelle.

## Kırmızı Çizgiler (`Kurallar.md` özeti)
   - Kaliteden veya çözünürlükten feragat yok: sabit `1920×1080` iç render + `4× MSAA` + `FSR 1.0` + `3× 60 Hz` ayna (`512×171` iç, `384×274` yan). Hedef `120 Hz`.
   - Açılış her zaman `21:40` + `BrokenClouds` (kayıtlı saat/hava açılışta uygulanmaz).
   - BLOOB Standard Neck FX: direksiyonla kafa dönmesi (`ALIGN_STEERING`) kapalı (`0.0`).
   - Trafik: `isuzu-haulerb` engelli; camlar koyu/opak; oyuncu görüşünde pop-in yok; çarpılan araç yola dönmez `12 sn` sonra silinir.
   - Commit veya push yalnız Emre açıkça isterse atılır; istenen işin PR'ını ve merge'ini ajan yapar.
