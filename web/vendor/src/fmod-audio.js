import { prepareBufferedOutput, bindBufferedOutput } from "./buffered-audio-output.js";
import { sourceDistanceFilter } from "./fmod-distance-filter.js";
import { roadGain, REVERB_KEYS } from "./acoustics.js";
import { gunzip } from "./gzip.js";
import { pureRainAudioMix, rainAudioMix } from "./csp-rain.js";
import { wheelSkid } from "./road-audio.js";
const usesExteriorAudio = (view) => view === "exterior" || view === "chase";

let factoryLoading;
function loadFactory() {
  if (!factoryLoading) factoryLoading = new Promise((resolve, reject) => {
    if (globalThis.FMODModule) return resolve(globalThis.FMODModule);
    const script = document.createElement("script");
    script.src = "/vendor/fmod/fmodstudio.js?v=2";
    script.onload = () => resolve(globalThis.FMODModule);
    script.onerror = () => { factoryLoading = null; reject(new Error("Ses motoru yüklenemedi")); };
    document.head.append(script);
  });
  return factoryLoading;
}
// The source R35 engine events are audible at 8500 RPM and fall silent
// above it. Keep mechanical over-revs out of the bank's sample selection.
const R35_CAR_ID = 'bkxhm-nissan-gtr-21-rb-kit';
const R35_ENGINE_BANK_MAX_RPM = 8500;
const SKID_VIEWS = ["int", "ext"];
const ENGINE_TRACE_EVENTS = ['engine_int', 'engine_ext', 'turbo', 'limiter'];
const clamp = (v, a, b) => Math.max(a, Math.min(b, v));
const attributes = (position = { x: 0, y: 0, z: 0 }, forward = { x: 0, y: 0, z: -1 }, up = { x: 0, y: 1, z: 0 }) =>
  ({ position, forward, up, velocity: { x: 0, y: 0, z: 0 } });
const positions = { engine: { x: 0, y: 0.6, z: -1.1 }, exhaust: { x: -0.43, y: 0.326, z: 2.23 }, body: { x: 0, y: 0.5, z: 0 } };
// Official FMOD STONEROOM preset. Slot 1 leaves all authored event DSPs and
// the template's existing reverb slot intact. This is the browser environment
// adapter, not a recovered CSP/Pure reverb algorithm.
const tunnelReverb = { DecayTime:2300,EarlyDelay:12,LateDelay:17,HFReference:5000,
  HFDecayRatio:64,Diffusion:100,Density:100,LowShelfFrequency:250,
  LowShelfGain:0,HighCut:7800,EarlyLateMix:71,WetLevel:-8.5 };
async function verify(bytes, expected) {
  const hash = await crypto.subtle.digest("SHA-256", bytes);
  const actual = Array.from(new Uint8Array(hash), b => b.toString(16).padStart(2, "0")).join("");
  if (actual !== expected) throw new Error("Özgün ses bankası doğrulanamadı");
}
async function sourceBank(manifest, progress) {
  if (manifest.url) {
    const response=await fetch(manifest.url,{cache:"force-cache"});
    if(!response.ok)throw new Error("Araç sesi indirilemedi");
    const bytes=new Uint8Array(await response.arrayBuffer());
    if(bytes.byteLength!==manifest.bytes)throw new Error("Araç ses bankası boyutu uyuşmuyor");
    await verify(bytes,manifest.sha256);
    progress?.(1);
    return bytes;
  }
  const encoded = new Uint8Array(manifest.encodedBytes);
  let received = 0;
  for (const url of manifest.parts) {
    const response = await fetch(url, { cache: "force-cache" });
    if (!response.ok) throw new Error("Araç sesi indirilemedi");
    const bytes = new Uint8Array(await response.arrayBuffer());
    if (received + bytes.byteLength > encoded.length) throw new Error("Araç sesi arşivi geçersiz");
    encoded.set(bytes, received);
    received += bytes.byteLength;
    progress?.(received / encoded.length);
  }
  if (received !== encoded.length) throw new Error("Araç sesi arşivi eksik");
  const bytes = await gunzip(encoded);
  if (bytes.byteLength !== manifest.bytes) throw new Error("Araç sesi eksik");
  await verify(bytes, manifest.sha256);
  return bytes;
}

async function vehicleManifest(carId) {
  const response = await fetch("/cars/" + encodeURIComponent(carId) + "/fmod/manifest.json");
  if (!response.ok) throw new Error("Araç ses yapılandırması yüklenemedi");
  return response.json();
}

const rainEvents = {
  rain_amb: "{65def4fb-c5d6-4fa2-97fe-9dddb7b1c45a}",
  rain_amb_thunder: "{dffd069a-1b33-45b6-babd-abcf446be660}",
  rain_car_ext: "{2af6b05c-7a33-4447-8cf5-b3da113bb811}",
  rain_car_int: "{ff2f965a-7c63-42ea-a94b-128075cac87d}",
  rain_grass: "{2cb172ee-fb43-4464-9fba-e7cfe592bcb0}",
  rain_gravel: "{f78ad537-65ed-4b47-bbc8-5128d4b20b8f}",
  rain_skid_ext: "{9e69830e-d227-4f1f-87ee-74b951032364}",
  rain_skid_int: "{e5b311f2-e6c2-47c0-9f82-f1cda9da0343}",
};

