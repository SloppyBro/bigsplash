//! `victory dataflow`: what every shader program reads and writes, from the
//! translator's own IR (`victory_shader::dataflow`), as an index to query,
//! and joined with a capsule's dispatch list to name the pass that writes
//! an address (a dispatch's indirect arguments, say) without running the
//! title.
//!
//! The index is three files in one directory (default: `<cache_dir>/dataflow`):
//! - `dataflow.tsv`: one line per access: hash, stage, dir (r/w/rw), target
//!   key (`t<slot>+<dword>`, `view<slot>`, `heap`, `mem`, `lds`, `gds`,
//!   `scratch`, `code`, `other`), detail (register and kind, or the raw
//!   address), opcode, code offset, offset expression, bytes per lane;
//! - `dataflow.jsonl`: one object per program (layout, used ranges, the same
//!   accesses), for scripts;
//! - `files.tsv`: hash, file, byte offset and size of the container.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use victory_shader::dataflow::{self, Access, Flow, Target};
use victory_shader::{Container, RootType};

use crate::json::{Json, quote};

/// The index directory: `--index`, `VICTORY_DATAFLOW`, else `<cache_dir>/dataflow`.
pub(crate) fn index_dir(given: Option<PathBuf>) -> Result<PathBuf> {
    if let Some(d) = given.or_else(|| std::env::var_os("VICTORY_DATAFLOW").map(PathBuf::from)) {
        return Ok(d);
    }
    Ok(victory_core::Config::load()?.cache_dir.join("dataflow"))
}

/// One container found on disk.
struct Found {
    hash: String,
    path: PathBuf,
    offset: usize,
    bytes: Vec<u8>,
}

/// Every console container under `paths` (`.cdxil` files, DLLs and other
/// files with containers inside; translated `.dxil` files are skipped), by
/// runtime hash (the first 16 hex digits of the container's BLAKE3, as run
/// logs and capsules name pipelines).
fn containers(paths: &[PathBuf]) -> Vec<Found> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for root in paths {
        for entry in walkdir::WalkDir::new(root)
            .into_iter()
            .filter_map(Result::ok)
        {
            let path = entry.path();
            if !entry.file_type().is_file() || path.extension().is_some_and(|e| e == "dxil") {
                continue;
            }
            if entry.metadata().map(|m| m.len()).unwrap_or(0) > crate::shader::MAX_FILE {
                continue;
            }
            let Ok(data) = std::fs::read(path) else {
                continue;
            };
            for source in crate::shader::sources(&data) {
                let (offset, bytes) = match &source {
                    crate::shader::Source::Raw { offset, data } => {
                        // The container's own size (header dword 6).
                        let size = data
                            .get(24..28)
                            .map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap()) as usize);
                        if size == 0 || size > data.len() {
                            continue;
                        }
                        (*offset, data[..size].to_vec())
                    }
                    crate::shader::Source::Packed(r) => match source.bytes() {
                        Some(b) => (r.offset, b.into_owned()),
                        None => continue,
                    },
                };
                if Container::parse(&bytes).is_err() {
                    continue;
                }
                let hash = blake3::hash(&bytes).to_hex()[..16].to_owned();
                if seen.insert(hash.clone()) {
                    out.push(Found {
                        hash,
                        path: path.to_owned(),
                        offset,
                        bytes,
                    });
                }
            }
        }
    }
    out
}

fn stage_name(f: &Flow) -> &'static str {
    use victory_shader::HwStage::*;
    match f.stage {
        Cs => "compute",
        Ps => "pixel",
        Vs => "vertex",
        Ms => "mesh",
        _ => "other",
    }
}

fn root_name(r: RootType) -> String {
    match r {
        RootType::Constants => "constants".into(),
        RootType::Descriptor => "view".into(),
        RootType::Table => "table".into(),
        RootType::ImmediateSampler => "sampler".into(),
        RootType::ResourceHeap => "heap".into(),
        RootType::SamplerHeap => "sampler_heap".into(),
        RootType::Other(n) => format!("other{n}"),
    }
}

fn tsv_line(hash: &str, stage: &str, a: &Access) -> String {
    format!(
        "{hash}\t{stage}\t{}\t{}\t{}\t{}\t{:#x}\t{}\t{}",
        a.dir.tag(),
        a.target.key(),
        a.target.detail(),
        a.op,
        a.at,
        a.offset,
        a.bytes
    )
}

