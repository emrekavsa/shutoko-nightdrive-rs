import { buildWebGpuLightGrid } from "./vendor/src/light-pages.js";
import init, { Engine, GamepadControls, start_loop, stop_loop, set_frame_limit, frame_history, cpu_frame_summary } from "./pkg/shutoko_rs.js";
import { MapStreamer, readManifest } from "./map-stream.js";
import { recordEngine } from "./dev-recorder.js";
import { loadR35Car, updateDigitalDash, updatePioneerScreen } from "./car-textures.js";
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
  // WebGPU yoksa motor hiç kurulamaz (eski iOS'ta iPhone Chrome): sessiz ölüm yerine mesaj.
  if (!navigator.gpu) {
    if (loadingLabel) loadingLabel.textContent = "WebGPU yok: iOS'u güncelle ya da Safari'de dene";
    return;
  }
  // iPhone Lite: sekme belleği kısıtlı (Jetsam) — iç render küçük, hacimsel sis ve
  // saf bulut simülasyonu kapalı. ?lite=1 ile her cihazda zorlanabilir.
  const liteIOS = new URLSearchParams(location.search).has("lite")
    || (/iPhone|iPad|iPod/.test(navigator.userAgent || ""))
    || (navigator.platform === "MacIntel" && (navigator.maxTouchPoints || 0) > 1);
  // scene.js resize(): iç render sabit 1920×1080 (Rust tarafı); canvas pencerenin native boyutunda,
  // pixelRatioFor('high') = min(dpr, 2, sqrt(6,4M / (w·h))). Son geçiş sabit görüntüyü canvas'a büyütür.
  const sizeCanvas = () => {
    const w = innerWidth, h = innerHeight;
    const ratio = Math.min(devicePixelRatio || 1, liteIOS ? 1.25 : 2, Math.sqrt(6_400_000 / Math.max(1, w * h)));
    canvas.width = Math.max(1, Math.round(w * ratio));
    canvas.height = Math.max(1, Math.round(h * ratio));
  };
  sizeCanvas();

  const prefs = await loadPreferences();
  if (loadingLabel) loadingLabel.textContent = "WASM + WebGPU başlatılıyor";
  const carPackRequest = fetch(CAR_PACK_URL).catch(() => null);
  const [manifest, compounds] = await Promise.all([
    readManifest(),
    fetch(CAR_PACK_URL.replace("physics.pack", "car.json"))
      .then(r => r.json()).then(meta => meta.tyreCompounds ?? []).catch(() => []),
    init(),
  ]);
  // İç render. Referans buffer'ı 16:9 (1920x1080) sabit tutup görüntüyü pencere oranına esnetiyor; 16:10 ekranda bu
  // anamorfik büyütme yazıları dikeyde yumuşatır. Varsayılan: genişlik 1920, yükseklik canvas oranına göre
  // (16:9'da 1920x1080 = referans, 16:10'da 1920x1200). ?render=1080 referans gibi sabit 16:9, 1440 | native | WxH.
  const renderParam = new URLSearchParams(location.search).get("render") || "auto";
  const even = (v) => Math.max(2, Math.round(v / 2) * 2);
  const liteW = liteIOS ? 1280 : 1920;
  const internal = renderParam === "auto" ? [liteW, even(liteW * canvas.height / canvas.width)]
    : renderParam === "native" ? [canvas.width, canvas.height]
    : /^\d+x\d+$/.test(renderParam) ? renderParam.split("x").map(Number)
    : [Math.round((Number(renderParam) || 1080) * 16 / 9), Number(renderParam) || 1080];
  const engine = await createRenderer(canvas, internal, manifest.lights);
  window.__internalRender = internal;
  window.__engine = engine;
  addEventListener("resize", () => { sizeCanvas(); engine.resize(canvas.width, canvas.height); });
  let acousticNames = [];
  fetch(MAP_BASE + "acoustics.json").then((r) => r.text()).then((t) => {
    engine.set_acoustic_zones(t);
    acousticNames = (JSON.parse(t).zones ?? []).map((z) => z.name);
  }).catch(() => {});
  const { env, owner } = createWorldEnvironment(engine);
  window.__env = env; window.__owner = owner;
  if (new URLSearchParams(location.search).get("clouds") !== "off" && !liteIOS) owner.pureCloudsV2 = new RustPureCloudsV2(owner, engine);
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
  applyTime(STARTUP_TIME_OF_DAY);
  window.__postFilter = await applyPostProfile(engine, prefs.pure).catch((error) => { console.warn(error); return null; });

  if (loadingLabel) loadingLabel.textContent = "SRP 0.9.3 harita & R35 fizik yükleniyor";
  const carPackResp = await carPackRequest;
  const savedSpawn = prefs.spawn || "shibaura_pa";
  const requestedSpawn = new URLSearchParams(location.search).get("spawn") ?? savedSpawn;
  const spawn = manifest.spawns.find(({ name }) => name === requestedSpawn)
    ?? manifest.spawns.find(({ name }) => name === "spawn_road")
    ?? manifest.spawns.find(({ name }) => name === manifest.defaultSpawn);
  if (!spawn) throw new Error("SRP başlangıç noktası bulunamadı");
  const { position: [sx, sy, sz] } = spawn;
  let activeSpawn = spawn;
  let selectedSpawnName = spawn.name;
  engine.load_manifest(JSON.stringify({ ...manifest, tiles: {} }), spawn.name);
  const map = await MapStreamer.create(engine);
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
  let mmImg = null;
  if (mmCfg?.file) {
    const img = new Image();
    img.src = MAP_BASE + mmCfg.file;
    img.onload = () => { mmImg = img; };
  }
  const drawMinimap = (px, pz, heading) => {
    if (!mmCtx || !mmImg || !mmCfg) return;
    const width = mmCanvas.width, height = mmCanvas.height;
    const cx = width * 0.5, cy = height * 0.5;
    const anchor = manifest.anchor || [0, 0, 0];
    const ratioX = mmImg.width / mmCfg.sourceWidth;
    const ratioY = mmImg.height / mmCfg.sourceHeight;
    const mapX = (px + anchor[0] + mmCfg.X_OFFSET) / mmCfg.SCALE_FACTOR * ratioX;
    const mapY = (pz + anchor[2] + mmCfg.Z_OFFSET) / mmCfg.SCALE_FACTOR * ratioY;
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

  if (loadingLabel) loadingLabel.textContent = "SRP haritası, R35 ve trafik hazırlanıyor";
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
    toastTimer = setTimeout(() => toastEl.classList.remove("show"), 1600);
  };
  let audioStartFn = () => {};
  let settingsFrom = "menu";
  const setMode = (next) => {
    if (next === "playing" && mode !== "playing") { audioStartFn(); }
    mode = next;
    engine.clear_controls();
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
  const startGame = async () => {
    if (startingSpawn) return;
    if (selectedSpawnName !== activeSpawn.name) {
      const nextSpawn = manifest.spawns.find(({ name }) => name === selectedSpawnName);
      if (nextSpawn) {
        startingSpawn = true;
        startBtn.disabled = true;
        startBtn.textContent = "Hazırlanıyor…";
        startBtn.dataset.state = "preparing";
        try {
          if (map.pendingCollision) await map.pendingCollision;
          const [nx, ny, nz] = nextSpawn.position;
          engine.set_spawn_override(nx, ny, nz, nextSpawn.heading);
          const tasks = [map.prepare({ x: nx, y: ny, z: nz })];
          const nextProfile = trafficProfileForSpawn(nextSpawn.name);
          if (nextProfile !== activeTrafficProfile) {
            tasks.push(loadTrafficRoads(engine, nextSpawn.name).then((info) => { activeTrafficProfile = info.profile; }));
          }
          await Promise.all(tasks);
          activeSpawn = nextSpawn;
          engine.spawn_traffic(trafficState.enabled ? trafficState.count : 0);
          engine.init_drive();
        } catch (err) {
          console.error(err);
          showToast("Başlangıç noktası yüklenemedi.");
          startingSpawn = false;
          startBtn.disabled = false;
          startBtn.textContent = "Oyna";
          startBtn.dataset.state = "ready";
          return;
        }
        startingSpawn = false;
        startBtn.disabled = false;
        startBtn.textContent = "Oyna";
        startBtn.dataset.state = "ready";
        setMode("playing");
        showToast("");
        return;
      }
    }
    // Aynı başlangıç noktasında R: spawn çevresindeki çarpışma karosu yüklü değilse (yolda ilerleyince akış karoyu bıraktı)
    // drive_init "No source road under the Shutoko spawn" ile düşer. Önce karolar yüklenir, sonra sıfırlanır.
    // Geliştirme ?pos= varsa menü spawnı yerine onu korur (Oyna/R dev konumunu sıfırlamasın).
    const dev = window.__devSpawn;
    const [sx, sy, sz] = dev ? [dev.x, (dev.groundY ?? 30) + 1.2, dev.z] : activeSpawn.position;
    const sHeading = dev && Number.isFinite(dev.heading) ? dev.heading : activeSpawn.heading;
    if (!map.collisionReady({ x: sx, y: sy, z: sz })) {
      startingSpawn = true;
      startBtn.disabled = true;
      try {
        if (map.pendingCollision) await map.pendingCollision;
        engine.set_spawn_override(sx, sy, sz, sHeading);
        await map.prepare({ x: sx, y: sy, z: sz });
      } catch (err) {
        console.error(err);
        showToast("Başlangıç noktası yüklenemedi.");
        startingSpawn = false;
        startBtn.disabled = false;
        return;
      }
      startingSpawn = false;
      startBtn.disabled = false;
    }
    try {
      engine.init_drive();
    } catch (err) {
      console.error(err);
      showToast("Sıfırlama başarısız: " + (err?.message ?? err));
      return;
    }
    setMode("playing");
    showToast("");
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
  $("restart").addEventListener("click", startGame);
  $("quit").addEventListener("click", () => { setMode("menu"); });
  $("brand")?.addEventListener("click", (e) => { e.preventDefault(); if (mode !== "menu") setMode("menu"); });
  $("pause")?.addEventListener("click", pauseGame);
  // Mobil hamburger: mevcut duraklatma panelini aç/kapat (yan menü yok).
  $("touch-menu")?.addEventListener("click", () => {
    if (mode === "playing") pauseGame();
    else if (mode === "paused") resumeGame();
  });
  $("sound")?.addEventListener("click", () => window.dispatchEvent(new KeyboardEvent("keydown", { code: "KeyM" })));

  // Kaplama ve başlangıç noktası seçimleri (değişince sayfa yeniden yüklenir: araç/harita baştan kurulur)
  fetch("/cars/bkxhm-nissan-gtr-21-rb-kit/skins.json").then((r) => r.json()).then((d) => {
    const sel = $("car-skin");
    sel.innerHTML = d.skins.map((k) => `<option value="${k.id}">${k.name}</option>`).join("");
    sel.value = prefs.skin && d.skins.some((k) => k.id === prefs.skin) ? prefs.skin : d.default;
    const carImg = document.querySelector(".garage-car img");
    const carPreview = carImg?.getAttribute("src");
    const syncPreview = () => { if (carImg) carImg.src = d.skins.find((k) => k.id === sel.value)?.preview || carPreview; };
    syncPreview();
    sel.addEventListener("change", syncPreview);
    $("garage-skin-row").hidden = false;
    sel.addEventListener("change", async () => {
      try { localStorage.setItem("nightdrive-car-skin:bkxhm-nissan-gtr-21-rb-kit", sel.value); } catch {}
      sel.disabled = true;
      $("start").disabled = true;
      try {
        engine.clear_car();
        window.__carInfo = await loadR35Car(engine, { skinId: sel.value });
      } catch (err) { console.error(err); }
      sel.disabled = false;
      $("start").disabled = false;
    });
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
    sel.innerHTML = list.map((k) => `<option value="${k.name}">${labels[k.name] ?? k.name}</option>`).join("");
    sel.value = list.some((k) => k.name === spawn.name) ? spawn.name : list[0].name;
    $("garage-spawn-row").hidden = list.length < 2;
    sel.addEventListener("change", () => {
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
    // Rust taban pitch'ini (-1.9°) ayrıca ekler; referans değeri bunu içerir
    engine.set_camera_settings(c.fov, c.x, c.y, -c.forward, c.pitch + 1.9, true);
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
  const envSettings = { ...general(), timeOfDay: STARTUP_TIME_OF_DAY, weather: "Clear" };
  mountEnvironmentPanel({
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
  const pushTraffic = () => engine.configure_traffic(trafficState.enabled, trafficState.count, trafficState.speedScale, trafficState.aggression);
  const trafficAdapter = {
    running: true, status: trafficInfo.error ? "error" : "ready", error: trafficInfo.error || "",
    set enabled(v) { trafficState.enabled = v; pushTraffic(); }, get enabled() { return trafficState.enabled; },
    set count(v) { trafficState.count = v; pushTraffic(); }, get count() { return trafficState.count; },
    set speedScale(v) { trafficState.speedScale = v; pushTraffic(); }, get speedScale() { return trafficState.speedScale; },
    set aggression(v) { trafficState.aggression = v; pushTraffic(); }, get aggression() { return trafficState.aggression; },
    set closedLanes(_) {}, prepare() {}, reset() { engine.reseed_traffic(); },
  };
  mountTrafficPlanner({
    getTraffic: () => trafficAdapter,
    getPlayer: () => null,
    onOpen: () => { clearInput(); setAppBarVisible(true); },
    onClose: () => setAppBarVisible(true),
  });

  // Pure Config / Planner (referans modülü). Rust'ta henüz olmayan sahne özellikleri (bulut, hava, bölge ışığı) için boş adaptör.
  const pureScene = { worldEnvironment: env, quality: "high", setQuality() {}, ppFilter: owner.ppFilter, bloom: owner.bloom, map: { /* referansta setRegionBrightnesses tanımlı değil: pure-apps çağrısı `?.` ile boşa düşer (bölge parlaklığı referansta etkisiz) */ } };
  const simSettings = { simDate: new Date().toISOString().slice(0, 10) };
  pureApps = mountPureApps({
    host: $("pure-apps-host"),
    getScene: () => pureScene,
    getTime: () => envSettings.timeOfDay,
    getTimestamp: () => {
      const [year, month, day] = simSettings.simDate.split("-").map(Number);
      const time = envSettings.timeOfDay;
      return new Date(year, month - 1, day, Math.floor(time / 60), time % 60, 0, 0).getTime();
    },
    getWeather: () => env.weatherName ?? "Clear",
    setTime: (value) => { envSettings.timeOfDay = ((Math.round(value) % 1440) + 1440) % 1440; $("environment-time").value = String(envSettings.timeOfDay); $("environment-time").dispatchEvent(new Event("input")); },
    setDate: (value) => { if (/^\d{4}-\d{2}-\d{2}$/.test(value)) simSettings.simDate = value; },
    setWeather: (name) => { env.setWeather?.(name); pushWorld(engine, env, owner); },
    setVolume: (value) => { audioVol = Math.min(1, Math.max(0, value / 100)); },
    onRender: () => {},
    onOpen: () => {
      clearInput();
      for (const id of ["camera-app", "environment-app", "traffic-app"]) { $(id).hidden = true; $(id + "-toggle").setAttribute("aria-expanded", "false"); }
      soundApp?.close();
      setAppBarVisible(true);
    },
  });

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
  for (const b of document.querySelectorAll("[data-control]")) {
    b.addEventListener("pointerdown", (e) => {
      e.preventDefault();
      try { b.setPointerCapture(e.pointerId); } catch {}
      engine.control_event(b.dataset.control, true);
    });
    for (const name of ["pointerup", "pointercancel", "lostpointercapture"]) {
      b.addEventListener(name, () => engine.control_event(b.dataset.control, false));
    }
  }
  // Dokunmatik direksiyon: yatay analog joystick (-1..1). Fiziksel kol önceliklidir.
  // Yalnız coarse-pointer cihazlarda görünür (CSS + #touch-controls ile birlikte).
  const coarsePointer = matchMedia("(pointer: coarse)").matches;
  const touchSteerState = { value: 0, id: null };
  let touchSteerSm = 0; // kol hissi: parmak hareketini stick seğirmesine yumuşatır (aynı ayarlar korunur)
  const joyZone = $("touch-joystick"), joyKnob = $("touch-knob");
  if (joyZone && joyKnob) {
    const setFromClientX = (clientX) => {
      const r = joyZone.getBoundingClientRect();
      const max = Math.max(1, r.width / 2 - 25);
      const dx = Math.max(-max, Math.min(max, clientX - (r.left + r.width / 2)));
      let v = dx / max;
      if (Math.abs(v) < 0.04) v = 0; // titreme ölü bölgesi
      touchSteerState.value = v;
      joyKnob.style.transform = `translate(${dx}px, 0px)`;
    };
    const release = (e) => {
      if (touchSteerState.id !== null && e.pointerId !== touchSteerState.id) return;
      touchSteerState.id = null;
      touchSteerState.value = 0;
      joyKnob.style.transform = "";
    };
    joyZone.addEventListener("pointerdown", (e) => {
      e.preventDefault();
      touchSteerState.id = e.pointerId;
      try { joyZone.setPointerCapture(e.pointerId); } catch {}
      setFromClientX(e.clientX);
    });
    joyZone.addEventListener("pointermove", (e) => {
      if (e.pointerId === touchSteerState.id) { e.preventDefault(); setFromClientX(e.clientX); }
    });
    for (const name of ["pointerup", "pointercancel", "lostpointercapture"]) {
      joyZone.addEventListener(name, release);
    }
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
    start: () => startGame(),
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
  let audioMuted = false;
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
    if (e.code === "KeyM") {
      audioMuted = !audioMuted;
      const sb = $("sound");
      if (sb) { sb.classList.toggle("muted", audioMuted); sb.setAttribute("aria-label", audioMuted ? "Sesi aç" : "Sesi kapat"); }
      showToast(audioMuted ? "SES KAPALI" : "SES AÇIK");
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
    if (e.code === "KeyR") { startGame(); return; }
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
      const hlMode = engine.cycle_headlights();
      showToast(["FARLAR KAPALI", "KISA FAR", "UZUN FAR"][hlMode]);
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

  let prevGpA = false, prevGpX = false, prevGpUp = false;
  let signal = 0, hazards = false;
  let wiperMode = Number(prefs.wipers) || 0;
  let wiperPhase = 0;
  // Engine::read_pose / read_frame. Keep the JS objects used by FMOD and the HUD stable.
  const pose = new Float64Array(5);
  const frameData = new Float64Array(24 + 4 * 6);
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

  function browserFrame(now, dtSec, fps, rate) {
    rafRate = rate;
    const pad = gamepad.poll(!document.hidden && document.hasFocus?.() !== false, gamepadTuning.values.steeringDeadzone);
    // drive-physics.js: boşta kol klavyeyi kesmez (pad.drive null → klavye yolu).
    const padDrive = pad?.drive ?? null;
    // Dokunmatik joystick analog direksiyon verir; fiziksel kol varsa o önceliklidir.
    // Slew sınırlayıcı parmak seğirmesini yumuşatır. Dokunmatik sabit lineerdir
    // (kullanıcının kol gama ayarı dokunmatiği bozmaz); kol kendi ayarıyla şekillenir.
    const rawTouch = touchSteerState.value || 0;
    const expoTouch = rawTouch;
    const sdt = Math.min(dtSec, 1 / 20);
    touchSteerSm += Math.max(-4.5 * sdt, Math.min(4.5 * sdt, expoTouch - touchSteerSm));
    if (Math.abs(touchSteerSm) < 0.004) touchSteerSm = 0;
    const touchSteer = touchSteerSm;
    const touchFiltered = shapeGamepadSteering(touchSteer, 0, 1);
    const steerRaw = padDrive ? padDrive.steer : touchSteer;
    const gpSteerFiltered = padDrive
      ? shapeGamepadSteering(steerRaw, gamepadTuning.values.steeringDeadzone, gamepadTuning.values.steeringGamma)
      : touchFiltered;
    const touchDriving = rawTouch !== 0;
    if (mode !== "playing") {
      gamepadTuning.close();
      if (pad) gamepadMenu.handle(pad, now / 1000);
    } else {
      document.body.classList.remove("gamepad-navigation");
      const tc = $("touch-controls");
      // Kol bağlıysa dokunmatik gizlenir: fiziksel girdi önceliklidir.
      if (tc) tc.hidden = !coarsePointer || !!pad;
    }
    if (mode === "playing") {
      engine.update_look(dtSec, looking, looking ? mouseYaw : (pad?.lookX ?? 0),
        looking ? mousePitch : (pad?.lookY ?? 0));
    }
    engine.read_pose(pose);
    const [x, y, z, heading, speed] = pose;
    const position = { x, y, z };
    if (!startingSpawn) {
      // Her kare: biten indirmeleri motora yükle. 100 ms'de bir: yeni karo/çarpışma kararı.
      const decide = now - lastStream >= 100;
      if (decide) lastStream = now;
      map.update(position, heading, speed, decide);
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
      if (!fogVolumeLoading && !liteIOS && engine.ground_fog_wants_volume()) {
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
    const collisionReady = mode === "playing" && map.collisionReady(position);
    let gpHorn = false;
    if (pad) {
      if (pad.pause) {
        if (mode === "playing") pauseGame();
        else if (mode === "paused") resumeGame();
      }
      if (mode === "playing") {
        if (pad.tuning) gamepadTuning.toggle();
        if (gamepadTuning.isOpen) {
          gamepadTuning.navigate(pad, now / 1000);
        } else {
          if (pad.lights) {
            const hlMode = engine.cycle_headlights();
            showToast(["FARLAR KAPALI", "KISA FAR", "UZUN FAR"][hlMode]);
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
    engine.step_frame(dtSec, mode === "playing", collisionReady, !!(padDrive || touchDriving), !!pad?.handbrake,
      pad?.shift || 0, padDrive?.throttle ?? 0, padDrive?.brake ?? 0, gpSteerFiltered,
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
        true, audioVol * soundMaster, audioMuted || mode !== "playing",
        spatial,
        rainAud,
        roadAudio
      );
      // audio.js DriveAudio.update: geri tepme ve vites sesleri (kenar tetikleri)
      if (mode === "playing") {
        if (pFrame.car.backfire > 0 && !(lastAudioBackfire > 0)) fmod.play("backfire", pFrame);
        if (lastAudioGear !== null && tPost.gear !== lastAudioGear && tPost.shiftAnimating) fmod.play("gear", pFrame, { down: tPost.gear < lastAudioGear });
      }
      lastAudioBackfire = pFrame.car.backfire;
      lastAudioGear = tPost.gear;
      cabinAudio?.update?.({
        volume: audioVol * soundMaster,
        muted: audioMuted,
        playing: mode === "playing",
        hidden: document.hidden,
        wipers: wiperMode || (rainAud.rain > 0.08 ? 1 : 0),
        phase: wiperPhase,
        rain: rainAud.rain ?? 0,
        exposure: rainAud.exposure ?? 1,
        speed: Math.abs(tPost.speed ?? 0),
      }, dtSec);
      if (contactAudio) {
        // road-audio.js ContactAudio.update: physics çekirdeği takeAudioFrame (temas + lastik tutuşu)
        contactAudio.update(roadAudio.contacts, spatial, (audioMuted || mode !== "playing") ? 0 : audioVol * soundMaster);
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
      if (changed & (1 << 12)) {
        drawMinimap(tPost.pos[0], tPost.pos[2], tPost.heading || 0);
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
