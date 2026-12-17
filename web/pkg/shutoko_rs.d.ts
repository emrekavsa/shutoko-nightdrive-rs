/* tslint:disable */
/* eslint-disable */

export class CarAssets {
    private constructor();
    free(): void;
    [Symbol.dispose](): void;
    static fetch(id: string): Promise<CarAssets>;
    parse(): CarParsed;
    parse_driver(): DriverParsed;
    /**
     * Seçili kaplamanın doku değişimleri (stem -> url) JSON.
     */
    skin_overrides(skin_id?: string | null): string;
}

export class CarBuild {
    private constructor();
    free(): void;
    [Symbol.dispose](): void;
    meta_json(): string;
}

export class CarParsed {
    private constructor();
    free(): void;
    [Symbol.dispose](): void;
    image_bytes(i: number): Uint8Array;
    /**
     * Kullanılan görüntülerin (index, ad, mime, srgb/linear) listesi.
     */
    images_json(): string;
}

export class DriverParsed {
    private constructor();
    free(): void;
    [Symbol.dispose](): void;
    image_bytes(i: number): Uint8Array;
    images_json(): string;
}

export class Engine {
    private constructor();
    free(): void;
    [Symbol.dispose](): void;
    /**
     * `environment_flat` düzeni: [amount, zoneIndex, kind, width, length, height, ...12 reverb].
     */
    acoustic_environment(x: number, y: number, z: number): Float64Array;
    add_car_material(json: string): void;
    add_car_mesh(material_id: number, part_group: number, vertex_bytes: Uint8Array | number[], index_bytes: Uint8Array | number[], cockpit_hidden: boolean): void;
    add_collision_group(tile_id: number, vertices: Float32Array | number[], indices: Uint32Array | number[], category: number): void;
    add_driver_mesh(material_id: number, vertex_bytes: Uint8Array | number[], index_bytes: Uint8Array | number[]): void;
    add_render_tile(id: string, bounds: Float32Array | number[], vertex_bytes: Uint8Array | number[], index_bytes: Uint8Array | number[], groups_json: string): void;
    add_traffic_batch(model_idx: number, r: number, g: number, b: number, roughness: number, is_paint: boolean, is_glass: boolean, is_brake: boolean, lamp_kind: number, texture_index: number, vertex_bytes: Uint8Array | number[], index_bytes: Uint8Array | number[], detail_index: number, detail_amount: number, detail_repeat: number): void;
    add_traffic_detail_texture(model_idx: number, width: number, height: number, mip_count: number, bc7: boolean, bytes: Uint8Array | number[]): number;
    add_traffic_texture(model_idx: number, width: number, height: number, mip_count: number, bc7: boolean, bytes: Uint8Array | number[]): number;
    /**
     * Direksiyon LED halo geometrisi (referans wheel-lights.js); malzeme: halo atlas dokulu add_car_material.
     */
    add_wheel_halo(led: number, material_id: number, vertices: Uint8Array | number[]): void;
    /**
     * drive-physics.js: kol yolundayken kare başına çağrılır (değişince değil).
     */
    apply_gamepad_race_tuning(return_speed: number, reversal_speed: number, force: number, damping: number, feedback: number, feedback_same: number, feedback_opposite: number, feedback_gamma: number): void;
    apply_remote_traffic_hit(slot: number, spawn_gen: number, closing: number, hit_x: number, hit_y: number, hit_z: number, nx: number, nz: number): void;
    /**
     * drive-physics.js takeAudioFrame: [grip×4, 3×(var, closing, scrape, x, y, z)] — temas konumu araç yerelinde.
     * Temas verisi okunur okunmaz temizlenir (3 ms'lik çarpma kare arasında kaybolmaz).
     * Aktif temas aynı karede sarsıntı tepmesini de kurar (road-audio.js
     * `ContactAudio.update` darbe eşiği `closing >= 2/3.6` m/s → 1.0,
     * altında kalan sürtme bordür kuralı → 0.15); `update_instruments` tüketir.
     */
    audio_frame(): Float32Array;
    /**
     * scene.js audioView(): FMOD dinleyicisi araba yerel uzayında + 200 ms'de bir rüzgâr/tekerlek tıkanıklığı.
     * Düzen: [pos(3), forward(3), up(3), occWind, occWheel, ...environment_flat(18)].
     */
    audio_spatial(now_ms: number): Float64Array;
    begin_traffic_model(id: string, mass: number, max_speed: number, dynamic: number, vertices: Float32Array | number[], indices: Float32Array | number[], vintage: boolean): number;
    /**
     * `loadR35Car` (JS) karşılığı: tüm malzeme/mesh/bağlantı çağrılarını yapar; görüntü ve tuval işleri için özet döner.
     */
    build_car(assets: CarAssets, parsed: CarParsed, skin_id?: string | null): CarBuild;
    /**
     * `loadR35Driver` karşılığı; JSON { joints, meshes } döner.
     */
    build_driver(assets: CarAssets, parsed: DriverParsed): string;
    /**
     * Build per-material bind groups for a remote skin (call after all
     * `upload_remote_skin_rgba` calls for that skin).
     */
    build_remote_skin(skin_id: string): void;
    /**
     * cabin-lighting.js: dört cam düğümünün (araç-kök uzayı) üçgen ağını ekle; cabin_build ile kurulur.
     */
    cabin_add_window(positions: Float64Array | number[], indices: Uint32Array | number[]): void;
    /**
     * createR35CabinLighting: 6 cam bileşeni bulunursa GPU kaynaklarını yazar (false = kabin aydınlatması yok).
     */
    cabin_build(): boolean;
    cabin_info(): string;
    camera_state(): Float32Array;
    car_matrix(): Float32Array;
    clear_car(): void;
    clear_controls(): void;
    configure_traffic(enabled: boolean, count: number, pace: number, aggression: number): void;
    control_event(code: string, down: boolean): void;
    /**
     * `internal_w/h`: iç render boyutu. Referans 1920x1080 (FIXED_RENDER_SIZE); daha büyüğü FSR'dan önce daha çok piksel çizer.
     */
    static create(canvas: HTMLCanvasElement, internal_w: number, internal_h: number, grid_meta: Int32Array | number[], grid_data: Float32Array | number[]): Promise<Engine>;
    cycle_camera(exterior: boolean): number;
    cycle_headlights(): number;
    /**
     * Hata ayıklama: çizilen trafik araçlarının yol yan eğimi (instance matrisinin sağ ekseninin y bileşeni).
     */
    debug_traffic_roll(): string;
    /**
     * On-demand traffic diagnostics for browser integration checks.
     */
    debug_traffic_state(): string;
    drop_collision_tile(tile: number): void;
    drop_map_texture(path: string, srgb: boolean): void;
    drop_render_tile(id: string): void;
    enable_script_neck(tracking: number, force: number): void;
    export_traffic_snapshot(): Float32Array;
    /**
     * [exposure, maximumExposure, staticMix, yebis, cbe, aeMax, screenAvg, hasScreen, cubeAvg, lo, hi, hasCube, ...]
     */
    exposure_debug(): Float32Array;
    /**
     * drive-physics.js setScriptFrame: CSP betiği kare süresini her kare ister.
     */
    gamepad_script_dt(dt: number): void;
    /**
     * Tüketici durumu (tanı): kapı + yüklenen pane sayısı. Piksel iddiası yok.
     */
    glass_consumer_status(): string;
    /**
     * Bağlı su/iz/final çerçevesi (tanı): `Renderer::glass_frame_status`
     * çıktısı — gölge başlığı + `bound` + `probeReady`. Piksel iddiası yok.
     */
    glass_frame_status(): string;
    /**
     * Cam girdi/kapı durumu (tanı, saf veri): gerçek pane çerçeveleri +
     * gerçek ıslaklık (`weather_fx[1]`) + gerçek pencere açıklığı ile
     * `glass_rain::pane_overlay_visible` kapısı her yuva için çalışır;
     * silecek açısı `glass_rain::wiper_angle` ile gerçek fazdan gelir.
     * Silecek dilim uçları `car_loader::WiperBlade` ile bağlıdır (gerçek
     * SUB1 bbox uçları + dinlenme mesh dünyası): animasyonlu uç
     * `wipers[side].delta(faz) * mesh_world * local` ile bulunur, ön pane
     * `glass_rain::project_blade_uv` ile izdüşer. Klip/pane eksikse
     * `bladesBound=false` raporlanır, park pozu gösterilir, uydurma dilim yok.
     * Önceki/şimdiki dilim geçmişi (`glass-water.js` `lastBlade` anlık
     * görüntüsü) sim kadansında tutulur: ilk bağda `previous = current`
     * (süpürme yok), klip yoksa dinlenme pozu izdüşer (hâlâ `old == cur`,
     * süpürme yok). Pane ataleti gerçek hız farkından gelir
     * (`glass-rain.js` `lastSpeed` izi + `lateralAcceleration`): ilk karede
     * boyuna ivme 0, geçersiz `dt`/hızda durum değişmez. Piksel iddiası yok.
     */
    glass_inputs_status(): string;
    /**
     * Proxy optik geçidi (tanı): kapı + indis + eksik girdiler. Piksel iddiası yok.
     */
    glass_optics_status(): string;
    glass_rain_pane_count(): number;
    /**
     * Bir panenin 128² kaplama maskesi (satır-öncelikli). Yoksa boş döner.
     */
    glass_rain_pane_mask(index: number): Float32Array;
    /**
     * Bir panenin `TANGENT.xy` geçişi (düz `[x0,y0,...]`).
     */
    glass_rain_pane_native_uv(index: number): Float32Array;
    /**
     * Bir panenin sınırlayıcı-kutu UV'si (`ids` sırasıyla, düz `[u0,v0,...]`).
     */
    glass_rain_pane_uv(index: number): Float32Array;
    /**
     * Altı pane özeti (tüketici: yağmur/GPU paketi). Sıra `glass-rain.js` ile aynı:
     * front, rear_sides bileşenleri, driver, passenger. Maske/UV hamlesi ayrı
     * erişimcilerde; bu JSON yalnız çerçeve + kaynak bilgisidir.
     */
    glass_rain_panes_json(): string;
    /**
     * Renderer tüketici çerçevesi (tanı/sözleşme, saf veri): `glass-water.js`
     * `GlassWater.update` yazım sırasının Rust karşılığı — 3 dilim + 3 eski
     * dilim (pane UV, parkta `-2`) ve 6 pane ataleti (pane düzlemi, ±25).
     * Aynı çerçeve her kadans adımında `step_windscreen` içinden tipli
     * arayüzle tampona yazılır (`Renderer::set_glass_water_frame` /
     * `set_glass_trace_blades` / `set_glass_final_blades`); kapı kapalı
     * olduğu için dispatch yok, tampon/gölge gerçektir. Piksel iddiası yok.
     */
    glass_water_frame_json(): string;
    gpu_profile(on: boolean): void;
    gpu_profile_json(): string;
    /**
     * Yoğunluk >0.001 olunca hacim gürültüsünün (smoke3D.r8) yüklenmesi gerekir.
     */
    ground_fog_wants_volume(): boolean;
    has_bc_compression(): boolean;
    /**
     * True once `build_remote_skin(skin_id)` has finished binding that
     * skin's material overrides (düz-boya yedeği dahil). Yükleme sürerken
     * false kalır; o aralıkta uzak araç düz boyayla çizilir.
     */
    has_remote_skin(skin_id: string): boolean;
    horn_pressed(): boolean;
    init_drive(): void;
    /**
     * [kapalılık(0..1), bakış görünürlüğü, araç yerel x, y, z] — world-environment.js roofTarget girdileri.
     * [kamera konumu xyz, bakış yönü xyz] (araç merkezli sahne koordinatı; Three kamerasının dünya konumu/yönü).
     * ground-fog.js: fast_lane.ai + manifest.anchor'dan billboard sis alanını kurar.
     */
    init_ground_fog(ai_bytes: Uint8Array | number[], ax: number, ay: number, az: number): number;
    instrument_text(index: number): string;
    invalidate_instruments(): void;
    /**
     * csp-lightning.js strike(direction, color): yön.y >= .4 ise çizilmez.
     */
    lightning_strike(dx: number, dy: number, dz: number, r: number, g: number, b: number): void;
    load_car_pack(bytes: Uint8Array | number[]): void;
    load_driver_rig(json: string): number;
    load_manifest(json: string, spawn_name?: string | null): string;
    load_traffic_roads(json: string, routes: string): string;
    map_ground_height(x: number, y: number, z: number): number;
    /**
     * Referanstaki CanvasTexture+LinearFilter okumaları (sayaç yazıları, Pioneer): mip ve anisotropi yok.
     */
    mark_car_display_texture(id: number): void;
    mark_car_local_skin_override(id: number): void;
    needs_recovery(dt: number, collision_ready: boolean): boolean;
    publish_collision_tiles(tiles: Uint32Array | number[]): void;
    /**
     * Tanı: bu karedeki çizilen rain3d damla sayısı.
     */
    rain3d_count(): number;
    read_frame(out: Float64Array): void;
    /**
     * Gamepad haptics girdisi (her kare, dokunmadan okunur):
     * [0] |hız| m/s, [1..5] tekerlek yükleri N, [5..9] süspansiyon yolu m,
     * [9..13] hub damper hızı m/s (+ kasis), [13..19] 3 temas kategorisi × (closing km/h, scrape m/s),
     * [19] gövde dikey ivmesi (g), [20] oyuncu↔trafik kapanma hızı km/h (backstop dahil),
     * [21] yan hız m/s, [22] dikey hız m/s, [23] ileri hız m/s (işaretli).
     */
    read_haptics(out: Float32Array): void;
    read_pose(out: Float64Array): void;
    reseed_traffic(): void;
    resize(width: number, height: number): void;
    roof_probe(): Float32Array;
    /**
     * Aracın sahne çerçevesindeki dünya matrisi (kolon-öncelikli 16 float); ses tıkanıklığı sondaları için.
     * acoustics.json içeriği (SFXSpace kutuları).
     */
    set_acoustic_zones(json: string): void;
    /**
     * vehicle.js `clutchAssist` karşılığı (web/main.js sahibine API).
     */
    set_auto_clutch(on: boolean): void;
    set_cabin_debug(v: number): void;
    /**
     * Geçici tanı: 1 ise kabin lamba ızgarası baypas edilir (shader geri-dönüş yolu).
     */
    set_cabin_grid_bypass(v: number): void;
    set_camera_mode(mode: number): void;
    set_camera_settings(fov: number, ox: number, oy: number, oz: number, pitch_deg: number, neck_on: boolean): void;
    set_camera_yaw(yaw_deg: number): void;
    /**
     * scene.js carLightMesh durumu; `data` yalnız doku değişince (64×64×4 float). visible = hazır && yağmur > .02.
     */
    set_car_lightmap(visible: boolean, yaw: number, data?: Float32Array | number[] | null): void;
    set_cloud_noise_dds(bytes: Uint8Array | number[]): void;
    set_clouds_v2(count: number, uniforms: Float32Array | number[], instances: Float32Array | number[]): void;
    set_clouds_v2_assets(atlas: Uint8Array | number[], aw: number, ah: number, noise: Uint8Array | number[], nw: number, nh: number, nd: number): void;
    set_collision_flags(player_collision: boolean, traffic_collision: boolean): void;
    /**
     * `?dark=` yerel deneyi: gece gösterge kümesi görünümü (ibre parıltısı, beyaz LCD, kadran sızması). Bkz. Renderer::set_dark.
     */
    set_dark(on: boolean, fill: number, k: Float32Array | number[]): void;
    set_draw_mask(mask: number): void;
    set_exposure_debug(on: boolean): void;
    set_exposure_env(ambient: number, up_visibility: number): void;
    /**
     * world-environment.js: HemisphereLight/Moonlight/Sunlight, her biri renk × şiddet (doğrusal RGB).
     */
    set_fog(r: number, g: number, b: number, density: number): void;
    /**
     * Gerçek damla detayı (`/presets/csp/drops-detail.png` RGBA; `glass-refraction.js`
     * `NoColorSpace` karşılığı). Boyut tutmazsa `Err` (yer tutucu korunur).
     */
    set_glass_drop_detail(w: number, h: number, rgba: Uint8Array | number[]): void;
    set_ground_fog_volume(data: Uint8Array | number[]): void;
    /**
     * kinds: ground-fog.js `[pure.id, sourceProfile.id, name, weather]` adayları (virgülle).
     */
    set_ground_fog_weather(is_pure: boolean, kinds: string, humidity: number, mist: number, wind: number, r: number, g: number, b: number): void;
    set_hazards(on: boolean): void;
    set_headlight_anchors(lx: number, ly: number, lz: number, rx: number, ry: number, rz: number): void;
    set_headlight_mode(mode: number): void;
    /**
     * Sağ tık / sağ çubukla etrafa bakma (radyan; referans `look`/`lookPitch`, pozitif yaw = sola).
     */
    set_look(yaw: number, pitch: number): void;
    set_mirror_bounds(idx: number, x0: number, y0: number, z0: number, x1: number, y1: number, z1: number): void;
    set_mirror_geometry(idx: number, cx: number, cy: number, cz: number, nx: number, ny: number, nz: number): void;
    set_mp_traffic_mode(mode: number): void;
    set_neck_road(distance: number, forward: number, side: number, x: number, y: number, z: number): void;
    set_needle_axis(kind: number, x: number, y: number, z: number): void;
    set_needle_pivot(kind: number, x: number, y: number, z: number): void;
    /**
     * Deneysel `?opt=` maskesi -> `Renderer::set_opt_mask` -> `FrameUniform.dbg.y`.
     * `0` iken varsayılan render davranışı değişmez.
     */
    set_opt_mask(mask: number): void;
    set_paddle_clip(direction: number, json: string): void;
    set_pioneer_music_active(active: boolean): void;
    /**
     * Ölçüm anahtarı: FXAA ve FSR geçişlerini ayrı ayrı kapatır.
     */
    set_post_debug(fxaa: boolean, fsr: boolean): void;
    set_post_profile(values: Float32Array | number[]): void;
    /**
     * world-environment.js `rainStrength` (ham yağış, rain3d girdisi) ve csp-rain.js rainVelocity (rüzgâr).
     */
    set_rain3d_input(rain: number, vx: number, vz: number): void;
    /**
     * rain-haze.js ayarları: [yoğunluk, mesafe katsayısı, rüzgâr x, y, z].
     */
    set_rain_haze(intensity: number, distance: number, wind_x: number, wind_y: number, wind_z: number): void;
    set_rain_haze_noise(bytes: Uint8Array | number[]): void;
    /**
     * Assign an exact skin to a remote player (`peer_id` = chunk[13] as u32).
     * Empty `skin_id` clears back to the default shared textures.
     */
    set_remote_player_skin(peer_id: number, skin_id: string): void;
    /**
     * Multiplayer remote players: 14 floats per player
     * `[x, y, z, yaw, speed, brake, steer, pitch, roll, r, g, b, flags_f32, peer_id_f32]`
     * where `flags = flags_f32 as u32`: `headlight_mode = flags & 3` (0=off,1=low,2=high),
     * `reverse = flags & 4 != 0`, `sig_left = flags & 8 != 0`, `sig_right = flags & 16 != 0`,
     * `hazards = flags & 32 != 0`.
     */
    set_remote_players(data: Float32Array | number[]): void;
    /**
     * road-water.js update(dt, {wet, water}): yol su deposu ve saati.
     */
    set_road_water(wet: number, water: number, dt: number): void;
    set_signal(dir: number): void;
    /**
     * signal: -1 sol, 0 kapalı, 1 sağ.
     */
    set_signals(signal: number, hazards: boolean): void;
    set_sky_clouds(values: Float32Array | number[]): void;
    /**
     * starBrightness ve nebulaAmount (world-environment.js her kare).
     */
    set_sky_stars(star_brightness: number, nebula_amount: number): void;
    /**
     * scene.js starMap/nebulaMap: ham RGBA (flipY=false).
     */
    set_sky_textures(sw: number, sh: number, stars: Uint8Array | number[], nw: number, nh: number, nebula: Uint8Array | number[], mw: number, mh: number, moon: Uint8Array | number[]): void;
    /**
     * Tanı: lastik dumanını zorla (1 = tam patinaj); 0 = referans formülü.
     */
    set_smoke_debug(strength: number): void;
    /**
     * Geliştirme/test: başlangıcı haritada herhangi bir noktaya taşır (init_drive'dan önce çağrılmalı).
     */
    set_spawn_override(x: number, y: number, z: number, heading: number): void;
    /**
     * rainWeatherState.rain (etkin yağmur) ve weather.water — rain-splashes.js update girdisi.
     */
    set_splash_weather(rain: number, water: number): void;
    /**
     * STEER_HR düğümünün yerel Z ekseni (araç uzayında); referans bu eksen etrafında döndürür.
     */
    set_steer_axis(x: number, y: number, z: number): void;
    set_steer_pivot(x: number, y: number, z: number): void;
    set_time_of_day(minute: number, daylight: number, moon_visibility: number, sun: Float32Array | number[], moon: Float32Array | number[], top: Float32Array | number[], bottom: Float32Array | number[], pollution: Float32Array | number[], sun_color: Float32Array | number[], sun_visibility: number): void;
    set_traffic_closed_lanes(ids: Uint32Array | number[]): void;
    set_traffic_guest_state(data: Float32Array | number[]): void;
    /**
     * Fleet palettes in linear RGB (traffic-fleet.js modelColor).
     */
    set_traffic_palettes(modern: Float32Array | number[], vintage: Float32Array | number[]): void;
    /**
     * vehicle.js `transmission` karşılığı (web/main.js sahibine API):
     * otomatik vites çekirdek `auto_shifter` yardımını açar/kapatır.
     */
    set_transmission_auto(auto: boolean): void;
    set_tyre_compound(index: number): boolean;
    set_weather_fx(rain: number, wet: number, water: number, wiper_phase: number): void;
    /**
     * world-environment.js: weatherParticles.update girdileri (snow, snowSize, ash, ashSize, rüzgâr x/z, rüzgâr m/s, açıkhava, performance.now, sis yoğunluğu).
     */
    set_weather_particles(snow: number, snow_size: number, ash: number, ash_size: number, wind_x: number, wind_z: number, wind_mps: number, outdoor: number, now_ms: number, fog_density: number): void;
    /**
     * car-model.js wheels: düğümün ata ve dinlenme dünya matrisleri (hub matrisi düğümün yerel konum/dönüşünü değiştirir).
     */
    set_wheel_node(idx: number, parent: Float32Array | number[], world: Float32Array | number[]): void;
    /**
     * Gerçek pencere açıklığı (`car-model.js` `windows.{driver,passenger}` karşılığı,
     * `windowTarget/travel` integrasyonu host tarafında; burada yalnız durum tutulur).
     * `side`: 0 = driver, 1 = passenger. Aralık dışı yuva yok sayılır.
     * İlk değer `0` (kapalı, referans ilk değeriyle aynı); uydurma açılma yok.
     */
    set_window_open(side: number, value: number): void;
    /**
     * Cam boncuk siminin kare yağmur beslemesi: `WorldEnv::apply_frame`
     * gerçek `RainOut::{local_rain, rain_exposure}` değerlerini yazar.
     * Beslenene kadar yağmur 0'dır (emisyon yok, uydurma girdi yok).
     */
    set_windscreen_weather(rain: number, exposure: number): void;
    set_wiper_clip(side: number, json: string): void;
    set_world_lights(hemi_sky: Float32Array | number[], hemi_ground: Float32Array | number[], moon_rgb: Float32Array | number[], sun_rgb: Float32Array | number[]): void;
    spawn_traffic(count: number): void;
    step_frame(dt: number, playing: boolean, collision_ready: boolean, pad: boolean, handbrake: boolean, shift: number, throttle: number, brake: number, steer: number, steering_speed: number, steering_filter: number, speed_sensitivity: number): void;
    take_traffic_hits(): Float32Array;
    telemetry_json(): string;
    tick(dt: number, input_mask: number, gear_pulse: number): void;
    tick_controls(dt: number, pad_shift: number): void;
    tick_gamepad(dt: number, input_mask: number, gear_pulse: number, steer: number, throttle: number, brake: number, steering_speed: number, steering_filter: number, speed_sensitivity: number): void;
    tick_pad_controls(dt: number, handbrake: boolean, shift: number, throttle: number, brake: number, steer: number, steering_speed: number, steering_filter: number, speed_sensitivity: number): void;
    /**
     * AC detay dokusu: lineer-formatla yüklenir (sRGB base'den ayrı), tekrar-sarmalı örneklenir.
     */
    traffic_add_detail_texture(vehicle: TrafficVehicle, image_index: number, w: number, h: number, mips: number, bc7: boolean, data: Uint8Array | number[]): void;
    traffic_add_texture(vehicle: TrafficVehicle, image_index: number, w: number, h: number, mips: number, bc7: boolean, data: Uint8Array | number[]): void;
    traffic_apply_palettes(fleet: TrafficFleet): void;
    /**
     * Yol ve dönüş verisini yükler; JSON { lanes } döner.
     */
    traffic_apply_roads(fleet: TrafficFleet): string;
    traffic_begin(vehicle: TrafficVehicle): void;
    traffic_finish(vehicle: TrafficVehicle): void;
    /**
     * WebGPU timestamp-query ile geçiş başına GPU ms (kapalıyken maliyet yok). `gpu_profile_json`: {supported, frames, passes:[[ad, ortalama, son, adet]]}.
     * [ana görünümde trafik üçgenleri, trafik draw call'ları]
     */
    traffic_stats(): Float64Array;
    tyre_indices(): Float32Array;
    update_instruments(dt: number, now: number): number;
    update_look(dt: number, mouse: boolean, x: number, y: number): void;
    update_wipers(dt: number, mode: number, rain: number, wet: number, water: number): number;
    upload_car_base_rgba_linear(id: number, width: number, height: number, rgba: Uint8Array | number[]): void;
    upload_car_base_rgba_texture(id: number, width: number, height: number, rgba: Uint8Array | number[]): void;
    upload_car_rgba_linear(id: number, width: number, height: number, rgba: Uint8Array | number[]): void;
    upload_car_rgba_texture(id: number, width: number, height: number, rgba: Uint8Array | number[]): void;
    upload_dds_linear(path: string, bytes: Uint8Array | number[]): void;
    upload_dds_texture(path: string, bytes: Uint8Array | number[]): void;
    /**
     * GPU pane tablosunu gerçek çerçevelerden kurar (tüketici kancası).
     * Sıra `PANE_NAMES` yuvasıdır; kaynakta olmayan yuva etkisiz yazılır
     * (uydurma rect yok). Kapı kapalı (`GLASS_WATER_LIVE = false`) iken
     * yalnız tampon güncellenir, çizim/dispatch tetiklenmez. Döner: etkin
     * giriş sayısı.
     *
     * Aynı çağrı gerçek proxy optik çorbasını da yükler
     * (`car_loader::GlassRainPane::proxy_*` → `upload_glass_proxy`;
     * `glass-refraction.js` `createEntries` karşılığı). Proxy boşsa optik
     * çizim yok demektir (kapı gerekçesi).
     */
    upload_glass_panes(): number;
    upload_map_rgba(path: string, width: number, height: number, rgba: Uint8Array | number[], srgb: boolean): void;
    /**
     * Exact remote R35 exterior skin textures (`AOBODY3`, `spoilAO`,
     * `Plate_D`, `caliper_detail`, `metal_detail_rim`, etc.).
     * `linear = true` uploads as Unorm, else sRGB (mipmapped like car textures).
     */
    upload_remote_skin_rgba(skin_id: string, tex_id: number, w: number, h: number, data: Uint8Array | number[], linear: boolean): void;
    /**
     * Boncuk simi durumu (tanı): canlı boncuk + sayaçlar + besleme. Kapı
     * (`GLASS_WATER_LIVE`) kapalı kalır; piksel iddiası yok.
     */
    windscreen_status(): string;
    /**
     * Gerçek `wiperDirt` çıktısı (256 kir texeli, tanı/doğrulama için).
     */
    windscreen_wiper_dirt(): Float32Array;
    /**
     * Silecek lastik uçları (üretim verisi, tanı): her dilimde bağ
     * pozundaki lokal/araç uzayı uçlar + eksen + kaynak/pane.
     */
    wiper_blades_json(): string;
    /**
     * Fizik çekirdeği ışın sorgusu (map.physics.core.track_ray_distance): isabet yoksa sonsuz.
     */
    world_ray(ox: number, oy: number, oz: number, dx: number, dy: number, dz: number, length: number): number;
    zoom_exterior(delta: number): void;
}

