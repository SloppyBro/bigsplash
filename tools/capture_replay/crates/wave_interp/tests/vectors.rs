//! Per-opcode vectors from `vectors.txt` (format described at the top of that file) and the
//! LLVM round trip: the asm of every case is re-assembled with the LLVM AMDGPU assembler
//! embedded in rustc (`--target amdgcn-amd-amdhsa -C target-cpu=gfx1030`), the words are compared
//! with the stored ones and every instruction is decoded and compared by mnemonic.

use capsule::event::Launch;
use wave_interp::decode;
use wave_interp::exec::{Config, Ctx, Error, GroupLaunch, Program, Wave, make_waves, step};
use wave_interp::mem::{Memory, VecMemory};

const VECTORS: &str = include_str!("vectors.txt");
const MEM_BASE: u64 = 0x1000_0000;
const MEM_LEN: usize = 0x10000;

#[derive(Debug, Default)]
struct Case {
    name: String,
    source: String,
    launch_opts: Vec<(String, u64)>,
    user: Vec<u32>,
    mem: Vec<(u64, Vec<u32>)>,
    asm: Vec<String>,
    words: Vec<u32>,
    expects: Vec<String>,
}

fn num(s: &str) -> u64 {
    let s = s.trim();
    let (neg, t) = match s.strip_prefix('-') {
        Some(t) => (true, t),
        None => (false, s),
    };
    let v = match t.strip_prefix("0x") {
        Some(h) => u64::from_str_radix(h, 16),
        None => t.parse::<u64>(),
    }
    .unwrap_or_else(|_| panic!("bad number '{s}'"));
    if neg { v.wrapping_neg() } else { v }
}

fn parse_cases(text: &str) -> Vec<Case> {
    let mut cases: Vec<Case> = Vec::new();
    let mut in_asm = false;
    for line in text.lines() {
        if line.starts_with('#') || line.trim().is_empty() {
            in_asm = false;
            continue;
        }
        if let Some(n) = line.strip_prefix("== ") {
            cases.push(Case { name: n.trim().to_string(), ..Default::default() });
            in_asm = false;
            continue;
        }
        let c = cases.last_mut().expect("line before the first case");
        if in_asm && (line.starts_with(' ') || line.trim_end().ends_with(':') && !line.contains(' ')) {
            c.asm.push(line.to_string());
            continue;
        }
        in_asm = false;
        let (key, val) = line.split_once(':').unwrap_or_else(|| panic!("{}: bad line '{line}'", c.name));
        let val = val.trim();
        match key {
            "source" => c.source = val.to_string(),
            "asm" => in_asm = true,
            "words" => c.words.extend(val.split_whitespace().map(|w| num(w) as u32)),
            "expect" => c.expects.push(val.to_string()),
            "user" => c.user.extend(val.split_whitespace().map(|w| num(w) as u32)),
            "launch" => {
                for kv in val.split_whitespace() {
                    let (k, v) = kv.split_once('=').expect("launch option k=v");
                    c.launch_opts.push((k.to_string(), num(v)));
                }
            }
            k if k.starts_with("mem ") => {
                c.mem.push((num(&k[4..]), val.split_whitespace().map(|w| num(w) as u32).collect()));
            }
            _ => panic!("{}: unknown key '{key}'", c.name),
        }
    }
    cases
}

// ------------------------------------------------------------------ expression evaluation

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(u32),
    Lane,
    Op(String),
    Open,
    Close,
}

fn tokenize(s: &str) -> Vec<Tok> {
    let b: Vec<char> = s.chars().collect();
    let mut i = 0;
    let mut out = Vec::new();
    while i < b.len() {
        let c = b[i];
        if c.is_whitespace() {
            i += 1;
        } else if c == 'l' {
            out.push(Tok::Lane);
            i += 1;
        } else if c == '(' {
            out.push(Tok::Open);
            i += 1;
        } else if c == ')' {
            out.push(Tok::Close);
            i += 1;
        } else if c.is_ascii_digit() {
            let st = i;
            while i < b.len() && (b[i].is_ascii_hexdigit() || b[i] == 'x') {
                i += 1;
            }
            out.push(Tok::Num(num(&b[st..i].iter().collect::<String>()) as u32));
        } else if (c == '<' || c == '>') && i + 1 < b.len() && b[i + 1] == c {
            out.push(Tok::Op(format!("{c}{c}")));
            i += 2;
        } else {
            out.push(Tok::Op(c.to_string()));
            i += 1;
        }
    }
    out
}