const pureRainEvents = {
  rain_pure_int: "{091b0a99-afb1-40fe-8852-85f019ac378b}",
  rain_pure_ext: "{cce02b5c-1d54-4f16-8847-1dbaec938d9f}",
};
const pureRainAssets = import.meta.env ? import.meta.glob("./assets/pure-rain.bank", {
  eager: true, query: "?url", import: "default",
}) : {};
const pureRainURL = pureRainAssets["./assets/pure-rain.bank"];

export class FmodAudio {
  constructor() {
    this.instances = new Map();
    this.descriptions = new Map();
    this.buses = new Map();
    this.eventCount = 0;
    this.skidLevels = new Float32Array(4);
    this.skidPitches = new Float32Array(4);
    this.ready = false;
    this.audioEnabled = false;
  }
  check(code, label) {
    if (code !== this.F.OK) throw new Error(`${label}: ${this.F.ErrorString(code)}`);
  }
  async prepare(progress, carId = R35_CAR_ID) {
    const [factory, manifest] = await Promise.all([loadFactory(), vehicleManifest(carId)]);
    this.carId = carId;
    this.manifest = manifest;
    const [F, bytes, mixer] = await Promise.all([
      factory({ locateFile: name => "/vendor/fmod/" + name + (name.endsWith(".wasm") ? "?v=2" : ""), INITIAL_MEMORY: 128 * 1024 * 1024,
        print: () => {}, printErr: text => console.error(text) }),
      sourceBank(manifest.bank, progress),
      fetch(manifest.mixer.url, { cache: "force-cache" }).then(r => r.arrayBuffer()),
    ]);
    this.F = F;
    await verify(mixer, manifest.mixer.sha256);
    this.carFile = "vehicle.bank";
    for (const [name, data] of [["common.bank", new Uint8Array(mixer)], [this.carFile, bytes]])
      F.FS_createDataFile("/", name, data, true, false, true);
    this.prepared = true;
  }
  initialize(output) {
    const F = this.F, manifest = this.manifest;
    const out = {};
    this.check(F.Studio_System_Create(out), "Ses motoru");
    this.studio = out.val;
    this.check(this.studio.getCoreSystem(out), "Ses sistemi");
    this.core = out.val;
    // Downloads finish before the menu opens. Create the actual device in the
    // start click; FMOD cannot change this backend after initialization.
    this.check(this.core.setOutput(output ?? F.OUTPUTTYPE_WEBAUDIO), "Ses aygıtı");
    this.check(this.core.setDSPBufferSize(2048, 2), "Ses tamponu");
    // The HTML5 wrapper cannot instantiate JS DSP callbacks from a bank.
    // Only the audited Distance Filter is omitted during bank creation, then
    // restored through createDSP at its exact original event-chain index.
    this.check(this.studio.initialize(256, F.STUDIO_INIT_SYNCHRONOUS_UPDATE | F.STUDIO_INIT_ALLOW_MISSING_PLUGINS,
      F.INIT_3D_RIGHTHANDED | F.INIT_VOL0_BECOMES_VIRTUAL, null), "Ses başlangıcı");
    this.check(this.studio.loadBankFile("/common.bank", F.STUDIO_LOAD_BANK_NORMAL, out), "Ortak FMOD mikseri");
    this.check(out.val.loadSampleData(), "Ortak FMOD sesleri");
    this.carBank = this.loadVehicleBank(this.carFile, manifest);
    this.check(this.core.setReverbProperties(1,tunnelReverb), 'Tünel yansıması');
    // The clean template has no output peak protection. The source 3.2x
    // interior backfire reaches >1 even at 55% master, clipping WebAudio.
    // Preserve event gains; contain only overs at the final FMOD output.
    this.check(this.core.getMasterChannelGroup(out), 'Çıkış kanalı');
    this.outputGroup = out.val;
    this.check(this.core.createDSPByType(F.DSP_TYPE_LIMITER,out), 'Çıkış tepe sınırı');
    this.outputLimiter = out.val;
    this.check(this.outputLimiter.setParameterFloat(0,60), 'Tepe bırakma süresi');
    this.check(this.outputLimiter.setParameterFloat(1,-.5), 'Çıkış tavanı');
    this.check(this.outputLimiter.setParameterFloat(2,0), 'Ek kazanç kapalı');
    this.check(this.outputGroup.addDSP(F.CHANNELCONTROL_DSP_TAIL,this.outputLimiter), 'Çıkış tepe koruması');
    for (const [name, guid] of Object.entries(manifest.buses)) {
      this.check(this.studio.getBus(guid, out), name || "Ana miks");
      this.buses.set(name, out.val);
    }
    this.root = this.buses.get("");
    this.check(this.root.setVolume(0), "Ses düzeyi");
    // These open buses have no Studio-authored event instances. Keep their
    // channel groups alive while Core routes our existing road events to them.
    this.roadGroups = new Map();
    this.roadLevels = new Map();
    this.roadLocks = [];
    for (const name of ["grp_wind_open", "grp_wind_closed", "grp_wheel_open", "grp_wheel_closed"]) {
      const bus = this.buses.get(name);
      this.check(bus.lockChannelGroup(), "Yol sesi kanalı");
      this.roadLocks.push(bus);
    }
    this.check(this.studio.flushCommands(), "Yol sesi hazırlığı");
    for (const name of ["grp_wind_open", "grp_wind_closed", "grp_wheel_open", "grp_wheel_closed"]) {
      this.check(this.buses.get(name).getChannelGroup(out), "Yol sesi miksi");
      this.roadGroups.set(name, out.val);
      const level={};this.check(out.val.getVolume(level), "Özgün yol sesi düzeyi");
      this.roadLevels.set(name,level.val);
    }
    this.filter = sourceDistanceFilter(F);
    this.ready = true;
  }
  loadVehicleBank(file, manifest) {
    const out = {};
    this.check(this.studio.loadBankFile("/" + file, this.F.STUDIO_LOAD_BANK_NORMAL, out), "Araç ses bankası");
    const bank = out.val;
    const descriptions = [];
    try {
      this.check(bank.loadSampleData(), "Araç sesleri");
      this.check(this.studio.flushSampleLoading(), "Ses hazırlığı");
      for (const [name, guid] of Object.entries(manifest.events)) {
        this.check(this.studio.getEvent(guid, out), name);
        descriptions.push([name, out.val]);
      }
    } catch (error) {
      bank.unload();
      this.studio.flushCommands();
      throw error;
    }
    for (const [name, description] of descriptions) this.descriptions.set(name, description);
    return bank;
  }