/// The shader's own name, which the title's containers carry as text (e.g.
/// `CS_IrradianceCache_Schedule_ad0ae265_Wrapped`): the first run of word
/// characters that holds a `_` and ends in 8 hex digits, optionally followed
/// by `_Wrapped`.
pub(crate) fn shader_name(bytes: &[u8]) -> Option<String> {
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut i = 0;
    while i < bytes.len() {
        if !word(bytes[i]) {
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len() && word(bytes[i]) {
            i += 1;
        }
        let run = &bytes[start..i];
        if run.len() < 12 || !run.contains(&b'_') {
            continue;
        }
        let Ok(text) = std::str::from_utf8(run) else {
            continue;
        };
        let stem = text.strip_suffix("_Wrapped").unwrap_or(text);
        if let Some((head, tail)) = stem.rsplit_once('_')
            && tail.len() == 8
            && tail.bytes().all(|c| c.is_ascii_hexdigit())
            && !head.is_empty()
        {
            return Some(text.to_owned());
        }
    }
    None
}

fn json_program(hash: &str, path: &Path, name: Option<&str>, r: &Result<Flow, String>) -> String {
    let mut s = format!(
        "{{\"hash\":{},\"file\":{}",
        quote(hash),
        quote(&path.display().to_string())
    );
    if let Some(n) = name {
        let _ = write!(s, ",\"name\":{}", quote(n));
    }
    match r {
        Err(e) => {
            let _ = write!(s, ",\"error\":{}}}", quote(e));
        }
        Ok(f) => {
            let _ = write!(
                s,
                ",\"stage\":\"{}\",\"wave\":{},\"threads\":[{},{},{}],\"lds\":{}",
                stage_name(f),
                if f.wave64 { 64 } else { 32 },
                f.threads[0],
                f.threads[1],
                f.threads[2],
                f.lds_bytes
            );
            if let Some(t) = &f.tracking {
                let _ = write!(s, ",\"tracking\":{}", quote(t));
            }
            s.push_str(",\"layout\":[");
            for (i, p) in f.layout.iter().enumerate() {
                let _ = write!(
                    s,
                    "{}{{\"slot\":{},\"root\":\"{}\",\"user_data\":{},\"sgprs\":{},\"table_dword\":{},\"register\":{}}}",
                    if i > 0 { "," } else { "" },
                    p.slot,
                    root_name(p.root),
                    p.user_data,
                    p.sgprs,
                    p.table_offset_dwords,
                    p.base_register
                );
            }
            s.push_str("],\"used\":[");
            for (i, u) in f.used.iter().enumerate() {
                let _ = write!(
                    s,
                    "{}{{\"slot\":{},\"kind\":\"{:?}\",\"root\":\"{}\",\"table_dword\":{},\"register\":{},\"stride\":{},\"dwords\":{}}}",
                    if i > 0 { "," } else { "" },
                    u.slot,
                    u.kind,
                    root_name(u.root),
                    u.table_offset_dwords,
                    u.lower_bound,
                    u.stride,
                    u.dwords
                );
            }
            s.push_str("],\"accesses\":[");
            for (i, a) in f.accesses.iter().enumerate() {
                let _ = write!(
                    s,
                    "{}{{\"at\":{},\"op\":\"{}\",\"dir\":\"{}\",\"target\":{},\"detail\":{},\"offset\":{},\"bytes\":{}}}",
                    if i > 0 { "," } else { "" },
                    a.at,
                    a.op,
                    a.dir.tag(),
                    quote(&a.target.key()),
                    quote(&a.target.detail()),
                    quote(&a.offset.to_string()),
                    a.bytes
                );
            }
            s.push_str("]}");
        }
    }
    s
}

/// `victory dataflow index`.
pub(crate) fn index(paths: Vec<PathBuf>, out: Option<PathBuf>, jobs: Option<usize>) -> Result<()> {
    let out = index_dir(out)?;
    if let Err(e) = victory_core::ensure_outside_repo(&out) {
        bail!("{e}");
    }
    std::fs::create_dir_all(&out)?;
    let paths = crate::default_paths(paths)?;
    let found = containers(&paths);
    eprintln!("{} containers", found.len());
    let jobs = jobs
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(4, |n| n.get()))
        .max(1);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let results: Vec<(usize, Result<Flow, String>)> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..jobs)
            .map(|_| {
                // Deep programs recurse far in structurisation and tracking: a big stack.
                std::thread::Builder::new()
                    .stack_size(256 << 20)
                    .spawn_scoped(s, || {
                        let mut mine = Vec::new();
                        loop {
                            let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            let Some(f) = found.get(i) else { break };
                            // A panic in the analysis is one program's failure, not the run's.
                            let r = std::panic::catch_unwind(|| dataflow::analyze(&f.bytes))
                                .map_err(|_| "analysis panicked".to_owned())
                                .and_then(|r| r.map_err(|e| e.to_string()));
                            mine.push((i, r));
                        }
                        mine
                    })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.ok().and_then(|h| h.join().ok()).unwrap_or_default())
            .collect()
    });
    let mut results = results;
    results.sort_by(|a, b| found[a.0].hash.cmp(&found[b.0].hash));
    let mut tsv = std::io::BufWriter::new(std::fs::File::create(out.join("dataflow.tsv"))?);
    let mut jsonl = std::io::BufWriter::new(std::fs::File::create(out.join("dataflow.jsonl"))?);
    let mut files = std::io::BufWriter::new(std::fs::File::create(out.join("files.tsv"))?);
    writeln!(
        tsv,
        "hash\tstage\tdir\ttarget\tdetail\top\tat\toffset\tbytes"
    )?;
    let (mut ok, mut failed, mut untracked, mut n) = (0, 0, 0, 0);
    let mut errors: BTreeMap<String, usize> = BTreeMap::new();
    for (i, r) in &results {
        let f = &found[*i];
        let name = shader_name(&f.bytes);
        writeln!(
            files,
            "{}\t{}\t{:#x}\t{}\t{}",
            f.hash,
            f.path.display(),
            f.offset,
            f.bytes.len(),
            name.as_deref().unwrap_or("")
        )?;
        writeln!(
            jsonl,
            "{}",
            json_program(&f.hash, &f.path, name.as_deref(), r)
        )?;
        match r {
            Ok(flow) => {
                ok += 1;
                untracked += usize::from(flow.tracking.is_some());
                for a in &flow.accesses {
                    writeln!(tsv, "{}", tsv_line(&f.hash, stage_name(flow), a))?;
                    n += 1;
                }
            }
            Err(e) => {
                failed += 1;
                *errors.entry(e.clone()).or_default() += 1;
            }
        }
    }
    println!(
        "{ok} programs analysed ({untracked} with descriptor tracking incomplete), {failed} failed, {n} accesses"
    );
    let mut errors: Vec<_> = errors.into_iter().collect();
    errors.sort_by_key(|e| std::cmp::Reverse(e.1));
    for (e, k) in errors.iter().take(8) {
        println!("  {k:>5}  {e}");
    }
    println!("index: {}", out.display());
    Ok(())
}

/// One line of `dataflow.tsv`.
struct Row {
    cols: Vec<String>,
}

impl Row {
    fn hash(&self) -> &str {
        &self.cols[0]
    }
    fn dir(&self) -> &str {
        &self.cols[2]
    }
    fn key(&self) -> &str {
        &self.cols[3]
    }
    fn detail(&self) -> &str {
        &self.cols[4]
    }
    fn offset(&self) -> &str {
        &self.cols[7]
    }
}

fn rows(dir: &Path) -> Result<Vec<Row>> {
    let path = dir.join("dataflow.tsv");
    let text = std::fs::read_to_string(&path).with_context(|| {
        format!(
            "{} (build it with `victory dataflow index`)",
            path.display()
        )
    })?;
    Ok(text
        .lines()
        .skip(1)
        .map(|l| Row {
            cols: l.split('\t').map(str::to_owned).collect(),
        })
        .filter(|r| r.cols.len() >= 9)
        .collect())
}

/// Whether a row's place matches a query: a target key (`t2+8`, `t2` for
/// any entry of table slot 2, `view1`, `mem`, `lds`, `heap`), a shader
/// register (`u3`, `t0`, `b1`), a root-slot register (`u3@2`), or text in
/// the detail or offset (`rc0[4]`, `tid.x`).
fn matches(r: &Row, q: &str) -> bool {
    let key = r.key();
    if key == q
        || key
            .strip_prefix(q)
            .is_some_and(|rest| rest.starts_with('+'))
    {
        return true;
    }
    let reg = r.detail().split(' ').next().unwrap_or("");
    if let Some((reg_q, slot)) = q.split_once('@') {
        return reg == reg_q
            && key.strip_prefix('t').and_then(|k| k.split('+').next()) == Some(slot);
    }
    if reg == q {
        return true;
    }
    q.len() > 2 && (r.detail().contains(q) || r.offset().contains(q))
}

fn print_rows(rows: &[&Row]) {
    for r in rows {
        println!("{}", r.cols.join("  "));
    }
}