/// Left-to-right evaluation with parentheses, wrapping u32 arithmetic.
fn eval(t: &[Tok], pos: &mut usize, lane: u32) -> u32 {
    let operand = |pos: &mut usize| -> u32 {
        let neg = t.get(*pos) == Some(&Tok::Op("-".into()));
        if neg {
            *pos += 1;
        }
        let v = match &t[*pos] {
            Tok::Num(n) => {
                *pos += 1;
                *n
            }
            Tok::Lane => {
                *pos += 1;
                lane
            }
            Tok::Open => {
                *pos += 1;
                let v = eval(t, pos, lane);
                assert_eq!(t[*pos], Tok::Close);
                *pos += 1;
                v
            }
            x => panic!("unexpected token {x:?}"),
        };
        if neg { v.wrapping_neg() } else { v }
    };
    let mut acc = operand(pos);
    while *pos < t.len() && t[*pos] != Tok::Close {
        let Tok::Op(op) = t[*pos].clone() else { panic!("expected operator") };
        *pos += 1;
        let r = operand(pos);
        acc = match op.as_str() {
            "+" => acc.wrapping_add(r),
            "-" => acc.wrapping_sub(r),
            "*" => acc.wrapping_mul(r),
            "/" => acc / r,
            "%" => acc % r,
            "&" => acc & r,
            "|" => acc | r,
            "^" => acc ^ r,
            "<<" => acc << (r & 31),
            ">>" => acc >> (r & 31),
            _ => panic!("operator {op}"),
        };
    }
    acc
}

fn eval_str(s: &str, lane: u32) -> u32 {
    let t = tokenize(s);
    let mut p = 0;
    let v = eval(&t, &mut p, lane);
    assert_eq!(p, t.len(), "trailing tokens in '{s}'");
    v
}

// ------------------------------------------------------------------ running

struct Outcome {
    waves: Vec<Wave>,
    lds: Vec<u8>,
    mem: VecMemory,
    threads: u32,
}

fn launch_of(c: &Case) -> (Launch, Config) {
    let mut l = Launch { tgid: [false; 3], lds: 65536, denorm_f32: true, ..Default::default() };
    let mut cfg = Config { max_steps: 100_000, ..Default::default() };
    for (k, v) in &c.launch_opts {
        match k.as_str() {
            "threads" => l.threads = [*v as u32, 1, 1],
            "lds" => l.lds = *v as u32,
            "user" => l.user_sgprs = *v as u32,
            "denorm32" => l.denorm_f32 = *v != 0,
            "ieee" => l.ieee = *v != 0,
            "approx" => cfg.approx_transcendentals = *v != 0,
            _ => panic!("{}: unknown launch option {k}", c.name),
        }
    }
    (l, cfg)
}

fn run_case(c: &Case) -> Result<Outcome, Error> {
    let (launch, cfg) = launch_of(c);
    let mut mem = VecMemory::new();
    mem.map(MEM_BASE, vec![0; MEM_LEN]);
    for (a, ws) in &c.mem {
        let bytes: Vec<u8> = ws.iter().flat_map(|w| w.to_le_bytes()).collect();
        mem.write(*a, &bytes).unwrap();
    }
    let threads = launch.threads[0];
    let gl = GroupLaunch { launch, user_data: c.user.clone(), group: [0, 0, 0], w32: false, limit: None };
    let mut prog = Program::new(c.words.clone());
    let mut waves = make_waves(&gl)?;
    let mut cx = Ctx { mem: &mut mem, lds: vec![0; gl.launch.lds as usize], cfg };
    loop {
        for w in waves.iter_mut() {
            while !w.ended && !w.at_barrier {
                step(w, &mut prog, &mut cx, gl.group, None)?;
            }
        }
        if waves.iter().all(|w| w.ended) {
            break;
        }
        for w in waves.iter_mut() {
            w.at_barrier = false;
        }
    }
    let lds = std::mem::take(&mut cx.lds);
    Ok(Outcome { waves, lds, mem, threads })
}

fn reg_range(s: &str) -> (usize, usize) {
    let inner = s.trim_start_matches('[').trim_end_matches(']');
    let (a, b) = inner.split_once(':').expect("range a:b");
    (a.parse().unwrap(), b.parse().unwrap())
}

