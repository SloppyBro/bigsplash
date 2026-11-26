//! The replay engine: uploads the start state, runs the dispatches of the selected range on a
//! D3D12 device and compares the results with the capsule's `after` events.

use crate::args::Options;
use crate::d3d::{self, Gpu, ID3D12PipelineState, ID3D12Resource, ID3D12RootSignature, ResState};
use crate::plan::{self, Binding, DescSpec, HeapLayout, RootParam, ViewKind, ViewTarget};
use capsule::{CHUNK, Capsule, DIR_COPY, DispatchWrites, Event, Record, Result, State, WritesIdx, chunk_len, err};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ffi::c_void;
use std::path::PathBuf;
use std::rc::Rc;
use windows::Win32::Graphics::Direct3D12::{
    D3D12_CPU_DESCRIPTOR_HANDLE, D3D12_GPU_DESCRIPTOR_HANDLE, D3D12_RESOURCE_STATE_VERTEX_AND_CONSTANT_BUFFER, ID3D12DescriptorHeap,
    ID3D12QueryHeap,
};

/// Upload batches are flushed once this many bytes are pending.
const UPLOAD_FLUSH: u64 = 256 << 20;
/// Largest single upload buffer.
const UPLOAD_SPLIT: usize = 32 << 20;

#[derive(Clone, Debug, Default)]
pub struct Summary {
    pub adapter: String,
    /// Dispatches executed (first run).
    pub dispatches: usize,
    pub mismatches: usize,
    pub races: usize,
    pub errors: usize,
    pub idx_path: Option<PathBuf>,
    /// Everything that was printed to stdout.
    pub text: String,
}

impl Summary {
    pub fn exit_code(&self) -> i32 {
        if self.errors > 0 {
            2
        } else if self.mismatches > 0 || self.races > 0 {
            1
        } else {
            0
        }
    }
}

struct Pipe {
    rs: ID3D12RootSignature,
    pso: ID3D12PipelineState,
    params: Vec<RootParam>,
}

struct Buf {
    res: ID3D12Resource,
    size: u64,
    rb: Option<ID3D12Resource>,
    state: ResState,
}

struct Pending {
    k: u32,
    line: String,
}

/// Per-dispatch copy piece refs of one pass (for --twice).
type PassRefs = Vec<(u64, BTreeMap<u64, Vec<String>>)>;

struct Engine {
    cap: Capsule,
    gpu: Gpu,
    layout: HeapLayout,
    bufs: BTreeMap<u64, Buf>,
    dir: Option<Buf>,
    dir_cur: BTreeMap<u64, [u32; 2]>,
    heap: ID3D12DescriptorHeap,
    inc: u32,
    pipes: HashMap<String, std::result::Result<Rc<Pipe>, String>>,
    overrides: HashMap<String, Vec<u8>>,
    after: BTreeMap<u64, Vec<(u64, Vec<String>)>>,
    ts: Option<(ID3D12QueryHeap, ID3D12Resource, u32)>,
    ts_pending: Option<(u32, u32)>,
    times: HashMap<u32, f64>,
    pending: Vec<Pending>,
    pending_upload: u64,
    warned: BTreeSet<String>,
    quiet: bool,
    sum: Summary,
}