/// `victory dataflow reads <hash>`: every access of one program.
pub(crate) fn reads(index: Option<PathBuf>, hash: &str, writes_only: bool) -> Result<()> {
    let dir = index_dir(index)?;
    let all = rows(&dir)?;
    let mine: Vec<&Row> = all
        .iter()
        .filter(|r| r.hash().starts_with(hash) && (!writes_only || r.dir() != "r"))
        .collect();
    if mine.is_empty() {
        // A program with no access, or one the index does not hold.
        let jsonl = std::fs::read_to_string(dir.join("dataflow.jsonl")).unwrap_or_default();
        match jsonl
            .lines()
            .find(|l| l.contains(&format!("\"hash\":\"{hash}")))
        {
            Some(l) => println!("{l}"),
            None => bail!("no program {hash} in the index"),
        }
        return Ok(());
    }
    println!("hash  stage  dir  target  detail  op  at  offset  bytes");
    print_rows(&mine);
    Ok(())
}

/// `victory dataflow who-writes <query>` (or who-reads).
pub(crate) fn who(
    index: Option<PathBuf>,
    query: &str,
    writes: bool,
    stage: Option<String>,
) -> Result<()> {
    let dir = index_dir(index)?;
    let all = rows(&dir)?;
    let hits: Vec<&Row> = all
        .iter()
        .filter(|r| (r.dir() != "r") == writes || (r.dir() == "rw"))
        .filter(|r| stage.as_ref().is_none_or(|s| &r.cols[1] == s))
        .filter(|r| matches(r, query))
        .collect();
    let programs: std::collections::BTreeSet<&str> = hits.iter().map(|r| r.hash()).collect();
    println!("{} accesses in {} programs", hits.len(), programs.len());
    print_rows(&hits);
    Ok(())
}

// ---- frame join ----------------------------------------------------------

/// A capsule dispatch.
struct Dispatch {
    seq: u64,
    frame: String,
    pipeline: String,
    groups: Option<[u64; 3]>,
    indirect_at: Option<u64>,
    user_data: Vec<u32>,
    root_views: Vec<(u32, u64, u64)>,
    /// The table entries (root slot, dword) as the capture last named them
    /// before this dispatch: buffer address and size, and what it is.
    slots: HashMap<(u32, u32), (u64, u64, String)>,
}

struct Capsule {
    dispatches: Vec<Dispatch>,
    /// GPU-written ranges merged back into title memory: seq, va, len.
    merges: Vec<(u64, u64, u64)>,
    /// Every buffer view a table entry named: va, len.
    views: Vec<(u64, u64)>,
    /// Title copy commands as they ran at submission (`title_copies.jsonl`).
    copies: Vec<Copy>,
    /// Per dispatch seq: its table ranges compared at submission
    /// (`table-at-submit` labels: `seq=S va len same|DIFFERS`).
    submit_tables: HashMap<u64, Vec<String>>,
    /// Title bytes the host uploaded (`cpu_write`): seq, va, end. What the
    /// title's CPU wrote, so a read of them has its writer.
    cpu_writes: Vec<(u64, u64, u64)>,
}

/// A title copy command (buffer region, memory or resource).
struct Copy {
    /// The label event it ran at (orders it against the dispatches).
    seq: u64,
    frame: String,
    to: u64,
    from: u64,
    len: u64,
    kind: String,
    /// Where it was recorded (0: not found).
    recorded: u64,
}

fn load_capsule(dir: &Path) -> Result<Capsule> {
    let events = std::fs::read_to_string(dir.join("events.jsonl"))
        .with_context(|| format!("{}", dir.display()))?;
    let mut indirect_at = HashMap::new();
    if let Ok(text) = std::fs::read_to_string(dir.join("host_bindings.jsonl")) {
        for l in text.lines() {
            if let Some(j) = Json::parse(l)
                && let (Some(seq), Some(at)) = (
                    j.get("seq").and_then(Json::u64),
                    j.get("indirect_at").and_then(Json::u64),
                )
            {
                indirect_at.insert(seq, at);
            }
        }
    }
    let mut slots: HashMap<(u32, u32), (u64, u64, String)> = HashMap::new();
    let mut frame = String::new();
    let mut dispatches = Vec::new();
    let mut merges = Vec::new();
    let mut views = Vec::new();
    let mut copies: Vec<Copy> = Vec::new();
    let mut frames: Vec<(u64, String)> = Vec::new();
    let mut submit_tables: HashMap<u64, Vec<String>> = HashMap::new();
    let mut copy_va: HashMap<u64, u64> = HashMap::new();
    let mut cpu_writes = Vec::new();
    for l in events.lines() {
        let Some(j) = Json::parse(l) else { continue };
        let seq = j.get("seq").and_then(Json::u64).unwrap_or(0);
        match j.get("type").and_then(Json::str) {
            Some("label") => {
                let text = j.get("text").and_then(Json::str).unwrap_or("");
                if let Some(rest) = text.strip_prefix("table-at-submit ") {
                    // `seq=S va len same|DIFFERS`: a table range a captured
                    // dispatch read, compared at submission.
                    let of = rest
                        .split_whitespace()
                        .find_map(|t| t.strip_prefix("seq=")?.parse::<u64>().ok());
                    if let Some(of) = of {
                        submit_tables.entry(of).or_default().push(rest.to_owned());
                    }
                } else if text.starts_with("frame") {
                    frame = text.to_owned();
                    frames.push((seq, frame.clone()));
                }
            }
            Some("heap_slot") => {
                let g = |k| j.get(k).and_then(Json::u64).unwrap_or(0);
                let desc = j.get("desc").map(Json::arr).unwrap_or(&[]);
                let len = desc.first().and_then(Json::u64).unwrap_or(0)
                    | desc.get(1).and_then(Json::u64).unwrap_or(0) << 32;
                let kind = j
                    .get("kind")
                    .and_then(Json::str)
                    .unwrap_or("")
                    .split(' ')
                    .next()
                    .unwrap_or("")
                    .to_owned();
                if len > 0 && !views.contains(&(g("title_va"), len)) {
                    views.push((g("title_va"), len));
                }
                slots.insert(
                    (g("heap") as u32, g("slot") as u32),
                    (g("title_va"), len, kind),
                );
            }
            Some("copy") => {
                let g = |k| j.get(k).and_then(Json::u64).unwrap_or(0);
                copy_va.insert(g("id"), g("va"));
            }
            Some("cpu_write") => {
                let g = |k| j.get(k).and_then(Json::u64).unwrap_or(0);
                if let Some(va) = copy_va.get(&g("copy")) {
                    let lo = va + g("off");
                    cpu_writes.push((seq, lo, lo + g("len")));
                }
            }
            Some("merge") => {
                let g = |k| j.get(k).and_then(Json::u64).unwrap_or(0);
                merges.push((seq, g("va"), g("len")));
            }
            Some("dispatch") => {
                let pipeline = j.get("pipeline").and_then(Json::str).unwrap_or("");
                let pipeline = pipeline
                    .trim_matches(['[', ']'])
                    .rsplit(' ')
                    .next()
                    .unwrap_or("")
                    .to_owned();
                let groups = j.get("groups").map(|g| {
                    let a = g.arr();
                    [0, 1, 2].map(|i| a.get(i).and_then(Json::u64).unwrap_or(0))
                });
                let user_data = j
                    .get("user_data")
                    .map(Json::arr)
                    .unwrap_or(&[])
                    .iter()
                    .map(|v| v.u64().unwrap_or(0) as u32)
                    .collect();
                let root_views = j
                    .get("root_views")
                    .map(Json::arr)
                    .unwrap_or(&[])
                    .iter()
                    .map(|v| {
                        let a = v.arr();
                        let g = |i: usize| a.get(i).and_then(Json::u64).unwrap_or(0);
                        (g(0) as u32, g(1), g(2))
                    })
                    .collect();
                dispatches.push(Dispatch {
                    seq,
                    frame: frame.clone(),
                    pipeline,
                    groups,
                    indirect_at: indirect_at.get(&seq).copied(),
                    user_data,
                    root_views,
                    slots: slots.clone(),
                });
            }
            _ => {}
        }
    }
    // Title copy commands (`title_copies.jsonl`, cap3d on): each copy once
    // when recorded and once when it ran at submission; the bytes move when
    // it runs, so that one takes its place in the order.
    if let Ok(text) = std::fs::read_to_string(dir.join("title_copies.jsonl")) {
        let mut kinds: HashMap<(u64, u64, u64), (u64, String)> = HashMap::new();
        let mut ran = Vec::new();
        for l in text.lines() {
            let Some(j) = Json::parse(l) else { continue };
            let g = |k| j.get(k).and_then(Json::u64).unwrap_or(0);
            let key = (g("to"), g("from"), g("len"));
            match j.get("when").and_then(Json::str) {
                Some("recorded") => {
                    let kind = j.get("kind").and_then(Json::str).unwrap_or("?").to_owned();
                    kinds.insert(key, (g("seq"), kind));
                }
                Some("ran") => ran.push((g("seq"), key)),
                _ => {}
            }
        }
        for (seq, (to, from, len)) in ran {
            let frame = frames
                .iter()
                .rev()
                .find(|f| f.0 <= seq)
                .map_or(String::new(), |f| f.1.clone());
            let (recorded, kind) = kinds
                .get(&(to, from, len))
                .cloned()
                .unwrap_or((0, "?".into()));
            copies.push(Copy {
                seq,
                frame,
                to,
                from,
                len,
                kind,
                recorded,
            });
        }
    }
    Ok(Capsule {
        dispatches,
        merges,
        views,
        copies,
        submit_tables,
        cpu_writes,
    })
}

