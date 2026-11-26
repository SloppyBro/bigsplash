//! Implementations of the `capsule` CLI subcommands. Each returns its report as text so it can
//! be tested; `Outcome::differs` drives the exit code (1 = differences/problems found).

use crate::blob::BlobStore;
use crate::diff::{byte_ranges, fmt_ranges, total};
use crate::event::{Event, Record};
use crate::idx::{WriteRec, WritesIdx};
use crate::reader::Capsule;
use crate::state::State;
use crate::writer::{FORMAT_VERSION, Index};
use crate::{CHUNK, DIR_COPY, DROPPED, Result, ZERO, chunk_count, chunk_len, err, parse_u64};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Default)]
pub struct Outcome {
    pub text: String,
    pub differs: bool,
}

macro_rules! out {
    ($o:expr, $($t:tt)*) => { { let _ = writeln!($o.text, $($t)*); } };
}

fn human(n: u64) -> String {
    match n {
        n if n >= 1 << 30 => format!("{:.2} GiB", n as f64 / (1u64 << 30) as f64),
        n if n >= 1 << 20 => format!("{:.2} MiB", n as f64 / (1u64 << 20) as f64),
        n if n >= 1 << 10 => format!("{:.1} KiB", n as f64 / 1024.0),
        n => format!("{n} B"),
    }
}

/// Dispatch summary: seq -> (pipeline, list).
fn dispatch_map(events: &[Record]) -> BTreeMap<u64, (String, u64)> {
    events
        .iter()
        .filter_map(|r| match &r.ev {
            Event::Dispatch { pipeline, list, .. } => Some((r.seq, (pipeline.clone(), *list))),
            _ => None,
        })
        .collect()
}

// -------------------------------------------------------------------- ls

pub fn ls(dir: &Path) -> Result<Outcome> {
    let cap = Capsule::open(dir)?;
    let evs = cap.read_events()?;
    let mut o = Outcome::default();
    let mut kinds: BTreeMap<&str, u64> = BTreeMap::new();
    for r in &evs {
        *kinds.entry(r.ev.kind()).or_default() += 1;
    }
    out!(o, "capsule {}", dir.display());
    match (evs.first(), evs.last()) {
        (Some(f), Some(l)) => out!(o, "events: {} (seq {}..={})", evs.len(), f.seq, l.seq),
        _ => out!(o, "events: 0"),
    }
    out!(o, "index.json: {}", if cap.index().is_some() { "present" } else { "absent (capture not closed?)" });
    out!(o, "kinds: {}", kinds.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(" "));
    let (mut nb, mut stored) = (0u64, 0u64);
    if let Ok(rd) = fs::read_dir(dir.join("blobs")) {
        for e in rd.flatten() {
            nb += 1;
            stored += e.metadata().map(|m| m.len()).unwrap_or(0);
        }
    }
    let raw = cap.index().map(|i| i.blob_raw_bytes).unwrap_or(0);
    out!(o, "blobs: {nb} files, {} stored{}", human(stored), if raw > 0 { format!(", {} raw", human(raw)) } else { String::new() });
    let copies: Vec<&Record> = evs.iter().filter(|r| matches!(r.ev, Event::Copy { .. })).collect();
    if !copies.is_empty() {
        out!(o, "copies:");
        out!(o, "  {:>6} {:>14} {:>10} {:>7} {:>6}", "id", "va", "len", "chunks", "zero");
        for r in copies {
            if let Event::Copy { id, va, len, gpu, .. } = &r.ev {
                let zero = gpu.iter().filter(|c| *c == ZERO).count();
                out!(o, "  {id:>6} {va:>#14x} {len:>#10x} {:>7} {zero:>6}", chunk_count(*len));
            }
        }
    }
    let d: Vec<&Record> = evs.iter().filter(|r| matches!(r.ev, Event::Dispatch { .. })).collect();
    out!(o, "dispatches: {}", d.len());
    if !d.is_empty() {
        out!(o, "  {:>6} {:>4} {:<16} {:<16} {:>3} {:<24} {:<16} writes", "seq", "list", "pipeline", "groups", "ud", "root_views", "tables");
        for r in d {
            if let Event::Dispatch { list, pipeline, groups, indirect, user_data, root_views, tables, declared_writes } = &r.ev {
                let g = match (groups, indirect) {
                    (Some(g), _) => format!("{}x{}x{}", g[0], g[1], g[2]),
                    (None, Some(b)) => format!("indirect:{}", &b[..8.min(b.len())]),
                    _ => "?".into(),
                };
                let rv: Vec<String> = root_views
                    .iter()
                    .map(|(s, c, off)| if *c == DIR_COPY { format!("{s}:dir") } else { format!("{s}:{c}+{off:#x}") })
                    .collect();
                let tb: Vec<String> = tables.iter().map(|(h, b)| format!("{}:{b}", if *h == u32::MAX { "copies".into() } else { h.to_string() })).collect();
                let dw: Vec<String> = declared_writes.iter().map(|(c, off, len)| format!("{c}[{off:#x}+{len:#x}]")).collect();
                out!(o, "  {:>6} {list:>4} {:<16} {g:<16} {:>3} {:<24} {:<16} {}", r.seq, pipeline, user_data.len(), rv.join(","), tb.join(","), dw.join(","));
            }
        }
    }
    Ok(o)
}

// -------------------------------------------------------------------- verify

