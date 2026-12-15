use crate::map::Frustum;
use crate::traffic_wreck::{TrafficImpact, Wreck};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::Rc,
};

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec2, Vec3};
use serde::Deserialize;

#[derive(Deserialize)]
struct RoadsJson {
    #[serde(default)]
    lanes: Vec<RoadLaneJson>,
    #[serde(default)]
    intersections: Vec<Vec<[f32; 3]>>,
    #[serde(default)]
    zones: Vec<SpeedZone>,
}

#[derive(Deserialize)]
struct SpeedZone {
    speed: f32,
    points: Vec<[f32; 3]>,
}

#[derive(Deserialize)]
struct RoutesJson {
    turns: Vec<TurnJson>,
    #[serde(rename = "laneChanges", default)]
    lane_changes: Vec<(u32, u32, f32, u32, u32, f32)>,
}

#[derive(Deserialize)]
struct TurnJson {
    from: (u32, u32, f32),
    to: (u32, u32, f32),
    junction: usize,
    points: Vec<[f32; 3]>,
}

#[derive(Deserialize)]
struct RoadLaneJson {
    #[serde(default)]
    id: u32,
    #[serde(default)]
    part: u32,
    #[serde(default)]
    priority: i32,
    #[serde(default)]
    role: u32,
    #[serde(default = "def_speed")]
    speed: f32,
    #[serde(default)]
    points: Vec<[f32; 3]>,
}

fn def_speed() -> f32 {
    100.0
}

pub struct TrafficLane {
    pub id: u32,
    part: u32,
    pub speed_mps: f32,
    pub points: Vec<Vec3>,
    pub cum_dist: Vec<f32>,
    edges: Vec<TrafficEdge>,
    pub total_len: f32,
    priority: i32,
    role: u32,
    next: Vec<usize>,
    turns: Vec<NetworkTurn>,
    changes: Vec<LaneChangeRoute>,
    /// traffic.js `edgeRoll` önbelleği: parça başına (yan eğim, yeniden deneme zamanı). NaN = henüz hesaplanmadı.
    roll: RefCell<Vec<(f32, f32)>>,
}

#[derive(Clone, Copy)]
struct TrafficEdge {
    speed: f32,
    junction: Option<usize>,
}

/// Zemin sorgusu (fizik köprüsü) + saat; traffic.js `poseAt(..., ground)` karşılığı.
pub struct RollSampler<'a> {
    pub ground: &'a dyn Fn(Vec3) -> f32,
    pub now: f32,
}

impl TrafficLane {
    /// traffic.js edgeRoll: şerit eksenine dik ±1 m'de zemin yüksekliği farkından yol yüzeyinin yan eğimi.
    /// İşaret: pozitif = native +X (aracın sol) tarafı yüksek. Zemin yoksa (çarpışma karosu yüklü değil)
    /// önbelleğe alma, 0,4 sn sonra yeniden dene.
    fn edge_roll(&self, index: usize, sampler: &RollSampler) -> f32 {
        let edge_count = self.points.len().saturating_sub(1);
        let mut cache = self.roll.borrow_mut();
        if cache.len() < edge_count {
            cache.resize(edge_count, (f32::NAN, 0.0));
        }
        let Some(slot) = cache.get_mut(index) else {
            return 0.0;
        };
        if !slot.0.is_nan() {
            return slot.0;
        }
        if slot.1 > sampler.now {
            return 0.0;
        }
        let from = self.points[index];
        let delta = self.points[index + 1] - from;
        let yaw = delta.x.atan2(delta.z);
        let mid = from + delta * 0.5 + Vec3::Y;
        let right = Vec3::new(yaw.cos(), 0.0, -yaw.sin());
        let h_a = (sampler.ground)(mid + right);
        let h_b = (sampler.ground)(mid - right);
        if !h_a.is_finite() || !h_b.is_finite() {
            slot.1 = sampler.now + 0.4;
            return 0.0;
        }
        let roll = if (h_a - mid.y + 1.0).abs() < 2.0 && (h_b - mid.y + 1.0).abs() < 2.0 {
            (h_a - h_b).atan2(2.0).clamp(-0.25, 0.25)
        } else {
            0.0
        };
        slot.0 = roll;
        roll
    }

    /// `sample` + yaw/pitch ile aynı ağırlıkla parça sınırında komşuyla ortada buluşan yan eğim.
    pub fn sample_pose(&self, s: f32, sampler: Option<&RollSampler>) -> (Vec3, Vec3, f32) {
        let (pos, dir) = self.sample(s);
        let Some(sampler) = sampler else {
            return (pos, dir, 0.0);
        };
        let s = s.clamp(0.0, self.total_len);
        let idx = self.edge_index(s);
        let d0 = self.cum_dist[idx];
        let d1 = self.cum_dist[idx + 1];
        let t = if d1 > d0 { ((s - d0) / (d1 - d0)).clamp(0.0, 1.0) } else { 0.0 };
        let neighbor = if t < 0.5 { idx.checked_sub(1) } else { Some(idx + 1) }
            .filter(|edge| edge + 1 < self.points.len());
        let own = self.edge_roll(idx, sampler);
        let other = neighbor.map_or(own, |edge| self.edge_roll(edge, sampler));
        let weight = if t < 0.5 { 0.5 - t } else { t - 0.5 };
        (pos, dir, own + (other - own) * weight)
    }

    fn edge_index(&self, s: f32) -> usize {
        self.cum_dist
            .partition_point(|distance| *distance <= s)
            .saturating_sub(1)
            .min(self.points.len() - 2)
    }

    fn edge(&self, s: f32) -> TrafficEdge {
        self.edges
            .get(self.edge_index(s))
            .copied()
            .unwrap_or(TrafficEdge {
                speed: self.speed_mps,
                junction: None,
            })
    }

    /// traffic.js makeLane: hız bölgeleri, kavşak (40 km/s) ve viraj yarıçapı / fren mesafesi sınırları.
    /// `junctions`: (global kavşak indeksi, çokgen). Dönüş/bağlantı/şerit değiştirme yolları da aynı sınırlarla kurulur.
    fn build_edges(&mut self, zones: &[SpeedZone], junctions: &[(usize, &Vec<[f32; 3]>)]) {
        self.edges = self
            .points
            .windows(2)
            .map(|points| {
                let mid = points[0].lerp(points[1], 0.5);
                let junction = junctions
                    .iter()
                    .find(|(_, polygon)| in_junction(mid, polygon))
                    .map(|(index, _)| *index);
                let mut speed = self.speed_mps;
                for zone in zones {
                    if zone
                        .points
                        .first()
                        .is_some_and(|first| (mid.y - first[1]).abs() <= 4.0)
                        && in_polygon(mid, &zone.points)
                    {
                        speed = speed.min(zone.speed / 3.6);
                    }
                }
                if junction.is_some() {
                    speed = speed.min(40.0 / 3.6);
                }
                TrafficEdge { speed, junction }
            })
            .collect();
        for edge in (0..self.edges.len().saturating_sub(1)).rev() {
            let first = self.points[edge + 1] - self.points[edge];
            let second = self.points[edge + 2] - self.points[edge + 1];
            let yaw = second.x.atan2(second.z) - first.x.atan2(first.z);
            let turn = yaw.sin().atan2(yaw.cos()).abs();
            if turn > 0.04 {
                let radius = (first.length() + second.length()) / (2.0 * turn);
                self.edges[edge].speed = self.edges[edge].speed.min((radius * 2.7).sqrt().max(4.0));
            }
            let length = self.cum_dist[edge + 1] - self.cum_dist[edge];
            let next = self.edges[edge + 1].speed;
            self.edges[edge].speed = self.edges[edge]
                .speed
                .min((next * next + 5.0 * length).sqrt());
        }
    }

    pub fn sample(&self, s: f32) -> (Vec3, Vec3) {
        let s = s.clamp(0.0, self.total_len);
        let idx = self.edge_index(s);
        let d0 = self.cum_dist[idx];
        let d1 = self.cum_dist[idx + 1];
        let t = if d1 > d0 {
            ((s - d0) / (d1 - d0)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let p0 = self.points[idx];
        let p1 = self.points[idx + 1];
        let pos = p0.lerp(p1, t);
        let dir = (p1 - p0).normalize_or_zero();
        let neighbor = if t < 0.5 {
            idx.checked_sub(1)
        } else {
            Some(idx + 1)
        };
        let Some(other) = neighbor.filter(|&edge| edge + 1 < self.points.len()) else {
            return (pos, dir);
        };
        let other_dir = (self.points[other + 1] - self.points[other]).normalize_or_zero();
        let weight = if t < 0.5 { 0.5 - t } else { t - 0.5 };
        let yaw = dir.x.atan2(dir.z);
        let delta_yaw = other_dir.x.atan2(other_dir.z) - yaw;
        let blended_yaw = yaw + delta_yaw.sin().atan2(delta_yaw.cos()) * weight;
        let pitch = dir.y.clamp(-1.0, 1.0).asin()
            + (other_dir.y.clamp(-1.0, 1.0).asin() - dir.y.clamp(-1.0, 1.0).asin()) * weight;
        (
            pos,
            Vec3::new(
                blended_yaw.sin() * pitch.cos(),
                pitch.sin(),
                blended_yaw.cos() * pitch.cos(),
            ),
        )
    }
}

#[derive(Clone, Copy)]
struct LaneChangeRoute {
    at: f32,
    end: usize,
    end_at: f32,
}

#[derive(Clone)]
struct NetworkTurn {
    route: LaneChangeRoute,
    junction: Option<usize>,
    path: Rc<TrafficLane>,
}

struct LaneChange {
    route: LaneChangeRoute,
    span: f32,
    path: Rc<TrafficLane>,
    junction: Option<usize>,
    lateral: bool,
}

#[derive(Clone, Copy)]
struct CarSnapshot {
    slot: usize,
    lane_idx: usize,
    at: f32,
    speed: f32,
    position: Vec3,
    changing: Option<LaneChangeRoute>,
    committed: bool,
    wrecked: bool,
    junction: Option<usize>,
    length: f32,
}

#[derive(Clone, Copy)]
struct SpawnPoint {
    lane_idx: usize,
    at: f32,
    position: Vec3,
    direction: Vec3,
}

struct SpawnContext<'a> {
    position: Vec3,
    heading: f32,
    camera: Option<&'a Frustum>,
    speed: f32,
}

pub struct TrafficCar {
    last_gap: f32,
    pub lane_idx: usize,
    pub s: f32,
    pub speed: f32,
    speed_factor: f32,
    pub model_idx: usize,
    pub color: [f32; 3],
    pub braking: bool,
    slot: usize,
    pub spawn_gen: u16,
    unseen_for: f32,
    stopped_for: f32,
    /// Watchdog: hız <0.5 m/s ve koridorda gerçek engel (araç/vrak/oyuncu) yokken
    /// biriken süre. `stopped_for`'dan farklı: eşik 0.5 ve gerçek-tıkanıklıkta sıfırlanır.
    watchdog_stuck: f32,
    /// Yakın-görünür durumda plan iptali (nudge) bir kez denendi.
    watchdog_nudged: bool,
    planned: Option<LaneChange>,
    changing: Option<LaneChange>,
    change_cooldown: f32,
    wreck: Option<Wreck>,
    last_turn_entry: f32,
    spawn: u32,
}

/// MP Guest snapshot of a single host-authoritative traffic car.
/// Stride-15 wire format: `[slot, spawn_gen, model_idx, r,g,b, flags,
/// pos.x,pos.y,pos.z, yaw,pitch,roll, vx,vz]`.
#[derive(Clone, Debug)]
pub struct GuestCar {
    pub slot: usize,
    pub spawn_gen: u16,
    pub model_idx: usize,
    pub color: [f32; 3],
    pub braking: bool,
    pub is_wreck: bool,
    pub pos: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
    pub vel: Vec2,
}

/// Dual-driver anchor for MP host (remote player pose + planar speed).
#[derive(Clone, Copy, Debug)]
pub struct RemoteAnchor {
    pub pos: Vec3,
    pub heading: f32,
    pub speed: f32,
}

pub struct TrafficProfile {
    pub shape_vertices: Vec<f32>,
    pub shape_indices: Vec<f32>,
    pub vintage: bool,
    mass: f32,
    max_speed: f32,
    dynamic: f32,
    length: f32,
}

impl TrafficProfile {
    pub fn new(
        id: &str,
        mass: f32,
        max_speed: f32,
        dynamic: f32,
        vertices: &[f32],
        indices: &[f32],
    ) -> Self {
        // Current Traffic Car 1.2 entries from vehicleMass in src/traffic-wreck.js.
        let mass = match id {
            "bmw-850-csi" => 1850.0,
            "bmw-m5-e34" | "vol-s60r" => 1700.0,
            "fer-458" | "sub-legacy-b4gt" | "vw-golf-r32" | "audi-a4" | "toyota-camry" => 1500.0,
            "fia-500-abarth" => 1100.0,
            "for-transit" => 2600.0,
            "sub-impreza-s204-06" => 1400.0,
            "vw-beetle" | "vw-corrado-vr6" | "alfa-mito" | "beetleboi" => 1200.0,
            "vw-golf6-gti" | "vw-scirocco" => 1350.0,
            "vw-polo-gti" => 1250.0,
            "vw-touareg-r50" | "range-rover-ss" => 2400.0,
            "mtn-victoria-police" | "crown-vic" => 1800.0,
            "alfa-159" => 1550.0,
            "cadillac-escalade" => 2700.0,
            "chevy-imp" | "dodge-challenger-srt" => 1900.0,
            "isuzu-flatbed" | "isuzu-npr" => 4500.0,
            "isuzu-hauler" => 5500.0,
            "isuzu-tanker" => 7500.0,
            "nissan-leaf" => 1520.0,
            "toyota-rav4" => 1650.0,
            "volvo-v70" => 1600.0,
            _ => mass,
        };
        let (min_z, max_z) = vertices
            .chunks_exact(3)
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(min_z, max_z), v| {
                (min_z.min(v[2]), max_z.max(v[2]))
            });
        Self {
            mass,
            max_speed: max_speed / 3.6,
            dynamic,
            length: if max_z - min_z > 1.0 {
                max_z - min_z
            } else {
                CAR_LENGTH
            },
            shape_vertices: vertices.to_vec(),
            shape_indices: indices.to_vec(),
            vintage: false,
        }
    }
}

pub struct TrafficBody<'a> {
    pub slot: usize,
    pub profile: &'a TrafficProfile,
    pub position: Vec3,
    pub direction: Vec3,
    pub speed: f32,
    pub wreck_velocity: Option<Vec2>,
}

impl TrafficCar {
    fn lane<'a>(&'a self, lanes: &'a [TrafficLane]) -> &'a TrafficLane {
        self.changing
            .as_ref()
            .map_or(&lanes[self.lane_idx], |change| &change.path)
    }

    fn pose(&self, lanes: &[TrafficLane], extrapolate: f32) -> (Vec3, Vec3) {
        if let Some(wreck) = &self.wreck {
            let (sin, cos) = wreck.yaw.sin_cos();
            let (vertical, flat) = wreck.pitch.sin_cos();
            return (wreck.position, Vec3::new(sin * flat, vertical, cos * flat));
        }
        self.lane(lanes).sample(self.s + self.speed * extrapolate)
    }

    /// pose() + yol yan eğimi; yalnızca çizim için (kaza/vrak roll 0).
    fn pose_with_roll(&self, lanes: &[TrafficLane], extrapolate: f32, sampler: &RollSampler) -> (Vec3, Vec3, f32) {
        if self.wreck.is_some() {
            let (position, direction) = self.pose(lanes, extrapolate);
            return (position, direction, 0.0);
        }
        self.lane(lanes).sample_pose(self.s + self.speed * extrapolate, Some(sampler))
    }