  clearVehicleAudio() {
    this.stopEngineTrace();
    this.stopRemoteEngines();
    if (this.filterDSP) {
      this.check(this.filterGroup.removeDSP(this.filterDSP), "Uzaklık filtresini ayır");
      this.idleFilterDSP = this.filterDSP;
      this.filterGroup = this.filterDSP = null;
    }
    for (const [name, item] of this.instances) {
      if (!Object.hasOwn(this.manifest.events, item.sourceName)) continue;
      item.event.stop(this.F.STUDIO_STOP_IMMEDIATE);
      item.event.release();
      this.instances.delete(name);
    }
    for (const name of Object.keys(this.manifest.events)) this.descriptions.delete(name);
    this.skidLevels.fill(0);
    this.skidPitches.fill(0);
    this.limiterAge = 1;
    this.previousThrottle = this.bov = this.bovAge = this.nextBov = 0;
    this.check(this.carBank.unload(), "Önceki araç ses bankası");
    this.check(this.studio.flushCommands(), "Araç sesi değişimi");
  }

  selectCar(carId) {
    const selection = (this.carSelection ?? Promise.resolve()).catch(() => {}).then(async () => {
      if (carId === this.carId) return;
      const manifest = await vehicleManifest(carId);
      const bytes = await sourceBank(manifest.bank);
      const oldFile = this.carFile, oldManifest = this.manifest;
      const file = oldFile === "vehicle.bank" ? "vehicle-next.bank" : "vehicle.bank";
      this.F.FS_createDataFile("/", file, bytes, true, false, true);
      try {
        this.clearVehicleAudio();
        this.carBank = this.loadVehicleBank(file, manifest);
      } catch (error) {
        this.F.FS_unlink("/" + file);
        this.carBank = this.loadVehicleBank(oldFile, oldManifest);
        throw error;
      }
      this.F.FS_unlink("/" + oldFile);
      this.carFile = file;
      this.manifest = manifest;
      this.carId = carId;
    });
    this.carSelection = selection;
    return selection;
  }

