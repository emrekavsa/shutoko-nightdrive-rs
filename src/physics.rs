use crate::traffic::{TrafficBody, TrafficWorld, MAX_TRAFFIC_INSTANCES};
use crate::traffic_wreck::TrafficImpact;
use glam::{Mat4, Vec2, Vec3};
use shutoko_physics_bridge::{
    drive_car_pack_apply, drive_car_pack_buffer,
    driving::{
        drive_condition, drive_config, drive_engine_throttle, drive_init, drive_state_len, drive_state_ptr,
        drive_step, drive_step_gamepad, drive_traffic_buffer, drive_traffic_disable, drive_remote_register,
        drive_traffic_impacts_clear, drive_traffic_impacts_ptr, drive_traffic_pose,
        drive_traffic_register, drive_traffic_velocity, track_ray_distance, track_ray_height, track_begin, track_buffer, track_end, track_spawn,
        track_drop_tile, track_tile_mesh, track_use_tile,
    },
};

pub const PHYSICS_STEP: f32 = 0.003;

/// drive-physics.js `read()` duruş bekçisi: tam duruş ~1 sn sürmeden
/// (300 fizik adımı) tutma pozu kurulmaz.
pub const STILL_STEPS: u32 = 300;

/// drive-physics.js `configure(p)` karşılığı: her adımda çekirdeğe itilen
/// sürüş yardımcıları. Varsayılanlar vehicle.js `newVehicle()` ile aynıdır
/// (manuel vites, otomatik debriyaj, ABS açık); fren öncülü ve diğerleri Rust
/// tarafının mevcut değerlerini korur.
#[derive(Clone, Copy, Debug)]
struct DriveConfig {
    auto_shift: bool,
    auto_clutch: bool,
    abs: bool,
    brake_bias: f32,
    brake_power: f32,
    boost: f32,
    ignition: bool,
}

impl Default for DriveConfig {
    fn default() -> Self {
        Self {
            auto_shift: false,
            auto_clutch: true,
            abs: true,
            brake_bias: 0.65,
            brake_power: 1.20,
            boost: 1.0,
            ignition: true,
        }
    }
}

/// drive-physics.js `read()` duruş koşulu birebir:
/// `|hız| < 0.08 && |yan| < 0.08 && |dikey| < 0.05 && |yaw| < 0.04 && gaz <= 0.05`.
/// Gaz sinyali `f[26]`dir (telemetride `gas_pedal`; JS `p.throttle`).
fn still_gate(speed: f32, side: f32, vertical: f32, yaw_rate: f32, gas: f32) -> bool {
    speed.abs() < 0.08
        && side.abs() < 0.08
        && vertical.abs() < 0.05
        && yaw_rate.abs() < 0.04
        && !(gas > 0.05)
}

/// Çarpışma için uzak oyuncu duruşu (native koordinat; konum Y'si fizik CoG).
#[derive(Clone, Copy)]
pub struct RemoteBody {
    pub position: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub speed: f32,
    /// İşaretli hız: geri viteste `-speed.abs()`, aksi halde `+speed.abs()`.
    /// Trafik gövde hızı (`drive_traffic_velocity`) ve tekerlek dönüş yönü için kullanılır.
    pub signed_speed: f32,
    /// `false` ise bu uzak gövde artık sahnede değildir; `sync_traffic`
    /// onun slotunu posing yapmadan boş bırakır (`drive_traffic_disable`
    /// collider'ı temizler).
    pub active: bool,
}

/// Uzak oyuncu işaretli hızı: geri viteste negatif, aksi halde pozitif.
pub fn remote_signed_speed(speed: f32, reverse: bool) -> f32 {
    if reverse {
        -speed.abs()
    } else {
        speed.abs()
    }
}

/// R35 fizik gövdesinin dünya hızı. Bridge `grade * heading` matrisinin
/// `-row2 * speed` hesabıyla eşleşir (R35 ileri ekseni model uzayında `-Z`).
pub fn remote_velocity(yaw: f32, pitch: f32, signed_speed: f32) -> Vec3 {
    if !yaw.is_finite() || !pitch.is_finite() || !signed_speed.is_finite() {
        return Vec3::ZERO;
    }
    let (sy, cy) = yaw.sin_cos();
    let (sp, cp) = pitch.sin_cos();
    // Sonsuz kütleli kinematik uzak collider'a asla devasa `sin(pitch) * hız`
    // dikey hızı enjekte etme (rampa + gürültülü ağ verisi gökyüzüne fırlatır).
    let vy = (sp * signed_speed).clamp(-1.2, 1.2);
    Vec3::new(-sy * cp * signed_speed, vy, -cy * cp * signed_speed)
}

/// Direksiyon kolon açısından (radyan) yol tekeri açısı (radyan).
/// `450° kolon -> ~30° teker` (`/ steer_ratio`, `±0.62 rad` kapı).
pub fn road_steer_from_column(column_rad: f32, steer_ratio: f32) -> f32 {
    // RustyAC: hub +Y dönüşü kolon işaretiyle aynı yöndedir (STEER_SIGN = +1).
    (column_rad / steer_ratio.max(10.0)).clamp(-0.62, 0.62)
}

/// Fizik CoG (`body`) → görsel taban (`graphics`) dikey ofseti (yalnız Y).
/// Canlı süspansiyon zıplamasını uzak arabalara sızdırmamak için önbelleğe alınır.
pub fn clamp_gfx_y_offset(y: f32) -> f32 {
    if y.is_finite() {
        y.clamp(-0.85, -0.25)
    } else {
        -0.55
    }
}