/// The containers the index found, by hash: file, offset, size.
fn files(dir: &Path) -> Result<HashMap<String, (PathBuf, usize, usize)>> {
    let text = std::fs::read_to_string(dir.join("files.tsv"))
        .context("files.tsv (build the index first)")?;
    Ok(text
        .lines()
        .filter_map(|l| {
            let c: Vec<&str> = l.split('\t').collect();
            let off = usize::from_str_radix(c.get(2)?.trim_start_matches("0x"), 16).ok()?;
            Some((
                c[0].to_owned(),
                (PathBuf::from(c[1]), off, c.get(3)?.parse().ok()?),
            ))
        })
        .collect())
}

fn container_bytes(
    files: &HashMap<String, (PathBuf, usize, usize)>,
    hash: &str,
) -> Option<Vec<u8>> {
    let (path, off, len) = files.get(hash)?;
    let data = std::fs::read(path).ok()?;
    if *off == 0 && *len == data.len() {
        return Some(data);
    }
    // A packed record: the index holds its offset; unpack again.
    if let Some(b) = data.get(*off..*off + *len)
        && Container::parse(b).is_ok()
        && blake3::hash(b).to_hex()[..16] == *hash
    {
        return Some(b.to_vec());
    }
    crate::shader::sources(&data).iter().find_map(|s| {
        let b = s.bytes()?;
        let size = b
            .get(24..28)
            .map_or(0, |x| u32::from_le_bytes(x.try_into().unwrap()) as usize);
        let b = b.get(..size)?;
        (blake3::hash(b).to_hex()[..16] == *hash).then(|| b.to_vec())
    })
}

/// A range of title memory a dispatch may write.
#[derive(Clone)]
struct Written {
    lo: u64,
    hi: u64,
    /// The whole buffer (or a window from a base), not the exact bytes.
    whole: bool,
    access: String,
}

/// Bytes after a raw-address base that a write with a computed offset is
/// taken to reach.
const RAW_WINDOW: u64 = 16 << 20;

fn resolve(d: &Dispatch, a: &Access) -> Result<Written, String> {
    let ud = &d.user_data;
    let what = format!(
        "{} @{:#x} {} {} +{}",
        a.op,
        a.at,
        a.target.key(),
        a.target.detail(),
        a.offset
    );
    match &a.target {
        Target::Table {
            slot,
            dword,
            range_dword,
            indexed,
            ..
        } => {
            let key = (u32::from(*slot), range_dword.unwrap_or(*dword));
            let Some((va, len, _)) = d
                .slots
                .get(&key)
                .or_else(|| d.slots.get(&(u32::from(*slot), *dword)))
            else {
                return Err(format!("{what}: entry not in the capsule"));
            };
            if *len == 0 {
                return Err(format!("{what}: not a buffer view ({va:#x})"));
            }
            let exact = !*indexed && a.offset.eval(ud).is_some();
            match a.offset.eval(ud) {
                Some(off) if exact => {
                    let lo = va + u64::from(off);
                    Ok(Written {
                        lo,
                        hi: lo + u64::from(a.bytes),
                        whole: false,
                        access: what,
                    })
                }
                _ => Ok(Written {
                    lo: *va,
                    hi: va + len,
                    whole: true,
                    access: what,
                }),
            }
        }
        Target::View { slot, .. } => {
            let Some(&(_, va, len)) = d.root_views.iter().find(|v| v.0 == u32::from(*slot)) else {
                return Err(format!("{what}: root view not in the capsule"));
            };
            match a.offset.eval(ud) {
                Some(off) => {
                    let lo = va + u64::from(off);
                    Ok(Written {
                        lo,
                        hi: lo + u64::from(a.bytes),
                        whole: false,
                        access: what,
                    })
                }
                None => Ok(Written {
                    lo: va,
                    hi: va + len.max(1),
                    whole: true,
                    access: what,
                }),
            }
        }
        Target::Memory { lo, hi } => {
            let (base, dynamic) = lo.base(ud);
            let off = a.offset.base(ud);
            let (Some(base), Some(hi)) = (base, hi.eval(ud)) else {
                return Err(format!("{what}: address not from user data"));
            };
            let addr =
                (u64::from(hi & 0xFFFF) << 32 | u64::from(base)) + u64::from(off.0.unwrap_or(0));
            let dynamic = dynamic || off.1;
            Ok(Written {
                lo: addr,
                hi: addr
                    + if dynamic {
                        RAW_WINDOW
                    } else {
                        u64::from(a.bytes)
                    },
                whole: dynamic,
                access: what,
            })
        }
        _ => Err(String::new()),
    }
}

