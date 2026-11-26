//! Run the dispatches of a capsule through the interpreter and record what they changed.
//!
//! Every event is applied to a `capsule::State` in order. For each selected dispatch the program
//! (`pipeline.console`) runs on `CapsuleMemory` with the pipeline's `launch` parameters (and the
//! DispatchX thread counts from `host_bindings.jsonl` when the capture recorded them); afterwards
//! every 64 KiB copy piece whose hash changed becomes a `writes.idx` record and its bytes are
//! stored in `<out>/blobs`, so `capsule who-wrote` / `capsule first-diff --idx <out>/writes.idx`
//! work on interpreter results.
//!
//! `after` events: those of a selected dispatch are the reference: each piece is compared with
//! the interpreter's result (the per-dispatch verdict) and then adopted, so every dispatch is
//! judged from the captured state before it. Those of dispatches that were not run are adopted,
//! so `--dispatch S` starts from the captured state before S. `chain` keeps the comparison but
//! adopts nothing (pure interpreter chain: errors propagate to later dispatches).

use crate::access::{AccessSink, StoreHit, Tee};
use crate::census::listing;
use crate::decode;
use crate::exec::{self, Config, TraceSink};
use crate::mem::CapsuleMemory;
use crate::trace::{Header, TraceWriter};
use capsule::event::Event;
use capsule::idx::{DispatchWrites, WriteRec, WritesIdx};
use capsule::reader::Capsule;
use capsule::sidecar::{Access, HostDispatch, host_dispatches};
use capsule::state::State;
use capsule::{CHUNK, chunk_len};
use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default)]
pub struct RunOptions {
    pub from: Option<u64>,
    pub to: Option<u64>,
    /// Run only this dispatch (seq).
    pub only: Option<u64>,
    /// Write an instruction trace. With several dispatches, `<stem>.<seq>.trace` per dispatch.
    pub trace: Option<PathBuf>,
    /// Output directory for `writes.idx` and `blobs/`.
    pub out: PathBuf,
    pub cfg: Config,
    /// Continue after a dispatch fails (later results may then be wrong).
    pub keep_going: bool,
    /// Write `<out>/access.jsonl` (guest ranges each dispatch read and wrote).
    pub access: bool,
    /// Compare with `after` events but do not adopt them (pure interpreter chain).
    pub chain: bool,
    /// Record the last store to these guest ranges during dispatch `.0`.
    pub watch: Option<(u64, Vec<(u64, u64)>)>,
    /// Do not write `<out>/writes.idx` and blobs (rerun for `watch`).
    pub no_idx: bool,
}

/// Comparison of the interpreter's result with the captured `after` events of one dispatch.
#[derive(Clone, Debug, Default)]
pub struct AfterVerdict {
    pub compared: usize,
    /// Pieces without captured bytes.
    pub unknown: usize,
    /// (copy, piece index, interpreter ref, captured ref).
    pub differ: Vec<(u64, usize, String, String)>,
}

#[derive(Clone, Debug)]
pub struct DispatchResult {
    pub seq: u64,
    pub pipeline: String,
    pub groups: u64,
    /// DispatchX thread counts when the dispatch counts threads.
    pub limit: Option<[u32; 3]>,
    pub pieces_changed: usize,
    pub error: Option<String>,
    pub after: AfterVerdict,
    /// For the `watch` dispatch: last store per watched address.
    pub stores: Vec<StoreHit>,
    pub watched_stores: u64,
}

impl DispatchResult {
    /// "ok" / "DIFF" / "no-after" / "FAILED".
    pub fn verdict(&self) -> &'static str {
        if self.error.is_some() {
            "FAILED"
        } else if !self.after.differ.is_empty() {
            "DIFF"
        } else if self.after.compared == 0 {
            "no-after"
        } else {
            "ok"
        }
    }
}

fn selected(o: &RunOptions, seq: u64) -> bool {
    if let Some(s) = o.only {
        return s == seq;
    }
    o.from.is_none_or(|f| seq >= f) && o.to.is_none_or(|t| seq <= t)
}

