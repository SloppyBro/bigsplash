//! `wave_interp diff`: run dispatches in the interpreter, compare them with a reference (the
//! capture's `after` events or a GPU replay's `writes.idx`), and explain the first divergence
//! down to the instruction: for the first differing words, the interpreter value, the reference
//! value and the last interpreter store that wrote the word (pc, disassembly, group, wave, lane).
//!
//! `wave_interp regress`: the same verdicts for a set of capsules, compared with a saved
//! baseline (regression/fix list) after a translator or interpreter change.

use crate::census::listing;
use crate::run::{DispatchResult, RunOptions, console_code, run_capsule};
use capsule::blob::BlobStore;
use capsule::diff::byte_ranges;
use capsule::event::Event;
use capsule::idx::{WriteRec, WritesIdx};
use capsule::reader::Capsule;
use capsule::state::State;
use capsule::{CHUNK, chunk_len};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub enum Against {
    AfterEvents,
    /// A GPU replay's `writes.idx` (its blobs next to it).
    Idx(PathBuf),
}

#[derive(Clone, Debug)]
pub struct DiffOptions {
    pub run: RunOptions,
    pub against: Against,
    /// Differing words to explain.
    pub words: usize,
}

/// One differing piece: (copy, piece index, interpreter ref, reference ref).
type PieceDiff = (u64, usize, String, String);

macro_rules! out {
    ($o:expr, $($t:tt)*) => { { let _ = writeln!($o, $($t)*); } };
}

fn copy_vas(evs: &[capsule::event::Record]) -> BTreeMap<u64, (u64, u64)> {
    evs.iter()
        .filter_map(|r| match &r.ev {
            Event::Copy { id, va, len, .. } => Some((*id, (*va, *len))),
            _ => None,
        })
        .collect()
}

/// First dispatch (in run order) whose pieces differ from the replay idx.
fn first_idx_diff(results: &[DispatchResult], ours: &WritesIdx, theirs: &WritesIdx) -> Option<(u64, Vec<PieceDiff>)> {
    let b: BTreeMap<u64, &Vec<WriteRec>> = theirs.dispatches.iter().map(|d| (d.dispatch, &d.writes)).collect();
    for r in results {
        let Some(wa) = ours.get(r.seq).map(|d| &d.writes) else { continue };
        let Some(wb) = b.get(&r.seq) else { continue };
        let ma: BTreeMap<(u64, u64), &WriteRec> = wa.iter().map(|w| ((w.copy, w.off), w)).collect();
        let mb: BTreeMap<(u64, u64), &WriteRec> = wb.iter().map(|w| ((w.copy, w.off), w)).collect();
        let keys: BTreeSet<(u64, u64)> = ma.keys().chain(mb.keys()).copied().collect();
        let mut d = Vec::new();
        for k in keys {
            let (mine, refr) = match (ma.get(&k), mb.get(&k)) {
                (Some(x), Some(y)) => (x.after.clone(), y.after.clone()),
                (Some(x), None) => (x.after.clone(), x.before.clone()),
                (None, Some(y)) => (y.before.clone(), y.after.clone()),
                _ => continue,
            };
            if mine != refr {
                d.push((k.0, (k.1 / CHUNK as u64) as usize, mine, refr));
            }
        }
        if !d.is_empty() {
            return Some((r.seq, d));
        }
    }
    None
}

fn u32_at(b: &[u8], off: usize) -> u32 {
    let mut w = [0u8; 4];
    for (i, x) in w.iter_mut().enumerate() {
        *x = b.get(off + i).copied().unwrap_or(0);
    }
    u32::from_le_bytes(w)
}

pub fn verdict_table(o: &mut String, results: &[DispatchResult]) {
    out!(o, "{:>8}  {:<18} {:>8} {:<14} {:>6} {:>9}  verdict", "seq", "pipeline", "groups", "threads", "pieces", "after");
    for r in results {
        let lim = r.limit.map(|l| format!("{}x{}x{}", l[0], l[1], l[2])).unwrap_or_else(|| "-".into());
        let af = format!("{}/{}", r.after.compared - r.after.differ.len().min(r.after.compared), r.after.compared);
        let mut v = r.verdict().to_string();
        if let Some(e) = &r.error {
            v = format!("FAILED: {e}");
        }
        out!(o, "{:>8}  {:<18} {:>8} {:<14} {:>6} {:>9}  {v}", r.seq, r.pipeline, r.groups, lim, r.pieces_changed, af);
        // Views of one resource repeat the same texel note: show each text once, at most 6.
        let mut seen = std::collections::BTreeSet::new();
        let mut shown = 0;
        for n in &r.after.notes {
            let key = n.split_once(": ").map(|(_, t)| t).unwrap_or(n);
            if !seen.insert(key.to_string()) {
                continue;
            }
            if shown == 6 {
                out!(o, "          ... ({} notes)", r.after.notes.len());
                break;
            }
            shown += 1;
            out!(o, "          {n}");
        }
    }
}