/// Replay according to `opts`, printing progress to stdout.
pub fn run(opts: &Options) -> Result<Summary> {
    let cap = Capsule::open(&opts.capsule)?;
    let events = cap.read_events()?;
    let from = match opts.from {
        Some(f) => f,
        None => events.iter().find(|r| matches!(r.ev, Event::Dispatch { .. })).map(|r| r.seq).unwrap_or(0),
    };
    let to = opts.to.unwrap_or(u64::MAX);
    let range: Vec<Record> = events.iter().filter(|r| r.seq >= from && r.seq <= to).cloned().collect();
    let n_dispatch = range.iter().filter(|r| matches!(r.ev, Event::Dispatch { .. })).count();

    let mut after: BTreeMap<u64, Vec<(u64, Vec<String>)>> = BTreeMap::new();
    for r in &events {
        if let Event::After { dispatch, copy, piece_hashes } = &r.ev {
            after.entry(*dispatch).or_default().push((*copy, piece_hashes.clone()));
        }
    }

    let mut overrides = HashMap::new();
    for (h, f) in &opts.overrides {
        let b = std::fs::read(f).map_err(|e| err!("--override {h}: {}: {e}", f.display()))?;
        overrides.insert(h.clone(), b);
    }

    // Everything the range can touch: copies and heap slots of the start state plus those
    // created inside the range.
    let start = start_state(&cap, from)?;
    let mut sizes: BTreeMap<u64, u64> = start.copies.iter().map(|(id, c)| (*id, c.len)).collect();
    let mut slots: BTreeSet<(u32, u32)> = start.heap.keys().copied().collect();
    let mut needs_dir = false;
    let mut pipelines: BTreeSet<&str> = start.pipelines.keys().map(|s| s.as_str()).collect();
    for r in &range {
        match &r.ev {
            Event::Copy { id, len, .. } => {
                let s = sizes.entry(*id).or_insert(0);
                *s = (*s).max(*len);
            }
            Event::HeapSlot { heap, slot, .. } => {
                slots.insert((*heap, *slot));
            }
            Event::Pipeline { hash, .. } => {
                pipelines.insert(hash);
            }
            Event::Dispatch { root_views, .. } => needs_dir |= root_views.iter().any(|v| v.1 == DIR_COPY),
            _ => {}
        }
    }
    let layout = HeapLayout::new(sizes.keys().copied(), slots.iter().copied());
    let unknown: Vec<String> = overrides.keys().filter(|h| !pipelines.contains(h.as_str())).cloned().collect();
    drop(start);

    let gpu = Gpu::new(&d3d::DeviceOptions { warp: opts.warp, adapter: opts.adapter, debug_layer: opts.debug_layer })?;
    let mut bufs = BTreeMap::new();
    for (id, len) in &sizes {
        let size = plan::buffer_size(*len);
        let res = gpu.default_buffer(size).map_err(|e| err!("copy {id} ({len} bytes): {e}"))?;
        bufs.insert(*id, Buf { res, size, rb: None, state: d3d::STATE_COMMON });
    }
    let dir = if needs_dir {
        let res = gpu.default_buffer(plan::DIR_BYTES).map_err(|e| {
            err!("cannot allocate the {} MiB guest-address directory buffer: {e}", plan::DIR_BYTES >> 20)
        })?;
        Some(Buf { res, size: plan::DIR_BYTES, rb: None, state: d3d::STATE_COMMON })
    } else {
        None
    };
    let (heap, inc) = gpu.descriptor_heap(layout.total)?;
    let ts_cap = (n_dispatch as u32).saturating_mul(2).max(2);
    let ts = match gpu.timestamp_heap(ts_cap) {
        Some(h) => Some((h, gpu.readback_buffer(ts_cap as u64 * 8)?, ts_cap)),
        None => None,
    };
    let mut e = Engine {
        cap,
        gpu,
        layout,
        bufs,
        dir,
        dir_cur: BTreeMap::new(),
        heap,
        inc,
        pipes: HashMap::new(),
        overrides,
        after,
        ts,
        ts_pending: None,
        times: HashMap::new(),
        pending: Vec::new(),
        pending_upload: 0,
        warned: BTreeSet::new(),
        quiet: false,
        sum: Summary::default(),
    };
    e.sum.adapter = e.gpu.adapter_name.clone();
    let to_s = if to == u64::MAX { "end".to_string() } else { to.to_string() };
    let mode = if opts.twice {
        "twice"
    } else if opts.strict {
        "strict"
    } else {
        "batched"
    };
    e.say(format!(
        "replaying {} on '{}' ({mode}): {n_dispatch} dispatch(es) in seq [{from}, {to_s}], {} copies, {} descriptors{}",
        opts.capsule.display(),
        e.sum.adapter,
        e.layout.copy_ids.len(),
        e.layout.total,
        if needs_dir { ", directory buffer" } else { "" }
    ));
    for h in unknown {
        e.warn(format!("--override {h}: no such pipeline in the replayed range"));
    }

    let strict = opts.strict_readback();
    let blob_dir = opts.out_dir().join("blobs");
    if opts.strict_readback() {
        std::fs::create_dir_all(&blob_dir).map_err(|er| err!("{}: {er}", blob_dir.display()))?;
    }
    let (refs1, idx) = e.run_pass(&range, from, strict, Some(&blob_dir))?;
    if let Some(idx) = idx {
        let p = opts.out_dir().join("writes.idx");
        idx.write(&p).map_err(|er| err!("{}: {er}", p.display()))?;
        e.say(format!("wrote {} ({} dispatch record(s))", p.display(), idx.dispatches.len()));
        e.sum.idx_path = Some(p);
    }
    if opts.twice {
        e.say("second run from the same start state".to_string());
        e.quiet = true;
        let (refs2, _) = e.run_pass(&range, from, true, None)?;
        e.quiet = false;
        e.compare_runs(&refs1, &refs2);
        if e.sum.races == 0 {
            e.say(format!("no differences between the two runs ({} dispatch(es))", refs1.len()));
        }
    }
    e.say(format!(
        "done: {} dispatch(es), {} mismatch(es), {} race(s), {} error(s)",
        e.sum.dispatches, e.sum.mismatches, e.sum.races, e.sum.errors
    ));
    Ok(std::mem::take(&mut e.sum))
}

