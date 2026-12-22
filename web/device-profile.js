// Cihaz profili: "pc" | "tablet" | "phone". PC'de null döner ve hiçbir mobil kod yolu çalışmaz.
// ?mobile=phone | tablet | 0 elle seçer, ?mobile=1 algılanan mobil türü (yoksa telefonu) zorlar.
const PROFILES = {
  phone: { kind: "phone", renderWidth: 1280, pixelRatio: 1.25, carTexture: 512, mapManifest: "mobile" },
  tablet: { kind: "tablet", renderWidth: 1280, pixelRatio: 1.25, carTexture: 512, mapManifest: "mobile" },
};

export function detectDevice(nav, search = "") {
  const forced = new URLSearchParams(search).get("mobile");
  if (forced === "0") return "pc";
  if (forced === "phone" || forced === "tablet") return forced;
  const ua = nav.userAgent || "", platform = nav.platform || "", touches = nav.maxTouchPoints || 0;
  let kind = "pc";
  if (/iPhone|iPod/.test(ua)) kind = "phone";
  // iPadOS kendini Mac gibi tanıtır; gerçek Mac'te dokunmatik ekran yoktur.
  else if (/iPad/.test(ua) || (platform === "MacIntel" && touches > 1)) kind = "tablet";
  else if (/Android/.test(ua)) kind = /Mobile/.test(ua) ? "phone" : "tablet";
  // Android tablette Chrome "masaüstü sitesi" ister: UA'da Android yazmaz, platform ARM Linux kalır.
  else if (/^Linux (arm|aarch64)/.test(platform) && touches > 1) kind = "tablet";
  return kind === "pc" && forced !== null ? "phone" : kind;
}

export function mobileProfile(nav = navigator, search = location.search) {
  return PROFILES[detectDevice(nav, search)] ?? null;
}

export function webGpuHelp(nav = navigator) {
  const apple = /iPhone|iPad|iPod/.test(nav.userAgent || "") || nav.platform === "MacIntel";
  return apple
    ? "Bu cihazda WebGPU yok. iOS / iPadOS 26 veya üstüne güncelle."
    : "Bu cihazda WebGPU yok. Android 12 ve üstü ile güncel Chrome gerekiyor.";
}
