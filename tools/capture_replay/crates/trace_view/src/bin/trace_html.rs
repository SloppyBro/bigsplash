//! `trace_html <trace> [<other.trace>] -o view.html [--max-records N]`: write a self-contained
//! HTML viewer for one trace, or for two traces with their first difference highlighted.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use trace_view::{DEFAULT_MAX_RECORDS, HtmlOptions, render_html};

const USAGE: &str = "usage: trace_html <trace> [<other.trace>] -o <view.html> [--max-records N]\n\
  Writes one self-contained HTML file (no external resources).\n\
  --max-records N   embed at most N records per trace (default 200000)";

struct Args {
    traces: Vec<PathBuf>,
    out: PathBuf,
    max_records: usize,
}

fn parse_args(args: &[String]) -> Result<Option<Args>, String> {
    let mut traces = Vec::new();
    let mut out = None;
    let mut max_records = DEFAULT_MAX_RECORDS;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-h" | "--help" => return Ok(None),
            "-o" | "--output" => {
                out = Some(PathBuf::from(it.next().ok_or(format!("{a} needs a value"))?));
            }
            "--max-records" => {
                let v = it.next().ok_or(format!("{a} needs a value"))?;
                max_records = v.parse().map_err(|_| format!("bad --max-records value {v:?}"))?;
                if max_records == 0 {
                    return Err("--max-records must be at least 1".into());
                }
            }
            s if s.starts_with('-') && s.len() > 1 => return Err(format!("unknown option {s}\n{USAGE}")),
            s => traces.push(PathBuf::from(s)),
        }
    }
    if traces.is_empty() || traces.len() > 2 {
        return Err(format!("expected one or two trace files\n{USAGE}"));
    }
    let out = out.ok_or_else(|| format!("missing -o <view.html>\n{USAGE}"))?;
    Ok(Some(Args { traces, out, max_records }))
}

fn run(args: &[String]) -> Result<(), String> {
    let Some(args) = parse_args(args)? else {
        println!("{USAGE}");
        return Ok(());
    };
    let load = |p: &Path| wave_interp::trace::read(p).map_err(|e| format!("{}: {e}", p.display()));
    let a = load(&args.traces[0])?;
    let b = args.traces.get(1).map(|p| load(p)).transpose()?;
    let html = render_html(&a, b.as_ref(), &HtmlOptions { max_records: args.max_records });
    std::fs::write(&args.out, &html).map_err(|e| format!("{}: {e}", args.out.display()))?;
    for (t, p) in std::iter::once(&a).chain(b.as_ref()).zip(&args.traces) {
        if t.1.len() > args.max_records {
            println!("note: {} truncated to the first {} of {} records", p.display(), args.max_records, t.1.len());
        }
    }
    println!("{} ({} bytes)", args.out.display(), html.len());
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("trace_html: {e}");
            ExitCode::from(2)
        }
    }
}