export class GamepadControls {
    free(): void;
    [Symbol.dispose](): void;
    constructor();
    /**
     * `null` (devre dışı/yok) veya main.js'in beklediği alanlarla nesne.
     */
    poll(enabled: boolean, steering_deadzone: number): any;
    suspend(): void;
}

export class MapStream {
    private constructor();
    free(): void;
    [Symbol.dispose](): void;
    collision_busy(): boolean;
    collision_ready(x: number, z: number): boolean;
    /**
     * `base`: "/maps/srp-093/". Manifesti kendisi indirir (tarayıcı önbelleği JS okumasıyla paylaşılır).
     */
    static create(base: string): Promise<MapStream>;
    last_error(): string;
    /**
     * Spawn çevresini bekleyen ön yükleme: çarpışma yayımlanır, 450 m içindeki render karoları yüklenir.
     */
    prepare_begin(x: number, z: number): void;
    prepare_cancel(): void;
    /**
     * 0 = sürüyor, 1 = bitti, 2 = hata (`last_error`).
     */
    prepare_status(): number;
    /**
     * shutoko-map.js `buildTunnelPortals` girdisi: `acoustics.json` içeriği.
     * `set_acoustic_zones_json` ile beslenir; boşken `isOccluded` fail-open (false) — JS ile aynı.
     */
    set_acoustic_zones_json(json: string): string;
    stats_json(): string;
    /**
     * Her kare çağrılır: biten indirmeleri motora yükler, canlı akışı (`stream`) ve ön yüklemeyi yürütür.
     * `stream = false` ise (başlangıç noktası hazırlanırken) yalnız ön yükleme ve yüklemeler ilerler.
     */
    update(engine: Engine, x: number, z: number, heading: number, speed: number, stream: boolean): void;
}