/// Returns (report, differs).
pub fn interp_diff(dir: &Path, o: &DiffOptions) -> Result<(String, bool), String> {
    let mut rep = String::new();
    let (results, ours) = run_capsule(dir, &o.run)?;
    verdict_table(&mut rep, &results);
    let cap = Capsule::open(dir).map_err(|e| e.0)?;
    let evs = cap.read_events().map_err(|e| e.0)?;
    let vas = copy_vas(&evs);
    let mut store: BlobStore = cap.store.clone();
    store.add_dir(o.run.out.join("blobs"));
    let first = match &o.against {
        Against::AfterEvents => results.iter().find(|r| r.error.is_some() || !r.after.differ.is_empty()).map(|r| (r.seq, r.after.differ.clone())),
        Against::Idx(p) => {
            if let Some(d) = p.parent() {
                store.add_dir(d.join("blobs"));
            }
            let theirs = WritesIdx::read(p).map_err(|e| e.0)?;
            let failed = results.iter().position(|r| r.error.is_some());
            let fd = first_idx_diff(&results, &ours, &theirs);
            match (failed, fd) {
                (Some(i), Some((s, d))) if s < results[i].seq => Some((s, d)),
                (Some(i), _) => Some((results[i].seq, vec![])),
                (None, fd) => fd,
            }
        }
    };
    let Some((seq, pieces)) = first else {
        let what = match &o.against {
            Against::AfterEvents => "captured after events".to_string(),
            Against::Idx(p) => p.display().to_string(),
        };
        out!(rep, "no divergence: {} dispatch(es) agree with {what}", results.len());
        return Ok((rep, false));
    };
    let r = results.iter().find(|r| r.seq == seq).unwrap();
    out!(rep, "\nFIRST DIVERGENT DISPATCH seq={seq} pipeline={} groups={}", r.pipeline, r.groups);
    if let Some(e) = &r.error {
        out!(rep, "  interpreter failed: {e}");
        if pieces.is_empty() {
            return Ok((rep, true));
        }
    }
    // Differing words (guest VA, interpreter value, reference value).
    let mut words: Vec<(u64, u32, u32)> = Vec::new();
    let mut nbytes = 0u64;
    for (copy, i, mine, refr) in &pieces {
        let (va, clen) = vas.get(copy).copied().unwrap_or((0, CHUNK as u64 * (*i as u64 + 1)));
        let len = chunk_len(clen, *i);
        let off = *i as u64 * CHUNK as u64;
        let (a, b) = match (store.chunk(mine, len), store.chunk(refr, len)) {
            (Ok(a), Ok(b)) => (a, b),
            _ => {
                out!(rep, "  copy {copy} piece {off:#x}: bytes unavailable ({mine} vs {refr})");
                continue;
            }
        };
        let rs = byte_ranges(&a, &b);
        let n: u64 = rs.iter().map(|(x, y)| y - x).sum();
        nbytes += n;
        out!(rep, "  copy {copy} piece {off:#x} (guest {:#x}): {} range(s), {n} byte(s)", va + off, rs.len());
        for &(x, y) in &rs {
            let mut w = x & !3;
            while w < y && words.len() < o.words {
                words.push((va + off + w, u32_at(&a, w as usize), u32_at(&b, w as usize)));
                w += 4;
            }
        }
    }
    if words.is_empty() {
        return Ok((rep, true));
    }
    // Rerun up to the divergent dispatch, watching the differing words.
    let mut ro = o.run.clone();
    if ro.only != Some(seq) {
        ro.only = None;
        ro.to = Some(seq);
    }
    ro.watch = Some((seq, words.iter().map(|&(va, ..)| (va, va + 4)).collect()));
    ro.no_idx = true;
    ro.access = false;
    ro.trace = None;
    ro.keep_going = true;
    let (rr, _) = run_capsule(dir, &ro)?;
    let w = rr.iter().find(|x| x.seq == seq).ok_or("rerun lost the divergent dispatch")?;
    let st = State::at(&cap, Some(seq)).map_err(|e| e.0)?;
    let code = console_code(&cap, &st, &r.pipeline).unwrap_or_default();
    let lst: BTreeMap<u32, String> = listing(&code).into_iter().collect();
    let tg = st.pipelines.get(&r.pipeline).and_then(|p| p.launch.clone()).map(|l| l.threads).unwrap_or([64, 1, 1]);
    let sink = crate::access::AccessSink { last: w.stores.iter().map(|h| (h.addr, h.clone())).collect(), ..Default::default() };
    out!(rep, "  {nbytes} byte(s) differ; first {} word(s) [interp vs reference], last interpreter store ({} store(s) hit them):", words.len(), w.watched_stores);
    for (va, mine, refr) in &words {
        let who = match sink.writer_of(*va) {
            Some(h) => {
                let t = h.group[0] as u64 * tg[0] as u64 + h.wave as u64 * 64 + h.lane as u64;
                let lane = if h.lane == 255 { "scalar".to_string() } else { format!("lane {} (thread x {t})", h.lane) };
                format!(
                    "pc {:#06x} `{}` group ({},{},{}) wave {} {lane} visit {}{}",
                    h.pc,
                    lst.get(&h.pc).map(|s| s.as_str()).unwrap_or("?"),
                    h.group[0],
                    h.group[1],
                    h.group[2],
                    h.wave,
                    h.visit,
                    if h.atomic { " (atomic)" } else { "" }
                )
            }
            None => "no interpreter store (the reference wrote it, the interpreter did not)".to_string(),
        };
        out!(rep, "    {va:#x}: {mine:#010x} vs {refr:#010x}  {who}");
    }
    Ok((rep, true))
}

