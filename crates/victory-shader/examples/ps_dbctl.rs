//! Lists every pixel program of a directory of containers (`*.cdxil`) with its
//! `DB_SHADER_CONTROL` and whether it writes memory (stores or atomics to
//! buffers, images or addresses; not LDS, not scratch).
//!
//! `cargo run -p victory-shader --example ps_dbctl -- <dir>` prints one
//! tab-separated line per pixel program: file, control (hex), z_order,
//! kill, z_export, exec_on_hier_fail, exec_on_noop, depth_before_shader,
//! memory writes.

use victory_shader::native::{HwStage, StageIo, native_programs};
use victory_shader::{Container, FourCC};

fn main() {
    let dir = std::env::args().nth(1).expect("directory of .cdxil containers");
    let mut names: Vec<_> = std::fs::read_dir(&dir)
        .expect("directory")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "cdxil"))
        .collect();
    names.sort();
    println!("file\tctl\tz_order\tkill\tz_export\thier_fail\tnoop\tdepth_before\tmem_writes");
    for path in names {
        let Ok(bytes) = std::fs::read(&path) else { continue };
        let Ok(container) = Container::parse(&bytes) else { continue };
        let Some(dxil) = container.part(FourCC::DXIL).or(container.part(FourCC::ACCC)) else {
            continue;
        };
        let Ok(programs) = native_programs(dxil.data) else { continue };
        for p in programs {
            if p.stage != HwStage::Ps {
                continue;
            }
            let StageIo::Ps { db_shader_control: c, .. } = p.io else { continue };
            let writes = match victory_shader::spill::build(&p) {
                Ok(program) => program
                    .blocks
                    .iter()
                    .flat_map(|b| &b.insts)
                    .filter(|i| {
                        let n = i.name();
                        !n.starts_with("ds_")
                            && !n.starts_with("scratch_")
                            && (n.contains("store") || n.contains("atomic"))
                    })
                    .count() as i64,
                Err(_) => -1,
            };
            println!(
                "{}\t{c:#x}\t{}\t{}\t{}\t{}\t{}\t{}\t{writes}",
                path.file_name().unwrap().to_string_lossy(),
                (c >> 4) & 3,
                (c >> 6) & 1,
                c & 1,
                (c >> 9) & 1,
                (c >> 10) & 1,
                (c >> 12) & 1,
            );
        }
    }
}
