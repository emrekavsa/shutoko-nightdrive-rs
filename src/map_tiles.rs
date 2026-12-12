//! web/vendor/src/map-tile-data.js + map-tile-index.js portu: SRP karo kapsayıcısı ayrıştırma ve karo uzamsal indeksi.
use serde::Deserialize;

#[derive(Deserialize, Clone, Debug)]
pub struct GroupHeader {
    #[serde(default)] pub material: u32,
    #[serde(default)] pub category: u32,
    pub vertices: u32,
    pub indices: u32,
    #[serde(default, rename = "vertexOffset")] pub vertex_offset: Option<u64>,
    #[serde(default, rename = "indexOffset")] pub index_offset: Option<u64>,
    #[serde(default, rename = "vertexBytes")] pub vertex_bytes: Option<u64>,
    #[serde(default, rename = "indexBytes")] pub index_bytes: Option<u64>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct TileHeader {
    pub kind: String,
    #[serde(default)] pub encoding: Option<String>,
    #[serde(default, rename = "sharedPositions")] pub shared_positions: bool,
    pub groups: Vec<GroupHeader>,
}

pub fn parse_map_tile(bytes: &[u8]) -> Result<(TileHeader, &[u8]), String> {
    const BAD: &str = "Geçersiz Shutoko parçası";
    if bytes.len() < 8 { return Err(BAD.into()); }
    let magic = u32::from_le_bytes(bytes[0..4].try_into().unwrap());
    let end = 8 + u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
    if magic != 0x31504d53 || end > bytes.len() || end % 4 != 0 { return Err(BAD.into()); }
    let header: TileHeader = serde_json::from_slice(&bytes[8..end]).map_err(|e| format!("{BAD}: {e}"))?;
    Ok((header, &bytes[end..]))
}

pub fn tile_stride(kind: &str) -> usize {
    if kind == "render" { 48 } else { 12 }
}

pub fn tile_block<'a>(data: &'a [u8], header: &TileHeader, group: &GroupHeader, index: bool) -> Result<&'a [u8], String> {
    let offset = if index { group.index_offset } else { group.vertex_offset };
    let size = if header.encoding.as_deref() == Some("meshopt") {
        if index { group.index_bytes } else { group.vertex_bytes }
    } else if index {
        Some(group.indices as u64 * 4)
    } else {
        Some(group.vertices as u64 * (tile_stride(&header.kind) - if header.shared_positions { 8 } else { 0 }) as u64)
    };
    match (offset, size) {
        (Some(o), Some(s)) if (o + s) as usize <= data.len() => Ok(&data[o as usize..(o + s) as usize]),
        _ => Err("Eksik Shutoko geometri verisi".into()),
    }
}

/// Ortak konum tablosundan tam verteks bloğunu kurar (JS restoreTilePositions).
pub fn restore_tile_positions(output: &mut [u8], packed: &[u8], dictionary: &[u8], stride: usize) -> Result<(), String> {
    let width = stride / 4;
    if packed.len() % 4 != 0 || packed.len() / 4 % (width - 2) != 0 || output.len() / 4 / width != packed.len() / 4 / (width - 2) {
        return Err("Geçersiz Shutoko konum verisi".into());
    }
    let word = |b: &[u8], i: usize| u32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap());
    let (mut i, mut j) = (0usize, 0usize);
    let from_len = packed.len() / 4;
    let pos_len = dictionary.len() / 4;
    while i < from_len {
        let offset = word(packed, i) as usize * 3;
        i += 1;
        if offset + 2 >= pos_len { return Err("Eksik Shutoko konumu".into()); }
        for k in 0..3 { output[j * 4..j * 4 + 4].copy_from_slice(&dictionary[(offset + k) * 4..(offset + k) * 4 + 4]); j += 1; }
        for _ in 3..width { output[j * 4..j * 4 + 4].copy_from_slice(&packed[i * 4..i * 4 + 4]); j += 1; i += 1; }
    }
    Ok(())
}

#[derive(Clone)]
pub struct TileRef { pub bounds: [f64; 6] }

fn distance_to_bounds(p: (f64, f64), b: &[f64; 6]) -> f64 {
    let dx = (b[0] - p.0).max(0.0).max(p.0 - b[3]);
    let dz = (b[2] - p.1).max(0.0).max(p.1 - b[5]);
    dx.hypot(dz)
}

enum Node {
    Leaf { bounds: [f64; 6], entries: Vec<usize> },
    Branch { bounds: [f64; 6], left: Box<Node>, right: Box<Node> },
}

/// Gerçek kaynak sınırlarını indeksler (JS buildTileIndex): uzun köprü parçaları ızgara kısayoluyla kaçmaz.
pub struct TileIndex { root: Option<Node>, tiles: Vec<TileRef> }

impl TileIndex {
    pub fn new(tiles: Vec<TileRef>) -> Self {
        let entries: Vec<usize> = (0..tiles.len()).collect();
        let root = Self::node(&tiles, entries);
        Self { root, tiles }
    }

    fn node(tiles: &[TileRef], mut entries: Vec<usize>) -> Option<Node> {
        if entries.is_empty() { return None; }
        let mut bounds = [f64::INFINITY, 0.0, f64::INFINITY, f64::NEG_INFINITY, 0.0, f64::NEG_INFINITY];
        for &e in &entries {
            let b = &tiles[e].bounds;
            bounds[0] = bounds[0].min(b[0]); bounds[2] = bounds[2].min(b[2]);
            bounds[3] = bounds[3].max(b[3]); bounds[5] = bounds[5].max(b[5]);
        }
        if entries.len() <= 8 { return Some(Node::Leaf { bounds, entries }); }
        let axis = if bounds[3] - bounds[0] >= bounds[5] - bounds[2] { 0 } else { 2 };
        // JS Array.prototype.sort kararlıdır; Rust sort_by de kararlı.
        entries.sort_by(|&a, &b| {
            let ka = tiles[a].bounds[axis] + tiles[a].bounds[axis + 3];
            let kb = tiles[b].bounds[axis] + tiles[b].bounds[axis + 3];
            ka.partial_cmp(&kb).unwrap_or(std::cmp::Ordering::Equal)
        });
        let mid = entries.len() >> 1;
        let right = entries.split_off(mid);
        Some(Node::Branch {
            bounds,
            left: Box::new(Self::node(tiles, entries)?),
            right: Box::new(Self::node(tiles, right)?),
        })
    }

    /// Mesafeye, eşitse özgün sıraya göre sıralı karo indeksleri (JS nearbyTiles).
    pub fn nearby(&self, x: f64, z: f64, radius: f64) -> Vec<usize> {
        let mut found: Vec<(f64, usize)> = Vec::new();
        fn visit(n: &Node, tiles: &[TileRef], p: (f64, f64), radius: f64, out: &mut Vec<(f64, usize)>) {
            match n {
                Node::Leaf { bounds, entries } => {
                    if distance_to_bounds(p, bounds) >= radius { return; }
                    for &e in entries {
                        let d = distance_to_bounds(p, &tiles[e].bounds);
                        if d < radius { out.push((d, e)); }
                    }
                }
                Node::Branch { bounds, left, right } => {
                    if distance_to_bounds(p, bounds) >= radius { return; }
                    visit(left, tiles, p, radius, out);
                    visit(right, tiles, p, radius, out);
                }
            }
        }
        if let Some(root) = &self.root { visit(root, &self.tiles, (x, z), radius, &mut found); }
        found.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap().then(a.1.cmp(&b.1)));
        found.into_iter().map(|(_, e)| e).collect()
    }
}