#[derive(Clone, Debug)]
pub struct DriveTelemetry {
    pub native_pos: Vec3,
    pub speed_mps: f32,
    pub side_speed_mps: f32,
    pub local_vertical_speed: f32,
    pub neck_ground: [f32; 3],
    pub acc_g: [f32; 3],
    pub steer_norm: f32,
    pub yaw_rate: f32,
    pub rpm: f32,
    pub gear: i32,
    pub heading: f32,
    pub body_pitch: f32,
    pub body_roll: f32,
    pub steer_angle: f32,
    pub brake_pedal: f32,
    pub throttle: f32,
    pub turbo: f32,
    pub gas_pedal: f32,
    pub fuel: f32,
    pub shifting: bool,
    pub graphics_matrix: Mat4,
    pub rear_axle: Option<Vec3>,
    pub upright: bool,
    /// Tekerlek başına: yük, kayma açısı, kayma oranı, açısal hız, kilitli
    pub wheels: [[f32; 6]; 4],
    /// Tekerlek başına süspansiyon yolu (m) ve gövdeye göre hub hızı (m/s, + = kasis).
    pub suspension_travel: [f32; 4],
    pub suspension_speed: [f32; 4],
    pub limiter_active: bool,
    /// drive-physics.js `p.car.brakeLock`: max(f[43], f[51], f[59], f[67])
    pub brake_lock: f32,
    /// drive-physics.js `p.lateralAcceleration`: (yanHız - öncekiYanHız)/PHYSICS_STEP + hız*yawHızı
    pub lateral_acceleration: f32,
    /// drive-physics.js `wheels[i].hubMatrix` (f[88+16i..]): yönelme, kamber ve süspansiyonu taşıyan yerel hub dönüşümü.
    pub wheel_hub: [Mat4; 4],
    /// drive-physics.js `cameraBodyMatrix` (f[8..24]): kaput/tampon kamerası fizik gövdesine bağlıdır.
    pub body_matrix: Mat4,
    /// drive-physics.js `wheels[i].rotation`: açısal hızın her fizik adımında (PHYSICS_STEP) biriktirilmesi.
    pub wheel_rotation: [f32; 4],
    /// RustyAC `car.steer_ratio` (f[33]): kolon → yol tekeri oranı (varsayılan 14.8).
    pub steer_ratio: f32,
}

impl Default for DriveTelemetry {
    fn default() -> Self {
        Self {
            native_pos: Vec3::ZERO,
            speed_mps: 0.0,
            side_speed_mps: 0.0,
            local_vertical_speed: 0.0,
            neck_ground: [0., 1., 0.],
            acc_g: [0.0; 3],
            steer_norm: 0.0,
            yaw_rate: 0.0,
            rpm: 0.0,
            gear: 0,
            heading: 0.0,
            body_pitch: 0.0,
            body_roll: 0.0,
            steer_angle: 0.0,
            brake_pedal: 0.0,
            throttle: 0.0,
            turbo: 0.0,
            gas_pedal: 0.0,
            fuel: 0.0,
            shifting: false,
            graphics_matrix: Mat4::IDENTITY,
            rear_axle: None,
            upright: true,
            wheels: [[0.0; 6]; 4],
            suspension_travel: [0.0; 4],
            suspension_speed: [0.0; 4],
            limiter_active: false,
            brake_lock: 0.0,
            lateral_acceleration: 0.0,
            wheel_hub: [Mat4::IDENTITY; 4],
            body_matrix: Mat4::IDENTITY,
            wheel_rotation: [0.0; 4],
            steer_ratio: 14.8,
        }
    }
}

// Compare to the last supported road height, not sea level (underground roads).
#[derive(Default)]
struct FallGuard {
    road_y: Option<f32>,
    airborne: f32,
    missing: f32,
    /// Başka bir arabanın üstünde havada asılı kalma süresi (tekerlek yükü
    /// sıfırken ve hız ~0 iken birikir; kısa yol ray'i altındaki yolu
    /// görebilir).
    perched: f32,
}

impl FallGuard {
    fn update(&mut self, dt: f32, y: f32, loaded: bool, supported: bool,
              ground_below: impl FnOnce() -> bool) -> bool {
        let dt = dt.clamp(0.0, 0.1);
        if !loaded {
            // road_y yoksa bu ilk streaming'dir: 3.0 sn bekle (spawn).
            if self.road_y.is_none() {
                // Physics pauses at the streaming boundary. Do not count this as flight.
                self.missing += dt;
                return self.missing >= 3.0 && !ground_below();
            }
            // Gerçek bir yoldan boşluğa (körfez/su) sürüldü: karo yok.
            // 3.0 sn bekleme; düşüşü hemen say.
            self.missing += dt;
            self.airborne += dt;
            let below = ground_below();
            let drop = self.road_y.unwrap_or(y) - y;
            return (self.airborne >= 0.9 && drop > 4.0 && !below)
                || drop > 18.0
                || (self.missing >= 2.0 && !below);
        }
        self.missing = 0.0;
        // Mutlak emniyet: son bilinen yolun 20 m altına düşüldüyse,
        // alt ray ne görürse görsün kurtar.
        if self.road_y.unwrap_or(y) - y > 20.0 {
            return true;
        }
        if supported {
            self.road_y = Some(y);
            self.airborne = 0.0;
            return false;
        }
        self.airborne += dt;
        let drop = *self.road_y.get_or_insert(y) - y;
        drop > 20.0 || (self.airborne >= 0.65 && drop > 4.0 && !ground_below())
    }
}