  async openOutput(output) {
    this.initialize(output);
    const worklet=output===this.F.OUTPUTTYPE_AUDIOWORKLET;
    this.ctx=worklet?this.F.mContext:this.F.context;
    this.F.mInputRegistered=true;
    const buffered=worklet&&prepareBufferedOutput(this.F);
    if(worklet)this.F.OutputAudioWorklet_resumeAudio?.();
    else this.F.OutputWebAudio_resumeAudio?.();
    await this.ctx.resume();
    if(worklet){
      const deadline=performance.now()+3000;
      while(!this.F.mWorkletNode && this.F.mModulePolling && performance.now()<deadline)
        await new Promise(resolve=>setTimeout(resolve,20));
      if(!this.F.mWorkletNode)throw new Error('AudioWorklet ses çıkışı açılamadı');
    }
    this.outputNode=worklet?this.F.mWorkletNode:this.F._as_script_node;
    if(buffered)bindBufferedOutput(this);
    this.analyser=this.ctx.createAnalyser();this.analyser.fftSize=256;
    this.outputNode.connect(this.analyser);
    this.backend=worklet?'audio-worklet':'script-processor';
    this.audioEnabled=true;
  }
  async startAudio() {
    if(this.audioEnabled){await this.ctx?.resume();return;}
    const worklet=this.preferredOutput!=='legacy' && typeof AudioWorkletNode!=='undefined' && this.F.OUTPUTTYPE_AUDIOWORKLET!==undefined;
    if(worklet){
      try{await this.openOutput(this.F.OUTPUTTYPE_AUDIOWORKLET);return;}
      catch(error){
        this.backendFallback=error.message;
        await this.dispose();
        this.instances.clear();this.descriptions.clear();this.buses.clear();
      }
    }
    await this.openOutput(this.F.OUTPUTTYPE_WEBAUDIO);
  }
  instance(name, persistent = true) {
    if (persistent && this.instances.has(name)) return this.instances.get(name);
    const sourceName = name.replace(/^(skid_(?:int|ext))[0-3]$/, "$1");
    const description = this.descriptions.get(sourceName);
    if (!description) return null;
    const out = {};
    this.check(description.createInstance(out), name);
    const item = { name, sourceName, event: out.val, params: new Map(), group: null };
    if (persistent) this.instances.set(name, item);
    this.eventCount++;
    return item;
  }
  parameter(item, key, value) {
    if (!item || !Number.isFinite(value)) return;
    if (item.params.get(key) === value) return;
    const code = item.event.setParameterByName(key, value, false);
    // Optional CSP boost/throttle parameters may be absent in this bank.
    if (code !== this.F.ERR_EVENT_NOTFOUND) this.check(code, item.name + ":" + key);
    item.params.set(key, value);
  }
  gain(name) {
    const volumes = this.manifest?.volumes;
    const authored = volumes?.[name.toUpperCase()] ?? volumes?.[name];
    return (Number.isFinite(authored) ? authored : 1) * this.mixGain(name);
  }
  // Ses uygulamasındaki kategori çarpanı (0..1.5); kategori dışı olaylar 1 kalır.
  mixGain(name) {
    const mix = this.userMix;
    if (!mix) return 1;
    let key = null;
    if (/^(engine_(int|ext)|turbo|limiter|backfire_(int|ext)|transmission|gear_(int|ext)|gear_grind)$/.test(name)) key = "engine";
    else if (/^(wheel|skid_(int|ext)|rain_skid|rain_grass)/.test(name)) key = "tires";
    else if (name === "wind" || name.startsWith("rain")) key = "wind";
    return key ? (mix[key] ?? 100) / 100 : 1;
  }
  environmentSend(item) {
    const reflects = /^(engine|backfire|skid)_(int|ext)$|^(horn|turbo|transmission|wheel)$/.test(item.sourceName);
    const inside = !usesExteriorAudio(this.currentView);
    const transmission = inside ? .1 + .35*(this.roadOpening || 0) : .65;
    const value = reflects ? Math.round((this.environmentBlend || 0)*transmission*100)/100 : 0;
    if (item.reverb === value) return;
    this.check(item.event.setReverbLevel(1,value), item.name+':ortam yansıması');
    item.reverb = value;
  }
  locate(item, at) { this.check(item.event.set3DAttributes(attributes(at)), item.name + ":konum"); }
  loop(name, volume, at, parameters = {}) {
    const item = this.instance(name);
    if (!item) return;
    for (const [key, value] of Object.entries(parameters)) this.parameter(item, key, value);
    this.check(item.event.setVolume(volume * this.gain(item.sourceName)), name + ":düzey");
    if (at) this.locate(item, at);
    this.environmentSend(item);
    if (!item.started) { this.check(item.event.start(), name); item.started = true; }
    return item;
  }
  trigger(name, params = {}, volume = 1, at = positions.body) {
    const item = this.instance(name, false);
    if (!item) return;
    for (const [key, value] of Object.entries(params)) this.parameter(item, key, value);
    this.locate(item, at);
    this.environmentSend(item);
    this.check(item.event.setVolume(volume * this.gain(item.sourceName)), name + ":düzey");
    this.check(item.event.start(), name);
    this.check(item.event.release(), name + ":bırak");
  }
  play(key, p, extra = {}) {
    if (p.car.id && p.car.id !== this.carId) return;
    const exterior = usesExteriorAudio(p.car.view);
    if (key === "backfire") this.trigger(exterior ? "backfire_ext" : "backfire_int", { throttle: p.driverThrottle ?? p.throttle }, 1, this.exhaustPosition || positions.exhaust);
    if (key === "gear") this.trigger(exterior ? "gear_ext" : "gear_int", { state: extra.down ? 1 : 0 });
    if (key === "doorOpen" || key === "doorClose") this.trigger("door", { state: key === "doorOpen" ? 1 : 0 });
  }
  // Multiplayer: diğer sürücülerin dış motor sesi. Her uzak araç için ayrı engine_ext
  // örneği, yerel araç uzayındaki konumunda çalar (FMOD 3B mesafe sönümü uygular).
  stopRemoteEngines() {
    if (!this.remoteEngines) return;
    for (const [, item] of this.remoteEngines) {
      try {
        item.event.stop(this.F.STUDIO_STOP_IMMEDIATE);
        item.event.release();
      } catch {}
    }
    this.remoteEngines.clear();
  }
  updateRemotes(peers) {
    this.remoteEngines ??= new Map();
    const seen = new Set();
    const description = this.descriptions.get("engine_ext");
    if (description) for (const peer of peers) {
      if (!Number.isFinite(peer?.rpm) && peer?.rpm !== undefined) continue;
      if (!peer?.position || !Number.isFinite(peer.position.x) || !Number.isFinite(peer.position.y) || !Number.isFinite(peer.position.z)) continue;
      seen.add(peer.id);
      let item = this.remoteEngines.get(peer.id);
      if (!item) {
        const out = {};
        this.check(description.createInstance(out), "engine_ext:uzak");
        item = { name: "engine_ext", sourceName: "engine_ext", event: out.val, params: new Map(), started: false };
        this.remoteEngines.set(peer.id, item);
      }
      const rpm = Math.min(8500, Math.max(850, Number.isFinite(Number(peer.rpm)) ? Number(peer.rpm) : 900));
      const rawThrottle = Number(peer.throttle);
      let throttle = Number.isFinite(rawThrottle) ? Math.min(1, Math.max(0, rawThrottle)) : 0.22;
      // Rölantide (~850-950 rpm) sıcak VR38DETT dış bankası duyulsun diye
      // en az 0.22 akustik yük; hız 0 iken kesilme yok, 3B konum + sönüm korunur.
      if (rpm < 1000 && throttle < 0.22) throttle = 0.22;
      this.parameter(item, "rpms", rpm);
      this.parameter(item, "throttle", throttle);
      const distGain = peer.gain ?? 1;
      this.check(item.event.setVolume(this.gain("engine_ext") * distGain), "engine_ext:uzak düzey");
      this.locate(item, peer.position);
      this.environmentSend(item);
      if (!item.started) { this.check(item.event.start(), "engine_ext:uzak"); item.started = true; }
    }
    for (const [id, item] of this.remoteEngines) {
      if (seen.has(id)) continue;
      try {
        item.event.stop(this.F.STUDIO_STOP_ALLOWFADEOUT);
        item.event.release();
      } catch {}
      this.remoteEngines.delete(id);
    }
  }
  restoreFilter() {
    if (this.filterDSP) return;
    const filterConfig=this.manifest?.distanceFilter;
    if(!filterConfig||!this.filter?.description)return;
    const item = this.instances.get("engine_ext"), out = {};
    if (!item || item.event.getChannelGroup(out) !== this.F.OK) return;
    const group = out.val, count = {};
    this.check(group.getNumDSPs(count), "Dış motor zinciri");
    const expected = filterConfig.chainBefore;
    const index = filterConfig.index;
    if (count.val !== expected.length + 1)
      throw new Error("Özgün dış motor filtre zinciri eşleşmedi");
    let placeholder;
    for (let i = 0; i < count.val; i++) {
      this.check(group.getDSP(i, out), "Motor filtresi");
      const dsp = out.val, name = {};
      this.check(dsp.getInfo(name, null, null, null, null), "Filtre adı");
      if (i === index) {
        if (name.val !== "FMOD Mixer unit") throw new Error("Eksik filtre yuvası eşleşmedi");
        placeholder = dsp;
      } else if (name.val !== expected[i < index ? i : i - 1]) throw new Error("Özgün filtre sırası eşleşmedi");
    }
    // Studio retains ownership of the placeholder. Detach its pass-through
    // node, then put the actual algorithm in the original slot.
    this.check(group.removeDSP(placeholder), "Filtre yuvası");
    if (this.idleFilterDSP) {
      this.filterDSP = this.idleFilterDSP;
      this.idleFilterDSP = null;
    } else {
      this.check(this.core.createDSP(this.filter.description, out), "Özgün uzaklık filtresi");
      this.filterDSP = out.val;
    }
    this.check(this.filterDSP.setParameterFloat(0, filterConfig.maxDistance), "Filtre uzaklığı");
    this.check(this.filterDSP.setParameterFloat(1, filterConfig.frequency), "Filtre frekansı");
    this.check(group.addDSP(index, this.filterDSP), "Özgün filtre konumu");
    this.filterGroup = group;
  }
  roadMix(name) {
    const mix=roadGain(this.roadOpening||0,this.roadLevels.get(`grp_${name}_closed`),this.roadLevels.get(`grp_${name}_open`));
    return {...mix,bus:`grp_${name}_${mix.useOpen?'open':'closed'}`};
  }
  updateEnvironment(spatial,dt,time) {
    const target=spatial?.environment?.profile;
    // Keep the previous room shape while its tail fades outside the region.
    if(target){
      this.roomProperties ??= {...tunnelReverb};
      const blend=1-Math.exp(-dt*4);
      for(const key of REVERB_KEYS)this.roomProperties[key]+=(target[key]-this.roomProperties[key])*blend;
      if(time>=(this.nextRoomUpdate||0)){
        const signature=REVERB_KEYS.map(k=>Math.round(this.roomProperties[k]*10)).join(',');
        if(signature!==this.roomSignature){this.check(this.core.setReverbProperties(1,this.roomProperties),'Bölge yankısı');this.roomSignature=signature;}
        this.nextRoomUpdate=time+.1;
      }
      this.roomKind=target.kind;
    }
    const desired=usesExteriorAudio(this.currentView)?1:this.currentOpening;
    this.roadOpening=(this.roadOpening??desired)+(desired-(this.roadOpening??desired))*(1-Math.exp(-dt*10));
    if(Math.abs(this.roadOpening-desired)<.0005)this.roadOpening=desired;
    this.roadOcclusion ??= {wind:0,wheel:0};
    for(const key of ['wind','wheel']){
      const blocked=clamp(spatial?.occlusion?.[key]||0,0,1);
      this.roadOcclusion[key]+=(blocked-this.roadOcclusion[key])*(1-Math.exp(-dt*8));
    }
  }
  routeRoad(item, busName) {
    if (!item || item.routed === busName) return;
    const out = {};
    if (!item.group) {
      if (item.event.getChannelGroup(out) !== this.F.OK) return;
      item.group = out.val;
    }
    this.check(this.roadGroups.get(busName).addGroup(item.group, true, null), "Yol sesi yönlendirmesi");
    item.routed = busName;
  }
  async loadRainEvents(url, file, events) {
    const studio = this.studio;
    try {
      const response = await fetch(url);
      if (!response.ok) throw new Error(`${file} yüklenemedi (${response.status})`);
      const bytes = new Uint8Array(await response.arrayBuffer());
      if (studio !== this.studio) return false;
      const { F } = this, out = {}, descriptions = [];
      F.FS_createDataFile("/", file, bytes, true, false, true);
      this.check(studio.loadBankFile("/" + file, F.STUDIO_LOAD_BANK_NORMAL, out), file);
      for (const [name, guid] of Object.entries(events)) {
        this.check(studio.getEvent(guid, out), name);
        this.check(out.val.loadSampleData(), name);
        descriptions.push([name, out.val]);
      }
      for (const [name, description] of descriptions) this.descriptions.set(name, description);
      return true;
    } catch (error) {
      if (studio === this.studio) console.warn(error.message);
      return false;
    }
  }