export class TrafficFleet {
    private constructor();
    free(): void;
    [Symbol.dispose](): void;
    /**
     * `with_fleet = false`: yalnız yol ve dönüş verisi (spawn değişiminde).
     */
    static fetch(profile: string, with_fleet: boolean): Promise<TrafficFleet>;
    load_vehicle(index: number): Promise<TrafficVehicle>;
    /**
     * Yüklenecek araçların (engelli olmayan, `near` modeli olan) fleet.json dizinleri.
     */
    vehicle_indices(): Uint32Array;
}

export class TrafficVehicle {
    private constructor();
    free(): void;
    [Symbol.dispose](): void;
    id(): string;
    image_bytes(k: number): Uint8Array;
    images_json(): string;
}

export class WorldEnv {
    free(): void;
    [Symbol.dispose](): void;
    apply_frame(engine: Engine, dt: number, mode: number, now_ms: number, moon_r: number, moon_g: number, moon_b: number, boost_x: number, boost_y: number, boost_z: number, offset_x: number, offset_y: number, horizon: number): number;
    cloud_uniforms(): Float32Array;
    /**
     * Hava: bilinmeyen/ana isim için dayCycle'dan bağımsız başlangıç (test/hata ayıklama).
     */
    cycle_at(minutes: number): string;
    day_cycle(): string;
    frame_json(): string;
    /**
     * init: {star, pollutionTint:[r,g,b], moonMie:[r,g,b], ambientIntensity, ambientColor:[r,g,b], baseCloudTint:[r,g,b]}
     */
    constructor(init_json: string);
    /**
     * browserWeatherData (pure-apps weatherProfile + parçacık ayarları)
     */
    set_browser(json_str: string): void;
    /**
     * browserDynamics: `{...PURE_DYNAMICS_DEFAULTS, ...settings}`
     */
    set_dynamics(json_str: string): void;
    /**
     * browserOverrides (eksik alan → referansın `?? 1` / `!== false` varsayılanı)
     */
    set_overrides(json_str: string): void;
    /**
     * setTimeOfDay → dayCycle (JSON)
     */
    set_time_of_day(minutes: number): string;
    /**
     * setWeather(name, overrides). Bilinmeyen isimde false döner (hedef değişmez).
     */
    set_weather(name: string, overrides_json: string): boolean;
    /**
     * Kare güncellemesi. `input` düzeni:
     * [dt, time, interior, mapPresent, posPresent, x, y, z, speed, eyeX, eyeY, eyeZ, lookX, lookY, lookZ, routeTunnel, coreRay, renderRay]
     * `probe(kind, a0..a6)`: kind 0 = track_ray_distance (mesafe veya Infinity), 1 = renderRayBlocked (bool), 2 = akustik bölge (a0..a2 = konum → sayı).
     */
    update(input: Float64Array | number[], probe: Function): string;
    /**
     * main.js CarLightmap bloğu: hava/ışık değerleri Rust çerçevesinden okunur, doku doğrudan renderer'a yazılır.
     */
    update_car_lightmap(engine: Engine, dt: number, yaw: number): void;
    /**
     * `RustPureCloudsV2.update` + `apply_clouds`: PureCloudField simülasyonu ve 32 float'lık instance verisi Rust
     * belleğinde kalır; renderer'a doğrudan bu bellekten yazılır (JS'e instanceData geçmez).
     * `eye_*` kamera dünya konumu, `pos_*` native araç konumu (yoksa 0).
     */
    update_clouds(engine: Engine, dt: number, eye_x: number, eye_y: number, eye_z: number, pos_x: number, pos_z: number): void;
    update_live(input: Float64Array | number[], probe: Function, output: Float64Array): boolean;
    weather_names(): string[];
}