pub fn verify(dir: &Path) -> Result<Outcome> {
    let cap = Capsule::open(dir)?;
    let mut o = Outcome::default();
    let mut problems: Vec<String> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    let mut evs = Vec::new();
    for r in cap.events()? {
        match r {
            Ok(r) => evs.push(r),
            Err(e) => {
                problems.push(e.0);
                break;
            }
        }
    }
    let mut verified: HashMap<String, std::result::Result<usize, String>> = HashMap::new();
    let mut check_chunk = |r: &str, want: Option<usize>, what: &str, problems: &mut Vec<String>, dropped: &mut u64| {
        if r == ZERO || r.is_empty() {
            return;
        }
        if r == DROPPED {
            *dropped += 1;
            return;
        }
        let res = verified.entry(r.to_string()).or_insert_with(|| cap.store.verify(r).map_err(|e| e.0)).clone();
        match res {
            Err(e) => problems.push(format!("{what}: {e}")),
            Ok(n) => {
                if let Some(w) = want {
                    if n != w {
                        problems.push(format!("{what}: chunk {r} has {n} bytes, expected {w}"));
                    }
                }
            }
        }
    };
    let mut dropped = 0u64;
    let mut copies: HashMap<u64, (u64, u64, Vec<(u32, u64)>)> = HashMap::new();
    let mut pipelines = HashSet::new();
    let mut lists = HashSet::new();
    let mut dispatches = HashSet::new();
    let mut maps: Vec<(u64, u64, u32, u64)> = Vec::new();
    for r in &evs {
        let at = format!("seq {} {}", r.seq, r.ev.kind());
        let chunks_for = |chunks: &[String], len: u64, problems: &mut Vec<String>| {
            if chunks.len() != chunk_count(len) {
                problems.push(format!("{at}: {} chunks for {len:#x} bytes", chunks.len()));
            }
        };
        match &r.ev {
            Event::PageMap { va, len, section, offset, .. } => maps.push((*va, *len, *section, *offset)),
            Event::Copy { id, va, len, phys, title, gpu } => {
                for (name, list) in [("title", title), ("gpu", gpu)] {
                    if !list.is_empty() {
                        chunks_for(list, *len, &mut problems);
                    }
                    for (i, c) in list.iter().enumerate() {
                        check_chunk(c, Some(chunk_len(*len, i)), &format!("{at} {id} {name}[{i}]"), &mut problems, &mut dropped);
                    }
                }
                if !phys.is_empty() && phys.len() != chunk_count(*len) {
                    problems.push(format!("{at} {id}: {} phys entries for {} chunks", phys.len(), chunk_count(*len)));
                }
                if va + len > 1u64 << crate::VA_BITS {
                    problems.push(format!("{at} {id}: range exceeds 40-bit guest address space"));
                }
                // Copy phys list must agree with page_map where both exist.
                for (i, &(s, off)) in phys.iter().enumerate() {
                    let cva = va + i as u64 * CHUNK as u64;
                    if let Some(&(mva, _, ms, mo)) = maps.iter().rev().find(|m| cva >= m.0 && cva - m.0 < m.1) {
                        if ms != s || mo + (cva - mva) != off {
                            problems.push(format!(
                                "{at} {id}: chunk {i} phys ({s}, {off:#x}) disagrees with page_map ({ms}, {:#x})",
                                mo + (cva - mva)
                            ));
                        }
                    }
                }
                copies.insert(*id, (*va, *len, phys.clone()));
            }
            Event::Pipeline { hash, console, dxil, rootsig, .. } => {
                for (n, b) in [("console", console), ("dxil", dxil), ("rootsig", rootsig)] {
                    check_chunk(b, None, &format!("{at} {hash} {n}"), &mut problems, &mut dropped);
                }
                if dxil.is_empty() {
                    warnings.push(format!("{at} {hash}: no DXIL"));
                }
                pipelines.insert(hash.clone());
            }
            Event::Resource { id, bytes, len, .. } => {
                for (i, c) in bytes.iter().enumerate() {
                    let want = if *len > 0 { Some(chunk_len(*len, i)) } else { None };
                    check_chunk(c, want, &format!("{at} {id}[{i}]"), &mut problems, &mut dropped);
                }
            }
            Event::List { id, .. } => {
                lists.insert(*id);
            }
            Event::Dispatch { list, pipeline, groups, indirect, root_views, declared_writes, .. } => {
                if !pipelines.contains(pipeline) {
                    problems.push(format!("{at}: unknown pipeline {pipeline}"));
                }
                if !lists.contains(list) {
                    problems.push(format!("{at}: unknown list {list}"));
                }
                if groups.is_none() && indirect.is_none() {
                    problems.push(format!("{at}: neither groups nor indirect"));
                }
                if let Some(b) = indirect {
                    check_chunk(b, Some(12), &format!("{at} indirect"), &mut problems, &mut dropped);
                }
                for (slot, c, _) in root_views {
                    if *c != DIR_COPY && !copies.contains_key(c) {
                        problems.push(format!("{at}: root view {slot} names unknown copy {c}"));
                    }
                }
                for (c, off, len) in declared_writes {
                    match copies.get(c) {
                        None => problems.push(format!("{at}: declared write to unknown copy {c}")),
                        Some((_, cl, _)) if off + len > *cl => {
                            problems.push(format!("{at}: declared write {c}[{off:#x}+{len:#x}] beyond copy end"))
                        }
                        _ => {}
                    }
                }
                dispatches.insert(r.seq);
            }
            Event::CpuWrite { copy, off, len, chunks } => {
                chunks_for(chunks, *len, &mut problems);
                for (i, c) in chunks.iter().enumerate() {
                    check_chunk(c, Some(chunk_len(*len, i)), &format!("{at}[{i}]"), &mut problems, &mut dropped);
                }
                match copies.get(copy) {
                    None => problems.push(format!("{at}: unknown copy {copy}")),
                    Some((_, cl, _)) if off + len > *cl => problems.push(format!("{at}: beyond end of copy {copy}")),
                    _ => {}
                }
            }
            Event::Merge { len, chunks, .. } => {
                chunks_for(chunks, *len, &mut problems);
                for (i, c) in chunks.iter().enumerate() {
                    check_chunk(c, Some(chunk_len(*len, i)), &format!("{at}[{i}]"), &mut problems, &mut dropped);
                }
            }
            Event::Submit { list, .. } => {
                if !lists.contains(list) {
                    problems.push(format!("{at}: unknown list {list}"));
                }
            }
            Event::Texture { dispatch, piece_hashes, .. } => {
                if !dispatches.contains(dispatch) {
                    problems.push(format!("{at}: refers to unknown dispatch {dispatch}"));
                }
                for (i, h) in piece_hashes.iter().enumerate() {
                    if h != ZERO && h != DROPPED && !cap.store.contains(h) {
                        problems.push(format!("{at}: piece {i} has no blob"));
                    }
                }
            }
            Event::After { dispatch, copy, piece_hashes } | Event::Before { dispatch, copy, piece_hashes } => {
                if !dispatches.contains(dispatch) {
                    problems.push(format!("{at}: refers to unknown dispatch {dispatch}"));
                }
                match copies.get(copy) {
                    None => problems.push(format!("{at}: unknown copy {copy}")),
                    Some((_, cl, _)) => {
                        if piece_hashes.len() != chunk_count(*cl) {
                            problems.push(format!("{at}: {} pieces for copy {copy}", piece_hashes.len()));
                        }
                        for (i, h) in piece_hashes.iter().enumerate() {
                            if h != ZERO && h != DROPPED && !cap.store.contains(h) {
                                warnings.push(format!("{at}: piece {i} hash only (no blob)"));
                            } else {
                                check_chunk(h, Some(chunk_len(*cl, i)), &format!("{at}[{i}]"), &mut problems, &mut dropped);
                            }
                        }
                    }
                }
            }
            Event::HeapSlot { .. } | Event::Fence { .. } | Event::Label { .. } => {}
        }
    }
    match cap.index() {
        None => warnings.push("index.json missing".into()),
        Some(idx) => {
            if idx.events != evs.len() as u64 {
                problems.push(format!("index.json: {} events, events.jsonl has {}", idx.events, evs.len()));
            }
            if let Some(l) = evs.last() {
                if idx.last_seq != l.seq {
                    problems.push(format!("index.json: last_seq {} != {}", idx.last_seq, l.seq));
                }
            }
        }
    }
    if dropped > 0 {
        warnings.push(format!("{dropped} chunk(s) dropped by shrink (read as zero)"));
    }
    out!(o, "{} events, {} blobs checked", evs.len(), verified.len());
    for w in &warnings {
        out!(o, "warning: {w}");
    }
    for p in &problems {
        out!(o, "error: {p}");
    }
    out!(o, "{}", if problems.is_empty() { "OK" } else { "FAILED" });
    o.differs = !problems.is_empty();
    Ok(o)
}