fn start_state(cap: &Capsule, from: u64) -> Result<State> {
    if from == 0 { Ok(State::new(cap.store.clone())) } else { State::at(cap, Some(from - 1)) }
}

fn groups_str(g: [u32; 3]) -> String {
    format!("{}x{}x{}", g[0], g[1], g[2])
}

impl Engine {
    fn say(&mut self, s: String) {
        println!("{s}");
        self.sum.text.push_str(&s);
        self.sum.text.push('\n');
    }

    fn warn(&mut self, s: String) {
        if self.warned.insert(s.clone()) {
            self.say(format!("warning: {s}"));
        }
    }

    fn error(&mut self, s: String) {
        self.sum.errors += 1;
        self.say(format!("ERROR {s}"));
    }

    // ------------------------------------------------------------------ GPU state

    fn set_state(barriers: &mut Vec<windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_BARRIER>, b: &mut Buf, s: ResState) {
        if b.state != s {
            barriers.push(d3d::transition(&b.res, b.state, s));
            b.state = s;
        }
    }

    /// Close, execute, wait; then collect timestamps and print pending batched dispatch lines.
    fn flush(&mut self) -> Result<()> {
        if let (Some((h, rb, _)), Some((lo, hi))) = (&self.ts, self.ts_pending) {
            self.gpu.resolve_timestamps(h, lo, hi - lo, rb);
        }
        self.gpu.flush()?;
        self.pending_upload = 0;
        for b in self.bufs.values_mut().chain(self.dir.as_mut()) {
            b.state = d3d::STATE_COMMON;
        }
        if let (Some((_, rb, cap)), Some((lo, hi))) = (&self.ts, self.ts_pending.take()) {
            let raw = self.gpu.read(rb, *cap as usize * 8)?;
            let t = |i: u32| u64::from_le_bytes(raw[i as usize * 8..i as usize * 8 + 8].try_into().unwrap());
            let mut k = lo;
            while k + 1 < hi {
                let ms = t(k + 1).wrapping_sub(t(k)) as f64 * 1000.0 / self.gpu.timestamp_freq as f64;
                self.times.insert(k / 2, ms);
                k += 2;
            }
        }
        for p in std::mem::take(&mut self.pending) {
            let ms = self.times.get(&p.k).map(|m| format!("{m:.3}ms")).unwrap_or_else(|| "-".into());
            let line = p.line.replace("{ms}", &ms);
            self.say(line);
        }
        Ok(())
    }

    /// Record an upload of `bytes` into copy `id` at `off`.
    fn write_copy(&mut self, id: u64, off: u64, bytes: &[u8]) -> Result<()> {
        let mut bar = Vec::new();
        let b = self.bufs.get_mut(&id).ok_or_else(|| err!("copy {id} has no GPU buffer"))?;
        if off + bytes.len() as u64 > b.size {
            return Err(err!("copy {id}: write [{off:#x}, +{:#x}) beyond buffer size {:#x}", bytes.len(), b.size));
        }
        Self::set_state(&mut bar, b, d3d::STATE_COPY_DEST);
        let res = b.res.clone();
        self.gpu.barriers(&bar);
        for (i, part) in bytes.chunks(UPLOAD_SPLIT).enumerate() {
            self.gpu.upload(&res, off + (i * UPLOAD_SPLIT) as u64, part)?;
            self.pending_upload += part.len() as u64;
            if self.pending_upload >= UPLOAD_FLUSH {
                self.flush()?;
                let b = self.bufs.get_mut(&id).unwrap();
                let mut bar = Vec::new();
                Self::set_state(&mut bar, b, d3d::STATE_COPY_DEST);
                self.gpu.barriers(&bar);
            }
        }
        Ok(())
    }