fn snapshot(s: &State) -> Result<BTreeMap<(u64, usize), String>, String> {
    let mut m = BTreeMap::new();
    for (&id, c) in &s.copies {
        if id == capsule::DIR_COPY {
            continue;
        }
        for k in 0..c.pieces.len() {
            m.insert((id, k), s.copy_piece_ref(id, k).map_err(|e| e.0)?);
        }
    }
    Ok(m)
}

fn trace_path(base: &Path, seq: u64, many: bool) -> PathBuf {
    if !many {
        return base.to_path_buf();
    }
    let stem = base.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    base.with_file_name(format!("{stem}.{seq}.trace"))
}

/// GFX10 code of the compute program in a title shader container (the `DXIL` or `ACCC` part's
/// native program, as the translator reads it).
pub fn container_code(container: &[u8]) -> Result<Vec<u8>, String> {
    use victory_shader::{Container, FourCC, HwStage, native_programs};
    let c = Container::parse(container).map_err(|e| e.to_string())?;
    let part = c.part(FourCC::DXIL).or(c.part(FourCC::ACCC)).ok_or("container has no DXIL/ACCC part")?;
    let progs = native_programs(part.data).map_err(|e| e.to_string())?;
    let p = progs.iter().find(|p| p.stage == HwStage::Cs).or(progs.first()).ok_or("container holds no native program")?;
    Ok(p.patched_code())
}

/// The pipeline's console program as the interpreter runs it.
pub fn console_code(cap: &Capsule, s: &State, pipeline: &str) -> Result<Vec<u32>, String> {
    let p = s.pipelines.get(pipeline).ok_or_else(|| format!("unknown pipeline {pipeline}"))?;
    let bytes = cap.store.get(&p.console).map_err(|e| e.0)?;
    let mut code = if bytes.starts_with(b"DXBC") {
        decode::words_from_bytes(&container_code(&bytes).map_err(|e| format!("pipeline {pipeline}: {e}"))?)
    } else {
        decode::words_from_bytes(&bytes)
    };
    // A console container's code begins with two 12-byte marker words (VOP3 v_nop with a
    // literal) the decoder does not take: run as s_nop.
    if code.len() > 6 && code[0] >> 16 == 0xD580 && code[3] >> 16 == 0xD580 {
        for w in code.iter_mut().take(6) {
            *w = 0xBF80_0000;
        }
    }
    Ok(code)
}

struct One<'a> {
    seq: u64,
    pipeline: &'a str,
    groups: Option<[u32; 3]>,
    indirect: Option<&'a String>,
    user_data: &'a [u32],
    tables: &'a [(u32, u32)],
    host: Option<&'a HostDispatch>,
    views: &'a BTreeMap<(u32, u32), [u32; 4]>,
}

