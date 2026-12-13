use crate::map::Frustum;
use crate::traffic_wreck::{TrafficImpact, Wreck};
use std::{cell::RefCell, collections::HashMap, rc::Rc};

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
    unseen_for: f32,
    stopped_for: f32,
    planned: Option<LaneChange>,
    changing: Option<LaneChange>,
    change_cooldown: f32,
    wreck: Option<Wreck>,
    last_turn_entry: f32,
    spawn: u32,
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
const LANE_CHANGE_SPAN: f32 = 24.0;
const CAR_LENGTH: f32 = 4.6;

fn cell(value: f32) -> i32 {
    (value / CELL_SIZE).floor() as i32
}

/// Fren lambası kuralı: yavaşlarken yanar + dururken tutuşta yanık kalır.
/// Gaz isteyen (kalkıştaki) araçta sönük kalır.
pub fn brake_lights(speed: f32, desired: f32) -> bool {
    desired < speed - 0.8 || (speed < 0.25 && desired < 0.25)
}

fn world_position(native: Vec3, player: Vec3) -> Vec3 {
    Vec3::new(player.x - native.x, native.y, player.z - native.z)
}

fn horizontal_distance_squared(a: Vec3, b: Vec3) -> f32 {
    (a.x - b.x).powi(2) + (a.z - b.z).powi(2)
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
    snapshots: Vec<CarSnapshot>,
    pub completed_lane_changes: u32,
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
            snapshots: Vec::with_capacity(MAX_TRAFFIC_INSTANCES),
            completed_lane_changes: 0,
        }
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

    fn slot_color(&self, slot: usize, profile: &TrafficProfile) -> [f32; 3] {
        let palette = if profile.vintage { &self.vintage_palette } else { &self.modern_palette };
        if palette.is_empty() {
            [1.0; 3]
        } else {
            palette[(slot * 13 + 7) % palette.len()]
        }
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
                let gap = offset.x.hypot(offset.z);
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

    pub fn apply_impacts(&mut self, impacts: &[TrafficImpact], mass: f32) {
        let mut strongest: [Option<&TrafficImpact>; MAX_TRAFFIC_INSTANCES] =
            [None; MAX_TRAFFIC_INSTANCES];
        for impact in impacts
            .iter()
            .filter(|impact| impact.closing.is_finite() && impact.closing >= 0.3)
        {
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
            if let Some((slot, _)) = best {
                if strongest[slot].is_none_or(|previous| previous.closing < impact.closing) {
                    strongest[slot] = Some(impact);
                }
            }
        }
        for car in &mut self.cars {
            let Some(impact) = strongest[car.slot] else {
                continue;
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
                wreck.strike(impact, mass);
            }
        }
    }

    pub fn step_wrecks(
        &mut self,
        dt: f32,
        ray: impl Fn(Vec3, Vec3, f32) -> f32,
        ground: impl Fn(Vec3) -> f32,
    ) {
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
        self.count = count.min(MAX_TRAFFIC_INSTANCES);
        self.speed_scale = pace.clamp(0.5, 1.3);
        self.aggression = aggression.clamp(0.0, 1.0);
    }

    pub fn request_reseed(&mut self) {
        self.reseed = true;
    }

    pub fn set_count(&mut self, count: usize, position: Vec3, heading: f32) {
        self.count = count.min(MAX_TRAFFIC_INSTANCES);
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
        self.spawn_candidates.clear();
        for x in cell(player.x - max_range)..=cell(player.x + max_range) {
            for z in cell(player.z - max_range)..=cell(player.z + max_range) {
                if let Some(points) = self.spawn_grid.get(&(x, z)) {
                    self.spawn_candidates
                        .extend(points.iter().copied().filter(|point| {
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
        let near_pool = (self.spawn_candidates.len() / 3).max(1);
        for attempt in 0..SPAWN_ATTEMPTS.min(self.spawn_candidates.len()) {
            let pool = if attempt < 3 { near_pool } else { self.spawn_candidates.len() };
            let candidate = (self.next_rand() * pool as f32) as usize;
            let point = self.spawn_candidates.swap_remove(candidate);
            if point.direction.with_y(0.0).normalize_or_zero().dot(forward) < ONCOMING_DOT {
                continue;
            }
            if context.camera.is_some_and(|frustum| {
                horizontal_distance_squared(point.position, player)
                    <= (DRAW_RANGE + SPAWN_RADIUS).powi(2)
                    && frustum.intersects_sphere(
                        world_position(point.position, player) + Vec3::Y * 0.8,
                        SPAWN_RADIUS,
                    )
            }) {
                continue;
            }
            if self.cars.iter().any(|car| {
                let (position, _) = car.pose(&self.lanes, 0.0);
                (position.y - point.position.y).abs() < 3.0
                    && (horizontal_distance_squared(position, point.position) < 13.0_f32.powi(2)
                        || (car.lane_idx == point.lane_idx && (car.s - point.at).abs() < 40.0))
            }) {
                continue;
            }
            let limit = self.lanes[point.lane_idx].edge(point.at).speed;
            let model_idx = *self.slot_models[slot].get_or_insert(slot % self.profiles.len());
            let profile = &self.profiles[model_idx];
            self.slot_spawns[slot] = self.slot_spawns[slot].wrapping_add(1);
            let color = self.slot_color(slot, profile);
            self.cars.push(TrafficCar {
                last_gap: f32::INFINITY,
                lane_idx: point.lane_idx,
                s: point.at,
                speed: profile.max_speed.min(limit * 0.70 * self.speed_scale),
                speed_factor: 0.65 + (slot as f32 * 0.618).fract() * 0.30,
                model_idx,
                color,
                braking: false,
                slot,
                unseen_for: 0.0,
                stopped_for: 0.0,
                planned: None,
                changing: None,
                change_cooldown: 0.0,
                wreck: None,
                last_turn_entry: point.at - 0.01,
                spawn: self.slot_spawns[slot],
            });
            return true;
        }
        false
    }

    pub fn step(&mut self, dt: f32, player_pos: Vec3, heading: f32, speed: f32, camera: &Frustum) {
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
            let next_lane = lane.next.first().copied();
            let here = lane.edge(car.s);
            let ahead_at = car.s + (car.speed * 1.4).max(4.0);
            let upcoming = lane.edge(ahead_at);
            let speed_limit = here.speed.min(upcoming.speed);
            let junction_stop = upcoming
                .junction
                .filter(|junction| {
                    here.junction != Some(*junction)
                        && self.snapshots.iter().any(|other| {
                            other.slot != car.slot && other.junction == Some(*junction)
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
            if car.planned.is_none() && car.changing.is_none() {
                car.planned = choose_turn(&self.lanes[car.lane_idx], car);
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
                );
            }
            let planned = car.planned.as_ref();
            let turn_limit = planned.map_or(f32::INFINITY, |change| {
                (change.path.speed_mps.powi(2) + 5.0 * (change.route.at - car.s).max(0.0)).sqrt()
            });
            let plan_at = planned
                .filter(|change| {
                    exit_has_space(
                        &self.lanes,
                        car,
                        change,
                        player_pos,
                        speed,
                        &self.snapshots,
                        false,
                    )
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
                exit_has_space(
                    &self.lanes,
                    car,
                    change,
                    player_pos,
                    speed,
                    &self.snapshots,
                    true,
                )
            });
            if car.changing.is_some() && !exit_open {
                let stop_gap = (lane_len - car.s - CAR_LENGTH * 0.5).max(0.0) + 1.0;
                if stop_gap < gap {
                    gap = stop_gap;
                    ahead_speed = 0.0;
                }
            }
            let next_open = next_lane.filter(|next| {
                !self.snapshots.iter().any(|other| {
                    other.slot != car.slot
                        && !other.wrecked
                        && !other.committed
                        && other.lane_idx == *next
                        && other.at < 15.0
                })
            });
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
            // güvenli emekleme (1.5 m/s). movement gap-1 ile, s lane_len ile kısıldığından
            // çarpma/taşma yok; şerit değişimleri exit_has_space'te kalır.
            if car.stopped_for > 8.0
                && gap > 20.0
                && !car.changing.as_ref().is_some_and(|change| change.lateral)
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
                    car.s = change.route.end_at;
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
            // Görülmüş = render mesafesi içinde ya da kamerada: 260-500m ölü bölgesi kalkar,
            // birleşen kolların akışı yaşar (6sn kuralı aynen durur).
            let seen = away < DRAW_RANGE.powi(2)
                || camera.intersects_sphere(
                    world_position(pos, player_pos) + Vec3::Y * 0.8,
                    SPAWN_RADIUS,
                );
            car.unseen_for = if seen { 0.0 } else { car.unseen_for + dt };
            car.stopped_for = if car.speed < 0.25 {
                car.stopped_for + dt
            } else {
                0.0
            };
            self.snapshots[index] = car.snapshot(&self.lanes, profile.length);
        }

        let heading_sin = heading.sin();
        let heading_cos = heading.cos();
        self.cars.retain(|car| {
            if car.wreck.is_some() {
                return true;
            }
            let (position, direction) = car.pose(&self.lanes, 0.0);
            let away = horizontal_distance_squared(position, player_pos);
            let hidden = !camera.intersects_sphere(
                world_position(position, player_pos) + Vec3::Y * 0.8,
                SPAWN_RADIUS,
            );
            let lane = car.lane(&self.lanes);
            let remaining = lane.total_len - car.s;
            let no_continuation = lane.next.is_empty() && car.changing.is_none();
            let lateral = car.changing.as_ref().is_some_and(|change| change.lateral);
            // traffic.js: kilitlenme = 8 sn'den uzun duruyor, önü boş (gap > 20) ve yan şerit geçişinde değil
            let deadlock = car.stopped_for > 8.0 && car.last_gap > 20.0 && !lateral;
            let flow = direction.with_y(0.0).normalize_or_zero();
            let reversed = speed > 8.0
                && away > 60.0_f32.powi(2)
                && flow.x * heading_sin + flow.z * heading_cos < ONCOMING_DOT - 0.25;
            !(away > HIDE_RANGE.powi(2)
                // Yoğunluk düşen fazla araçlar yalnız RETIRE_RANGE (300 m) ötesinde kaldırılır (görsel şart yok)
                || (car.slot >= self.count && away > 300.0_f32.powi(2))
                || car.unseen_for > 6.0
                || (deadlock && hidden && away > 12.0_f32.powi(2))
                || (deadlock && car.stopped_for > 20.0 && away > 25.0_f32.powi(2))
                // Çıkmaz şerit sonu: devamı/planı yok, 3 m kaldı, uzakta -> sil
                || (no_continuation && car.planned.is_none() && remaining < 3.0 && away > 70.0_f32.powi(2))
                || (car.stopped_for > 12.0 && away > 160.0_f32.powi(2))
                // Şerit sonunda yan şeride geçemeyip bekleyen araç: görüş dışında ya da 25 m'den uzaksa sil
                || (car.stopped_for > 10.0
                    && no_continuation
                    && remaining < 4.0
                    && (away > 25.0_f32.powi(2) || hidden))
                || (car.stopped_for > 20.0 && away > 60.0_f32.powi(2))
                || reversed)
        });

        self.spawn_delay -= dt;
        if self.spawn_delay <= 0.0 {
            let active = self.cars.iter().filter(|car| car.slot < self.count).count();
            let hungry = (active as f32) < self.count as f32 * 0.75;
            let slot = (0..self.count).find(|&slot| self.cars.iter().all(|car| car.slot != slot));
            let context = SpawnContext {
                position: player_pos,
                heading,
                camera: Some(camera),
                speed,
            };
            let spawned = slot.is_some_and(|slot| self.spawn(slot, &context));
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
        if !self.enabled || self.count == 0 || self.profiles.is_empty() || self.cars.is_empty() {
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
                let (pos, dir, roll) = c.pose_with_roll(&self.lanes, self.accumulator, &sampler);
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

fn choose_turn(lane: &TrafficLane, car: &mut TrafficCar) -> Option<LaneChange> {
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
    let seed = (car.slot as u32 + 3).wrapping_mul(73856093)
        ^ car.spawn.wrapping_mul(19349663)
        ^ (at.floor() as u32).wrapping_mul(83492791);
    let choice = seed as usize % (count * 3);
    let terminal = lane.next.is_empty() && count == turns.len();
    if choice >= count && lane.total_len - at >= 18.0 && !terminal {
        return None;
    }
    let turn = &turns[choice % count];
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

fn choose_lane_change(
    lanes: &[TrafficLane],
    car: &TrafficCar,
    gap: f32,
    ahead_speed: f32,
    player: Vec3,
    player_speed: f32,
    traffic: &[CarSnapshot],
) -> Option<LaneChange> {
    let lane = &lanes[car.lane_idx];
    let blocked = gap <= 11.0 + car.speed * 2.0
        && ahead_speed < (car.speed * 0.82 + 1.0).min(lane.edge(car.s).speed * 0.65);
    let ending = lane.total_len - car.s < 110.0 && lane.next.is_empty();
    if !blocked && !ending {
        return None;
    }

    let start = lane
        .changes
        .partition_point(|route| route.at < car.s - 0.01);
    for &route in &lane.changes[start..] {
        if route.at - car.s > (car.speed * 1.25).max(10.0).min(gap - 1.2) {
            break;
        }
        let end = &lanes[route.end];
        let span = lane_change_span(lane, end, route, car.speed);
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
                && ((change.junction.is_some() && other.junction == change.junction)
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
        if !committed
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
            planned: None,
            changing: None,
            change_cooldown: 0.0,
            wreck: None,
            last_turn_entry: -0.01,
            spawn: 1,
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
            choose_lane_change(&world.lanes, &car, 16.0, 0.0, player, 30.0, &[blocker]).is_none()
        );
        assert!(choose_lane_change(
            &world.lanes,
            &car,
            16.0,
            0.0,
            Vec3::new(4.0, 0.0, 65.0),
            30.0,
            &[]
        )
        .is_none());
        assert!(choose_lane_change(&world.lanes, &car, 16.0, 0.0, player, 30.0, &[]).is_some());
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
            planned: None,
            changing: None,
            change_cooldown: 0.0,
            wreck: None,
            last_turn_entry: -0.01,
            spawn: 1,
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
            planned: None,
            changing: None,
            change_cooldown: 0.0,
            wreck: None,
            last_turn_entry: 89.99,
            spawn: 1,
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
}
