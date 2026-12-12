// WorldEnvironment hesabı Rust'ta (src/world_env_update.rs + rain_update.rs; referans JS ile 1e-9 doğrulanmış).
// Bu dosya yalnız veri sınırıdır: pure-apps/ppFilter/bulut sürücüsü referansın `env`/`owner` alanlarını okuduğu için
// Rust çıktılarını aynı alan adlarıyla owner nesnelerine yazar. Hesap burada yapılmaz.
import { Color, Vector2, Vector3, Vector4, CameraProxy, hemisphereLight, directionalLight, fogExp2 } from "./math-lite.js";
import { WORLD_FRAME_SIZE, readWorldFrame } from "./world-frame.js";
import { WorldEnv } from "./pkg/shutoko_rs.js";
import { cspLightPollution } from "./vendor/src/pure-runtime.js";

const COLOR_UNIFORMS = ["top", "bottom", "pollutionTint", "thunderColor", "cloudAmbientColor", "cloudSunColor", "moonMieColor", "cloudTint"];
const VEC3_UNIFORMS = ["thunderDirection", "cloudSunDirection", "moonDirection", "cloudMaskBoost", "cloudMaskShift", "cloudThickness"];
const VEC2_UNIFORMS = ["cloudDrift", "cloudWindOffset", "cloudMaskOffset"];
const VEC4_UNIFORMS = ["cloudWindMatrix0", "cloudWindMatrix1", "cloudWindAltMatrix0", "cloudWindAltMatrix1"];

function skyUniforms() {
  const store = {};
  for (const n of COLOR_UNIFORMS) store[n] = { value: new Color() };
  for (const n of VEC3_UNIFORMS) store[n] = { value: new Vector3() };
  for (const n of VEC2_UNIFORMS) store[n] = { value: new Vector2() };
  for (const n of VEC4_UNIFORMS) store[n] = { value: new Vector4(1, 0, 0, 1) };
  const pollution = cspLightPollution(); // scene.js createSky başlangıç değerleri
  store.cloudMaskOffset.value.set(13.7, 29.1);
  store.cloudMaskBoost.value.set(2.5, 2.5, 1.5);
  store.cloudAmbientColor.value.setRGB(0.08, 0.08, 0.08);
  store.cloudSunDirection.value.set(0, 1, 0);
  store.moonMieColor.value.setRGB(1, 1, 1);
  store.pollutionTint.value.fromArray(pollution.color);
  store.starBrightness = { value: 0.012 * pollution.skyFeatures };
  store.nebulaAmount = { value: 0 };
  return new Proxy(store, { get: (t, k) => (k in t ? t[k] : (t[k] = { value: 0 })) });
}

const sprite = () => ({ material: { color: new Color(), opacity: 0 }, position: new Vector3(), visible: false });

const clamp = (v, a, b) => Math.min(b, Math.max(a, v));
const KEYS = ["rain", "wet", "water", "cloudsDensity", "thunder", "rainFog", "coverage", "clouds", "cloudBright", "star", "pollution", "nebula", "fog", "clear",
  "overcast", "badness", "snow", "snowSize", "snowRainMix", "ash", "ashSize", "ambientMod", "saturation", "tempAir", "tempRoad", "wind", "windDirection",
  "snowSizeScale", "ashSizeScale"];

// Referans WorldEnvironment ile aynı genel yüzey (pure-apps, ppFilter, bulutlar ve main.js bunu okur); hesap Rust'ta.
class RustWorldEnvironment {
  constructor(owner, engine) {
    this.owner = owner;
    this.engine = engine;
    const u = owner.sky.material.uniforms, c = (x) => [x.r, x.g, x.b];
    this.rs = new WorldEnv(JSON.stringify({
      star: u.starBrightness.value, pollutionTint: c(u.pollutionTint.value), moonMie: c(u.moonMieColor.value),
      ambientIntensity: owner.ambientLight.intensity, ambientColor: c(owner.ambientLight.color), baseCloudTint: [1, 1, 1],
    }));
    this._browserOverrides = { ambient: 1, sun: 1, fog: 1, cloudDensity: 1, cloudBrightness: 1, stars: 1, tunnelSunlightDimmer: true, tunnelAmbientDimmer: true, tunnelFogDimmer: true, emissiveAdaption: true };
    this._browserWeatherData = {};
    this._browserDynamics = undefined;
    this.weather = {};
    this.weatherTarget = this.weather;
    this.exposure = { value: 0.2, target: 0.2, hdrScale: 0.95, environment: { ambientLuminance: 0, upVisibility: 1, tunnel: 0, interior: true } };
    this.roof = 0; this.slowVisibility = 1; this.localRain = 0; this.rainStrength = 0; this.rainAudio = { rain: 0, exposure: 1, wetRoad: 0 };
    this.state = {}; this.timeOfDay = 0; this.dayCycle = null;
    this.weatherTint = new Color(1, 1, 1);
    this.eye = new Vector3(); this.look = new Vector3();
    this.input = new Float64Array(18);
    this.output = new Float64Array(WORLD_FRAME_SIZE);
    this.probe = (kind, a0, a1, a2, a3, a4, a5, a6) => {
      if (kind === 0) return engine.world_ray(a0, a1, a2, a3, a4, a5, a6);
      if (kind === 2) {
        const z = engine.acoustic_environment(a0, a1, a2); // [amount, zone, kind(1 tunnel, 2 parking), ...]
        return z[2] === 1 || z[2] === 2 ? z[0] * 0.75 : 0;
      }
      return false;
    };
    this.setTimeOfDay(19 * 60 + 10);
  }
  get browserOverrides() { return this._browserOverrides; }
  set browserOverrides(v) { this._browserOverrides = v; this.rs.set_overrides(JSON.stringify(v ?? {})); }
  get browserWeatherData() { return this._browserWeatherData; }
  set browserWeatherData(v) { this._browserWeatherData = v; this.rs.set_browser(JSON.stringify(v ?? {})); }
  get browserDynamics() { return this._browserDynamics; }
  set browserDynamics(v) { this._browserDynamics = v; this.rs.set_dynamics(JSON.stringify(v ?? {})); }

