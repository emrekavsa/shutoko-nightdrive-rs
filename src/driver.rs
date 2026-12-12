use glam::{Mat4, Quat, Vec3};
use serde::Deserialize;

pub const MAX_DRIVER_JOINTS: usize = 64;

#[derive(Deserialize)]
struct JsDriverNode {
    parent: i32,
    t: [f32; 3],
    r: [f32; 4],
    s: [f32; 3],
}

#[derive(Deserialize)]
struct JsDriverTrack {
    node: usize,
    path: String, // "translation" | "rotation" | "scale"
    times: Vec<f32>,
    values: Vec<f32>,
}

#[derive(Deserialize)]
struct JsDriverRig {
    nodes: Vec<JsDriverNode>,
    /// Combined joint list across skin 0 and skin 1 (<= 64).
    joint_nodes: Vec<usize>,
    /// Flattened column-major inverse bind matrices (16 floats per joint).
    inv_bind: Vec<f32>,
    steer_lock: f32,
    steer_duration: f32,
    steer_tracks: Vec<JsDriverTrack>,
    shift_up: Vec<JsDriverTrack>,
    shift_down: Vec<JsDriverTrack>,
    shift_timing: [f32; 4],
    #[serde(default)]
    neck_node: Option<usize>,
}

struct DriverNode {
    parent: Option<usize>,
    base_t: Vec3,
    base_r: Quat,
    base_s: Vec3,
    cur_t: Vec3,
    cur_r: Quat,
    cur_s: Vec3,
    world: Mat4,
}

enum TrackKind {
    Translation,
    Rotation,
    Scale,
}

struct DriverTrack {
    node: usize,
    kind: TrackKind,
    times: Vec<f32>,
    values: Vec<f32>,
}

pub struct DriverRig {
    nodes: Vec<DriverNode>,
    joint_nodes: Vec<usize>,
    inv_bind: Vec<Mat4>,
    steer_lock: f32,
    steer_duration: f32,
    steer_tracks: Vec<DriverTrack>,
    shift_tracks: [Vec<DriverTrack>; 2],
    shift_timing: [f32; 4],
    neck_node: Option<usize>,
    neck_g: [f32; 3],
    computed: Vec<bool>,
    pub joint_mats: [[[f32; 4]; 4]; MAX_DRIVER_JOINTS],
    pub loaded: bool,
}

impl DriverRig {
    pub fn empty() -> Self {
        let id = Mat4::IDENTITY.to_cols_array_2d();
        Self {
            nodes: Vec::new(),
            joint_nodes: Vec::new(),
            inv_bind: Vec::new(),
            steer_lock: 360.0,
            steer_duration: 1.0,
            steer_tracks: Vec::new(),
            shift_tracks: [Vec::new(), Vec::new()],
            shift_timing: [0.15, 0.0, 0.15, 0.1],
            neck_node: None,
            neck_g: [0.0; 3],
            computed: Vec::new(),
            joint_mats: [id; MAX_DRIVER_JOINTS],
            loaded: false,
        }
    }

    pub fn load_json(&mut self, json: &str) -> Result<usize, String> {
        let raw: JsDriverRig = serde_json::from_str(json).map_err(|e| e.to_string())?;
        self.nodes = raw
            .nodes
            .into_iter()
            .map(|n| {
                let t = Vec3::from_array(n.t);
                let r = Quat::from_xyzw(n.r[0], n.r[1], n.r[2], n.r[3]).normalize();
                let s = Vec3::from_array(n.s);
                DriverNode {
                    parent: if n.parent >= 0 {
                        Some(n.parent as usize)
                    } else {
                        None
                    },
                    base_t: t,
                    base_r: r,
                    base_s: s,
                    cur_t: t,
                    cur_r: r,
                    cur_s: s,
                    world: Mat4::IDENTITY,
                }
            })
            .collect();

        let jcount = raw.joint_nodes.len().min(MAX_DRIVER_JOINTS);
        self.joint_nodes = raw.joint_nodes[..jcount].to_vec();
        self.inv_bind = (0..jcount)
            .map(|i| {
                let o = i * 16;
                if o + 16 <= raw.inv_bind.len() {
                    Mat4::from_cols_slice(&raw.inv_bind[o..o + 16])
                } else {
                    Mat4::IDENTITY
                }
            })
            .collect();
        self.steer_lock = raw.steer_lock.max(1.0);
        self.steer_duration = raw.steer_duration.max(0.001);
        let node_count = self.nodes.len();
        self.steer_tracks = driver_tracks(raw.steer_tracks, node_count);
        self.shift_tracks = [
            driver_tracks(raw.shift_up, node_count),
            driver_tracks(raw.shift_down, node_count),
        ];
        self.shift_timing = raw.shift_timing;
        self.neck_node = raw.neck_node.filter(|node| *node < node_count);
        self.neck_g = [0.0; 3];
        self.computed.resize(node_count, false);
        self.loaded = true;
        self.evaluate(0.0, None, [0.0; 3], 0.0);
        Ok(jcount)
    }