// -------------------------------------------------------------------- regress

/// One verdict line of a baseline file: `<capsule>\t<seq>\t<pipeline>\t<verdict>`.
fn baseline_key(cap: &str, seq: u64) -> String {
    format!("{cap}\t{seq}")
}

pub struct RegressOptions {
    pub capsules: Vec<PathBuf>,
    pub run: RunOptions,
    pub baseline: Option<PathBuf>,
    pub save: Option<PathBuf>,
}

/// Returns (report, regressions or failures found).
pub fn regress(o: &RegressOptions) -> Result<(String, bool), String> {
    let mut rep = String::new();
    let mut lines: Vec<String> = Vec::new();
    let mut now: BTreeMap<String, (String, String)> = BTreeMap::new();
    out!(rep, "{:<40} {:>5} {:>5} {:>5} {:>8} {:>6} {:>7}  first problem", "capsule", "disp", "ok", "DIFF", "no-after", "FAILED", "secs");
    for c in &o.capsules {
        let t0 = std::time::Instant::now();
        let mut ro = o.run.clone();
        ro.out = c.join("interp");
        ro.keep_going = true;
        let name = c.display().to_string();
        let (res, _) = match run_capsule(c, &ro) {
            Ok(x) => x,
            Err(e) => {
                out!(rep, "{name:<40} error: {e}");
                continue;
            }
        };
        let cnt = |v: &str| res.iter().filter(|r| r.verdict() == v).count();
        let first = res.iter().find(|r| matches!(r.verdict(), "DIFF" | "FAILED")).map(|r| match &r.error {
            Some(e) => format!("seq {} FAILED: {}", r.seq, e.chars().take(80).collect::<String>()),
            None => format!("seq {} {} piece(s) differ", r.seq, r.after.differ.len()),
        });
        out!(
            rep,
            "{name:<40} {:>5} {:>5} {:>5} {:>8} {:>6} {:>7.1}  {}",
            res.len(),
            cnt("ok"),
            cnt("DIFF"),
            cnt("no-after"),
            cnt("FAILED"),
            t0.elapsed().as_secs_f64(),
            first.unwrap_or_default()
        );
        for r in &res {
            lines.push(format!("{name}\t{}\t{}\t{}", r.seq, r.pipeline, r.verdict()));
            now.insert(baseline_key(&name, r.seq), (r.pipeline.clone(), r.verdict().to_string()));
        }
    }
    let mut bad = now.values().any(|(_, v)| v == "DIFF" || v == "FAILED");
    if let Some(b) = &o.baseline {
        let text = std::fs::read_to_string(b).map_err(|e| format!("{}: {e}", b.display()))?;
        let mut old: BTreeMap<String, (String, String)> = BTreeMap::new();
        for l in text.lines() {
            let f: Vec<&str> = l.split('\t').collect();
            if f.len() == 4 {
                old.insert(format!("{}\t{}", f[0], f[1]), (f[2].to_string(), f[3].to_string()));
            }
        }
        let rank = |v: &str| match v {
            "ok" => 2,
            "no-after" => 1,
            _ => 0,
        };
        let (mut worse, mut better) = (Vec::new(), Vec::new());
        for (k, (p, v)) in &now {
            if let Some((_, ov)) = old.get(k) {
                if rank(v) < rank(ov) {
                    worse.push(format!("  {} {p}: {ov} -> {v}", k.replace('\t', " seq ")));
                } else if rank(v) > rank(ov) || (ov != v && v == "ok") {
                    better.push(format!("  {} {p}: {ov} -> {v}", k.replace('\t', " seq ")));
                }
            }
        }
        out!(rep, "\nvs baseline {}: {} regression(s), {} fix(es)", b.display(), worse.len(), better.len());
        for l in worse.iter().chain(better.iter()) {
            out!(rep, "{l}");
        }
        bad = !worse.is_empty();
    }
    if let Some(s) = &o.save {
        std::fs::write(s, lines.join("\n") + "\n").map_err(|e| format!("{}: {e}", s.display()))?;
        out!(rep, "saved {} verdict(s) to {}", lines.len(), s.display());
    }
    Ok((rep, bad))
}
