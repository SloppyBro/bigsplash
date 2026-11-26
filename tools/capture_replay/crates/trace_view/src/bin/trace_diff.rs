//! `trace_diff <a.trace> <b.trace>`: report the first difference between two traces.
//! Exit code 0 = identical, 1 = different, 2 = error.

use std::path::Path;
use std::process::ExitCode;

use trace_view::{DiffKind, Side, Trace, first_difference, listing_text, program_differs};

const USAGE: &str = "usage: trace_diff <a.trace> <b.trace>\n\
  Prints the first (group, wave, pc, visit, lane, register) where the traces differ.\n\
  Exit code: 0 identical, 1 different, 2 error.";

fn load(p: &str) -> Result<Trace, String> {
    wave_interp::trace::read(Path::new(p)).map_err(|e| format!("{p}: {e}"))
}

/// Ok(true) = identical (or help printed), Ok(false) = different.
fn run(args: &[String]) -> Result<bool, String> {
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("{USAGE}");
        return Ok(true);
    }
    if let Some(bad) = args.iter().find(|a| a.starts_with('-') && a.len() > 1) {
        return Err(format!("unknown option {bad}\n{USAGE}"));
    }
    let [pa, pb] = args else {
        return Err(USAGE.to_string());
    };
    let a = load(pa)?;
    let b = load(pb)?;
    if program_differs(&a, &b) {
        println!("warning: the traces come from different program code ({} vs {}); comparing anyway", a.0.name, b.0.name);
    }
    let Some(d) = first_difference(&a, &b) else {
        println!("identical: {} records ({} vs {})", a.1.len(), pa, pb);
        return Ok(true);
    };
    let g = d.group;
    println!("first difference: {}", d.kind.describe());
    if d.kind != DiffKind::ProgramCode {
        println!("  group     ({},{},{}) wave {}, step {} of the wave", g[0], g[1], g[2], d.wave, d.step);
        let idx = |i: Option<usize>| i.map_or("-".to_string(), |i| format!("#{i}"));
        println!("  record    A {} / B {}", idx(d.index_a), idx(d.index_b));
    }
    let header = if matches!(d.kind, DiffKind::EarlyEnd { ended: Side::A }) { &b.0 } else { &a.0 };
    println!("  pc        0x{:04x}: {}", d.pc, listing_text(header, d.pc).unwrap_or("(not in listing)"));
    if d.kind == DiffKind::ControlFlow {
        let pb = d.value_b.unwrap_or(0) as u32;
        println!("  B pc      0x{:04x}: {}", pb, listing_text(&b.0, pb).unwrap_or("(not in listing)"));
    }
    println!("  visit     {}", d.visit);
    println!("  lane      {}", d.lane.map_or("n/a".to_string(), |l| l.to_string()));
    println!("  register  {}", d.register.as_deref().unwrap_or("n/a"));
    println!("  value A   {}", d.format_value(d.value_a));
    println!("  value B   {}", d.format_value(d.value_b));
    Ok(false)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("trace_diff: {e}");
            ExitCode::from(2)
        }
    }
}