// -------------------------------------------------------------------- shrink

/// Parse a keep-pages file: one entry per line, `#` comments. Entries: `<addr>` (the 64 KiB page
/// containing it), `<a>-<b>` (inclusive range), or `<addr>+<len>`.
pub fn parse_pages(text: &str) -> Result<BTreeSet<u64>> {
    let mut set = BTreeSet::new();
    for line in text.lines() {
        let l = line.split('#').next().unwrap().trim();
        if l.is_empty() {
            continue;
        }
        let (a, b) = if let Some((a, b)) = l.split_once('-') {
            (parse_u64(a)?, parse_u64(b)?)
        } else if let Some((a, n)) = l.split_once('+') {
            let a = parse_u64(a)?;
            (a, a + parse_u64(n)?.max(1) - 1)
        } else {
            let a = parse_u64(l)?;
            (a, a)
        };
        if b < a {
            return Err(err!("bad page range '{l}'"));
        }
        for p in (a >> 16)..=(b >> 16) {
            set.insert(p);
        }
    }
    Ok(set)
}

fn keep_range(pages: &BTreeSet<u64>, va: u64, len: u64) -> bool {
    len == 0 || pages.range((va >> 16)..=((va + len - 1) >> 16)).next().is_some()
}

fn drop_chunks(chunks: &mut [String], base_va: u64, total_len: u64, pages: &BTreeSet<u64>) -> u64 {
    let mut n = 0;
    for (i, c) in chunks.iter_mut().enumerate() {
        let va = base_va + i as u64 * CHUNK as u64;
        if c != ZERO && c != DROPPED && !keep_range(pages, va, chunk_len(total_len, i) as u64) {
            *c = DROPPED.to_string();
            n += 1;
        }
    }
    n
}

