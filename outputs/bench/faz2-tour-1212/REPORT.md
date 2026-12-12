# FAZ 2 görsel tur (2026-12-12, ilk tur)

Tezgâh: `nd-tour.mjs` (3 durak: tünel override, heiwajima_n, daishi_pa; park + 2/6 sn W sürüş).
Hata: sayfa hatası YOK (3/3 durak `playing`).

## Tünel ([-3218,-21,14256] override, 71,6 km/h'e çıkıldı)
- İç mekân: duvar/tavan dokuları, şeritler, tabela, trafik, far ışıkları düzgün.
  Siyah ekran YOK. Giriş→iç geçişte keskin ışık patlaması görülmedi (drive1/drive2
  eşit aydınlık). Aynalar tüneli gösteriyor.
- Sürüş FPS'i ~41-42 (park bench ~63-65; sürüş+trafik normal).

## Heiwajima PA (kuzey)
- Binalar, çit, çalı, tabela, üst geçit katı render ediliyor. Siyah ekran YOK.
- Araç W ile ~7 m ilerleyip çit/duvar dibinde kaldı: devir 7970, hız 0 (tekerlek
  boşa sarıyor). Spawn heading çit yönüne bakıyor. Manifest iki projede bayt-aynı
  olduğundan JS ile aynı davranış beklenir (parity, bug değil); JS yan-yana açık.
  Sürücü gerçekte geri dönüp çıkar; fizik tepkisi normal.

## Daishi PA (gişeler)
- Gişe binaları, bariyerler, merdiven, trafik, binalar düzgün. Siyah ekran YOK.
- Heiwajima ile aynı: araç gişelere doğru ~9 m ilerledi, hız ~0 (kapanış/şerit
  engeli). Aynı parity notu geçerli.

## Açık kalan (dürüst)
- D7 şeffaf matlar (`mat_HF_TS_a`, `mat_heiwajima_alpha01`): bölgeye gidildi ama
  malzemenin kadrajda olduğu doğrulanmadı — yer tespiti + JS yan-yana gerekli.
- D10 `detailNormalMap`, D13 minimap, D14 satır-satır: dokunulmadı.
- Z-fighting: kontrol-kare yöntemi geçersiz (%8-28 ham fark); tarama yöntemi açık.
- JS yan-yana (8782 kapalıydı): tüm turun referans karşılaştırması açık.