  loadRainBank() {
    const studio = this.studio;
    this.rainBank = this.loadRainEvents("/presets/csp/rain.bank", "csp-rain.bank", rainEvents).then(ready => {
      if (!ready || studio !== this.studio) return;
      for(const view of ['int','ext'])for(let i=0;i<4;i++){
        const name='rain_skid_'+view;
        this.descriptions.set(name+i,this.descriptions.get(name));
      }
      this.rainReady = true;
    });
    if (pureRainURL) {
      this.pureRainBank = this.loadRainEvents(pureRainURL, "pure-rain.bank", pureRainEvents).then(ready => {
        if (studio === this.studio) this.pureRainReady = ready;
      });
    }
  }

  updateRain(weather, speed, listener, dt, drive) {
    // CSP ApplyAudio() keeps RainFX audio alive while the road is still wet,
    // even after active rainfall has stopped.
    if ((weather?.rain > 0.001 || weather?.wetRoad > 0.001) && !this.rainBank) this.loadRainBank();
    if (!this.rainReady && !this.pureRainReady) return;
    const current = weather ?? { rain:0, exposure:0, thunder:0, cloudsDensity:0 };
    const mix = rainAudioMix(current,this.outside,speed,
      Math.hypot(listener.x-positions.body.x,listener.y-positions.body.y,listener.z-positions.body.z));
    const pure = this.pureRainReady ? pureRainAudioMix(current, this.outside, speed) : null;
    this.rainLevels ??= {};
    const events = [
      ["rain_amb",pure ? 0 : mix.ambient,listener,{"intensity\n":mix.ambientIntensity}],
      ["rain_amb_thunder",mix.thunder,listener,{"intensity\n":mix.ambientIntensity,speed:mix.thunderSpeed}],
      ["rain_car_int",pure ? 0 : mix.interior,positions.body,{intensity:mix.carIntensity,speed}],
      ["rain_car_ext",pure ? 0 : mix.exterior,positions.body,{intensity:mix.carIntensity,speed}],
    ];
    if (pure) events.push(
      ["rain_pure_int", pure.interior, listener, pure.parameters],
      ["rain_pure_ext", pure.exterior, listener, pure.parameters],
    );
    if(current.contacts&&drive.nativePosition&&drive.wheels&&(current.wetRoad>.001||this.rainWheelActive)){
      let puddle=0, wx=0, wy=0, wz=0, skidActive=false;
      const inv=(value,a,b)=>clamp((value-a)/(b-a),0,1), contacts=current.contacts;
      for(let i=0;i<4;i++){
        const wheel=drive.wheels[i], at=i*5, depth=contacts[at];
        const load=clamp(wheel.load/4300,0,1.6);
        const pos={x:drive.nativePosition.x-contacts[at+2],y:contacts[at+3],z:drive.nativePosition.z-contacts[at+4]};
        const water=(.1*inv(depth,.0002,.001)+inv(depth,.003,.005))*load;
        puddle+=water;wx+=pos.x*water;wy+=pos.y*water;wz+=pos.z*water;
        const slip=Math.max(0,wheel.ndSlip-depth*800-1);
        const skid=slip/(1+slip)*inv(speed,4,40)*.4*Math.min(load,1)*current.wetRoad;
        skidActive ||= skid>.001;
        const pitchValue=Math.abs(wheel.angularVelocity)/50;
        const pitch=1+pitchValue/(1+pitchValue);
        events.push(['rain_skid_int'+i,skid*(1-this.outside),pos,{},pitch]);
        events.push(['rain_skid_ext'+i,skid*this.outside,pos,{},pitch]);
      }
      const puddlePos=puddle>.001?{x:wx/puddle,y:wy/puddle,z:wz/puddle}:positions.body;
      events.push(['rain_grass',Math.min(1.4,puddle*2.4),puddlePos,{speed:speed*(1+Math.min(1,puddle))},1-.45*(1-this.outside)*Math.min(1,puddle)]);
      this.rainWheelActive=skidActive||puddle>.001||this.rainWheelActive&&
        [...this.instances].some(([name,item])=>(name.startsWith('rain_skid')||name==='rain_grass')&&item.started);
    }
    for (const [name,target,position,parameters,pitch] of events) {
      const prior = this.rainLevels[name] ?? 0;
      const level = this.rainLevels[name] = prior + (target-prior)*(1-Math.exp(-dt*9));
      if (level > .001) {
        const item=this.loop(name,level,position,parameters);
        if(pitch!==undefined) item?.event.setPitch(pitch);
      }
      else {
        const item = this.instances.get(name);
        if (item?.started) {
          item.event.stop(this.F.STUDIO_STOP_ALLOWFADEOUT);
          item.started = false;
        }
      }
    }
  }