pub fn shrink(dir: &Path, out_dir: &Path, pages: &BTreeSet<u64>) -> Result<Outcome> {
    let cap = Capsule::open(dir)?;
    if out_dir.join("events.jsonl").exists() {
        return Err(err!("{} already contains a capsule", out_dir.display()));
    }
    fs::create_dir_all(out_dir.join("blobs"))?;
    let mut copy_va: HashMap<u64, u64> = HashMap::new();
    let mut lines = String::new();
    let mut refs: BTreeSet<String> = BTreeSet::new();
    let mut index = Index { format: FORMAT_VERSION, ..Default::default() };
    let mut dropped = 0;
    for r in cap.events()? {
        let mut r = r?;
        match &mut r.ev {
            Event::Copy { id, va, len, title, gpu, .. } => {
                copy_va.insert(*id, *va);
                dropped += drop_chunks(title, *va, *len, pages);
                dropped += drop_chunks(gpu, *va, *len, pages);
            }
            Event::CpuWrite { copy, off, len, chunks } => {
                let va = copy_va.get(copy).copied().unwrap_or(0) + *off;
                dropped += drop_chunks(chunks, va, *len, pages);
            }
            Event::Merge { va, len, chunks } => dropped += drop_chunks(chunks, *va, *len, pages),
            Event::After { copy, piece_hashes, .. } => {
                let va = copy_va.get(copy).copied().unwrap_or(0);
                let len = piece_hashes.len() as u64 * CHUNK as u64;
                dropped += drop_chunks(piece_hashes, va, len, pages);
            }
            _ => {}
        }
        refs.extend(r.ev.blob_refs().into_iter().map(String::from));
        lines.push_str(&serde_json::to_string(&r)?);
        lines.push('\n');
        index.events += 1;
        index.last_seq = r.seq;
        *index.kinds.entry(r.ev.kind().into()).or_default() += 1;
    }
    for h in &refs {
        let src = cap.store.path(h).ok_or_else(|| err!("blob {h} missing in source"))?;
        let dst = out_dir.join("blobs").join(format!("{h}.zst"));
        fs::copy(&src, &dst)?;
        index.blobs += 1;
        index.blob_stored_bytes += fs::metadata(&dst)?.len();
    }
    fs::write(out_dir.join("events.jsonl"), lines)?;
    fs::write(out_dir.join("index.json"), serde_json::to_string_pretty(&index)?)?;
    let mut o = Outcome::default();
    out!(o, "kept {} pages; dropped {dropped} chunk(s); {} blobs, {} stored", pages.len(), refs.len(), human(index.blob_stored_bytes));
    Ok(o)
}

// -------------------------------------------------------------------- diff / coherence

pub fn diff(a: &Path, b: &Path, at: Option<u64>) -> Result<Outcome> {
    let sa = State::at(&Capsule::open(a)?, at)?;
    let sb = State::at(&Capsule::open(b)?, at)?;
    let mut o = Outcome::default();
    let ids: BTreeSet<u64> = sa.copies.keys().chain(sb.copies.keys()).copied().collect();
    for id in ids {
        let (ca, cb) = (sa.copies.get(&id), sb.copies.get(&id));
        match (ca, cb) {
            (Some(x), Some(y)) => {
                if (x.va, x.len) != (y.va, y.len) {
                    out!(o, "copy {id}: va/len {:#x}+{:#x} vs {:#x}+{:#x}", x.va, x.len, y.va, y.len);
                    o.differs = true;
                    continue;
                }
                for (what, ba, bb) in [
                    ("gpu", sa.copy_bytes(id)?, sb.copy_bytes(id)?),
                    ("guest", sa.copy_title(id)?, sb.copy_title(id)?),
                ] {
                    let r = byte_ranges(&ba, &bb);
                    if !r.is_empty() {
                        o.differs = true;
                        out!(o, "copy {id} {what}: {} range(s), {} byte(s): {}", r.len(), total(&r), fmt_ranges(&r, 0, 8));
                        out!(o, "    guest va: {}", fmt_ranges(&r, x.va, 4));
                    }
                }
            }
            (Some(_), None) => {
                o.differs = true;
                out!(o, "copy {id}: only in {}", a.display());
            }
            (None, Some(_)) => {
                o.differs = true;
                out!(o, "copy {id}: only in {}", b.display());
            }
            _ => {}
        }
    }
    if !o.differs {
        out!(o, "no differences{}", at.map(|s| format!(" at seq {s}")).unwrap_or_default());
    }
    Ok(o)
}

/// Bug class 3: where a copy's GPU bytes disagree with guest memory.
pub fn coherence(dir: &Path, at: Option<u64>) -> Result<Outcome> {
    let s = State::at(&Capsule::open(dir)?, at)?;
    let mut o = Outcome::default();
    for (&id, c) in &s.copies {
        let r = byte_ranges(&s.copy_bytes(id)?, &s.copy_title(id)?);
        if !r.is_empty() {
            o.differs = true;
            out!(o, "copy {id}: GPU != guest in {} range(s), {} byte(s): {}", r.len(), total(&r), fmt_ranges(&r, c.va, 8));
        }
    }
    if !o.differs {
        out!(o, "all {} copies agree with guest memory", s.copies.len());
    }
    Ok(o)
}

// -------------------------------------------------------------------- aliases

pub fn aliases(dir: &Path, at: Option<u64>) -> Result<Outcome> {
    let s = State::at(&Capsule::open(dir)?, at)?;
    let mut o = Outcome::default();
    let pairs = s.aliases()?;
    for p in &pairs {
        let (ca, cb) = (s.copy(p.a)?, s.copy(p.b)?);
        out!(o, "copies {} [{:#x}+{:#x}] and {} [{:#x}+{:#x}] share physical pages:", p.a, ca.va, ca.len, p.b, cb.va, cb.len);
        for (sec, st, en) in &p.overlap {
            out!(o, "    section {sec} [{st:#x}, {en:#x}) ({})", human(en - st));
        }
    }
    if pairs.is_empty() {
        out!(o, "no aliasing copies");
    }
    o.differs = !pairs.is_empty();
    Ok(o)
}

// -------------------------------------------------------------------- who-wrote / first-diff

fn idx_store(cap: &Capsule, idx_path: &Path) -> BlobStore {
    let mut st = cap.store.clone();
    if let Some(p) = idx_path.parent() {
        st.add_dir(p.join("blobs"));
    }
    st
}

pub fn default_idx(dir: &Path) -> PathBuf {
    dir.join("writes.idx")
}

/// Parse `<addr>` or `<addr>+<len>`.
pub fn parse_addr(s: &str) -> Result<(u64, u64)> {
    match s.split_once('+') {
        Some((a, l)) => Ok((parse_u64(a)?, parse_u64(l)?.max(1))),
        None => Ok((parse_u64(s)?, 1)),
    }
}