#[test]
fn fall_guard_distinguishes_jump_lower_deck_and_void() {
    let mut g = FallGuard::default();
    assert!(!g.update(0.1, -30.0, true, true, || false));
    for _ in 0..10 { assert!(!g.update(0.1, -20.0, true, false, || false)); }
    assert!(!g.update(0.1, -36.0, true, false, || true));
    assert!(!g.update(0.1, -38.0, true, true, || false));
    for _ in 0..6 { assert!(!g.update(0.1, -43.0, true, false, || false)); }
    assert!(g.update(0.1, -44.0, true, false, || false));
}

#[test]
fn driving_off_a_finite_road_triggers_recovery_and_resets() {
    let mut world = PhysicsWorld::new();
    world.add_collision_group(701,
        &[-10., 0., -15., -10., 0., 15., 10., 0., 15., 10., 0., -15.],
        &[0, 1, 2, 0, 2, 3], 1).unwrap();
    world.publish_collision_tiles(&[701]).unwrap();
    world.set_spawn(Vec3::ZERO);
    world.init_drive(0.0).unwrap();
    let start = world.telemetry.native_pos;
    for _ in 0..600 {
        world.step(0.015, 1, 0);
        if world.needs_recovery(0.015, true) {
            let p = world.telemetry.native_pos;
            assert!(p.z.abs() > 15.0 && p.y < start.y - 4.0, "{p:?}");
            world.init_drive(0.0).unwrap();
            assert!(world.telemetry.native_pos.distance(start) < 0.1);
            assert!(!world.needs_recovery(0.015, true));
            return;
        }
    }
    panic!("no recovery at {:?}, loads {:?}, road {:?}, air {}", world.telemetry.native_pos, world.telemetry.wheels.map(|w| w[0]), world.fall.road_y, world.fall.airborne);
}

#[test]
fn fall_guard_waits_for_streaming() {
    let mut g = FallGuard::default();
    for _ in 0..29 { assert!(!g.update(0.1, 0.0, false, false, || false)); }
    assert!(!g.update(0.1, 0.0, true, true, || false));
    for _ in 0..32 { assert!(!g.update(0.1, 0.0, false, false, || true)); }
    assert!(g.update(0.1, 0.0, false, false, || false));
}

pub struct PhysicsWorld {
    fall: FallGuard,
    pub initialized: bool,
    /// Bu karedeki en sert oyuncu↔trafik teması (kapanma hızı, km/h); haptics için.
    pub traffic_impact: f32,
    compound: i32,
    config: DriveConfig,
    config_dirty: bool,
    pub accumulator: f32,
    pub telemetry: DriveTelemetry,
    pub loaded_collision_tiles: u32,
    wheel_rotation: [f32; 4],
    /// drive-physics.js `stillSteps`: ardışık duruş substep sayacı.
    still_steps: u32,
    traffic_shapes: [bool; MAX_TRAFFIC_INSTANCES],
    traffic_bodies: [bool; MAX_TRAFFIC_INSTANCES],
    last_remote: [Option<Vec3>; 11],
    pub player_collision: bool,
    pub traffic_collision: bool,
}

impl PhysicsWorld {
    pub fn new() -> Self {
        Self {
            fall: FallGuard::default(),
            initialized: false,
            traffic_impact: 0.0,
            compound: 0,
            config: DriveConfig::default(),
            config_dirty: false,
            accumulator: 0.0,
            telemetry: DriveTelemetry::default(),
            loaded_collision_tiles: 0,
            wheel_rotation: [0.0; 4],
            still_steps: 0,
            traffic_shapes: [false; MAX_TRAFFIC_INSTANCES],
            traffic_bodies: [false; MAX_TRAFFIC_INSTANCES],
            last_remote: [None; 11],
            player_collision: true,
            traffic_collision: true,
        }
    }

    /// Uzak oyuncular trafik slotlarının sonuna (52..63) yerleştirilir; böylece yerel araç
    /// onlarla gerçek katı gövde olarak çarpışır (içinden geçmez).
    pub const REMOTE_SLOT_BASE: usize = MAX_TRAFFIC_INSTANCES - 12;