  setWeather(name, overrides) {
    const body = {};
    if (overrides) {
      for (const k of KEYS) if (Number.isFinite(Number(overrides[k]))) body[k] = Number(overrides[k]);
      for (const k of ["tint", "pollutionTint"]) if (Array.isArray(overrides[k]) && overrides[k].length === 3 && overrides[k].every(Number.isFinite)) body[k] = overrides[k];
      if (overrides.pure) body.pureFamily = overrides.pure.family ?? "";
      if (overrides.sourceProfile) body.sourceFamily = overrides.sourceProfile.family ?? "";
    }
    this.rs.set_weather(name, overrides ? JSON.stringify(body) : "");
    return this.weatherTarget;
  }

  setTimeOfDay(value) {
    const cycle = JSON.parse(this.rs.set_time_of_day(value));
    this.dayCycle = cycle; this.timeOfDay = cycle.timeOfDay;
    const s = this.owner, d = 1800;
    s.sunBasePosition.set(cycle.sunDirection[0] * d, cycle.sunDirection[1] * d, cycle.sunDirection[2] * d);
    s.moonBasePosition.set(cycle.moonDirection[0] * d, cycle.moonDirection[1] * d, cycle.moonDirection[2] * d);
    s.sky.material.uniforms.moonDirection.value.fromArray(cycle.moonDirection).normalize();
    s.moonlight.position.copy(s.moonBasePosition).normalize().multiplyScalar(200);
    s.sunlight.position.copy(s.sunBasePosition).normalize().multiplyScalar(200);
    s.moonSprite.visible = cycle.moonVisibility > 0.001; s.moonDisc.visible = s.moonSprite.visible;
    s.sunSprite.visible = cycle.sunVisibility > 0.001; s.sunDisc.visible = s.sunSprite.visible;
    return cycle;
  }