  updateDrySkids(p, dt, dryLevel) {
    const wheels = p.wheels;
    const avgLoad = (wheels?.reduce((sum, wheel) => sum + wheel.load, 0) ?? 0) * .125;
    const blend = Math.min(1, dt * 60);
    const speed = Math.abs(p.speed);
    for (let i = 0; i < 4; i++) {
      const wheel = wheels?.[i];
      const target = wheelSkid(wheel, speed, this.wheelSurfaceGrip?.[i] ?? 1, avgLoad);
      const level = this.skidLevels[i] += (target.volume * dryLevel - this.skidLevels[i]) * blend;
      const pitch = this.skidPitches[i] += (target.pitch - this.skidPitches[i]) * blend;
      const hub = wheel?.hubMatrix;
      let at;
      for (const view of SKID_VIEWS) {
        const name = "skid_" + view + i;
        const volume = level * (view === "int" ? 1 - this.outside : this.outside);
        if (volume <= .001) {
          const item = this.instances.get(name);
          if (item?.started) {
            this.check(item.event.stop(this.F.STUDIO_STOP_ALLOWFADEOUT), name);
            item.started = false;
          }
          continue;
        }
        at ??= hub ? { x: -hub[12], y: hub[13], z: -hub[14] } : positions.body;
        const item = this.loop(name, volume, at);
        if (item) this.check(item.event.setPitch(Math.max(.1, pitch)), name + ":pitch");
      }
    }
  }