/// Execute one dispatch on `s`. Returns (groups run, thread limit).
fn run_one(
    cap: &Capsule,
    s: &mut State,
    d: &One,
    cfg: &Config,
    trace: Option<&Path>,
    acc: Option<&mut AccessSink>,
) -> Result<(u64, Option<[u32; 3]>), String> {
    let (seq, pipeline) = (d.seq, d.pipeline);
    let p = s.pipelines.get(pipeline).ok_or_else(|| format!("dispatch {seq}: unknown pipeline {pipeline}"))?.clone();
    if p.wave != 64 && p.wave != 32 {
        return Err(format!("pipeline {pipeline}: wave{} programs are not modelled", p.wave));
    }
    let launch = p.launch.clone().ok_or_else(|| format!("pipeline {pipeline}: no launch parameters recorded"))?;
    let code = console_code(cap, s, pipeline)?;
    let limit = d.host.and_then(|h| h.thread_limit());
    let groups = match (limit, d.groups, d.indirect) {
        (Some(t), _, _) => [0, 1, 2].map(|k| t[k].div_ceil(launch.threads[k].max(1))),
        (None, Some(g), _) => g,
        (None, None, Some(b)) => {
            let b = cap.store.get(b).map_err(|e| e.0)?;
            if b.len() < 12 {
                return Err(format!("dispatch {seq}: indirect blob shorter than 12 bytes"));
            }
            let w = decode::words_from_bytes(&b[..12]);
            [w[0], w[1], w[2]]
        }
        _ => return Err(format!("dispatch {seq}: no group count")),
    };
    let mut writer = match trace {
        Some(t) => {
            let f = std::fs::File::create(t).map_err(|e| format!("{}: {e}", t.display()))?;
            let h = Header { wave_size: p.wave, name: format!("{pipeline} (dispatch {seq})"), code: code.clone(), listing: listing(&code) };
            Some(TraceWriter::new(std::io::BufWriter::new(f), &h).map_err(|e| e.to_string())?)
        }
        None => None,
    };
    let mut mem = CapsuleMemory { state: s, views: d.views, tables: d.tables.to_vec() };
    let r = {
        let mut sinks: Vec<&mut dyn TraceSink> = Vec::new();
        if let Some(w) = writer.as_mut() {
            sinks.push(w);
        }
        if let Some(a) = acc {
            sinks.push(a);
        }
        let mut tee = Tee(sinks);
        let sink = if tee.0.is_empty() { None } else { Some(&mut tee as &mut dyn TraceSink) };
        exec::run_dispatch_limited(&code, &launch, d.user_data, groups, limit, p.wave == 32, &mut mem, cfg, sink).map_err(|e| e.to_string())
    };
    if let Some(w) = writer {
        w.finish().map_err(|e| e.to_string())?;
    }
    r.map(|n| (n, limit))
}