/// For an address no captured dispatch writes: the buffer views of the
/// capsule that hold it, and the programs of the index that store the same
/// size at that constant offset into a table entry (passes the capture did
/// not record, to check by capturing them).
fn candidates(dir: &Path, cap: &Capsule, va: u64, size: u64) -> Result<()> {
    let holders: Vec<&(u64, u64)> = cap
        .views
        .iter()
        .filter(|v| v.0 <= va && va < v.0 + v.1)
        .collect();
    if holders.is_empty() {
        println!("    no table view of the capsule holds it");
        return Ok(());
    }
    let all = rows(dir)?;
    for (base, len) in holders {
        let off = va - base;
        println!(
            "    in view {base:#x}+{len:#x} at {off:#x}; programs storing at a constant offset of a table entry over {off:#x}..{:#x}:",
            off + size
        );
        let mut n = 0;
        let mut others = std::collections::BTreeSet::new();
        // A constant offset in the index is plain hex; anything else is an expression.
        let constant = |r: &Row| {
            let o = r.offset();
            let v = if o.chars().all(|c| c.is_ascii_digit()) {
                o.parse().ok()
            } else {
                o.strip_prefix("0x")
                    .and_then(|h| u64::from_str_radix(h, 16).ok())
            };
            v.map(|v: u64| (v, v + r.cols[8].parse::<u64>().unwrap_or(4)))
        };
        for r in all.iter().filter(|r| {
            r.dir() != "r"
                && r.key().starts_with('t')
                && !r.key().ends_with("+i")
                && constant(r).is_some_and(|(lo, hi)| lo < off + size && off < hi)
        }) {
            // Argument-shaped stores (12 bytes starting at the address) by
            // name, the rest only counted.
            if constant(r).is_some_and(|(lo, hi)| lo == off && hi - lo == 12) {
                println!(
                    "        {}  {} {} {} @{}  [12-byte store at {off:#x}]",
                    r.hash(),
                    r.key(),
                    r.detail(),
                    r.cols[5],
                    r.cols[6]
                );
                n += 1;
            } else {
                others.insert(r.hash());
            }
        }
        if n == 0 {
            println!("        no 12-byte store at {off:#x}");
        }
        if !others.is_empty() {
            println!(
                "        and {} programs with other stores over it (who-writes for the list)",
                others.len()
            );
        }
    }
    Ok(())
}

/// `victory dataflow frame <capsule>`: the capsule's dispatches with the
/// ranges each may write; with `args`, for every indirect dispatch of the
/// pipelines whose hash starts with one of them, the dispatches that write
/// its arguments.
pub(crate) fn frame(
    index: Option<PathBuf>,
    capsule: &Path,
    args: Vec<String>,
    va: Option<String>,
    verbose: bool,
) -> Result<()> {
    let dir = index_dir(index)?;
    let files = files(&dir)?;
    let cap = load_capsule(capsule)?;
    let mut flows: HashMap<String, Result<Flow, String>> = HashMap::new();
    for d in &cap.dispatches {
        flows.entry(d.pipeline.clone()).or_insert_with(|| {
            match container_bytes(&files, &d.pipeline) {
                Some(b) => dataflow::analyze(&b).map_err(|e| e.to_string()),
                None => Err("not in the index".into()),
            }
        });
    }
    // Per dispatch: the ranges it may write, and what could not be placed.
    let mut written: Vec<(Vec<Written>, Vec<String>)> = Vec::new();
    for d in &cap.dispatches {
        let mut w = Vec::new();
        let mut open = Vec::new();
        match &flows[&d.pipeline] {
            Ok(f) => {
                for a in f.accesses.iter().filter(|a| a.dir.writes()) {
                    match resolve(d, a) {
                        Ok(x) => w.push(x),
                        Err(e) if !e.is_empty() => open.push(e),
                        Err(_) => {}
                    }
                }
            }
            Err(e) => open.push(format!("program: {e}")),
        }
        written.push((w, open));
    }
    let name = |d: &Dispatch| {
        let shape = match (d.groups, d.indirect_at) {
            (Some([x, y, z]), _) => format!("{x}x{y}x{z}"),
            (None, Some(at)) => format!("indirect@{at:#x}"),
            _ => "indirect".into(),
        };
        format!("seq {:>5} {} {} {shape}", d.seq, d.pipeline, d.frame)
    };
    let targets: Vec<(usize, u64, u64)> = if let Some(v) = &va {
        let v = u64::from_str_radix(v.trim_start_matches("0x"), 16)
            .context("--va takes a hex address")?;
        vec![(usize::MAX, v, v + 4)]
    } else {
        cap.dispatches
            .iter()
            .enumerate()
            .filter(|(_, d)| args.iter().any(|h| d.pipeline.starts_with(h.as_str())))
            .filter_map(|(i, d)| d.indirect_at.map(|at| (i, at, at + 12)))
            .collect()
    };
    if targets.is_empty() && (va.is_some() || !args.is_empty()) {
        println!(
            "no indirect dispatch of {} in the capsule (or no indirect_at in host_bindings.jsonl)",
            args.join(", ")
        );
    }
    if targets.is_empty() {
        for (d, (w, open)) in cap.dispatches.iter().zip(&written) {
            println!("{}", name(d));
            for x in w {
                println!(
                    "    writes {:#x}..{:#x}{}  {}",
                    x.lo,
                    x.hi,
                    if x.whole { " (whole)" } else { "" },
                    x.access
                );
            }
            if verbose {
                for o in open {
                    println!("    open   {o}");
                }
            }
        }
        return Ok(());
    }
    for (i, lo, hi) in targets {
        match cap.dispatches.get(i) {
            Some(d) => println!("{}: arguments at {lo:#x}..{hi:#x}", name(d)),
            None => println!("address {lo:#x}"),
        }
        let mut any = false;
        for (j, (d, (w, _))) in cap.dispatches.iter().zip(&written).enumerate() {
            for x in w.iter().filter(|x| x.lo < hi && lo < x.hi) {
                let when = if i == usize::MAX {
                    ""
                } else if j < i {
                    "before"
                } else if j == i {
                    "ITSELF"
                } else {
                    "after "
                };
                println!(
                    "    {when} {}  {}{}",
                    name(d),
                    x.access,
                    if x.whole {
                        format!("  [may: {:#x}..{:#x}]", x.lo, x.hi)
                    } else {
                        "  [exact]".into()
                    }
                );
                any = true;
                for t in cap.submit_tables.get(&d.seq).into_iter().flatten() {
                    if t.contains("DIFFERS") {
                        println!("        its table changed by submission: {t}");
                    }
                }
            }
        }
        if !any {
            println!(
                "    no dispatch in the capsule writes it (statically placed writes only; see --verbose for unplaced ones)"
            );
            candidates(&dir, &cap, lo, hi - lo)?;
        }
        // Title copy commands whose destination covers it.
        for c in cap.copies.iter().filter(|c| c.to < hi && lo < c.to + c.len) {
            println!(
                "    title copy ({}) ran at seq {} {}: {:#x} <- {:#x} + {:#x} bytes (recorded at seq {})",
                c.kind, c.seq, c.frame, c.to, c.from, c.len, c.recorded
            );
        }
        // The capture's own evidence: GPU writes merged back over the range.
        let m: Vec<_> = cap
            .merges
            .iter()
            .filter(|m| m.1 < hi && lo < m.1 + m.2)
            .collect();
        for (seq, mva, mlen) in m.iter().take(2) {
            let before = cap.dispatches.iter().rev().find(|d| d.seq < *seq);
            println!(
                "    merged at seq {seq} ({mva:#x}+{mlen:#x}), after {}",
                before.map_or("no dispatch".into(), |d| format!(
                    "seq {} {}",
                    d.seq, d.pipeline
                ))
            );
        }
        if verbose {
            for (d, (_, open)) in cap.dispatches.iter().zip(&written) {
                for o in open {
                    println!("    open {} {o}", d.seq);
                }
            }
        }
    }
    Ok(())
}