  update(p, dt) {
    const s = this.owner, i = this.input;
    s.camera.getWorldPosition(this.eye); s.camera.getWorldDirection(this.look);
    const pos = p.nativePosition;
    i[0] = dt; i[1] = performance.now() / 1000; i[2] = p.car?.view === "cockpit" ? 1 : 0; i[3] = 1; i[4] = pos ? 1 : 0;
    i[5] = pos?.x ?? 0; i[6] = pos?.y ?? 0; i[7] = pos?.z ?? 0; i[8] = Number.isFinite(p.speed) ? p.speed : NaN;
    i[9] = this.eye.x; i[10] = this.eye.y; i[11] = this.eye.z; i[12] = this.look.x; i[13] = this.look.y; i[14] = this.look.z;
    i[15] = 0; i[16] = 1; i[17] = 0;
    const changed = this.rs.update_live(i, this.probe, this.output);
    if (changed || !this.weatherNames) this.weatherNames = this.rs.weather_names();
    const o = readWorldFrame(this.output, this.weatherNames);
    const w = o.weather, cycle = o.cycle, sky = s.sky.material.uniforms, par = o.parameters;
    this.weather = w; this.weatherTarget = w; this.dayCycle = cycle; this.timeOfDay = cycle.timeOfDay;
    this.exposure = o.exposure; this.roof = o.roof; this.slowVisibility = o.slowVisibility; this.cameraVisibility = o.cameraVisibility;
    this.lookVisibility = o.lookVisibility; this.indirect = o.indirect; this.rainExposure = o.rainExposure;
    this.weatherTint.setRGB(...o.weatherTint);
    // ışıklar
    s.ambientLight.intensity = o.ambient.intensity; s.ambientLight.color.setRGB(...o.ambient.color); s.ambientLight.groundColor.setRGB(...o.ambient.ground);
    s.moonlight.intensity = o.moonIntensity;
    s.sunlight.intensity = o.sun.intensity; s.sunlight.color.setRGB(...o.sun.color); s.sunlight.position.set(...o.sun.position);
    s.sunSprite.material.color.copy(s.sunlight.color); s.sunDisc.material.color.copy(s.sunlight.color);
    s.sunSprite.material.opacity = o.sun.opacity; s.sunDisc.material.opacity = o.sun.opacity; s.sunSprite.visible = o.sun.visible; s.sunDisc.visible = o.sun.visible;
    s.moonSprite.material.opacity = o.moon.opacity; s.moonDisc.material.opacity = o.moon.discOpacity; s.moonSprite.visible = o.moon.visible; s.moonDisc.visible = o.moon.visible;
    s.scene.fog.density = o.fog.density; s.scene.fog.color.setRGB(...o.fog.color);
    // gökyüzü
    const k = o.sky;
    sky.thunderFlash.value = k.thunderFlash; sky.thunderDirection.value.set(...k.thunderDirection); sky.thunderColor.value.setRGB(...k.thunderColor);
    sky.cloudDrift.value.set(...k.cloudDrift); sky.cloudWindOffset.value.set(...k.cloudWindOffset);
    sky.cloudWindMatrix0.value.set(...k.m0); sky.cloudWindMatrix1.value.set(...k.m1);
    sky.cloudWindAltMatrix0.value.set(...k.a0); sky.cloudWindAltMatrix1.value.set(...k.a1); sky.cloudWindMix.value = k.cloudWindMix;
    sky.cloudCoverage.value = k.cloudCoverage; sky.cloudOvercast.value = k.cloudOvercast;
    sky.cloudThickness.value.set(...k.cloudThickness); sky.cloudMaskShift.value.set(...k.cloudMaskShift);
    sky.cloudAmbientColor.value.setRGB(...k.cloudAmbientColor); sky.cloudSunColor.value.setRGB(...k.cloudSunColor); sky.cloudSunDirection.value.set(...k.cloudSunDirection);
    sky.top.value.setRGB(...k.top); sky.bottom.value.setRGB(...k.bottom); sky.moonMieColor.value.setRGB(...k.moonMieColor);
    sky.cloudContrast.value = k.cloudContrast; sky.cloudTint.value.setRGB(...k.cloudTint); sky.starBrightness.value = k.starBrightness;
    sky.pollutionTint.value.setRGB(...k.pollutionTint); sky.nebulaAmount.value = k.nebulaAmount;
    // yağmur (updateRain çıktıları)
    const r = o.rain;
    this.rainStrength = r.rainStrength; this.localRain = r.localRain; this.roadWetExposure = r.roadWetExposure;
    this.rainAudio = { ...r.audio, contacts: undefined };
    if (o.lightning) s.cspLightning?.strike({ x: o.lightning.direction[0], y: o.lightning.direction[1], z: o.lightning.direction[2] }, { r: o.lightning.color[0], g: o.lightning.color[1], b: o.lightning.color[2] });
    // bulut sürücüsü ve post
    s.pureCloudsV2?.update(clamp(dt, 0, 0.05), this, this.eye, pos);
    if (s.ppFilter) {
      s.ppFilter.setRuntime(par, o.exposure.hdrScale, { daylight: cycle.daylight, interior: p.car?.view === "cockpit", roof: this.roof, weather: w });
      s.ppFilter.setBloom(s.bloom.outputTexture, s.bloom.enabled ? s.bloom.strength : 0);
      s.bloom.down.uniforms.threshold.value = par.glareThreshold;
      s.bloom.down.uniforms.exposure.value = o.exposure.hdrScale;
    }
    this.state = { exposureController: "cpu", exposure: o.exposure.value, hdrScale: o.exposure.hdrScale, targetExposure: o.exposure.target, timeOfDay: this.timeOfDay,
      solarElevation: cycle.solarElevation, daylight: cycle.daylight };
  }
}

export function createWorldEnvironment(engine) {
  const owner = {
    quality: "high",
    camera: new CameraProxy(),
    rig: {},
    ambientLight: hemisphereLight(0xa9afb8, 0x1a1b1e, 0.4),
    moonlight: directionalLight(0xc6cbd3, 0.2),
    sunlight: directionalLight(0xfff0d8, 0),
    scene: { fog: fogExp2(0x5c4949, 0.0002), environment: null },
    sky: { visible: true, material: { uniforms: skyUniforms() } },
    sunSprite: sprite(), sunDisc: sprite(), moonSprite: sprite(), moonDisc: sprite(),
    sunBasePosition: new Vector3(), moonBasePosition: new Vector3(), skyOrigin: new Vector3(),
    car: { root: { visible: true }, loaded: false },
    bloom: { enabled: true, strength: 0.012, outputTexture: null, down: { uniforms: { threshold: { value: 0 }, exposure: { value: 0 } } } },
    lampLights: [],
    ppFilter: null,
    cspLightning: { strike: (direction, color) => engine.lightning_strike(direction.x, direction.y, direction.z, color.r, color.g, color.b) },
  };
  const env = new RustWorldEnvironment(owner, engine);
  return { env, owner };
}

// Rust kamerasını Three kamerasına yansıt (roof ışınları kamera konumu/yönünü okur).
export function syncCamera(owner, engine) {
  const [px, py, pz, fx, fy, fz] = engine.camera_state();
  owner.camera.position.set(px, py, pz);
  owner.camera.lookAt(px + fx, py + fy, pz + fz);
  owner.camera.updateMatrixWorld(true);
}