/// Copies holding guest bytes [va, va+len): by VA range, and by physical aliasing. Value:
/// copy id -> (start, end) offsets inside the copy.
pub fn covering_copies(s: &State, va: u64, len: u64) -> Result<BTreeMap<u64, (u64, u64)>> {
    let mut targets: BTreeMap<u64, (u64, u64)> = BTreeMap::new();
    let (ps, po, _) = s.locate(va);
    for (&id, c) in &s.copies {
        if va < c.va + c.len && c.va < va + len {
            let st = va.max(c.va) - c.va;
            let en = (va + len).min(c.va + c.len) - c.va;
            targets.insert(id, (st, en));
        }
    }
    for (&id, _) in &s.copies {
        if targets.contains_key(&id) || id == DIR_COPY {
            continue;
        }
        for (sec, a, b) in s.copy_extents(id)? {
            if sec == ps && po < b && a < po + len {
                // Map the physical overlap back into copy offsets.
                let c = s.copy(id)?;
                let mut off = 0;
                while off < c.len {
                    let loc = s.locate(c.va + off);
                    if loc.0 == ps && loc.1 >= po && loc.1 < po + len {
                        targets.insert(id, (off, (off + (po + len - loc.1)).min(c.len)));
                        break;
                    }
                    off += loc.2.min(c.len - off).max(1);
                }
            }
        }
    }
    Ok(targets)
}

fn hex_words(b: &[u8]) -> String {
    b.chunks(4).map(|c| format!("{:08x}", u32::from_le_bytes([c[0], *c.get(1).unwrap_or(&0), *c.get(2).unwrap_or(&0), *c.get(3).unwrap_or(&0)]))).collect::<Vec<_>>().join(" ")
}

// -------------------------------------------------------------------- indirect (argument audit)

/// For every indirect dispatch (or only `only`): the arguments the card read, and the 12 bytes
/// at `indirect_at` (host_bindings.jsonl) in title memory, through the directory, and in every
/// copy that holds them (by VA or physical alias), with the last captured writer of each copy
/// piece before the dispatch (`captured.idx`, if written). Two copies of one address with
/// different bytes = the arguments were written into one host copy and read from another.
pub fn indirect(dir: &Path, only: Option<u64>) -> Result<Outcome> {
    let cap = Capsule::open(dir)?;
    let evs = cap.read_events()?;
    let host = crate::sidecar::host_dispatches(dir)?;
    let dmap = dispatch_map(&evs);
    let widx = WritesIdx::read(&default_captured_idx(dir)).ok();
    let mut s = State::new(cap.store.clone());
    let mut o = Outcome::default();
    let mut n = 0;
    for r in &evs {
        if let Event::Dispatch { indirect: Some(args), pipeline, .. } = &r.ev
            && only.is_none_or(|x| x == r.seq)
        {
            n += 1;
            let card = cap.store.get(args).map(|b| hex_words(&b[..b.len().min(12)])).unwrap_or_else(|e| format!("({e})"));
            out!(o, "dispatch seq={} pipeline={pipeline}: card args {card}", r.seq);
            let Some(at) = host.get(&r.seq).and_then(|h| h.indirect_at) else {
                out!(o, "  no indirect_at in host_bindings.jsonl");
                continue;
            };
            let show = |x: Result<Vec<u8>>| x.map(|b| hex_words(&b)).unwrap_or_else(|e| format!("({e})"));
            out!(o, "  at {at:#x}: title {}  directory {}", show(s.guest_read(at, 12)), show(s.gpu_read(at, 12)));
            let cov = covering_copies(&s, at, 12)?;
            if cov.is_empty() {
                out!(o, "  no copy holds it");
            }
            let mut distinct = BTreeSet::new();
            for (id, (st, en)) in &cov {
                let b = s.copy_read(*id, *st, en - st);
                if let Ok(b) = &b {
                    distinct.insert(b.clone());
                }
                let c = s.copy(*id)?;
                let writer = widx.as_ref().and_then(|w| {
                    w.dispatches
                        .iter()
                        .rev()
                        .filter(|d| d.dispatch < r.seq)
                        .find(|d| d.writes.iter().any(|x| x.copy == *id && x.off <= *st && *st < x.off + x.len))
                        .map(|d| format!("last written by seq={} {}", d.dispatch, dmap.get(&d.dispatch).map(|x| x.0.as_str()).unwrap_or("?")))
                });
                out!(o, "  copy {id} [{:#x}, +{:#x}) offset {st:#x}: {}  {}", c.va, c.len, show(b), writer.unwrap_or_else(|| "no captured writer".into()));
            }
            if distinct.len() > 1 {
                out!(o, "  -> {} copies of these bytes DISAGREE", cov.len());
                o.differs = true;
            }
        }
        s.apply(r)?;
    }
    if n == 0 {
        out!(o, "no indirect dispatch");
    }
    Ok(o)
}

pub fn who_wrote(dir: &Path, idx_path: &Path, va: u64, len: u64) -> Result<Outcome> {
    let cap = Capsule::open(dir)?;
    let evs = cap.read_events()?;
    let dmap = dispatch_map(&evs);
    let s = State::at(&cap, None)?;
    let store = idx_store(&cap, idx_path);
    let idx = WritesIdx::read(idx_path)?;
    let mut o = Outcome::default();
    let targets = covering_copies(&s, va, len)?;
    if targets.is_empty() {
        out!(o, "no copy covers guest address {va:#x}");
        return Ok(o);
    }
    for (id, (st, en)) in &targets {
        out!(o, "copy {id} bytes [{st:#x}, {en:#x}) hold guest [{va:#x}, +{len:#x})");
    }
    let mut hits = 0;
    for d in &idx.dispatches {
        for w in &d.writes {
            let Some(&(st, en)) = targets.get(&w.copy) else { continue };
            if !(w.off < en && st < w.off + w.len) {
                continue;
            }
            let (a, b) = (st.max(w.off), en.min(w.off + w.len));
            let detail = match (store.chunk(&w.before, w.len as usize), store.chunk(&w.after, w.len as usize)) {
                (Ok(x), Ok(y)) => {
                    let r = byte_ranges(&x[(a - w.off) as usize..(b - w.off) as usize], &y[(a - w.off) as usize..(b - w.off) as usize]);
                    if r.is_empty() {
                        continue;
                    }
                    format!("changed {}", fmt_ranges(&r, a, 6))
                }
                _ => "piece changed (bytes unavailable)".to_string(),
            };
            hits += 1;
            let (p, l) = dmap.get(&d.dispatch).cloned().unwrap_or_default();
            out!(o, "dispatch seq={} pipeline={p} list={l}: copy {} {detail}", d.dispatch, w.copy);
        }
    }
    if hits == 0 {
        out!(o, "no dispatch in {} wrote these bytes", idx_path.display());
    }
    o.differs = hits > 0;
    Ok(o)
}