/// Check one `expect:` line; returns an error description on mismatch.
fn check(c: &Case, o: &Result<Outcome, Error>, e: &str) -> Result<(), String> {
    let (lhs, rhs) = e.split_once('=').ok_or("expect needs '='")?;
    let (lhs, rhs) = (lhs.trim(), rhs.trim());
    if lhs == "error" {
        let want = rhs.split_whitespace().collect::<Vec<_>>();
        return match o {
            Err(Error::Unsupported { mnemonic, .. }) if want[0] == "Unsupported" && want.get(1).is_none_or(|m| m == mnemonic) => Ok(()),
            Err(err) => Err(format!("expected {rhs}, got error {err}")),
            Ok(_) => Err(format!("expected {rhs}, but the program ran to completion")),
        };
    }
    let o = o.as_ref().map_err(|err| format!("run failed: {err}"))?;
    let (wave, lhs) = match lhs.strip_prefix('w') {
        Some(r) if r.contains('.') => {
            let (k, rest) = r.split_once('.').unwrap();
            (k.parse::<usize>().unwrap(), rest)
        }
        _ => (0, lhs),
    };
    let w = o.waves.get(wave).ok_or(format!("no wave {wave}"))?;
    let wave_lanes = (o.threads as usize).saturating_sub(wave * 64).min(64);
    let lanes = |sel: Option<&str>| -> Vec<usize> {
        match sel {
            None | Some("*") => (0..wave_lanes).collect(),
            Some(s) => match s.split_once("..") {
                Some((a, b)) => (a.parse().unwrap()..=b.parse().unwrap()).collect(),
                None => vec![s.parse().unwrap()],
            },
        }
    };
    let bad = |what: String, got: u64, want: u64| Err(format!("{what}: got 0x{got:x}, want 0x{want:x}"));
    let check64 = |what: &str, got: u64| {
        let want = num(rhs);
        if got == want { Ok(()) } else { bad(what.to_string(), got, want) }
    };
    let check32 = |what: &str, got: u32| {
        let want = num(rhs) as u32;
        if got == want { Ok(()) } else { bad(what.to_string(), got as u64, want as u64) }
    };
    match lhs {
        "scc" => return check32("scc", w.scc as u32),
        "vcc" => return check64("vcc", w.vcc()),
        "exec" => return check64("exec", w.exec()),
        "m0" => return check32("m0", w.s[124]),
        _ => {}
    }
    if let Some(a) = lhs.strip_prefix("lds[") {
        let a = num(a.trim_end_matches(']')) as usize;
        return check32(lhs, u32::from_le_bytes(o.lds[a..a + 4].try_into().unwrap()));
    }
    if let Some(a) = lhs.strip_prefix("mem[") {
        return check32(lhs, o.mem.word(num(a.trim_end_matches(']'))));
    }
    if let Some(r) = lhs.strip_prefix("s[") {
        let (a, b) = reg_range(r.split(']').next().unwrap());
        assert_eq!(b, a + 1, "{}: only 64-bit SGPR pairs", c.name);
        return check64(lhs, w.s[a] as u64 | (w.s[b] as u64) << 32);
    }
    if let Some(r) = lhs.strip_prefix('s') {
        return check32(lhs, w.s[r.parse::<usize>().map_err(|_| format!("bad target {lhs}"))?]);
    }
    if let Some(r) = lhs.strip_prefix("v[") {
        let (range, sel) = r.split_once(']').unwrap();
        let (a, b) = reg_range(range);
        assert_eq!(b, a + 1, "{}: only 64-bit VGPR pairs", c.name);
        let sel = sel.strip_prefix('[').map(|s| s.trim_end_matches(']'));
        for l in lanes(sel) {
            check64(&format!("{lhs} lane {l}"), w.v[a][l] as u64 | (w.v[b][l] as u64) << 32)?;
        }
        return Ok(());
    }
    if let Some(r) = lhs.strip_prefix('v') {
        let (reg, sel) = match r.split_once('[') {
            Some((reg, s)) => (reg, Some(s.trim_end_matches(']'))),
            None => (r, None),
        };
        let reg: usize = reg.parse().map_err(|_| format!("bad target {lhs}"))?;
        for l in lanes(sel) {
            let want = eval_str(rhs, l as u32);
            let got = w.v[reg][l];
            if got != want {
                return bad(format!("v{reg} lane {l}"), got as u64, want as u64);
            }
        }
        return Ok(());
    }
    Err(format!("unknown target '{lhs}'"))
}

#[test]
fn vectors() {
    let cases = parse_cases(VECTORS);
    assert!(cases.len() >= 40, "only {} cases", cases.len());
    let mut failures = Vec::new();
    let mut checks = 0;
    for c in &cases {
        assert!(!c.source.is_empty(), "{}: every case states its source", c.name);
        assert!(!c.words.is_empty(), "{}: no words (run python tools/fill_vectors.py)", c.name);
        assert!(!c.expects.is_empty(), "{}: no expectations", c.name);
        let o = run_case(c);
        for e in &c.expects {
            checks += 1;
            if let Err(msg) = check(c, &o, e) {
                failures.push(format!("{}: expect {e}: {msg}", c.name));
            }
        }
    }
    eprintln!("{} cases, {checks} checks, {} failures", cases.len(), failures.len());
    assert!(failures.is_empty(), "vector failures:\n{}", failures.join("\n"));
}

// ------------------------------------------------------------------ LLVM round trip

