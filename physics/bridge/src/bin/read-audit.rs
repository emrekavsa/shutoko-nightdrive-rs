// SPDX-License-Identifier: GPL-3.0-or-later
use shutoko_physics_bridge::{drive_car_pack_apply, drive_car_pack_buffer};
use shutoko_physics_bridge::driving::*;
use rustyac_content::vfs;
use rustyac_physics::data::ini::{IniReader,take_read_audit};
use std::{path::Path, fs};
fn main() {
    let mut args = std::env::args().skip(1);
    if let Some(pack_path) = args.next() {
        let bytes = fs::read(&pack_path).unwrap_or_else(|e| panic!("{pack_path}: {e}"));
        let ptr = drive_car_pack_buffer(bytes.len());
        assert!(!ptr.is_null(), "could not allocate car pack buffer");
        unsafe { std::slice::from_raw_parts_mut(ptr, bytes.len()).copy_from_slice(&bytes); }
        assert_eq!(drive_car_pack_apply(bytes.len()), 0, "invalid car pack: {pack_path}");
    }
    let compound_count = args.next().and_then(|n| n.parse::<i32>().ok()).unwrap_or(2).clamp(1, 16);
    vfs::set_log(true);
    drive_road_begin();
    for z in (-200..=2500).step_by(4) {drive_road_point(0.0,0.0,z as f32);}
    drive_road_end(); assert_eq!(drive_init(0.0),0);
    for compound in 0..compound_count {
        drive_config(1,1,1,compound,0.72,1.0,0.6,1);
        for step in 0..5000 {drive_step(if step<3500 {1}else{2},0);}
        for step in 0..400 {drive_step(if step%160<80 {5}else{9},0);}
        assert_eq!(drive_init(0.0),0);
    }
    let queries=take_read_audit();
    let paths=vfs::take_log();vfs::set_log(false);
    for (name,value,unit) in drive_setup_items() {println!("SETUP\t{name}\t{value}\t{unit}");}
    for (path,found) in paths {println!("PATH\t{}\t{}",path.display(),found);}
    for (path,section,key) in queries {println!("GET\t{}\t{}\t{}",path.display(),section,key);}
    for (file,dir) in vfs::read_dir(Path::new("/car/data")).unwrap() {
        if dir || !file.ends_with(".ini") {continue}
        let path=Path::new("/car/data").join(file);
        let ini=IniReader::load(&path).unwrap();
        for section in ini.sections() {for key in ini.keys(section) {
            println!("KEY\t{}\t{}\t{}",path.display(),section,key);
        }}
    }
}
