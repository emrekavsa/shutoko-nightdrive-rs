//! Harita karo indeksi Rust portu ↔ JS referansı (tests/gen_map_index_fixture.mjs).
#[path = "../src/map_tiles.rs"]
mod map_tiles;
use map_tiles::*;
use serde_json::Value;

#[test]
fn tile_index_matches_reference_js() {
    let fx: Value = serde_json::from_str(include_str!("fixtures/map_index.json")).unwrap();
    let f = |v: &Value| v.as_f64().unwrap();
    let tiles: Vec<TileRef> = fx["bounds"].as_array().unwrap().iter()
        .map(|b| TileRef { bounds: std::array::from_fn(|i| f(&b[i])) }).collect();
    let index = TileIndex::new(tiles);
    let (mut nonempty, mut total) = (0, 0);
    for (n, c) in fx["cases"].as_array().unwrap().iter().enumerate() {
        let got = index.nearby(f(&c["x"]), f(&c["z"]), f(&c["radius"]));
        let want: Vec<usize> = c["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as usize).collect();
        assert_eq!(got, want, "case {n} radius {}", c["radius"]);
        if !want.is_empty() { nonempty += 1; }
        total += want.len();
    }
    assert!(nonempty > 100, "yeterli dolu örnek yok: {nonempty}");
    println!("dolu {nonempty}/400, toplam {total} karo");
}