    /// Current contents of a copy in `st`; unreadable pieces become zero (with a warning).
    fn copy_contents(&mut self, st: &State, id: u64) -> Result<Vec<u8>> {
        let len = st.copy(id)?.len;
        let mut out = Vec::with_capacity(len as usize);
        for i in 0..capsule::chunk_count(len) {
            let l = chunk_len(len, i) as u64;
            match st.copy_read(id, i as u64 * CHUNK as u64, l) {
                Ok(b) => out.extend_from_slice(&b),
                Err(e) => {
                    self.warn(format!("copy {id} piece {:#x}: {e}; using zeros", i * CHUNK));
                    out.resize(out.len() + l as usize, 0);
                }
            }
        }
        Ok(out)
    }

    fn refresh_descriptors(&mut self, st: &State) {
        let (specs, warns) = plan::heap_descriptors(&self.layout, &st.copies, &st.heap);
        for w in warns {
            self.warn(w);
        }
        let start = unsafe { self.heap.GetCPUDescriptorHandleForHeapStart() };
        for (i, s) in specs.iter().enumerate() {
            let at = D3D12_CPU_DESCRIPTOR_HANDLE { ptr: start.ptr + i * self.inc as usize };
            match s {
                DescSpec::Null => self.gpu.raw_uav(None, 0, 1, at),
                DescSpec::Uav { copy, first, num } => self.gpu.raw_uav(Some(&self.bufs[copy].res), *first, *num, at),
                DescSpec::Srv { copy, first, num } => self.gpu.raw_srv(&self.bufs[copy].res, *first, *num, at),
            }
        }
    }

    fn sync_dir(&mut self, st: &State) -> Result<()> {
        if self.dir.is_none() {
            return Ok(());
        }
        let (new, warns) = plan::dir_entries(&st.dir, &st.copies, &self.layout);
        for w in warns {
            self.warn(w);
        }
        let runs = plan::dir_updates(&self.dir_cur, &new);
        if !runs.is_empty() {
            let mut bar = Vec::new();
            let d = self.dir.as_mut().unwrap();
            Self::set_state(&mut bar, d, d3d::STATE_COPY_DEST);
            let res = d.res.clone();
            self.gpu.barriers(&bar);
            for (page, entries) in runs {
                let bytes: Vec<u8> = entries.iter().flat_map(|e| e.iter().flat_map(|v| v.to_le_bytes())).collect();
                self.gpu.upload(&res, page * 8, &bytes)?;
            }
        }
        self.dir_cur = new;
        Ok(())
    }

    fn pipe(&mut self, st: &State, hash: &str) -> std::result::Result<Rc<Pipe>, String> {
        if let Some(p) = self.pipes.get(hash) {
            return p.clone();
        }
        let r = (|| -> Result<Rc<Pipe>> {
            let info = st.pipelines.get(hash).ok_or_else(|| err!("pipeline {hash} is not defined before this dispatch"))?;
            let rs_blob = self.cap.store.get(&info.rootsig)?;
            if rs_blob.is_empty() {
                return Err(err!("pipeline {hash}: capsule has no root signature (empty blob)"));
            }
            let dxil = match self.overrides.get(hash) {
                Some(b) => b.clone(),
                None => self.cap.store.get(&info.dxil)?,
            };
            if dxil.is_empty() {
                return Err(err!("pipeline {hash}: capsule has no DXIL (empty blob); supply one with --override {hash}=<file.dxil>"));
            }
            let (rs, params) = self.gpu.root_signature(&rs_blob).map_err(|e| err!("pipeline {hash}: {e}"))?;
            let pso = self.gpu.pipeline(&rs, &dxil).map_err(|e| err!("pipeline {hash}: {e}"))?;
            Ok(Rc::new(Pipe { rs, pso, params }))
        })()
        .map_err(|e| e.0);
        self.pipes.insert(hash.to_string(), r.clone());
        r
    }

    /// Read back the listed copies (records copies, flushes, maps).
    fn readback(&mut self, st: &State) -> Result<BTreeMap<u64, Vec<u8>>> {
        let ids: Vec<u64> = st.copies.keys().copied().filter(|id| self.bufs.contains_key(id)).collect();
        let mut bar = Vec::new();
        for id in &ids {
            let b = self.bufs.get_mut(id).unwrap();
            if b.rb.is_none() {
                b.rb = Some(self.gpu.readback_buffer(b.size)?);
            }
            Self::set_state(&mut bar, b, d3d::STATE_COPY_SOURCE);
        }
        self.gpu.barriers(&bar);
        for id in &ids {
            let b = &self.bufs[id];
            self.gpu.copy_buffer(b.rb.as_ref().unwrap(), &b.res, b.size);
        }
        self.flush()?;
        let mut out = BTreeMap::new();
        for id in ids {
            let len = st.copies[&id].len as usize;
            out.insert(id, self.gpu.read(self.bufs[&id].rb.as_ref().unwrap(), len)?);
        }
        Ok(out)
    }