    pub fn sync_traffic(&mut self, traffic: &TrafficWorld, remotes: &[RemoteBody]) {
        if !self.initialized {
            return;
        }
        let mut near = [false; MAX_TRAFFIC_INSTANCES];
        if self.traffic_collision {
            traffic.visit_bodies(self.telemetry.native_pos, |body| {
                let TrafficBody { slot, profile, position, direction, speed, wreck_velocity } = body;
                // Trafik slotları ayrılmış uzak bölgeye taşamaz (count üst sınırı
                // savunması; bkz. traffic::MAX_TRAFFIC_COUNT).
                if slot >= Self::REMOTE_SLOT_BASE + 1 {
                    return;
                }
                if !self.traffic_shapes[slot] {
                    let vertices = &profile.shape_vertices;
                    let indices = &profile.shape_indices;
                    if vertices.is_empty() || indices.is_empty() {
                        return;
                    }
                    let pointer = drive_traffic_buffer(vertices.len() + indices.len());
                    if pointer.is_null() {
                        return;
                    }
                    // RustyAC's shared upload stores the index words as f32.
                    let upload = unsafe { std::slice::from_raw_parts_mut(pointer, vertices.len() + indices.len()) };
                    upload[..vertices.len()].copy_from_slice(vertices);
                    upload[vertices.len()..].copy_from_slice(indices);
                    if drive_traffic_register(slot, vertices.len()) == 0 {
                        return;
                    }
                    self.traffic_shapes[slot] = true;
                }
                let yaw = direction.x.atan2(direction.z) + std::f32::consts::PI;
                let pitch = direction.y.atan2(direction.x.hypot(direction.z));
                drive_traffic_pose(slot, position.x, position.y + 0.025, position.z, yaw, pitch, speed);
                if let Some(velocity) = wreck_velocity {
                    drive_traffic_velocity(slot, velocity.x, 0.0, velocity.y);
                }
                near[slot] = true;
            });
        }
        // Uzak oyuncular yerel R35 ile aynı fizik collider'ını kullanır. Trafik
        // profilinden veya tahmini kutudan şekil alma geniş temas boşluğu üretirdi.
        if self.player_collision {
            for (i, remote) in remotes.iter().take(11).enumerate() {
                let slot = Self::REMOTE_SLOT_BASE + 1 + i;
                // Ayrılan oyuncu: pozu yenilemeden slotu boş bırak ki
                // `drive_traffic_disable` collider'ı temizlesin.
                if !remote.active {
                    self.last_remote[i] = None;
                    continue;
                }
                if !self.traffic_shapes[slot] {
                    if drive_remote_register(slot) == 0 {
                        continue;
                    }
                    self.traffic_shapes[slot] = true;
                }
                // Uzak pozun y'si doğrudan R35 fizik CoG'sidir; gerçek collider'ın
                // mesh.matrix'i gövdeye göre taban ofsetini zaten içerir.
                let p = remote.position;
                let yaw = if remote.yaw.is_finite() { remote.yaw } else { 0.0 };
                let pitch = if remote.pitch.is_finite() { remote.pitch } else { 0.0 };
                let speed = if remote.speed.is_finite() { remote.speed } else { 0.0 };
                let signed = if remote.signed_speed.is_finite() {
                    remote.signed_speed
                } else {
                    speed
                };
                // Karelik sıçrama filtresi: eksen başına bu eşiği aşan delta
                // teleport/ışınlanmadır, hız değildir. Önce kapatıp yeniden
                // yerleştir, o kare hıç hız enjekte etme (fırlatma yapar).
                let jumped = match self.last_remote[i] {
                    Some(prev) => {
                        let d = p - prev;
                        d.x.abs() > 2.5 || d.z.abs() > 2.5 || d.y.abs() > 1.0
                    }
                    None => false,
                };
                if jumped {
                    drive_traffic_disable(slot);
                }
                drive_traffic_pose(slot, p.x, p.y, p.z, yaw, pitch, speed);
                if jumped {
                    drive_traffic_velocity(slot, 0.0, 0.0, 0.0);
                } else {
                    // `drive_traffic_pose` hızını, R35'in -Z ileri eksenine göre
                    // işaretli yatay ve eğim bileşenleriyle değiştir.
                    let velocity = remote_velocity(yaw, pitch, signed);
                    drive_traffic_velocity(slot, velocity.x, velocity.y, velocity.z);
                }
                near[slot] = true;
                self.last_remote[i] = Some(p);
            }
        }
        for i in (if self.player_collision { remotes.len().min(11) } else { 0 })..11 {
            self.last_remote[i] = None;
        }
        for (slot, &active) in self.traffic_bodies.iter().enumerate() {
            if active && !near[slot] {
                // Disabled class: traffic slots 0..=52 when traffic_collision off,
                // remote slots 53..63 when player_collision off (or remotes gone).
                let traffic_slot = slot <= Self::REMOTE_SLOT_BASE;
                let remote_slot = slot >= Self::REMOTE_SLOT_BASE + 1;
                if (traffic_slot && !self.traffic_collision)
                    || (remote_slot && !self.player_collision)
                    || !self.traffic_collision && !self.player_collision
                    || (active && !near[slot])
                {
                    drive_traffic_disable(slot);
                }
            }
        }
        self.traffic_bodies = near;
    }

    pub fn apply_traffic_impacts(&mut self, traffic: &mut TrafficWorld, remotes: &[RemoteBody]) {
        self.traffic_impact = 0.0;
        if !self.initialized || !self.traffic_bodies.iter().any(|active| *active) {
            return;
        }
        let frame = unsafe { std::slice::from_raw_parts(drive_traffic_impacts_ptr(), 66) };
        let count = (frame[0] as usize).min(8);
        if count == 0 {
            return;
        }
        let mass = frame[1];
        let impacts: Vec<_> = frame[2..2 + count * 8].chunks_exact(8).map(|impact| TrafficImpact {
            closing: impact[0],
            position: Vec3::new(impact[1], impact[2], impact[3]),
            normal: Vec2::new(impact[4], impact[6]),
        }).collect();
        self.traffic_impact = impacts.iter().map(|i| i.closing).fold(0.0f32, f32::max);
        drive_traffic_impacts_clear();
        let remote_pos: Vec<Vec3> = remotes.iter().map(|r| r.position).collect();
        traffic.apply_impacts(&impacts, mass, &remote_pos);
    }

    /// `step_frame` donma bekçisi için: otoyoldan düşerken `dt = 0.0`
    /// dondurması yapılmamalı, yoksa kurtarma hiç tetiklenemez.
    pub fn is_airborne_falling(&self) -> bool {
        self.initialized && (self.fall.airborne > 0.15 || self.fall.missing > 0.15)
    }

