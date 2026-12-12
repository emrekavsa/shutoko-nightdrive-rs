//! web/vendor/src/acoustics.js portu: SFXSpace kutularından akustik ortam ve yansıma (reverb) profili.
//! JS ile aynı f64 işlem sırası; `tests/acoustics.rs` JS çıktısıyla karşılaştırır.
use serde::Deserialize;

#[derive(Deserialize, Clone, Debug)]
pub struct Zone {
    pub name: String,
    pub center: [f64; 3],
    #[serde(rename = "halfSize")]
    pub half_size: [f64; 3],
    #[serde(rename = "inverseRotation")]
    pub inverse_rotation: [f64; 9],
}

#[derive(Deserialize)]
struct ZoneFile {
    zones: Option<Vec<Zone>>,
}

pub fn parse_zones(json: &str) -> Vec<Zone> {
    serde_json::from_str::<ZoneFile>(json).ok().and_then(|f| f.zones).unwrap_or_default()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind { Overpass, Tunnel, Parking }

#[derive(Clone, Copy, Debug)]
pub struct Profile {
    pub kind: Kind,
    pub width: f64,
    pub length: f64,
    pub height: f64,
    /// REVERB_KEYS sırası: DecayTime, EarlyDelay, LateDelay, HFReference, HFDecayRatio, Diffusion, Density,
    /// LowShelfFrequency, LowShelfGain, HighCut, EarlyLateMix, WetLevel.
    pub reverb: [f64; 12],
}

/// JS `Math.min(a, b)` yalnız NaN yoksa Rust `f64::min` ile aynıdır; girdiler sonlu.
pub fn environment(zones: &[Zone], p: [f64; 3]) -> (f64, Option<usize>) {
    let (mut amount, mut selected) = (0.0f64, None);
    for (idx, z) in zones.iter().enumerate() {
        let d = [p[0] - z.center[0], p[1] - z.center[1], p[2] - z.center[2]];
        let r = &z.inverse_rotation;
        let mut depth = f64::INFINITY;
        for i in 0..3 {
            let local = r[i * 3] * d[0] + r[i * 3 + 1] * d[1] + r[i * 3 + 2] * d[2];
            depth = depth.min(z.half_size[i] - local.abs());
        }
        let fade = 2.0f64.min(z.half_size[0]).min(z.half_size[1]).min(z.half_size[2]);
        let weight = 0.0f64.max(1.0f64.min(depth / 0.01f64.max(fade)));
        if weight > amount {
            amount = weight;
            selected = Some(idx);
        }
    }
    (amount, selected)
}

pub fn profile(z: &Zone) -> Profile {
    let dims = [2.0 * z.half_size[0], 2.0 * z.half_size[1], 2.0 * z.half_size[2]];
    let r = &z.inverse_rotation;
    let mut vertical = 0usize;
    for i in 1..3 {
        if r[i * 3 + 1].abs() > r[vertical * 3 + 1].abs() {
            vertical = i;
        }
    }
    let mut horizontal: Vec<f64> = (0..3).filter(|i| *i != vertical).map(|i| dims[i]).collect();
    horizontal.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let width = 3.0f64.max(horizontal[0]);
    let length = width.max(horizontal[1]);
    let height = 2.0f64.max(dims[vertical]);
    let kind = if width >= 28.0 {
        Kind::Parking
    } else if length >= 60.0 && length / width >= 3.0 {
        Kind::Tunnel
    } else {
        Kind::Overpass
    };
    let decay = match kind {
        Kind::Tunnel => 2100.0f64.min(700.0 + length * 3.0),
        Kind::Parking => 1100.0,
        Kind::Overpass => 550.0,
    };
    let reverb = [
        decay,
        35.0f64.min(3.0f64.max(width / 343.0 * 1000.0)),
        55.0f64.min(8.0f64.max((width + height) / 343.0 * 1000.0)),
        5000.0,
        if kind == Kind::Tunnel { 60.0 } else { 45.0 },
        if kind == Kind::Overpass { 65.0 } else { 90.0 },
        if kind == Kind::Overpass { 55.0 } else { 90.0 },
        250.0,
        0.0,
        if kind == Kind::Tunnel { 6500.0 } else { 8500.0 },
        if kind == Kind::Tunnel { 65.0 } else { 45.0 },
        if kind == Kind::Overpass { -14.0 } else { -10.0 },
    ];
    Profile { kind, width, length, height, reverb }
}

/// JS'e düz dizi: [amount, zoneIndex(-1), kind(-1/0 overpass/1 tunnel/2 parking), width, length, height, ...12 reverb].
pub fn environment_flat(zones: &[Zone], p: [f64; 3]) -> [f64; 18] {
    let (amount, sel) = environment(zones, p);
    let mut out = [0.0; 18];
    out[0] = amount;
    match sel {
        None => { out[1] = -1.0; out[2] = -1.0; }
        Some(i) => {
            let pr = profile(&zones[i]);
            out[1] = i as f64;
            out[2] = match pr.kind { Kind::Overpass => 0.0, Kind::Tunnel => 1.0, Kind::Parking => 2.0 };
            out[3] = pr.width; out[4] = pr.length; out[5] = pr.height;
            out[6..18].copy_from_slice(&pr.reverb);
        }
    }
    out
}