    // ------------------------------------------------------------------ passes

    fn run_pass(
        &mut self,
        range: &[Record],
        from: u64,
        strict: bool,
        blob_dir: Option<&std::path::Path>,
    ) -> Result<(PassRefs, Option<WritesIdx>)> {
        let mut st = start_state(&self.cap, from)?;
        let mut mirror: BTreeMap<u64, Vec<u8>> = BTreeMap::new();
        let ids: Vec<u64> = st.copies.keys().copied().collect();
        for id in ids {
            let bytes = self.copy_contents(&st, id)?;
            self.write_copy(id, 0, &bytes)?;
            mirror.insert(id, bytes);
        }
        self.refresh_descriptors(&st);
        self.sync_dir(&st)?;
        self.flush()?;
        if !strict {
            mirror.clear();
        }

        let mut refs: PassRefs = Vec::new();
        let mut idx = if strict && blob_dir.is_some() { Some(WritesIdx::default()) } else { None };
        let mut k = 0u32;
        let first_pass = blob_dir.is_some() || !strict;
        for r in range {
            match &r.ev {
                Event::Dispatch { .. } => {
                    let ok = self.dispatch(r, &st, k, strict, &mut mirror)?;
                    k += 1;
                    if first_pass {
                        self.sum.dispatches += 1;
                    }
                    if !ok || !strict {
                        continue;
                    }
                    let now = self.readback(&st)?;
                    let mut writes = Vec::new();
                    for (id, bytes) in &now {
                        let before = mirror.get(id).map(|v| v.as_slice()).unwrap_or(&[]);
                        if before.len() == bytes.len() {
                            writes.extend(plan::write_records(*id, before, bytes, blob_dir)?);
                        }
                    }
                    let n_writes = writes.len();
                    let (status, details) = if self.quiet { (String::new(), Vec::new()) } else { self.compare_after(r.seq, &now) };
                    if let Some(idx) = idx.as_mut() {
                        idx.dispatches.push(DispatchWrites { dispatch: r.seq, writes });
                    }
                    refs.push((r.seq, now.iter().map(|(id, b)| (*id, plan::piece_refs(b))).collect()));
                    mirror = now;
                    if !self.quiet {
                        let ms = self.times.get(&k.wrapping_sub(1)).map(|m| format!("{m:.3}ms")).unwrap_or_else(|| "-".into());
                        let line = self.dispatch_head(r).replace("{ms}", &ms);
                        self.say(format!("{line} pieces={n_writes} {status}"));
                        for d in details {
                            self.say(d);
                        }
                    }
                }
                Event::CpuWrite { copy, off, len, chunks } => {
                    if let Err(e) = st.apply(r) {
                        self.error(format!("cpu_write seq={}: {e}", r.seq));
                        continue;
                    }
                    let bytes = self.cap.store.read_chunks(chunks, *len)?;
                    self.write_copy(*copy, *off, &bytes)?;
                    if let Some(m) = mirror.get_mut(copy) {
                        m[*off as usize..(*off + *len) as usize].copy_from_slice(&bytes);
                    }
                }
                Event::HeapSlot { .. } => {
                    st.apply(r)?;
                    self.flush()?;
                    self.refresh_descriptors(&st);
                }
                Event::Copy { id, .. } => {
                    st.apply(r)?;
                    self.flush()?;
                    let bytes = self.copy_contents(&st, *id)?;
                    self.write_copy(*id, 0, &bytes)?;
                    if strict {
                        mirror.insert(*id, bytes);
                    }
                    self.refresh_descriptors(&st);
                    self.sync_dir(&st)?;
                }
                Event::After { .. } => {}
                _ => {
                    if let Err(e) = st.apply(r) {
                        self.warn(format!("{e}"));
                    }
                }
            }
        }
        self.flush()?;
        if !strict {
            self.final_compare(range, &st)?;
        }
        Ok((refs, idx))
    }