/// Run the selected dispatches; writes `<out>/writes.idx` (and `access.jsonl` with `access`).
pub fn run_capsule(dir: &Path, o: &RunOptions) -> Result<(Vec<DispatchResult>, WritesIdx), String> {
    let cap = Capsule::open(dir).map_err(|e| e.0)?;
    let evs = cap.read_events().map_err(|e| e.0)?;
    let host = host_dispatches(dir).map_err(|e| e.0)?;
    let views: BTreeMap<(u32, u32), [u32; 4]> = capsule::sidecar::views(dir)
        .map_err(|e| e.0)?
        .into_iter()
        .filter_map(|(k, v)| Some((k, v.vsharp()?)))
        .collect();
    let blobs = o.out.join("blobs");
    if !o.no_idx {
        std::fs::create_dir_all(&blobs).map_err(|e| format!("{}: {e}", blobs.display()))?;
    }
    let mut access_out = if o.access {
        std::fs::create_dir_all(&o.out).map_err(|e| format!("{}: {e}", o.out.display()))?;
        let p = o.out.join("access.jsonl");
        Some(std::io::BufWriter::new(std::fs::File::create(&p).map_err(|e| format!("{}: {e}", p.display()))?))
    } else {
        None
    };
    let many = evs.iter().filter(|r| matches!(r.ev, Event::Dispatch { .. }) && selected(o, r.seq)).count() > 1;
    let mut s = State::new(cap.store.clone());
    s.apply_after = false;
    let mut results: Vec<DispatchResult> = Vec::new();
    let mut ran: BTreeMap<u64, usize> = BTreeMap::new();
    let mut idx = WritesIdx::default();
    let mut stop = false;
    // The card's copies just before each dispatch (`before` events, written after the dispatch
    // event once their read-back lands): applied when the dispatch runs, so the interpreter
    // starts from what the card had (as the card replay does).
    let mut befores: BTreeMap<u64, Vec<(u64, &Vec<String>)>> = BTreeMap::new();
    for r in &evs {
        if let Event::Before { dispatch, copy, piece_hashes } = &r.ev {
            befores.entry(*dispatch).or_default().push((*copy, piece_hashes));
        }
    }
    for r in &evs {
        if matches!(r.ev, Event::Before { .. }) {
            continue;
        }
        if let Event::After { dispatch, copy, piece_hashes } = &r.ev {
            let res = ran.get(dispatch).copied();
            for (i, h) in piece_hashes.iter().enumerate() {
                let known = h == capsule::ZERO || s.store.contains(h);
                if let Some(ri) = res {
                    let v = &mut results[ri].after;
                    if !known {
                        v.unknown += 1;
                        continue;
                    }
                    v.compared += 1;
                    let mine = s.copy_piece_ref(*copy, i).map_err(|e| e.0)?;
                    if &mine != h {
                        v.differ.push((*copy, i, mine, h.clone()));
                    }
                }
                if known && !o.chain {
                    s.set_copy_piece(*copy, i, h).map_err(|e| e.0)?;
                }
            }
            continue;
        }
        if stop {
            if matches!(r.ev, Event::Dispatch { .. }) {
                break;
            }
            s.apply(r).map_err(|e| e.0)?;
            continue;
        }
        if let Event::Dispatch { pipeline, groups, indirect, user_data, tables, .. } = &r.ev
            && selected(o, r.seq)
        {
            if !o.chain
                && let Some(list) = befores.get(&r.seq)
            {
                for (copy, hashes) in list {
                    for (i, h) in hashes.iter().enumerate() {
                        if (h == capsule::ZERO || s.store.contains(h)) && s.copy(*copy).is_ok() {
                            let _ = s.set_copy_piece(*copy, i, h);
                        }
                    }
                }
            }
            let before = snapshot(&s)?;
            let tp = o.trace.as_ref().map(|t| trace_path(t, r.seq, many));
            let mut acc = match &o.watch {
                Some((w, ranges)) if *w == r.seq => AccessSink::watching(ranges.clone()),
                _ => AccessSink::default(),
            };
            acc.ranges = o.access;
            let use_acc = o.access || !acc.watch.is_empty();
            let one = One { seq: r.seq, pipeline, groups: *groups, indirect: indirect.as_ref(), user_data, tables, host: host.get(&r.seq), views: &views };
            let res = run_one(&cap, &mut s, &one, &o.cfg, tp.as_deref(), if use_acc { Some(&mut acc) } else { None });
            let after = snapshot(&s)?;
            let mut writes = Vec::new();
            for (&(copy, k), a) in &after {
                let b = before.get(&(copy, k)).cloned().unwrap_or_else(|| capsule::ZERO.to_string());
                if &b != a {
                    let len = chunk_len(s.copy(copy).map_err(|e| e.0)?.len, k) as u64;
                    let off = k as u64 * CHUNK as u64;
                    if a != capsule::ZERO && !o.no_idx {
                        let bytes = s.copy_read(copy, off, len).map_err(|e| e.0)?;
                        capsule::blob::write_blob(&blobs, &bytes).map_err(|e| e.0)?;
                    }
                    writes.push(WriteRec { copy, off, len, before: b, after: a.clone() });
                }
            }
            if let Some(f) = access_out.as_mut() {
                let (reads, writes) = acc.take_ranges();
                let a = Access { dispatch: r.seq, pipeline: pipeline.clone(), reads, writes };
                let line = serde_json::to_string(&a).map_err(|e| e.to_string())?;
                writeln!(f, "{line}").map_err(|e| e.to_string())?;
            }
            let (groups_run, limit) = match &res {
                Ok((n, l)) => (*n, *l),
                Err(_) => (0, host.get(&r.seq).and_then(|h| h.thread_limit())),
            };
            let failed = res.is_err();
            results.push(DispatchResult {
                seq: r.seq,
                pipeline: pipeline.clone(),
                groups: groups_run,
                limit,
                pieces_changed: writes.len(),
                error: res.err(),
                after: AfterVerdict::default(),
                stores: acc.last.into_values().collect(),
                watched_stores: acc.watched_stores,
            });
            ran.insert(r.seq, results.len() - 1);
            idx.dispatches.push(DispatchWrites { dispatch: r.seq, writes });
            if failed && !o.keep_going {
                // Still read this dispatch's after events (for the report), then stop.
                stop = true;
            }
            continue;
        }
        s.apply(r).map_err(|e| e.0)?;
    }
    if !o.no_idx {
        idx.write(&o.out.join("writes.idx")).map_err(|e| e.0)?;
    }
    if let Some(mut f) = access_out {
        f.flush().map_err(|e| e.to_string())?;
    }
    Ok((results, idx))
}
