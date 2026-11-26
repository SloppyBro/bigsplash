use std::path::PathBuf;
use std::process::ExitCode;
use wave_interp::census::{self, Census};
use wave_interp::diff;
use wave_interp::exec::Config;
use wave_interp::run::{RunOptions, run_capsule};

const USAGE: &str = "\
wave_interp: CPU reference interpreter for RDNA2 (GFX10.3) wave64 compute programs

usage:
  wave_interp census <code files...> [--approx]
        histogram of opcodes used vs implemented (exit 1 if anything is unsupported)
  wave_interp coverage [--all] [--approx]
        probe every GFX10 opcode of the Mesa tables; lists unsupported ones (--all: every one)
  wave_interp disasm <code file>
  wave_interp run <capsule> [--dispatch SEQ | --from SEQ --to SEQ] [--out DIR] [--trace FILE]
                  [--approx] [--keep-going] [--max-steps N] [--access] [--chain]
        run dispatches on the capsule state; writes DIR/writes.idx (default <capsule>/interp)
        for `capsule first-diff <capsule> --idx DIR/writes.idx --against ...`; per-dispatch
        verdict vs the capture's after events (each dispatch starts from the captured state:
        afters are adopted; --chain adopts none: a pure interpreter chain). DispatchX thread
        counts come from <capsule>/host_bindings.jsonl. --access writes DIR/access.jsonl
        (guest ranges read/written per dispatch, for `capsule who-read`).
  wave_interp diff <capsule> [--dispatch SEQ | --from SEQ --to SEQ] [--against after-events|<writes.idx>]
                  [--words N] [run options]
        run, then explain the first divergent dispatch vs the after events (default) or a GPU
        replay's writes.idx: differing words with interp/reference values and the last
        interpreter store to each (pc, disassembly, group, wave, lane)
  wave_interp regress <capsule...> [--baseline FILE] [--save FILE] [run options]
        verdict table for a capsule set (all dispatches, outputs in <capsule>/interp); with
        --baseline, the dispatches whose verdict got worse (exit 1) or better

code files: ELF (.text is used), hex text (32-bit words), or raw little-endian bytes.
--approx    execute transcendental ops (v_rcp, v_sqrt, v_exp, ...) with correctly rounded
            host math instead of reporting them unsupported (hardware is ~1 ulp).
env: LAYER_INTERP_MAX_STEPS overrides the per-wave instruction limit (default 50000000).
exit codes: 0 ok, 1 unsupported/differences/dispatch failure, 2 usage or I/O error";

struct Args {
    pos: Vec<String>,
    opts: Vec<(String, Option<String>)>,
}

const VALUED: [&str; 10] = ["--dispatch", "--from", "--to", "--out", "--trace", "--max-steps", "--against", "--words", "--baseline", "--save"];

fn parse(v: Vec<String>) -> Result<Args, String> {
    let mut a = Args { pos: vec![], opts: vec![] };
    let mut it = v.into_iter();
    while let Some(x) = it.next() {
        if VALUED.contains(&x.as_str()) {
            let val = it.next().ok_or_else(|| format!("{x} needs a value"))?;
            a.opts.push((x, Some(val)));
        } else if x.starts_with("--") {
            a.opts.push((x, None));
        } else {
            a.pos.push(x);
        }
    }
    Ok(a)
}

impl Args {
    fn flag(&self, n: &str) -> bool {
        self.opts.iter().any(|(k, _)| k == n)
    }
    fn opt(&self, n: &str) -> Option<&str> {
        self.opts.iter().find(|(k, _)| k == n).and_then(|(_, v)| v.as_deref())
    }
    fn num(&self, n: &str) -> Result<Option<u64>, String> {
        self.opt(n).map(|s| s.parse::<u64>().map_err(|_| format!("{n}: bad number '{s}'"))).transpose()
    }
}

fn config(a: &Args) -> Result<Config, String> {
    let mut c = Config { approx_transcendentals: a.flag("--approx"), ..Config::default() };
    if let Ok(s) = std::env::var("LAYER_INTERP_MAX_STEPS") {
        c.max_steps = s.parse().map_err(|_| format!("LAYER_INTERP_MAX_STEPS: bad number '{s}'"))?;
    }
    if let Some(n) = a.num("--max-steps")? {
        c.max_steps = n;
    }
    Ok(c)
}