  startEngineTrace() {
    this.stopEngineTrace();
    this.engineTrace = { rows: [], meters: new Map(), nextTime: 0 };
  }

  stopEngineTrace() {
    const trace = this.engineTrace;
    if (!trace) return [];
    for (const dsp of trace.meters.values()) dsp.setMeteringEnabled(false, false);
    this.engineTrace = null;
    return trace.rows;
  }

  sampleEngineTrace(time, rpm, bankRpm, engineThrottle, p, limiterActive) {
    const trace = this.engineTrace;
    if (!trace || time < trace.nextTime) return;
    trace.nextTime = time + 0.1;
    const events = {};
    for (const name of ENGINE_TRACE_EVENTS) {
      const event = this.instances.get(name)?.event;
      if (!event) continue;
      const playback = {}, virtual = {}, gain = {}, finalGain = {};
      event.getPlaybackState(playback);
      event.isVirtual(virtual);
      event.getVolume(gain, finalGain);
      let dsp = trace.meters.get(name);
      if (!dsp) {
        const group = {}, head = {};
        if (event.getChannelGroup(group) === this.F.OK &&
            group.val.getDSP(this.F.CHANNELCONTROL_DSP_HEAD, head) === this.F.OK &&
            head.val.setMeteringEnabled(false, true) === this.F.OK) {
          dsp = head.val;
          trace.meters.set(name, dsp);
        }
      }
      const meter = { peaklevel: [], rmslevel: [] };
      const rms = dsp && dsp.getMeteringInfo(null, meter) === this.F.OK
        ? Math.max(0, ...meter.rmslevel) : null;
      events[name] = { playback: playback.val, virtual: virtual.val, gain: gain.val, finalGain: finalGain.val, rms };
    }
    if (trace.rows.length === 600) trace.rows.shift();
    trace.rows.push({ time, rpm, bankRpm, engineThrottle, gear: p.gear, limiterActive, events });
  }

