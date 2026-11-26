//! Runs the `trace_diff` and `trace_html` binaries on sample traces written to disk.

use std::path::{Path, PathBuf};
use std::process::Command;

use trace_view::sample;

fn dir() -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join("trace_view_cli");
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn run(bin: &str, args: &[&Path]) -> (i32, String, String) {
    let o = Command::new(bin).args(args).output().unwrap();
    (o.status.code().unwrap(), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned())
}

#[test]
fn cli_round_trip() {
    let d = dir();
    let a = sample::trace();
    let mut b = a.clone();
    let i = b.1.iter().position(|r| r.wave == 0 && r.pc == 8 && r.visit == 2).unwrap();
    b.1[i].writes[0].values[37] ^= 0x100;
    let (pa, pb) = (d.join("a.trace"), d.join("b.trace"));
    std::fs::write(&pa, sample::to_bytes(&a)).unwrap();
    std::fs::write(&pb, sample::to_bytes(&b)).unwrap();

    let diff = env!("CARGO_BIN_EXE_trace_diff");
    let (code, out, _) = run(diff, &[&pa, &pa]);
    assert_eq!(code, 0, "{out}");
    assert!(out.starts_with("identical"));

    let (code, out, _) = run(diff, &[&pa, &pb]);
    assert_eq!(code, 1);
    println!("{out}");
    for needle in ["register value mismatch", "0x0008: v_add_u32 v3, v1, v0", "visit     2", "lane      37", "register  v3", "0x000008d3", "0x000009d3"] {
        assert!(out.contains(needle), "missing {needle:?} in:\n{out}");
    }

    let (code, _, err) = run(diff, &[&pa, &d.join("missing.trace")]);
    assert_eq!(code, 2);
    assert!(err.contains("missing.trace"));
    let (code, _, _) = run(diff, &[&pa]);
    assert_eq!(code, 2);

    let html = env!("CARGO_BIN_EXE_trace_html");
    let view = d.join("view.html");
    let o = Path::new("-o");
    let (code, out, err) = run(html, &[&pa, &pb, o, &view, Path::new("--max-records"), Path::new("20")]);
    assert_eq!(code, 0, "{err}");
    let size = std::fs::metadata(&view).unwrap().len();
    assert!(out.contains(&format!("({size} bytes)")), "{out}");
    assert!(out.contains("truncated to the first 20"), "{out}");
    let text = std::fs::read_to_string(&view).unwrap();
    assert!(text.contains("\"shown\":20"));
    assert!(text.contains("\"tag\":\"reg\""));

    let (code, _, err) = run(html, &[&pa, o]);
    assert_eq!(code, 2);
    assert!(err.contains("needs a value"));

    // Set LAYER_TRACE_VIEW_KEEP=1 to keep the sample files and view.html for manual inspection.
    if std::env::var_os("LAYER_TRACE_VIEW_KEEP").is_none() {
        std::fs::remove_dir_all(&d).unwrap();
    }
}
