use shutoko_physics_bridge::*;
fn main(){initialize().unwrap();for step in 0..10000{bridge_step(if step<667{0.0}else{0.5},0.0,if (4000..5000).contains(&step){0.02}else{0.0},0.0);}println!("frame={:?}",frame());println!("hash={:08x}{:08x}",bridge_hash_hi(),bridge_hash_lo());}