/// The programs of a capsule's pipelines, analysed.
fn capsule_flows(dir: &Path, cap: &Capsule) -> Result<HashMap<String, Result<Flow, String>>> {
    let files = files(dir)?;
    let mut flows = HashMap::new();
    for d in &cap.dispatches {
        flows.entry(d.pipeline.clone()).or_insert_with(|| {
            match container_bytes(&files, &d.pipeline) {
                Some(b) => dataflow::analyze(&b).map_err(|e| e.to_string()),
                None => Err("not in the index".into()),
            }
        });
    }
    Ok(flows)
}

/// One step of a frame: a dispatch or a title copy, in capture order.
struct Step {
    seq: u64,
    frame: String,
    label: String,
    reads: Vec<Written>,
    writes: Vec<Written>,
    /// Accesses that could not be placed in title memory.
    open: Vec<String>,
}

fn steps(cap: &Capsule, flows: &HashMap<String, Result<Flow, String>>) -> Vec<Step> {
    let mut out = Vec::new();
    for d in &cap.dispatches {
        let shape = match (d.groups, d.indirect_at) {
            (Some([x, y, z]), _) => format!("{x}x{y}x{z}"),
            (None, Some(at)) => format!("indirect@{at:#x}"),
            _ => "indirect".into(),
        };
        let mut st = Step {
            seq: d.seq,
            frame: d.frame.clone(),
            label: format!("{} {shape}", d.pipeline),
            reads: Vec::new(),
            writes: Vec::new(),
            open: Vec::new(),
        };
        if let Some(at) = d.indirect_at {
            st.reads.push(Written {
                lo: at,
                hi: at + 12,
                whole: false,
                access: "indirect arguments".into(),
            });
        }
        match &flows[&d.pipeline] {
            Ok(f) => {
                for a in &f.accesses {
                    match resolve(d, a) {
                        Ok(x) if a.dir.writes() => {
                            if a.dir == dataflow::Dir::Atomic {
                                st.reads.push(x.clone());
                            }
                            st.writes.push(x)
                        }
                        Ok(x) => st.reads.push(x),
                        Err(e) if !e.is_empty() => st.open.push(e),
                        Err(_) => {}
                    }
                }
            }
            Err(e) => st.open.push(format!("program: {e}")),
        }
        out.push(st);
    }
    for c in &cap.copies {
        let (to, from, len) = (&c.to, &c.from, &c.len);
        out.push(Step {
            seq: c.seq,
            frame: c.frame.clone(),
            label: format!(
                "title copy ({}, recorded at seq {}) {len:#x} bytes",
                c.kind, c.recorded
            ),
            reads: vec![Written {
                lo: *from,
                hi: from + len,
                whole: false,
                access: "copy source".into(),
            }],
            writes: vec![Written {
                lo: *to,
                hi: to + len,
                whole: false,
                access: "copy destination".into(),
            }],
            open: Vec::new(),
        });
    }
    out.sort_by_key(|s| s.seq);
    out
}

/// `victory dataflow graph <capsule>`: the frame as a pass graph. For each
/// dispatch (and title copy, once captured), every title range it reads,
/// with the last earlier step whose writes cover it (`exact` when both
/// sides are exact bytes, `may` when either is a whole buffer), or `title`
/// when no captured step wrote it. `--dot` also writes a Graphviz file;
/// `--seq` limits the listing to some steps (the edges still use all).
pub(crate) fn graph(
    index: Option<PathBuf>,
    capsule: &Path,
    dot: Option<PathBuf>,
    only: Vec<u64>,
    verbose: bool,
) -> Result<()> {
    let dir = index_dir(index)?;
    let cap = load_capsule(capsule)?;
    let flows = capsule_flows(&dir, &cap)?;
    let steps = steps(&cap, &flows);
    // Edges: (writer index, reader index, exact, what).
    let mut edges: Vec<(usize, usize, bool, String)> = Vec::new();
    for (i, st) in steps.iter().enumerate() {
        let show = only.is_empty() || only.contains(&st.seq);
        // Listing lines grouped by place, range and writer: (line, accesses).
        let mut lines: Vec<(String, usize)> = Vec::new();
        let mut line = |l: String| match lines.iter_mut().find(|x| x.0 == l) {
            Some(x) => x.1 += 1,
            None => lines.push((l, 1)),
        };
        for r in &st.reads {
            // The last earlier step that writes over this range.
            let from = (0..i).rev().find_map(|j| {
                steps[j]
                    .writes
                    .iter()
                    .find(|w| w.lo < r.hi && r.lo < w.hi)
                    .map(|w| (j, w))
            });
            match from {
                Some((j, w)) => {
                    let exact = !w.whole && !r.whole;
                    line(format!(
                        "reads  {:#x}..{:#x} {}  <- seq {} {} [{}: {}]",
                        r.lo,
                        r.hi,
                        place(&r.access),
                        steps[j].seq,
                        steps[j].label,
                        if exact { "exact" } else { "may" },
                        place(&w.access)
                    ));
                    if !edges.iter().any(|e| e.0 == j && e.1 == i) {
                        edges.push((j, i, exact, place(&r.access)));
                    }
                }
                None => line(format!(
                    "reads  {:#x}..{:#x} {}  <- title (no captured writer)",
                    r.lo,
                    r.hi,
                    place(&r.access)
                )),
            }
        }
        for w in &st.writes {
            line(format!(
                "writes {:#x}..{:#x}{} {}",
                w.lo,
                w.hi,
                if w.whole { " (whole)" } else { "" },
                place(&w.access)
            ));
        }
        if verbose {
            for o in &st.open {
                line(format!("open   {o}"));
            }
        }
        for t in cap.submit_tables.get(&st.seq).into_iter().flatten() {
            if t.contains("DIFFERS") {
                line(format!("TABLE CHANGED BY SUBMIT: {t}"));
            }
        }
        if show {
            println!("seq {:>5} {} {}", st.seq, st.frame, st.label);
            for (l, n) in &lines {
                if *n > 1 {
                    println!("    {l}  x{n}");
                } else {
                    println!("    {l}");
                }
            }
        }
    }
    let exact = edges.iter().filter(|e| e.2).count();
    println!(
        "{} steps ({} title copies), {} edges ({exact} exact, {} may)",
        steps.len(),
        cap.copies.len(),
        edges.len(),
        edges.len() - exact
    );
    if let Some(path) = dot {
        let mut f = std::io::BufWriter::new(std::fs::File::create(&path)?);
        writeln!(f, "digraph frame {{")?;
        writeln!(f, "  node [shape=box, fontname=monospace, fontsize=9];")?;
        for (i, st) in steps.iter().enumerate() {
            let label = format!("{} {}\n{}", st.seq, st.frame, st.label);
            writeln!(f, "  n{i} [label={}];", quote(&label))?;
        }
        for (j, i, exact, what) in &edges {
            let style = if *exact { "" } else { ", style=dashed" };
            writeln!(f, "  n{j} -> n{i} [label={}{style}];", quote(what))?;
        }
        writeln!(f, "}}")?;
        println!("dot: {}", path.display());
    }
    Ok(())
}