pub enum Against {
    Idx(PathBuf),
    AfterEvents,
}

fn print_piece_diff(o: &mut Outcome, s: &State, store: &BlobStore, copy: u64, off: u64, len: u64, a: &str, b: &str) {
    let va = s.copies.get(&copy).map(|c| c.va).unwrap_or(0);
    match (store.chunk(a, len as usize), store.chunk(b, len as usize)) {
        (Ok(x), Ok(y)) => {
            let r = byte_ranges(&x, &y);
            out!(o, "  copy {copy} piece {off:#x}: {} range(s), {} byte(s): {}", r.len(), total(&r), fmt_ranges(&r, off, 8));
            out!(o, "      guest va: {}", fmt_ranges(&r, va + off, 4));
        }
        _ => out!(o, "  copy {copy} piece {off:#x}: {a} vs {b} (bytes unavailable)"),
    }
}

pub fn first_diff(dir: &Path, idx_path: &Path, against: &Against) -> Result<Outcome> {
    let cap = Capsule::open(dir)?;
    let evs = cap.read_events()?;
    let dmap = dispatch_map(&evs);
    let ours = WritesIdx::read(idx_path)?;
    let mut store = idx_store(&cap, idx_path);
    let mut o = Outcome::default();
    match against {
        Against::Idx(other) => {
            if let Some(p) = other.parent() {
                store.add_dir(p.join("blobs"));
            }
            let theirs = WritesIdx::read(other)?;
            let meta = State::at(&cap, None)?;
            let a: BTreeMap<u64, &Vec<WriteRec>> = ours.dispatches.iter().map(|d| (d.dispatch, &d.writes)).collect();
            let b: BTreeMap<u64, &Vec<WriteRec>> = theirs.dispatches.iter().map(|d| (d.dispatch, &d.writes)).collect();
            let seqs: BTreeSet<u64> = a.keys().chain(b.keys()).copied().collect();
            for seq in &seqs {
                let (Some(wa), Some(wb)) = (a.get(seq), b.get(seq)) else {
                    continue;
                };
                let ma: BTreeMap<(u64, u64), &WriteRec> = wa.iter().map(|w| ((w.copy, w.off), w)).collect();
                let mb: BTreeMap<(u64, u64), &WriteRec> = wb.iter().map(|w| ((w.copy, w.off), w)).collect();
                let keys: BTreeSet<(u64, u64)> = ma.keys().chain(mb.keys()).copied().collect();
                let mut diffs = Vec::new();
                for k in keys {
                    let (x, y) = (ma.get(&k), mb.get(&k));
                    let (ra, rb, len) = match (x, y) {
                        (Some(x), Some(y)) => (x.after.clone(), y.after.clone(), x.len),
                        (Some(x), None) => (x.after.clone(), x.before.clone(), x.len),
                        (None, Some(y)) => (y.before.clone(), y.after.clone(), y.len),
                        _ => unreachable!(),
                    };
                    if ra != rb {
                        diffs.push((k, ra, rb, len));
                    }
                }
                if !diffs.is_empty() {
                    let (p, l) = dmap.get(seq).cloned().unwrap_or_default();
                    out!(o, "first difference at dispatch seq={seq} pipeline={p} list={l}");
                    for ((c, off), ra, rb, len) in diffs {
                        print_piece_diff(&mut o, &meta, &store, c, off, len, &ra, &rb);
                    }
                    o.differs = true;
                    return Ok(o);
                }
            }
            let common = seqs.iter().filter(|s| a.contains_key(s) && b.contains_key(s)).count();
            out!(o, "no differences in {common} common dispatch(es)");
        }
        Against::AfterEvents => {
            let ran: BTreeMap<u64, &Vec<WriteRec>> = ours.dispatches.iter().map(|d| (d.dispatch, &d.writes)).collect();
            let mut s = State::new(store.clone());
            s.apply_after = false;
            let mut compared = 0;
            let mut found: Option<u64> = None;
            for r in &evs {
                if let Some(f) = found {
                    // Keep reporting only the after events of the failing dispatch.
                    match &r.ev {
                        Event::After { dispatch, .. } if *dispatch == f => {}
                        Event::Dispatch { .. } => break,
                        _ => continue,
                    }
                }
                match &r.ev {
                    Event::Dispatch { .. } => {
                        if let Some(ws) = ran.get(&r.seq) {
                            for w in ws.iter() {
                                s.set_copy_piece(w.copy, (w.off / CHUNK as u64) as usize, &w.after)?;
                            }
                        }
                        s.seq = Some(r.seq);
                    }
                    Event::After { dispatch, copy, piece_hashes } => {
                        if !ran.contains_key(dispatch) {
                            // Not replayed: adopt the captured contents.
                            for (i, h) in piece_hashes.iter().enumerate() {
                                if s.store.contains(h) {
                                    s.set_copy_piece(*copy, i, h)?;
                                }
                            }
                            continue;
                        }
                        compared += 1;
                        let clen = s.copy(*copy)?.len;
                        for (i, h) in piece_hashes.iter().enumerate() {
                            let mine = s.copy_piece_ref(*copy, i)?;
                            if &mine != h {
                                if found.is_none() {
                                    let (p, l) = dmap.get(dispatch).cloned().unwrap_or_default();
                                    out!(o, "first difference at dispatch seq={dispatch} pipeline={p} list={l} (replay vs captured after-state)");
                                    found = Some(*dispatch);
                                }
                                let off = i as u64 * CHUNK as u64;
                                print_piece_diff(&mut o, &s, &store, *copy, off, chunk_len(clen, i) as u64, &mine, h);
                            }
                        }
                    }
                    _ => s.apply(r)?,
                }
            }
            if found.is_some() {
                o.differs = true;
            } else {
                out!(o, "no differences in {compared} after-event(s) of {} replayed dispatch(es)", ran.len());
            }
        }
    }
    Ok(o)
}