    fn dispatch_head(&self, r: &Record) -> String {
        let Event::Dispatch { pipeline, groups, indirect, .. } = &r.ev else { return String::new() };
        let g = match (groups, indirect) {
            (Some(g), _) => groups_str(*g),
            (None, Some(_)) => "indirect".into(),
            _ => "?".into(),
        };
        format!("dispatch seq={} pipeline={pipeline} groups={g} time={{ms}}", r.seq)
    }

    /// Record one dispatch. Returns false when it could not run (an error was reported and the
    /// captured after-state was adopted instead).
    fn dispatch(&mut self, r: &Record, st: &State, k: u32, strict: bool, mirror: &mut BTreeMap<u64, Vec<u8>>) -> Result<bool> {
        let Event::Dispatch { pipeline, groups, indirect, user_data, root_views, tables, .. } = &r.ev else {
            return Ok(false);
        };
        let prep = (|| -> Result<(Rc<Pipe>, [u32; 3], Vec<Binding>, Vec<String>)> {
            let g = match (groups, indirect) {
                (Some(g), _) => *g,
                (None, Some(b)) => {
                    // Indirect arguments were captured; issue them as a direct Dispatch.
                    let a = self.cap.store.get(b)?;
                    if a.len() < 12 {
                        return Err(err!("indirect argument blob has {} bytes, need 12", a.len()));
                    }
                    let w = |i: usize| u32::from_le_bytes(a[i * 4..i * 4 + 4].try_into().unwrap());
                    [w(0), w(1), w(2)]
                }
                (None, None) => return Err(err!("dispatch has neither groups nor indirect arguments")),
            };
            if g.iter().any(|&x| x > 65535) {
                return Err(err!("group count {} exceeds the D3D12 limit of 65535 per dimension", groups_str(g)));
            }
            let p = self.pipe(st, pipeline).map_err(capsule::Error)?;
            let (b, w) = plan::bind_plan(&p.params, user_data, root_views, tables)?;
            for x in &b {
                match x {
                    Binding::View { target: ViewTarget::Copy(c), offset, .. } => {
                        let buf = self.bufs.get(c).filter(|_| st.copies.contains_key(c));
                        let buf = buf.ok_or_else(|| err!("root view names copy {c}, which does not exist"))?;
                        if *offset >= buf.size || offset % 4 != 0 {
                            return Err(err!("root view offset {offset:#x} invalid for copy {c} ({:#x} bytes)", buf.size));
                        }
                    }
                    Binding::View { target: ViewTarget::Dir, offset, .. } => {
                        if *offset >= plan::DIR_BYTES {
                            return Err(err!("directory root view offset {offset:#x} out of range"));
                        }
                    }
                    Binding::Table { heap, base, .. } => {
                        self.layout.table_start(*heap, *base)?;
                    }
                    Binding::Constants { .. } => {}
                }
            }
            Ok((p, g, b, w))
        })();
        let (pipe, g, bindings, warns) = match prep {
            Ok(x) => x,
            Err(e) => {
                self.error(format!("dispatch seq={} pipeline={pipeline}: {e}", r.seq));
                self.adopt_after(r.seq, st, mirror)?;
                if !strict {
                    self.flush()?;
                }
                return Ok(false);
            }
        };
        for w in warns {
            self.warn(format!("pipeline {pipeline}: {w}"));
        }

        // Resource states: everything UAV, except buffers bound as root SRV/CBV.
        let mut want: BTreeMap<u64, ResState> = BTreeMap::new();
        let mut uav_bound = BTreeSet::new();
        let mut dir_state = None;
        for x in &bindings {
            if let Binding::View { kind, target, .. } = x {
                let s = match kind {
                    ViewKind::Uav => d3d::STATE_UAV,
                    ViewKind::Srv => d3d::STATE_SRV,
                    ViewKind::Cbv => D3D12_RESOURCE_STATE_VERTEX_AND_CONSTANT_BUFFER,
                };
                match target {
                    ViewTarget::Dir => dir_state = Some(dir_state.map_or(s, |d: ResState| d | s)),
                    ViewTarget::Copy(c) if *kind == ViewKind::Uav => {
                        uav_bound.insert(*c);
                    }
                    ViewTarget::Copy(c) => {
                        let e = want.entry(*c).or_insert(s);
                        *e |= s;
                    }
                }
            }
        }
        for c in &uav_bound {
            if want.remove(c).is_some() {
                self.warn(format!("dispatch seq={}: copy {c} bound both as root UAV and read-only view; kept in UAV state", r.seq));
            }
        }
        let mut bar = Vec::new();
        for (id, b) in self.bufs.iter_mut() {
            Self::set_state(&mut bar, b, want.get(id).copied().unwrap_or(d3d::STATE_UAV));
        }
        if let (Some(d), Some(s)) = (self.dir.as_mut(), dir_state) {
            Self::set_state(&mut bar, d, s);
        }
        self.gpu.barriers(&bar);

        let list = self.gpu.list.clone();
        let gpu_start = unsafe { self.heap.GetGPUDescriptorHandleForHeapStart() };
        unsafe {
            list.SetDescriptorHeaps(&[Some(self.heap.clone())]);
            list.SetComputeRootSignature(&pipe.rs);
            list.SetPipelineState(&pipe.pso);
            for x in &bindings {
                match x {
                    Binding::Constants { param, values } => {
                        if !values.is_empty() {
                            list.SetComputeRoot32BitConstants(*param, values.len() as u32, values.as_ptr() as *const c_void, 0);
                        }
                    }
                    Binding::View { param, kind, target, offset } => {
                        let res = match target {
                            ViewTarget::Copy(c) => &self.bufs[c].res,
                            ViewTarget::Dir => &self.dir.as_ref().unwrap().res,
                        };
                        let va = res.GetGPUVirtualAddress() + offset;
                        match kind {
                            ViewKind::Cbv => list.SetComputeRootConstantBufferView(*param, va),
                            ViewKind::Srv => list.SetComputeRootShaderResourceView(*param, va),
                            ViewKind::Uav => list.SetComputeRootUnorderedAccessView(*param, va),
                        }
                    }
                    Binding::Table { param, heap, base } => {
                        let i = self.layout.table_start(*heap, *base)? as u64;
                        let h = D3D12_GPU_DESCRIPTOR_HANDLE { ptr: gpu_start.ptr + i * self.inc as u64 };
                        list.SetComputeRootDescriptorTable(*param, h);
                    }
                }
            }
        }
        let ts = self.ts.as_ref().filter(|t| 2 * k + 1 < t.2).map(|t| t.0.clone());
        if let Some(h) = &ts {
            self.gpu.timestamp(h, 2 * k);
        }
        unsafe { list.Dispatch(g[0], g[1], g[2]) };
        if let Some(h) = &ts {
            self.gpu.timestamp(h, 2 * k + 1);
            self.ts_pending = Some(match self.ts_pending {
                Some((lo, _)) => (lo, 2 * k + 2),
                None => (2 * k, 2 * k + 2),
            });
        }
        self.gpu.uav_barrier();
        if !strict {
            let line = format!("{} pieces=- after=-", self.dispatch_head(r));
            self.pending.push(Pending { k, line });
        }
        Ok(true)
    }