/// Where an access goes, without opcode and offset: `t1+8 u41 uav`.
fn place(access: &str) -> String {
    let head = access.split(" +").next().unwrap_or(access);
    match head.split_once(" @") {
        Some((_, rest)) => rest.split_once(' ').map_or(rest, |r| r.1).to_owned(),
        None => head.to_owned(),
    }
}

/// `victory dataflow gaps <capsule>`: what the capture missed. Every title
/// range a captured dispatch reads that no captured step writes anywhere in
/// the capsule (dispatch, title copy) and the title's CPU did not upload is
/// a gap: its writer is a pass the capture did not record. For each gap:
/// its readers, the window it was written in (after the last captured
/// dispatch before the first reader), and the captured outputs nobody in
/// the capsule reads (likely that pass's inputs). Then candidate pipelines
/// from the index, ranked, and a VICTORY_CAPSULE_ALSO line with the
/// captured pipelines plus the candidates.
pub(crate) fn gaps(
    index: Option<PathBuf>,
    capsule: &Path,
    log: Option<PathBuf>,
    max: usize,
) -> Result<()> {
    let dir = index_dir(index)?;
    let cap = load_capsule(capsule)?;
    let flows = capsule_flows(&dir, &cap)?;
    let steps = steps(&cap, &flows);
    let overlaps = |a: &Written, lo: u64, hi: u64| a.lo < hi && lo < a.hi;
    let written_anywhere = |lo: u64, hi: u64| {
        steps
            .iter()
            .any(|s| s.writes.iter().any(|w| overlaps(w, lo, hi)))
    };
    let cpu = |lo: u64, hi: u64| cap.cpu_writes.iter().any(|c| c.1 < hi && lo < c.2);
    // Gaps by range: readers (step index, place).
    let mut gaps: BTreeMap<(u64, u64), Vec<(usize, String)>> = BTreeMap::new();
    let mut copy_sources = 0;
    for (i, st) in steps.iter().enumerate() {
        for r in &st.reads {
            // Title copies: their sources are counted, not listed (title data).
            if st.label.starts_with("title copy") {
                copy_sources += usize::from(!written_anywhere(r.lo, r.hi) && !cpu(r.lo, r.hi));
                continue;
            }
            // (a raw address with a computed offset is only a window from its base)
            let guessed = r.whole && place(&r.access).starts_with("mem");
            if guessed || written_anywhere(r.lo, r.hi) || cpu(r.lo, r.hi) {
                continue;
            }
            let e = gaps.entry((r.lo, r.hi)).or_default();
            let p = place(&r.access);
            if !e.iter().any(|x| x.0 == i && x.1 == p) {
                e.push((i, p));
            }
        }
    }
    // Merge gaps inside one another (a whole view and exact reads in it).
    let keys: Vec<(u64, u64)> = gaps.keys().copied().collect();
    for &(lo, hi) in &keys {
        if let Some(&outer) = keys
            .iter()
            .find(|&&(a, b)| (a, b) != (lo, hi) && a <= lo && hi <= b)
            && let Some(inner) = gaps.remove(&(lo, hi))
        {
            gaps.entry(outer).or_default().extend(inner);
        }
    }
    // Adjacent gaps read by the same steps are one.
    let mut merged: BTreeMap<(u64, u64), Vec<(usize, String)>> = BTreeMap::new();
    for ((lo, hi), readers) in std::mem::take(&mut gaps) {
        let steps_of = |r: &Vec<(usize, String)>| {
            let mut v: Vec<usize> = r.iter().map(|x| x.0).collect();
            v.sort_unstable();
            v.dedup();
            v
        };
        let mine = steps_of(&readers);
        let last = merged.iter().next_back().map(|(k, v)| (*k, steps_of(v)));
        match last {
            Some(((plo, phi), theirs)) if phi == lo && theirs == mine => {
                let mut r = merged.remove(&(plo, phi)).unwrap_or_default();
                r.extend(readers);
                merged.insert((plo, hi), r);
            }
            _ => {
                merged.insert((lo, hi), readers);
            }
        }
    }
    let gaps = merged;
    // Captured outputs no captured step reads.
    let read_anywhere = |w: &Written| {
        steps
            .iter()
            .any(|s| s.reads.iter().any(|r| overlaps(w, r.lo, r.hi)))
    };
    let dangling: Vec<(usize, &Written)> = steps
        .iter()
        .enumerate()
        .flat_map(|(i, s)| s.writes.iter().map(move |w| (i, w)))
        .filter(|(_, w)| !read_anywhere(w))
        .collect();
    let captured: std::collections::BTreeSet<String> =
        cap.dispatches.iter().map(|d| d.pipeline.clone()).collect();
    let pipeline_of = |i: usize| steps[i].label.split(' ').next().unwrap_or("").to_owned();
    println!(
        "{} steps, {} gap ranges (read by a dispatch, never written by a captured step or the title's CPU); {} title-copy source ranges likewise",
        steps.len(),
        gaps.len(),
        copy_sources
    );
    let mut windows: Vec<(Option<String>, String)> = Vec::new();
    for ((lo, hi), readers) in &gaps {
        let first = readers.iter().map(|r| r.0).min().unwrap_or(0);
        let mut by_pipeline: BTreeMap<String, (Vec<u64>, String)> = BTreeMap::new();
        for (i, p) in readers {
            let e = by_pipeline
                .entry(pipeline_of(*i))
                .or_insert_with(|| (Vec::new(), p.clone()));
            if !e.0.contains(&steps[*i].seq) {
                e.0.push(steps[*i].seq);
            }
        }
        println!("gap {lo:#x}..{hi:#x} ({:#x} bytes)", hi - lo);
        for (pipe, (seqs, p)) in &by_pipeline {
            let shown: Vec<String> = seqs.iter().take(6).map(u64::to_string).collect();
            println!(
                "    read by {pipe} as {p} at seq {}{}",
                shown.join(","),
                if seqs.len() > 6 { ",..." } else { "" }
            );
        }
        // The window: after the last captured dispatch before the first reader.
        let before = (0..first)
            .rev()
            .find(|&j| !steps[j].label.starts_with("title copy"));
        let frame = &steps[first].frame;
        match before {
            Some(j) => println!(
                "    window: after seq {} {} .. before seq {} {} ({frame})",
                steps[j].seq,
                pipeline_of(j),
                steps[first].seq,
                pipeline_of(first)
            ),
            None => println!(
                "    window: start of capture .. seq {} ({frame})",
                steps[first].seq
            ),
        }
        // Outputs of dispatches in that frame before the reader that nobody
        // reads: likely the missing pass's input. The nearest few.
        let mut near: Vec<(usize, &Written)> = Vec::new();
        for &(j, w) in dangling.iter().rev() {
            if j < first
                && steps[j].frame == *frame
                && !steps[j].label.starts_with("title copy")
                && !near
                    .iter()
                    .any(|(k, x)| *k == j && x.lo == w.lo && x.hi == w.hi)
            {
                near.push((j, w));
            }
        }
        for (j, w) in near.iter().take(4) {
            println!(
                "    unread output before it: seq {} {} {:#x}..{:#x} {}",
                steps[*j].seq,
                pipeline_of(*j),
                w.lo,
                w.hi,
                place(&w.access)
            );
        }
        windows.push((before.map(&pipeline_of), pipeline_of(first)));
    }
    if gaps.is_empty() {
        println!("no gaps: every input has a captured writer");
        return Ok(());
    }
    // Candidates: compute programs that store into a table entry, ranked by
    // what a pass producing a list or buffer from another one does.
    let bound: Option<std::collections::HashSet<String>> = match &log {
        Some(path) => {
            let text =
                std::fs::read_to_string(path).with_context(|| format!("{}", path.display()))?;
            Some(
                text.lines()
                    .filter(|l| l.contains("first bind") && l.contains("stage=\"compute\""))
                    .filter_map(|l| l.split("hash=").nth(1))
                    .map(|h| h.chars().take(16).collect())
                    .collect(),
            )
        }
        None => None,
    };
    #[derive(Default)]
    struct Score {
        table_store: bool,
        scatter: bool,
        lds: bool,
        table_read: bool,
    }
    let mut scores: BTreeMap<String, Score> = BTreeMap::new();
    for r in rows(&dir)? {
        if r.cols[1] != "compute" {
            continue;
        }
        let s = scores.entry(r.hash().to_owned()).or_default();
        let table = r.key().starts_with('t');
        if r.dir() != "r" && table {
            s.table_store = true;
            s.scatter |= r.offset().contains("ld");
        }
        if r.dir() == "r" && table && r.cols[5].starts_with("buffer_load") {
            s.table_read = true;
        }
        s.lds |= r.key() == "lds";
    }
    let mut ranked: Vec<(u32, String)> = scores
        .into_iter()
        .filter(|(h, s)| s.table_store && !captured.contains(h))
        .filter(|(h, _)| bound.as_ref().is_none_or(|b| b.contains(h)))
        .map(|(h, s)| {
            (
                2 * u32::from(s.scatter) + u32::from(s.lds) + u32::from(s.table_read),
                h,
            )
        })
        .collect();
    ranked.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let top = ranked.iter().filter(|r| r.0 == ranked[0].0).count();
    println!(
        "candidates: {} compute programs store into a table entry and were not captured{}; {} share the top score {} (scatter + LDS + table loads)",
        ranked.len(),
        if bound.is_some() {
            " (bound in the run log)"
        } else {
            ""
        },
        top,
        ranked.first().map_or(0, |r| r.0)
    );
    let picked: Vec<&String> = ranked.iter().take(max).map(|r| &r.1).collect();
    println!(
        "    first {}: {}",
        picked.len(),
        picked.iter().map(|h| &h[..8]).collect::<Vec<_>>().join(" ")
    );
    let also: Vec<String> = captured
        .iter()
        .map(|h| h[..8].to_owned())
        .chain(picked.iter().map(|h| h[..8].to_owned()))
        .collect();
    println!("VICTORY_CAPSULE_ALSO={}", also.join(","));
    // The exact way: every dispatch between the two captured ones around
    // each gap (needs the capture side to support it).
    windows.sort();
    windows.dedup();
    let w: Vec<String> = windows
        .iter()
        .map(|(a, b)| {
            format!(
                "{}..{}",
                a.as_deref().map_or("start", |h| h.get(..8).unwrap_or(h)),
                b.get(..8).unwrap_or(b)
            )
        })
        .collect();
    println!("VICTORY_CAPSULE_WINDOW={}", w.join(","));
    if ranked.len() > max {
        println!(
            "    ({} more not listed: static ranking cannot tie a writer to a buffer; a capture-side window or address watch names it exactly)",
            ranked.len() - max
        );
    }
    Ok(())
}

/// `victory dataflow extract`: every container found, one `.cdxil` file each.
pub(crate) fn extract(paths: Vec<PathBuf>, out: &Path) -> Result<()> {
    if let Err(e) = victory_core::ensure_outside_repo(out) {
        bail!("{e}");
    }
    std::fs::create_dir_all(out)?;
    let found = containers(&paths);
    let mut stages: BTreeMap<&'static str, usize> = BTreeMap::new();
    for f in &found {
        use victory_shader::HwStage::*;
        let stage = match dataflow::native_of(&f.bytes).map(|n| n.stage) {
            Ok(Cs) => "compute",
            Ok(Ps) => "pixel",
            Ok(Vs) => "vertex",
            Ok(Ms) => "mesh",
            Ok(_) | Err(_) => "other",
        };
        *stages.entry(stage).or_default() += 1;
        std::fs::write(out.join(format!("{}.{stage}.cdxil", f.hash)), &f.bytes)?;
    }
    println!(
        "{} containers written to {} ({})",
        found.len(),
        out.display(),
        stages
            .iter()
            .map(|(k, v)| format!("{v} {k}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    Ok(())
}