    pub fn needs_recovery(&mut self, dt: f32, loaded: bool) -> bool {
        let p = self.telemetry.native_pos;
        // RustyAC can retain nonzero tyre loads after all wheels leave the
        // collision mesh. Only advance the height reference on real geometry.
        if !self.initialized { return false; }
        // Mutlak emniyet: son bilinen yolun 20 m altına düşüldüyse bekleme.
        if let Some(road_y) = self.fall.road_y {
            if road_y - p.y > 20.0 {
                return true;
            }
            // Başka arabanın üstünde asılı kalma: yolun 1.2 m üstünde,
            // hız ~0 ve tekerlek yükü sıfırken birikir. Kısa yol ray'i alttaki
            // yolu görebilir; bu sayaç `supported`'dan bağımsız çalışır ve
            // yol referansının yukarı sıçramasını da engeller.
            let zero_load = self.telemetry.wheels.iter().all(|w| w[0] <= 1.0);
            let perching = loaded
                && p.y - road_y > 1.2
                && self.telemetry.speed_mps.abs() < 2.0
                && zero_load;
            if perching {
                self.fall.perched += dt.clamp(0.0, 0.1);
                if self.fall.perched >= 2.2 {
                    return true;
                }
            } else {
                self.fall.perched = 0.0;
            }
            let supported = loaded
                && !perching
                && track_ray_height(p.x, p.y + 0.25, p.z, 1.75).is_finite();
            return self.fall.update(dt, p.y, loaded, supported, || {
                track_ray_height(p.x, p.y + 0.5, p.z, 32.0).is_finite()
            });
        }
        let supported = loaded && track_ray_height(p.x, p.y + 0.25, p.z, 1.75).is_finite();
        self.fall.update(dt, p.y, loaded, supported, || {
            track_ray_height(p.x, p.y + 0.5, p.z, 32.0).is_finite()
        })
    }

    pub fn ground_height(position: Vec3) -> f32 {
        track_ray_height(position.x, position.y, position.z, 14.0)
    }

    pub fn world_ray(origin: Vec3, direction: Vec3, length: f32) -> f32 {
        track_ray_distance(origin.x, origin.y, origin.z, direction.x, direction.y, direction.z, length)
    }