    /// Upload the captured after-state of `seq` (used when a dispatch cannot run).
    fn adopt_after(&mut self, seq: u64, st: &State, mirror: &mut BTreeMap<u64, Vec<u8>>) -> Result<()> {
        let afters = self.after.get(&seq).cloned().unwrap_or_default();
        let mut adopted = 0;
        for (copy, hashes) in afters {
            let Some(c) = st.copies.get(&copy) else { continue };
            let len = c.len;
            for (i, h) in hashes.iter().enumerate() {
                if h == capsule::DROPPED || !self.cap.store.contains(h) {
                    continue;
                }
                let bytes = self.cap.store.chunk(h, chunk_len(len, i))?;
                let off = (i * CHUNK) as u64;
                self.write_copy(copy, off, &bytes)?;
                if let Some(m) = mirror.get_mut(&copy) {
                    m[off as usize..off as usize + bytes.len()].copy_from_slice(&bytes);
                }
                adopted += 1;
            }
        }
        if !self.quiet {
            self.say(format!("  adopted {adopted} captured after-piece(s) for seq={seq}"));
        }
        Ok(())
    }

    /// Compare read back copies with the `after` events of dispatch `seq`.
    fn compare_after(&mut self, seq: u64, now: &BTreeMap<u64, Vec<u8>>) -> (String, Vec<String>) {
        let Some(afters) = self.after.get(&seq).cloned() else { return ("no-after".into(), Vec::new()) };
        let mut details = Vec::new();
        for (copy, hashes) in afters {
            let Some(bytes) = now.get(&copy) else {
                details.push(format!("  MISMATCH copy {copy}: not present in the replay"));
                continue;
            };
            let refs = plan::piece_refs(bytes);
            if refs.len() != hashes.len() {
                details.push(format!("  MISMATCH copy {copy}: {} pieces replayed, {} captured", refs.len(), hashes.len()));
                continue;
            }
            for (i, (mine, h)) in refs.iter().zip(&hashes).enumerate() {
                if h == capsule::DROPPED || mine == h {
                    continue;
                }
                let off = i * CHUNK;
                let ours = &bytes[off..off + chunk_len(bytes.len() as u64, i)];
                let d = match self.cap.store.chunk(h, ours.len()) {
                    Ok(theirs) => {
                        let r = plan::byte_ranges(ours, &theirs);
                        let first = r.first().map(|x| off + x.0).unwrap_or(off);
                        let w = |b: &[u8]| {
                            let o = first - off;
                            let e = (o + 4).min(b.len());
                            b[o..e].iter().map(|x| format!("{x:02x}")).collect::<String>()
                        };
                        format!(
                            "  MISMATCH copy {copy} piece {off:#x}: {} range(s): {} (first at {first:#x}: replay {} captured {})",
                            r.len(),
                            plan::fmt_ranges(&r, off as u64, 4),
                            w(ours),
                            w(&theirs)
                        )
                    }
                    Err(_) => format!("  MISMATCH copy {copy} piece {off:#x}: replay {mine} captured {h} (captured bytes unavailable)"),
                };
                details.push(d);
            }
        }
        if details.is_empty() {
            ("match".into(), details)
        } else {
            self.sum.mismatches += 1;
            ("MISMATCH".into(), details)
        }
    }