// -------------------------------------------------------------------- write-index (captured)

pub fn default_captured_idx(dir: &Path) -> PathBuf {
    dir.join("captured.idx")
}

/// Frame-wide write index from the capture alone (no replay): for every dispatch that has
/// `after` events, each copy piece whose captured after-hash differs from the copy's contents
/// just before that dispatch (initial copy bytes, CPU writes, merges and earlier afters applied
/// in event order). Dispatches without any `after` event get no record, so `who-wrote --idx`
/// on this file never claims "wrote nothing" for a dispatch that was not read back.
pub fn write_index(dir: &Path, out: &Path) -> Result<Outcome> {
    let cap = Capsule::open(dir)?;
    let evs = cap.read_events()?;
    let dmap = dispatch_map(&evs);
    let mut s = State::new(cap.store.clone());
    s.apply_after = false;
    let mut recs: BTreeMap<u64, Vec<WriteRec>> = BTreeMap::new();
    let mut afters = 0u64;
    let mut missing = 0u64;
    for r in &evs {
        if let Event::After { dispatch, copy, piece_hashes } = &r.ev {
            afters += 1;
            let Ok(c) = s.copy(*copy) else {
                missing += 1;
                continue;
            };
            let (n, clen) = (c.pieces.len(), c.len);
            let ws = recs.entry(*dispatch).or_default();
            for (i, h) in piece_hashes.iter().enumerate().take(n) {
                if h == DROPPED || !(h == ZERO || s.store.contains(h)) {
                    missing += 1;
                    continue;
                }
                let before = s.copy_piece_ref(*copy, i)?;
                if &before != h {
                    ws.push(WriteRec { copy: *copy, off: i as u64 * CHUNK as u64, len: chunk_len(clen, i) as u64, before, after: h.clone() });
                    s.set_copy_piece(*copy, i, h)?;
                }
            }
            continue;
        }
        s.apply(r)?;
    }
    let idx = WritesIdx { dispatches: recs.iter().map(|(&d, w)| crate::idx::DispatchWrites { dispatch: d, writes: w.clone() }).collect() };
    idx.write(out)?;
    let mut o = Outcome::default();
    out!(o, "wrote {}: {} of {} dispatch(es) have after events ({afters} events, {missing} piece(s) without bytes)", out.display(), recs.len(), dmap.len());
    out!(o, "  {:>6} {:<18} {:>6} {:>7}  copies", "seq", "pipeline", "list", "pieces");
    for (d, ws) in &recs {
        let (p, l) = dmap.get(d).cloned().unwrap_or_default();
        let copies: BTreeSet<u64> = ws.iter().map(|w| w.copy).collect();
        let cs: Vec<String> = copies.iter().map(|c| format!("{c}")).collect();
        out!(o, "  {:>6} {:<18} {:>6} {:>7}  {}", d, p, l, ws.len(), cs.join(","));
    }
    Ok(o)
}

// -------------------------------------------------------------------- who-read (interpreter access log)

pub fn default_access(dir: &Path) -> PathBuf {
    dir.join("interp").join("access.jsonl")
}