export function car_display_specs(): string;

export function cpu_frame_summary(): Float64Array;

export function frame_history(): Float64Array;

export function set_frame_limit(limit: number): void;

export function start_loop(callback: Function, now: number, limit: number): void;

export function stop_loop(): void;

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly track_ray_height: (a: number, b: number, c: number, d: number) => number;
    readonly track_drop_tile: (a: number) => void;
    readonly drive_init: (a: number) => number;
    readonly drive_config: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number) => void;
    readonly bridge_error_ptr: () => number;
    readonly bridge_error_len: () => number;
    readonly drive_traffic_impacts_ptr: () => number;
    readonly drive_traffic_impacts_clear: () => void;
    readonly track_ray_distance: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => number;
    readonly drive_step_gamepad: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number) => void;
    readonly drive_state_len: () => number;
    readonly drive_state_ptr: () => number;
    readonly drive_audio_frame_ptr: () => number;
    readonly drive_audio_clear_contacts: () => void;
    readonly drive_condition: (a: number) => number;
    readonly drive_car_pack_buffer: (a: number) => number;
    readonly drive_car_pack_apply: (a: number) => number;
    readonly track_spawn: (a: number, b: number, c: number) => void;
    readonly drive_gamepad_script_dt: (a: number) => void;
    readonly drive_traffic_disable: (a: number) => void;
    readonly drive_gamepad_race_tuning: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number, k: number) => void;
    readonly drive_step: (a: number, b: number) => void;
    readonly drive_engine_throttle: () => number;
    readonly drive_remote_register: (a: number) => number;
    readonly drive_traffic_pose: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => void;
    readonly drive_traffic_velocity: (a: number, b: number, c: number, d: number) => void;
    readonly drive_traffic_buffer: (a: number) => number;
    readonly drive_traffic_register: (a: number, b: number) => number;
    readonly track_buffer: (a: number) => number;
    readonly track_tile_mesh: (a: number, b: number, c: number, d: number) => number;
    readonly track_begin: () => void;
    readonly track_use_tile: (a: number) => number;
    readonly track_end: () => void;
    readonly __wbg_carassets_free: (a: number, b: number) => void;
    readonly __wbg_carbuild_free: (a: number, b: number) => void;
    readonly __wbg_carparsed_free: (a: number, b: number) => void;
    readonly __wbg_driverparsed_free: (a: number, b: number) => void;
    readonly __wbg_engine_free: (a: number, b: number) => void;
    readonly __wbg_gamepadcontrols_free: (a: number, b: number) => void;
    readonly __wbg_mapstream_free: (a: number, b: number) => void;
    readonly __wbg_trafficfleet_free: (a: number, b: number) => void;
    readonly __wbg_trafficvehicle_free: (a: number, b: number) => void;
    readonly __wbg_worldenv_free: (a: number, b: number) => void;
    readonly car_display_specs: () => [number, number];
    readonly carassets_fetch: (a: number, b: number) => any;
    readonly carassets_parse: (a: number) => [number, number, number];
    readonly carassets_parse_driver: (a: number) => [number, number, number];
    readonly carassets_skin_overrides: (a: number, b: number, c: number) => [number, number];
    readonly carbuild_meta_json: (a: number) => [number, number];
    readonly carparsed_image_bytes: (a: number, b: number) => [number, number];
    readonly carparsed_images_json: (a: number) => [number, number];
    readonly cpu_frame_summary: () => [number, number];
    readonly driverparsed_image_bytes: (a: number, b: number) => [number, number];
    readonly driverparsed_images_json: (a: number) => [number, number];
    readonly engine_acoustic_environment: (a: number, b: number, c: number, d: number) => [number, number];
    readonly engine_add_car_material: (a: number, b: number, c: number) => [number, number];
    readonly engine_add_car_mesh: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number) => void;
    readonly engine_add_collision_group: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => [number, number];
    readonly engine_add_driver_mesh: (a: number, b: number, c: number, d: number, e: number, f: number) => void;
    readonly engine_add_render_tile: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number, k: number) => [number, number];
    readonly engine_add_traffic_batch: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number, k: number, l: number, m: number, n: number, o: number, p: number, q: number, r: number) => void;
    readonly engine_add_traffic_detail_texture: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number) => number;
    readonly engine_add_traffic_texture: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number) => number;
    readonly engine_add_wheel_halo: (a: number, b: number, c: number, d: number, e: number) => void;
    readonly engine_apply_gamepad_race_tuning: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number) => void;
    readonly engine_apply_remote_traffic_hit: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number) => void;
    readonly engine_audio_frame: (a: number) => [number, number];
    readonly engine_audio_spatial: (a: number, b: number) => [number, number];
    readonly engine_begin_traffic_model: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number, k: number) => number;
    readonly engine_build_car: (a: number, b: number, c: number, d: number, e: number) => [number, number, number];
    readonly engine_build_driver: (a: number, b: number, c: number) => [number, number, number, number];
    readonly engine_build_remote_skin: (a: number, b: number, c: number) => void;
    readonly engine_cabin_add_window: (a: number, b: number, c: number, d: number, e: number) => void;
    readonly engine_cabin_build: (a: number) => number;
    readonly engine_cabin_info: (a: number) => [number, number];
    readonly engine_camera_state: (a: number) => [number, number];
    readonly engine_car_matrix: (a: number) => [number, number];
    readonly engine_clear_car: (a: number) => void;
    readonly engine_clear_controls: (a: number) => void;
    readonly engine_configure_traffic: (a: number, b: number, c: number, d: number, e: number) => void;
    readonly engine_control_event: (a: number, b: number, c: number, d: number) => void;
    readonly engine_create: (a: any, b: number, c: number, d: number, e: number, f: number, g: number) => any;
    readonly engine_cycle_camera: (a: number, b: number) => number;
    readonly engine_cycle_headlights: (a: number) => number;
    readonly engine_debug_traffic_roll: (a: number) => [number, number];
    readonly engine_debug_traffic_state: (a: number) => [number, number];
    readonly engine_drop_collision_tile: (a: number, b: number) => void;
    readonly engine_drop_map_texture: (a: number, b: number, c: number, d: number) => void;
    readonly engine_drop_render_tile: (a: number, b: number, c: number) => void;
    readonly engine_enable_script_neck: (a: number, b: number, c: number) => void;
    readonly engine_export_traffic_snapshot: (a: number) => [number, number];
    readonly engine_exposure_debug: (a: number) => [number, number];
    readonly engine_gamepad_script_dt: (a: number, b: number) => void;
    readonly engine_glass_consumer_status: (a: number) => [number, number];
    readonly engine_glass_frame_status: (a: number) => [number, number];
    readonly engine_glass_inputs_status: (a: number) => [number, number];
    readonly engine_glass_optics_status: (a: number) => [number, number];
    readonly engine_glass_rain_pane_count: (a: number) => number;
    readonly engine_glass_rain_pane_mask: (a: number, b: number) => [number, number];
    readonly engine_glass_rain_pane_native_uv: (a: number, b: number) => [number, number];
    readonly engine_glass_rain_pane_uv: (a: number, b: number) => [number, number];
    readonly engine_glass_rain_panes_json: (a: number) => [number, number];
    readonly engine_glass_water_frame_json: (a: number) => [number, number];
    readonly engine_gpu_profile: (a: number, b: number) => void;
    readonly engine_gpu_profile_json: (a: number) => [number, number];
    readonly engine_ground_fog_wants_volume: (a: number) => number;
    readonly engine_has_bc_compression: (a: number) => number;
    readonly engine_has_remote_skin: (a: number, b: number, c: number) => number;
    readonly engine_horn_pressed: (a: number) => number;
    readonly engine_init_drive: (a: number) => [number, number];
    readonly engine_init_ground_fog: (a: number, b: number, c: number, d: number, e: number, f: number) => number;
    readonly engine_instrument_text: (a: number, b: number) => [number, number];
    readonly engine_invalidate_instruments: (a: number) => void;
    readonly engine_lightning_strike: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => void;
    readonly engine_load_car_pack: (a: number, b: number, c: number) => [number, number];
    readonly engine_load_driver_rig: (a: number, b: number, c: number) => [number, number, number];
    readonly engine_load_manifest: (a: number, b: number, c: number, d: number, e: number) => [number, number, number, number];
    readonly engine_load_traffic_roads: (a: number, b: number, c: number, d: number, e: number) => [number, number, number, number];
    readonly engine_map_ground_height: (a: number, b: number, c: number, d: number) => number;
    readonly engine_mark_car_display_texture: (a: number, b: number) => void;
    readonly engine_mark_car_local_skin_override: (a: number, b: number) => void;
    readonly engine_needs_recovery: (a: number, b: number, c: number) => number;
    readonly engine_publish_collision_tiles: (a: number, b: number, c: number) => [number, number];
    readonly engine_rain3d_count: (a: number) => number;
    readonly engine_read_frame: (a: number, b: any) => void;
    readonly engine_read_haptics: (a: number, b: any) => void;
    readonly engine_read_pose: (a: number, b: any) => void;
    readonly engine_reseed_traffic: (a: number) => void;
    readonly engine_resize: (a: number, b: number, c: number) => void;
    readonly engine_roof_probe: (a: number) => [number, number];
    readonly engine_set_acoustic_zones: (a: number, b: number, c: number) => void;
    readonly engine_set_auto_clutch: (a: number, b: number) => void;
    readonly engine_set_cabin_debug: (a: number, b: number) => void;
    readonly engine_set_cabin_grid_bypass: (a: number, b: number) => void;
    readonly engine_set_camera_mode: (a: number, b: number) => void;
    readonly engine_set_camera_settings: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => void;
    readonly engine_set_camera_yaw: (a: number, b: number) => void;
    readonly engine_set_car_lightmap: (a: number, b: number, c: number, d: number, e: number) => void;
    readonly engine_set_cloud_noise_dds: (a: number, b: number, c: number) => [number, number];
    readonly engine_set_clouds_v2: (a: number, b: number, c: number, d: number, e: number, f: number) => void;
    readonly engine_set_clouds_v2_assets: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number) => [number, number];
    readonly engine_set_collision_flags: (a: number, b: number, c: number) => void;
    readonly engine_set_dark: (a: number, b: number, c: number, d: number, e: number) => void;
    readonly engine_set_draw_mask: (a: number, b: number) => void;
    readonly engine_set_exposure_debug: (a: number, b: number) => void;
    readonly engine_set_exposure_env: (a: number, b: number, c: number) => void;
    readonly engine_set_fog: (a: number, b: number, c: number, d: number, e: number) => void;
    readonly engine_set_glass_drop_detail: (a: number, b: number, c: number, d: number, e: number) => [number, number];
    readonly engine_set_ground_fog_volume: (a: number, b: number, c: number) => void;
    readonly engine_set_ground_fog_weather: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number) => void;
    readonly engine_set_hazards: (a: number, b: number) => void;
    readonly engine_set_headlight_anchors: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => void;
    readonly engine_set_headlight_mode: (a: number, b: number) => void;
    readonly engine_set_look: (a: number, b: number, c: number) => void;
    readonly engine_set_mirror_bounds: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number) => void;
    readonly engine_set_mirror_geometry: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number) => void;
    readonly engine_set_mp_traffic_mode: (a: number, b: number) => void;
    readonly engine_set_neck_road: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => void;
    readonly engine_set_needle_axis: (a: number, b: number, c: number, d: number, e: number) => void;
    readonly engine_set_needle_pivot: (a: number, b: number, c: number, d: number, e: number) => void;
    readonly engine_set_opt_mask: (a: number, b: number) => void;
    readonly engine_set_paddle_clip: (a: number, b: number, c: number, d: number) => [number, number];
    readonly engine_set_pioneer_music_active: (a: number, b: number) => void;
    readonly engine_set_post_debug: (a: number, b: number, c: number) => void;
    readonly engine_set_post_profile: (a: number, b: number, c: number) => void;
    readonly engine_set_rain3d_input: (a: number, b: number, c: number, d: number) => void;
    readonly engine_set_rain_haze: (a: number, b: number, c: number, d: number, e: number, f: number) => void;
    readonly engine_set_rain_haze_noise: (a: number, b: number, c: number) => void;
    readonly engine_set_remote_player_skin: (a: number, b: number, c: number, d: number) => void;
    readonly engine_set_remote_players: (a: number, b: number, c: number) => void;
    readonly engine_set_road_water: (a: number, b: number, c: number, d: number) => void;
    readonly engine_set_signal: (a: number, b: number) => void;
    readonly engine_set_signals: (a: number, b: number, c: number) => void;
    readonly engine_set_sky_clouds: (a: number, b: number, c: number) => void;
    readonly engine_set_sky_stars: (a: number, b: number, c: number) => void;
    readonly engine_set_sky_textures: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number, k: number, l: number, m: number) => void;
    readonly engine_set_smoke_debug: (a: number, b: number) => void;
    readonly engine_set_spawn_override: (a: number, b: number, c: number, d: number, e: number) => void;
    readonly engine_set_splash_weather: (a: number, b: number, c: number) => void;
    readonly engine_set_steer_axis: (a: number, b: number, c: number, d: number) => void;
    readonly engine_set_steer_pivot: (a: number, b: number, c: number, d: number) => void;
    readonly engine_set_time_of_day: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number, k: number, l: number, m: number, n: number, o: number, p: number, q: number) => [number, number];
    readonly engine_set_traffic_closed_lanes: (a: number, b: number, c: number) => void;
    readonly engine_set_traffic_guest_state: (a: number, b: number, c: number) => void;
    readonly engine_set_traffic_palettes: (a: number, b: number, c: number, d: number, e: number) => void;
    readonly engine_set_transmission_auto: (a: number, b: number) => void;
    readonly engine_set_tyre_compound: (a: number, b: number) => number;
    readonly engine_set_weather_fx: (a: number, b: number, c: number, d: number, e: number) => void;
    readonly engine_set_weather_particles: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number, k: number) => void;
    readonly engine_set_wheel_node: (a: number, b: number, c: number, d: number, e: number, f: number) => void;
    readonly engine_set_window_open: (a: number, b: number, c: number) => void;
    readonly engine_set_windscreen_weather: (a: number, b: number, c: number) => void;
    readonly engine_set_wiper_clip: (a: number, b: number, c: number, d: number) => [number, number];
    readonly engine_set_world_lights: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number) => [number, number];
    readonly engine_spawn_traffic: (a: number, b: number) => void;
    readonly engine_step_frame: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number, k: number, l: number, m: number) => [number, number];
    readonly engine_take_traffic_hits: (a: number) => [number, number];
    readonly engine_telemetry_json: (a: number) => [number, number];
    readonly engine_tick: (a: number, b: number, c: number, d: number) => [number, number];
    readonly engine_tick_controls: (a: number, b: number, c: number) => [number, number];
    readonly engine_tick_gamepad: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number) => [number, number];
    readonly engine_tick_pad_controls: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number) => [number, number];
    readonly engine_traffic_add_detail_texture: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number) => void;
    readonly engine_traffic_add_texture: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number) => void;
    readonly engine_traffic_apply_palettes: (a: number, b: number) => void;
    readonly engine_traffic_apply_roads: (a: number, b: number) => [number, number, number, number];
    readonly engine_traffic_begin: (a: number, b: number) => void;
    readonly engine_traffic_finish: (a: number, b: number) => void;
    readonly engine_traffic_stats: (a: number) => [number, number];
    readonly engine_tyre_indices: (a: number) => [number, number];
    readonly engine_update_instruments: (a: number, b: number, c: number) => number;
    readonly engine_update_look: (a: number, b: number, c: number, d: number, e: number) => void;
    readonly engine_update_wipers: (a: number, b: number, c: number, d: number, e: number, f: number) => number;
    readonly engine_upload_car_base_rgba_linear: (a: number, b: number, c: number, d: number, e: number, f: number) => void;
    readonly engine_upload_car_base_rgba_texture: (a: number, b: number, c: number, d: number, e: number, f: number) => void;
    readonly engine_upload_car_rgba_linear: (a: number, b: number, c: number, d: number, e: number, f: number) => void;
    readonly engine_upload_car_rgba_texture: (a: number, b: number, c: number, d: number, e: number, f: number) => void;
    readonly engine_upload_dds_linear: (a: number, b: number, c: number, d: number, e: number) => [number, number];
    readonly engine_upload_dds_texture: (a: number, b: number, c: number, d: number, e: number) => [number, number];
    readonly engine_upload_glass_panes: (a: number) => number;
    readonly engine_upload_map_rgba: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number) => void;
    readonly engine_upload_remote_skin_rgba: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number) => void;
    readonly engine_windscreen_status: (a: number) => [number, number];
    readonly engine_windscreen_wiper_dirt: (a: number) => [number, number];
    readonly engine_wiper_blades_json: (a: number) => [number, number];
    readonly engine_world_ray: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number) => number;
    readonly engine_zoom_exterior: (a: number, b: number) => void;
    readonly frame_history: () => [number, number];
    readonly gamepadcontrols_new: () => number;
    readonly gamepadcontrols_poll: (a: number, b: number, c: number) => any;
    readonly gamepadcontrols_suspend: (a: number) => void;
    readonly mapstream_collision_busy: (a: number) => number;
    readonly mapstream_collision_ready: (a: number, b: number, c: number) => number;
    readonly mapstream_create: (a: number, b: number) => any;
    readonly mapstream_last_error: (a: number) => [number, number];
    readonly mapstream_prepare_begin: (a: number, b: number, c: number) => void;
    readonly mapstream_prepare_cancel: (a: number) => void;
    readonly mapstream_prepare_status: (a: number) => number;
    readonly mapstream_set_acoustic_zones_json: (a: number, b: number, c: number) => [number, number, number, number];
    readonly mapstream_stats_json: (a: number) => [number, number];
    readonly mapstream_update: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => void;
    readonly set_frame_limit: (a: number) => void;
    readonly start_loop: (a: any, b: number, c: number) => [number, number];
    readonly stop_loop: () => void;
    readonly trafficfleet_fetch: (a: number, b: number, c: number) => any;
    readonly trafficfleet_load_vehicle: (a: number, b: number) => any;
    readonly trafficfleet_vehicle_indices: (a: number) => [number, number];
    readonly trafficvehicle_id: (a: number) => [number, number];
    readonly trafficvehicle_image_bytes: (a: number, b: number) => [number, number];
    readonly trafficvehicle_images_json: (a: number) => [number, number];
    readonly worldenv_apply_frame: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number, k: number, l: number, m: number, n: number) => [number, number, number];
    readonly worldenv_cloud_uniforms: (a: number) => [number, number];
    readonly worldenv_cycle_at: (a: number, b: number) => [number, number];
    readonly worldenv_day_cycle: (a: number) => [number, number];
    readonly worldenv_frame_json: (a: number) => [number, number];
    readonly worldenv_new: (a: number, b: number) => number;
    readonly worldenv_set_browser: (a: number, b: number, c: number) => void;
    readonly worldenv_set_dynamics: (a: number, b: number, c: number) => void;
    readonly worldenv_set_overrides: (a: number, b: number, c: number) => void;
    readonly worldenv_set_time_of_day: (a: number, b: number) => [number, number];
    readonly worldenv_set_weather: (a: number, b: number, c: number, d: number, e: number) => number;
    readonly worldenv_update: (a: number, b: number, c: number, d: any) => [number, number];
    readonly worldenv_update_car_lightmap: (a: number, b: number, c: number, d: number) => void;
    readonly worldenv_update_clouds: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number) => void;
    readonly worldenv_update_live: (a: number, b: number, c: number, d: any, e: any) => [number, number, number];
    readonly worldenv_weather_names: (a: number) => [number, number];
    readonly bridge_hash_hi: () => number;
    readonly bridge_hash_lo: () => number;
    readonly bridge_init: () => number;
    readonly bridge_state_ptr: () => number;
    readonly bridge_step: (a: number, b: number, c: number, d: number) => void;
    readonly drive_ai_line_apply: (a: number, b: number, c: number, d: number) => number;
    readonly drive_ai_line_buffer: (a: number) => number;
    readonly drive_controls_apply: (a: number) => number;
    readonly drive_controls_buffer: (a: number) => number;
    readonly drive_gear_grinding: () => number;
    readonly drive_refuel: (a: number) => void;
    readonly drive_road_begin: () => void;
    readonly drive_road_end: () => void;
    readonly drive_road_point: (a: number, b: number, c: number) => void;
    readonly drive_session_config: (a: number, b: number, c: number, d: number) => number;
    readonly drive_session_pressure: (a: number, b: number) => number;
    readonly drive_water: (a: number, b: number, c: number) => void;
    readonly drive_water_state_ptr: () => number;
    readonly track_mesh: (a: number, b: number, c: number) => number;
    readonly wasm_bindgen__convert__closures_____invoke__h964a0841796975c7: (a: number, b: number, c: number) => void;
    readonly wasm_bindgen__convert__closures_____invoke__h55343df076cf8f48: (a: number, b: number, c: any, d: any) => void;
    readonly wasm_bindgen__convert__closures_____invoke__h66b7bfee23e2e887: (a: number, b: number, c: any) => [number, number];
    readonly wasm_bindgen__convert__closures_____invoke__h600cd36f015621bb: (a: number, b: number, c: any) => void;
    readonly __wbindgen_malloc: (a: number, b: number) => number;
    readonly __wbindgen_realloc: (a: number, b: number, c: number, d: number) => number;
    readonly __wbindgen_free: (a: number, b: number, c: number) => void;
    readonly __wbindgen_exn_store: (a: number) => void;
    readonly __externref_table_alloc: () => number;
    readonly __wbindgen_externrefs: WebAssembly.Table;
    readonly __wbindgen_destroy_closure: (a: number, b: number) => void;
    readonly __externref_table_dealloc: (a: number) => void;
    readonly __externref_drop_slice: (a: number, b: number) => void;
    readonly __wbindgen_start: () => void;
}

export type SyncInitInput = BufferSource | WebAssembly.Module;

/**
 * Instantiates the given `module`, which can either be bytes or
 * a precompiled `WebAssembly.Module`.
 *
 * @param {{ module: SyncInitInput }} module - Passing `SyncInitInput` directly is deprecated.
 *
 * @returns {InitOutput}
 */
export function initSync(module: { module: SyncInitInput } | SyncInitInput): InitOutput;

/**
 * If `module_or_path` is {RequestInfo} or {URL}, makes a request and
 * for everything else, calls `WebAssembly.instantiate` directly.
 *
 * @param {{ module_or_path: InitInput | Promise<InitInput> }} module_or_path - Passing `InitInput` directly is deprecated.
 *
 * @returns {Promise<InitOutput>}
 */
export default function __wbg_init (module_or_path?: { module_or_path: InitInput | Promise<InitInput> } | InitInput | Promise<InitInput>): Promise<InitOutput>;