    /// Batched mode: compare final copy contents with the latest `after` event per copy.
    fn final_compare(&mut self, range: &[Record], st: &State) -> Result<()> {
        // copy -> Ok(latest after refs) or Err(reason the comparison is not possible)
        let mut expect: BTreeMap<u64, std::result::Result<Vec<String>, &str>> = BTreeMap::new();
        for r in range {
            match &r.ev {
                Event::After { copy, piece_hashes, .. } => {
                    expect.insert(*copy, Ok(piece_hashes.clone()));
                }
                Event::CpuWrite { copy, .. } | Event::Copy { id: copy, .. } => {
                    if expect.contains_key(copy) {
                        expect.insert(*copy, Err("modified after its last after event"));
                    }
                }
                _ => {}
            }
        }
        let now = self.readback(st)?;
        for (id, bytes) in &now {
            let h = capsule::hash_hex(bytes);
            let status = match expect.get(id) {
                None => "(no after event)".to_string(),
                Some(Err(why)) => format!("({why})"),
                Some(Ok(hashes)) => {
                    let refs = plan::piece_refs(bytes);
                    let bad: Vec<String> = refs
                        .iter()
                        .zip(hashes)
                        .enumerate()
                        .filter(|(_, (m, h))| h.as_str() != capsule::DROPPED && m != h)
                        .map(|(i, _)| format!("{:#x}", i * CHUNK))
                        .collect();
                    if refs.len() != hashes.len() {
                        self.sum.mismatches += 1;
                        "MISMATCH (piece count)".to_string()
                    } else if bad.is_empty() {
                        "match".to_string()
                    } else {
                        self.sum.mismatches += 1;
                        format!("MISMATCH pieces {}", bad.join(" "))
                    }
                }
            };
            self.say(format!("copy {id}: {} bytes hash={} {status}", bytes.len(), &h[..16]));
        }
        Ok(())
    }

    fn compare_runs(&mut self, a: &PassRefs, b: &PassRefs) {
        let bm: BTreeMap<u64, &BTreeMap<u64, Vec<String>>> = b.iter().map(|(s, m)| (*s, m)).collect();
        for (seq, ma) in a {
            let Some(mb) = bm.get(seq) else { continue };
            for (copy, ra) in ma {
                let Some(rb) = mb.get(copy) else { continue };
                for (i, (x, y)) in ra.iter().zip(rb).enumerate() {
                    if x != y {
                        self.sum.races += 1;
                        let short = |s: &str| s.chars().take(16).collect::<String>();
                        self.say(format!(
                            "RACE? dispatch seq={seq} copy {copy} piece {:#x}: run 1 {} run 2 {}",
                            i * CHUNK,
                            short(x),
                            short(y)
                        ));
                    }
                }
            }
        }
    }
}