  update(p, playing, volume, muted, spatial, weather, roadAudio) {
    if (!this.ready || !this.audioEnabled) return;
    const F = this.F, c = p.car, time = performance.now() / 1000;
    playing &&= !c.id || c.id === this.carId;
    const dt = clamp(time - (this.lastTime ?? time), 0, 0.1);
    this.lastTime = time;
    this.check(this.root.setVolume(playing && !muted ? volume : 0), "Ana ses");
    if (!playing || muted) {
      if (!this.suspended) { this.root.setPaused(true); if(this.bufferedOutput)this.outputNode.port.postMessage({type:"reset"}); this.studio.update(); this.ctx?.suspend(); this.suspended = true; }
      return;
    }
    if (this.suspended) { this.ctx?.resume(); this.root.setPaused(false); if(this.bufferedOutput)this.outputNode.port.postMessage({type:"reset"}); this.suspended = false; }
    const exterior = usesExteriorAudio(c.view);
    this.currentView = c.view;
    this.exhaustPosition = spatial?.exhaust || positions.exhaust;
    this.currentOpening = clamp(spatial?.opening ?? (c.windowDriver || c.windowPassenger || c.doorDriver || c.doorPassenger ? 1 : 0),0,1);
    this.environmentBlend = (this.environmentBlend || 0) + ((spatial?.environment?.amount || 0)-(this.environmentBlend || 0))*(1-Math.exp(-dt*5));
    this.environmentZone = spatial?.environment?.zone || null;
    this.outside = (this.outside ?? (exterior ? 1 : 0)) + ((exterior ? 1 : 0) - (this.outside ?? (exterior ? 1 : 0))) * (1 - Math.exp(-dt * 18));
    this.updateEnvironment(spatial,dt,time);
    const outside = this.outside, inside = 1 - outside;
    const listener = spatial?.position || (exterior ? { x: 0, y: 2.1, z: 5.5 } : { x: 0.377668, y: 1.10719, z: 0.144227 });
    this.check(this.studio.setListenerAttributes(0, attributes(listener, spatial?.forward, spatial?.up), null), "Dinleyici");
    const running = c.engineOn && c.fuel > 0 ? 1 : 0;
    const rpm = Math.max(0, p.rpm), speed = Math.abs(p.speed) * 3.6;
    this.updateRain(weather,speed,listener,dt,p);
    const engineThrottle = p.engineThrottle ?? p.throttle;
    const bankRpm = this.carId === R35_CAR_ID ? Math.min(rpm, R35_ENGINE_BANK_MAX_RPM) : rpm;
    this.loop("engine_int", inside * running, positions.engine, { rpms: bankRpm, throttle: engineThrottle });
    this.loop("engine_ext", outside * running, positions.engine, { rpms: bankRpm, throttle: engineThrottle });
    this.loop("turbo", running, positions.engine, { boost: clamp(c.boost / 2, 0, 1), throttle:p.driverThrottle ?? p.throttle,bov: this.bov || 0, bov_decay: this.bovAge || 0 });
    this.bov = Math.max(0, (this.bov || 0) - dt * 3);
    this.bovAge = (this.bovAge || 0) + dt;
    const pedal = p.driverThrottle ?? p.throttle;
    if (c.boost > 0.35 && (this.previousThrottle ?? pedal) - pedal > 0.02 && time > (this.nextBov || 0)) {
      this.bov = 1; this.bovAge = 0; this.nextBov = time + 0.7;
    }
    this.previousThrottle = pedal;
    // RustyAC exposes the actual ignition cut. A mechanical over-rev can
    // exceed the limiter RPM even with the accelerator released.
    const limiterActive = p.engineLimiterActive ?? (rpm >= (Number(c.limiter) || 8100) && p.throttle > 0.05);
    this.limiterAge = running && limiterActive ? 0 : Math.min(1, (this.limiterAge ?? 1) + dt * 10);
    this.loop("limiter", running, positions.engine, { decay: this.limiterAge });
    this.loop("transmission", 1, positions.body, { drivetrain_speed: clamp(speed, 0, 350), throttle: p.throttle });
    const windMix=this.roadMix('wind'),wheelMix=this.roadMix('wheel');
    const wind = this.loop("wind", windMix.compensation*(1-.6*this.roadOcclusion.wind), listener, { speed, air_pressure: 1 });
    const wheel = this.loop("wheel", wheelMix.compensation*(1-.6*this.roadOcclusion.wheel), positions.body, { speed, brake: p.brake, inflation: 1, suspension_damage: 0 });
    this.routeRoad(wind,windMix.bus);this.routeRoad(wheel,wheelMix.bus);
    this.wheelSurfaceGrip = roadAudio?.grip;
    this.updateDrySkids(p, dt, 1 - (weather?.wetRoad ?? 0));
    this.loop("horn", c.horn ? 1 : 0, positions.engine);
    // RustyAC: gear_grind plays for the focused car while the native drivetrain reports a grind.
    this.loop("gear_grind", running && p.gearGrinding ? 1 : 0, positions.engine);
    this.loop("bodywork", 1, positions.body, { susp_travel_speed: clamp(p.shake * 0.4, 0, 1) });
    this.updateRemotes(p.remotes || []);
    this.check(this.studio.update(), "Ses güncellemesi");
    if (this.engineTrace) this.sampleEngineTrace(time, rpm, bankRpm, engineThrottle, p, limiterActive);
    this.restoreFilter();
    const d = Math.hypot(listener.x - positions.engine.x, listener.y - positions.engine.y, listener.z - positions.engine.z);
    this.filter.setDistance(d);
    this.routeRoad(wind,windMix.bus);this.routeRoad(wheel,wheelMix.bus);
  }
  async dispose() {
    this.stopEngineTrace();
    try { this.stopRemoteEngines(); } catch {}
    this.ready=false;this.audioEnabled=false;if(this.outputNode?.port)this.outputNode.port.onmessage=null;
    if (this.outputLimiter) { this.outputGroup.removeDSP(this.outputLimiter);this.outputLimiter.release(); }
    if (this.filterDSP) this.filterDSP.release();
    for (const bus of this.roadLocks || []) bus.unlockChannelGroup();
    if (this.studio) this.studio.release();
    const context = this.ctx || this.F?.context || this.F?.mContext;
    if (context && context.state !== "closed") await context.close();
    this.outputLimiter = this.outputGroup = this.filterDSP = this.idleFilterDSP = this.studio = this.core = null;
    if(this.rainBank) { try { this.F.FS_unlink('/csp-rain.bank'); } catch {} }
    if(this.pureRainBank) { try { this.F.FS_unlink('/pure-rain.bank'); } catch {} }
    this.remoteEngines = null;
    this.rainLevels = this.rainBank = null;
    this.pureRainBank = null;
    this.rainReady = false;
    this.pureRainReady = false;
    this.roadLocks = [];
    this.ready = false;
    this.audioEnabled = false;
    this.bufferedOutput=false;this.outputNode=null;this.outputStats=null;
  }
}
