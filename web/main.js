import { buildWebGpuLightGrid } from "./vendor/src/light-pages.js";
import init, { Engine, GamepadControls, start_loop, stop_loop, set_frame_limit, frame_history, cpu_frame_summary } from "./pkg/shutoko_rs.js";
import { MapStreamer, readManifest } from "./map-stream.js";
import { recordEngine } from "./dev-recorder.js";
import { ensureRemoteSkin, limitCarTextures, loadR35Car, updateDigitalDash, updatePioneerScreen } from "./car-textures.js";
import { connectDeviceMusic, PioneerMusicDisplay } from "./vendor/src/device-music.js";
import { loadR35Driver } from "./driver-textures.js";
import { loadTrafficSystem, loadTrafficRoads, trafficProfileForSpawn } from "./traffic-textures.js";
import { makePopupDraggable } from "./vendor/src/ui/popup-drag.js";
import { mountCameraPanel } from "./vendor/src/ui/camera-panel.js";
import { mountEnvironmentPanel } from "./vendor/src/ui/environment-panel.js";
import { mountSoundApp } from "./vendor/src/sound-app.js";
import { DEFAULT_CAMERA_SETTINGS, normalizeCameraSettings } from "./vendor/src/camera-settings.js";
import { mountTrafficPlanner } from "./traffic-planner.js";
import { mountPureApps } from "./vendor/src/pure-apps.js";
import { DEFAULT_TIME_OF_DAY, formatTimeOfDay, getDayCycle } from "./vendor/src/day-cycle.js";
import { Color as MColor } from "./math-lite.js";
import { createWorldEnvironment, syncCamera } from "./world-env.js";
import { CSP_WEATHER_OPTIONS, makeNebulaTexture, normalizeWeatherName, PURE_WEATHER_OPTIONS, WEATHER_PRESETS } from "./vendor/src/environment.js";
import { roomSpots } from "./room-spawn.js";
import { Haptics } from "./haptics.js";
import { MultiplayerClient, sanitizePlayerName, sanitizeRoomCode } from "./multiplayer.js";
import { mobileProfile, webGpuHelp } from "./device-profile.js";

// scene.js: Pure yıldız haritası + prosedürel nebula, ham RGBA (flipY=false) olarak Rust gökyüzüne verilir.
async function loadSkyTextures(engine) {
  const space = await (await fetch("/presets/pure/space.json")).json();
  const blob = await (await fetch(space.stars.url)).blob();
  const bmp = await createImageBitmap(blob, { colorSpaceConversion: "none", premultiplyAlpha: "none" });
  const sc = new OffscreenCanvas(bmp.width, bmp.height), sctx = sc.getContext("2d");
  sctx.drawImage(bmp, 0, 0);
  const stars = sctx.getImageData(0, 0, bmp.width, bmp.height);
  const neb = makeNebulaTexture().image, nctx = neb.getContext("2d");
  const nebula = nctx.getImageData(0, 0, neb.width, neb.height);
  // scene.js moonMap: moon-normals.png, NoColorSpace
  const moonBmp = await createImageBitmap(await (await fetch(space.moon.url)).blob(), { colorSpaceConversion: "none", premultiplyAlpha: "none" });
  const mc = new OffscreenCanvas(moonBmp.width, moonBmp.height), mctx = mc.getContext("2d");
  mctx.drawImage(moonBmp, 0, 0);
  const moon = mctx.getImageData(0, 0, moonBmp.width, moonBmp.height);
  engine.set_sky_textures(stars.width, stars.height, new Uint8Array(stars.data.buffer), nebula.width, nebula.height, new Uint8Array(nebula.data.buffer), moon.width, moon.height, new Uint8Array(moon.data.buffer));
  // rain-haze.js: 64^3 R8 gürültü hacmi
  try {
    const hazeResp = await fetch("/presets/csp/rain-haze-noise.bin");
    if (hazeResp.ok && typeof engine.set_rain_haze_noise === "function") engine.set_rain_haze_noise(new Uint8Array(await hazeResp.arrayBuffer()));
  } catch (e) { console.warn("rain haze noise", e); }
  // Pure Clouds V2 gürültü dokusu (scene.js loadCloudNoise)
  try {
    const ddsResp = await fetch("/presets/csp/puddles.dds");
    if (ddsResp.ok && typeof engine.set_cloud_noise_dds === "function") {
      engine.set_cloud_noise_dds(new Uint8Array(await ddsResp.arrayBuffer()));
    }
  } catch (e) { console.warn("cloud noise dds", e); }
  // Cam damla detayı (glass-refraction.js: CSP rain_fx/drops.dds karşılığı
  // drops-detail.png, NoColorSpace). Ham RGBA (flipY=false) Rust'a verilir;
  // mip zinciri + Repeat sampler Rust tarafında kurulur.
  try {
    const dropResp = await fetch("/presets/csp/drops-detail.png");
    if (dropResp.ok && typeof engine.set_glass_drop_detail === "function") {
      const bmp = await createImageBitmap(await dropResp.blob(), { colorSpaceConversion: "none", premultiplyAlpha: "none" });
      const dc = new OffscreenCanvas(bmp.width, bmp.height), dctx = dc.getContext("2d");
      dctx.drawImage(bmp, 0, 0);
      const detail = dctx.getImageData(0, 0, bmp.width, bmp.height);
      engine.set_glass_drop_detail(detail.width, detail.height, new Uint8Array(detail.data.buffer));
    }
  } catch (e) { console.warn("glass drop detail", e); }
}
import { cspLightPollution } from "./vendor/src/pure-runtime.js";
import { FmodAudio } from "./vendor/src/fmod-audio.js";
import { DEFAULT_GAMEPAD_TUNING, mountGamepadTuning, shapeGamepadSteering } from "./vendor/src/gamepad-tuning.js";
import { createGamepadMenuController } from "./vendor/src/ui/gamepad-menu.js";
import { CabinAudio } from "./vendor/src/wiper-audio.js";
import { ContactAudio } from "./vendor/src/road-audio.js";
import { REVERB_KEYS } from "./vendor/src/acoustics.js";
import { RustPureCloudsV2 } from "./clouds-v2.js";
import { applyPostProfile, loadPreferences, refreshPostRuntime, STARTUP_TIME_OF_DAY } from "./preferences.js";

const MAP_BASE = "/maps/srp-093/";
const CAR_PACK_URL = "/cars/bkxhm-nissan-gtr-21-rb-kit/physics.pack";

const canvas = document.getElementById("world");
const loadingEl = document.getElementById("loading");
const loadingLabel = document.getElementById("loading-label");
const $ = (id) => document.getElementById(id);

// WorldEnvironment (referans) çıktılarını Rust motoruna aktarır: gökyüzü, ışıklar, sis.
const rgb = (c) => [c.r, c.g, c.b];
const scaled = (c, k) => [c.r * k, c.g * k, c.b * k];
function pushWorld(engine, env, owner) {
  const cycle = env.dayCycle, sky = owner.sky.material.uniforms;
  engine.set_time_of_day(
    cycle.timeOfDay, cycle.daylight, cycle.moonVisibility, cycle.sunDirection, cycle.moonDirection,
    rgb(sky.top.value), rgb(sky.bottom.value), rgb(sky.pollutionTint.value), rgb(owner.sunlight.color), cycle.sunVisibility,
  );
  const ambient = owner.ambientLight;
  engine.set_world_lights(
    scaled(ambient.color, ambient.intensity), scaled(ambient.groundColor, ambient.intensity),
    scaled(owner.moonlight.color, owner.moonlight.intensity), scaled(owner.sunlight.color, owner.sunlight.intensity),
  );
  engine.set_sky_stars(sky.starBrightness.value, sky.nebulaAmount.value);
  pushClouds(engine, sky);
  engine.set_fog(owner.scene.fog.color.r, owner.scene.fog.color.g, owner.scene.fog.color.b, owner.scene.fog.density);
  const expEnv = env.exposure?.environment;
  if (expEnv && typeof engine.set_exposure_env === "function") {
    engine.set_exposure_env(expEnv.ambientLuminance ?? 0, expEnv.upVisibility ?? 1);
  }
}

function pushClouds(engine, sky) {
  if (typeof engine.set_sky_clouds === "function") {
    const m0 = sky.cloudWindMatrix0.value, m1 = sky.cloudWindMatrix1.value;
    const a0 = sky.cloudWindAltMatrix0.value, a1 = sky.cloudWindAltMatrix1.value;
    const mb = sky.cloudMaskBoost.value, ms = sky.cloudMaskShift.value, th = sky.cloudThickness.value;
    const ca = sky.cloudAmbientColor.value, cs = sky.cloudSunColor.value, sd = sky.cloudSunDirection.value;
    const wo = sky.cloudWindOffset.value, mo = sky.cloudMaskOffset.value;
    const td = sky.thunderDirection.value, tc = sky.thunderColor.value;
    engine.set_sky_clouds(Float32Array.from([
      m0.x, m0.y, m0.z, m0.w,
      m1.x, m1.y, m1.z, m1.w,
      a0.x, a0.y, a0.z, a0.w,
      a1.x, a1.y, a1.z, a1.w,
      mb.x, mb.y, mb.z, sky.cloudWindMix.value ?? 0,
      ms.x, ms.y, ms.z, sky.cloudCoverage.value ?? 0,
      th.x, th.y, th.z, 0,
      ca.r, ca.g, ca.b, sky.cloudContrast.value ?? 1,
      cs.r, cs.g, cs.b, sky.thunderFlash.value ?? 0,
      sd.x, sd.y, sd.z, sky.horizonOffset.value ?? 0,
      wo.x, wo.y, mo.x, mo.y,
      td.x, td.y, td.z, 0,
      tc.r, tc.g, tc.b, 0,
    ]));
  }
}