/// Assemble with the LLVM AMDGPU assembler inside rustc. `None` when rustc or its amdgcn
/// backend is unavailable (the test is then skipped).
fn assemble(text: &str) -> Option<Vec<u32>> {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("wave_interp_rt_{}", std::process::id()));
    std::fs::create_dir_all(&dir).ok()?;
    let src = dir.join("a.rs");
    let obj = dir.join("a.o");
    let body = format!(".text\n.globl kern\nkern:\n{text}\n");
    let escaped = body.replace('\\', "\\\\").replace('"', "\\\"").replace('{', "{{").replace('}', "}}");
    let prelude = "#![feature(no_core, rustc_attrs, decl_macro, asm_experimental_arch)]\n#![no_core]\n\
        #[rustc_builtin_macro]\npub macro global_asm(\"assembly template\", $(operands,)* $(options($(option),*))?) { }\n";
    std::fs::write(&src, format!("{prelude}global_asm!(\"{escaped}\");\n")).ok()?;
    let rustc = std::env::var("LAYER_RUSTC").unwrap_or_else(|_| "rustc".into());
    let out = std::process::Command::new(rustc)
        .env("RUSTC_BOOTSTRAP", "1")
        .args(["--target", "amdgcn-amd-amdhsa", "-C", "target-cpu=gfx1030", "-C", "target-feature=+wavefrontsize64"])
        .args(["--crate-type", "lib", "--emit", "obj", "-A", "internal_features", "-o"])
        .arg(&obj)
        .arg(&src)
        .output()
        .ok()?;
    if !out.status.success() {
        eprintln!("rustc amdgcn assembler failed:\n{}", String::from_utf8_lossy(&out.stderr));
        return None;
    }
    let bytes = std::fs::read(&obj).ok()?;
    let _ = std::fs::remove_dir_all(&dir);
    let text = wave_interp::census::elf_text(&bytes)?;
    Some(decode::words_from_bytes(text))
}

const MARK: u32 = 0x4c41_5952;

/// LLVM mnemonic of an asm line with the encoding suffix removed.
fn llvm_mnemonic(line: &str) -> Option<String> {
    let t = line.split(';').next().unwrap().trim();
    if t.is_empty() || t.ends_with(':') {
        return None;
    }
    let m = t.split_whitespace().next().unwrap();
    let m = ["_e32", "_e64", "_dpp", "_sdwa"].iter().fold(m.to_string(), |m, s| m.strip_suffix(s).map(str::to_string).unwrap_or(m));
    // LLVM spells the integer "not equal" compare `ne`; Mesa's opcode table (the decoder's
    // names) uses `lg` for the same opcode.
    let int_cmp = m.starts_with("v_cmp") && (m.ends_with("_i32") || m.ends_with("_u32") || m.ends_with("_i64") || m.ends_with("_u64") || m.ends_with("_i16") || m.ends_with("_u16"));
    let m = if int_cmp { m.replace("_ne_", "_lg_") } else { m };
    Some(m)
}

#[test]
fn llvm_round_trip() {
    let cases = parse_cases(VECTORS);
    let mut src = String::new();
    for (k, c) in cases.iter().enumerate() {
        src += &format!("  .long 0x{MARK:08x}, {k}\n");
        for l in &c.asm {
            src += l;
            src += "\n";
        }
        src += "  s_endpgm\n";
    }
    let Some(mut words) = assemble(&src) else {
        eprintln!("SKIPPED: LLVM AMDGPU assembler (rustc --target amdgcn-amd-amdhsa) unavailable");
        return;
    };
    while words.last() == Some(&0xBF9F_0000) {
        words.pop();
    }
    let mut starts = Vec::new();
    for k in 0..words.len().saturating_sub(1) {
        if words[k] == MARK && words[k + 1] as usize == starts.len() {
            starts.push(k + 2);
        }
    }
    assert_eq!(starts.len(), cases.len(), "case markers not found");
    let mut failures = Vec::new();
    for (k, c) in cases.iter().enumerate() {
        let end = if k + 1 < cases.len() { starts[k + 1] - 2 } else { words.len() };
        let got = &words[starts[k]..end];
        if got != c.words.as_slice() {
            failures.push(format!("{}: stored words differ from the assembler output (re-run tools/fill_vectors.py)", c.name));
            continue;
        }
        let mut want: Vec<String> = c.asm.iter().filter_map(|l| llvm_mnemonic(l)).collect();
        want.push("s_endpgm".into());
        let mut pc = 0usize;
        let mut have = Vec::new();
        while pc < got.len() {
            match decode::decode(&got[pc..], (pc * 4) as u32) {
                Ok(i) => {
                    have.push(i.name.to_string());
                    pc += i.words.len();
                }
                Err(e) => {
                    failures.push(format!("{}: {e}", c.name));
                    break;
                }
            }
        }
        if have != want {
            failures.push(format!("{}: decoded {:?}\n    asm     {:?}", c.name, have, want));
        }
    }
    assert!(failures.is_empty(), "round-trip failures:\n{}", failures.join("\n"));
}