    pub fn load_car_pack(&mut self, bytes: &[u8]) -> Result<(), String> {
        let ptr = drive_car_pack_buffer(bytes.len());
        if ptr.is_null() {
            return Err("drive_car_pack_buffer returned null".into());
        }
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
        }
        let code = drive_car_pack_apply(bytes.len());
        if code != 0 {
            return Err(format!("drive_car_pack_apply failed with code {code}"));
        }
        Ok(())
    }

    pub fn set_spawn(&mut self, spawn: Vec3) {
        track_spawn(spawn.x, spawn.y, spawn.z);
    }

    pub fn add_collision_group(
        &mut self,
        tile_id: u32,
        vertices: &[f32],
        indices: &[u32],
        category: u32,
    ) -> Result<(), String> {
        let vert_count = vertices.len() / 3;
        let idx_count = indices.len();
        let total_words = vertices.len() + idx_count;
        let ptr = track_buffer(total_words);
        if ptr.is_null() {
            return Err("track_buffer returned null".into());
        }
        unsafe {
            std::ptr::copy_nonoverlapping(vertices.as_ptr(), ptr, vertices.len());
            let idx_dst = ptr.add(vertices.len()) as *mut u32;
            std::ptr::copy_nonoverlapping(indices.as_ptr(), idx_dst, idx_count);
        }
        let rc = track_tile_mesh(tile_id, vert_count, idx_count, category);
        if rc != 0 {
            return Err(format!("track_tile_mesh failed with code {rc}"));
        }
        Ok(())
    }

    pub fn publish_collision_tiles(&mut self, tiles: &[u32]) -> Result<(), String> {
        if tiles.is_empty() {
            return Err("SRP çarpışma dünyasına boş karo listesi verildi".into());
        }
        track_begin();
        for &tile in tiles {
            if track_use_tile(tile) != 0 {
                track_begin();
                return Err(format!("SRP çarpışma karosu bulunamadı: {tile}"));
            }
        }
        track_end();
        self.loaded_collision_tiles = tiles.len() as u32;
        Ok(())
    }

    pub fn drop_collision_tile(&mut self, tile: u32) {
        track_drop_tile(tile);
    }

    pub fn tyre_indices(&self) -> [f32; 4] {
        [30, 35, 40, 45].map(drive_condition)
    }

    fn apply_compound(&self, index: i32) {
        let c = self.config;
        drive_config(
            c.auto_shift as i32,
            c.auto_clutch as i32,
            c.abs as i32,
            index,
            c.brake_bias,
            c.brake_power,
            c.boost,
            c.ignition as i32,
        );
    }

    /// vehicle.js `transmission`: manuel kol vitesi otomatiği kapatır
    /// (tick içinde her manuel istekte çağrılır).
    pub fn set_transmission_auto(&mut self, auto: bool) {
        if self.config.auto_shift != auto {
            self.config.auto_shift = auto;
            self.config_dirty = true;
        }
    }

    /// vehicle.js `clutchAssist` karşılığı.
    pub fn set_auto_clutch(&mut self, on: bool) {
        if self.config.auto_clutch != on {
            self.config.auto_clutch = on;
            self.config_dirty = true;
        }
    }

    pub fn auto_clutch(&self) -> bool {
        self.config.auto_clutch
    }

    /// Duruş tutma kuruldu mu (ardışık duruş adım eşiği aşıldı mı).
    pub fn rest_settled(&self) -> bool {
        self.still_steps >= STILL_STEPS
    }

    pub fn select_compound(&mut self, index: u32) -> bool {
        if !self.initialized || index > i32::MAX as u32 { return false; }
        self.apply_compound(index as i32);
        if self.tyre_indices() != [index as f32; 4] {
            self.apply_compound(self.compound);
            return false;
        }
        self.compound = index as i32;
        true
    }

    pub fn init_drive(&mut self, heading: f32) -> Result<(), String> {
        let rc = drive_init(heading);
        if rc != 0 {
            // Köprünün sakladığı gerçek neden (ör. "No source road under the Shutoko spawn").
            let reason = unsafe {
                let (ptr, len) = (shutoko_physics_bridge::bridge_error_ptr(), shutoko_physics_bridge::bridge_error_len());
                String::from_utf8_lossy(std::slice::from_raw_parts(ptr, len)).into_owned()
            };
            return Err(format!("drive_init failed with code {rc}: {reason}"));
        }
        // drive_init rebuilt the RustyAC world, including all traffic colliders.
        self.traffic_shapes.fill(false);
        self.traffic_bodies.fill(false);
        self.accumulator = 0.0;
        self.still_steps = 0;
        // Referans varsayılanı (vehicle.js newVehicle): manuel vites (E/Q), otomatik debriyaj, ABS açık, motor açık
        self.apply_compound(self.compound);
        self.config_dirty = false;
        self.initialized = true;
        self.read_state();
        self.fall = FallGuard { road_y: Some(self.telemetry.native_pos.y), ..Default::default() };
        Ok(())
    }

    pub fn step(&mut self, dt: f32, input_mask: u32, gear_pulse: i32) {
        if !self.initialized {
            return;
        }
        // drive-physics.js configure(p): sürüş yardımcıları her adımda çekirdeğe itilir.
        if self.config_dirty {
            self.apply_compound(self.compound);
            self.config_dirty = false;
        }
        self.accumulator = (self.accumulator + dt.clamp(0.0, 0.05)).min(0.06);
        let mut pulse = gear_pulse;
        while self.accumulator >= PHYSICS_STEP {
            drive_step(input_mask, pulse);
            self.accumulate_wheel_rotation();
            self.accumulate_still();
            pulse = 0;
            self.accumulator -= PHYSICS_STEP;
        }
        self.read_state();
    }

    pub fn step_gamepad(
        &mut self,
        dt: f32,
        input_mask: u32,
        gear_pulse: i32,
        steer: f32,
        throttle: f32,
        brake: f32,
        steering_speed: f32,
        steering_filter: f32,
        speed_sensitivity: f32,
    ) {
        if !self.initialized {
            return;
        }
        if self.config_dirty {
            self.apply_compound(self.compound);
            self.config_dirty = false;
        }
        self.accumulator = (self.accumulator + dt.clamp(0.0, 0.05)).min(0.06);
        let mut pulse = gear_pulse;
        while self.accumulator >= PHYSICS_STEP {
            drive_step_gamepad(input_mask, pulse, steer, throttle, brake, steering_speed, steering_filter, speed_sensitivity);
            self.accumulate_wheel_rotation();
            self.accumulate_still();
            pulse = 0;
            self.accumulator -= PHYSICS_STEP;
        }
        self.read_state();
    }

    /// drive-physics.js read(): `rotation = önceki + açısalHız * PHYSICS_STEP` (her fizik adımında).
    fn accumulate_wheel_rotation(&mut self) {
        let len = drive_state_len();
        if len < 152 {
            return;
        }
        let f = unsafe { std::slice::from_raw_parts(drive_state_ptr(), len) };
        for i in 0..4 {
            let w = f[36 + i * 8 + 3];
            if w.is_finite() {
                self.wheel_rotation[i] += w * PHYSICS_STEP;
            }
        }
    }

    /// drive-physics.js `read()` duruş sayacı (her fizik adımında): duruş
    /// koşulu bozulursa sıfırlanır, `read_state()` sonrası `rest_settled()`
    /// ile okunur.
    fn accumulate_still(&mut self) {
        let len = drive_state_len();
        if len < 32 {
            return;
        }
        let f = unsafe { std::slice::from_raw_parts(drive_state_ptr(), len) };
        if still_gate(f[5], f[3], f[4], f[31], f[26]) {
            self.still_steps = self.still_steps.saturating_add(1);
        } else {
            self.still_steps = 0;
        }
    }

    pub fn read_state(&mut self) {
        let len = drive_state_len();
        if len < 88 {
            return;
        }
        let f = unsafe { std::slice::from_raw_parts(drive_state_ptr(), len) };
        if !f[0].is_finite() || !f[1].is_finite() || !f[2].is_finite() {
            return;
        }
        let signs = [-1.0f32, 1.0, -1.0, 1.0];
        let mut cols = [0.0f32; 16];
        for i in 0..16 {
            cols[i] = f[72 + i] * signs[i % 4] * signs[i / 4];
        }
        let mut body = [0.0f32; 16];
        for i in 0..16 {
            body[i] = f[8 + i] * signs[i % 4] * signs[i / 4];
        }
        body[12] += f[0];
        body[14] += f[2];
        // Floating origin (matches drive-physics.js: f[84] is -native_x, so +f[0] centers at x=0, z=0)
        cols[12] += f[0];
        cols[14] += f[2];

        let old_side = self.telemetry.side_speed_mps;
        let old_ratio = self.telemetry.steer_ratio;
        // driving.rs `update_frame`: f[32] = steer_lock, f[33] = steer_ratio.
        let new_ratio = if len > 33 && f[33].is_finite() && f[33] > 1.0 {
            f[33]
        } else if old_ratio.is_finite() && old_ratio > 1.0 {
            old_ratio
        } else {
            14.8
        };
        self.telemetry = DriveTelemetry {
            native_pos: Vec3::new(f[0], f[1], f[2]),
            speed_mps: f[5],
            side_speed_mps: f[3],
            local_vertical_speed: f[4],
            neck_ground: if len >= 162 { [f[159], f[160], f[161]] } else { [0., 1., 0.] },
            acc_g: if len >= 159 { [f[156], f[157], f[158]] } else { [0.0; 3] },
            steer_norm: f[24],
            yaw_rate: f[31],
            rpm: f[6],
            gear: if f[34] != 0.0 { self.telemetry.gear } else { (f[7] as i32) - 1 },
            heading: f[16].atan2(f[18]),
            body_pitch: f[17].clamp(-1.0, 1.0).asin(),
            body_roll: (-f[9]).atan2(f[13]),
            steer_angle: (f[24] * f[32].max(1.0)).to_radians(),
            brake_pedal: f[27],
            throttle: drive_engine_throttle(),
            turbo: f[29],
            gas_pedal: f[26],
            fuel: f[28],
            shifting: f[34] != 0.0,
            graphics_matrix: Mat4::from_cols_array(&cols),
            // Rear hub translations use the graphics-local native axes.
            rear_axle: (len >= 152).then(|| Vec3::new(
                -(f[132] + f[148]) * 0.5,
                (f[133] + f[149]) * 0.5,
                -(f[134] + f[150]) * 0.5,
            )),
            upright: f[13] > 0.0,
            wheels: std::array::from_fn(|i| {
                let n = 36 + i * 8;
                [f[n], f[n + 1], f[n + 2], f[n + 3], if f[n + 7] > 0.0 { 1.0 } else { 0.0 }, f[n + 4]]
            }),
            suspension_travel: if len >= 166 { std::array::from_fn(|i| f[162 + i]) } else { [0.0; 4] },
            suspension_speed: if len >= 170 { std::array::from_fn(|i| f[166 + i]) } else { [0.0; 4] },
            limiter_active: f[69] > 0.0,
            brake_lock: f[43].max(f[51]).max(f[59]).max(f[67]),
            lateral_acceleration: (f[3] - old_side) / PHYSICS_STEP + f[5] * f[31],
            wheel_hub: std::array::from_fn(|i| {
                if len >= 152 { Mat4::from_cols_slice(&f[88 + i * 16..104 + i * 16]) } else { Mat4::IDENTITY }
            }),
            wheel_rotation: self.wheel_rotation,
            body_matrix: Mat4::from_cols_array(&body),
            steer_ratio: new_ratio,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn still_gate_matches_drive_physics_read() {
        // drive-physics.js `read()`: tüm sinyaller eşikte, gaz kapalı.
        assert!(still_gate(0.0, 0.0, 0.0, 0.0, 0.0));
        assert!(still_gate(0.079, 0.079, 0.049, 0.039, 0.05));
        // Tek sinyal eşiği aşarsa duruş sayacı sıfırlanır.
        assert!(!still_gate(0.08, 0.0, 0.0, 0.0, 0.0));
        assert!(!still_gate(0.0, 0.08, 0.0, 0.0, 0.0));
        assert!(!still_gate(0.0, 0.0, 0.05, 0.0, 0.0));
        assert!(!still_gate(0.0, 0.0, 0.0, 0.04, 0.0));
        assert!(!still_gate(0.0, 0.0, 0.0, 0.0, 0.051));
        // Eski Rust eşiği (|hız| < 0.15) tek başına artık tutmaz.
        assert!(!still_gate(0.14, 0.0, 0.0, 0.0, 0.0));
    }

    #[test]
    fn config_defaults_match_new_vehicle() {
        // vehicle.js newVehicle: manuel, otomatik debriyaj, ABS açık, motor açık.
        let world = PhysicsWorld::new();
        assert!(!world.config.auto_shift);
        assert!(world.config.auto_clutch);
        assert!(world.config.abs);
        assert!(world.config.ignition);
        assert!(!world.config_dirty);
        assert!(!world.rest_settled());
    }

    #[test]
    fn transmission_setters_latch_until_applied() {
        let mut world = PhysicsWorld::new();
        world.set_transmission_auto(true);
        assert!(world.config_dirty);
        world.set_transmission_auto(true);
        world.set_auto_clutch(false);
        assert!(!world.auto_clutch());
        // Başlatılmamış dünyada adım erken döner; bayrak korunur.
        world.step(0.016, 0, 0);
        assert!(world.config_dirty);
    }

    #[test]
    fn remote_signed_speed_sign_matches_reverse_flag() {
        assert_eq!(remote_signed_speed(12.5, false), 12.5);
        assert_eq!(remote_signed_speed(12.5, true), -12.5);
        assert_eq!(remote_signed_speed(0.0, true), 0.0);
        // Hız zaten negatif gelse bile işaret bayrağa uyar.
        assert_eq!(remote_signed_speed(-7.0, false), 7.0);
        assert_eq!(remote_signed_speed(-7.0, true), -7.0);
    }

    #[test]
    fn remote_velocity_matches_r35_forward_reverse_and_ramp_axes() {
        let forward = remote_velocity(0.0, 0.0, 10.0);
        assert_eq!(forward, Vec3::new(0.0, 0.0, -10.0));
        let reverse = remote_velocity(0.0, 0.0, -10.0);
        assert_eq!(reverse, Vec3::new(0.0, 0.0, 10.0));
        let right_turn = remote_velocity(std::f32::consts::FRAC_PI_2, 0.0, 10.0);
        assert!(right_turn.x < -9.99 && right_turn.z.abs() < 1e-4);
        let uphill = remote_velocity(0.0, 0.2, 10.0);
        // Dikey bileşen sonsuz kütleli kinematik collider'a fırlatma
        // enjekte etmemek için kapılıdır; yatay bileşen aynı kalır.
        assert!((uphill.y - 1.2).abs() < 1e-6);
        assert!(uphill.z < -9.79);
        assert_eq!(remote_velocity(f32::NAN, 0.0, 10.0), Vec3::ZERO);
    }

    #[test]
    fn road_steer_scales_column_by_ratio() {
        // 450° kolon -> ~30° yol tekeri (14.8 oran).
        let column = 450.0_f32.to_radians();
        let road = road_steer_from_column(column, 14.8);
        assert!((road.to_degrees() - 30.4).abs() < 0.5, "got {road}");
        assert_eq!(road_steer_from_column(0.0, 14.8), 0.0);
        // Kapı: ±0.62 rad.
        assert_eq!(road_steer_from_column(10.0, 14.8), 0.62);
        assert_eq!(road_steer_from_column(-10.0, 14.8), -0.62);
        // Bozuk oran alt sınırı (10.0) kullanır.
        assert!(road_steer_from_column(column, 0.0).is_finite());
    }

    #[test]
    fn gfx_y_offset_clamp_keeps_remote_wheels_grounded() {
        assert_eq!(clamp_gfx_y_offset(-0.55), -0.55);
        assert_eq!(clamp_gfx_y_offset(-2.0), -0.85);
        assert_eq!(clamp_gfx_y_offset(0.5), -0.25);
        assert_eq!(clamp_gfx_y_offset(f32::NAN), -0.55);
    }

    #[test]
    fn telemetry_default_steer_ratio_is_r35() {
        assert!((DriveTelemetry::default().steer_ratio - 14.8).abs() < 1e-6);
    }

    #[test]
    fn fall_guard_recovers_fast_when_driving_off_loaded_deck_into_void() {
        // Yüklü tabliyeden körfez boşluğuna: karolar boşalır (!loaded) ama
        // yol referansı bilinir. 3.0 sn streaming beklemesi yapılmaz.
        let mut g = FallGuard::default();
        g.road_y = Some(25.0);
        let mut y = 25.0;
        let mut fired_at: Option<usize> = None;
        for i in 0..12 {
            y -= 0.8;
            if g.update(0.1, y, false, false, || false) {
                fired_at = Some(i);
                break;
            }
        }
        let i = fired_at.expect("void fall must recover well before the 3.0 s streaming timeout");
        assert!((i as f32 + 1.0) * 0.1 <= 1.2, "recovered only after {} s", (i as f32 + 1.0) * 0.1);
    }

    #[test]
    fn fall_guard_recovers_on_large_drop_backstop() {
        // 20 m'den büyük düşüş mutlak emniyettir: alt ray bir şey görse bile.
        let mut g = FallGuard::default();
        g.road_y = Some(0.0);
        assert!(!g.update(0.1, -19.0, true, false, || true));
        assert!(g.update(0.1, -21.0, true, false, || true));
    }

    #[test]
    fn fall_guard_recovers_when_perched_in_air_with_zero_wheel_load() {
        // Başka arabanın üstünde asılı: yolun 2 m üstünde, hız ~0, yük sıfır.
        // Kısa destek ray'i alttaki yolu görebilir; 2.2 sn sonra kurtar.
        let mut world = PhysicsWorld::new();
        world.initialized = true;
        world.fall.road_y = Some(0.0);
        world.telemetry.native_pos = Vec3::new(0.0, 2.0, 0.0);
        world.telemetry.speed_mps = 0.5;
        world.telemetry.wheels = [[0.0; 6]; 4];
        let mut fired_at: Option<usize> = None;
        for i in 0..30 {
            if world.needs_recovery(0.1, true) {
                fired_at = Some(i);
                break;
            }
        }
        let i = fired_at.expect("perched car must eventually recover");
        assert!(i >= 21, "perched recovery fired too early (call {i})");
        assert!(world.fall.perched >= 2.2);
    }

    #[test]
    fn remote_velocity_clamps_vertical_launch() {
        // Dik pitch + yüksek hız gökyüzüne fırlatma üretmemeli.
        let up = remote_velocity(0.0, 1.0, 30.0);
        assert_eq!(up.y, 1.2);
        let down = remote_velocity(0.0, -1.0, 30.0);
        assert_eq!(down.y, -1.2);
        // Yatay bileşenler kapıdan etkilenmez.
        let flat = remote_velocity(0.0, 0.0, 10.0);
        assert_eq!(flat, Vec3::new(0.0, 0.0, -10.0));
    }
}