/// Dispatches whose interpreter run read (or wrote) guest bytes [va, va+len), from the
/// `access.jsonl` that `wave_interp run --access` writes (byte-precise, every access counted,
/// also writes that left the bytes unchanged).
pub fn who_read(access_path: &Path, va: u64, len: u64) -> Result<Outcome> {
    let acc = crate::sidecar::read_access(access_path)?;
    let mut o = Outcome::default();
    let end = va + len;
    let hit = |v: &[(u64, u64)]| -> Vec<String> {
        v.iter()
            .filter(|&&(a, l)| a < end && va < a + l)
            .take(4)
            .map(|&(a, l)| format!("[{:#x}, {:#x})", a.max(va), (a + l).min(end)))
            .collect()
    };
    let mut n = 0;
    for a in &acc {
        let (r, w) = (hit(&a.reads), hit(&a.writes));
        if r.is_empty() && w.is_empty() {
            continue;
        }
        n += 1;
        let mut line = format!("dispatch seq={} pipeline={}:", a.dispatch, a.pipeline);
        if !r.is_empty() {
            line += &format!(" read {}", r.join(" "));
        }
        if !w.is_empty() {
            line += &format!(" wrote {}", w.join(" "));
        }
        out!(o, "{line}");
    }
    if n == 0 {
        out!(o, "none of the {} interpreted dispatch(es) in {} accessed [{va:#x}, +{len:#x})", acc.len(), access_path.display());
    }
    o.differs = n > 0;
    Ok(o)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::idx::DispatchWrites;
    use crate::synth;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("capsule_tools_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        d
    }

    /// Build the writes.idx a correct replay of the synth capsule would produce, optionally
    /// corrupting one byte of the `combine` result.
    fn synth_idx(dir: &Path, cap_dir: &Path, corrupt: bool) -> PathBuf {
        fs::create_dir_all(dir.join("blobs")).unwrap();
        let cap = Capsule::open(cap_dir).unwrap();
        let evs = cap.read_events().unwrap();
        let e = synth::expected();
        let mut s = State::new(cap.store.clone());
        s.apply_after = false;
        let mut idx = WritesIdx::default();
        let mut k = 0;
        for r in &evs {
            if let Event::Dispatch { .. } = r.ev {
                let (copy, mut bytes) = match k {
                    0 => (synth::COPY_B, e.b_fill.clone()),
                    1 => (synth::COPY_C, e.c_combine.clone()),
                    _ => (synth::COPY_B, e.b_prefix.clone()),
                };
                if corrupt && k == 1 {
                    bytes[0x20] ^= 0xff;
                }
                let mut writes = vec![];
                let before = s.copy_bytes(copy).unwrap();
                for (i, (pb, pa)) in before.chunks(CHUNK).zip(bytes.chunks(CHUNK)).enumerate() {
                    if pb != pa {
                        let after = crate::blob::write_chunks(&dir.join("blobs"), pa).unwrap().remove(0);
                        writes.push(WriteRec {
                            copy,
                            off: (i * CHUNK) as u64,
                            len: pa.len() as u64,
                            before: crate::chunk_ref(pb),
                            after,
                        });
                    }
                }
                s.copy_write(copy, 0, &bytes).unwrap();
                idx.dispatches.push(DispatchWrites { dispatch: r.seq, writes });
                k += 1;
            } else {
                s.apply(r).unwrap();
            }
        }
        let p = dir.join("writes.idx");
        idx.write(&p).unwrap();
        p
    }

    #[test]
    fn synth_end_to_end_tools() {
        let root = tmp("e2e");
        let cap = root.join("cap");
        let info = synth::write(&cap, &Default::default()).unwrap();
        let v = verify(&cap).unwrap();
        assert!(!v.differs, "{}", v.text);
        let l = ls(&cap).unwrap().text;
        assert!(l.contains("dispatches: 3"), "{l}");
        let a = aliases(&cap, None).unwrap();
        assert!(a.text.contains("copies 1 ") && a.text.contains("and 5 "), "{}", a.text);

        let good = synth_idx(&root.join("good"), &cap, false);
        let bad = synth_idx(&root.join("bad"), &cap, true);
        let fd = first_diff(&cap, &good, &Against::AfterEvents).unwrap();
        assert!(!fd.differs, "{}", fd.text);
        let fd = first_diff(&cap, &bad, &Against::AfterEvents).unwrap();
        assert!(fd.differs);
        let combine_seq = info.dispatches[1].2;
        assert!(fd.text.contains(&format!("seq={combine_seq}")), "{}", fd.text);
        assert!(fd.text.contains("[0x20, 0x21)"), "{}", fd.text);
        let fd = first_diff(&cap, &good, &Against::Idx(bad.clone())).unwrap();
        assert!(fd.differs && fd.text.contains(&format!("seq={combine_seq}")), "{}", fd.text);
        assert!(fd.text.contains("guest va: [0x1000030020, 0x1000030021)"), "{}", fd.text);

        // who-wrote: C[3] was written by combine only; B[0x1000] by prefix.
        let w = who_wrote(&cap, &good, synth::VA_C + 12, 4).unwrap();
        assert!(w.text.contains(&format!("seq={combine_seq}")) && w.differs, "{}", w.text);
        let w = who_wrote(&cap, &good, synth::VA_B + 0x4000, 4).unwrap();
        assert!(w.text.contains(&format!("seq={}", info.dispatches[2].2)), "{}", w.text);
        assert!(!w.text.contains(&format!("seq={}", info.dispatches[0].2)), "{}", w.text);

        // write-index from the captured after events = the correct replay's index.
        let ci = root.join("captured.idx");
        let wi = write_index(&cap, &ci).unwrap();
        assert!(wi.text.contains("3 of 3 dispatch"), "{}", wi.text);
        let (a, b) = (WritesIdx::read(&ci).unwrap(), WritesIdx::read(&good).unwrap());
        assert_eq!(a, b);
        let w = who_wrote(&cap, &ci, synth::VA_C + 12, 4).unwrap();
        assert!(w.text.contains(&format!("seq={combine_seq}")) && w.differs, "{}", w.text);

        // coherence: the alias copy never got the CPU write.
        let c = coherence(&cap, None).unwrap();
        assert!(c.differs && c.text.contains("copy 5"), "{}", c.text);

        // shrink to B's page only: A's chunks become "-" and verify still passes (with warning).
        let small = root.join("small");
        let pages = parse_pages("0x1000020000 # B\n").unwrap();
        let s = shrink(&cap, &small, &pages).unwrap();
        assert!(s.text.contains("dropped"), "{}", s.text);
        let v = verify(&small).unwrap();
        assert!(!v.differs && v.text.contains("dropped by shrink"), "{}", v.text);
        let d = diff(&cap, &small, Some(info.dispatches[0].2)).unwrap();
        assert!(d.differs && d.text.contains("copy 1 gpu") && !d.text.contains("copy 2"), "{}", d.text);
        let d = diff(&cap, &cap, None).unwrap();
        assert!(!d.differs);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn pages_file() {
        let p = parse_pages("0x10000\n0x20000-0x3ffff\n0x50000+0x10001 # two pages\n").unwrap();
        assert_eq!(p.into_iter().collect::<Vec<_>>(), vec![1, 2, 3, 5, 6]);
        assert_eq!(parse_addr("0x10+4").unwrap(), (16, 4));
    }
}
