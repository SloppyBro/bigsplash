//! `capsule` command-line tool. Exit codes: 0 = ok / no differences, 1 = differences or
//! verification problems found, 2 = usage or I/O error.

use capsule::tools::{self, Against};
use capsule::{Result, err, parse_u64, synth};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "usage:
  capsule ls <dir>
  capsule verify <dir>
  capsule shrink <dir> <out> --keep-pages <file>
  capsule diff <a> <b> [--at <seq>]
  capsule coherence <dir> [--at <seq>]          GPU copy vs guest memory (bug class 3)
  capsule aliases <dir> [--at <seq>]
  capsule write-index <dir> [--out <file>]       frame-wide writes from after events (default <dir>/captured.idx)
  capsule who-wrote <dir> <guest address>[+len] [--idx <writes.idx>]
  capsule indirect <dir> [--seq S]                indirect args: card vs title vs every host copy holding them
  capsule who-read <dir> <guest address>[+len] [--access <access.jsonl>]   (default <dir>/interp/access.jsonl)
  capsule first-diff <dir> --against <other writes.idx | after-events> [--idx <writes.idx>]
  capsule blob <dir> <hash> <out file>          decompress one blob (e.g. a pipeline's console code)
  capsule synth <out> [--dxc <dxc.exe> | --no-dxil]

writes.idx defaults to <dir>/writes.idx, else <dir>/captured.idx (who-wrote across the captured frame). Numbers may be decimal or 0x-hex.";

struct Args {
    pos: Vec<String>,
    opts: Vec<(String, Option<String>)>,
}

const FLAGS: &[&str] = &["--no-dxil"];

fn parse(args: &[String]) -> Result<Args> {
    let mut a = Args { pos: vec![], opts: vec![] };
    let mut i = 0;
    while i < args.len() {
        let s = &args[i];
        if s.starts_with("--") {
            if FLAGS.contains(&s.as_str()) {
                a.opts.push((s.clone(), None));
            } else {
                let v = args.get(i + 1).ok_or_else(|| err!("{s} needs a value"))?;
                a.opts.push((s.clone(), Some(v.clone())));
                i += 1;
            }
        } else {
            a.pos.push(s.clone());
        }
        i += 1;
    }
    Ok(a)
}

impl Args {
    fn opt(&self, name: &str) -> Option<&str> {
        self.opts.iter().rev().find(|(n, _)| n == name).and_then(|(_, v)| v.as_deref())
    }
    fn flag(&self, name: &str) -> bool {
        self.opts.iter().any(|(n, _)| n == name)
    }
    fn at(&self) -> Result<Option<u64>> {
        self.opt("--at").map(parse_u64).transpose()
    }
    fn need(&self, n: usize) -> Result<()> {
        if self.pos.len() < n { Err(err!("missing arguments\n{USAGE}")) } else { Ok(()) }
    }
    fn path(&self, i: usize) -> PathBuf {
        PathBuf::from(&self.pos[i])
    }
}

fn run(cmd: &str, a: &Args) -> Result<tools::Outcome> {
    let idx = |dir: &Path| {
        a.opt("--idx").map(PathBuf::from).unwrap_or_else(|| {
            let w = tools::default_idx(dir);
            let c = tools::default_captured_idx(dir);
            if !w.exists() && c.exists() { c } else { w }
        })
    };
    match cmd {
        "ls" => {
            a.need(1)?;
            tools::ls(&a.path(0))
        }
        "verify" => {
            a.need(1)?;
            tools::verify(&a.path(0))
        }
        "shrink" => {
            a.need(2)?;
            let f = a.opt("--keep-pages").ok_or_else(|| err!("shrink needs --keep-pages <file>"))?;
            let pages = tools::parse_pages(&std::fs::read_to_string(f)?)?;
            tools::shrink(&a.path(0), &a.path(1), &pages)
        }
        "diff" => {
            a.need(2)?;
            tools::diff(&a.path(0), &a.path(1), a.at()?)
        }
        "coherence" => {
            a.need(1)?;
            tools::coherence(&a.path(0), a.at()?)
        }
        "aliases" => {
            a.need(1)?;
            tools::aliases(&a.path(0), a.at()?)
        }
        "write-index" => {
            a.need(1)?;
            let out = a.opt("--out").map(PathBuf::from).unwrap_or_else(|| tools::default_captured_idx(&a.path(0)));
            tools::write_index(&a.path(0), &out)
        }
        "who-wrote" => {
            a.need(2)?;
            let (va, len) = tools::parse_addr(&a.pos[1])?;
            tools::who_wrote(&a.path(0), &idx(&a.path(0)), va, len)
        }
        "indirect" => {
            a.need(1)?;
            tools::indirect(&a.path(0), a.opt("--seq").map(parse_u64).transpose()?)
        }
        "who-read" => {
            a.need(2)?;
            let (va, len) = tools::parse_addr(&a.pos[1])?;
            let acc = a.opt("--access").map(PathBuf::from).unwrap_or_else(|| tools::default_access(&a.path(0)));
            tools::who_read(&acc, va, len)
        }
        "first-diff" => {
            a.need(1)?;
            let ag = a.opt("--against").ok_or_else(|| err!("first-diff needs --against"))?;
            let against = if ag == "after-events" { Against::AfterEvents } else { Against::Idx(PathBuf::from(ag)) };
            tools::first_diff(&a.path(0), &idx(&a.path(0)), &against)
        }
        "blob" => {
            a.need(3)?;
            let cap = capsule::reader::Capsule::open(&a.path(0))?;
            let b = cap.store.get(&a.pos[1])?;
            std::fs::write(a.path(2), &b).map_err(|e| err!("{}: {e}", a.path(2).display()))?;
            let mut o = tools::Outcome::default();
            o.text = format!("wrote {} bytes to {}
", b.len(), a.path(2).display());
            Ok(o)
        }
        "synth" => {
            a.need(1)?;
            let out = a.path(0);
            let mut opts = synth::SynthOptions::default();
            let mut note = "no DXIL (pass --dxc or set LAYER_DXC)".to_string();
            if !a.flag("--no-dxil") {
                let dxc = a.opt("--dxc").map(PathBuf::from).or_else(synth::find_dxc);
                if let Some(dxc) = dxc {
                    let work = std::env::temp_dir().join(format!("capsule_synth_hlsl_{}", std::process::id()));
                    opts = synth::compile_hlsl(&dxc, &work)?;
                    let _ = std::fs::remove_dir_all(&work);
                    note = format!("DXIL compiled with {}", dxc.display());
                }
            }
            let info = synth::write(&out, &opts)?;
            let mut o = tools::Outcome::default();
            o.text = format!("wrote {} ({note})\n", out.display());
            for (name, hash, seq) in info.dispatches {
                o.text.push_str(&format!("  dispatch seq={seq} {name} pipeline={hash}\n"));
            }
            Ok(o)
        }
        _ => Err(err!("unknown command '{cmd}'\n{USAGE}")),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first() else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    if cmd == "-h" || cmd == "--help" || cmd == "help" {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    match parse(&args[1..]).and_then(|a| run(cmd, &a)) {
        Ok(o) => {
            print!("{}", o.text);
            if o.differs { ExitCode::from(1) } else { ExitCode::SUCCESS }
        }
        Err(e) => {
            eprintln!("capsule {cmd}: {e}");
            ExitCode::from(2)
        }
    }
}