    pub fn evaluate(
        &mut self,
        steer_deg: f32,
        shift: Option<(usize, f32)>,
        acc_g: [f32; 3],
        dt: f32,
    ) -> &[[[f32; 4]; 4]; MAX_DRIVER_JOINTS] {
        if !self.loaded {
            return &self.joint_mats;
        }
        // Reset to basePose
        for n in &mut self.nodes {
            n.cur_t = n.base_t;
            n.cur_r = n.base_r;
            n.cur_s = n.base_s;
        }
        let phase = (0.5 - steer_deg / (2.0 * self.steer_lock)).clamp(0.0, 1.0);
        for track in &self.steer_tracks {
            // car-model.js animateDriver: KSAnim örnekleyici normalleştirilmiş fazı anahtar SAYISIYLA çarpar
            let last = track.times.len() - 1;
            let frame = phase * track.times.len() as f32;
            let first = (frame as usize).min(last);
            let next = (first + 1).min(last);
            let alpha = if first == last { 0.0 } else { frame - first as f32 };
            track.blend(&mut self.nodes[track.node], first, next, alpha, 1.0);
        }
        if let Some((direction, elapsed)) = shift {
            let [positive, hold, negative, blend_time] = self.shift_timing;
            let phase = if elapsed < positive {
                elapsed / positive
            } else if elapsed < positive + hold {
                1.0
            } else {
                (1.0 - (elapsed - positive - hold) / negative).max(0.0)
            };
            let weight = (elapsed / blend_time).clamp(0.0, 1.0) * (phase * 2.0).min(1.0);
            if weight > 0.0 {
                for track in &self.shift_tracks[direction] {
                    let last = track.times.len() - 1;
                    let frame = phase * track.times.len() as f32;
                    let first = (frame as usize).min(last);
                    let next = (first + 1).min(last);
                    let alpha = if first == last {
                        0.0
                    } else {
                        frame - first as f32
                    };
                    track.blend(&mut self.nodes[track.node], first, next, alpha, weight);
                }
            }
        }
        // car-model.js applyNativeDriverNeck (AC FUN_1400fb9a0): süzülmüş acc_g -> DRIVER:RIG_Nek roll/pitch/yaw
        if let Some(neck) = self.neck_node {
            const MAX_G: f32 = 1.0;
            const FILTER: f32 = 0.15;
            let response = (dt.max(0.0) * 60.0 * FILTER).clamp(0.0, 1.0);
            for i in 0..3 {
                if acc_g[i].is_finite() {
                    self.neck_g[i] += (acc_g[i] - self.neck_g[i]) * response;
                }
            }
            let gx = self.neck_g[0].clamp(-MAX_G, MAX_G) / MAX_G;
            let gy = self.neck_g[1].clamp(-MAX_G, MAX_G) / MAX_G;
            let gz = self.neck_g[2].clamp(-MAX_G, MAX_G) / MAX_G;
            let degrees = std::f32::consts::PI / 180.0;
            let motion = Quat::from_axis_angle(Vec3::Z, -gx * -12.0 * degrees)
                * Quat::from_axis_angle(Vec3::X, -gy * -10.0 * degrees)
                * Quat::from_axis_angle(Vec3::Y, gz * 20.0 * degrees);
            self.nodes[neck].cur_r = (self.nodes[neck].cur_r * motion).normalize();
        }
        // Compute world matrices (nodes are in topological parent-before-child order, with 2 passes safe for any order)
        let count = self.nodes.len();
        self.computed.fill(false);
        for _pass in 0..8 {
            let mut remaining = false;
            for i in 0..count {
                if self.computed[i] {
                    continue;
                }
                let local = Mat4::from_scale_rotation_translation(
                    self.nodes[i].cur_s,
                    self.nodes[i].cur_r,
                    self.nodes[i].cur_t,
                );
                if let Some(p) = self.nodes[i].parent {
                    if !self.computed[p] {
                        remaining = true;
                        continue;
                    }
                    self.nodes[i].world = self.nodes[p].world * local;
                } else {
                    self.nodes[i].world = local;
                }
                self.computed[i] = true;
            }
            if !remaining {
                break;
            }
        }
        for (j, &node_idx) in self.joint_nodes.iter().enumerate() {
            let m = self.nodes[node_idx].world * self.inv_bind[j];
            self.joint_mats[j] = m.to_cols_array_2d();
        }
        &self.joint_mats
    }
}

fn driver_tracks(tracks: Vec<JsDriverTrack>, node_count: usize) -> Vec<DriverTrack> {
    tracks
        .into_iter()
        .filter_map(|track| {
            let (kind, components) = match track.path.as_str() {
                "translation" => (TrackKind::Translation, 3),
                "rotation" => (TrackKind::Rotation, 4),
                "scale" => (TrackKind::Scale, 3),
                _ => return None,
            };
            if track.times.is_empty()
                || track.node >= node_count
                || track.values.len() != components * track.times.len()
            {
                return None;
            }
            Some(DriverTrack {
                node: track.node,
                kind,
                times: track.times,
                values: track.values,
            })
        })
        .collect()
}

impl DriverTrack {
    fn blend(&self, node: &mut DriverNode, first: usize, next: usize, alpha: f32, weight: f32) {
        match self.kind {
            TrackKind::Translation | TrackKind::Scale => {
                let a = Vec3::from_slice(&self.values[first * 3..]);
                let b = Vec3::from_slice(&self.values[next * 3..]);
                let current = match self.kind {
                    TrackKind::Translation => &mut node.cur_t,
                    _ => &mut node.cur_s,
                };
                *current = current.lerp(a.lerp(b, alpha), weight);
            }
            TrackKind::Rotation => {
                let a = Quat::from_slice(&self.values[first * 4..]).normalize();
                let b = Quat::from_slice(&self.values[next * 4..]).normalize();
                node.cur_r = node.cur_r.slerp(a.slerp(b, alpha), weight);
            }
        }
    }
}