fn run_opts(a: &Args, dir: &std::path::Path, cfg: Config) -> Result<RunOptions, String> {
    Ok(RunOptions {
        from: a.num("--from")?,
        to: a.num("--to")?,
        only: a.num("--dispatch")?,
        trace: a.opt("--trace").map(PathBuf::from),
        out: a.opt("--out").map(PathBuf::from).unwrap_or_else(|| dir.join("interp")),
        cfg,
        keep_going: a.flag("--keep-going"),
        access: a.flag("--access"),
        chain: a.flag("--chain"),
        ..Default::default()
    })
}

fn real_main() -> Result<u8, String> {
    let mut v: Vec<String> = std::env::args().skip(1).collect();
    if v.is_empty() || v[0] == "--help" || v[0] == "-h" {
        println!("{USAGE}");
        return Ok(if v.is_empty() { 2 } else { 0 });
    }
    let cmd = v.remove(0);
    let a = parse(v)?;
    let cfg = config(&a)?;
    match cmd.as_str() {
        "census" => {
            if a.pos.is_empty() {
                return Err("census needs code files".into());
            }
            let mut c = Census::default();
            for f in &a.pos {
                let w = census::load_code(std::path::Path::new(f))?;
                c.add_code(f, &w, &cfg);
            }
            print!("{}", c.report());
            Ok(if c.all_implemented() { 0 } else { 1 })
        }
        "coverage" => {
            let cov = census::coverage(&cfg);
            print!("{}", census::coverage_report(&cov, a.flag("--all")));
            Ok(0)
        }
        "disasm" => {
            let f = a.pos.first().ok_or("disasm needs a code file")?;
            let w = census::load_code(std::path::Path::new(f))?;
            for (pc, t) in census::listing(&w) {
                println!("{pc:06x}: {t}");
            }
            Ok(0)
        }
        "run" => {
            let dir = PathBuf::from(a.pos.first().ok_or("run needs a capsule directory")?);
            let o = run_opts(&a, &dir, cfg)?;
            let (res, _) = run_capsule(&dir, &o)?;
            let bad = res.iter().any(|r| matches!(r.verdict(), "DIFF" | "FAILED"));
            let mut t = String::new();
            diff::verdict_table(&mut t, &res);
            print!("{t}");
            println!("{} dispatch(es); writes index: {}", res.len(), o.out.join("writes.idx").display());
            Ok(if bad { 1 } else { 0 })
        }
        "diff" => {
            let dir = PathBuf::from(a.pos.first().ok_or("diff needs a capsule directory")?);
            let run = run_opts(&a, &dir, cfg)?;
            let against = match a.opt("--against") {
                None | Some("after-events") => diff::Against::AfterEvents,
                Some(p) => diff::Against::Idx(PathBuf::from(p)),
            };
            let words = a.num("--words")?.unwrap_or(16) as usize;
            let (rep, differs) = diff::interp_diff(&dir, &diff::DiffOptions { run, against, words })?;
            print!("{rep}");
            Ok(if differs { 1 } else { 0 })
        }
        "regress" => {
            if a.pos.is_empty() {
                return Err("regress needs capsule directories".into());
            }
            let run = run_opts(&a, std::path::Path::new("."), cfg)?;
            let o = diff::RegressOptions {
                capsules: a.pos.iter().map(PathBuf::from).collect(),
                run,
                baseline: a.opt("--baseline").map(PathBuf::from),
                save: a.opt("--save").map(PathBuf::from),
            };
            let (rep, bad) = diff::regress(&o)?;
            print!("{rep}");
            Ok(if bad { 1 } else { 0 })
        }
        _ => Err(format!("unknown command '{cmd}'\n{USAGE}")),
    }
}

fn main() -> ExitCode {
    match real_main() {
        Ok(c) => ExitCode::from(c),
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(2)
        }
    }
}