    fn snapshot(&self, lanes: &[TrafficLane], length: f32) -> CarSnapshot {
        CarSnapshot {
            slot: self.slot,
            lane_idx: self.lane_idx,
            at: self.s,
            speed: self.speed,
            position: self.pose(lanes, 0.0).0,
            changing: self
                .changing
                .as_ref()
                .or(self.planned.as_ref())
                .map(|change| change.route),
            committed: self.changing.is_some(),
            wrecked: self.wreck.is_some(),
            junction: self
                .changing
                .as_ref()
                .and_then(|change| change.junction)
                .or(self.lane(lanes).edge(self.s).junction),
            length,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
pub struct TrafficInstance {
    pub col0: [f32; 4],
    pub col1: [f32; 4],
    pub col2: [f32; 4],
    pub col3: [f32; 4],
    pub color_brake: [f32; 4], // rgb = paint tint, w = braking (0 or 1)
}

pub const MAX_TRAFFIC_INSTANCES: usize = 64;

/// Son 12 slot uzak oyunculara ayrılmıştır (physics::REMOTE_SLOT_BASE + 1 .. 63,
/// 11 uzak gövde + 1 boşluk). Trafik bu bölgeye taşamaz.
pub const MAX_TRAFFIC_COUNT: usize = MAX_TRAFFIC_INSTANCES - 12 + 1;

// src/traffic.js and src/traffic-fleet.js in the Three.js reference.
const STEP: f32 = 1.0 / 20.0;
const DRAW_RANGE: f32 = 500.0;
const SPAWN_RANGE: f32 = DRAW_RANGE + 140.0;
const HIDE_RANGE: f32 = SPAWN_RANGE + 100.0;
const INITIAL_SPAWN_RANGE: f32 = 380.0;
const INITIAL_CARS: usize = 28;
const CELL_SIZE: f32 = 128.0;
const SPAWN_ATTEMPTS: usize = 40;
const SPAWN_RADIUS: f32 = 8.0;
const ONCOMING_DOT: f32 = -0.35;
const FORWARD_CONE_DOT: f32 = 0.75;
const FORWARD_BIAS: f32 = 0.68;
const REAR_MIRROR_DOT: f32 = 0.85;
const REAR_MIRROR_RANGE: f32 = 150.0;
const CHAIN_RESERVE_SLOTS: usize = 4;
const CHAIN_MIN_AHEAD: f32 = 150.0;
const CHAIN_MAX_AHEAD: f32 = 450.0;
const LANE_CHANGE_SPAN: f32 = 24.0;
const CAR_LENGTH: f32 = 4.6;
// Watchdog (gore/ayrım hayalet-tıkanıklığı): hız <0.5 m/s ve koridorda gerçek
// engel yokken sayaç işler. Uzak/görüş-dışı 7 sn'de sessizce düşer, yakın-görünür
// 4 sn'de plan iptali (nudge) dener, 12 sn'de her yerde düşer. Gerçek kuyruk
// (önde araç/vrak/oyuncu) sayacı sıfırlar — dokunulmaz.
const WATCHDOG_NUDGE_AFTER: f32 = 4.0;
const WATCHDOG_FAR_AFTER: f32 = 7.0;
const WATCHDOG_HARD_AFTER: f32 = 12.0;
const WATCHDOG_NEAR_DIST: f32 = 25.0;
const WATCHDOG_CORRIDOR_HALF: f32 = 2.5;
const WATCHDOG_AHEAD_RANGE: f32 = 14.0;
const WATCHDOG_PLAYER_AHEAD_RANGE: f32 = 25.0;
// Phase 3 MP host-authoritative traffic.
pub const MP_SPLIT_DISTANCE: f32 = 550.0;
pub const MP_GUEST_SPAWN_EXCLUSION: f32 = 75.0;
pub const MP_REMOTE_RETAIN: f32 = 350.0;
pub const MP_SNAPSHOT_MAX: usize = 32;
pub const MP_SNAPSHOT_STRIDE: usize = 15;
pub const MP_HIT_STRIDE: usize = 8;
pub const MP_GUEST_HIT_CAP: usize = 8;
pub const MP_GUEST_MATCH_RANGE: f32 = 6.0;
pub const MP_CLOSING_CAP: f32 = 45.0;
pub const MP_R35_MASS: f32 = 1740.0;

fn cell(value: f32) -> i32 {
    (value / CELL_SIZE).floor() as i32
}

/// Fren lambası kuralı: yavaşlarken yanar + dururken tutuşta yanık kalır.
/// Gaz isteyen (kalkıştaki) araçta sönük kalır.
pub fn brake_lights(speed: f32, desired: f32) -> bool {
    desired < speed - 0.8 || (speed < 0.25 && desired < 0.25)
}

/// Snap `pos.y` to the local road mesh when the authored lane height drifts
/// (lane_change_path / bezier connectors / authored variance). Returns `g`
/// when finite and within `max_delta`, else keeps `pos.y` (never teleports
/// onto an overpass deck far above/below).
pub fn snap_y_to_ground(pos: Vec3, ground: &dyn Fn(f32, f32) -> f32, max_delta: f32) -> f32 {
    let g = ground(pos.x, pos.z);
    if g.is_finite() && (g - pos.y).abs() <= max_delta {
        g
    } else {
        pos.y
    }
}

fn world_position(native: Vec3, player: Vec3) -> Vec3 {
    Vec3::new(player.x - native.x, native.y, player.z - native.z)
}

fn horizontal_distance_squared(a: Vec3, b: Vec3) -> f32 {
    (a.x - b.x).powi(2) + (a.z - b.z).powi(2)
}

/// İleri koni (±40°): aday oyuncunun önündeyse `true` (`dot > 0.75`).
fn is_forward_cone(position: Vec3, player: Vec3, forward: Vec3) -> bool {
    let offset = position - player;
    let flat = offset.x.hypot(offset.z);
    if flat <= 0.001 {
        return false;
    }
    (offset.x * forward.x + offset.z * forward.z) / flat > FORWARD_CONE_DOT
}

/// Ayna/arka patlama koruması: 150 m içinde, |Δy| < 5 m ve arka konideyse `true` (`dot > 0.85`).
fn is_rear_mirror(position: Vec3, player: Vec3, forward: Vec3) -> bool {
    let offset = position - player;
    let flat = offset.x.hypot(offset.z);
    if flat >= REAR_MIRROR_RANGE || flat <= 0.001 || offset.y.abs() >= 5.0 {
        return false;
    }
    -(offset.x * forward.x + offset.z * forward.z) / flat > REAR_MIRROR_DOT
}

/// Şerit doğum ağırlığı: rampa kütüğü (rol 2 / negatif öncelik) düşük,
/// otoyol (rol 4 / yüksek öncelik) yüksek.
fn lane_role_weight(role: u32, priority: i32) -> f32 {
    let mut weight = 1.0;
    if role == 2 {
        weight *= 0.25;
    }
    if priority < 0 {
        weight *= 0.3;
    }
    if role == 4 {
        weight *= 1.8;
    }
    if priority > 0 {
        weight *= 1.0 + (priority.min(6) as f32) * 0.08;
    }
    weight
}

fn in_junction(point: Vec3, polygon: &[[f32; 3]]) -> bool {
    let Some(first) = polygon.first() else {
        return false;
    };
    if (point.y - first[1]).abs() > 3.0 {
        return false;
    }
    in_polygon(point, polygon)
}

fn in_polygon(point: Vec3, polygon: &[[f32; 3]]) -> bool {
    if polygon.is_empty() {
        return false;
    }
    let mut inside = false;
    let mut previous = polygon[polygon.len() - 1];
    for &current in polygon {
        let [ax, _, az] = current;
        let [bx, _, bz] = previous;
        if (az > point.z) != (bz > point.z) && point.x < (bx - ax) * (point.z - az) / (bz - az) + ax
        {
            inside = !inside;
        }
        previous = current;
    }
    inside
}

pub struct TrafficWorld {
    pub lanes: Vec<TrafficLane>,
    pub cars: Vec<TrafficCar>,
    pub profiles: Vec<TrafficProfile>,
    slot_models: [Option<usize>; MAX_TRAFFIC_INSTANCES],
    slot_spawns: [u32; MAX_TRAFFIC_INSTANCES],
    junctions: Vec<Vec<[f32; 3]>>,
    pub crashes: u32,
    pub highway_spawn: Option<(Vec3, f32)>,
    rng: u32,
    clock: f32,
    modern_palette: Vec<[f32; 3]>,
    vintage_palette: Vec<[f32; 3]>,
    count: usize,
    enabled: bool,
    speed_scale: f32,
    aggression: f32,
    reseed: bool,
    initial_seeded: bool,
    accumulator: f32,
    spawn_delay: f32,
    spawn_grid: HashMap<(i32, i32), Vec<SpawnPoint>>,
    spawn_candidates: Vec<SpawnPoint>,
    matched_lane: Option<(usize, f32)>,
    matched_clock: f32,
    matched_pos: Vec3,
    snapshots: Vec<CarSnapshot>,
    pub completed_lane_changes: u32,
    /// JS `closedLanes`: id'si kapalı şeritlere doğum/turn/şerit değişimi yok,
    /// plansız araç orada tutulmaz. Şerit `id` ile eşleşir (part değil).
    closed_lanes: HashSet<u32>,
    /// Phase 3 MP: 0 = singleplayer, 1 = host, 2 = guest.
    pub mp_mode: u8,
    /// Guest buffer (mp_mode == 2): host snapshot interpolation target.
    pub guest_cars: Vec<GuestCar>,
    /// Guest hit reports (mp_mode == 2): drained by `take_traffic_hits`.
    pub pending_guest_hits: Vec<[f32; 8]>,
    /// Host dual-driver anchors (mp_mode == 1).
    pub remote_anchors: Vec<RemoteAnchor>,
    slot_gens: [u16; MAX_TRAFFIC_INSTANCES],
}

impl TrafficWorld {
    pub fn new() -> Self {
        Self {
            lanes: Vec::new(),
            cars: Vec::new(),
            profiles: Vec::new(),
            slot_models: [None; MAX_TRAFFIC_INSTANCES],
            slot_spawns: [0; MAX_TRAFFIC_INSTANCES],
            junctions: Vec::new(),
            crashes: 0,
            highway_spawn: None,
            rng: 0x1234_5678,
            clock: 0.0,
            modern_palette: Vec::new(),
            vintage_palette: Vec::new(),
            count: 0,
            enabled: true,
            speed_scale: 1.0,
            aggression: 0.5,
            reseed: false,
            initial_seeded: false,
            accumulator: 0.0,
            spawn_delay: 0.0,
            spawn_grid: HashMap::new(),
            spawn_candidates: Vec::new(),
            matched_lane: None,
            matched_clock: -10.0,
            matched_pos: Vec3::ZERO,
            snapshots: Vec::with_capacity(MAX_TRAFFIC_INSTANCES),
            completed_lane_changes: 0,
            closed_lanes: HashSet::new(),
            mp_mode: 0,
            guest_cars: Vec::new(),
            pending_guest_hits: Vec::new(),
            remote_anchors: Vec::new(),
            slot_gens: [0; MAX_TRAFFIC_INSTANCES],
        }
    }

    /// JS `traffic.closedLanes` karşılığı (şerit `id` kümesi).
    /// Köprü notu: `lib.rs`/`web/main.js` burayı beslemeli (şu an planner adaptörü no-op).
    pub fn set_closed_lanes(&mut self, ids: &[u32]) {
        self.closed_lanes = ids.iter().copied().collect();
    }

    pub fn clear_closed_lanes(&mut self) {
        self.closed_lanes.clear();
    }

    fn lane_id_closed(&self, lane_idx: usize) -> bool {
        self.lanes
            .get(lane_idx)
            .is_some_and(|lane| self.closed_lanes.contains(&lane.id))
    }

    fn next_rand(&mut self) -> f32 {
        self.rng = self.rng.wrapping_mul(1664525).wrapping_add(1013904223);
        (self.rng >> 8) as f32 / ((1u32 << 24) as f32)
    }

    pub fn set_palettes(&mut self, modern: &[f32], vintage: &[f32]) {
        let decode = |rgb: &[f32]| rgb.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
        self.modern_palette = decode(modern);
        self.vintage_palette = decode(vintage);
    }

    fn palette_pick(&mut self, vintage: bool) -> [f32; 3] {
        let len = if vintage {
            self.vintage_palette.len()
        } else {
            self.modern_palette.len()
        };
        if len == 0 {
            return [1.0; 3];
        }
        let index = (self.next_rand() * len as f32) as usize % len;
        let palette = if vintage {
            &self.vintage_palette
        } else {
            &self.modern_palette
        };
        palette[index]
    }

    pub fn load_roads(&mut self, json: &str, routes: &str) -> Result<usize, String> {
        let parsed: RoadsJson = serde_json::from_str(json).map_err(|e| e.to_string())?;
        let routes: RoutesJson = serde_json::from_str(routes).map_err(|e| e.to_string())?;
        self.lanes.clear();
        self.cars.clear();
        self.initial_seeded = false;
        self.highway_spawn = None;
        self.spawn_grid.clear();
        for l in parsed.lanes {
            if l.points.len() < 2 {
                continue;
            }
            let mut points = Vec::with_capacity(l.points.len());
            for point in l.points.into_iter().map(Vec3::from_array) {
                if points
                    .last()
                    .is_none_or(|previous: &Vec3| previous.distance(point) >= 0.02)
                {
                    points.push(point);
                }
            }
            let mut cum_dist = Vec::with_capacity(points.len());
            cum_dist.push(0.0);
            let mut acc = 0.0f32;
            for w in points.windows(2) {
                acc += w[0].distance(w[1]);
                cum_dist.push(acc);
            }
            if acc >= 65.0 {
                self.lanes.push(TrafficLane {
                    id: l.id,
                    part: l.part,
                    speed_mps: if l.role == 1 {
                        l.speed.min(35.0) / 3.6
                    } else {
                        l.speed / 3.6
                    },
                    points,
                    cum_dist,
                    edges: Vec::new(),
                    total_len: acc,
                    priority: l.priority,
                    role: l.role,
                    next: Vec::new(),
                    turns: Vec::new(),
                    changes: Vec::new(),
                    roll: RefCell::new(Vec::new()),
                });
            }
        }

        let lane_indices: HashMap<_, _> = self
            .lanes
            .iter()
            .enumerate()
            .map(|(index, lane)| ((lane.id, lane.part), index))
            .collect();
        for (from_id, from_part, at, to_id, to_part, end_at) in routes.lane_changes {
            let Some(&from) = lane_indices.get(&(from_id, from_part)) else {
                continue;
            };
            let Some(&end) = lane_indices.get(&(to_id, to_part)) else {
                continue;
            };
            self.lanes[from]
                .changes
                .push(LaneChangeRoute { at, end, end_at });
        }

        self.junctions = parsed.intersections;
        let candidates: Vec<(usize, &Vec<[f32; 3]>)> = self.junctions.iter().enumerate().collect();
        for lane in &mut self.lanes {
            lane.build_edges(&parsed.zones, &candidates);
        }
        for turn in routes.turns {
            let (Some(&from), Some(&end)) = (
                lane_indices.get(&(turn.from.0, turn.from.1)),
                lane_indices.get(&(turn.to.0, turn.to.1)),
            ) else {
                continue;
            };
            if turn.junction >= self.junctions.len() {
                continue;
            }
            let points = turn.points.into_iter().map(Vec3::from_array);
            if let Some(mut path) = route_path(points, 40.0 / 3.6, 1.0) {
                // traffic.js: makeLane({role: 3, speed: 40}, [], [junction]) — viraj yarıçapı ve kavşak sınırları yolda da geçerli
                path.build_edges(&[], &[(turn.junction, &self.junctions[turn.junction])]);
                self.lanes[from].turns.push(NetworkTurn {
                    route: LaneChangeRoute {
                        at: turn.from.2,
                        end,
                        end_at: turn.to.2,
                    },
                    junction: Some(turn.junction),
                    path: Rc::new(path),
                });
            }
        }

        for lane_idx in 0..self.lanes.len() {
            let lane = &self.lanes[lane_idx];
            let (end, forward) = lane.sample(lane.total_len);
            let direction = horizontal(forward);
            let mut next = Vec::new();
            let mut connector = None;
            let mut best_gap = 40.0;
            for (index, other) in self.lanes.iter().enumerate() {
                let (start, other_forward) = other.sample(0.0);
                let offset = start - end;
                let dot = direction.dot(horizontal(other_forward));
                if offset.length() <= 2.5 && offset.y.abs() <= 0.6 && dot >= 0.82 {
                    next.push(index);
                }
                let gap = offset.length();
                if index != lane_idx
                    && gap < best_gap
                    && offset.y.abs() <= 3.0
                    && dot >= 0.7
                    && offset.dot(direction) >= -1.0
                {
                    best_gap = gap;
                    connector = Some((index, start, horizontal(other_forward)));
                }
            }
            next.sort_by_key(|&index| std::cmp::Reverse(self.lanes[index].priority));
            let connector = if next.is_empty() && lane.turns.is_empty() {
                connector.and_then(|(target, start, target_direction)| {
                    let k = best_gap.max(4.0) / 3.0;
                    let a = end + direction * k;
                    let b = start - target_direction * k;
                    let points = (0..=8).map(|index| {
                        let t = index as f32 / 8.0;
                        bezier(end, a, b, start, t).with_y(end.y + (start.y - end.y) * t)
                    });
                    route_path(points, lane.edges.last().map_or(lane.speed_mps, |edge| edge.speed).min(40.0 / 3.6), 0.5).map(|mut path| {
                        path.build_edges(&[], &[]);
                        NetworkTurn {
                            route: LaneChangeRoute {
                                at: (lane.total_len - 0.5).max(0.0),
                                end: target,
                                end_at: 0.0,
                            },
                            junction: None,
                            path: Rc::new(path),
                        }
                    })
                })
            } else {
                None
            };
            let next_limit = if next.is_empty() && lane.turns.is_empty() && connector.is_none() {
                150.0
            } else {
                60.0
            };
            let mut at = 18.0;
            while at < lane.total_len - 30.0 {
                let (position, direction) = lane.sample(at);
                if lane.total_len - at >= next_limit && lane.edge(at).junction.is_none() {
                    self.spawn_grid
                        .entry((cell(position.x), cell(position.z)))
                        .or_default()
                        .push(SpawnPoint {
                            lane_idx,
                            at,
                            position,
                            direction,
                        });
                }
                at += 16.0;
            }
            let lane = &mut self.lanes[lane_idx];
            lane.next = next;
            lane.turns.extend(connector);
            lane.turns.sort_by(|a, b| a.route.at.total_cmp(&b.route.at));
            lane.changes.sort_by(|a, b| a.at.total_cmp(&b.at));
        }

        // Pick a long straight highway lane for clean player spawn
        let best = self
            .lanes
            .iter()
            .find(|l| l.id == 46 && l.total_len > 1000.0)
            .or_else(|| {
                self.lanes
                    .iter()
                    .max_by(|a, b| a.total_len.total_cmp(&b.total_len))
            });
        if let Some(lane) = best {
            let at = (lane.total_len * 0.25)
                .min(lane.total_len - 500.0)
                .max(100.0);
            let (pos, dir) = lane.sample(at);
            // Map root rotates X/Z by PI, so forward in AC native space matches atan2(dir.x, dir.z)
            let heading = dir.x.atan2(dir.z);
            self.highway_spawn = Some((Vec3::new(pos.x, pos.y + 0.65, pos.z), heading));
        }

        Ok(self.lanes.len())
    }

    pub fn debug_cars(&self) -> Vec<serde_json::Value> {
        self.cars.iter().map(|car| {
            let (position, direction) = car.pose(&self.lanes, self.accumulator);
            serde_json::json!({
                "slot": car.slot, "spawn": car.spawn, "model": car.model_idx,
                "position": position.to_array(), "direction": direction.to_array(),
                "speed": car.speed, "mass": self.profiles[car.model_idx].mass,
                "color": car.color, "wreck": car.wreck.is_some(),
            })
        }).collect()
    }

    pub fn visit_bodies(&self, player: Vec3, mut visit: impl FnMut(TrafficBody<'_>)) {
        if self.mp_mode == 2 {
            if self.guest_cars.is_empty() || self.profiles.is_empty() {
                return;
            }
            for g in &self.guest_cars {
                let Some(profile) = self.profiles.get(g.model_idx) else {
                    continue;
                };
                if (g.pos.y - player.y).abs() > 7.0
                    || horizontal_distance_squared(g.pos, player) > 36.0_f32.powi(2)
                {
                    continue;
                }
                // Direction from exported yaw/pitch (same convention as build_instances).
                let (s, c) = g.yaw.sin_cos();
                let (vp, fp) = g.pitch.sin_cos();
                let direction = Vec3::new(s * fp, vp, c * fp);
                let speed = g.vel.length();
                visit(TrafficBody {
                    slot: g.slot,
                    profile,
                    position: g.pos,
                    direction,
                    speed,
                    wreck_velocity: if g.is_wreck { Some(g.vel) } else { None },
                });
            }
            return;
        }
        if !self.enabled || self.count == 0 {
            return;
        }
        for car in &self.cars {
            let (position, direction) = car.pose(&self.lanes, self.accumulator);
            if (position.y - player.y).abs() > 7.0
                || horizontal_distance_squared(position, player) > 36.0_f32.powi(2)
            {
                continue;
            }
            visit(TrafficBody {
                slot: car.slot,
                profile: &self.profiles[car.model_idx],
                position,
                direction,
                speed: car.speed,
                wreck_velocity: car.wreck.as_ref().map(|wreck| wreck.velocity),
            });
        }
    }

    pub fn apply_impacts(&mut self, impacts: &[TrafficImpact], mass: f32, remote_positions: &[Vec3]) {
        if self.mp_mode == 2 {
            self.apply_guest_impacts(impacts, remote_positions);
            return;
        }
        let mut strongest: [Option<&TrafficImpact>; MAX_TRAFFIC_INSTANCES] =
            [None; MAX_TRAFFIC_INSTANCES];
        for impact in impacts
            .iter()
            .filter(|impact| impact.closing.is_finite() && impact.closing >= 0.3)
        {
            // Uzak gövdeye çarpma trafiğe vrak yazmasın: en yakın uzak gövde
            // en yakın trafikten daha yakınsa (1 m tolerans) bu darbe uzağa aittir.
            let remote_d2 = remote_positions
                .iter()
                .map(|p| {
                    let dx = p.x - impact.position.x;
                    let dz = p.z - impact.position.z;
                    let dy = (p.y - impact.position.y).abs();
                    if dy > 3.0 { f32::INFINITY } else { dx * dx + dz * dz }
                })
                .fold(f32::INFINITY, f32::min);
            let best = self
                .cars
                .iter()
                .filter_map(|car| {
                    let position = car.pose(&self.lanes, self.accumulator).0;
                    let distance = horizontal_distance_squared(position, impact.position);
                    ((position.y - impact.position.y).abs() <= 3.0 && distance < 4.4_f32.powi(2))
                        .then_some((car.slot, distance))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((slot, dist)) = best {
                // Uzak darbe yanlış trafiğe yazılmasın.
                if remote_d2 < dist + 1.0 {
                    continue;
                }
                if strongest[slot].is_none_or(|previous| previous.closing < impact.closing) {
                    strongest[slot] = Some(impact);
                }
            }
        }
        for car in &mut self.cars {
            let Some(impact) = strongest[car.slot] else {
                continue;
            };
            // Excessive impact cap: extreme lag spikes never launch wrecks to infinity.
            let clamped = TrafficImpact {
                closing: impact.closing.clamp(0.0, MP_CLOSING_CAP),
                position: impact.position,
                normal: impact.normal,
            };
            if car.wreck.is_none() {
                let (position, direction) = car.pose(&self.lanes, self.accumulator);
                let profile = &self.profiles[car.model_idx];
                car.wreck = Some(Wreck::new(
                    position,
                    direction.x.atan2(direction.z),
                    direction.y.atan2(direction.x.hypot(direction.z)),
                    car.speed,
                    profile.mass,
                    profile.length,
                ));
                car.planned = None;
                car.changing = None;
                car.braking = true;
                self.crashes += 1;
            }
            if let Some(wreck) = &mut car.wreck {
                wreck.strike(&clamped, mass);
            }
        }
    }

    fn apply_guest_impacts(&mut self, impacts: &[TrafficImpact], remote_positions: &[Vec3]) {
        for impact in impacts.iter().filter(|i| i.closing.is_finite() && i.closing > 0.5) {
            if self.pending_guest_hits.len() >= MP_GUEST_HIT_CAP {
                break;
            }
            // Nearest guest car within 6 m; ignore if a remote player is closer.
            let mut best: Option<(usize, f32)> = None;
            for (idx, g) in self.guest_cars.iter().enumerate() {
                let d2 = horizontal_distance_squared(g.pos, impact.position);
                if d2 > MP_GUEST_MATCH_RANGE * MP_GUEST_MATCH_RANGE {
                    continue;
                }
                if (g.pos.y - impact.position.y).abs() > 3.0 {
                    continue;
                }
                if best.map_or(true, |(_, bd)| d2 < bd) {
                    best = Some((idx, d2));
                }
            }
            let Some((gi, gd2)) = best else { continue };
            let remote_d2 = remote_positions
                .iter()
                .map(|p| {
                    let dx = p.x - impact.position.x;
                    let dz = p.z - impact.position.z;
                    if (p.y - impact.position.y).abs() > 3.0 { f32::INFINITY } else { dx * dx + dz * dz }
                })
                .fold(f32::INFINITY, f32::min);
            if remote_d2 < gd2 {
                continue;
            }
            let closing = impact.closing.clamp(0.0, MP_CLOSING_CAP);
            let g = &self.guest_cars[gi];
            self.pending_guest_hits.push([
                g.slot as f32,
                g.spawn_gen as f32,
                closing,
                impact.position.x,
                impact.position.y,
                impact.position.z,
                impact.normal.x,
                impact.normal.y,
            ]);
            // Brief local nudge until the next host snapshot arrives.
            let g = &mut self.guest_cars[gi];
            let n = if impact.normal.length_squared() > 1e-8 {
                impact.normal.normalize_or_zero()
            } else {
                Vec2::ZERO
            };
            let push = (closing * 0.08).min(2.0);
            g.vel += n * push;
            g.pos.x += n.x * push * 0.05;
            g.pos.z += n.y * push * 0.05;
        }
    }

    pub fn step_wrecks(
        &mut self,
        dt: f32,
        ray: impl Fn(Vec3, Vec3, f32) -> f32,
        ground: impl Fn(Vec3) -> f32,
    ) {
        if self.mp_mode == 2 {
            return;
        }
        if !self.enabled || self.count == 0 {
            return;
        }
        self.cars.retain_mut(|car| {
            let Some(wreck) = &mut car.wreck else {
                return true;
            };
            let expired = wreck.step(dt, &ray, &ground);
            car.speed = wreck.velocity.length();
            !expired
        });
    }

    pub fn configure(&mut self, enabled: bool, count: usize, pace: f32, aggression: f32) {
        self.enabled = enabled;
        self.count = count.min(MAX_TRAFFIC_COUNT);
        self.speed_scale = pace.clamp(0.5, 1.3);
        self.aggression = aggression.clamp(0.0, 1.0);
    }

    pub fn request_reseed(&mut self) {
        self.reseed = true;
    }

    pub fn car_count(&self) -> usize {
        self.cars.len()
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn set_remote_anchors(&mut self, anchors: Vec<RemoteAnchor>) {
        self.remote_anchors = anchors;
    }

    /// MP mode transition helper shared with `Engine::set_mp_traffic_mode`.
    pub fn set_mp_mode(&mut self, mode: u8) {
        let mode = mode.min(2);
        let prev = self.mp_mode;
        self.mp_mode = mode;
        match mode {
            1 => {
                // Host (incl. migration 2 -> 1): keep autonomous traffic,
                // drop guest buffer, reseed if empty so flow continues.
                self.guest_cars.clear();
                self.pending_guest_hits.clear();
                if (prev == 2 || prev == 0 || prev == 1) && self.enabled && self.cars.is_empty() {
                    self.request_reseed();
                }
            }
            2 => {
                // Guest: drop autonomous cars, use guest buffer.
                self.cars.clear();
                self.pending_guest_hits.clear();
            }
            _ => {
                // Singleplayer: drop guest state.
                self.guest_cars.clear();
                self.pending_guest_hits.clear();
            }
        }
    }

    /// Guest ingest: stride-15 interpolated array.
    pub fn set_guest_state(&mut self, data: &[f32]) {
        self.guest_cars.clear();
        if self.mp_mode != 2 {
            return;
        }
        for chunk in data.chunks_exact(MP_SNAPSHOT_STRIDE) {
            if !chunk.iter().all(|v| v.is_finite()) {
                continue;
            }
            // Guard against absurd heights (corrupt snapshot / stale origin).
            if chunk[8].abs() > 5000.0 {
                continue;
            }
            let slot = chunk[0] as usize;
            if slot >= MAX_TRAFFIC_INSTANCES {
                continue;
            }
            let spawn_gen = chunk[1] as u16;
            let model_idx = chunk[2] as usize;
            if self.profiles.is_empty() || model_idx >= self.profiles.len() {
                continue;
            }
            let braking = (chunk[6] as u8) & 1 != 0;
            let is_wreck = ((chunk[6] as u8) >> 1) & 1 != 0;
            self.guest_cars.push(GuestCar {
                slot,
                spawn_gen,
                model_idx,
                color: [chunk[3], chunk[4], chunk[5]],
                braking,
                is_wreck,
                pos: Vec3::new(chunk[7], chunk[8], chunk[9]),
                yaw: chunk[10],
                pitch: chunk[11],
                roll: chunk[12],
                vel: Vec2::new(chunk[13], chunk[14]),
            });
            if self.guest_cars.len() >= MP_SNAPSHOT_MAX {
                break;
            }
        }
    }

    /// Host export (15 Hz): stride-15 flat vec for up to 32 cars.
    pub fn export_snapshot(&self, ground: &dyn Fn(Vec3) -> f32) -> Vec<f32> {
        let mut out = Vec::new();
        if self.mp_mode == 2 {
            return out;
        }
        let sampler = RollSampler { ground, now: self.clock };
        let mut sorted: Vec<&TrafficCar> = self.cars.iter().take(MP_SNAPSHOT_MAX).collect();
        // Keep slot order deterministic (spec: cars.iter().take(32)).
        // `self.cars` is already sorted by priority each step; take in order.
        for c in sorted.drain(..) {
            let (mut pos, dir, roll) = c.pose_with_roll(&self.lanes, self.accumulator, &sampler);
            if c.wreck.is_none() {
                let py = pos.y;
                pos.y = snap_y_to_ground(pos, &|x, z| ground(Vec3::new(x, py, z)), 1.5);
            }
            let fwd = Vec3::new(-dir.x, dir.y, -dir.z).normalize_or_zero();
            let yaw = (-fwd.x).atan2(-fwd.z);
            let pitch = fwd.y.clamp(-1.0, 1.0).asin();
            let flags = (if c.braking { 1u8 } else { 0 }) | (if c.wreck.is_some() { 2u8 } else { 0 });
            let (vx, vz) = if let Some(wreck) = &c.wreck {
                (wreck.velocity.x, wreck.velocity.y)
            } else {
                let h = dir.with_y(0.0).normalize_or_zero();
                (h.x * c.speed, h.z * c.speed)
            };
            let Some(_) = self.profiles.get(c.model_idx) else { continue };
            out.extend_from_slice(&[
                c.slot as f32,
                c.spawn_gen as f32,
                c.model_idx as f32,
                c.color[0], c.color[1], c.color[2],
                flags as f32,
                pos.x, pos.y, pos.z,
                yaw, pitch, roll,
                vx, vz,
            ]);
        }
        out
    }

    /// Grounded alias for `export_snapshot` (same ground-snapped output).
    /// Kept so both `export_snapshot(&ground)` and
    /// `export_snapshot_grounded(&ground)` call shapes compile.
    pub fn export_snapshot_grounded(&self, ground: &dyn Fn(Vec3) -> f32) -> Vec<f32> {
        self.export_snapshot(ground)
    }

    pub fn take_guest_hits(&mut self) -> Vec<f32> {
        let mut out = Vec::with_capacity(self.pending_guest_hits.len() * MP_HIT_STRIDE);
        for h in self.pending_guest_hits.drain(..) {
            out.extend_from_slice(&h);
        }
        out
    }

    /// Host-side guest hit: wreck the exact (slot, spawn_gen) car.
    pub fn apply_remote_hit(
        &mut self,
        slot: u32,
        spawn_gen: u16,
        closing: f32,
        hit: Vec3,
        normal: Vec2,
    ) {
        let closing = closing.clamp(0.0, MP_CLOSING_CAP);
        let Some(car) = self.cars.iter_mut().find(|c| c.slot as u32 == slot && c.spawn_gen == spawn_gen) else {
            return;
        };
        let impact = TrafficImpact { closing, position: hit, normal };
        if car.wreck.is_none() {
            let (position, direction) = car.pose(&self.lanes, self.accumulator);
            let profile = &self.profiles[car.model_idx];
            car.wreck = Some(Wreck::new(
                position,
                direction.x.atan2(direction.z),
                direction.y.atan2(direction.x.hypot(direction.z)),
                car.speed,
                profile.mass,
                profile.length,
            ));
            car.planned = None;
            car.changing = None;
            car.braking = true;
            self.crashes += 1;
        }
        if let Some(wreck) = &mut car.wreck {
            wreck.strike(&impact, MP_R35_MASS);
        }
    }

    pub fn set_count(&mut self, count: usize, position: Vec3, heading: f32) {
        self.count = count.min(MAX_TRAFFIC_COUNT);
        if !self.initial_seeded && self.count > 0 {
            self.initial_seeded = true;
            let context = SpawnContext {
                position,
                heading,
                camera: None,
                speed: 0.0,
            };
            for slot in 0..self.count {
                if self.cars.len() >= INITIAL_CARS {
                    break;
                }
                self.spawn(slot, &context);
            }
        }
    }

    fn spawn(&mut self, slot: usize, context: &SpawnContext<'_>) -> bool {
        if self.profiles.is_empty() {
            return false;
        }
        let player = context.position;
        let (min_range, max_range) = if context.camera.is_some() {
            ((context.speed.abs() * 2.5).clamp(100.0, 240.0), SPAWN_RANGE)
        } else {
            (65.0, INITIAL_SPAWN_RANGE)
        };
        let forward = Vec3::new(context.heading.sin(), 0.0, context.heading.cos());
        let runtime = context.camera.is_some();
        if runtime {
            self.refresh_player_match(player, forward);
        }
        self.spawn_candidates.clear();
        for x in cell(player.x - max_range)..=cell(player.x + max_range) {
            for z in cell(player.z - max_range)..=cell(player.z + max_range) {
                if let Some(points) = self.spawn_grid.get(&(x, z)) {
                    self.spawn_candidates
                        .extend(points.iter().copied().filter(|point| {
                            // JS spawn(): kapalı şerit + kavşak üstü adaya doğum yok.
                            // Kavşak/60-150 filtresi grid kuruluşunda var; kapalı şerit dinamik, burada elenir.
                            if self.lanes.get(point.lane_idx).is_some_and(|lane| self.closed_lanes.contains(&lane.id)) {
                                return false;
                            }
                            let distance = horizontal_distance_squared(point.position, player);
                            distance >= min_range * min_range
                                && distance <= max_range * max_range
                                && (point.position.y - player.y).abs() <= 5.0
                        }));
                }
            }
        }

        // Yakına öncelik: 32 araç halkanın her yerine değil, oyuncunun çevresine yığılır.
        // İlk denemeler en yakın üçte birden (görüş dışı kuralı hâlâ patlamayı engeller).
        self.spawn_candidates.sort_by(|a, b| {
            horizontal_distance_squared(a.position, player)
                .total_cmp(&horizontal_distance_squared(b.position, player))
        });

        // Model seçimi adaydan önce: ağır/yavaş kamyon kuralı (hızlı/sol şeritten kaçınma)
        // aday eleme aşamasında model sınıfını bilmek ister.
        let model_idx =
            (self.next_rand() * self.profiles.len() as f32) as usize % self.profiles.len();
        let truck = {
            let profile = &self.profiles[model_idx];
            profile.max_speed <= 30.0 || profile.mass >= 2500.0
        };

        // Oyuncu şeridi ileri-zincir rezervi: count >= 8 iken ilk slotlar, oyuncunun
        // şeridinin `next` zinciri boyunca 150-450 m ileriye doğar (frustum vetosu +
        // 13 m / 40 m aralık aynen uygulanır, pop-in yok).
        if runtime && self.count >= 8 && slot < CHAIN_RESERVE_SLOTS {
            if let Some(matched) = self.matched_lane {
                let chain = self.forward_chain_points(player, matched);
                for point in chain {
                    if self.candidate_blocked(&point, player, forward, context.camera, truck) {
                        continue;
                    }
                    self.push_car(slot, point, model_idx);
                    return true;
                }
            }
        }

        if !runtime {
            let near_pool = (self.spawn_candidates.len() / 3).max(1);
            for attempt in 0..SPAWN_ATTEMPTS.min(self.spawn_candidates.len()) {
                let pool = if attempt < 3 { near_pool } else { self.spawn_candidates.len() };
                let candidate = (self.next_rand() * pool as f32) as usize;
                let point = self.spawn_candidates.swap_remove(candidate);
                if self.candidate_blocked(&point, player, forward, context.camera, truck) {
                    continue;
                }
                self.push_car(slot, point, model_idx);
                return true;
            }
            return false;
        }

        // Runtime: denemelerin ~%68'i ileri koniden (±40°, dot > 0.75);
        // birleşen/kesişen kollar için çok yönlü havuza düşülür.
        let mut full = std::mem::take(&mut self.spawn_candidates);
        let mut forward_pool = Vec::new();
        full.retain(|point| {
            if is_forward_cone(point.position, player, forward) {
                forward_pool.push(*point);
                false
            } else {
                true
            }
        });
        let attempts = SPAWN_ATTEMPTS.min(full.len() + forward_pool.len());
        for _ in 0..attempts {
            if full.is_empty() && forward_pool.is_empty() {
                break;
            }
            let use_forward =
                !forward_pool.is_empty() && (full.is_empty() || self.next_rand() < FORWARD_BIAS);
            let point = if use_forward {
                let index =
                    (self.next_rand() * forward_pool.len() as f32) as usize % forward_pool.len();
                let point = forward_pool.swap_remove(index);
                if let Some(other) = full
                    .iter()
                    .position(|other| other.lane_idx == point.lane_idx && other.at == point.at)
                {
                    full.swap_remove(other);
                }
                point
            } else {
                if full.is_empty() {
                    continue;
                }
                let index = (self.next_rand() * full.len() as f32) as usize % full.len();
                let point = full.swap_remove(index);
                if let Some(other) = forward_pool
                    .iter()
                    .position(|other| other.lane_idx == point.lane_idx && other.at == point.at)
                {
                    forward_pool.swap_remove(other);
                }
                point
            };
            if self.candidate_blocked(&point, player, forward, context.camera, truck) {
                continue;
            }
            self.push_car(slot, point, model_idx);
            return true;
        }
        false
    }

    /// Yeni doğum: model/renk/sürücü mizacı her seferinde PRNG ile çeşitlenir
    /// (slot'a yapışık `slot % N` yok; `slot_models` güncel tutulur).
    fn push_car(&mut self, slot: usize, point: SpawnPoint, model_idx: usize) {
        let limit = self.lanes[point.lane_idx].edge(point.at).speed;
        let (max_speed, vintage) = {
            let profile = &self.profiles[model_idx];
            (profile.max_speed, profile.vintage)
        };
        self.slot_spawns[slot] = self.slot_spawns[slot].wrapping_add(1);
        let spawn_id = self.slot_spawns[slot];
        self.slot_gens[slot] = self.slot_gens[slot].wrapping_add(1);
        let color = self.palette_pick(vintage);
        let speed_factor = 0.65 + self.next_rand() * 0.30;
        self.slot_models[slot] = Some(model_idx);
        self.cars.push(TrafficCar {
            last_gap: f32::INFINITY,
            lane_idx: point.lane_idx,
            s: point.at,
            speed: max_speed.min(limit * 0.70 * self.speed_scale),
            speed_factor,
            model_idx,
            color,
            braking: false,
            slot,
            spawn_gen: self.slot_gens[slot],
            unseen_for: 0.0,
            stopped_for: 0.0,
            watchdog_stuck: 0.0,
            watchdog_nudged: false,
            planned: None,
            changing: None,
            change_cooldown: 0.0,
            wreck: None,
            last_turn_entry: point.at - 0.01,
            spawn: spawn_id,
        });
    }

    /// Aday eleme: `true` = veto. Sıra: ters-yön, frustum (≤508 m),
    /// ayna-arka, 13 m / 40 m aralık, rol/öncelik ağırlığı, paralel şerit dengesi, kamyon kuralı.
    fn candidate_blocked(
        &mut self,
        point: &SpawnPoint,
        player: Vec3,
        forward: Vec3,
        camera: Option<&Frustum>,
        truck: bool,
    ) -> bool {
        if point.direction.with_y(0.0).normalize_or_zero().dot(forward) < ONCOMING_DOT {
            return true;
        }
        if camera.is_some_and(|frustum| {
            horizontal_distance_squared(point.position, player)
                <= (DRAW_RANGE + SPAWN_RADIUS).powi(2)
                && frustum.intersects_sphere(
                    world_position(point.position, player) + Vec3::Y * 0.8,
                    SPAWN_RADIUS,
                )
        }) {
            return true;
        }
        if camera.is_some() && is_rear_mirror(point.position, player, forward) {
            return true;
        }
        if self.cars.iter().any(|car| {
            let (position, _) = car.pose(&self.lanes, 0.0);
            (position.y - point.position.y).abs() < 3.0
                && (horizontal_distance_squared(position, point.position) < 13.0_f32.powi(2)
                    || (car.lane_idx == point.lane_idx && (car.s - point.at).abs() < 40.0))
        }) {
            return true;
        }
        // Rol/öncelik ağırlığı: rampa kütüğü (rol 2 / negatif öncelik) çoğunlukla elenir,
        // otoyol (rol 4 / yüksek öncelik) her zaman geçer.
        let weight = self.lane_spawn_weight(point.lane_idx);
        if weight < 1.0 && self.next_rand() > weight {
            return true;
        }
        // Paralel şerit dengeleme: `laneChanges` komşuluğunda daha boş şerit varken
        // kalabalık şeride yığılma çoğunlukla engellenir.
        let siblings = self.sibling_lanes_at(point.lane_idx, point.at);
        let occupancy = self.lane_occupancy(point.lane_idx);
        if !siblings.is_empty()
            && siblings
                .iter()
                .any(|&sibling| self.lane_occupancy(sibling) < occupancy)
            && self.next_rand() < 0.6
        {
            return true;
        }
        // Kamyon kuralı: yavaş/ağır araç, daha yavaş komşu şerit boşken hızlı şeride doğmaz.
        if truck {
            if let Some(lane) = self.lanes.get(point.lane_idx) {
                if lane.speed_mps >= 25.0
                    && !self.closed_lanes.contains(&lane.id)
                    && siblings.iter().any(|&sibling| {
                        self.lanes.get(sibling).is_some_and(|other| {
                            other.speed_mps < lane.speed_mps
                                && !self.closed_lanes.contains(&other.id)
                                && self.lane_occupancy(sibling) <= occupancy
                        })
                    })
                {
                    return true;
                }
            }
        }
        false
    }

    fn lane_spawn_weight(&self, lane_idx: usize) -> f32 {
        let (role, priority) = self
            .lanes
            .get(lane_idx)
            .map_or((0, 0), |lane| (lane.role, lane.priority));
        lane_role_weight(role, priority)
    }

    fn lane_occupancy(&self, lane_idx: usize) -> usize {
        self.cars.iter().filter(|car| car.lane_idx == lane_idx).count()
    }

    /// `laneChanges` komşuluğu: aynı bölgede (`at` çakışması) paralel şeritler.
    fn sibling_lanes_at(&self, lane_idx: usize, at: f32) -> Vec<usize> {
        const OVERLAP: f32 = 80.0;
        let mut siblings = Vec::new();
        if let Some(lane) = self.lanes.get(lane_idx) {
            for route in &lane.changes {
                if (route.at - at).abs() < OVERLAP
                    && !siblings.contains(&route.end)
                    && self
                        .lanes
                        .get(route.end)
                        .is_none_or(|other| !self.closed_lanes.contains(&other.id))
                {
                    siblings.push(route.end);
                }
            }
        }
        for (index, lane) in self.lanes.iter().enumerate() {
            if index == lane_idx || siblings.contains(&index) {
                continue;
            }
            let overlaps = lane
                .changes
                .iter()
                .any(|route| route.end == lane_idx && (route.end_at - at).abs() < OVERLAP);
            if overlaps
                && self
                    .lanes
                    .get(index)
                    .is_none_or(|other| !self.closed_lanes.contains(&other.id))
            {
                siblings.push(index);
            }
        }
        siblings
    }

    /// Oyuncu harita eşleştirme: ~1 sn'de bir (ya da oyuncu 15 m'den çok oynadıysa)
    /// en yakın şeridi bulur (yatay < 6 m, |Δy| < 3 m, şerit yönü · ileri > 0.7).
    fn refresh_player_match(&mut self, player: Vec3, forward: Vec3) {
        let stale = self.matched_lane.is_none()
            || self.clock - self.matched_clock > 1.0
            || horizontal_distance_squared(self.matched_pos, player) > 225.0;
        if !stale {
            return;
        }
        self.matched_lane = self.find_player_lane(player, forward);
        self.matched_clock = self.clock;
        self.matched_pos = player;
    }

    fn find_player_lane(&self, player: Vec3, forward: Vec3) -> Option<(usize, f32)> {
        let mut best: Option<(usize, f32, f32)> = None;
        for (index, lane) in self.lanes.iter().enumerate() {
            if self.closed_lanes.contains(&lane.id) {
                continue;
            }
            for (edge, window) in lane.points.windows(2).enumerate() {
                let (a, b) = (window[0], window[1]);
                let delta = b - a;
                let len_sq = delta.length_squared();
                if len_sq <= 1e-8 {
                    continue;
                }
                let t = ((player - a).dot(delta) / len_sq).clamp(0.0, 1.0);
                let closest = a + delta * t;
                let gap = horizontal_distance_squared(closest, player);
                if gap >= 36.0 || (closest.y - player.y).abs() >= 3.0 {
                    continue;
                }
                if horizontal(delta).dot(forward) <= 0.7 {
                    continue;
                }
                let at = lane.cum_dist[edge] + len_sq.sqrt() * t;
                if best.is_none_or(|(_, _, known)| gap < known) {
                    best = Some((index, at, gap));
                }
            }
        }
        best.map(|(index, at, _)| (index, at))
    }

    /// Eşleşen şeridin `next` zinciri boyunca oyuncunun 150-450 m ilerisindeki adaylar.
    fn forward_chain_points(&self, player: Vec3, matched: (usize, f32)) -> Vec<SpawnPoint> {
        let mut out = Vec::new();
        let mut lane_idx = matched.0;
        let mut seg_start = matched.1;
        let mut base = 0.0;
        let mut guard = 0;
        while guard < 16 {
            guard += 1;
            let Some(lane) = self.lanes.get(lane_idx) else {
                break;
            };
            if self.closed_lanes.contains(&lane.id) {
                break;
            }
            let mut s = seg_start + 8.0;
            while s < lane.total_len {
                let along = base + (s - seg_start);
                if along > CHAIN_MAX_AHEAD {
                    break;
                }
                if along >= CHAIN_MIN_AHEAD {
                    let (position, direction) = lane.sample(s);
                    if (position.y - player.y).abs() <= 5.0
                        && lane.edge(s).junction.is_none()
                        && lane.total_len - s >= 30.0
                    {
                        out.push(SpawnPoint {
                            lane_idx,
                            at: s,
                            position,
                            direction,
                        });
                    }
                }
                s += 16.0;
            }
            base += lane.total_len - seg_start;
            if base > CHAIN_MAX_AHEAD {
                break;
            }
            let next = lane.next.iter().copied().find(|&candidate| {
                self.lanes
                    .get(candidate)
                    .is_none_or(|other| !self.closed_lanes.contains(&other.id))
            });
            match next {
                Some(target) => {
                    lane_idx = target;
                    seg_start = 0.0;
                }
                None => break,
            }
        }
        out
    }

    pub fn step(&mut self, dt: f32, player_pos: Vec3, heading: f32, speed: f32, camera: &Frustum) {
        if self.mp_mode == 2 {
            return;
        }
        if !self.enabled || self.count == 0 {
            return;
        }
        self.accumulator += dt.min(0.1);
        while self.accumulator >= STEP {
            self.accumulator -= STEP;
            self.step_traffic(player_pos, heading, speed, camera);
        }
    }

    fn step_traffic(&mut self, player_pos: Vec3, heading: f32, speed: f32, camera: &Frustum) {
        self.initial_seeded = true;
        let dt = STEP;
        self.clock += dt;
        // Dual-driver snapshot (avoid borrow conflicts with car iter_mut).
        let remotes: Vec<RemoteAnchor> = if self.mp_mode == 1 { self.remote_anchors.clone() } else { Vec::new() };
        let split_mode = self.mp_mode == 1
            && !remotes.is_empty()
            && remotes.iter().all(|r| horizontal_distance_squared(r.pos, player_pos) > MP_SPLIT_DISTANCE * MP_SPLIT_DISTANCE);
        if std::mem::take(&mut self.reseed) {
            let safe_distance = (speed.abs() * 2.5).clamp(100.0, 240.0);
            self.cars.retain(|car| {
                let position = car.pose(&self.lanes, 0.0).0;
                car.wreck.is_some()
                    || horizontal_distance_squared(position, player_pos) < safe_distance.powi(2)
                    || camera.intersects_sphere(
                        world_position(position, player_pos) + Vec3::Y * 0.8,
                        SPAWN_RADIUS,
                    )
            });
            self.spawn_delay = 0.0;
        }
        let headway = 1.95 - 1.1 * self.aggression;
        let standstill = 5.0 - 2.0 * self.aggression;
        // Watchdog görünürlük kararı için oyuncu ileri yönü (koni/ayna testi).
        let player_forward = Vec3::new(heading.sin(), 0.0, heading.cos());
        self.cars.sort_by(|a, b| {
            self.lanes[b.lane_idx]
                .priority
                .cmp(&self.lanes[a.lane_idx].priority)
                .then_with(|| b.s.total_cmp(&a.s))
        });
        self.snapshots.clear();
        self.snapshots.extend(
            self.cars
                .iter()
                .map(|car| car.snapshot(&self.lanes, self.profiles[car.model_idx].length)),
        );
        let mut wreck_gaps = [(f32::INFINITY, 0.0); MAX_TRAFFIC_INSTANCES];
        for wreck in self.cars.iter().filter_map(|car| car.wreck.as_ref()) {
            for car in self.cars.iter().filter(|car| car.wreck.is_none()) {
                let (position, forward) = car.pose(&self.lanes, 0.0);
                if (wreck.position.y - position.y).abs() <= 3.0 {
                    let distance =
                        wreck.gap(position, forward, self.profiles[car.model_idx].length);
                    if distance < wreck_gaps[car.slot].0 {
                        wreck_gaps[car.slot] = (distance, wreck.velocity.length());
                    }
                }
            }
        }
        for (index, car) in self.cars.iter_mut().enumerate() {
            if car.wreck.is_some() {
                continue;
            }
            let profile = &self.profiles[car.model_idx];
            let lane = car.lane(&self.lanes);
            let lane_len = lane.total_len;
            // JS: devam şeridi kapalıysa yok sayılır (biten şerit gibi davranır).
            let next_lane = lane.next.iter().copied().find(|&next| {
                self.lanes
                    .get(next)
                    .is_none_or(|lane| !self.closed_lanes.contains(&lane.id))
            });
            let here = lane.edge(car.s);
            let ahead_at = car.s + (car.speed * 1.4).max(4.0);
            let upcoming = lane.edge(ahead_at);
            let speed_limit = here.speed.min(upcoming.speed);
            // Toll-plaza kapsamı: aynı kavşaktaki araç, yalnız aynı yaklaşım
            // şeridindeyse ya da dönüş girişine 8 m'den yakınsa bloklar.
            // Farklı gişe şeritleri birbirini 33 m öteden donduramaz.
            let junction_ahead_pos = lane.sample(ahead_at).0;
            let junction_stop = upcoming
                .junction
                .filter(|junction| {
                    here.junction != Some(*junction)
                        && self.snapshots.iter().any(|other| {
                            other.slot != car.slot
                                && other.junction == Some(*junction)
                                && (other.lane_idx == car.lane_idx
                                    || horizontal_distance_squared(
                                        other.position,
                                        junction_ahead_pos,
                                    ) < 8.0_f32.powi(2))
                        })
                })
                .map(|_| (lane.cum_dist[lane.edge_index(ahead_at)] - car.s - 2.0).max(0.0));
            let (pos, forward) = lane.sample(car.s);
            let mut gap = distance_ahead(pos, forward, player_pos, profile.length);
            let mut ahead_speed = if gap.is_finite() {
                speed.max(0.0)
            } else {
                f32::INFINITY
            };
            // MP host reactivity: guest anchor also brakes / blocks.
            for anchor in remotes.iter() {
                    let rgap = distance_ahead(pos, forward, anchor.pos, profile.length);
                    if rgap < gap {
                        gap = rgap;
                        ahead_speed = anchor.speed.max(0.0);
                    }
                }
            let (distance, wreck_speed) = wreck_gaps[car.slot];
            if distance < gap {
                gap = distance;
                ahead_speed = wreck_speed;
            }
            for other in &self.snapshots {
                if other.slot == car.slot || other.wrecked {
                    continue;
                }
                let distance =
                    if car.changing.is_none() && !other.committed && other.lane_idx == car.lane_idx
                    {
                        let along = other.at - car.s;
                        if along <= 0.0 {
                            continue;
                        }
                        along - (profile.length + other.length) * 0.5
                    } else if let Some(merge) = other.changing.filter(|_| other.committed) {
                        if car.lane_idx == merge.end
                            && car.s + (profile.length + other.length) * 0.5 >= merge.end_at
                        {
                            continue;
                        }
                        distance_ahead(pos, forward, other.position, profile.length)
                    } else {
                        continue;
                    };
                if distance < gap {
                    gap = distance;
                    ahead_speed = other.speed;
                }
            }

            car.change_cooldown = (car.change_cooldown - dt).max(0.0);
            // JS step: planın hedefi kapandıysa plan düşer.
            if car.planned.as_ref().is_some_and(|plan| {
                self.lanes
                    .get(plan.route.end)
                    .is_some_and(|end| self.closed_lanes.contains(&end.id))
            }) {
                car.planned = None;
            }
            if car.planned.is_none() && car.changing.is_none() {
                let lane_idx = car.lane_idx;
                car.planned = choose_turn(&self.lanes, lane_idx, car, &self.closed_lanes);
            }
            if car.planned.is_none()
                && car.changing.is_none()
                && car.change_cooldown == 0.0
                && here.junction.is_none()
            {
                car.planned = choose_lane_change(
                    &self.lanes,
                    car,
                    gap,
                    ahead_speed,
                    player_pos,
                    speed,
                    &self.snapshots,
                    &self.closed_lanes,
                );
            }
            let planned = car.planned.as_ref();
            let turn_limit = planned.map_or(f32::INFINITY, |change| {
                (change.path.speed_mps.powi(2) + 5.0 * (change.route.at - car.s).max(0.0)).sqrt()
            });
            let plan_at = planned
                .filter(|change| {
                    if !exit_has_space(
                        &self.lanes,
                        car,
                        change,
                        player_pos,
                        speed,
                        &self.snapshots,
                        false,
                    ) {
                        return false;
                    }
                    for anchor in remotes.iter() {
                        if !exit_has_space(
                            &self.lanes,
                            car,
                            change,
                            anchor.pos,
                            anchor.speed,
                            &self.snapshots,
                            false,
                        ) {
                            return false;
                        }
                    }
                    true
                })
                .map(|change| change.route.at);
            if plan_at.is_none() {
                if let Some(change) = planned {
                    if change.lateral {
                        car.planned = None;
                    } else {
                        let stop_gap = (change.route.at - car.s).max(0.0) + 1.0;
                        if stop_gap < gap {
                            gap = stop_gap;
                            ahead_speed = 0.0;
                        }
                    }
                }
            }
            let exit_open = car.changing.as_ref().is_some_and(|change| {
                if !exit_has_space(
                    &self.lanes,
                    car,
                    change,
                    player_pos,
                    speed,
                    &self.snapshots,
                    true,
                ) {
                    return false;
                }
                for anchor in remotes.iter() {
                    if !exit_has_space(
                        &self.lanes,
                        car,
                        change,
                        anchor.pos,
                        anchor.speed,
                        &self.snapshots,
                        true,
                    ) {
                        return false;
                    }
                }
                true
            });
            if car.changing.is_some() && !exit_open {
                let stop_gap = (lane_len - car.s - CAR_LENGTH * 0.5).max(0.0) + 1.0;
                if stop_gap < gap {
                    gap = stop_gap;
                    ahead_speed = 0.0;
                }
            }
            // Devamı olan kola öncelik: önce kendisi süren (next/turn) adaya
            // ak, çıkmaz kola yalnız yedek olarak düş.
            let next_blocked = |next: &usize| {
                self.snapshots.iter().any(|other| {
                    other.slot != car.slot
                        && !other.wrecked
                        && !other.committed
                        && other.lane_idx == *next
                        && other.at < 15.0
                })
            };
            let next_open = next_lane
                .filter(|next| {
                    !next_blocked(next)
                        && self.lanes.get(*next).is_some_and(|lane| {
                            !lane.next.is_empty() || !lane.turns.is_empty()
                        })
                })
                .or_else(|| next_lane.filter(|next| !next_blocked(next)));
            let end_speed = if plan_at.is_some() || exit_open || next_open.is_some() {
                f32::INFINITY
            } else {
                (4.0 * (lane_len - car.s - if car.changing.is_some() { 0.15 } else { 2.0 }))
                    .max(0.0)
                    .sqrt()
            };
            if let Some(stop) = junction_stop.filter(|stop| *stop < gap) {
                gap = stop;
                ahead_speed = 0.0;
            }
            let mut desired = (speed_limit.min(turn_limit) * car.speed_factor * self.speed_scale)
                .min(profile.max_speed)
                .min(end_speed)
                .min((ahead_speed + (gap - standstill - car.speed * headway) * 0.65).max(0.0));
            // Görünür kilitlenme kurtarma: önü boş ama 8 sn+ duruyorsa (bayat blok),
            // güvenli emekleme (1.5 m/s). Yan şerit geçişi de 12 sn+ açık alanda
            // emekleyebilir (yol ortası donma yerine yavaş toparlanma).
            let lateral = car.changing.as_ref().is_some_and(|change| change.lateral);
            if car.stopped_for > 8.0
                && gap > 20.0
                && (!lateral || car.stopped_for > 12.0)
            {
                let (cpos, _) = car.lane(&self.lanes).sample(car.s);
                let caway = horizontal_distance_squared(cpos, player_pos);
                let chidden = !camera.intersects_sphere(
                    world_position(cpos, player_pos) + Vec3::Y * 0.8,
                    SPAWN_RADIUS,
                );
                if !chidden && caway < 60.0_f32.powi(2) {
                    desired = desired.max(1.5);
                }
            }
            let decel = if gap < standstill + car.speed * 0.8 {
                8.5
            } else {
                6.0
            };
            car.braking = brake_lights(car.speed, desired);
            car.last_gap = gap;
            let acceleration = 1.3 + profile.dynamic + 0.6 * self.aggression;
            car.speed += (desired - car.speed).clamp(-decel * dt, acceleration * dt);
            let movement = (car.speed * dt).min((gap - 1.0).max(0.0));
            car.speed = movement / dt;
            car.s = (car.s + movement).min(lane_len);

            if plan_at.is_some_and(|at| car.s >= at - 0.001) {
                if let Some(change) = car.planned.take() {
                    car.s = (car.s - change.route.at).clamp(0.0, change.path.total_len);
                    car.changing = Some(change);
                }
            } else if exit_open && car.s >= lane_len - 0.02 {
                if let Some(change) = car.changing.take() {
                    car.lane_idx = change.route.end;
                    let target_len = self
                        .lanes
                        .get(change.route.end)
                        .map_or(change.route.end_at + 2.0, |lane| lane.total_len);
                    car.s = change
                        .route
                        .end_at
                        .min((target_len - 2.0).max(0.0));
                    car.last_turn_entry = car.s - 0.01;
                    if change.lateral {
                        car.change_cooldown = 15.0;
                        self.completed_lane_changes += 1;
                    }
                }
            } else if car.s >= lane_len {
                if let Some(next) = next_open {
                    car.lane_idx = next;
                    car.s = 0.0;
                    car.last_turn_entry = -0.01;
                    car.planned = None;
                }
            }

            let (pos, _) = car.lane(&self.lanes).sample(car.s);
            let away = horizontal_distance_squared(pos, player_pos);
            // MP shared retention: within HIDE_RANGE of either host or any remote.
            let min_remote_d2 = remotes.iter()
                .map(|r| horizontal_distance_squared(pos, r.pos))
                .fold(f32::INFINITY, f32::min);
            let _shared_away = away.min(min_remote_d2);
            // Görülmüş = render mesafesi içinde ya da kamerada: 260-500m ölü bölgesi kalkar,
            // birleşen kolların akışı yaşar (6sn kuralı aynen durur).
            let mut seen = away < DRAW_RANGE.powi(2)
                || camera.intersects_sphere(
                    world_position(pos, player_pos) + Vec3::Y * 0.8,
                    SPAWN_RADIUS,
                );
            if self.mp_mode == 1 && min_remote_d2 < DRAW_RANGE.powi(2) {
                seen = true;
            }
            car.unseen_for = if seen { 0.0 } else { car.unseen_for + dt };
            car.stopped_for = if car.speed < 0.25 {
                car.stopped_for + dt
            } else {
                0.0
            };
            // Watchdog sayacı: yavaş + koridorda gerçek engel yoksa işler.
            // last_gap'e bakılmaz (rezervasyon/stop mantığı gap'i küçültebilir);
            // yalnız geometrik koridordaki gerçek araç/vrak/oyuncu sıfırlar.
            let (_, dir) = car.lane(&self.lanes).sample(car.s);
            let mut real_blocker = has_real_blocker(
                &self.snapshots,
                car.slot,
                pos,
                dir,
                player_pos,
                profile.length,
            );
            if !real_blocker {
                for anchor in remotes.iter() {
                    if has_real_blocker(&self.snapshots, car.slot, pos, dir, anchor.pos, profile.length) {
                        real_blocker = true;
                        break;
                    }
                }
            }
            if car.speed < 0.5 && !real_blocker {
                car.watchdog_stuck += dt;
            } else {
                car.watchdog_stuck = 0.0;
                car.watchdog_nudged = false;
            }
            // Yakın-görünür hayalet-tıkanıklık: önce şerit hedefini iptal edip
            // yola devam etmeyi dene (uzak/görüş-dışı retain'de sessizce düşer).
            if car.watchdog_stuck >= WATCHDOG_NUDGE_AFTER
                && !car.watchdog_nudged
                && (car.planned.is_some()
                    || car.changing.as_ref().is_some_and(|change| change.lateral))
                && away < WATCHDOG_NEAR_DIST.powi(2)
                && seen
                && (is_forward_cone(pos, player_pos, player_forward)
                    || is_rear_mirror(pos, player_pos, player_forward))
                && watchdog_nudge(&self.lanes, car, player_pos, speed, &self.snapshots)
            {
                car.watchdog_nudged = true;
            }
            self.snapshots[index] = car.snapshot(&self.lanes, profile.length);
        }

        let heading_sin = heading.sin();
        let heading_cos = heading.cos();
        // retain kapanışı `&self` ödünç alırken `&mut self.cars` ister; kapalı kümesini kopyala.
        let closed: HashSet<u32> = self.closed_lanes.clone();
        let lane_ids: Vec<u32> = self.lanes.iter().map(|lane| lane.id).collect();
        let lane_next: Vec<Vec<usize>> = self.lanes.iter().map(|lane| lane.next.clone()).collect();
        let count = self.count;
        self.cars.retain(|car| {
            if car.wreck.is_some() {
                return true;
            }
            let (position, direction) = car.pose(&self.lanes, 0.0);
            let away = horizontal_distance_squared(position, player_pos);
            // MP shared retention: nearest remote distance.
            let remote_near: f32 = remotes.iter()
                .map(|r| horizontal_distance_squared(position, r.pos))
                .fold(f32::INFINITY, f32::min);
            let shared_away = away.min(remote_near);
            let hidden = !camera.intersects_sphere(
                world_position(position, player_pos) + Vec3::Y * 0.8,
                SPAWN_RADIUS,
            );
            let lane = car.lane(&self.lanes);
            let remaining = lane.total_len - car.s;
            // JS: kapalı şeritte plansız (turn'e girmemiş) araç tutulmaz; devam da kapalıya göre hesaplanır.
            let lane_closed = car.changing.is_none()
                && lane_ids.get(car.lane_idx).is_some_and(|id| closed.contains(id));
            // Değişimde olmayan araçta yol ana şerittir; kapalı devam = devam yok.
            let open_continuation = lane_next.get(car.lane_idx).is_some_and(|next| {
                next.iter()
                    .any(|&n| lane_ids.get(n).is_none_or(|id| !closed.contains(id)))
            });
            let no_continuation = !open_continuation && car.changing.is_none();
            // Gore/kavşak ağzında kitlenen onaylı geçiş (hem lateral hem turn): exit kapalı + 6 sn+ durma.
            // Görüş dışı ya da 25 m öteden sonra temizlenir, 12 sn+ her yerde düşer.
            let changing_stuck = car.changing.is_some() && car.stopped_for > 6.0;
            // Turn girişinde stop_gap'te (last_gap ~ 1 m) beklerken 8 sn+ donan planlı araç.
            let turn_wait_stuck = car.planned.is_some() && car.stopped_for > 8.0;
            // Çıkmaz şerit tuzağı: 2 m kala fren + plansız + 3.5 m kaldı.
            // Görüş dışındaysa 4 sn+, görüş içindeyse bile 6 sn+ sonra düşer.
            let dead_end_trap = no_continuation
                && car.planned.is_none()
                && remaining < 3.5
                && car.stopped_for > 4.0;
            let lateral = car.changing.as_ref().is_some_and(|change| change.lateral);
            // traffic.js: kilitlenme = 8 sn'den uzun duruyor, önü boş (gap > 20) ve yan şerit geçişinde değil
            let deadlock = car.stopped_for > 8.0 && car.last_gap > 20.0 && !lateral;
            // Watchdog: hayalet-tıkanıklık (gerçek engel yok, hız <0.5). Uzak ya da
            // kamera/ön-koni dışıysa 7 sn'de sessizce düşer (yeniden doğum kamera
            // dışı olur); 12 sn'de her yerde düşer. Gerçek kuyruk sayacı sıfırlar,
            // bu kollar kuyruğa dokunmaz.
            let player_fwd = Vec3::new(heading_sin, 0.0, heading_cos);
            let in_view = !hidden
                && (is_forward_cone(position, player_pos, player_fwd)
                    || is_rear_mirror(position, player_pos, player_fwd));
            let watchdog_far = car.wreck.is_none()
                && car.watchdog_stuck > WATCHDOG_FAR_AFTER
                && (away > WATCHDOG_NEAR_DIST.powi(2) || !in_view);
            let watchdog_hard =
                car.wreck.is_none() && car.watchdog_stuck > WATCHDOG_HARD_AFTER;
            let flow = direction.with_y(0.0).normalize_or_zero();
            let reversed = speed > 8.0
                && away > 60.0_f32.powi(2)
                && flow.x * heading_sin + flow.z * heading_cos < ONCOMING_DOT - 0.25;
            !(shared_away > HIDE_RANGE.powi(2)
                // JS: kapalı şeritteki araç (turn'e girmediyse) anında düşer, yenisi açık şeritte doğar.
                || lane_closed
                // Yoğunluk düşen fazla araçlar yalnız RETIRE_RANGE (300 m) ötesinde kaldırılır (görsel şart yok)
                || (car.slot >= count && shared_away > 300.0_f32.powi(2))
                || (car.unseen_for > 6.0 && remote_near > MP_REMOTE_RETAIN.powi(2))
                || (deadlock && hidden && away > 12.0_f32.powi(2))
                || (deadlock && car.stopped_for > 20.0 && away > 25.0_f32.powi(2))
                // Çıkmaz şerit sonu: devamı/planı yok, 3 m kaldı, uzakta -> sil
                || (no_continuation && car.planned.is_none() && remaining < 3.0 && away > 70.0_f32.powi(2))
                || (car.stopped_for > 12.0 && away > 160.0_f32.powi(2))
                // Kilitli geçiş (lateral veya turn, gore/kavşak ağzı): görüş dışı/uzaktaysa 6 sn+, her yerde 12 sn+ düşer.
                || (changing_stuck && (hidden || away > 25.0_f32.powi(2)))
                || (car.changing.is_some() && car.stopped_for > 12.0)
                // Turn girişinde takılı kalan araç: görüş dışı/uzaktaysa 8 sn+, her yerde 14 sn+ düşer.
                || (turn_wait_stuck && (hidden || away > 25.0_f32.powi(2)))
                || (car.planned.is_some() && car.stopped_for > 14.0)
                // Çıkmaz tuzak: görüş dışı 4 sn+, görüş içi dahil 6 sn+ düşer (mesafeden bağımsız).
                || (dead_end_trap && (hidden || car.stopped_for > 6.0))
                // Gişe/rampa ağzında hayalet duruş: önü geometrik boşken 6 sn+ şerit sonuna yakın takılan araç temizlenir.
                || (car.wreck.is_none()
                    && car.watchdog_stuck > 6.0
                    && car.stopped_for > 6.0
                    && remaining < 8.0)
                // Takılı GC (görüşten bağımsız): yolu açık ama 15 sn+ kıpırdamayan
                // ya da 20 sn+ tamamen donmuş hiçbir sağlıklı araç ölümsüz kalmaz.
                || (car.stopped_for > 15.0 && car.last_gap > 8.0)
                || car.stopped_for > 20.0
                || (car.stopped_for > 12.0 && hidden)
                // Şerit sonunda yan şeride geçemeyip bekleyen araç: görüş dışında ya da 25 m'den uzaksa sil
                || (car.stopped_for > 10.0
                    && no_continuation
                    && remaining < 4.0
                    && (away > 25.0_f32.powi(2) || hidden))
                || (car.stopped_for > 20.0 && away > 60.0_f32.powi(2))
                || watchdog_far
                || watchdog_hard
                || reversed)
        });

        self.spawn_delay -= dt;
        if self.spawn_delay <= 0.0 {
            let active = self.cars.iter().filter(|car| car.slot < self.count).count();
            let hungry = (active as f32) < self.count as f32 * 0.75;
            let slot = (0..self.count).find(|&slot| self.cars.iter().all(|car| car.slot != slot));
            let spawned = if split_mode {
                match slot {
                    Some(s) if s % 2 == 1 => {
                        // Odd slots spawn around the split guest anchor.
                        let anchor = remotes
                            .iter()
                            .filter(|r| horizontal_distance_squared(r.pos, player_pos) > MP_SPLIT_DISTANCE * MP_SPLIT_DISTANCE)
                            .min_by(|a, b| horizontal_distance_squared(a.pos, player_pos).total_cmp(&horizontal_distance_squared(b.pos, player_pos)))
                            .or_else(|| remotes.first());
                        if let Some(a) = anchor {
                            let context = SpawnContext {
                                position: a.pos,
                                heading: a.heading,
                                camera: None,
                                speed: a.speed,
                            };
                            let ok = self.spawn(s, &context);
                            if ok {
                                // Veto pop-in within 75 m of the guest.
                                if let Some(car) = self.cars.iter().find(|c| c.slot == s) {
                                    let (p, _) = car.pose(&self.lanes, 0.0);
                                    if horizontal_distance_squared(p, a.pos) < MP_GUEST_SPAWN_EXCLUSION.powi(2) {
                                        self.cars.retain(|c| c.slot != s);
                                        false
                                    } else {
                                        true
                                    }
                                } else {
                                    false
                                }
                            } else {
                                false
                            }
                        } else {
                            false
                        }
                    }
                    Some(s) => {
                        let context = SpawnContext {
                            position: player_pos,
                            heading,
                            camera: Some(camera),
                            speed,
                        };
                        self.spawn(s, &context)
                    }
                    None => false,
                }
            } else {
                let context = SpawnContext {
                    position: player_pos,
                    heading,
                    camera: Some(camera),
                    speed,
                };
                slot.is_some_and(|slot| self.spawn(slot, &context))
            };
            self.spawn_delay = match (spawned, hungry) {
                (true, true) => 0.12,
                (true, false) => 0.32,
                (false, true) => 0.25,
                (false, false) => 0.5,
            };
        }
    }

    /// Build instanced matrices grouped by `model_idx` in floating-origin world space.
    /// `ground`: fizik köprüsü zemin sorgusu (native koordinat) — yol yan eğimi (roll) için.
    pub fn build_instances(
        &self,
        player_native_pos: Vec3,
        ground: &dyn Fn(Vec3) -> f32,
        out_instances: &mut Vec<TrafficInstance>,
        out_ranges: &mut Vec<(usize, u32, u32)>,
    ) {
        out_instances.clear();
        out_ranges.clear();
        if self.profiles.is_empty() {
            return;
        }
        if self.mp_mode == 2 {
            self.build_guest_instances(player_native_pos, ground, out_instances, out_ranges);
            return;
        }
        if !self.enabled || self.count == 0 || self.cars.is_empty() {
            return;
        }
        let mut by_model: Vec<Vec<&TrafficCar>> = vec![Vec::new(); self.profiles.len()];
        for c in &self.cars {
            let (position, _) = c.pose(&self.lanes, 0.0);
            if horizontal_distance_squared(position, player_native_pos) <= DRAW_RANGE.powi(2) {
                by_model[c.model_idx].push(c);
            }
        }
        for (model_idx, list) in by_model.into_iter().enumerate() {
            if list.is_empty() {
                continue;
            }
            let start = out_instances.len() as u32;
            let sampler = RollSampler { ground, now: self.clock };
            for c in list {
                let (mut pos, dir, roll) = c.pose_with_roll(&self.lanes, self.accumulator, &sampler);
                if c.wreck.is_none() {
                    // Lane elevation mismatch (connectors / authored variance):
                    // sit flush on the real road mesh, never float or sink.
                    let py = pos.y;
                    pos.y = snap_y_to_ground(pos, &|x, z| ground(Vec3::new(x, py, z)), 1.5);
                }
                // traffic-fleet.js draw: anchor.position = (player.x - p.x, p.y + .025, player.z - p.z),
                // anchor.rotation.set(pitch, yaw, roll * ROLL_SIGN) with order YXZ, ROLL_SIGN = -1
                let world = world_position(pos, player_native_pos) + Vec3::Y * 0.025;
                let fwd = Vec3::new(-dir.x, dir.y, -dir.z).normalize_or_zero();
                let yaw = (-fwd.x).atan2(-fwd.z);
                let pitch = fwd.y.clamp(-1.0, 1.0).asin();
                let mat = Mat4::from_translation(world)
                    * Mat4::from_rotation_y(yaw)
                    * Mat4::from_rotation_x(pitch)
                    * Mat4::from_rotation_z(-roll);
                let cols = mat.to_cols_array_2d();
                out_instances.push(TrafficInstance {
                    col0: cols[0],
                    col1: cols[1],
                    col2: cols[2],
                    col3: cols[3],
                    color_brake: [
                        c.color[0],
                        c.color[1],
                        c.color[2],
                        if c.braking { 1.0 } else { 0.0 },
                    ],
                });
            }
            let count = out_instances.len() as u32 - start;
            out_ranges.push((model_idx, start, count));
        }
    }

    /// Guest render path (mp_mode == 2): matrices directly from `guest_cars`.
    /// Roll convention matches host: `ROLL_SIGN = -1` for lane cars,
    /// `0` for wrecks (host already exported the final pose).
    /// `ground`: guest-local road mesh query — snaps each guest car flush so
    /// a host tile that was never loaded on the guest can't float/sink it.
    pub fn build_guest_instances(
        &self,
        player_native_pos: Vec3,
        ground: &dyn Fn(Vec3) -> f32,
        out_instances: &mut Vec<TrafficInstance>,
        out_ranges: &mut Vec<(usize, u32, u32)>,
    ) {
        let mut by_model: Vec<Vec<&GuestCar>> = vec![Vec::new(); self.profiles.len()];
        for g in &self.guest_cars {
            if g.model_idx >= self.profiles.len() {
                continue;
            }
            if horizontal_distance_squared(g.pos, player_native_pos) > DRAW_RANGE.powi(2) {
                continue;
            }
            by_model[g.model_idx].push(g);
        }
        for (model_idx, list) in by_model.into_iter().enumerate() {
            if list.is_empty() {
                continue;
            }
            let start = out_instances.len() as u32;
            for g in list {
                let mut pos = g.pos;
                {
                    let py = pos.y;
                    let max_delta = if g.is_wreck { 2.5 } else { 1.5 };
                    pos.y = snap_y_to_ground(pos, &|x, z| ground(Vec3::new(x, py, z)), max_delta);
                }
                let world = world_position(pos, player_native_pos) + Vec3::Y * 0.025;
                let roll_sign = if g.is_wreck { 0.0 } else { -1.0 };
                let mat = Mat4::from_translation(world)
                    * Mat4::from_rotation_y(g.yaw)
                    * Mat4::from_rotation_x(g.pitch)
                    * Mat4::from_rotation_z(roll_sign * g.roll);
                let cols = mat.to_cols_array_2d();
                out_instances.push(TrafficInstance {
                    col0: cols[0],
                    col1: cols[1],
                    col2: cols[2],
                    col3: cols[3],
                    color_brake: [
                        g.color[0],
                        g.color[1],
                        g.color[2],
                        if g.braking { 1.0 } else { 0.0 },
                    ],
                });
            }
            let count = out_instances.len() as u32 - start;
            out_ranges.push((model_idx, start, count));
        }
    }

    /// Appends multiplayer remote players (8 floats each: x, y, z, yaw, r, g, b, brake)
    /// into the existing traffic instance/range buffers using the first sporty passenger car model.
    pub fn append_remote_instances(
        &self,
        player_native_pos: Vec3,
        remote_data: &[f32],
        out_instances: &mut Vec<TrafficInstance>,
        out_ranges: &mut Vec<(usize, u32, u32)>,
    ) {
        if remote_data.len() < 8 || self.profiles.is_empty() {
            return;
        }
        let model_idx = self.profiles.iter().position(|p| p.mass < 3500.0).unwrap_or(0);
        let start = out_instances.len() as u32;
        for chunk in remote_data.chunks_exact(8) {
            let pos = Vec3::new(chunk[0], chunk[1], chunk[2]);
            if horizontal_distance_squared(pos, player_native_pos) > DRAW_RANGE.powi(2) {
                continue;
            }
            let world = world_position(pos, player_native_pos) + Vec3::Y * 0.025;
            let mat = Mat4::from_translation(world) * Mat4::from_rotation_y(chunk[3]);
            let cols = mat.to_cols_array_2d();
            out_instances.push(TrafficInstance {
                col0: cols[0],
                col1: cols[1],
                col2: cols[2],
                col3: cols[3],
                color_brake: [chunk[4], chunk[5], chunk[6], if chunk[7] > 0.3 { 1.0 } else { 0.0 }],
            });
        }
        let count = out_instances.len() as u32 - start;
        if count > 0 {
            out_ranges.push((model_idx, start, count));
        }
    }
}

fn horizontal(direction: Vec3) -> Vec3 {
    direction.with_y(0.0).normalize_or_zero()
}

fn bezier(a: Vec3, b: Vec3, c: Vec3, d: Vec3, t: f32) -> Vec3 {
    let u = 1.0 - t;
    a * u.powi(3) + b * (3.0 * u * u * t) + c * (3.0 * u * t * t) + d * t.powi(3)
}

fn route_path(
    points: impl Iterator<Item = Vec3>,
    speed_mps: f32,
    min_length: f32,
) -> Option<TrafficLane> {
    let mut path = TrafficLane {
        id: 0,
        part: 0,
        priority: 0,
        role: 3,
        speed_mps,
        points: Vec::new(),
        cum_dist: Vec::new(),
        edges: Vec::new(),
        total_len: 0.0,
        next: Vec::new(),
        turns: Vec::new(),
        changes: Vec::new(),
        roll: RefCell::new(Vec::new()),
    };
    for point in points {
        if let Some(previous) = path.points.last() {
            let distance = point.distance(*previous);
            if distance < 0.02 {
                continue;
            }
            path.total_len += distance;
        }
        path.points.push(point);
        path.cum_dist.push(path.total_len);
    }
    (path.total_len >= min_length).then_some(path)
}

fn choose_turn(
    lanes: &[TrafficLane],
    lane_idx: usize,
    car: &mut TrafficCar,
    closed: &HashSet<u32>,
) -> Option<LaneChange> {
    let lane = &lanes[lane_idx];
    let first = lane.turns.partition_point(|turn| {
        turn.route.at <= car.last_turn_entry || turn.route.at < car.s - 0.03
    });
    let turns = &lane.turns[first..];
    let at = turns.first()?.route.at;
    if at - car.s > 45.0 {
        return None;
    }
    let count = turns.partition_point(|turn| turn.route.at - at < 0.04);
    car.last_turn_entry = turns[count - 1].route.at;
    // JS chooseTurn: kapalı şeride giden seçenekler elenir; seçim açıklar üzerinden.
    let open: Vec<usize> = (0..count)
        .filter(|&i| {
            lanes
                .get(turns[i].route.end)
                .is_none_or(|end| !closed.contains(&end.id))
        })
        .collect();
    if open.is_empty() {
        return None;
    }
    let seed = (car.slot as u32 + 3).wrapping_mul(73856093)
        ^ car.spawn.wrapping_mul(19349663)
        ^ (at.floor() as u32).wrapping_mul(83492791);
    let choice = seed as usize % (open.len() * 3);
    // JS lastExit: devamı açık şerit yoksa + ileride açık turn yoksa son çıkış zorunlu.
    let has_continuation = lane
        .next
        .iter()
        .any(|&next| lanes.get(next).is_none_or(|lane| !closed.contains(&lane.id)));
    let has_later_open = lane.turns[first + count..].iter().any(|turn| {
        lanes
            .get(turn.route.end)
            .is_none_or(|end| !closed.contains(&end.id))
    });
    let last_exit = !has_continuation && !has_later_open;
    if choice >= open.len() && lane.total_len - at >= 18.0 && !last_exit {
        return None;
    }
    let turn = &turns[open[choice % open.len()]];
    Some(LaneChange {
        route: turn.route,
        span: 0.0,
        path: Rc::clone(&turn.path),
        junction: turn.junction,
        lateral: false,
    })
}

fn distance_ahead(position: Vec3, direction: Vec3, target: Vec3, length: f32) -> f32 {
    let offset = target - position;
    let direction = direction.with_y(0.0).normalize_or_zero();
    let lateral = offset.x * direction.z - offset.z * direction.x;
    let along = offset.dot(direction);
    if lateral.abs() > 2.1 || offset.y.abs() > 2.2 || along <= 0.0 {
        return f32::INFINITY;
    }
    // traffic.js playerDistance: along - (car.length + 4.6) * .5
    along - (length + CAR_LENGTH) * 0.5
}

/// Watchdog engel testi: koridorda gerçek araç/vrak/oyuncu var mı?
/// `last_gap` kullanılmaz — stop_gap / junction rezervasyonu gibi hayalet
/// mantık gap'i küçültebilir; yalnız geometrik koridor sayılır.
fn has_real_blocker(
    traffic: &[CarSnapshot],
    slot: usize,
    pos: Vec3,
    forward: Vec3,
    player: Vec3,
    length: f32,
) -> bool {
    let flat = forward.with_y(0.0).normalize_or_zero();
    let offset = player - pos;
    if offset.y.abs() <= 2.2 {
        let along = offset.x * flat.x + offset.z * flat.z;
        let lateral = (offset.x * flat.z - offset.z * flat.x).abs();
        if along > 0.0
            && along < WATCHDOG_PLAYER_AHEAD_RANGE + length
            && lateral <= WATCHDOG_CORRIDOR_HALF
        {
            return true;
        }
    }
    for other in traffic {
        if other.slot == slot {
            continue;
        }
        // Vrak da gerçek engeldir: atlanmaz.
        let offset = other.position - pos;
        if offset.y.abs() > 3.0 {
            continue;
        }
        let along = offset.x * flat.x + offset.z * flat.z;
        if along <= 0.0 || along > WATCHDOG_AHEAD_RANGE + (length + other.length) * 0.5 {
            continue;
        }
        let lateral = (offset.x * flat.z - offset.z * flat.x).abs();
        if lateral <= WATCHDOG_CORRIDOR_HALF {
            return true;
        }
    }
    false
}

/// Watchdog nudge: yakın-görünür hayalet-tıkanıklıkta şerit hedefini iptal edip
/// yola devam etmeyi dene. `true` = hedef iptal edildi (bir kez denendi).
/// - Planlı (onaysız) turn/lateral: plan düşer, aynı turn tekrar kurulmasın diye
///   giriş işaretlenir, lateral soğuma verilir.
/// - Onaylı lateral (gore'da çapraz kalmış): hedef pencere boşsa tamamlama
///   (popsuz, yol sonu == hedef örnek noktası), doluysa kendi şeridine dönüş.
fn watchdog_nudge(
    lanes: &[TrafficLane],
    car: &mut TrafficCar,
    player: Vec3,
    player_speed: f32,
    traffic: &[CarSnapshot],
) -> bool {
    if let Some(planned) = car.planned.take() {
        car.last_turn_entry = car.last_turn_entry.max(planned.route.at);
        car.change_cooldown = car.change_cooldown.max(8.0);
        return true;
    }
    if car.changing.as_ref().is_some_and(|change| change.lateral) {
        let Some(change) = car.changing.take() else {
            return false;
        };
        if exit_has_space(lanes, car, &change, player, player_speed, traffic, true) {
            let target_len = lanes
                .get(change.route.end)
                .map_or(change.route.end_at + 2.0, |lane| lane.total_len);
            car.lane_idx = change.route.end;
            car.s = change
                .route
                .end_at
                .min((target_len - 2.0).max(0.0));
            car.last_turn_entry = car.s - 0.01;
            car.change_cooldown = 15.0;
        } else {
            let total = lanes
                .get(car.lane_idx)
                .map_or(f32::INFINITY, |lane| lane.total_len);
            car.s = (change.route.at + car.s).clamp(0.0, (total - 2.0).max(0.0));
            car.change_cooldown = 8.0;
        }
        return true;
    }
    false
}

fn choose_lane_change(
    lanes: &[TrafficLane],
    car: &TrafficCar,
    gap: f32,
    ahead_speed: f32,
    player: Vec3,
    player_speed: f32,
    traffic: &[CarSnapshot],
    closed: &HashSet<u32>,
) -> Option<LaneChange> {
    let lane = &lanes[car.lane_idx];
    let blocked = gap <= 11.0 + car.speed * 2.0
        && ahead_speed < (car.speed * 0.82 + 1.0).min(lane.edge(car.s).speed * 0.65);
    // JS: şerit bitiyor sayılırsa devamı kapalıysa da zorunlu (kapalı şerit = devam yok).
    let ending = lane.total_len - car.s < 110.0
        && !lane
            .next
            .iter()
            .any(|&next| lanes.get(next).is_none_or(|lane| !closed.contains(&lane.id)));
    if !blocked && !ending {
        return None;
    }

    let start = lane
        .changes
        .partition_point(|route| route.at < car.s - 0.01);
    // Şerit düşerken taban: kuyrukta (dar gap) bile en az 30 m ileriyi tara,
    // yoksa birleşme noktası gap'e sığmayıp hiç plan kurulamaz.
    let lookahead = if ending {
        (car.speed * 1.25).max(10.0).max(30.0)
    } else {
        (car.speed * 1.25).max(10.0).min(gap - 1.2)
    };
    for &route in &lane.changes[start..] {
        if route.at - car.s > lookahead {
            break;
        }
        let end = &lanes[route.end];
        if closed.contains(&end.id) {
            continue;
        }
        let span = lane_change_span(lane, end, route, car.speed);
        // Ayrılan çatal goresi vetosu: hedef şerit menzil boyunca kökten
        // ≥1.5 m uzaklaşıyorsa kesme, birleşmeyi atla.
        if gore_diverged(lane, end, route, car.speed) {
            continue;
        }
        let route = LaneChangeRoute {
            end_at: route.end_at + span - LANE_CHANGE_SPAN,
            ..route
        };
        let path = lane_change_path(lane, end, route, span);
        let change = LaneChange {
            route,
            span,
            path: Rc::new(path),
            junction: None,
            lateral: true,
        };
        if exit_has_space(lanes, car, &change, player, player_speed, traffic, false) {
            return Some(change);
        }
    }
    None
}

fn lane_change_span(
    lane: &TrafficLane,
    end: &TrafficLane,
    route: LaneChangeRoute,
    speed: f32,
) -> f32 {
    let span = (speed * 3.2).min(85.0);
    if span <= LANE_CHANGE_SPAN + 4.0
        || route.end_at + span - LANE_CHANGE_SPAN > end.total_len - 40.0
        || route.at + span > lane.total_len - 40.0
    {
        return LANE_CHANGE_SPAN;
    }
    let near = horizontal_distance_squared(
        lane.sample(route.at + LANE_CHANGE_SPAN).0,
        end.sample(route.end_at).0,
    )
    .sqrt();
    let far = horizontal_distance_squared(
        lane.sample(route.at + span).0,
        end.sample(route.end_at + span - LANE_CHANGE_SPAN).0,
    )
    .sqrt();
    if (near - far).abs() < 0.6
        && lane.edge(route.at + span).junction.is_none()
        && end
            .edge(route.end_at + span - LANE_CHANGE_SPAN)
            .junction
            .is_none()
    {
        span
    } else {
        LANE_CHANGE_SPAN
    }
}

/// Çatal gore kontrolü: hedef şerit, doğal birleşme menzili boyunca kök
/// şeritten ≥1.5 m uzaklaşıyorsa (ayrılan yol) yan geçişe izin verme.
fn gore_diverged(
    lane: &TrafficLane,
    end: &TrafficLane,
    route: LaneChangeRoute,
    speed: f32,
) -> bool {
    let want = (speed * 3.2).min(85.0);
    if want <= LANE_CHANGE_SPAN + 4.0 {
        return false;
    }
    let near = horizontal_distance_squared(
        lane.sample(route.at + LANE_CHANGE_SPAN).0,
        end.sample(route.end_at).0,
    )
    .sqrt();
    let far = horizontal_distance_squared(
        lane.sample(route.at + want).0,
        end.sample(route.end_at + want - LANE_CHANGE_SPAN).0,
    )
    .sqrt();
    (near - far).abs() >= 1.5
}

fn lane_change_path(
    lane: &TrafficLane,
    end: &TrafficLane,
    route: LaneChangeRoute,
    span: f32,
) -> TrafficLane {
    let (a, forward_a) = lane.sample(route.at);
    let (b, forward_b) = end.sample(route.end_at);
    let control_a = a + forward_a.with_y(0.0).normalize_or_zero() * 8.0;
    let control_b = b - forward_b.with_y(0.0).normalize_or_zero() * 8.0;
    let mut points = Vec::with_capacity(9);
    let mut cum_dist = Vec::with_capacity(9);
    let mut total_len = 0.0;
    for index in 0..=8 {
        let t = index as f32 / 8.0;
        let u = 1.0 - t;
        let along = t * span;
        let linear_y =
            lane.sample(route.at + along).0.y * u + end.sample(route.end_at - span + along).0.y * t;
        let point = (a * u.powi(3)
            + control_a * (3.0 * u * u * t)
            + control_b * (3.0 * u * t * t)
            + b * t.powi(3))
        .with_y(linear_y);
        if let Some(previous) = points.last() {
            total_len += point.distance(*previous);
        }
        points.push(point);
        cum_dist.push(total_len);
    }
    let mut path = TrafficLane {
        id: lane.id,
        part: lane.part,
        speed_mps: lane.edge(route.at).speed.min(end.edge(route.end_at).speed),
        points,
        cum_dist,
        edges: Vec::new(),
        total_len,
        priority: lane.priority,
        role: 2,
        next: Vec::new(),
        turns: Vec::new(),
        changes: Vec::new(),
        roll: RefCell::new(Vec::new()),
    };
    // traffic.js: makeLane({role: 2, speed: min(a.limit, b.limit)}, [], [])
    path.build_edges(&[], &[]);
    path
}

fn exit_has_space(
    lanes: &[TrafficLane],
    car: &TrafficCar,
    change: &LaneChange,
    player: Vec3,
    player_speed: f32,
    traffic: &[CarSnapshot],
    committed: bool,
) -> bool {
    let target = &lanes[change.route.end];
    let at = change.route.end_at;
    if !change.lateral {
        let position = target.sample(at).0;
        if (position.y - player.y).abs() < 2.2
            && horizontal_distance_squared(position, player) < 81.0
        {
            return false;
        }
        return !traffic.iter().any(|other| {
            other.slot != car.slot
                && ((change.junction.is_some()
                    && other.junction == change.junction
                    // Aynı gişe meydanındaki farklı peron şeritleri birbirini
                    // bloklamaz: yalnız aynı hedef şerit ya da 8 m içi çakışma sayılır.
                    && (other.lane_idx == change.route.end
                        || other.changing.is_some_and(|merge| merge.end == change.route.end)
                        || horizontal_distance_squared(other.position, position) < 8.0_f32.powi(2)))
                    || (!other.wrecked
                        && !other.committed
                        && other.lane_idx == change.route.end
                        && (other.at - at).abs() < (CAR_LENGTH + other.length) * 0.5 + 4.0))
        });
    }
    if !committed {
        let (position, _) = target.sample(at);
        let start = target.sample(at - change.span).0;
        if ((position.y - player.y).abs() < 2.2
            && horizontal_distance_squared(position, player) < 81.0)
            || ((start.y - player.y).abs() < 2.2
                && horizontal_distance_squared(start, player) < 144.0)
        {
            return false;
        }

        let heading = (target.sample(at + 1.0).0 - position)
            .with_y(0.0)
            .normalize_or_zero();
        let offset = player - position;
        let lateral = (offset.x * heading.z - offset.z * heading.x).abs();
        let (own_position, own_heading) = lanes[car.lane_idx].sample(car.s);
        let own_offset = player - own_position;
        let own_lateral = (own_offset.x * own_heading.z - own_offset.z * own_heading.x).abs();
        let lateral_limit = if own_lateral > 2.2 { 5.6 } else { 2.2 };
        let behind = -offset.dot(heading);
        let closing = (player_speed - car.speed).max(0.0);
        if offset.y.abs() <= 2.2
            && lateral <= lateral_limit
            && behind > -14.0
            && behind < change.span * 0.6 + 22.0 + closing * 4.5
        {
            return false;
        }
    }

    for other in traffic {
        if other.slot == car.slot {
            continue;
        }
        if other.wrecked {
            let position = target.sample(at).0;
            if (other.position.y - position.y).abs() < 3.0
                && horizontal_distance_squared(other.position, position) < 81.0
            {
                return false;
            }
            continue;
        }
        // Onaysız planlar birbirini veto etmez (birleşme kilitlenmesi yok):
        // yalnız onaylı (committed) birleşme/plan hedef şeridi kapatır.
        if !committed
            && other.committed
            && other.changing.is_some_and(|merge| {
                merge.end == change.route.end && (merge.end_at - at).abs() < 34.0
            })
        {
            return false;
        }
        if other.lane_idx != change.route.end {
            continue;
        }
        let entry = if committed { at } else { at - change.span };
        let behind = entry
            - CAR_LENGTH
            - if committed { 0.0 } else { 7.0 }
            - (other.speed - car.speed).max(0.0) * 3.0;
        let ahead = at + CAR_LENGTH + 8.0 + (car.speed - other.speed).max(0.0) * 2.0;
        if other.at >= behind && other.at <= ahead {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Duruşta fren lambası: yavaşlarken + tutuşta yanar, kalkışta söner.
    #[test]
    fn brake_lights_hold_when_stopped() {
        assert!(brake_lights(20.0, 10.0)); // sert yavaşlama
        assert!(brake_lights(0.0, 0.0)); // duruşta tutuş
        assert!(brake_lights(0.1, 0.1)); // kuyrukta emekleme tutuşu
        assert!(!brake_lights(0.0, 10.0)); // kalkış
        assert!(!brake_lights(20.0, 19.5)); // hafif gaz kesme
    }

    #[test]
    fn stopped_leader_allows_merge_only_when_target_lane_is_safe() {
        let mut world = TrafficWorld::new();
        let roads = r#"{"lanes":[{"id":1,"points":[[0,0,0],[0,0,600]]},{"id":2,"points":[[4,0,0],[4,0,600]]}]}"#;
        let routes = r#"{"turns":[],"laneChanges":[[1,0,100,2,0,124]]}"#;
        world.load_roads(roads, routes).unwrap();
        world
            .profiles
            .push(TrafficProfile::new("test", 1500.0, 125.0, 0.6, &[], &[]));
        let car = TrafficCar {
            last_gap: f32::INFINITY,
            lane_idx: 0,
            s: 98.0,
            speed: 14.0,
            speed_factor: 0.65,
            model_idx: 0,
            color: [1.0; 3],
            braking: false,
            slot: 0,
            unseen_for: 0.0,
            stopped_for: 0.0,
            watchdog_stuck: 0.0,
            watchdog_nudged: false,
            planned: None,
            changing: None,
            change_cooldown: 0.0,
            wreck: None,
            last_turn_entry: -0.01,
            spawn: 1,
            spawn_gen: 1,
        };
        let player = Vec3::new(50.0, 0.0, 30.0);
        let blocker = CarSnapshot {
            slot: 1,
            lane_idx: 1,
            at: 104.0,
            speed: 8.0,
            position: Vec3::new(4.0, 0.0, 104.0),
            changing: None,
            committed: false,
            wrecked: false,
            junction: None,
            length: 4.6,
        };
        assert!(
            choose_lane_change(&world.lanes, &car, 16.0, 0.0, player, 30.0, &[blocker], &HashSet::new())
                .is_none()
        );
        assert!(choose_lane_change(
            &world.lanes,
            &car,
            16.0,
            0.0,
            Vec3::new(4.0, 0.0, 65.0),
            30.0,
            &[],
            &HashSet::new(),
        )
        .is_none());
        assert!(
            choose_lane_change(&world.lanes, &car, 16.0, 0.0, player, 30.0, &[], &HashSet::new())
                .is_some()
        );
        world.cars.push(car);
        world.cars.push(TrafficCar {
            last_gap: f32::INFINITY,
            lane_idx: 0,
            s: 120.0,
            speed: 0.0,
            speed_factor: 0.0,
            model_idx: 0,
            color: [1.0; 3],
            braking: true,
            slot: 1,
            unseen_for: 0.0,
            stopped_for: 0.0,
            watchdog_stuck: 0.0,
            watchdog_nudged: false,
            planned: None,
            changing: None,
            change_cooldown: 0.0,
            wreck: None,
            last_turn_entry: -0.01,
            spawn: 1,
            spawn_gen: 1,
        });
        let camera = Frustum::from_view_proj(Mat4::perspective_rh(1.2, 1.7, 0.05, 1800.0));
        for _ in 0..100 {
            world.step_traffic(player, 0.0, 30.0, &camera);
        }
        assert_eq!(world.completed_lane_changes, 1);
        assert_eq!(
            world
                .cars
                .iter()
                .find(|car| car.slot == 0)
                .unwrap()
                .lane_idx,
            1
        );
    }

    #[test]
    fn terminal_lane_uses_authored_turn_without_respawning() {
        let mut world = TrafficWorld::new();
        let roads = r#"{"lanes":[{"id":1,"speed":60,"points":[[0,0,0],[0,0,100]]},{"id":2,"speed":60,"points":[[0,0,102],[0,0,202]]}],"intersections":[[[-4,0,95],[4,0,95],[4,0,104],[-4,0,104]]]}"#;
        let turns = r#"{"turns":[{"junction":0,"from":[1,0,98],"to":[2,0,2],"points":[[0,0,98],[0,0,101],[0,0,104]]}]}"#;
        world.load_roads(roads, turns).unwrap();
        assert_eq!(world.lanes[0].turns[0].junction, Some(0));
        world
            .profiles
            .push(TrafficProfile::new("test", 1500.0, 125.0, 0.6, &[], &[]));
        world.cars.push(TrafficCar {
            last_gap: f32::INFINITY,
            slot: 0,
            lane_idx: 0,
            s: 90.0,
            speed: 10.0,
            speed_factor: 0.65,
            model_idx: 0,
            color: [1.0; 3],
            braking: false,
            unseen_for: 0.0,
            stopped_for: 0.0,
            watchdog_stuck: 0.0,
            watchdog_nudged: false,
            planned: None,
            changing: None,
            change_cooldown: 0.0,
            wreck: None,
            last_turn_entry: 89.99,
            spawn: 1,
            spawn_gen: 1,
        });
        let camera = Frustum::from_view_proj(Mat4::perspective_rh(1.2, 1.7, 0.05, 1800.0));
        for _ in 0..80 {
            world.step_traffic(Vec3::new(100.0, 0.0, 0.0), 0.0, 0.0, &camera);
        }
        assert_eq!(world.cars[0].lane_idx, 1);
        assert_eq!(world.cars[0].spawn, 1);
        assert_eq!(world.completed_lane_changes, 0);
    }

    #[test]
    fn live_spawn_excludes_nearby_and_visible_positions() {
        let mut world = TrafficWorld::new();
        world
            .profiles
            .push(TrafficProfile::new("test", 1500.0, 125.0, 0.6, &[], &[]));
        world.lanes.push(TrafficLane {
            id: 1,
            part: 0,
            speed_mps: 30.0,
            points: vec![Vec3::NEG_Z * 320.0, Vec3::Z * 700.0],
            cum_dist: vec![0.0, 1020.0],
            edges: Vec::new(),
            total_len: 1020.0,
            changes: Vec::new(),
            role: 0,
            priority: 0,
            next: Vec::new(),
            turns: Vec::new(),
            roll: RefCell::new(Vec::new()),
        });
        for position in [Vec3::Z * 200.0, Vec3::Z * 300.0, Vec3::NEG_Z * 300.0] {
            world
                .spawn_grid
                .entry((cell(position.x), cell(position.z)))
                .or_default()
                .push(SpawnPoint {
                    lane_idx: 0,
                    at: 320.0 + position.z,
                    position,
                    direction: Vec3::Z,
                });
        }
        let camera = Frustum::from_view_proj(Mat4::perspective_rh(1.2, 1.7, 0.05, 1800.0));
        let context = SpawnContext {
            position: Vec3::ZERO,
            heading: 0.0,
            speed: 100.0,
            camera: Some(&camera),
        };
        assert!(world.spawn(0, &context));
        assert_eq!(world.cars[0].s, 20.0);
        assert!(!world.spawn(1, &context));
    }

    fn test_car(slot: usize, lane_idx: usize, at: f32) -> TrafficCar {
        TrafficCar {
            last_gap: f32::INFINITY,
            slot,
            lane_idx,
            s: at,
            speed: 10.0,
            speed_factor: 0.65,
            model_idx: 0,
            color: [1.0; 3],
            braking: false,
            spawn_gen: 1,
            unseen_for: 0.0,
            stopped_for: 0.0,
            watchdog_stuck: 0.0,
            watchdog_nudged: false,
            planned: None,
            changing: None,
            change_cooldown: 0.0,
            wreck: None,
            last_turn_entry: at - 0.01,
            spawn: 1,
        }
    }

    /// JS `closedLanes`: kapalı şeride doğum yok, turn hedefi elenir, üstündeki araç düşer.
    #[test]
    fn closed_lane_blocks_spawn_turn_and_retains_open_flow() {
        let mut world = TrafficWorld::new();
        let roads = r#"{"lanes":[{"id":7,"points":[[0,0,0],[0,0,600]]},{"id":8,"points":[[4,0,0],[4,0,600]]}],"intersections":[]}"#;
        let routes = r#"{"turns":[{"junction":0,"from":[7,0,100],"to":[8,0,10],"points":[[0,0,100],[2,0,105],[4,0,110]]}],"laneChanges":[]}"#;
        // Not: turns.json'da junction index yoksa load_roads atlar; burada kapalı filtreyi turn üzerinden değil
        // lane-id üzerinden test ediyoruz. Önce açıkken plan kurulabilmeli.
        world.load_roads(roads, r#"{"turns":[],"laneChanges":[]}"#).unwrap();
        world
            .profiles
            .push(TrafficProfile::new("test", 1500.0, 125.0, 0.6, &[], &[]));
        // Spawn grid her iki şeritte de dolu olmalı.
        assert!(world.spawn_grid.values().map(|v| v.len()).sum::<usize>() > 4);
        world.set_closed_lanes(&[8]);
        let camera = Frustum::from_view_proj(Mat4::perspective_rh(1.2, 1.7, 0.05, 1800.0));
        let context = SpawnContext {
            position: Vec3::new(0.0, 0.0, 300.0),
            heading: 0.0,
            speed: 0.0,
            camera: Some(&camera),
        };
        for slot in 0..8 {
            world.spawn(slot, &context);
        }
        assert!(
            !world.cars.is_empty(),
            "açık şeritte doğum olmalı"
        );
        for car in &world.cars {
            assert_eq!(
                world.lanes[car.lane_idx].id, 7,
                "kapalı şerit (id=8) adaya doğmamalı"
            );
        }
        // Kapalı şeritteki araç bir sonraki adımda düşer.
        world.cars.push(test_car(40, 1, 200.0));
        let before = world.cars.len();
        world.step_traffic(Vec3::new(0.0, 0.0, 300.0), 0.0, 0.0, &camera);
        assert!(
            world.cars.len() < before,
            "kapalı şeritteki plansız araç tutulmamalı"
        );
        world.clear_closed_lanes();
        let _ = routes;
    }

    /// Kavşak rezervasyonu: kavşak içinde araç varken aynı kavşağa giriş bekler.
    #[test]
    fn junction_occupancy_blocks_second_entry() {
        let mut world = TrafficWorld::new();
        let roads = r#"{"lanes":[{"id":1,"speed":60,"points":[[0,0,0],[0,0,100]]},{"id":2,"speed":60,"points":[[0,0,102],[0,0,202]]}],"intersections":[[[-4,0,95],[4,0,95],[4,0,104],[-4,0,104]]]}"#;
        let turns = r#"{"turns":[{"junction":0,"from":[1,0,98],"to":[2,0,2],"points":[[0,0,98],[0,0,101],[0,0,104]]}]}"#;
        world.load_roads(roads, turns).unwrap();
        world
            .profiles
            .push(TrafficProfile::new("test", 1500.0, 125.0, 0.6, &[], &[]));
        // Birinci araç kavşak içinde (edge junction=Some(0)).
        let inside = test_car(0, 0, 97.0);
        let outside = test_car(1, 0, 90.0);
        world.cars.push(inside);
        world.cars.push(outside);
        // Snapshot'ları elle kur: 0. araç kavşakta, 1. araç yaklaşıyor.
        world.snapshots.clear();
        world.snapshots.push(CarSnapshot {
            slot: 0,
            lane_idx: 0,
            at: 97.0,
            speed: 5.0,
            position: Vec3::new(0.0, 0.0, 97.0),
            changing: None,
            committed: false,
            wrecked: false,
            junction: Some(0),
            length: 4.6,
        });
        world.snapshots.push(CarSnapshot {
            slot: 1,
            lane_idx: 0,
            at: 90.0,
            speed: 10.0,
            position: Vec3::new(0.0, 0.0, 90.0),
            changing: None,
            committed: false,
            wrecked: false,
            junction: None,
            length: 4.6,
        });
        // İkinci aracın turn planı kavşak doluyken çıkış izni alamamalı.
        let mut probe = test_car(1, 0, 90.0);
        probe.last_turn_entry = 89.99;
        let plan = choose_turn(&world.lanes, 0, &mut probe, &HashSet::new()).expect("plan kurulmalı");
        assert_eq!(plan.junction, Some(0));
        assert!(
            !exit_has_space(&world.lanes, &probe, &plan, Vec3::new(100.0, 0.0, 0.0), 0.0, &world.snapshots, false),
            "kavşak doluyken ikinci girişe izin verilmemeli"
        );
    }

    /// Doğum aday seçimi: en yakın üçte birlik havuz ilk denemelerde önceliklidir.
    /// 3 aday (70/200/350 m) ile ilk spawn deterministik olarak en yakını seçer.
    #[test]
    fn initial_spawn_prefers_nearest_third() {
        let mut world = TrafficWorld::new();
        world
            .profiles
            .push(TrafficProfile::new("test", 1500.0, 125.0, 0.6, &[], &[]));
        world.lanes.push(TrafficLane {
            id: 1,
            part: 0,
            speed_mps: 30.0,
            points: vec![Vec3::NEG_Z * 320.0, Vec3::Z * 700.0],
            cum_dist: vec![0.0, 1020.0],
            edges: Vec::new(),
            total_len: 1020.0,
            changes: Vec::new(),
            role: 0,
            priority: 0,
            next: Vec::new(),
            turns: Vec::new(),
            roll: RefCell::new(Vec::new()),
        });
        for (dist, at) in [(70.0, 390.0), (200.0, 520.0), (350.0, 670.0)] {
            let position = Vec3::new(0.0, 0.0, dist);
            world
                .spawn_grid
                .entry((cell(position.x), cell(position.z)))
                .or_default()
                .push(SpawnPoint {
                    lane_idx: 0,
                    at,
                    position,
                    direction: Vec3::Z,
                });
        }
        let camera = Frustum::from_view_proj(Mat4::perspective_rh(1.2, 1.7, 0.05, 1800.0));
        let context = SpawnContext {
            position: Vec3::ZERO,
            heading: 0.0,
            speed: 0.0,
            camera: None,
        };
        assert!(world.spawn(0, &context));
        assert_eq!(
            world.cars[0].s, 390.0,
            "yakın üçte bir havuzu en yakın adayı vermeli (sıralı + dar havuz)"
        );
        let _ = camera;
    }

    /// Spawn grid: kavşak üstü ve şerit sonu 60/150 m kuşağı aday içermez.
    #[test]
    fn spawn_grid_excludes_junction_and_end_zone() {
        // Kenarlar 40 m parçalı: 180–220 m kenarının ortası (200 m) kavşak içinde kalır.
        let mut world = TrafficWorld::new();
        let roads = r#"{"lanes":[{"id":11,"speed":60,"points":[[0,0,0],[0,0,100],[0,0,180],[0,0,220],[0,0,300],[0,0,400]]}],"intersections":[[[-4,0,195],[4,0,195],[4,0,205],[-4,0,205]]]}"#;
        world.load_roads(roads, r#"{"turns":[],"laneChanges":[]}"#).unwrap();
        assert!(!world.lanes.is_empty());
        let lane = &world.lanes[0];
        // Kavşak ortası (~200 m) aday olmamalı.
        for points in world.spawn_grid.values() {
            for point in points {
                assert!(
                    (point.at - 200.0).abs() > 12.0,
                    "kavşak üstü (at={}) spawn grid'de olmamalı",
                    point.at
                );
                // Devamsız şeritte son 150 m aday olmamalı.
                assert!(
                    lane.total_len - point.at >= 150.0,
                    "şerit sonu kuşağı (at={}) spawn grid'de olmamalı",
                    point.at
                );
            }
        }
        assert!(!world.spawn_grid.is_empty());
    }

    /// Runtime doğum ileri-koni eğilimi: 24 farklı RNG akışında ilk doğum çoğunlukla önde olmalı.
    /// Tüm adaylar 508 m veto yarıçapı dışında → frustum kararı etkilemez.
    #[test]
    fn runtime_spawn_prefers_forward_cone() {
        let build = || {
            let mut world = TrafficWorld::new();
            world
                .profiles
                .push(TrafficProfile::new("test", 1500.0, 125.0, 0.6, &[], &[]));
            for (id, x) in [(1u32, 0.0), (2, 550.0)] {
                world.lanes.push(TrafficLane {
                    id,
                    part: 0,
                    speed_mps: 30.0,
                    points: vec![Vec3::new(x, 0.0, -320.0), Vec3::new(x, 0.0, 700.0)],
                    cum_dist: vec![0.0, 1020.0],
                    edges: Vec::new(),
                    total_len: 1020.0,
                    changes: Vec::new(),
                    role: 0,
                    priority: 0,
                    next: Vec::new(),
                    turns: Vec::new(),
                    roll: RefCell::new(Vec::new()),
                });
            }
            for (lane_idx, x, z) in [
                (0usize, 0.0, 520.0),
                (0, 0.0, 570.0),
                (0, 0.0, 620.0),
                (1, 550.0, 0.0),
                (1, 550.0, 60.0),
                (1, 550.0, 120.0),
            ] {
                let position = Vec3::new(x, 0.0, z);
                world
                    .spawn_grid
                    .entry((cell(position.x), cell(position.z)))
                    .or_default()
                    .push(SpawnPoint {
                        lane_idx,
                        at: 320.0 + z,
                        position,
                        direction: Vec3::Z,
                    });
            }
            world
        };
        assert!(is_forward_cone(Vec3::new(0.0, 0.0, 520.0), Vec3::ZERO, Vec3::Z));
        assert!(!is_forward_cone(Vec3::new(550.0, 0.0, 0.0), Vec3::ZERO, Vec3::Z));
        let camera = Frustum::from_view_proj(Mat4::perspective_rh(1.2, 1.7, 0.05, 1800.0));
        let mut ahead_first = 0;
        for seed in 0..24u32 {
            let mut world = build();
            world.rng = seed.wrapping_mul(7919).wrapping_add(13);
            let context = SpawnContext {
                position: Vec3::ZERO,
                heading: 0.0,
                speed: 0.0,
                camera: Some(&camera),
            };
            assert!(world.spawn(0, &context), "tohum {seed}: doğum olmalı");
            if world.cars[0].lane_idx == 0 {
                ahead_first += 1;
            }
        }
        assert!(ahead_first >= 15, "ileri-koni eğilimi zayıf: {ahead_first}/24");
    }

    /// Oyuncu şerit eşleştirme + ileri-zincir rezervi: 150-450 m ileriye, görünmezlik korunarak.
    #[test]
    fn player_lane_match_and_forward_chain() {
        let mut world = TrafficWorld::new();
        let roads = r#"{"lanes":[{"id":1,"speed":100,"points":[[0,0,0],[0,0,600]]},{"id":2,"speed":100,"points":[[0,0,602],[0,0,1202]]}]}"#;
        world
            .load_roads(roads, r#"{"turns":[],"laneChanges":[]}"#)
            .unwrap();
        world
            .profiles
            .push(TrafficProfile::new("test", 1500.0, 125.0, 0.6, &[], &[]));
        world.count = 8;
        let forward = Vec3::Z;
        let player = Vec3::new(0.0, 0.0, 100.0);
        let matched = world.find_player_lane(player, forward).expect("şerit eşleşmeli");
        assert_eq!(matched.0, 0);
        assert!((matched.1 - 100.0).abs() < 0.05, "s ≈ 100 olmalı: {}", matched.1);
        assert_eq!(
            world.find_player_lane(Vec3::new(50.0, 0.0, 100.0), forward),
            None
        );
        let chain = world.forward_chain_points(player, (0, 100.0));
        assert!(!chain.is_empty());
        for point in &chain {
            let along = horizontal_distance_squared(point.position, player).sqrt();
            assert!(
                (150.0..=450.0).contains(&along),
                "zincir 150-450 m olmalı: {along}"
            );
        }
        // Identity frustum: zincir adayları kamera dışı sayılır.
        let camera = Frustum::from_view_proj(Mat4::IDENTITY);
        let context = SpawnContext {
            position: player,
            heading: 0.0,
            speed: 0.0,
            camera: Some(&camera),
        };
        assert!(world.spawn(0, &context));
        let car = &world.cars[0];
        assert_eq!(car.lane_idx, 0);
        assert!(
            (250.0..=260.0).contains(&car.s),
            "zincir başı s=252 olmalı: {}",
            car.s
        );
    }

    /// Gerçek doğum çeşitliliği: model/renk/sürücü mizacı slota yapışık değil, PRNG ile değişir.
    #[test]
    fn per_spawn_variety_uses_prng() {
        let mut world = TrafficWorld::new();
        world
            .profiles
            .push(TrafficProfile::new("sedan", 1500.0, 125.0, 0.6, &[], &[]));
        world
            .profiles
            .push(TrafficProfile::new("van", 2600.0, 110.0, 0.6, &[], &[]));
        world
            .profiles
            .push(TrafficProfile::new("sport", 1400.0, 180.0, 0.6, &[], &[]));
        world.set_palettes(
            &[1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 0.0],
            &[],
        );
        world.lanes.push(TrafficLane {
            id: 1,
            part: 0,
            speed_mps: 30.0,
            points: vec![Vec3::NEG_Z * 320.0, Vec3::Z * 700.0],
            cum_dist: vec![0.0, 1020.0],
            edges: Vec::new(),
            total_len: 1020.0,
            changes: Vec::new(),
            role: 0,
            priority: 0,
            next: Vec::new(),
            turns: Vec::new(),
            roll: RefCell::new(Vec::new()),
        });
        for (dist, at) in [
            (70.0, 390.0),
            (120.0, 440.0),
            (170.0, 490.0),
            (220.0, 540.0),
            (270.0, 590.0),
            (320.0, 640.0),
        ] {
            let position = Vec3::new(0.0, 0.0, dist);
            world
                .spawn_grid
                .entry((cell(position.x), cell(position.z)))
                .or_default()
                .push(SpawnPoint {
                    lane_idx: 0,
                    at,
                    position,
                    direction: Vec3::Z,
                });
        }
        let context = SpawnContext {
            position: Vec3::ZERO,
            heading: 0.0,
            speed: 0.0,
            camera: None,
        };
        for slot in 0..6 {
            assert!(world.spawn(slot, &context), "slot {slot} doğmalı");
        }
        assert_eq!(world.cars.len(), 6);
        let models: HashSet<usize> = world.cars.iter().map(|car| car.model_idx).collect();
        assert!(models.len() > 1, "modeller hep aynı: {models:?}");
        let colors: HashSet<u32> = world
            .cars
            .iter()
            .map(|car| {
                car.color[0].to_bits()
                    ^ car.color[1].to_bits().wrapping_mul(31)
                    ^ car.color[2].to_bits().wrapping_mul(57)
            })
            .collect();
        assert!(colors.len() > 1, "renkler hep aynı");
        let factors: Vec<f32> = world.cars.iter().map(|car| car.speed_factor).collect();
        for factor in &factors {
            assert!((0.65..=0.95).contains(factor), "hız mizacı aralık dışı: {factor}");
        }
        let spread =
            factors.iter().cloned().fold(0.0f32, f32::max) - factors.iter().cloned().fold(1.0f32, f32::min);
        assert!(spread > 0.05, "sürücü mizacı hep aynı: {factors:?}");
    }

    /// Ayna/arka patlama koruması: 150 m içindeki arka-koni adayı runtime'da veto edilir.
    #[test]
    fn rear_mirror_veto_blocks_close_behind_spawn() {
        assert!(is_rear_mirror(Vec3::new(0.0, 0.0, -100.0), Vec3::ZERO, Vec3::Z));
        assert!(!is_rear_mirror(Vec3::new(550.0, 0.0, 0.0), Vec3::ZERO, Vec3::Z));
        assert!(!is_rear_mirror(Vec3::new(0.0, 0.0, -200.0), Vec3::ZERO, Vec3::Z));
        let build = |x: f32, z: f32, at: f32| {
            let mut world = TrafficWorld::new();
            world
                .profiles
                .push(TrafficProfile::new("test", 1500.0, 125.0, 0.6, &[], &[]));
            world.lanes.push(TrafficLane {
                id: 1,
                part: 0,
                speed_mps: 30.0,
                points: vec![Vec3::NEG_Z * 320.0, Vec3::Z * 700.0],
                cum_dist: vec![0.0, 1020.0],
                edges: Vec::new(),
                total_len: 1020.0,
                changes: Vec::new(),
                role: 0,
                priority: 0,
                next: Vec::new(),
                turns: Vec::new(),
                roll: RefCell::new(Vec::new()),
            });
            let position = Vec3::new(x, 0.0, z);
            world
                .spawn_grid
                .entry((cell(position.x), cell(position.z)))
                .or_default()
                .push(SpawnPoint {
                    lane_idx: 0,
                    at,
                    position,
                    direction: Vec3::Z,
                });
            world
        };
        let camera = Frustum::from_view_proj(Mat4::perspective_rh(1.2, 1.7, 0.05, 1800.0));
        // Tek aday arkada (100 m): ayna vetosu → doğum yok (kamera arkasında, frustum dışı).
        let mut rear = build(0.0, -100.0, 220.0);
        let context = SpawnContext {
            position: Vec3::ZERO,
            heading: 0.0,
            speed: 0.0,
            camera: Some(&camera),
        };
        assert!(!rear.spawn(0, &context), "arka-koni adayı veto edilmeli");
        // Tek aday yanda (550 m): veto yok → doğum var.
        let mut side = build(550.0, 0.0, 320.0);
        assert!(side.spawn(0, &context));
    }

    /// Şerit rol/öncelik ağırlığı + paralel şerit komşuluğu + kamyon kuralı.
    #[test]
    fn lane_role_weight_and_sibling_truck_balancing() {
        assert_eq!(lane_role_weight(0, 0), 1.0);
        assert!((lane_role_weight(2, 0) - 0.25).abs() < 1e-6);
        assert!((lane_role_weight(0, -1) - 0.3).abs() < 1e-6);
        assert!(lane_role_weight(4, 0) > lane_role_weight(0, 0));
        assert!(lane_role_weight(0, 3) > 1.0);
        let mut world = TrafficWorld::new();
        let roads = r#"{"lanes":[{"id":1,"speed":120,"points":[[0,0,-600],[0,0,600]]},{"id":2,"speed":60,"points":[[4,0,-600],[4,0,600]]}]}"#;
        let routes = r#"{"turns":[],"laneChanges":[[1,0,100,2,0,124]]}"#;
        world.load_roads(roads, routes).unwrap();
        assert_eq!(world.sibling_lanes_at(0, 100.0), vec![1]);
        assert!(world.sibling_lanes_at(0, 900.0).is_empty());
        assert_eq!(world.lane_occupancy(0), 0);
        // Tek kamyon profili: hızlı şeritte veto, yavaş komşuya doğum.
        world
            .profiles
            .push(TrafficProfile::new("for-transit", 2600.0, 110.0, 0.6, &[], &[]));
        world.spawn_grid.clear();
        for (lane_idx, x) in [(0usize, 0.0), (1, 4.0)] {
            let position = Vec3::new(x, 0.0, -500.0);
            world
                .spawn_grid
                .entry((cell(position.x), cell(position.z)))
                .or_default()
                .push(SpawnPoint {
                    lane_idx,
                    at: 100.0,
                    position,
                    direction: Vec3::Z,
                });
        }
        let camera = Frustum::from_view_proj(Mat4::perspective_rh(1.2, 1.7, 0.05, 1800.0));
        let context = SpawnContext {
            position: Vec3::ZERO,
            heading: 0.0,
            speed: 0.0,
            camera: Some(&camera),
        };
        assert!(world.spawn(0, &context));
        assert_eq!(
            world.cars[0].lane_idx, 1,
            "kamyon yavaş komşu şeride doğmalı"
        );
    }

    /// P0-1: Gore ağzında kitlenen onaylı yan geçiş ölümsüz kalmaz:
    /// çıkış kapalı + 6 sn+ duruşta temizlenir ya da akmaya döner.
    #[test]
    fn committed_lateral_blocked_at_gore_does_not_stay_immortal() {
        let mut world = TrafficWorld::new();
        let roads = r#"{"lanes":[{"id":1,"points":[[0,0,0],[0,0,600]]},{"id":2,"points":[[4,0,0],[4,0,600]]}]}"#;
        let routes = r#"{"turns":[],"laneChanges":[[1,0,100,2,0,124]]}"#;
        world.load_roads(roads, routes).unwrap();
        world
            .profiles
            .push(TrafficProfile::new("test", 1500.0, 125.0, 0.6, &[], &[]));
        world.count = 2;
        // Onaylı yan geçiş yolunun sonunda donmuş araç.
        let route = LaneChangeRoute {
            at: 100.0,
            end: 1,
            end_at: 124.0,
        };
        let path = Rc::new(lane_change_path(
            &world.lanes[0],
            &world.lanes[1],
            route,
            LANE_CHANGE_SPAN,
        ));
        let path_len = path.total_len;
        let mut stuck = test_car(0, 0, 0.0);
        stuck.s = path_len - 0.01;
        stuck.speed = 0.0;
        stuck.stopped_for = 7.0;
        stuck.changing = Some(LaneChange {
            route,
            span: LANE_CHANGE_SPAN,
            path,
            junction: None,
            lateral: true,
        });
        world.cars.push(stuck);
        // Hedef şeritte girişi kapatan duran araç.
        let mut blocker = test_car(1, 1, 124.0);
        blocker.speed = 0.0;
        blocker.speed_factor = 0.0;
        world.cars.push(blocker);
        // Oyuncu 40 m'de: eski ölümsüzlük kuşağının içi.
        let player = Vec3::new(40.0, 0.0, 112.0);
        let camera = Frustum::from_view_proj(Mat4::perspective_rh(1.2, 1.7, 0.05, 1800.0));
        for _ in 0..10 {
            world.step_traffic(player, 0.0, 0.0, &camera);
        }
        let frozen = world
            .cars
            .iter()
            .any(|car| car.slot == 0 && car.changing.is_some() && car.stopped_for > 6.0);
        assert!(
            !frozen,
            "gore ağzında donmuş yan geçiş ölümsüz kalmamalı"
        );
    }

    /// P0-2: Çıkmaz şerit sonu 2 m kala park edip 70 m içinde ölümsüz kalmaz.
    #[test]
    fn dead_end_lane_car_retires_instead_of_parking_forever() {
        let mut world = TrafficWorld::new();
        let roads = r#"{"lanes":[{"id":1,"speed":60,"points":[[0,0,0],[0,0,100]]}]}"#;
        world
            .load_roads(roads, r#"{"turns":[],"laneChanges":[]}"#)
            .unwrap();
        world
            .profiles
            .push(TrafficProfile::new("test", 1500.0, 125.0, 0.6, &[], &[]));
        world.count = 1;
        let mut car = test_car(0, 0, 97.8);
        car.speed = 0.0;
        car.stopped_for = 7.0;
        world.cars.push(car);
        // Oyuncu 40 m'de: eski `away > 70^2` kolu bunu korurdu.
        let player = Vec3::new(40.0, 0.0, 98.0);
        let camera = Frustum::from_view_proj(Mat4::perspective_rh(1.2, 1.7, 0.05, 1800.0));
        for _ in 0..5 {
            world.step_traffic(player, 0.0, 0.0, &camera);
        }
        assert!(
            world.cars.iter().all(|car| car.slot != 0),
            "çıkmaz tuzaktaki araç 70 m içinde bile temizlenmeli"
        );
    }

    /// P0-3: Gişe meydanı: aynı kavşaktaki farklı peron şeritleri
    /// birbirini dondurmaz, paralel akış sürer.
    #[test]
    fn toll_plaza_parallel_booth_lanes_do_not_freeze_each_other() {
        let mut world = TrafficWorld::new();
        let roads = r#"{"lanes":[
            {"id":1,"speed":60,"points":[[-4,0,0],[-4,0,90],[-4,0,100]]},
            {"id":2,"speed":60,"points":[[4,0,0],[4,0,90],[4,0,100]]},
            {"id":3,"speed":60,"points":[[-4,0,104],[-4,0,204]]},
            {"id":4,"speed":60,"points":[[4,0,104],[4,0,204]]}],
            "intersections":[[[-8,0,95],[8,0,95],[8,0,109],[-8,0,109]]]}"#;
        let turns = r#"{"turns":[
            {"junction":0,"from":[1,0,98],"to":[3,0,2],"points":[[-4,0,98],[-4,0,101],[-4,0,104]]},
            {"junction":0,"from":[2,0,98],"to":[4,0,2],"points":[[4,0,98],[4,0,101],[4,0,104]]}]}"#;
        world.load_roads(roads, turns).unwrap();
        world
            .profiles
            .push(TrafficProfile::new("test", 1500.0, 125.0, 0.6, &[], &[]));
        world.count = 2;
        // 0. araç kavşak içinde (A peronu), 1. araç B peronuna yaklaşıyor.
        let inside = test_car(0, 0, 97.0);
        // Plan kontrolü kopya üzerinde: asıl probe'un last_turn_entry'sine
        // dokunulmaz, yoksa sim içinde dönüş "kullanılmış" sayılır.
        let mut template = test_car(1, 1, 85.0);
        template.speed = 10.0;
        template.last_turn_entry = 84.99;
        let plan = choose_turn(&world.lanes, 1, &mut template, &HashSet::new())
            .expect("B peronu dönüş planı kurulmalı");
        assert_eq!(plan.junction, Some(0));
        let snapshots = vec![
            CarSnapshot {
                slot: 0,
                lane_idx: 0,
                at: 97.0,
                speed: 5.0,
                position: Vec3::new(-4.0, 0.0, 97.0),
                changing: None,
                committed: false,
                wrecked: false,
                junction: Some(0),
                length: 4.6,
            },
            CarSnapshot {
                slot: 1,
                lane_idx: 1,
                at: 85.0,
                speed: 10.0,
                position: Vec3::new(4.0, 0.0, 85.0),
                changing: None,
                committed: false,
                wrecked: false,
                junction: None,
                length: 4.6,
            },
        ];
        assert!(
            exit_has_space(
                &world.lanes,
                &template,
                &plan,
                Vec3::new(200.0, 0.0, 0.0),
                0.0,
                &snapshots,
                false
            ),
            "farklı peron şeridi kavşak girişini kapatmamalı"
        );
        let mut probe = test_car(1, 1, 85.0);
        probe.speed = 10.0;
        world.cars.push(inside);
        world.cars.push(probe);
        let camera = Frustum::from_view_proj(Mat4::perspective_rh(1.2, 1.7, 0.05, 1800.0));
        for _ in 0..60 {
            world.step_traffic(Vec3::new(200.0, 0.0, 0.0), 0.0, 0.0, &camera);
        }
        let probe = world
            .cars
            .iter()
            .find(|car| car.slot == 1)
            .expect("probe yaşamalı");
        assert!(
            probe.lane_idx == 3 || probe.s > 96.0,
            "B peronu A peronu yüzünden donmamalı (lane={}, s={})",
            probe.lane_idx,
            probe.s
        );
    }

    /// P2: Ayrılan çatal goresine yan geçiş veto edilir.
    #[test]
    fn diverging_fork_lane_change_is_vetoed() {
        let mut world = TrafficWorld::new();
        let roads = r#"{"lanes":[
            {"id":1,"speed":120,"points":[[0,0,0],[0,0,600]]},
            {"id":2,"speed":120,"points":[[0,0,100],[100,0,400]]}]}"#;
        let routes = r#"{"turns":[],"laneChanges":[[1,0,100,2,0,10]]}"#;
        world.load_roads(roads, routes).unwrap();
        world
            .profiles
            .push(TrafficProfile::new("test", 1500.0, 125.0, 0.6, &[], &[]));
        // Kuyrukta (gap dar) ama hedef çatal hızla uzaklaşıyor.
        let car = test_car(0, 0, 95.0);
        let car = TrafficCar { speed: 20.0, ..car };
        assert!(
            choose_lane_change(
                &world.lanes,
                &car,
                10.0,
                0.0,
                Vec3::new(500.0, 0.0, 0.0),
                30.0,
                &[],
                &HashSet::new(),
            )
            .is_none(),
            "ayrılan çatal goresine geçiş kurulmamalı"
        );
    }

    /// P2: Onaysız birleşme planları birbirini kilitlemez;
    /// yalnız onaylı birleşme hedefi kapatır.
    #[test]
    fn uncommitted_merge_plans_do_not_deadlock_each_other() {
        let mut world = TrafficWorld::new();
        let roads = r#"{"lanes":[{"id":1,"points":[[0,0,0],[0,0,600]]},{"id":2,"points":[[4,0,0],[4,0,600]]}]}"#;
        let routes = r#"{"turns":[],"laneChanges":[[1,0,100,2,0,124]]}"#;
        world.load_roads(roads, routes).unwrap();
        world
            .profiles
            .push(TrafficProfile::new("test", 1500.0, 125.0, 0.6, &[], &[]));
        let car_a = test_car(0, 0, 98.0);
        let base = world.lanes[0].changes[0];
        let span = LANE_CHANGE_SPAN;
        let path = Rc::new(lane_change_path(
            &world.lanes[0],
            &world.lanes[1],
            base,
            span,
        ));
        let change_a = LaneChange {
            route: base,
            span,
            path,
            junction: None,
            lateral: true,
        };
        let player = Vec3::new(500.0, 0.0, 0.0);
        // Aynı hedefe onaysız planı olan komşu: veto YOK.
        let uncommitted = CarSnapshot {
            slot: 1,
            lane_idx: 0,
            at: 98.0,
            speed: 10.0,
            position: Vec3::new(0.0, 0.0, 98.0),
            changing: Some(LaneChangeRoute {
                at: 100.0,
                end: 1,
                end_at: 130.0,
            }),
            committed: false,
            wrecked: false,
            junction: None,
            length: 4.6,
        };
        assert!(
            exit_has_space(
                &world.lanes,
                &car_a,
                &change_a,
                player,
                30.0,
                &[uncommitted],
                false
            ),
            "onaysız planlar birbirini veto etmemeli"
        );
        // Aynı hedefe onaylı birleşme: veto VAR.
        let committed = CarSnapshot {
            committed: true,
            ..uncommitted
        };
        assert!(
            !exit_has_space(
                &world.lanes,
                &car_a,
                &change_a,
                player,
                30.0,
                &[committed],
                false
            ),
            "onaylı birleşme hedefi kapatmalı"
        );
    }

    /// Watchdog: yolu engelsiz ama hareketsiz kalan araç kalkar (uzakta düşer,
    /// yakında planını iptal edip yürür); önünde gerçek araç/oyuncu olan kalkmaz.
    ///
    /// Kök senaryo (gore/ayrım): turn planı hedef şeritteki vrak yüzünden
    /// bloke olur, aracın kendi koridoru boştur. Lateral planlar blokede
    /// düşürüldüğü için kalıcı hayalet yalnız turn planıyla kurulur.
    #[test]
    fn watchdog_clears_phantom_stall_but_spares_real_queue() {
        let build_turn = || {
            let mut world = TrafficWorld::new();
            // 2. şerit yanda (x=4): vrak koridor dışı kalır ama hedefi kapatır.
            let roads = r#"{"lanes":[{"id":1,"points":[[0,0,0],[0,0,100]]},{"id":2,"points":[[4,0,102],[4,0,202]]}],"intersections":[[[-8,0,95],[8,0,95],[8,0,109],[-8,0,109]]]}"#;
            let turns = r#"{"turns":[{"junction":0,"from":[1,0,98],"to":[2,0,2],"points":[[0,0,98],[0,0,101],[4,0,104]]}]}"#;
            world.load_roads(roads, turns).unwrap();
            world
                .profiles
                .push(TrafficProfile::new("test", 1500.0, 125.0, 0.6, &[], &[]));
            world.count = 2;
            world
        };
        // Hedef şeritte (koridor dışında) duran vrak: turn planını kapatır.
        let wreck_blocker = |slot: usize| {
            let mut blocker = test_car(slot, 1, 2.0);
            blocker.speed = 0.0;
            blocker.speed_factor = 0.0;
            blocker.wreck = Some(Wreck::new(
                Vec3::new(4.0, 0.0, 104.0),
                0.0,
                0.0,
                0.0,
                1500.0,
                4.6,
            ));
            blocker
        };
        // Girişte (s=97) bekleyen planlı turn: stop_gap tutar, koridor boştur.
        let phantom_turn = |world: &TrafficWorld, slot: usize| {
            let turn = &world.lanes[0].turns[0];
            let mut car = test_car(slot, 0, 97.0);
            car.speed = 0.0;
            // Mevcut kuralların (8/12/14 sn) hiçbiri tutmamalı ki düşüş
            // yalnız watchdog'a atfedilebilsin.
            car.stopped_for = 5.0;
            car.watchdog_stuck = 6.9;
            car.planned = Some(LaneChange {
                route: turn.route,
                span: 0.0,
                path: Rc::clone(&turn.path),
                junction: turn.junction,
                lateral: false,
            });
            car
        };
        let camera = Frustum::from_view_proj(Mat4::perspective_rh(1.2, 1.7, 0.05, 1800.0));

        // Durum A (hayalet, oyuncu uzakta): koridor boş, watchdog ile düşer.
        let mut world = build_turn();
        world.cars.push(phantom_turn(&world, 0));
        world.cars.push(wreck_blocker(1));
        for _ in 0..10 {
            world.step_traffic(Vec3::new(0.0, 0.0, -200.0), 0.0, 0.0, &camera);
        }
        assert!(
            world.cars.iter().all(|car| car.slot != 0),
            "koridoru boş hayalet-tıkanıklık uzakta temizlenmeli"
        );
        assert!(
            world.cars.iter().any(|car| car.slot == 1),
            "vrak watchdog ile düşmemeli"
        );

        // Durum B (gerçek kuyruk): aynı şeritte önünde duran araç varken kalkmaz.
        // (Turnsuz düz yol: plan yok, saf takip.)
        let mut world = TrafficWorld::new();
        let roads = r#"{"lanes":[{"id":1,"points":[[0,0,0],[0,0,600]]},{"id":2,"points":[[4,0,0],[4,0,600]]}]}"#;
        world
            .load_roads(roads, r#"{"turns":[],"laneChanges":[]}"#)
            .unwrap();
        world
            .profiles
            .push(TrafficProfile::new("test", 1500.0, 125.0, 0.6, &[], &[]));
        world.count = 2;
        let mut leader = test_car(0, 0, 90.0);
        leader.speed = 0.0;
        leader.stopped_for = 8.0;
        leader.watchdog_stuck = 8.0;
        world.cars.push(leader);
        let mut ahead = test_car(1, 0, 96.0);
        ahead.speed = 0.0;
        ahead.speed_factor = 0.0;
        world.cars.push(ahead);
        for _ in 0..10 {
            world.step_traffic(Vec3::new(0.0, 0.0, -200.0), 0.0, 0.0, &camera);
        }
        assert!(
            world.cars.iter().any(|car| car.slot == 0),
            "önünde araç olan gerçek kuyruk watchdog ile düşmemeli"
        );

        // Durum C (oyuncu önde): oyuncu koridorda dururken araç kalkmaz.
        let mut world = TrafficWorld::new();
        world
            .load_roads(roads, r#"{"turns":[],"laneChanges":[]}"#)
            .unwrap();
        world
            .profiles
            .push(TrafficProfile::new("test", 1500.0, 125.0, 0.6, &[], &[]));
        world.count = 1;
        let mut car = test_car(0, 0, 90.0);
        car.speed = 0.0;
        car.stopped_for = 8.0;
        car.watchdog_stuck = 8.0;
        world.cars.push(car);
        for _ in 0..10 {
            world.step_traffic(Vec3::new(0.0, 0.0, 100.0), 0.0, 0.0, &camera);
        }
        assert!(
            world.cars.iter().any(|car| car.slot == 0),
            "oyuncu önündeyken araç watchdog ile düşmemeli"
        );

        // Durum D (yakın-görünür hayalet): önce plan iptal edilir, araç
        // yerinde durur ama hedefi bırakıp yürümeye başlar. Oyuncu 14 m
        // geride (ekran görüntüsündeki gibi: kamyon önde, çapraz duruyor).
        let mut world = build_turn();
        world.cars.push(phantom_turn(&world, 0));
        world.cars.push(wreck_blocker(1));
        for _ in 0..5 {
            world.step_traffic(Vec3::new(0.0, 0.0, 83.0), 0.0, 0.0, &camera);
        }
        let car = world
            .cars
            .iter()
            .find(|car| car.slot == 0)
            .expect("yakın-görünür araç hemen düşmemeli");
        assert!(
            car.planned.is_none(),
            "yakın-görünür hayalette önce şerit hedefi iptal edilmeli"
        );
    }

    /// Phase 3 (1): spawn_gen increments per slot + snapshot/guest round-trip
    /// preserves pose/roll/color/flags without double-inverting roll.
    #[test]
    fn mp_spawn_gen_and_snapshot_roundtrip_preserves_roll() {
        let mut world = TrafficWorld::new();
        world
            .profiles
            .push(TrafficProfile::new("test", 1500.0, 125.0, 0.6, &[], &[]));
        world.lanes.push(TrafficLane {
            id: 1,
            part: 0,
            speed_mps: 30.0,
            points: vec![Vec3::NEG_Z * 320.0, Vec3::Z * 700.0],
            cum_dist: vec![0.0, 1020.0],
            edges: Vec::new(),
            total_len: 1020.0,
            changes: Vec::new(),
            role: 0,
            priority: 0,
            next: Vec::new(),
            turns: Vec::new(),
            roll: RefCell::new(Vec::new()),
        });
        let mk_ctx = |pos: Vec3| SpawnContext { position: pos, heading: 0.0, camera: None, speed: 0.0 };
        // Seed grid with one candidate so spawn always succeeds.
        let position = Vec3::new(0.0, 0.0, 100.0);
        world.spawn_grid.entry((cell(position.x), cell(position.z))).or_default().push(SpawnPoint {
            lane_idx: 0, at: 420.0, position, direction: Vec3::Z,
        });
        assert!(world.spawn(3, &mk_ctx(Vec3::ZERO)));
        let g0 = world.cars.iter().find(|c| c.slot == 3).unwrap().spawn_gen;
        // Respawn same slot: new (slot, spawn_gen) pair.
        world.cars.retain(|c| c.slot != 3);
        world.spawn_grid.entry((cell(position.x), cell(position.z))).or_default().push(SpawnPoint {
            lane_idx: 0, at: 430.0, position, direction: Vec3::Z,
        });
        assert!(world.spawn(3, &mk_ctx(Vec3::ZERO)));
        let g1 = world.cars.iter().find(|c| c.slot == 3).unwrap().spawn_gen;
        assert_ne!(g0, g1, "respawn must bump spawn_gen");
        assert_eq!(g1, g0.wrapping_add(1));
        // Tweak known color/braking for round-trip checks.
        {
            let car = world.cars.iter_mut().find(|c| c.slot == 3).unwrap();
            car.color = [0.2, 0.4, 0.6];
            car.braking = true;
        }
        world.count = 8;
        world.enabled = true;
        let ground = |_: Vec3| 0.0f32;
        let snap = world.export_snapshot(&ground);
        assert_eq!(snap.len() % MP_SNAPSHOT_STRIDE, 0);
        assert!(!snap.is_empty());
        // Find our slot in the snapshot.
        let idx = snap.chunks_exact(MP_SNAPSHOT_STRIDE).position(|c| c[0] as usize == 3).expect("slot 3 exported");
        let c = &snap[idx * MP_SNAPSHOT_STRIDE..(idx + 1) * MP_SNAPSHOT_STRIDE];
        assert_eq!(c[1] as u16, g1);
        assert!((c[3] - 0.2).abs() < 1e-6 && (c[4] - 0.4).abs() < 1e-6 && (c[5] - 0.6).abs() < 1e-6);
        assert_eq!(c[6] as u8 & 1, 1, "braking flag must survive");
        // Guest ingest + guest instance build must match host instance build (no double roll).
        let snap_copy = snap.clone();
        let c_roll = c[12];
        let c_slot_ok = c[0];
        let _ = (c_roll, c_slot_ok);
        let mut guest = TrafficWorld::new();
        guest.profiles.push(TrafficProfile::new("test", 1500.0, 125.0, 0.6, &[], &[]));
        guest.lanes.push(TrafficLane {
            id: 1,
            part: 0,
            speed_mps: 30.0,
            points: vec![Vec3::NEG_Z * 320.0, Vec3::Z * 700.0],
            cum_dist: vec![0.0, 1020.0],
            edges: Vec::new(),
            total_len: 1020.0,
            changes: Vec::new(),
            role: 0,
            priority: 0,
            next: Vec::new(),
            turns: Vec::new(),
            roll: RefCell::new(Vec::new()),
        });
        guest.mp_mode = 2;
        guest.set_guest_state(&snap_copy);
        assert_eq!(guest.guest_cars.len(), 1);
        let g = &guest.guest_cars[0];
        assert_eq!(g.slot, 3);
        assert_eq!(g.spawn_gen, g1);
        assert!((g.roll - c[12]).abs() < 1e-6, "roll must round-trip exactly");
        let mut host_inst = Vec::new();
        let mut host_rng = Vec::new();
        world.build_instances(Vec3::new(0.0, 0.0, 100.0), &ground, &mut host_inst, &mut host_rng);
        let mut guest_inst = Vec::new();
        let mut guest_rng = Vec::new();
        guest.build_guest_instances(Vec3::new(0.0, 0.0, 100.0), &ground, &mut guest_inst, &mut guest_rng);
        assert_eq!(host_inst.len(), 1);
        assert_eq!(guest_inst.len(), 1);
        for k in 0..4 {
            for j in 0..4 {
                let a = [host_inst[0].col0, host_inst[0].col1, host_inst[0].col2, host_inst[0].col3][k][j];
                let b = [guest_inst[0].col0, guest_inst[0].col1, guest_inst[0].col2, guest_inst[0].col3][k][j];
                assert!((a - b).abs() < 1e-4, "instance col{k}[{j}] mismatch {a} vs {b}");
            }
        }
    }

    /// Phase 3 (2): dual-anchor retention keeps a car near the remote player
    /// (>1000 m from host) alive instead of culling by host HIDE_RANGE.
    #[test]
    fn mp_dual_anchor_retention_keeps_remote_near_car() {
        let mut world = TrafficWorld::new();
        let roads = r#"{"lanes":[{"id":1,"points":[[0,0,0],[0,0,3000]]}]}"#;
        world.load_roads(roads, r#"{"turns":[],"laneChanges":[]}"#).unwrap();
        world.profiles.push(TrafficProfile::new("test", 1500.0, 125.0, 0.6, &[], &[]));
        world.count = 2;
        world.enabled = true;
        world.mp_mode = 1;
        let host = Vec3::ZERO;
        let remote = Vec3::new(1500.0, 0.0, 0.0);
        world.set_remote_anchors(vec![RemoteAnchor { pos: remote, heading: 0.0, speed: 10.0 }]);
        // Car at x=1500 (near remote, 1500 m from host > HIDE_RANGE=740).
        let mut car = test_car(0, 0, 1500.0);
        // Force pose near remote: lane is along +z at x=0, so override by
        // placing car s such that position is (0,0,1500)? That is still
        // 1500m from host but 1500m in x from remote. Instead move remote
        // onto the lane: remote at (0,0,1500).
        let remote = Vec3::new(0.0, 0.0, 1500.0);
        world.set_remote_anchors(vec![RemoteAnchor { pos: remote, heading: 0.0, speed: 10.0 }]);
        car.s = 1500.0;
        car.unseen_for = 7.0; // would cull by host unseen>6s ...
        car.stopped_for = 0.0;
        world.cars.push(car);
        let camera = Frustum::from_view_proj(Mat4::perspective_rh(1.2, 1.7, 0.05, 1800.0));
        world.step_traffic(host, 0.0, 0.0, &camera);
        assert!(
            world.cars.iter().any(|c| c.slot == 0),
            "remote-near car must survive host HIDE_RANGE/unseen cull"
        );
        // Sanity: same car with no remote anchor gets culled by HIDE_RANGE.
        let mut solo = TrafficWorld::new();
        solo.load_roads(roads, r#"{"turns":[],"laneChanges":[]}"#).unwrap();
        solo.profiles.push(TrafficProfile::new("test", 1500.0, 125.0, 0.6, &[], &[]));
        solo.count = 2;
        solo.enabled = true;
        let mut car = test_car(0, 0, 1500.0);
        car.s = 1500.0;
        car.unseen_for = 7.0;
        solo.cars.push(car);
        solo.step_traffic(host, 0.0, 0.0, &camera);
        // Note: culled slot may respawn elsewhere; assert the far car itself is gone.
        assert!(
            solo.cars.iter().all(|c| (c.s - 1500.0).abs() > 100.0),
            "without remote anchor the far car must be culled (found {:?})",
            solo.cars.iter().map(|c| (c.slot, c.s)).collect::<Vec<_>>()
        );
    }

    /// Phase 3 (3): guest impact capture -> take_traffic_hits (closing<=45)
    /// and host apply_remote_traffic_hit wakes a wreck only on spawn_gen match.
    #[test]
    fn mp_guest_hit_capture_and_remote_apply_match_spawn_gen() {
        use crate::traffic_wreck::TrafficImpact;
        // Guest side: one guest car at origin.
        let mut guest = TrafficWorld::new();
        guest.profiles.push(TrafficProfile::new("test", 1500.0, 125.0, 0.6, &[], &[]));
        guest.mp_mode = 2;
        guest.guest_cars.push(GuestCar {
            slot: 5, spawn_gen: 7, model_idx: 0, color: [1.0; 3],
            braking: false, is_wreck: false,
            pos: Vec3::ZERO, yaw: 0.0, pitch: 0.0, roll: 0.0,
            vel: Vec2::ZERO,
        });
        let impacts = vec![TrafficImpact {
            closing: 80.0, // excessive: must clamp to 45
            position: Vec3::new(1.0, 0.0, 0.0),
            normal: Vec2::new(1.0, 0.0),
        }];
        guest.apply_impacts(&impacts, 1740.0, &[]);
        let hits = guest.take_guest_hits();
        assert_eq!(hits.len(), MP_HIT_STRIDE);
        assert_eq!(hits[0] as u32, 5);
        assert_eq!(hits[1] as u16, 7);
        assert!(hits[2] <= 45.0 + 1e-6 && hits[2] > 0.5, "closing must clamp to <=45");
        // Drained.
        assert!(guest.take_guest_hits().is_empty());
        // Host side: matching car wrecks, mismatched spawn_gen ignored.
        let mut host = TrafficWorld::new();
        let roads = r#"{"lanes":[{"id":1,"points":[[0,0,0],[0,0,600]]}]}"#;
        host.load_roads(roads, r#"{"turns":[],"laneChanges":[]}"#).unwrap();
        host.profiles.push(TrafficProfile::new("test", 1500.0, 125.0, 0.6, &[], &[]));
        host.count = 6;
        host.enabled = true;
        let mut car = test_car(5, 0, 100.0);
        car.spawn_gen = 7;
        host.cars.push(car);
        host.apply_remote_hit(5, 7, 80.0, Vec3::new(0.0, 0.0, 100.0), Vec2::new(1.0, 0.0));
        let wrecked = host.cars.iter().find(|c| c.slot == 5).unwrap();
        assert!(wrecked.wreck.is_some(), "matching spawn_gen must wake a wreck");
        // Stale generation: no wreck.
        let mut host2 = TrafficWorld::new();
        host2.load_roads(roads, r#"{"turns":[],"laneChanges":[]}"#).unwrap();
        host2.profiles.push(TrafficProfile::new("test", 1500.0, 125.0, 0.6, &[], &[]));
        host2.count = 6;
        host2.enabled = true;
        let mut car = test_car(5, 0, 100.0);
        car.spawn_gen = 8;
        host2.cars.push(car);
        host2.apply_remote_hit(5, 7, 10.0, Vec3::new(0.0, 0.0, 100.0), Vec2::new(1.0, 0.0));
        assert!(
            host2.cars.iter().find(|c| c.slot == 5).unwrap().wreck.is_none(),
            "stale spawn_gen must not wreck"
        );
    }

    /// Guest cars sit flush on the guest-local road mesh: a 0.6 m drift snaps
    /// to ground, while a 10 m overpass difference never teleports.
    #[test]
    fn guest_instances_snap_to_local_ground_within_threshold() {
        let mut world = TrafficWorld::new();
        world
            .profiles
            .push(TrafficProfile::new("test", 1500.0, 125.0, 0.6, &[], &[]));
        let ground = |_: Vec3| 10.0f32;
        let player = Vec3::new(0.0, 10.0, 100.0);
        let mk_guest = |y: f32| GuestCar {
            slot: 0,
            spawn_gen: 1,
            model_idx: 0,
            color: [1.0; 3],
            braking: false,
            is_wreck: false,
            pos: Vec3::new(0.0, y, 100.0),
            yaw: 0.0,
            pitch: 0.0,
            roll: 0.0,
            vel: Vec2::ZERO,
        };
        // 0.6 m off local ground -> snaps to ground + 0.025 render offset.
        world.guest_cars.push(mk_guest(10.6));
        let mut inst = Vec::new();
        let mut rng = Vec::new();
        world.build_guest_instances(player, &ground, &mut inst, &mut rng);
        assert_eq!(inst.len(), 1);
        assert!(
            (inst[0].col3[1] - 10.025).abs() < 1e-4,
            "guest 0.6 m off ground must snap: y={}",
            inst[0].col3[1]
        );
        // 10 m overpass difference -> no teleport, keeps authored height.
        world.guest_cars.clear();
        world.guest_cars.push(mk_guest(0.0));
        inst.clear();
        rng.clear();
        world.build_guest_instances(player, &ground, &mut inst, &mut rng);
        assert_eq!(inst.len(), 1);
        assert!(
            (inst[0].col3[1] - 0.025).abs() < 1e-4,
            "10 m overpass gap must not teleport: y={}",
            inst[0].col3[1]
        );
    }

    /// Normal lane car 0.5 m off ground renders at ground + 0.025.
    #[test]
    fn lane_car_snaps_to_ground_in_build_instances() {
        let mut world = TrafficWorld::new();
        let roads = r#"{"lanes":[{"id":1,"points":[[0,0.5,0],[0,0.5,600]]}]}"#;
        world.load_roads(roads, r#"{"turns":[],"laneChanges":[]}"#).unwrap();
        world
            .profiles
            .push(TrafficProfile::new("test", 1500.0, 125.0, 0.6, &[], &[]));
        world.count = 1;
        world.enabled = true;
        world.cars.push(test_car(0, 0, 100.0));
        // Lane pose y = 0.5, real road mesh at 0.0 -> snap, + 0.025 offset.
        let ground = |_: Vec3| 0.0f32;
        let mut inst = Vec::new();
        let mut rng = Vec::new();
        world.build_instances(Vec3::new(0.0, 0.0, 100.0), &ground, &mut inst, &mut rng);
        assert_eq!(inst.len(), 1);
        assert!(
            (inst[0].col3[1] - 0.025).abs() < 1e-4,
            "lane car 0.5 m off ground must render at ground + 0.025: y={}",
            inst[0].col3[1]
        );
    }
}