async function main() {
  // Telefon/tablet profili; PC'de null (aşağıdaki bütün mobil dallar atlanır).
  const mobile = mobileProfile();
  if (mobile && !navigator.gpu) {
    if (loadingLabel) loadingLabel.textContent = webGpuHelp();
    return;
  }
  if (mobile) limitCarTextures(mobile.carTexture);
  // Mobil katalog derlemede üretilir (package-assets.mjs); geliştirme sunucusunda normal katalog kullanılır.
  const manifestBase = mobile && import.meta.env.PROD ? `${MAP_BASE}${mobile.mapManifest}/` : MAP_BASE;
  // scene.js resize(): iç render sabit 1920×1080 (Rust tarafı); canvas pencerenin native boyutunda,
  // pixelRatioFor('high') = min(dpr, 2, sqrt(6,4M / (w·h))). Son geçiş sabit görüntüyü canvas'a büyütür.
  // Yerel test kısayolu: ?lab=1080|1200|WxH -> canvas tam o boyutta (DPR/pencere yok sayılır), FSR kapalı, FPS sınırı yok.
  // Yalnız 127.0.0.1/localhost'ta çalışır; canlı sitede etkisizdir.
  const isLocalHost = location.hostname === "127.0.0.1" || location.hostname === "localhost";
  const labParam = isLocalHost ? new URLSearchParams(location.search).get("lab") : null;
  // 1080 -> 1920x1080 (16:9), 1200 -> 1920x1200 (16:10), ya da WxH (örn. lab=2560x1600).
  const lab = labParam === "1080" ? { w: 1920, h: 1080 }
    : labParam === "1200" ? { w: 1920, h: 1200 }
    : /^\d{3,4}x\d{3,4}$/.test(labParam || "") ? { w: Number(labParam.split("x")[0]), h: Number(labParam.split("x")[1]) }
    : null;
  const sizeCanvas = () => {
    if (lab) { canvas.width = lab.w; canvas.height = lab.h; return; }
    const w = innerWidth, h = innerHeight;
    const ratio = Math.min(devicePixelRatio || 1, mobile?.pixelRatio ?? 2, Math.sqrt(6_400_000 / Math.max(1, w * h)));
    canvas.width = Math.max(1, Math.round(w * ratio));
    canvas.height = Math.max(1, Math.round(h * ratio));
  };
  sizeCanvas();

  const prefs = await loadPreferences();
  if (loadingLabel) loadingLabel.textContent = "Oyun başlatılıyor…";
  const carPackRequest = fetch(CAR_PACK_URL).catch(() => null);
  const [manifest, compounds] = await Promise.all([
    readManifest(manifestBase),
    fetch(CAR_PACK_URL.replace("physics.pack", "car.json"))
      .then(r => r.json()).then(meta => meta.tyreCompounds ?? []).catch(() => []),
    init(),
  ]);
  // İç render. Referans buffer'ı 16:9 (1920x1080) sabit tutup görüntüyü pencere oranına esnetiyor; 16:10 ekranda bu
  // anamorfik büyütme yazıları dikeyde yumuşatır. Varsayılan: genişlik 1920, yükseklik canvas oranına göre
  // (16:9'da 1920x1080 = referans, 16:10'da 1920x1200). ?render=1080 referans gibi sabit 16:9, 1440 | native | WxH.
  const renderParam = new URLSearchParams(location.search).get("render") || "auto";
  const even = (v) => Math.max(2, Math.round(v / 2) * 2);
  const renderWidth = mobile?.renderWidth;
  const internal = lab ? [lab.w, lab.h] : mobile && renderParam === "auto" ? [renderWidth, even(renderWidth * Math.min(canvas.height, canvas.width) / Math.max(canvas.height, canvas.width))]
    : renderParam === "auto" ? [1920, even(1920 * canvas.height / canvas.width)]
    : renderParam === "native" ? [canvas.width, canvas.height]
    : /^\d+x\d+$/.test(renderParam) ? renderParam.split("x").map(Number)
    : [Math.round((Number(renderParam) || 1080) * 16 / 9), Number(renderParam) || 1080];
  const engine = await createRenderer(canvas, internal, manifest.lights);
  if (lab) engine.set_post_debug(true, false); // FXAA açık, FSR kapalı: canvas = iç render, 1:1
  // Deneysel `?opt=` bayrakları (virgüllü, örn. `?opt=none`, `?opt=prepass`, `?opt=prepass,cull`).
  // Bit eşlemi (mask -> FrameUniform.dbg.y, u32 -> f32):
  //   k8      =  1 (bit0): lamba kısayolu K=8 varyantı
  //   tex     =  2 (bit1): opsiyonel doku yolu
  //   no_cc   =  4 (bit2): clearcoat kapalı
  //   fast    =  8 (bit3): birleşik hızlı yol (tek bit; istenirse k8,tex,no_cc ile birlikte verilebilir)
  //   prepass = 16 (bit4): derinlik ön-geçişi (depth prepass)
  //   cull    = 32 (bit5): ek eleme (cull)
  // Varsayılan (`?opt` yokken): 63 (`extra` = k8 | tex | no_cc | fast | prepass | cull). Eski varsayılan için `?opt=none` (0).
  // `-` öneki biti temizler (örn. `?opt=-no_cc` -> 59; 16 lamba/clearcoat geri açmak için).
  {
    const optStr = new URLSearchParams(location.search).get("opt");
    if (optStr !== null && typeof engine.set_opt_mask === "function") {
      const OPT_BITS = { k8: 1, tex: 2, no_cc: 4, noclearcoat: 4, fast: 8, all: 15, prepass: 16, cull: 32, extra: 48, full: 63 };
      let mask = 63;
      for (const flag of optStr.split(",")) {
        const key = flag.trim().toLowerCase();
        if (!key) continue;
        if (key === "none" || key === "off" || key === "legacy" || key === "0") {
          mask = 0;
        } else if (key.startsWith("-") && key.slice(1) in OPT_BITS) {
          mask &= ~OPT_BITS[key.slice(1)];
        } else if (key in OPT_BITS) {
          mask |= OPT_BITS[key];
        } else {
          console.warn(`bilinmeyen ?opt bayrağı: ${flag.trim()}`);
        }
      }
      engine.set_opt_mask(mask);
      console.info("[opt]", optStr, "mask=" + mask);
    }
  }
  // Gece görünümü (varsayılan, canlı dahil): gösterge kümesi (kırmızı ibre, beyaz LCD, lacivert zemin, kadran sızması)
  // + gece karartması = 16 Aralık deneyinin algısal yarısı (her çarpanın karekökü); yalnız ışık, doku değişmez; gündüz etkisiz.
  // Yalnız yerelde ?dark=a,b,... ile ayar (sırayla: dolgu,rakam,panel,ortam,gökyüzü,kabin,pozlama,gama,lamba,gövde,ampul,kabin-lamba).
  {
    const darkStr = isLocalHost ? (new URLSearchParams(location.search).get("dark") || "") : "";
    if (typeof engine.set_dark === "function") {
      const n = darkStr.split(",").map(Number);
      const def = [1.0, 1.5, 0.35, 0.28, 0.6, 0.17, 0.89, 0.92, 0.87, 0.45, 1.87, 0.25];
      const a = def.map((d, i) => (darkStr.includes(",") && Number.isFinite(n[i]) ? n[i] : d));
      engine.set_dark(true, a[0], new Float32Array(a.slice(1)));
      if (import.meta.env.DEV) window.__darkDefaults = def;
      if (isLocalHost) console.info("[dark] dolgu,rakam,panel,ortam,gökyüzü,kabin,pozlama,gama,lamba,gövde,ampul,kabin-lamba =", a.join(","));
    }
  }
  const scriptNeck = new URLSearchParams(location.search).get("neck") === "script";
  let roadView, roadSegment;
  if (scriptNeck) {
    const gain = name => {
      const raw = localStorage.getItem("neck-csp-script-v1-" + name);
      return raw && Number.isFinite(Number(raw)) ? Number(raw) : 1;
    };
    engine.enable_script_neck(gain("lookahead"), gain("gforce"));
    const { RoadView } = await import("./vendor/src/road-view.js");
    const roads = await fetch(MAP_BASE + "camera-roads.json").then(r => r.ok ? r.json() : null).catch(() => null);
    if (roads) roadView = new RoadView(roads);
  }
  window.__internalRender = internal;
  window.__engine = engine;
  if (isLocalHost && new URLSearchParams(location.search).has("bench")) import("./bench.js").then((m) => m.runBench(engine));
  addEventListener("resize", () => { sizeCanvas(); engine.resize(canvas.width, canvas.height); });
  let acousticNames = [];
  fetch(MAP_BASE + "acoustics.json").then((r) => r.text()).then((t) => {
    engine.set_acoustic_zones(t);
    acousticNames = (JSON.parse(t).zones ?? []).map((z) => z.name);
  }).catch(() => {});
  const { env, owner } = createWorldEnvironment(engine);
  window.__env = env; window.__owner = owner;
  if (new URLSearchParams(location.search).get("clouds") !== "off" && !mobile) owner.pureCloudsV2 = new RustPureCloudsV2(owner, engine);
  loadSkyTextures(engine).catch((e) => console.error("sky textures", e));
  owner.ppFilter = {
    baseCloudTint: new MColor(1, 1, 1),
    profile: { curve: {} },
    browserAdjustments: {},
    setRuntime(_parameters, _hdrScale, info) {
      const tunnel = 1 - Math.min(Math.max(4 * (env.slowVisibility - 0.5), 0), 1);
      refreshPostRuntime(
        { value: env.exposure.value, interior: info.interior, tunnel, daylight: info.daylight },
        {
          browserAdjustments: owner.ppFilter.browserAdjustments,
          bloomStrength: owner.bloom.enabled ? owner.bloom.strength : 0,
        },
      );
    },
    setBloom() {},
  };
  let envMinutes = STARTUP_TIME_OF_DAY;
  const applyTime = (minutes) => { envMinutes = minutes; env.setTimeOfDay(minutes); pushWorld(engine, env, owner); };
  window.__applyTime = applyTime;
  env.setWeather?.("BrokenClouds");
  applyTime(STARTUP_TIME_OF_DAY);
  window.__postFilter = await applyPostProfile(engine, prefs.pure).catch((error) => { console.warn(error); return null; });

  if (loadingLabel) loadingLabel.textContent = "Harita yükleniyor…";
  const carPackResp = await carPackRequest;
  const savedSpawn = prefs.spawn || "shibaura_pa";
  const requestedSpawn = new URLSearchParams(location.search).get("spawn") ?? savedSpawn;
  const spawn = manifest.spawns.find(({ name }) => name === requestedSpawn)
    ?? manifest.spawns.find(({ name }) => name === "spawn_road")
    ?? manifest.spawns.find(({ name }) => name === manifest.defaultSpawn);
  if (!spawn) throw new Error("SRP başlangıç noktası bulunamadı");
  const { position: [sx, sy, sz] } = spawn;
  let activeSpawn = spawn;
  let selectedSpawnName = spawn.name; // Personal choice, never overwritten by a room.
  let roomSettings = null;
  let roomPending = false;
  let multiSelected = false;
  const MP_TRAFFIC_COUNT = 32;
  let lastTrafficSnapAt = 0;
  let prevMpTrafficOn = null;
  let lastSyncHost = null;
  let lastSyncSpawn = null;
  let guestTrafficCleared = false;
  engine.load_manifest(JSON.stringify({ ...manifest, tiles: {} }), spawn.name);
  const map = await MapStreamer.create(engine, manifestBase);
  // ground-fog.js: fast_lane.ai orta çizgisinden billboard sis alanı (hacim gürültüsü yalnız sis hava durumunda yüklenir)
  fetch(`${MAP_BASE}source-data/ai/fast_lane.ai`).then((r) => (r.ok ? r.arrayBuffer() : Promise.reject(new Error(`fast_lane.ai HTTP ${r.status}`))))
    .then((buffer) => { const a = manifest.anchor || [0, 0, 0]; engine.init_ground_fog(new Uint8Array(buffer), a[0], a[1], a[2]); })
    .catch((error) => console.warn("GroundFog:", error.message));
  let fogVolumeLoading = false;
  window.__mapStats = () => ({ spawn: activeSpawn.name, ...map.stats() });
  if (carPackResp?.ok) {
    engine.load_car_pack(new Uint8Array(await carPackResp.arrayBuffer()));
  }

  // Exact Three.js shutoko-map.js drawMinimap (240x140)
  const mmCanvas = $("minimap");
  const mmCtx = mmCanvas?.getContext("2d");
  const mmCfg = manifest.minimap;
  const fullMap = $("full-map");
  const respawn = $("respawn");
  let openRespawn;
  const destination = $("respawn-point");
  const selfMarker = fullMap.querySelector(".map-self");
  const peerMarkers = [];
  const setFullMap = (open) => {
    fullMap.hidden = !open;
    mmCanvas.hidden = open;
  };
  let mmImg = null;
  if (mmCfg?.file) {
    const img = new Image();
    img.alt = "";
    img.onload = () => {
      mmImg = img;
      fullMap.style.aspectRatio = img.naturalWidth + " / " + img.naturalHeight;
      fullMap.style.width = "min(96vw, " + (94 * img.naturalWidth / img.naturalHeight) + "vh)";
      fullMap.prepend(img);
    };
    img.src = MAP_BASE + mmCfg.file;
  }
  // Keep overlapping arrows legible without changing their headings.
  const markerOffset = (x, y, gap) => {
    const distance = Math.hypot(x, y);
    if (distance >= gap) return [0, 0];
    if (!distance) return [gap, 0];
    const extra = gap / distance - 1;
    return [x * extra, y * extra];
  };
  const drawMinimap = (px, pz, heading, peers) => {
    if (!mmCtx || !mmImg || !mmCfg) return;
    const width = mmCanvas.width, height = mmCanvas.height;
    const cx = width * 0.5, cy = height * 0.5;
    const anchor = manifest.anchor || [0, 0, 0];
    const ratioX = mmImg.naturalWidth / mmCfg.sourceWidth;
    const ratioY = mmImg.naturalHeight / mmCfg.sourceHeight;
    const mapX = (px + anchor[0] + mmCfg.X_OFFSET) / mmCfg.SCALE_FACTOR * ratioX;
    const mapY = (pz + anchor[2] + mmCfg.Z_OFFSET) / mmCfg.SCALE_FACTOR * ratioY;
    if (!fullMap.hidden) {
      // The image stays north-up. Move only the markers, in image percentages.
      const place = (marker, x, y) => {
        marker.style.left = (100 * x / mmImg.naturalWidth) + "%";
        marker.style.top = (100 * y / mmImg.naturalHeight) + "%";
      };
      place(selfMarker, mapX, mapY);
      selfMarker.style.transform = `translate(-50%, -50%) rotate(${Math.PI - heading}rad)`;
      let count = 0;
      const zoom = peers?.length ? fullMap.clientWidth / mmImg.naturalWidth : 0;
      for (let i = 0; i < (peers?.length ?? 0); i += 14) {
        const x = mapX + (peers[i] - px) * ratioX / mmCfg.SCALE_FACTOR;
        const y = mapY + (peers[i + 2] - pz) * ratioY / mmCfg.SCALE_FACTOR;
        if (!Number.isFinite(x) || !Number.isFinite(y)) continue;
        if (!peerMarkers[count]) {
          const marker = document.createElement("span");
          marker.className = "map-peer";
          fullMap.append(marker);
          peerMarkers.push(marker);
        }
        const marker = peerMarkers[count++];
        const [dx, dy] = markerOffset((x - mapX) * zoom, (y - mapY) * zoom, 21);
        marker.style.transform = `translate(-50%, -50%) translate(${dx}px, ${dy}px) rotate(${Math.PI - peers[i + 3]}rad)`;
        place(marker, x, y);
      }
      while (peerMarkers.length > count) peerMarkers.pop().remove();
      return;
    }
    const scale = 0.055;
    const sourcePerCanvasX = ratioX / (scale * mmCfg.SCALE_FACTOR);
    const sourcePerCanvasY = ratioY / (scale * mmCfg.SCALE_FACTOR);
    const cover = Math.hypot(width, height);
    const sourceW = cover / sourcePerCanvasX;
    const sourceH = cover / sourcePerCanvasY;
    mmCtx.clearRect(0, 0, width, height);
    mmCtx.save();
    mmCtx.translate(cx, cy);
    mmCtx.rotate((Number(heading) || 0) + Math.PI);
    mmCtx.globalAlpha = 0.9;
    mmCtx.drawImage(mmImg, mapX - sourceW * 0.5, mapY - sourceH * 0.5, sourceW, sourceH, -cover * 0.5, -cover * 0.5, cover, cover);
    // Same rotated map space and scale as the road image. Draw self last.
    if (peers?.length) {
      mmCtx.globalAlpha = 1;
      mmCtx.fillStyle = "#2894ff";
      mmCtx.strokeStyle = "#09192b";
      mmCtx.lineWidth = 2;
      for (let i = 0; i < peers.length; i += 14) {
        const x = (peers[i] - px) * scale;
        const y = (peers[i + 2] - pz) * scale;
        if (!Number.isFinite(x) || !Number.isFinite(y)) continue;
        const [dx, dy] = markerOffset(x, y, 18);
        mmCtx.save();
        mmCtx.translate(x + dx, y + dy);
        mmCtx.rotate(Math.PI - peers[i + 3]);
        mmCtx.beginPath();
        mmCtx.moveTo(0, -9);
        mmCtx.lineTo(-6, 7);
        mmCtx.lineTo(0, 4);
        mmCtx.lineTo(6, 7);
        mmCtx.closePath();
        mmCtx.fill();
        mmCtx.stroke();
        mmCtx.restore();
      }
    }
    mmCtx.restore();
    mmCtx.save();
    mmCtx.translate(cx, cy);
    mmCtx.fillStyle = "#f04438";
    mmCtx.strokeStyle = "#15191b";
    mmCtx.lineWidth = 2.5;
    mmCtx.beginPath();
    mmCtx.moveTo(0, -9); mmCtx.lineTo(-5, 5); mmCtx.lineTo(5, 5);
    mmCtx.closePath(); mmCtx.fill(); mmCtx.stroke();
    mmCtx.restore();
  };

  if (loadingLabel) loadingLabel.textContent = "Araç ve trafik hazırlanıyor…";
  const [carInfo, driverInfo, trafficInfo] = await Promise.all([
    loadR35Car(import.meta.env.DEV && new URLSearchParams(location.search).has("rec") ? recordEngine(engine, "car") : engine, { skinId: prefs.skin }),
    loadR35Driver(import.meta.env.DEV && new URLSearchParams(location.search).has("rec") ? recordEngine(engine, "driver") : engine),
    loadTrafficSystem(import.meta.env.DEV && new URLSearchParams(location.search).has("rec") ? recordEngine(engine, "traffic") : engine, spawn.name),
    map.prepare(((p) => (p ? { x: Number(p.split(",")[0]), y: sy, z: Number(p.split(",")[1]) } : { x: sx, y: sy, z: sz }))(import.meta.env.DEV ? new URLSearchParams(location.search).get("pos") : null)),
  ]);
  // Geliştirme: ?pos=x,z[&heading=h] başlangıcı haritada herhangi bir yol noktasına taşır (en üstteki zemin yüzeyine oturtur).
  const devPos = import.meta.env.DEV ? new URLSearchParams(location.search).get("pos") : null;
  if (devPos) {
    const [dx, dz] = devPos.split(",").map(Number);
    let groundY = null;
    for (let probe = 160; probe > -20 && groundY === null; probe -= 8) {
      const h = engine.map_ground_height(dx, probe, dz);
      if (Number.isFinite(h) && h > -50) groundY = h;
    }
    engine.set_spawn_override(dx, (groundY ?? 30) + 1.2, dz, Number(new URLSearchParams(location.search).get("heading") ?? 0));
    window.__devSpawn = { x: dx, z: dz, groundY, heading: Number(new URLSearchParams(location.search).get("heading") ?? 0) };
  }
  engine.spawn_traffic(Number.isInteger(prefs.traffic.count) ? prefs.traffic.count : 32);
  try {
    engine.init_drive();
  } catch (err) {
    const msg = String(err?.message ?? err);
    console.error("startup init_drive:", msg);
    if (loadingLabel) loadingLabel.textContent = "Hata: " + msg;
    return;
  }
  window.__trafficInfo = trafficInfo;
  window.__carInfo = carInfo;
  window.__driverInfo = driverInfo;
  if (loadingEl) loadingEl.hidden = true;
  window.__ready = true;

  // ---- Ana menü / duraklatma / ayarlar (referans main.js akışı) ----
  const params = new URLSearchParams(location.search);
  let mode = "menu";
  const general = () => { try { return JSON.parse(localStorage.getItem("nightdrive-settings") ?? "{}"); } catch { return {}; } };
  const saveGeneral = (patch) => { try { localStorage.setItem("nightdrive-settings", JSON.stringify({ ...general(), ...patch })); } catch {} };
  let fpsLimit = [0, 60, 90, 120].includes(Number(prefs.general.fps)) ? Number(prefs.general.fps) : 120;
  const toastEl = $("toast");
  let toastTimer = 0;
  const showToast = (text) => {
    if (!toastEl) return;
    toastEl.textContent = text;
    toastEl.classList.add("show");
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => toastEl.classList.remove("show", "spawn-error"), 2200);
  };
  let audioStartFn = () => {};
  let silenceAudio = () => {};
  let settingsFrom = "menu";
  let sessionEpoch = 0;
  const setMode = (next) => {
    const leavingDrive = next === "menu" && (
      mode === "playing" ||
      mode === "paused" ||
      (mode === "settings" && settingsFrom === "paused") ||
      !!roomSettings?.spawned
    );
    if (next === "playing" && mode !== "playing") { audioStartFn(); }
    mode = next;
    if (mode !== "playing") { if (respawn.open) respawn.close(); setFullMap(false); }
    engine.clear_controls();
    if (leavingDrive) {
      sessionEpoch++;
      if (mp.roomCode || mp.ws) mp.leave();
      if (roomSettings) applyRoom(null);
      if (multiSelected) setMpMode(false);
      if (typeof engine.set_remote_players === "function") engine.set_remote_players(new Float32Array(0));
      mpRemotesCleared = true;
      while (peerMarkers.length) peerMarkers.pop().remove();
      syncMpHud();
      silenceAudio();
    }
    $("menu").hidden = mode !== "menu";
    $("hud").hidden = mode === "menu";
    if ($("pause")) $("pause").hidden = mode === "menu";
    $("pause-panel").hidden = mode !== "paused";
    $("settings-panel").hidden = mode !== "settings";
    $("apps-edge").hidden = mode !== "playing";
    $("apps-sidebar").hidden = mode !== "playing";
    if (mode !== "playing") {
      setAppBarVisible(false);
      for (const id of ["camera-app", "sound-app", "traffic-app", "lights-app", "environment-app"]) { const el = $(id); if (el) el.hidden = true; }
      document.querySelectorAll(".apps-rail button").forEach((b) => b.setAttribute("aria-expanded", "false"));
    }
    document.body.classList.toggle("playing", mode !== "menu");
    document.body.dataset.mode = mode === "settings" ? settingsFrom === "menu" ? "menu" : "paused" : mode;
  };
  let activeTrafficProfile = trafficInfo.profile;
  let startingSpawn = false;
  const skinSelect = $("car-skin");
  let loadedSkin = prefs.skin;
  // Multiplayer pose: local headlight mode (0 kapalı, 1 kısa, 2 uzun) + selected skin linear RGB.
  let headlightMode = 0;
  const skinById = new Map(); // skinId -> skins.json entry
  const skinColorCache = new Map(); // skinId -> [r, g, b] linear
  let activeSkinColor = [0.07, 0.075, 0.09];
  const srgbToLinear = (c) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
  const parseSkinHex = (hex) => {
    if (typeof hex !== "string" || !hex.startsWith("#")) return null;
    const body = hex.length === 9 ? hex.slice(3) : hex.length === 7 ? hex.slice(1) : null;
    if (!body || !/^[0-9a-fA-F]{6}$/.test(body)) return null;
    const v = [0, 2, 4].map((i) => parseInt(body.slice(i, i + 2), 16) / 255);
    if (!v.every(Number.isFinite)) return null;
    return v.map(srgbToLinear);
  };
  // skin.preview dominant parlak/doymuş boya rengi, 16x16 offscreen örnek.
  // Merkez ağırlıklı: köşelerdeki fon/zemin elenir; koyu ve gri pikseller
  // sayılmaz (AOBODY3 asla örneklenmez: gri AO/dekal maskesidir, boya değil!).
  const sampleSkinImage = (src) => new Promise((resolve) => {
    const img = new Image();
    img.onload = () => {
      try {
        const canvas = document.createElement("canvas");
        canvas.width = 16; canvas.height = 16;
        const ctx = canvas.getContext("2d", { willReadFrequently: true });
        ctx.drawImage(img, 0, 0, 16, 16);
        const px = ctx.getImageData(0, 0, 16, 16).data;
        let r = 0, g = 0, b = 0, n = 0;
        for (let y = 0; y < 16; y++) {
          for (let x = 0; x < 16; x++) {
            const i = (y * 16 + x) * 4;
            if (px[i + 3] < 128) continue;
            // Merkezden uzak köşeler genelde fon: yarıçapı ~0.9'un üstünü ele.
            const nx = (x / 15 - 0.5) * 2, ny = (y / 15 - 0.5) * 2;
            if (nx * nx + ny * ny > 0.81) continue;
            const pr = px[i], pg = px[i + 1], pb = px[i + 2];
            const mx = Math.max(pr, pg, pb), mn = Math.min(pr, pg, pb);
            if (mx < 40) continue; // karanlık zemin/gölge değil boya
            if (mx - mn < 18) continue; // gri/beyaz fon değil doymuş boya
            r += pr; g += pg; b += pb; n++;
          }
        }
        if (!n) return resolve(null);
        resolve([r / n / 255, g / n / 255, b / n / 255].map(srgbToLinear));
      } catch { resolve(null); }
    };
    img.onerror = () => resolve(null);
    img.src = src;
  });
  const refreshSkinColor = (skinId) => {
    const skin = skinById.get(skinId);
    // carPaint.enabled === false ise color alanı güvenilmezdir
    // (örn. red-2: devre dışı beyaz "#FFF7EFEF"!). Yalnız açıkken kullan.
    const cp = skin?.cmSkin?.carPaint;
    const parsed = (cp && cp.enabled !== false) ? parseSkinHex(cp?.color) : null;
    if (parsed) {
      activeSkinColor = parsed;
      skinColorCache.set(skinId, parsed);
      return Promise.resolve(parsed);
    }
    // Devre dışı carPaint'te carPaint3 yedeğine bak (colors[0] öncelikli).
    const cp3 = skin?.cmSkin?.carPaint3;
    const parsed3 = parseSkinHex(cp3?.colors?.[0] ?? cp3?.color);
    if (parsed3) {
      activeSkinColor = parsed3;
      skinColorCache.set(skinId, parsed3);
      return Promise.resolve(parsed3);
    }
    if (skinColorCache.has(skinId)) {
      activeSkinColor = skinColorCache.get(skinId);
      return Promise.resolve(activeSkinColor);
    }
    // AOBODY3.webp asla örneklenmez (gri AO maskesi). Yalnız preview;
    // örnek boş dönerse kırmızı tonlar için kırmızı, yoksa varsayılan.
    const fallback = /^red/i.test(skinId ?? "") ? [0.72, 0.06, 0.06] : [0.07, 0.075, 0.09];
    const src = skin?.preview || null;
    if (!src) {
      activeSkinColor = fallback;
      skinColorCache.set(skinId, fallback);
      return Promise.resolve(activeSkinColor);
    }
    return sampleSkinImage(src).then((c) => {
      const color = c ?? fallback;
      skinColorCache.set(skinId, color);
      if ((skinSelect?.value ?? skinId) === skinId) activeSkinColor = color;
      return color;
    });
  };
  let recoveryRetryAt = 0;
  const startGame = async (requested, recovering = false) => {
    if (startingSpawn || roomPending) return;
    if (multiSelected && !roomSettings) {
      $("mp-status").textContent = "Önce oda kur veya bir odaya katıl.";
      return;
    }
    const room = roomSettings;
    const epoch = sessionEpoch;
    const skinId = skinSelect.value;
    // Ensure the pose color matches skins.json before any sendPose runs.
    try { await refreshSkinColor(skinId); } catch {}
    if (skinSelect.options.length && skinId && skinId !== loadedSkin) {
      startingSpawn = true;
      skinSelect.disabled = startBtn.disabled = true;
      startBtn.dataset.state = "preparing";
      startBtn.textContent = "Kaplama yükleniyor…";
      try {
        loadedSkin = null;
        engine.clear_car();
        window.__carInfo = await loadR35Car(engine, { skinId });
        loadedSkin = skinId;
        try { await refreshSkinColor(skinId); } catch {}
        mp.sendSkin(skinId);
      } catch (err) {
        console.error(err);
        showToast("Kaplama yüklenemedi. Tekrar dene.");
        return;
      } finally {
        startingSpawn = false;
        startBtn.dataset.state = "ready";
        startBtn.textContent = "Oyna";
        syncRoomControls();
      }
      if (mode !== "menu" && mode !== "paused") return;
    }
    if (epoch !== sessionEpoch || room !== roomSettings) return;
    const targetName = recovering ? activeSpawn.name : (room && typeof requested === "string" ? requested : room?.spawn ?? selectedSpawnName);
    const reserved = room?.spots.get(targetName);
    const target = manifest.spawns.find(s => s.name === targetName);
    if (!target) return;
    const dev = !room && target === spawn && window.__devSpawn;
    const origin = dev ? [dev.x, (dev.groundY ?? 30) + 1.2, dev.z] : target.position;
    const heading = dev && Number.isFinite(dev.heading) ? dev.heading : target.heading;
    const [x, y, z] = reserved ?? origin;
    startingSpawn = true;
    startBtn.disabled = true;
    if (room) syncRoomControls();
    startBtn.textContent = "Hazırlanıyor…";
    startBtn.dataset.state = "preparing";
    try {
      // Existing collision jobs finish through map.update even while spawning.
      await map.pendingCollision;
      if (epoch !== sessionEpoch || room !== roomSettings) return;
      if (target !== activeSpawn || !map.collisionReady({ x, y, z })) await map.prepare({ x, y, z });
      if (epoch !== sessionEpoch || room !== roomSettings) return;
      const profile = trafficProfileForSpawn(target.name);
      if (profile !== activeTrafficProfile) {
        activeTrafficProfile = (await loadTrafficRoads(engine, target.name)).profile;
      }
      if (epoch !== sessionEpoch || room !== roomSettings) return;
      let position = origin;
      if (room) {
        const spots = reserved ? [reserved] : roomSpots(engine, target);
        if (!spots.length) throw new Error("Güvenli başlangıç yeri bulunamadı.");
        // MP kurtarma (aynı spawn): relay yanıt vermezse yerel noktaya dön,
        // yoksa araç sonsuza kadar düşer.
        const isMpRecovery = recovering && room.spawned && target === activeSpawn;
        try {
          position = await mp.requestSpawn(spots, targetName);
        } catch (spawnErr) {
          if (!isMpRecovery) throw spawnErr;
          position = spots[0] ?? origin;
        }
        if (epoch !== sessionEpoch || room !== roomSettings) return;
        if (!position) throw new Error(reserved ? "Başlangıç yerin dolu. Biraz sonra tekrar dene." : "Boş başlangıç yeri yok.");
        if (!spots.some(s => s.every((v, i) => v === position[i]))) throw new Error("Başlangıç yeri doğrulanamadı.");
        room.spots.set(targetName, position);
      }
      engine.set_spawn_override(...position, heading);
      const spawnChangedRegion = target !== activeSpawn;
      if (spawnChangedRegion && !room) engine.spawn_traffic(trafficState.enabled ? trafficState.count : 0);
      engine.init_drive();
      activeSpawn = target;
      recoveryRetryAt = 0;
      if (room) {
        room.spawned = true;
        if (respawn.open) respawn.close();
        setFullMap(false);
        syncMpTrafficAndCollisions({ spawnChanged: spawnChangedRegion, forceSpawn: spawnChangedRegion });
        syncRoomOptionControls();
      }
      if (!recovering || mode === "playing") setMode("playing");
      showToast(recovering ? "Araç başlangıç noktasına döndü." : "");
    } catch (err) {
      if (epoch !== sessionEpoch || room !== roomSettings) return;
      // Başarısız kurtarma denemesi beklemesin: hemen yeniden denensin.
      if (recovering) recoveryRetryAt = 0;
      const message = err?.message ?? String(err);
      if (respawn.open) $("respawn-status").textContent = message;
      else if (room && mode === "menu") roomStatus.textContent = message;
      else {
        toastEl.classList.add("spawn-error");
        showToast(message);
      }
    } finally {
      startingSpawn = false;
      startBtn.textContent = "Oyna";
      startBtn.dataset.state = "ready";
      syncRoomControls();
    }
  };
  const pauseGame = () => { if (mode === "playing") setMode("paused"); };
  const resumeGame = () => { if (mode === "paused") setMode("playing"); };
  const openSettings = () => { settingsFrom = mode === "paused" ? "paused" : "menu"; setMode("settings"); $("settings-done").focus(); };
  const closeSettings = () => { if (mode !== "settings") return; setMode(settingsFrom === "paused" ? "paused" : "menu"); };
  const startBtn = $("start");
  startBtn.textContent = "Oyna";
  startBtn.dataset.state = "ready";
  startBtn.addEventListener("click", startGame);
  $("settings-open").addEventListener("click", openSettings);
  $("pause-settings").addEventListener("click", openSettings);
  $("settings-done").addEventListener("click", closeSettings);
  $("resume").addEventListener("click", resumeGame);
  const requestRestart = () => roomSettings ? openRespawn() : startGame();
  $("restart").addEventListener("click", requestRestart);
  $("quit").addEventListener("click", () => { setMode("menu"); });
  $("brand")?.addEventListener("click", (e) => { e.preventDefault(); if (mode !== "menu") setMode("menu"); });
  $("pause")?.addEventListener("click", pauseGame);

  // Menüde yalnız önizlemeyi değiştir. Aracı son seçimle sürüşe girerken kur.
  fetch("/cars/bkxhm-nissan-gtr-21-rb-kit/skins.json").then((r) => r.json()).then((d) => {
    const sel = $("car-skin");
    sel.replaceChildren(...d.skins.map((k) => new Option(k.name, k.id)));
    sel.value = prefs.skin && d.skins.some((k) => k.id === prefs.skin) ? prefs.skin : d.default;
    const carImg = document.querySelector(".garage-car img");
    const carPreview = carImg?.getAttribute("src");
    loadedSkin = sel.value;
    for (const k of d.skins) skinById.set(k.id, k);
    // Resolve the local paint color synchronously from cmSkin.carPaint.color
    // when available, before any sendPose runs with the default color.
    refreshSkinColor(sel.value).catch(() => {});
    const previews = new Map(d.skins.map(k => [k.id, k.preview || carPreview]));
    const syncPreview = () => {
      const src = previews.get(sel.value);
      if (carImg && src && carImg.getAttribute("src") !== src) carImg.src = src;
    };
    syncPreview();
    sel.addEventListener("input", syncPreview);
    sel.addEventListener("change", async () => {
      syncPreview();
      try { localStorage.setItem("nightdrive-car-skin:bkxhm-nissan-gtr-21-rb-kit", sel.value); } catch {}
      // Rengi ÖNCE tazele (activeSkinColor hemen güncellenir), SONRA skin id'yi
      // yayınla; pose rengiyle skinId asla ayrışmaz.
      try { await refreshSkinColor(sel.value); } catch {}
      mp.sendSkin(sel.value);
    });
    $("garage-skin-row").hidden = false;
    // Liste açıldığında yakın seçeneklerin küçük resimlerini hazırla.
    const warmNeighbors = () => {
      if (navigator.connection?.saveData) return;
      for (const offset of [-1, 1, 2]) {
        const src = d.skins[sel.selectedIndex + offset]?.preview;
        if (!src) continue;
        const image = new Image();
        image.fetchPriority = "low";
        image.src = src;
      }
    };
    sel.addEventListener("focus", warmNeighbors);
    sel.addEventListener("change", warmNeighbors);
  }).catch(() => {});
  {
    // Referans SPAWN_LABELS ve spawnList (aynı konumdaki tekrarlar elenir)
    const labels = {
      tatsumi_pa: "Tatsumi PA", main_layout: "Tatsumi PA", tatsumi_pa_traffic: "Tatsumi PA (trafik)", shibaura_pa_traffic: "Shibaura PA (trafik)",
      daishi_pa: "Daishi PA", heiwajima_pa_n: "Heiwajima PA (kuzey)", heiwajima_pa_s: "Heiwajima PA (güney)", shibaura_pa: "Shibaura PA", yoyogi_pa: "Yoyogi PA",
    };
    const seen = new Set();
    const list = [];
    const dflt = manifest.spawns.find((k) => k.name === manifest.defaultSpawn);
    for (const k of [dflt, ...manifest.spawns].filter(Boolean)) {
      const key = k.position.map((v) => Math.round(v)).join(",");
      if (!seen.has(key)) { seen.add(key); list.push(k); }
    }
    const sel = $("spawn-point");
    sel.replaceChildren(...list.map((k) => new Option(labels[k.name] ?? k.name, k.name)));
    sel.value = list.some((k) => k.name === spawn.name) ? spawn.name : list[0].name;
    // main_layout and Tatsumi PA share the same map pixel and display name.
    const unique = list.filter((s, i) => list.findIndex(t => labels[t.name] === labels[s.name]) === i);
    const anchor = manifest.anchor ?? [0, 0, 0];
    for (const point of unique) {
      const label = labels[point.name] ?? point.name;
      const marker = document.createElement("div");
      marker.className = "spawn-pin";
      marker.dataset.label = label.replace(" (kuzey)", " K").replace(" (güney)", " G");
      marker.dataset.point = label;
      marker.style.left = 100 * (point.position[0] + anchor[0] + mmCfg.X_OFFSET) / (mmCfg.SCALE_FACTOR * mmCfg.sourceWidth) + "%";
      marker.style.top = 100 * (point.position[2] + anchor[2] + mmCfg.Z_OFFSET) / (mmCfg.SCALE_FACTOR * mmCfg.sourceHeight) + "%";
      if (label === "Shibaura PA" || label.includes("kuzey")) marker.classList.add("left");
      if (label === "Tatsumi PA") marker.classList.add("above");
      fullMap.append(marker);
    }
    const highlight = () => {
      for (const pin of fullMap.querySelectorAll(".spawn-pin")) {
        pin.classList.toggle("selected", pin.dataset.point === labels[destination.value]);
      }
    };
    destination.addEventListener("change", highlight);
    openRespawn = () => {
      if (!roomSettings?.spawned || startingSpawn || respawn.open) return;
      clearInput();
      destination.replaceChildren(...unique.map(point => {
        const name = labels[point.name] === labels[roomSettings.spawn] ? roomSettings.spawn : point.name;
        return new Option(labels[name] ?? name, name);
      }));
      destination.value = roomSettings.spawn;
      highlight();
      $("respawn-status").textContent = "";
      setFullMap(true);
      if (mode === "paused") $("pause-panel").hidden = true;
      respawn.showModal();
    };
    respawn.addEventListener("cancel", e => { if (startingSpawn) e.preventDefault(); });
    respawn.addEventListener("close", () => {
      if (mode === "paused") {
        $("pause-panel").hidden = false;
        $("restart").focus();
      }
      setFullMap(false);
      fullMap.querySelector(".selected")?.classList.remove("selected");
    });
    $("respawn-cancel").onclick = () => respawn.close();
    respawn.querySelector("form").onsubmit = async e => {
      e.preventDefault();
      if (startingSpawn) return;
      $("respawn-status").textContent = "Hazırlanıyor…";
      await startGame(destination.value);
    };
    $("garage-spawn-row").hidden = list.length < 2;
    sel.addEventListener("change", () => {
      if (roomSettings || roomPending) {
        if (roomSettings?.guest && !roomSettings.spawned && !startingSpawn) roomSettings.spawn = sel.value;
        else sel.value = roomSettings?.spawn ?? selectedSpawnName;
        return;
      }
      if (multiSelected) return;
      selectedSpawnName = sel.value;
      try { localStorage.setItem("shutoko.spawn", selectedSpawnName); } catch {}
      const u = new URL(location.href);
      if (u.searchParams.has("spawn")) {
        u.searchParams.delete("spawn");
        history.replaceState(null, "", u.toString());
      }
    });
  }
  const volumeInput = $("volume");
  const fpsSelect = $("fps-limit");
  fpsSelect.value = String(fpsLimit);
  fpsSelect.addEventListener("change", () => { fpsLimit = Number(fpsSelect.value); set_frame_limit(fpsLimit); saveGeneral({ fps: fpsLimit }); });
  const hapticsEnabledInput = $("haptics-enabled");
  const hapticsStrengthInput = $("haptics-strength");
  const storedGeneral = general();
  if (hapticsEnabledInput) hapticsEnabledInput.checked = storedGeneral.haptics !== false;
  if (hapticsStrengthInput) hapticsStrengthInput.value = String(Number.isFinite(storedGeneral.hapticsStrength) ? Math.max(0, Math.min(100, storedGeneral.hapticsStrength)) : 70);
  hapticsEnabledInput?.addEventListener("change", (e) => saveGeneral({ haptics: e.target.checked }));
  hapticsStrengthInput?.addEventListener("input", (e) => saveGeneral({ hapticsStrength: +e.target.value }));
  const haptics = new Haptics({
    engine,
    getEnabled: () => hapticsEnabledInput ? hapticsEnabledInput.checked : true,
    getStrength: () => (Number(hapticsStrengthInput?.value ?? 70) || 0) / 100,
  });
  if (import.meta.env.DEV) window.__haptics = haptics;
  if (loadingEl) loadingEl.hidden = true;
  document.body.dataset.mode = "menu";
  $("hud").hidden = true;

  // Sağdaki uygulama çubuğu (referans setAppBarVisible: .visible sınıfı + inert)
  const sidebar = $("apps-sidebar");
  const edge = $("apps-edge");
  let appBarVisible = false;
  const setAppBarVisible = (visible) => {
    appBarVisible = Boolean(visible);
    sidebar.classList.toggle("visible", appBarVisible);
    const unavailable = mode !== "playing" || !appBarVisible;
    sidebar.inert = unavailable;
    sidebar.setAttribute("aria-hidden", String(unavailable));
  };
  window.__setAppBarVisible = setAppBarVisible;
  sidebar.inert = true;
  edge.addEventListener("focus", () => setAppBarVisible(true));
  edge.addEventListener("click", () => setAppBarVisible(true));
  document.addEventListener("pointermove", (event) => {
    if (mode !== "playing" || event.pointerType !== "mouse" || event.buttons) return;
    if (event.clientX >= window.innerWidth - 14) { setAppBarVisible(true); return; }
    if (appBarVisible && event.clientX < sidebar.getBoundingClientRect().left - 18) setAppBarVisible(false);
  });

  // ---- Sağ uygulama çubuğu paneller: referans modülleri doğrudan kullanılır ----
  let camMode = 0;
  const views = ["cockpit", "chase", "bonnet", "bumper", "exterior"];
  const cameraLabels = ["Kokpit", "Takip kamerası", "Kaput kamerası", "Tampon kamerası"];
  function changeView(orbit = false) {
    camMode = engine.cycle_camera(orbit);
    canvas.dataset.view = views[camMode];
    if (!orbit) showToast(cameraLabels[camMode]);
  }
  canvas.dataset.view = views[camMode];
  canvas.addEventListener("wheel", e => {
    if (camMode !== 4) return;
    e.preventDefault();
    engine.zoom_exterior(e.deltaY);
  }, { passive: false });
  const clearInput = () => engine.clear_controls();
  let soundApp = null;
  let pureApps = null;
  const closeApps = () => {
    for (const id of ["camera-app", "environment-app", "traffic-app"]) {
      $(id).hidden = true;
      $(id + "-toggle").setAttribute("aria-expanded", "false");
    }
    soundApp?.close();
    pureApps?.close();
  };
  const openApp = (id) => {
    const wasOpen = !$(id).hidden;
    closeApps();
    if (wasOpen) return setAppBarVisible(true);
    clearInput();
    setAppBarVisible(true);
    const el = $(id);
    el.style.left = ""; el.style.top = ""; el.style.transform = "";
    el.hidden = false;
    $(id + "-toggle").setAttribute("aria-expanded", "true");
  };
  window.__closeApps = closeApps;
  makePopupDraggable($("sound-app"), $("sound-app").querySelector(".camera-app-header"));
  for (const id of ["camera-app", "environment-app"]) {
    makePopupDraggable($(id), $(id).querySelector(".camera-app-header"));
    $(id + "-toggle").addEventListener("click", () => openApp(id));
    $(id).querySelector("#camera-app-close, #environment-app-close, [data-close]")?.addEventListener("click", () => {
      closeApps(); setAppBarVisible(true); $(id + "-toggle").focus();
    });
  }
  $("traffic-app-toggle").addEventListener("click", (e) => {
    // traffic-planner kendi aç/kapa mantığını çalıştırır; diğer panelleri kapatmak için önce biz kapatırız
    for (const id of ["camera-app", "environment-app"]) { $(id).hidden = true; $(id + "-toggle").setAttribute("aria-expanded", "false"); }
    soundApp?.close();
    pureApps?.close();
  }, true);

  // Kamera (referans ui/camera-panel.js + camera-settings.js)
  let cameraSettings = normalizeCameraSettings(prefs.camera);
  const applyCamera = () => {
    const c = cameraSettings;
    engine.set_camera_settings(c.fov, c.x, c.y, -c.forward, c.pitch, true);
    engine.set_camera_yaw(c.yaw);
  };
  applyCamera();
  mountCameraPanel({
    app: $("camera-app"),
    status: $("camera-app-status"),
    saveButton: $("camera-app-save"),
    resetButton: $("camera-app-reset"),
    storageKey: "nightdrive-camera-settings",
    defaults: DEFAULT_CAMERA_SETTINGS,
    normalize: normalizeCameraSettings,
    getSettings: () => cameraSettings,
    setSettings: (value) => { cameraSettings = value; applyCamera(); },
    getScene: () => ({ setCameraSettings: applyCamera }),
    hasReadError: () => false,
    clearReadError: () => {},
    onRender: () => {},
  });

  // Saat ve hava (referans ui/environment-panel.js: tüm Pure LCS + CSP WeatherFX seçenekleri canlı bağlı)
  const envSettings = { ...general(), timeOfDay: STARTUP_TIME_OF_DAY, weather: "BrokenClouds" };
  const { setTimeOfDay, setWeather } = mountEnvironmentPanel({
    timeInput: $("environment-time"),
    timeValue: $("environment-time-value"),
    period: $("environment-period"),
    weatherSelect: $("environment-weather"),
    globalWeatherSelect: null,
    status: $("environment-app-status"),
    saveButton: $("environment-app-save"),
    resetButton: $("environment-app-reset"),
    weatherOptions: [...PURE_WEATHER_OPTIONS, ...CSP_WEATHER_OPTIONS],
    settings: envSettings,
    defaultTimeOfDay: DEFAULT_TIME_OF_DAY,
    normalizeWeatherName,
    weatherPresets: WEATHER_PRESETS,
    normalizeTimeOfDay: (value) => { const v = Number(value); return Number.isFinite(v) ? ((Math.round(v) % 1440) + 1440) % 1440 : DEFAULT_TIME_OF_DAY; },
    formatTimeOfDay,
    getDayCycle,
    getScene: () => ({
      worldEnvironment: {
        setTimeOfDay: applyTime,
        setWeather: (name) => { env.setWeather?.(name); pushWorld(engine, env, owner); },
      },
    }),
    getPureApps: () => pureApps,
    markRenderDirty: () => {},
    saveSettings: () => { saveGeneral({ timeOfDay: envSettings.timeOfDay, weather: envSettings.weather }); return true; },
  });

  // Trafik (referans traffic-planner.js; Rust motoruna adaptör)
  const trafficState = { enabled: true, count: 32, speedScale: 1, aggression: 0.5 };
  const pushTraffic = () => engine.configure_traffic(!roomSettings && trafficState.enabled, trafficState.count, trafficState.speedScale, trafficState.aggression);
  const trafficAdapter = {
    running: true, status: trafficInfo.error ? "error" : "ready", error: trafficInfo.error || "",
    set enabled(v) { trafficState.enabled = v; pushTraffic(); }, get enabled() { return trafficState.enabled; },
    set count(v) { trafficState.count = v; pushTraffic(); }, get count() { return trafficState.count; },
    set speedScale(v) { trafficState.speedScale = v; pushTraffic(); }, get speedScale() { return trafficState.speedScale; },
    set aggression(v) { trafficState.aggression = v; pushTraffic(); }, get aggression() { return trafficState.aggression; },
    set closedLanes(list) {
      const values = list instanceof Set ? [...list] : Array.from(list ?? []);
      const ids = values.map((v) => Number(v)).filter((v) => Number.isInteger(v) && v >= 0);
      if (typeof engine.set_traffic_closed_lanes === "function") engine.set_traffic_closed_lanes(Uint32Array.from(ids));
    }, prepare() {}, reset() { engine.reseed_traffic(); },
  };
  const trafficPlanner = mountTrafficPlanner({
    getTraffic: () => trafficAdapter,
    getPlayer: () => null,
    onOpen: () => { clearInput(); setAppBarVisible(true); },
    onClose: () => setAppBarVisible(true),
  });

  // ---- MP room traffic selection; other room settings stay fixed ----
  const readMpOptControls = () => ({
    traffic: ($("mp-opt-traffic")?.value ?? "true") !== "false",
    trafficDensity: "high",
    playerCollision: true,
    trafficCollision: true,
  });
  const syncMpTrafficAndCollisions = (opts = {}) => {
    let isHost = false;
    try { isHost = !!mp.status().isHost; } catch { isHost = false; }
    if (!roomSettings) {
      try { engine.set_mp_traffic_mode?.(0); } catch {}
      try { engine.set_collision_flags?.(true, true); } catch {}
      pushTraffic();
      lastSyncHost = null;
      lastSyncSpawn = activeSpawn?.name ?? null;
      prevMpTrafficOn = null;
      guestTrafficCleared = false;
      return;
    }
    const trafficOn = roomSettings.traffic !== false;
    const count = trafficOn ? MP_TRAFFIC_COUNT : 0;
    const playerCol = true;
    const trafficCol = trafficOn;
    if (isHost) {
      try { engine.set_mp_traffic_mode?.(1); } catch {}
      try { engine.set_collision_flags?.(playerCol, trafficCol); } catch {}
      try { engine.configure_traffic?.(Boolean(trafficOn && count > 0), count, 1.0, 0.5); } catch {}
      const spawnName = roomSettings.spawn ?? activeSpawn?.name ?? null;
      const justBecameHost = lastSyncHost !== true;
      const spawnChanged = opts.spawnChanged || lastSyncSpawn !== spawnName || lastSyncSpawn !== activeSpawn?.name;
      if (trafficOn && count > 0 && (justBecameHost || spawnChanged || opts.forceSpawn)) {
        try { engine.spawn_traffic?.(count); } catch {}
      }
      lastSyncHost = true;
      lastSyncSpawn = spawnName;
      guestTrafficCleared = false;
      prevMpTrafficOn = trafficOn;
    } else {
      try { engine.set_mp_traffic_mode?.(2); } catch {}
      try { engine.configure_traffic?.(false, 0, 1.0, 0.5); } catch {}
      try { engine.set_collision_flags?.(playerCol, trafficCol); } catch {}
      if (!trafficOn && !guestTrafficCleared) {
        try { engine.set_traffic_guest_state?.(new Float32Array(0)); } catch {}
        guestTrafficCleared = true;
      } else if (trafficOn) {
        guestTrafficCleared = false;
      }
      lastSyncHost = false;
      lastSyncSpawn = roomSettings.spawn ?? activeSpawn?.name ?? null;
      prevMpTrafficOn = trafficOn;
    }
  };
  const syncRoomOptionControls = () => {
    const traffic = roomSettings ? roomSettings.traffic !== false : readMpOptControls().traffic;
    const options = $("mp-room-options");
    if (options) options.hidden = !!roomSettings;
    const select = $("mp-opt-traffic");
    if (select && select.value !== String(traffic)) select.value = String(traffic);
    if (select) select.disabled = !!roomSettings || roomPending;
  };

  // ---- Çok oyunculu (multiplayer.js relay istemcisi) ----
  const mp = new MultiplayerClient();
  window.__mp = mp;
  let mpRemotesCleared = true;
  const mpWsUrl = () => {
    const isLocal = location.hostname === "127.0.0.1" || location.hostname === "localhost";
    const override = isLocal ? new URLSearchParams(location.search).get("ws") : null;
    if (override && /^wss?:\/\//.test(override)) return override;
    return import.meta.env.VITE_WS_URL || (isLocal ? "ws://127.0.0.1:8782" : "");
  };
  const mpNameInput = $("mp-name");
  const mpCodeInput = $("mp-code");
  const mpLeaveBtn = $("mp-leave");
  try {
    const savedMpName = sanitizePlayerName(localStorage.getItem("nightdrive-mp-name") ?? "");
    if ([...savedMpName].length >= 2 && mpNameInput) mpNameInput.value = savedMpName;
  } catch {}
  let lastMpHudText = null, lastMpHudHidden = null;
  const syncMpHud = (st) => {
    const hud = $("mp-hud");
    if (!hud) return;
    const s = st ?? mp.status();
    const text = s.roomCode ? `ODA ${s.roomCode} · ${s.peerCount} oyuncu · ${s.rttMs} ms` : "";
    const hidden = !(s.roomCode && mode === "playing");
    if (text !== lastMpHudText) { hud.textContent = lastMpHudText = text; }
    if (hidden !== lastMpHudHidden) { hud.hidden = lastMpHudHidden = hidden; }
  };
  const spawnSelect = $("spawn-point");
  const roomStatus = $("mp-status");
  const DEFAULT_MP_HINT = "Oyuncu adını girip oda kur veya kodla katıl";
  const setMpStatus = (text, isError = false) => {
    if (!roomStatus) return;
    roomStatus.textContent = text;
    roomStatus.dataset.error = isError ? "true" : "false";
  };
  const syncRoomControls = () => {
    const locked = !!roomSettings || roomPending || startingSpawn;
    spawnSelect.disabled = roomPending || startingSpawn || (!!roomSettings && (!roomSettings.guest || roomSettings.spawned));
    skinSelect.disabled = startingSpawn || roomPending;
    destination.disabled = $("respawn-cancel").disabled = $("respawn-go").disabled = startingSpawn;
    if (mpNameInput) mpNameInput.disabled = locked;
    $("mp-create").disabled = $("mp-join").disabled = mpCodeInput.disabled = locked;
    if (mpLeaveBtn) {
      mpLeaveBtn.hidden = !roomSettings;
      mpLeaveBtn.disabled = startingSpawn || roomPending;
    }
    $("mp-mode-single").disabled = startingSpawn;
    $("mp-mode-multi").disabled = startingSpawn;
    startBtn.disabled = startingSpawn || roomPending || (multiSelected && !roomSettings);
    for (const button of document.querySelectorAll("#traffic-app-toggle, #environment-app-toggle, [data-pure-open='PurePlanner']")) {
      button.disabled = !!roomSettings;
    }
    syncRoomOptionControls();
  };
  const applyRoom = (settings) => {
    roomSettings = settings;
    fullMap.classList.toggle("in-room", !!settings);
    $("pause-panel").classList.toggle("in-room", !!settings);
    if (!settings && respawn.open) respawn.close();
    spawnSelect.value = settings?.spawn ?? selectedSpawnName;
    if (!spawnSelect.value) spawnSelect.selectedIndex = 0;
    syncRoomControls();
    trafficPlanner.close();
    pureApps?.close();
    syncRoomOptionControls();
    syncMpTrafficAndCollisions({ forceSpawn: !!settings });
    // Keep the planner's saved slots and the solo environment untouched.
    env.setWeather(settings?.weather ?? envSettings.weather);
    applyTime(settings?.timeOfDay ?? envSettings.timeOfDay);
    pureApps?.refreshWorld();
  };
  const setMpMode = (multi) => {
    multiSelected = multi;
    $("mp-panel").hidden = !multi;
    $("mp-mode-single").setAttribute("aria-pressed", String(!multi));
    $("mp-mode-multi").setAttribute("aria-pressed", String(multi));
    if (!multi && (roomPending || mp.roomCode || mp.ws)) mp.leave();
    if (!multi && roomSettings) applyRoom(null);
    if (!multi && !roomSettings) spawnSelect.value = selectedSpawnName;
    if (multi && !roomSettings && !roomPending) setMpStatus(DEFAULT_MP_HINT, false);
    syncRoomControls();
  };
  // Remote skin: apply the id immediately for color, then ensure textures.
  // ensureRemoteSkin is async and may be mid-flight/failed once, so retry.
  // appliedPeerSkins memoizes confirmed skins: pong (2 sn) onRoomChange
  // must not re-apply every peer's skin over and over.
  const remoteSkinRetryTimers = new Map(); // key -> timeout id
  const appliedPeerSkins = new Map(); // peerId -> skinId (textures ready)
  const applyPeerSkin = (peerId, skinId, attempt = 0) => {
    if (!skinId || appliedPeerSkins.get(peerId) === skinId) return;
    if (!mp.peersMeta.has(peerId)) return;
    try { engine.set_remote_player_skin?.(peerId, skinId); } catch {}
    ensureRemoteSkin(engine, skinId).then(() => {
      const cur = mp.peersMeta.get(peerId)?.skin;
      if (cur && cur !== skinId) return; // peer switched skin mid-flight
      if (!mp.peersMeta.has(peerId)) return;
      // Re-apply after textures are ready so the skin binds reliably.
      try { engine.set_remote_player_skin?.(peerId, skinId); } catch {}
      appliedPeerSkins.set(peerId, skinId);
    }).catch(() => {
      if (attempt < 2) {
        const key = `${peerId}:${skinId}:${attempt}`;
        if (remoteSkinRetryTimers.has(key)) return;
        const timer = setTimeout(() => {
          remoteSkinRetryTimers.delete(key);
          if (mp.peersMeta.get(peerId)?.skin !== skinId) return; // departed or switched
          applyPeerSkin(peerId, skinId, attempt + 1);
        }, attempt === 0 ? 500 : 2000);
        remoteSkinRetryTimers.set(key, timer);
      }
    });
  };
  mp.onRoomChange = (st) => {
    // Yeniden bağlanma denemesi sürerken oda durumunu koru; yıkma, yalnız bilgi ver.
    if (st.reconnecting) {
      setMpStatus("Bağlantı koptu, yeniden bağlanılıyor…", false);
      syncMpHud(st);
      return;
    }
    // Drop memo/retry state for departed peers; clear all on room exit.
    const liveIds = new Set((st.peers || []).map((p) => p.id));
    for (const id of appliedPeerSkins.keys()) if (!liveIds.has(id)) appliedPeerSkins.delete(id);
    if (!st.roomCode) {
      for (const timer of remoteSkinRetryTimers.values()) clearTimeout(timer);
      remoteSkinRetryTimers.clear();
      appliedPeerSkins.clear();
    }
    for (const p of st.peers || []) {
      if (p.id !== st.selfId && p.skin) {
        applyPeerSkin(p.id, p.skin);
      }
    }
    if (!st.roomCode && roomSettings) {
      const wasInDrive = mode !== "menu";
      applyRoom(null);
      if (st.disconnected && wasInDrive) {
        setMode("menu");
        setMpMode(true);
        setMpStatus("Oda bağlantısı kesildi.", true);
        return;
      }
      setMpStatus(st.disconnected ? "Oda bağlantısı kesildi." : DEFAULT_MP_HINT, !!st.disconnected);
      syncMpHud(st);
      return;
    }
    if (st.roomCode && roomSettings) {
      let changed = false;
      if (st.settings && typeof st.settings === "object") {
        const next = {
          traffic: st.settings.traffic !== false,
          trafficDensity: "high",
          playerCollision: true,
          trafficCollision: true,
        };
        if (next.traffic !== roomSettings.traffic || next.trafficDensity !== roomSettings.trafficDensity
          || next.playerCollision !== roomSettings.playerCollision || next.trafficCollision !== roomSettings.trafficCollision) {
          Object.assign(roomSettings, next);
          changed = true;
        }
      }
      let hostChanged = false;
      try {
        const nowHost = !!mp.status().isHost;
        if (lastSyncHost !== null && nowHost !== lastSyncHost) hostChanged = true;
      } catch {}
      if (changed || hostChanged) {
        syncRoomOptionControls();
        syncMpTrafficAndCollisions({ forceSpawn: hostChanged || changed });
        syncRoomControls();
      } else {
        syncRoomOptionControls();
      }
    }
    if (st.roomCode && roomSettings && st.peerCount === roomSettings.peerCount && !st.settings) {
      setMpStatus(`ODA ${st.roomCode} · ${st.peerCount} oyuncu · ${st.rttMs} ms`, false);
      syncMpHud(st);
      return;
    }
    if (roomSettings) roomSettings.peerCount = st.peerCount;
    if (st.roomCode) setMpStatus(`ODA ${st.roomCode} · ${st.peerCount} oyuncu · ${st.rttMs} ms`, false);
    else if (!roomPending && roomStatus?.dataset.error !== "true") setMpStatus(DEFAULT_MP_HINT, false);
    syncMpHud(st);
  };
  $("mp-mode-single").addEventListener("click", () => setMpMode(false));
  $("mp-mode-multi").addEventListener("click", () => setMpMode(true));
  mpLeaveBtn?.addEventListener("click", () => {
    if (startingSpawn || roomPending) return;
    mp.leave();
    if (roomSettings) applyRoom(null);
    setMpStatus("Odadan ayrıldın. Yeni oda kur veya kodla katıl.", false);
  });
  mpNameInput?.addEventListener("input", () => {
    if (roomStatus?.dataset.error === "true") setMpStatus(DEFAULT_MP_HINT, false);
  });
  mpNameInput?.addEventListener("blur", () => {
    const cleaned = sanitizePlayerName(mpNameInput.value);
    mpNameInput.value = cleaned;
    try {
      if ([...cleaned].length >= 2) localStorage.setItem("nightdrive-mp-name", cleaned);
      else localStorage.removeItem("nightdrive-mp-name");
    } catch {}
  });
  mpCodeInput?.addEventListener("input", () => {
    const cleaned = sanitizeRoomCode(mpCodeInput.value);
    if (mpCodeInput.value !== cleaned) mpCodeInput.value = cleaned;
    if (roomStatus?.dataset.error === "true") setMpStatus(DEFAULT_MP_HINT, false);
  });
  const enterRoom = async (create) => {
    if (roomPending || roomSettings || startingSpawn) return;
    const name = sanitizePlayerName(mpNameInput?.value ?? "");
    if (mpNameInput) mpNameInput.value = name;
    if (!name) {
      setMpStatus("Önce oyuncu adını gir.", true);
      mpNameInput?.focus();
      return;
    }
    if ([...name].length < 2) {
      setMpStatus("Oyuncu adı en az 2 karakter olmalı.", true);
      mpNameInput?.focus();
      return;
    }
    const code = sanitizeRoomCode(mpCodeInput?.value ?? "");
    if (mpCodeInput) mpCodeInput.value = code;
    if (!create && code.length !== 4) {
      setMpStatus("4 haneli oda kodunu gir.", true);
      mpCodeInput?.focus();
      return;
    }
    try { localStorage.setItem("nightdrive-mp-name", name); } catch {}
    roomPending = true;
    syncRoomControls();
    setMpStatus(create ? "Oda açılıyor…" : "Odaya katılınıyor…", false);
    const slowConnection = setTimeout(() => {
      if (multiSelected && roomPending && !mp.connected)
        setMpStatus("Sunucuya bağlanılıyor… İlk bağlantı biraz sürebilir.", false);
    }, 4000);
    try {
      // Resolve the local paint color from skins.json before the relay
      // learns our skin id, so first poses never carry the default color.
      try { await refreshSkinColor(skinSelect.value); } catch {}
      const st = create
        ? await mp.createRoom(name, { spawn: spawnSelect.value, timeOfDay: envMinutes, weather: envSettings.weather, ...readMpOptControls(), skin: skinSelect.value }, mpWsUrl())
        : await mp.joinRoom(code, name, mpWsUrl(), skinSelect.value);
      if (!multiSelected) { mp.leave(); return; }
      const settings = st.settings;
      if (!settings || !Array.from(spawnSelect.options).some(o => o.value === settings.spawn)) {
        mp.leave();
        throw new Error("Odanın başlangıç noktası bu sürümde yok.");
      }
      applyRoom({
        guest: !create, spawned: false, spots: new Map(),
        peerCount: st.peerCount,
        spawn: settings.spawn,
        timeOfDay: Number.isFinite(settings.timeOfDay) && settings.timeOfDay >= 0 && settings.timeOfDay < 1440 ? settings.timeOfDay : STARTUP_TIME_OF_DAY,
        weather: Object.hasOwn(WEATHER_PRESETS, settings.weather) ? settings.weather : "BrokenClouds",
        traffic: settings.traffic !== false,
        trafficDensity: "high",
        playerCollision: true,
        trafficCollision: true,
      });
    } catch (err) {
      if (!multiSelected) return;
      setMpStatus(err?.message ?? String(err), true);
    } finally {
      clearTimeout(slowConnection);
      roomPending = false;
      syncRoomControls();
    }
  };
  $("mp-create").addEventListener("click", () => enterRoom(true));
  $("mp-join").addEventListener("click", () => enterRoom(false));
  mpNameInput?.addEventListener("keydown", (e) => {
    if (e.key === "Enter") {
      e.preventDefault();
      enterRoom(sanitizeRoomCode(mpCodeInput?.value ?? "").length !== 4);
    }
  });
  mpCodeInput?.addEventListener("keydown", (e) => {
    if (e.key === "Enter") {
      e.preventDefault();
      enterRoom(false);
    }
  });
  // Host -> guest traffic hit relay: forward remote hits into the host sim.
  try {
    mp.onTrafficHit = ({ slot, spawnGen, closing, hitX, hitY, hitZ, nx, nz }) => {
      try {
        if (!roomSettings || !mp.status().isHost) return;
        if (!roomSettings.traffic || roomSettings.trafficCollision === false) return;
        if (typeof engine.apply_remote_traffic_hit === "function") {
          engine.apply_remote_traffic_hit(slot, spawnGen, closing, hitX, hitY, hitZ, nx, nz);
        }
      } catch {}
    };
  } catch {}
  $("mp-opt-traffic")?.addEventListener("change", syncRoomOptionControls);

  // Pure Config / Planner (referans modülü). Rust'ta henüz olmayan sahne özellikleri (bulut, hava, bölge ışığı) için boş adaptör.
  const pureScene = { worldEnvironment: env, quality: "high", setQuality() {}, ppFilter: owner.ppFilter, bloom: owner.bloom, map: { /* referansta setRegionBrightnesses tanımlı değil: pure-apps çağrısı `?.` ile boşa düşer (bölge parlaklığı referansta etkisiz) */ } };
  const simSettings = { simDate: new Date().toISOString().slice(0, 10) };
  pureApps = mountPureApps({
    host: $("pure-apps-host"),
    getScene: () => pureScene,
    getRoomWeather: () => roomSettings?.weather,
    getTime: () => envSettings.timeOfDay,
    getTimestamp: () => {
      const [year, month, day] = simSettings.simDate.split("-").map(Number);
      const time = envSettings.timeOfDay;
      return new Date(year, month - 1, day, Math.floor(time / 60), time % 60, 0, 0).getTime();
    },
    getWeather: () => env.weatherName ?? "Clear",
    setTime: (value) => !roomSettings && setTimeOfDay(value),
    setDate: (value) => { if (!roomSettings && /^\d{4}-\d{2}-\d{2}$/.test(value)) simSettings.simDate = value; },
    setWeather: (name, fromPurePlanner) => !roomSettings && setWeather(name, false, fromPurePlanner),
    setVolume: (value) => { audioVol = Math.min(1, Math.max(0, value / 100)); },
    onRender: () => {},
    onOpen: () => {
      clearInput();
      for (const id of ["camera-app", "environment-app", "traffic-app"]) { $(id).hidden = true; $(id + "-toggle").setAttribute("aria-expanded", "false"); }
      soundApp?.close();
      setAppBarVisible(true);
    },
  });
  pureApps?.setWeatherOverride?.(envSettings.weather);

  if (import.meta.env.DEV) window.__pureApps = pureApps;

  // Real R35 FMOD engine/turbo/shift/rain audio + procedural CabinAudio (wiper/rain-on-roof)
  const fmod = new FmodAudio();
  const gamepad = new GamepadControls();
  // Emre kararı (2026-12-12): Rust varsayılan gamepad+müzik ayarı = kendi JS ayarı.
  // Vendor dosyası referansla birebir tutulur; Rust varsayılanı burada tohumlanır
  // (kayıt yoksa yazılır, kullanıcı değişikliği ezilmez).
  const RUST_DEFAULT_GAMEPAD_TUNING = { steeringSpeed: .18, steeringFilter: .7,
    speedSensitivity: .13, steeringGamma: 1, steeringDeadzone: .07, returnSpeed: .6,
    raceForce: 1, raceDamping: .988, feedbackGain: 1, feedbackSame: .5,
    feedbackOpposite: 1, feedbackGamma: 1 };
  try {
    if (localStorage.getItem("nightdrive-gamepad-force") == null)
      localStorage.setItem("nightdrive-gamepad-force", JSON.stringify(RUST_DEFAULT_GAMEPAD_TUNING));
    if (localStorage.getItem("nightdrive-device-music") == null)
      localStorage.setItem("nightdrive-device-music", "auto");
  } catch {}
  const gamepadTuning = mountGamepadTuning($("gamepad-tuning"));
  // drive-physics.js gamepadModel(): ?csp=1 CSP Force, ?aga=2 Advanced Assist, varsayılan 3 klavye modeli.
  const gamepadModel = /[?&]csp\b/.test(location.search) ? 1 : /[?&]aga\b/.test(location.search) ? 2 : 3;
  // drive-physics.js setScriptFrame: yumuşatılmış kare süresi (CSP betiği için).
  let scriptDt = 1 / 60;
  const damageEl = $("damage");
  const hudText = [$("gear"), $("speed")];
  const hudRings = [$("rpm-fill"), $("turbo-fill")];
  // JS parity (ui/hud.js updateGauges): rpm >= limiter (8100) iken .near-limiter
  // sınıfı vites + devir halkasını kırmızıya çevirir. Sınıf değişimi DOM'a yalnız değişince yazılır.
  const hudGauge = hudText[0]?.parentElement?.parentElement ?? null;
  let lastLimited = false;
  for (const b of document.querySelectorAll("[data-control]")) {
    b.addEventListener("pointerdown", (e) => {
      e.preventDefault();
      if (mode !== "playing" || respawn.open) return;
      b.setPointerCapture(e.pointerId);
      engine.control_event(b.dataset.control, true);
    });
    for (const name of ["pointerup", "pointercancel", "lostpointercapture"]) {
      b.addEventListener(name, () => engine.control_event(b.dataset.control, false));
    }
  }
  let touch = null, touchHandbrake = false;
  if (mobile) {
    const { mountTouchControls, enterImmersive } = await import("./touch-controls.js");
    touch = mountTouchControls({
      kind: mobile.kind,
      isPlaying: () => mode === "playing" && !respawn.open,
      onShift: (step) => engine.control_event(step > 0 ? "KeyE" : "KeyQ", true),
      onHandbrake: (on) => { touchHandbrake = on; },
      onPause: pauseGame,
      onView: () => changeView(),
    });
    for (const id of ["start", "resume"]) $(id)?.addEventListener("click", enterImmersive);
  }
  const gamepadMenu = createGamepadMenuController({
    getMode: () => mode,
    ui: {
      menu: $("menu"),
      "pause-panel": $("pause-panel"),
      "settings-panel": $("settings-panel"),
      loading: $("loading"),
    },
    isLoading: () => $("loading")?.hidden !== false,
    start: () => mode === "paused" ? requestRestart() : startGame(),
    resume: () => resumeGame(),
    closeSettings: () => closeSettings(),
  });
  // Oyun sırasında fare 3 sn hareketsiz kalırsa imleç gizlenir (CSS: body.cursor-idle)
  {
    let cursorTimer = 0;
    const wakeCursor = () => {
      document.body.classList.remove("cursor-idle");
      clearTimeout(cursorTimer);
      if (mode === "playing") cursorTimer = setTimeout(() => { if (mode === "playing") document.body.classList.add("cursor-idle"); }, 3000);
    };
    window.addEventListener("pointermove", wakeCursor, { passive: true });
    window.addEventListener("pointerdown", wakeCursor, { passive: true });
  }

  let cabinAudio = null;
  let contactAudio = null;

  let lastAudioBackfire = 0;
  let lastAudioGear = null;
  if (import.meta.env.DEV) window.__fmod = fmod;
  let audioVol = Number.isFinite(prefs.general.volume) ? prefs.general.volume / 100 : 0.6;
  let audioStarted = false;
  let audioReady = false;
  const startAudioOnce = async () => {
    if (audioStarted) return;
    audioStarted = true;
    try {
      await fmod.prepare(null, "bkxhm-nissan-gtr-21-rb-kit");
      await fmod.startAudio();
      if (fmod.context && !cabinAudio) cabinAudio = new CabinAudio(fmod.context);
      if (fmod.context && !contactAudio) contactAudio = new ContactAudio(fmod.context);
      audioReady = true;
    } catch (e) {
      console.warn("FMOD init warning:", e);
    }
  };
  audioStartFn = startAudioOnce;
  silenceAudio = () => {
    if (fmod.ready && fmod.audioEnabled) {
      fmod.root?.setVolume(0);
      if (!fmod.suspended) {
        fmod.root?.setPaused(true);
        if (fmod.bufferedOutput) fmod.outputNode?.port?.postMessage({ type: "reset" });
        fmod.studio?.update();
        fmod.ctx?.suspend();
        fmod.suspended = true;
      }
    }
    cabinAudio?.update?.({ volume: 0, muted: true, playing: false, hidden: true }, 0);
    contactAudio?.update?.(null, null, 0);
  };
  window.addEventListener("pointerdown", startAudioOnce, { once: true });
  window.addEventListener("keydown", startAudioOnce, { once: true });
  const setVolume = (percent) => {
    audioVol = percent / 100;
    if (volumeInput) volumeInput.value = percent;
    saveGeneral({ volume: percent });
  };
  if (volumeInput) volumeInput.value = Math.round(audioVol * 100);
  let soundMaster = 1;
  soundApp = mountSoundApp({
    toggle: $("sound-app-toggle"),
    panel: $("sound-app"),
    onChange: (mix) => { fmod.userMix = mix; soundMaster = (mix.master ?? 100) / 100; },
    onOpen: () => {
      clearInput();
      for (const id of ["camera-app", "environment-app", "traffic-app"]) { $(id).hidden = true; $(id + "-toggle").setAttribute("aria-expanded", "false"); }
      setAppBarVisible(true);
    },
    onClose: () => setAppBarVisible(true),
  });
  volumeInput?.addEventListener("input", (e) => setVolume(+e.target.value));


  const pioneerMusic = new PioneerMusicDisplay();
  let pioneerHasTrack = false;
  // device-music.js L224: PioneerMusicDisplay.enabled her zaman 1 (boşta koyu ekran, Spotify bağlıyken parça ekranı)
  pioneerMusic.update();
  updatePioneerScreen(engine, pioneerMusic.canvas);
  engine.set_pioneer_music_active?.(true);
  const musicBtn = $("device-music-connect");
  const musicStatus = $("device-music-status");
  if (musicBtn && musicStatus) {
    connectDeviceMusic(musicBtn, musicStatus, (track) => {
      pioneerMusic.setTrack(track);
      pioneerHasTrack = Boolean(track);
      pioneerMusic.update();
      updatePioneerScreen(engine, pioneerMusic.canvas);
    });
  }
  let lastPioneerMs = 0;
  const controlKeys = ["KeyW", "KeyA", "KeyS", "KeyD", "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight", "Space", "KeyQ", "KeyE", "KeyT", "Tab"];
  window.addEventListener("keydown", async (e) => {
    if (respawn.open) {
      if (e.code === "Enter" && e.target === destination && !startingSpawn) {
        e.preventDefault();
        respawn.querySelector("form").requestSubmit();
      }
      return;
    }
    // Yazı alanlarında tuşlar yazıya aittir; kaydırıcı/onay kutusu/seçim kutusu odakta kalsa bile oyun tuşları (R dahil) çalışır.
    const typing = e.target instanceof HTMLTextAreaElement
      || (e.target instanceof HTMLInputElement && !["range", "checkbox", "radio", "button", "color"].includes(e.target.type));
    if (typing) {
      if (e.code === "Escape") closeSettings();
      return;
    }
    if ((e.target instanceof HTMLInputElement || e.target instanceof HTMLSelectElement) && mode === "playing"
        && !["Escape", "KeyP"].includes(e.code)) e.target.blur();
    if (e.code === "Escape" || e.code === "KeyP") {
      e.preventDefault();
      if (!fullMap.hidden) { setFullMap(false); return; }
      if (mode === "playing") {
        const anyOpen = appBarVisible
          || [...document.querySelectorAll(".mini-app,.camera-app")].some((el) => !el.hidden)
          || !document.querySelector("#pure-apps-host > section")?.hidden;
        if (anyOpen) {
          setAppBarVisible(false);
          closeApps();
        } else pauseGame();
      } else if (mode === "paused") resumeGame();
      else if (mode === "settings") closeSettings();
      return;
    }
    if (e.code === "KeyM" && mode === "playing" && !e.ctrlKey && !e.metaKey && !e.altKey) {
      e.preventDefault();
      if (!e.repeat && mmImg) setFullMap(fullMap.hidden);
      return;
    }
    if (e.code === "KeyF") {
      try {
        if (document.fullscreenElement) await document.exitFullscreen();
        else await document.documentElement.requestFullscreen();
      } catch {}
      return;
    }
    if (e.code === "F3") { document.body.classList.toggle("perf-detail"); e.preventDefault(); return; }
    if (mode !== "playing") return;
    if (e.code === "Tab" && (e.shiftKey || e.altKey || e.ctrlKey || e.metaKey ||
        e.target?.closest?.('button,a,input,select,textarea,[contenteditable="true"]'))) return;
    if (controlKeys.includes(e.code)) e.preventDefault();
    if (e.repeat) return;
    engine.control_event(e.code, true);
    if (e.code === "KeyR") {
      requestRestart();
      return;
    }
    if (e.code === "KeyC" || e.code === "Tab" || e.code === "F2") {
      e.preventDefault();
      changeView(e.code === "F2");
    }
    if (e.code === "KeyT") {
      const current = engine.tyre_indices()[0];
      const next = compounds[(compounds.findIndex(c => c.index === current) + 1) % compounds.length];
      if (next && engine.set_tyre_compound(next.index)) {
        showToast("LASTİK " + next.name.toLocaleUpperCase("tr-TR"));
      } else showToast("Lastik değiştirilemedi");
    }
    if (e.code === "KeyL") {
      headlightMode = engine.cycle_headlights();
      showToast(["FARLAR KAPALI", "KISA FAR", "UZUN FAR"][headlightMode]);
    }
    if (e.code === "KeyV" || e.code === "KeyB") {
      wiperMode = e.code === "KeyB" ? Math.min(2, wiperMode + 1) : Math.max(0, wiperMode - 1);
      try { localStorage.setItem("nightdrive-wiper-mode", String(wiperMode)); } catch {}
      showToast(["SİLECEK OTO", "SİLECEK YAVAŞ", "SİLECEK HIZLI"][wiperMode]);
    }
    if (e.code === "KeyZ") {
      signal = signal === -1 ? 0 : -1;
      engine.set_signal?.(signal);
    }
    if (e.code === "KeyX") {
      signal = signal === 1 ? 0 : 1;
      engine.set_signal?.(signal);
    }
    if (e.code === "KeyG") {
      hazards = !hazards;
      engine.set_hazards?.(hazards);
    }
  });
  window.addEventListener("blur", () => { engine.clear_controls(); pauseGame(); });
  document.addEventListener("visibilitychange", () => { if (document.hidden) { engine.clear_controls(); pauseGame(); } });
  window.addEventListener("keyup", (e) => engine.control_event(e.code, false));

  // Uzak sürücülerin motor sesi: konumu yerel araç uzayına çevir, varsa
  // gerçek rpm/gaz telemetrisini kullan (rölanti + nötrde gaz sesiyle),
  // yoksa hızdan rpm/gaz tahmin et (pakette rpm yok, legacy paket).
  // Render dünyası: x = oyuncu.x - uzak.x, z = oyuncu.z - uzak.z.
  const REMOTE_GEAR_TOP_KMH = [62, 100, 140, 180, 225, 270];
  function buildRemoteAudio(remotes, localPos, localHeading) {
    if (!remotes || remotes.length < 14 || !Number.isFinite(localHeading)) return [];
    const out = [];
    const cl = Math.cos(localHeading), sl = Math.sin(localHeading);
    for (let i = 0; i + 14 <= remotes.length; i += 14) {
      const rx = remotes[i], ry = remotes[i + 1], rz = remotes[i + 2];
      const yaw = remotes[i + 3], speed = remotes[i + 4];
      if (!Number.isFinite(rx) || !Number.isFinite(ry) || !Number.isFinite(rz)
        || !Number.isFinite(yaw) || !Number.isFinite(speed)) continue;
      const dx = localPos[0] - rx, dy = ry - localPos[1], dz = localPos[2] - rz;
      const dist = Math.hypot(dx, dz);
      if (dist > 160) continue;
      // motor: uzak araç uzayında (0, 0.6, -1.1) -> dünya (Ry(yaw))
      const ex = -1.1 * Math.sin(yaw), ez = -1.1 * Math.cos(yaw);
      const wx = dx + ex, wy = dy + 0.6, wz = dz + ez;
      const kmh = Math.abs(speed) * 3.6;
      const brake = remotes[i + 5];
      const peerId = remotes[i + 13];
      const peerAud = typeof mp.getPeerAudio === "function" ? mp.getPeerAudio(peerId) : null;
      let rpm, throttle;
      if (peerAud && peerAud.rpm > 0) {
        // Gerçek telemetri: rölantide sıcak VR38DETT dış bankası için
        // en az 0.22 akustik yük, nötrde gazlayınca 1.0'a kadar.
        rpm = Math.min(8500, Math.max(850, peerAud.rpm));
        throttle = Math.max(0.22, Math.min(1, peerAud.throttle >= 0 ? peerAud.throttle : 0));
      } else {
        let gear = REMOTE_GEAR_TOP_KMH.findIndex((top) => kmh <= top * 0.92);
        if (gear < 0) gear = REMOTE_GEAR_TOP_KMH.length - 1;
        rpm = Math.min(7600, Math.max(900, 900 + (kmh / REMOTE_GEAR_TOP_KMH[gear]) * 6200));
        throttle = brake > 0.3 ? 0.15 : (kmh > 2 ? 0.55 : 0.22);
      }
      // FMOD 3B sönüme ek manuel sönüm: 25 m'de yarı, 160 m'de ~20'de 1 (kesim üstü zaten elenir).
      const gain = 1 / (1 + (dist / 25) * (dist / 25));
      out.push({
        id: remotes[i + 13], rpm, throttle, dist, gain,
        position: { x: wx * cl - wz * sl, y: wy, z: wx * sl + wz * cl },
      });
    }
    out.sort((a, b) => a.dist - b.dist);
    return out.slice(0, 4);
  }
  let prevGpA = false, prevGpX = false, prevGpUp = false;
  let signal = 0, hazards = false;
  let wiperMode = Number(prefs.wipers) || 0;
  let wiperPhase = 0;
  // Engine::read_pose / read_frame. Keep the JS objects used by FMOD and the HUD stable.
  // frameData[48] steerAngle, [49] bodyPitch, [50] bodyRoll (0 when the core writes fewer floats).
  const pose = new Float64Array(5);
  const frameData = new Float64Array(51);
  const tPost = { pos: frameData.subarray(0, 3), wheels: Array.from({ length: 4 }, () => ({})) };
  let rafRate = 0;
  let lastStream = 0;

  // Sağ tık basılı tutarak etrafa bakma (referans main.js: dragging/mouseYaw/mousePitch, bırakınca merkeze döner)
  let looking = false, lastPointer = null, mouseYaw = 0, mousePitch = 0;
  const clampv = (v, lo, hi) => Math.min(hi, Math.max(lo, v));
  canvas.addEventListener("contextmenu", (e) => e.preventDefault());
  canvas.addEventListener("pointerdown", (e) => {
    if (e.button === 2 && mode === "playing") {
      e.preventDefault();
      canvas.setPointerCapture(e.pointerId);
      looking = true;
      lastPointer = { x: e.clientX, y: e.clientY };
    }
  });
  canvas.addEventListener("pointermove", (e) => {
    if (!looking || !lastPointer) return;
    mouseYaw = clampv(mouseYaw - (e.clientX - lastPointer.x) * 0.003, -1.35, 1.35);
    mousePitch = clampv(mousePitch - (e.clientY - lastPointer.y) * 0.003, -1.05, 0.45);
    lastPointer = { x: e.clientX, y: e.clientY };
  });
  for (const type of ["pointerup", "pointercancel", "lostpointercapture"]) {
    canvas.addEventListener(type, () => { looking = false; lastPointer = null; mouseYaw = 0; mousePitch = 0; });
  }

  window.__stats = () => {
    const [cpuFrameP50, cpuFrameP95] = cpu_frame_summary();
    const sorted = [...frame_history()].sort((a, b) => a - b);
    const mean = sorted.reduce((s, v) => s + v, 0) / Math.max(1, sorted.length);
    const pct = (q) => sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * q))] || 0;
    return {
      frames: sorted.length, fpsLimit, rafRate, cpuFrameP50, cpuFrameP95,
      fps: +(1000 / Math.max(0.1, mean)).toFixed(1),
      mean: +mean.toFixed(2),
      p50: +pct(0.5).toFixed(1),
      p95: +pct(0.95).toFixed(1),
      p99: +pct(0.99).toFixed(1),
      telemetry: JSON.parse(engine.telemetry_json()),
    };
  };

  let respawnDirection = 0;
  function browserFrame(now, dtSec, fps, rate) {
    rafRate = rate;
    const pad = gamepad.poll(!document.hidden && document.hasFocus?.() !== false, gamepadTuning.values.steeringDeadzone);
    // drive-physics.js: boşta kol klavyeyi kesmez (pad.drive null → klavye yolu).
    // Dokunmatik yalnız mobilde ve kol bağlı değilken devreye girer; PC'de touch null'dır.
    const touchDrive = touch?.poll(dtSec, mode === "playing" && !respawn.open && !pad) ?? null;
    const padDrive = touchDrive ?? (mode === "playing" && !respawn.open ? pad?.drive : null);
    const gpSteerFiltered = touchDrive ? touchDrive.steer : shapeGamepadSteering((padDrive ?? { steer: 0 }).steer,
      gamepadTuning.values.steeringDeadzone, gamepadTuning.values.steeringGamma);
    const choosingSpawn = respawn.open;
    if (choosingSpawn) {
      const direction = Math.sign(pad?.menuY || pad?.menuX || 0);
      if (!startingSpawn) {
        if (pad?.back || pad?.pause) respawn.close();
        else if (pad?.confirm) respawn.querySelector("form").requestSubmit();
        else if (direction && direction !== respawnDirection) {
          const n = destination.options.length;
          destination.selectedIndex = (destination.selectedIndex + direction + n) % n;
          destination.dispatchEvent(new Event("change"));
        }
      }
      respawnDirection = direction;
    } else if (mode !== "playing") {
      respawnDirection = 0;
      gamepadTuning.close();
      if (pad) gamepadMenu.handle(pad, now / 1000);
    } else {
      document.body.classList.remove("gamepad-navigation");
      const tc = $("touch-controls");
      if (tc) tc.hidden = !matchMedia("(pointer: coarse)").matches;
    }
    if (mode === "playing") {
      engine.update_look(dtSec, looking, looking ? mouseYaw : (pad?.lookX ?? 0),
        looking ? mousePitch : (pad?.lookY ?? 0));
    }
    engine.read_pose(pose);
    const [x, y, z, heading, speed] = pose;
    const position = { x, y, z };
    if (scriptNeck && dtSec > 0) {
      const road = camMode === 0 && speed > 1 ? roadView?.ahead(position, heading, roadSegment) : null;
      roadSegment = road?.segment;
      if (road) engine.set_neck_road(road.distance, road.forward, road.side, ...road.direction);
      else engine.set_neck_road(-1, 0, 0, 0, 0, 0);
    }
    if (!startingSpawn) {
      // Her kare: biten indirmeleri motora yükle. 100 ms'de bir: yeni karo/çarpışma kararı.
      const decide = now - lastStream >= 100;
      if (decide) lastStream = now;
      map.update(position, heading, speed, decide);
    } else {
      // Drain the pending collision queue without scheduling another region.
      map.update(position, heading, speed, false);
    }
    // Referans WorldEnvironment: hava, roof, pozlama, sis, ışıklar (her kare)
    {
      const interior = camMode === 0;
      syncCamera(owner, engine);
      env.update({ nativePosition: position, heading, car: { view: interior ? "cockpit" : "chase" } }, dtSec);
      const moon = owner.moonlight.color;
      const sky = owner.sky.material.uniforms;
      const boost = sky.cloudMaskBoost.value, offset = sky.cloudMaskOffset.value;
      wiperPhase = env.rs.apply_frame(engine, dtSec, wiperMode, performance.now(),
        moon.r, moon.g, moon.b, boost.x, boost.y, boost.z, offset.x, offset.y, sky.horizonOffset.value ?? 0);
      if (!fogVolumeLoading && !mobile && engine.ground_fog_wants_volume()) {
        fogVolumeLoading = true;
        fetch("/presets/pure/groundfog/smoke3D.r8").then((r) => (r.ok ? r.arrayBuffer() : Promise.reject(new Error(`smoke3D HTTP ${r.status}`))))
          .then((buffer) => engine.set_ground_fog_volume(new Uint8Array(buffer)))
          .catch((error) => { fogVolumeLoading = false; console.warn("GroundFog volume:", error.message); });
      }
    }
    if (pioneerHasTrack && now - lastPioneerMs >= 500) {
      lastPioneerMs = now;
      pioneerMusic.update();
      updatePioneerScreen(engine, pioneerMusic.canvas);
    }

    let gpHorn = false;
    if (touchDrive) {
      const gt = gamepadTuning.values;
      engine.apply_gamepad_race_tuning(gt.returnSpeed, gamepadModel, gt.raceForce, gt.raceDamping,
        gt.feedbackGain, gt.feedbackSame, gt.feedbackOpposite, gt.feedbackGamma);
      scriptDt += (Math.min(dtSec, 1 / 20) - scriptDt) * 0.1;
      engine.gamepad_script_dt(scriptDt);
    }
    if (pad && !choosingSpawn) {
      if (pad.pause) {
        if (mode === "playing") pauseGame();
        else if (mode === "paused") resumeGame();
      }
      if (mode === "playing" && !respawn.open) {
        if (pad.tuning) gamepadTuning.toggle();
        if (gamepadTuning.isOpen) {
          gamepadTuning.navigate(pad, now / 1000);
        } else {
          if (pad.lights) {
            headlightMode = engine.cycle_headlights();
            showToast(["FARLAR KAPALI", "KISA FAR", "UZUN FAR"][headlightMode]);
          }
          if (pad.view) {
            changeView();
          }
        }
        gpHorn = pad.horn;
        const drive = pad.drive ?? { steer: 0, throttle: 0, brake: 0 };
        // CSP Gamepad Force Race profile (gamepad-tuning.js canlı değerleriyle)
        const gt = gamepadTuning.values;
        // drive-physics.js: dokununca kol devralır ama klavye gaz/fren maskesi hâlâ işler (bridge birleşimi).
        if (padDrive) {
          engine.apply_gamepad_race_tuning(gt.returnSpeed, gamepadModel,
            gt.raceForce, gt.raceDamping, gt.feedbackGain, gt.feedbackSame,
            gt.feedbackOpposite, gt.feedbackGamma);
        }
        scriptDt += (Math.min(dtSec, 1 / 20) - scriptDt) * 0.1;
        if (pad) engine.gamepad_script_dt(scriptDt);
        // drive-physics.js ile aynı: kola yalnız ölü bölge + gama uygulanır.
        // Hız/geri-dönüş/yumuşatma bridge'in işidir (çift işleme merkezde
        // yapay çekiş hissi yaratıyordu).
        gamepadTuning.update(drive, { steer: gpSteerFiltered, speed });
      }
    }
    // Multiplayer menus release controls, but physics and audio share the live room clock until exiting to main menu.
    const driving = mode === "playing" && !respawn.open;
    const simRunning = mode !== "menu" && (driving || !!roomSettings?.spawned);
    const collisionReady = simRunning && map.collisionReady(position);
    const fallen = simRunning && !startingSpawn && engine.needs_recovery(dtSec, collisionReady);
    if (fallen && now >= recoveryRetryAt && !respawn.open && !roomPending) {
      recoveryRetryAt = now + 1500;
      engine.clear_controls();
      void startGame(undefined, true);
    }
    engine.step_frame(dtSec, simRunning && !fallen && !startingSpawn, collisionReady, driving && !!padDrive, driving && (!!pad?.handbrake || touchHandbrake),
      driving ? pad?.shift || 0 : 0, padDrive?.throttle ?? 0, padDrive?.brake ?? 0, gpSteerFiltered,
      gamepadTuning.values.steeringSpeed, gamepadTuning.values.steeringFilter, gamepadTuning.values.speedSensitivity);

    engine.read_frame(frameData);
    [,,,tPost.heading, tPost.speed, tPost.kmh, tPost.rpm, tPost.gear, tPost.throttle,
      tPost.brake, tPost.turbo, tPost.gasPedal, tPost.tripKm, tPost.shifting,
      tPost.shiftAnimating, tPost.limiter, tPost.backfire, tPost.crashes, tPost.cpuMs,
      tPost.drawCalls, tPost.visibleTiles, tPost.loadedTiles, tPost.lights, tPost.traffic] = frameData;
    tPost.shifting = !!tPost.shifting;
    tPost.shiftAnimating = !!tPost.shiftAnimating;
    tPost.limiter = !!tPost.limiter;
    for (let i = 0; i < 4; i++) {
      const wheel = tPost.wheels[i], base = 24 + 6 * i;
      wheel.load = frameData[base];
      wheel.slipAngle = frameData[base + 1];
      wheel.slipRatio = frameData[base + 2];
      wheel.angularVelocity = frameData[base + 3];
      wheel.locked = frameData[base + 4] > 0.5;
      wheel.ndSlip = frameData[base + 5];
    }
    // Gamepad titreşimi: yalnız çarpışma + kasis/bordür (motor/kayma/vites yok). Ses bloğundan önce okur.
    haptics.update(dtSec, { active: driving && !!padDrive && !touchDrive && !startingSpawn });
    // Çok oyunculu: konum yayınla + uzak oyuncuları Rust'a ver (multiplayer.js uyarlanabilir 85–165 ms enterpolasyon).
    // tPost.pos = frameData[0..3) (read_frame konumu), heading/speed/brake üstte telemetriden gelir.
    let remotePlayers;
    if (mp.roomCode && mode !== "menu") {
      if (roomSettings?.spawned) {
        // Keep the pose stream continuous, including respawn loading, so peers
        // see smooth motion instead of gaps followed by snaps.
        const flags = (headlightMode & 3) | (tPost.gear < 0 ? 4 : 0) | (signal === -1 ? 8 : 0)
          | (signal === 1 ? 16 : 0) | (hazards ? 32 : 0) | (startingSpawn ? 64 : 0);
        mp.sendPose(performance.now(), tPost.pos[0], tPost.pos[1], tPost.pos[2],
          tPost.heading ?? 0, tPost.speed ?? 0, tPost.brake ?? 0,
          frameData[48] ?? 0, frameData[49] ?? 0, frameData[50] ?? 0, activeSkinColor, flags,
          tPost.rpm ?? 900, tPost.gasPedal ?? tPost.throttle ?? 0);
      }
      remotePlayers = mp.sampleRemoteArray(performance.now());
      if (typeof engine.set_remote_players === "function") {
        // Always propagate: an empty sample means no peer data (new join or
        // stale drop) and must clear the engine side too, otherwise silent
        // drops leave frozen ghost cars.
        engine.set_remote_players(remotePlayers);
      }
      mpRemotesCleared = false;
      // MP traffic sync (15 Hz): host exports, guest applies; hits guest -> host.
      try {
        const nowMs = performance.now();
        const trafficOn = !!roomSettings?.traffic;
        let isHost = false;
        try { isHost = !!mp.status().isHost; } catch {}
        if (isHost && lastSyncHost !== true && roomSettings) {
          syncRoomOptionControls();
          syncMpTrafficAndCollisions({ forceSpawn: false });
        } else if (!isHost && lastSyncHost !== false && roomSettings) {
          syncRoomOptionControls();
          syncMpTrafficAndCollisions({});
        }
        if (isHost) {
          if (roomSettings?.spawned && trafficOn) {
            if (nowMs - lastTrafficSnapAt >= 66) {
              lastTrafficSnapAt = nowMs;
              let snap = null;
              try {
                snap = typeof engine.export_traffic_snapshot === "function" ? engine.export_traffic_snapshot() : null;
              } catch { snap = null; }
              try {
                if (typeof mp.sendTrafficSnapshot === "function") mp.sendTrafficSnapshot(nowMs, snap ?? new Float32Array(0));
              } catch {}
            }
          } else if (prevMpTrafficOn === true && !trafficOn) {
            try {
              if (typeof mp.sendTrafficSnapshot === "function") mp.sendTrafficSnapshot(nowMs, new Float32Array(0));
            } catch {}
          }
          prevMpTrafficOn = trafficOn;
        } else if (roomSettings) {
          if (trafficOn) {
            let arr = null;
            try {
              arr = typeof mp.sampleTrafficArray === "function" ? mp.sampleTrafficArray(nowMs) : null;
            } catch { arr = null; }
            try {
              if (typeof engine.set_traffic_guest_state === "function") engine.set_traffic_guest_state(arr ?? new Float32Array(0));
            } catch {}
            if (roomSettings.trafficCollision !== false) {
              let hits = null;
              try {
                hits = typeof engine.take_traffic_hits === "function" ? engine.take_traffic_hits() : null;
              } catch { hits = null; }
              if (hits?.length) {
                try {
                  if (typeof mp.sendTrafficHits === "function") mp.sendTrafficHits(hits);
                } catch {}
              }
            }
          }
          prevMpTrafficOn = trafficOn;
        }
      } catch {}
    } else if (!mpRemotesCleared) {
      if (typeof engine.set_remote_players === "function") engine.set_remote_players(new Float32Array(0));
      mpRemotesCleared = true;
    }
    syncMpHud();
    // scene.js: CarLightmap (yağmurda araç altı sıçrayan ışık): bake, anahtar ve doku yüklemesi Rust'ta (src/car_lightmap.rs)
    env.rs.update_car_lightmap(engine, dtSec, Number.isFinite(tPost.heading) ? tPost.heading : 0);
    if (audioReady) {
      const viewName = views[camMode];
      // scene.js audioView(): kamera konumu/yönü, akustik bölge, 200 ms'de bir rüzgâr/tekerlek tıkanıklığı
      // Dinleyici yerel uzay + akustik bölge + tıkanıklık sınaması Rust'ta (src/acoustics.rs, Engine::audio_spatial).
      const sp = engine.audio_spatial(now);
      const kinds = ["overpass", "tunnel", "parking"];
      const profile = sp[13] < 0 ? null : { kind: kinds[sp[13]], width: sp[14], length: sp[15], height: sp[16],
        ...Object.fromEntries(REVERB_KEYS.map((k, i) => [k, sp[17 + i]])) };
      const acoustic = { amount: sp[11], zone: sp[12] < 0 ? null : (acousticNames[sp[12]] ?? null), profile };
      const spatial = {
        position: { x: sp[0], y: sp[1], z: sp[2] }, forward: { x: sp[3], y: sp[4], z: sp[5] }, up: { x: sp[6], y: sp[7], z: sp[8] },
        environment: acoustic, occlusion: { wind: sp[9], wheel: sp[10] }, opening: 0,
      };
      const audioFrame = engine.audio_frame();
      const roadAudio = {
        contacts: [0, 1, 2].map((i) => {
          const k = 4 + i * 6;
          return audioFrame[k + 5] ? { closing: audioFrame[k], scrape: audioFrame[k + 1], position: { x: audioFrame[k + 2], y: audioFrame[k + 3], z: audioFrame[k + 4] } } : null;
        }),
        grip: audioFrame.subarray(0, 4),
      };
      const rainAud = env.rainAudio ?? { rain: 0, exposure: 1, wetRoad: 0 };
      const pFrame = {
          remotes: buildRemoteAudio(remotePlayers, tPost.pos, tPost.heading),
          rpm: tPost.rpm, speed: tPost.speed, throttle: tPost.throttle, brake: tPost.brake,
          gear: tPost.gear, shifting: tPost.shifting, boost: tPost.turbo,
          engineThrottle: tPost.throttle, driverThrottle: tPost.gasPedal ?? tPost.throttle, engineLimiterActive: tPost.limiter, wheels: tPost.wheels, shake: 0,
          car: {
            id: "bkxhm-nissan-gtr-21-rb-kit", engineOn: true, fuel: 30, boost: tPost.turbo, limiter: 8100,
            view: viewName, backfire: tPost.backfire ?? 0, horn: engine.horn_pressed() || gpHorn, windowDriver: false, windowPassenger: false, doorDriver: false, doorPassenger: false,
          },
        };
      fmod.update(
        pFrame,
        true, audioVol * soundMaster, !simRunning,
        spatial,
        rainAud,
        roadAudio
      );
      // audio.js DriveAudio.update: geri tepme ve vites sesleri (kenar tetikleri)
      if (simRunning) {
        if (pFrame.car.backfire > 0 && !(lastAudioBackfire > 0)) fmod.play("backfire", pFrame);
        if (lastAudioGear !== null && tPost.gear !== lastAudioGear && tPost.shiftAnimating) fmod.play("gear", pFrame, { down: tPost.gear < lastAudioGear });
      }
      lastAudioBackfire = pFrame.car.backfire;
      lastAudioGear = tPost.gear;
      cabinAudio?.update?.({
        volume: audioVol * soundMaster,
        muted: false,
        playing: simRunning,
        hidden: document.hidden,
        wipers: wiperMode || (rainAud.rain > 0.08 ? 1 : 0),
        phase: wiperPhase,
        rain: rainAud.rain ?? 0,
        exposure: rainAud.exposure ?? 1,
        speed: Math.abs(tPost.speed ?? 0),
      }, dtSec);
      if (contactAudio) {
        // road-audio.js ContactAudio.update: physics çekirdeği takeAudioFrame (temas + lastik tutuşu)
        contactAudio.update(roadAudio.contacts, spatial, simRunning ? audioVol * soundMaster : 0);
      }
    }
    {
      // Rust sends a bit for each changed display, HUD ring, damage flash and map redraw.
      const changed = engine.update_instruments(dtSec, now);
      for (let i = 0; i < 9; i++) {
        if (!(changed & (1 << i))) continue;
        const text = engine.instrument_text(i);
        if (hudText[i]) hudText[i].textContent = text;
        updateDigitalDash(engine, i, text);
      }
      for (let i = 0; i < 2; i++) {
        if (changed & (1 << (9 + i))) hudRings[i]?.setAttribute("stroke-dasharray", engine.instrument_text(9 + i));
      }
      if (damageEl && (changed & (1 << 11))) damageEl.style.opacity = engine.instrument_text(11);
      // JS parity (ui/hud.js): devir kesiciye girince vites + devir halkası kırmızı.
      // tPost.rpm telemetriden gelir; eşik JS ile aynı (r35-spec limiter 8100).
      if (hudGauge) {
        const limited = (tPost.rpm ?? 0) >= 8100;
        if (limited !== lastLimited) hudGauge.classList.toggle("near-limiter", lastLimited = limited);
      }
      if (changed & (1 << 12)) {
        drawMinimap(tPost.pos[0], tPost.pos[2], tPost.heading || 0, remotePlayers);
      }
      if (fps > 0) {
        $("perf-target").textContent = `rAF ${rafRate} · hedef ${fpsLimit || "∞"}`;
        if ($("perf-fps")) $("perf-fps").textContent = `FPS ${fps.toFixed(0)}`;
        const [cpu50, cpu95] = cpu_frame_summary();
        if (Number.isFinite(cpu95)) {
          canvas.dataset.cpuFrameP50 = cpu50.toFixed(2);
          canvas.dataset.cpuFrameP95 = cpu95.toFixed(2);
          const bar = $("perf-cpu-bar"), value = $("perf-cpu-value");
          if (bar) bar.style.width = fpsLimit ? Math.min(100, cpu95 * fpsLimit / 10) + "%" : "0%";
          if (value) {
            value.textContent = cpu95.toFixed(2) + " ms";
            value.title = `Kare CPU p95 · son 240 kare · p50 ${cpu50.toFixed(2)} ms · son Rust render_frame ${tPost.cpuMs.toFixed(2)} ms`;
          }
        }
        if ($("dc")) $("dc").textContent = tPost.drawCalls;
        if ($("tiles")) $("tiles").textContent = `${tPost.visibleTiles}/${tPost.loadedTiles}`;
        if ($("lights")) $("lights").textContent = tPost.lights;
        if ($("traf")) $("traf").textContent = tPost.traffic ?? 0;
      }
    }
  }
  if (import.meta.env.DEV) window.__nd = { map, engine, startGame, set_frame_limit };
  if (import.meta.env.DEV && params.has("autoplay")) startGame();
  start_loop(browserFrame, performance.now(), fpsLimit);
  if (import.meta.hot) import.meta.hot.dispose(stop_loop);
}

main().catch((err) => {
  console.error(err);
  if (loadingLabel) loadingLabel.textContent = "Hata: " + err.message;
});

// Upload the reference grid once. Only the floating origin and time change per frame.
async function createRenderer(canvas, internal, lights) {
  const grid = buildWebGpuLightGrid(lights || []);
  const p = grid.pages;
  const meta = new Int32Array([
    grid.cellSize, grid.sourceBase, grid.listBase, p?.base ?? 0,
    ...(p?.min ?? [0, 0, 0]), ...(p?.size ?? [0, 0, 0]),
    grid.capacity ?? 0, grid.maxProbe ?? 0,
  ]);
  return Engine.create(canvas, internal[0], internal[1], meta, grid.data);
}
