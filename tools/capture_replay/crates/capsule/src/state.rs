//! Replays capsule events into an in-memory view of GPU copies and guest memory.
//!
//! Memory is kept as 64 KiB pieces that are either a chunk reference (loaded lazily from the
//! blob store) or materialized bytes (after a write), so applying a large capture only costs
//! memory for what was modified.

use crate::blob::BlobStore;
use crate::event::{Event, Launch, Record};
use crate::reader::Capsule;
use crate::{CHUNK, DROPPED, Result, UNMAPPED_SECTION, ZERO, chunk_count, chunk_len, chunk_ref, err};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

#[derive(Clone, Debug)]
pub enum Piece {
    Ref(String),
    Bytes(Vec<u8>),
}

#[derive(Clone, Debug)]
pub struct CopyState {
    pub id: u64,
    pub va: u64,
    pub len: u64,
    pub phys: Vec<(u32, u64)>,
    pub pieces: Vec<Piece>,
    pub created_seq: u64,
}

#[derive(Clone, Debug)]
pub struct MapEntry {
    pub va: u64,
    pub len: u64,
    pub section: u32,
    pub offset: u64,
    pub kind: String,
}

#[derive(Clone, Debug)]
pub struct PipelineInfo {
    pub hash: String,
    pub stage: String,
    pub console: String,
    pub dxil: String,
    pub rootsig: String,
    pub wave: u32,
    pub switches: Vec<String>,
    pub launch: Option<Launch>,
}

#[derive(Clone, Debug)]
pub struct HeapSlotInfo {
    pub kind: String,
    pub desc: Vec<u32>,
    pub res: u64,
    pub title_va: u64,
}

/// Two copies whose physical backing overlaps.
#[derive(Clone, Debug, PartialEq)]
pub struct AliasPair {
    pub a: u64,
    pub b: u64,
    /// Overlapping physical ranges (section, start, end).
    pub overlap: Vec<(u32, u64, u64)>,
}

pub struct State {
    pub store: BlobStore,
    /// Last applied seq.
    pub seq: Option<u64>,
    pub copies: BTreeMap<u64, CopyState>,
    pub maps: Vec<MapEntry>,
    phys: HashMap<(u32, u64), Piece>,
    pub pipelines: BTreeMap<String, PipelineInfo>,
    pub heap: BTreeMap<(u32, u32), HeapSlotInfo>,
    pub resources: BTreeMap<u64, Event>,
    pub lists: BTreeMap<u64, u32>,
    pub fence: u64,
    /// Guest-address directory: 64 KiB page number -> copy id (latest copy covering it wins).
    pub dir: BTreeMap<u64, u64>,
    /// Apply `after` events (captured post-dispatch contents) when their blobs are present.
    pub apply_after: bool,
    pub skipped_after: u64,
    cache: RefCell<HashMap<String, Rc<Vec<u8>>>>,
}

const CACHE_MAX: usize = 512;

impl State {
    pub fn new(store: BlobStore) -> State {
        State {
            store,
            seq: None,
            copies: BTreeMap::new(),
            maps: Vec::new(),
            phys: HashMap::new(),
            pipelines: BTreeMap::new(),
            heap: BTreeMap::new(),
            resources: BTreeMap::new(),
            lists: BTreeMap::new(),
            fence: 0,
            dir: BTreeMap::new(),
            apply_after: true,
            skipped_after: 0,
            cache: RefCell::new(HashMap::new()),
        }
    }

    /// State after applying every event with `seq <= at` (all events when `at` is None).
    pub fn at(cap: &Capsule, at: Option<u64>) -> Result<State> {
        let mut s = State::new(cap.store.clone());
        for r in cap.events()? {
            let r = r?;
            if at.is_some_and(|a| r.seq > a) {
                break;
            }
            s.apply(&r)?;
        }
        Ok(s)
    }

    fn load_ref(&self, r: &str, len: usize) -> Result<Rc<Vec<u8>>> {
        if r == ZERO || r == DROPPED {
            return Ok(Rc::new(vec![0; len]));
        }
        if let Some(b) = self.cache.borrow().get(r) {
            return Ok(b.clone());
        }
        let b = Rc::new(self.store.chunk(r, len)?);
        let mut c = self.cache.borrow_mut();
        if c.len() >= CACHE_MAX {
            c.clear();
        }
        c.insert(r.to_string(), b.clone());
        Ok(b)
    }

    fn piece_slice<R>(&self, p: Option<&Piece>, len: usize, f: impl FnOnce(&[u8]) -> R) -> Result<R> {
        match p {
            None => Ok(f(&vec![0; len])),
            Some(Piece::Bytes(b)) => Ok(f(&b[..len.min(b.len())])),
            Some(Piece::Ref(r)) => {
                let b = self.load_ref(r, len)?;
                Ok(f(&b[..]))
            }
        }
    }

    fn materialize(&self, p: &mut Piece, len: usize) -> Result<()> {
        if let Piece::Ref(r) = p {
            let b = self.load_ref(r, len)?;
            *p = Piece::Bytes(b.to_vec());
        }
        Ok(())
    }

    // ---------------------------------------------------------------- GPU copies

    pub fn copy(&self, id: u64) -> Result<&CopyState> {
        self.copies.get(&id).ok_or_else(|| err!("no copy {id}"))
    }

    pub fn copy_read(&self, id: u64, off: u64, len: u64) -> Result<Vec<u8>> {
        let c = self.copy(id)?;
        if off.checked_add(len).is_none_or(|e| e > c.len) {
            return Err(err!("copy {id}: read [{off:#x}, +{len:#x}) beyond length {:#x}", c.len));
        }
        let mut out = Vec::with_capacity(len as usize);
        let mut pos = off;
        while pos < off + len {
            let i = (pos / CHUNK as u64) as usize;
            let po = (pos % CHUNK as u64) as usize;
            let pl = chunk_len(c.len, i);
            let n = (pl - po).min((off + len - pos) as usize);
            self.piece_slice(c.pieces.get(i), pl, |b| out.extend_from_slice(&b[po..po + n]))?;
            pos += n as u64;
        }
        Ok(out)
    }

    pub fn copy_bytes(&self, id: u64) -> Result<Vec<u8>> {
        let len = self.copy(id)?.len;
        self.copy_read(id, 0, len)
    }

    pub fn copy_write(&mut self, id: u64, off: u64, bytes: &[u8]) -> Result<()> {
        let (clen, mut pieces) = {
            let c = self.copies.get_mut(&id).ok_or_else(|| err!("no copy {id}"))?;
            if off.checked_add(bytes.len() as u64).is_none_or(|e| e > c.len) {
                return Err(err!("copy {id}: write [{off:#x}, +{:#x}) beyond length {:#x}", bytes.len(), c.len));
            }
            (c.len, std::mem::take(&mut c.pieces))
        };
        let mut pos = 0usize;
        let mut res = Ok(());
        while pos < bytes.len() {
            let a = off + pos as u64;
            let i = (a / CHUNK as u64) as usize;
            let po = (a % CHUNK as u64) as usize;
            let pl = chunk_len(clen, i);
            let n = (pl - po).min(bytes.len() - pos);
            if let Err(e) = self.materialize(&mut pieces[i], pl) {
                res = Err(e);
                break;
            }
            if let Piece::Bytes(b) = &mut pieces[i] {
                b[po..po + n].copy_from_slice(&bytes[pos..pos + n]);
            }
            pos += n;
        }
        self.copies.get_mut(&id).unwrap().pieces = pieces;
        res
    }

    /// Chunk reference describing piece `i` of copy `id` now.
    pub fn copy_piece_ref(&self, id: u64, i: usize) -> Result<String> {
        let c = self.copy(id)?;
        match c.pieces.get(i) {
            None => Err(err!("copy {id} has no piece {i}")),
            Some(Piece::Ref(r)) => Ok(r.clone()),
            Some(Piece::Bytes(b)) => Ok(chunk_ref(b)),
        }
    }

    pub fn set_copy_piece(&mut self, id: u64, i: usize, r: &str) -> Result<()> {
        let c = self.copies.get_mut(&id).ok_or_else(|| err!("no copy {id}"))?;
        let p = c.pieces.get_mut(i).ok_or_else(|| err!("copy {id} has no piece {i}"))?;
        *p = Piece::Ref(r.to_string());
        Ok(())
    }

    // ---------------------------------------------------------------- guest memory

    /// Physical location of guest address `va`: (section, offset, bytes until the mapping ends).
    /// Order: newest `page_map`, then a copy's own `phys` list, then the identity mapping in
    /// [`UNMAPPED_SECTION`].
    pub fn locate(&self, va: u64) -> (u32, u64, u64) {
        for (k, m) in self.maps.iter().enumerate().rev() {
            if va >= m.va && va - m.va < m.len {
                let mut end = m.va + m.len;
                for n in &self.maps[k + 1..] {
                    if n.va > va && n.va < end {
                        end = n.va;
                    }
                }
                return (m.section, m.offset + (va - m.va), end - va);
            }
        }
        let mut best: Option<(&CopyState, usize)> = None;
        for c in self.copies.values() {
            if !c.phys.is_empty() && va >= c.va && va - c.va < c.len {
                let i = ((va - c.va) / CHUNK as u64) as usize;
                if i < c.phys.len() && best.is_none_or(|(b, _)| b.created_seq < c.created_seq) {
                    best = Some((c, i));
                }
            }
        }
        if let Some((c, i)) = best {
            let within = (va - c.va) % CHUNK as u64;
            let (s, o) = c.phys[i];
            return (s, o + within, chunk_len(c.len, i) as u64 - within);
        }
        let next = self
            .maps
            .iter()
            .map(|m| m.va)
            .chain(self.copies.values().filter(|c| !c.phys.is_empty()).map(|c| c.va))
            .filter(|&a| a > va)
            .min()
            .unwrap_or(u64::MAX);
        (UNMAPPED_SECTION, va, next - va)
    }

    fn phys_read_into(&self, section: u32, off: u64, out: &mut Vec<u8>, len: usize) -> Result<()> {
        let mut pos = 0usize;
        while pos < len {
            let a = off + pos as u64;
            let page = a / CHUNK as u64;
            let po = (a % CHUNK as u64) as usize;
            let n = (CHUNK - po).min(len - pos);
            self.piece_slice(self.phys.get(&(section, page)), CHUNK, |b| {
                let have = b.len().saturating_sub(po).min(n);
                out.extend_from_slice(&b[po..po + have]);
                out.resize(out.len() + n - have, 0);
            })?;
            pos += n;
        }
        Ok(())
    }

    fn phys_write(&mut self, section: u32, off: u64, bytes: &[u8]) -> Result<()> {
        let mut pos = 0usize;
        while pos < bytes.len() {
            let a = off + pos as u64;
            let page = a / CHUNK as u64;
            let po = (a % CHUNK as u64) as usize;
            let n = (CHUNK - po).min(bytes.len() - pos);
            let mut p = self.phys.remove(&(section, page)).unwrap_or(Piece::Ref(ZERO.into()));
            let r = self.materialize(&mut p, CHUNK);
            if let Piece::Bytes(b) = &mut p {
                b.resize(CHUNK, 0);
                b[po..po + n].copy_from_slice(&bytes[pos..pos + n]);
            }
            self.phys.insert((section, page), p);
            r?;
            pos += n;
        }
        Ok(())
    }

    /// Store a whole chunk at a physical location, by reference when page-aligned.
    fn phys_store_chunk(&mut self, section: u32, off: u64, r: &str, len: usize) -> Result<()> {
        if off % CHUNK as u64 == 0 && len == CHUNK {
            self.phys.insert((section, off / CHUNK as u64), Piece::Ref(r.to_string()));
            Ok(())
        } else {
            let b = self.load_ref(r, len)?;
            self.phys_write(section, off, &b)
        }
    }

    pub fn guest_read(&self, va: u64, len: u64) -> Result<Vec<u8>> {
        let mut out = Vec::with_capacity(len as usize);
        let mut pos = 0u64;
        while pos < len {
            let (s, o, run) = self.locate(va + pos);
            let n = run.min(len - pos) as usize;
            self.phys_read_into(s, o, &mut out, n)?;
            pos += n as u64;
        }
        Ok(out)
    }

    pub fn guest_write(&mut self, va: u64, bytes: &[u8]) -> Result<()> {
        let mut pos = 0usize;
        while pos < bytes.len() {
            let (s, o, run) = self.locate(va + pos as u64);
            let n = (run as usize).min(bytes.len() - pos);
            self.phys_write(s, o, &bytes[pos..pos + n])?;
            pos += n;
        }
        Ok(())
    }

    /// Physical location of byte `off` of copy `id` (its own `phys` list wins over page_map).
    fn copy_guest_loc(&self, c: &CopyState, off: u64) -> (u32, u64, u64) {
        let i = (off / CHUNK as u64) as usize;
        if let Some(&(s, o)) = c.phys.get(i) {
            let within = off % CHUNK as u64;
            return (s, o + within, chunk_len(c.len, i) as u64 - within);
        }
        let (s, o, run) = self.locate(c.va + off);
        (s, o, run.min(c.len - off))
    }

    /// Guest bytes ("title") of the range covered by copy `id`.
    pub fn copy_title(&self, id: u64) -> Result<Vec<u8>> {
        let c = self.copy(id)?;
        let mut out = Vec::with_capacity(c.len as usize);
        let mut off = 0;
        while off < c.len {
            let (s, o, run) = self.copy_guest_loc(c, off);
            let n = run.min(c.len - off) as usize;
            self.phys_read_into(s, o, &mut out, n)?;
            off += n as u64;
        }
        Ok(out)
    }

    fn copy_title_write(&mut self, id: u64, off: u64, bytes: &[u8]) -> Result<()> {
        let c = self.copy(id)?.clone_meta();
        let mut pos = 0usize;
        while pos < bytes.len() {
            let (s, o, run) = self.copy_guest_loc(&c, off + pos as u64);
            let n = (run as usize).min(bytes.len() - pos);
            self.phys_write(s, o, &bytes[pos..pos + n])?;
            pos += n;
        }
        Ok(())
    }

    /// Physical identity of `va` and every other guest address (from page maps and copy phys
    /// lists) that maps to the same physical byte.
    pub fn guest_aliases(&self, va: u64) -> Vec<u64> {
        let (s, o, _) = self.locate(va);
        let mut out = BTreeSet::new();
        for m in &self.maps {
            if m.section == s && o >= m.offset && o - m.offset < m.len {
                let a = m.va + (o - m.offset);
                if a != va && self.locate(a).0 == s && self.locate(a).1 == o {
                    out.insert(a);
                }
            }
        }
        for c in self.copies.values() {
            for (i, &(cs, co)) in c.phys.iter().enumerate() {
                if cs == s && o >= co && o - co < chunk_len(c.len, i) as u64 {
                    let a = c.va + i as u64 * CHUNK as u64 + (o - co);
                    if a != va {
                        out.insert(a);
                    }
                }
            }
        }
        out.into_iter().collect()
    }

    /// Physical extents (section, start, end) backing copy `id`, merged.
    pub fn copy_extents(&self, id: u64) -> Result<Vec<(u32, u64, u64)>> {
        let c = self.copy(id)?;
        let mut v: Vec<(u32, u64, u64)> = Vec::new();
        let mut off = 0;
        while off < c.len {
            let (s, o, run) = self.copy_guest_loc(c, off);
            let n = run.min(c.len - off);
            match v.last_mut() {
                Some(l) if l.0 == s && l.2 == o => l.2 = o + n,
                _ => v.push((s, o, o + n)),
            }
            off += n;
        }
        v.sort();
        Ok(v)
    }

    /// Pairs of copies whose physical pages overlap.
    pub fn aliases(&self) -> Result<Vec<AliasPair>> {
        let ext: Vec<(u64, Vec<(u32, u64, u64)>)> =
            self.copies.keys().map(|&id| Ok((id, self.copy_extents(id)?))).collect::<Result<_>>()?;
        let mut out = Vec::new();
        for (x, (a, ea)) in ext.iter().enumerate() {
            for (b, eb) in &ext[x + 1..] {
                let mut ov = Vec::new();
                for &(s1, a1, b1) in ea {
                    for &(s2, a2, b2) in eb {
                        if s1 == s2 && a1.max(a2) < b1.min(b2) {
                            ov.push((s1, a1.max(a2), b1.min(b2)));
                        }
                    }
                }
                if !ov.is_empty() {
                    out.push(AliasPair { a: *a, b: *b, overlap: ov });
                }
            }
        }
        Ok(out)
    }

    // ---------------------------------------------------------------- directory (GPU view)

    /// Resolve guest address through the directory: (copy id, offset, bytes left in copy page).
    pub fn dir_lookup(&self, va: u64) -> Result<(u64, u64, u64)> {
        let page = va >> 16;
        let id = *self.dir.get(&page).ok_or_else(|| err!("guest address {va:#x}: no copy in directory"))?;
        let c = self.copy(id)?;
        if va < c.va || va - c.va >= c.len {
            return Err(err!("guest address {va:#x}: directory page maps copy {id} which does not cover it"));
        }
        let off = va - c.va;
        let page_end = (page + 1) << 16;
        Ok((id, off, (c.len - off).min(page_end - va)))
    }

    /// Read GPU-visible bytes at a guest address (what a shader using the directory sees).
    pub fn gpu_read(&self, va: u64, len: u64) -> Result<Vec<u8>> {
        let mut out = Vec::with_capacity(len as usize);
        let mut pos = 0;
        while pos < len {
            let (id, off, run) = self.dir_lookup(va + pos)?;
            let n = run.min(len - pos);
            out.extend(self.copy_read(id, off, n)?);
            pos += n;
        }
        Ok(out)
    }

    pub fn gpu_write(&mut self, va: u64, bytes: &[u8]) -> Result<()> {
        let mut pos = 0usize;
        while pos < bytes.len() {
            let (id, off, run) = self.dir_lookup(va + pos as u64)?;
            let n = (run as usize).min(bytes.len() - pos);
            self.copy_write(id, off, &bytes[pos..pos + n])?;
            pos += n;
        }
        Ok(())
    }

    /// Descriptor words for (table index `set`, `slot`) of a dispatch's `tables`.
    pub fn descriptor(&self, tables: &[(u32, u32)], set: u32, slot: u32) -> Option<Vec<u32>> {
        let &(heap, base) = tables.get(set as usize)?;
        self.heap.get(&(heap, base + slot)).map(|h| h.desc.clone())
    }

    // ---------------------------------------------------------------- events

    pub fn apply(&mut self, rec: &Record) -> Result<()> {
        let ctx = |e: crate::Error| err!("seq {} ({}): {}", rec.seq, rec.ev.kind(), e.0);
        self.apply_inner(rec).map_err(ctx)?;
        self.seq = Some(rec.seq);
        Ok(())
    }

    fn apply_inner(&mut self, rec: &Record) -> Result<()> {
        match &rec.ev {
            Event::PageMap { va, len, section, offset, kind } => self.maps.push(MapEntry {
                va: *va,
                len: *len,
                section: *section,
                offset: *offset,
                kind: kind.clone(),
            }),
            Event::Copy { id, va, len, phys, title, gpu } => {
                let n = chunk_count(*len);
                if gpu.len() != n && !gpu.is_empty() {
                    return Err(err!("copy {id}: {} gpu chunks for {len} bytes", gpu.len()));
                }
                if title.len() != n && !title.is_empty() {
                    return Err(err!("copy {id}: {} title chunks for {len} bytes", title.len()));
                }
                if !phys.is_empty() && phys.len() != n {
                    return Err(err!("copy {id}: {} phys entries for {n} chunks", phys.len()));
                }
                // No GPU-side bytes (the writer had no host mapping of the copy: placed in title
                // memory, or on the card): the copy holds what title memory held, so its title
                // bytes stand in (cgcap1 seq 313 read zeros for the cell grid's size from the
                // 182 MB cpu_write copy, whose title side holds 32 x 32).
                let pieces = (0..n)
                    .map(|i| {
                        let r = match gpu.get(i) {
                            Some(g) => g.clone(),
                            None => title.get(i).filter(|t| t.as_str() != DROPPED).cloned().unwrap_or_else(|| ZERO.into()),
                        };
                        Piece::Ref(r)
                    })
                    .collect();
                self.copies.insert(
                    *id,
                    CopyState { id: *id, va: *va, len: *len, phys: phys.clone(), pieces, created_seq: rec.seq },
                );
                if *len > 0 {
                    for page in (va >> 16)..=((va + len - 1) >> 16) {
                        self.dir.insert(page, *id);
                    }
                }
                let c = self.copy(*id)?.clone_meta();
                for (i, t) in title.iter().enumerate() {
                    let l = chunk_len(*len, i);
                    let off = i as u64 * CHUNK as u64;
                    let (s, o, run) = self.copy_guest_loc(&c, off);
                    if run >= l as u64 {
                        self.phys_store_chunk(s, o, t, l)?;
                    } else {
                        let b = self.load_ref(t, l)?;
                        self.copy_title_write(*id, off, &b)?;
                    }
                }
            }
            Event::Pipeline { hash, stage, console, dxil, rootsig, wave, switches, launch } => {
                self.pipelines.insert(
                    hash.clone(),
                    PipelineInfo {
                        hash: hash.clone(),
                        stage: stage.clone(),
                        console: console.clone(),
                        dxil: dxil.clone(),
                        rootsig: rootsig.clone(),
                        wave: *wave,
                        switches: switches.clone(),
                        launch: launch.clone(),
                    },
                );
            }
            Event::HeapSlot { heap, slot, kind, desc, res, title_va } => {
                self.heap.insert(
                    (*heap, *slot),
                    HeapSlotInfo { kind: kind.clone(), desc: desc.clone(), res: *res, title_va: *title_va },
                );
            }
            Event::Resource { id, .. } => {
                self.resources.insert(*id, rec.ev.clone());
            }
            Event::List { id, queue } => {
                self.lists.insert(*id, *queue);
            }
            Event::Dispatch { .. } | Event::Submit { .. } | Event::Label { .. } | Event::Texture { .. } => {}
            Event::CpuWrite { copy, off, len, chunks } => {
                let b = self.store.read_chunks(chunks, *len)?;
                self.copy_write(*copy, *off, &b)?;
                self.copy_title_write(*copy, *off, &b)?;
            }
            Event::Merge { va, len, chunks } => {
                let b = self.store.read_chunks(chunks, *len)?;
                self.guest_write(*va, &b)?;
            }
            Event::Fence { value } => self.fence = *value,
            Event::After { copy, piece_hashes, .. } | Event::Before { copy, piece_hashes, .. } => {
                // (A before-state is the copy's state then, on the card.)
                if self.apply_after && !self.copies.contains_key(copy) {
                    self.skipped_after += piece_hashes.len() as u64;
                } else if self.apply_after {
                    let n = self.copy(*copy)?.pieces.len();
                    if piece_hashes.len() != n {
                        return Err(err!("after: copy {copy} has {n} pieces, event lists {}", piece_hashes.len()));
                    }
                    for (i, h) in piece_hashes.iter().enumerate() {
                        if self.store.contains(h) {
                            self.set_copy_piece(*copy, i, h)?;
                        } else {
                            self.skipped_after += 1;
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

impl CopyState {
    fn clone_meta(&self) -> CopyState {
        CopyState {
            id: self.id,
            va: self.va,
            len: self.len,
            phys: self.phys.clone(),
            pieces: Vec::new(),
            created_seq: self.created_seq,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::writer::Writer;

    fn tmp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("capsule_state_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn copies_guest_memory_and_aliases() {
        let d = tmp("alias");
        let w = Writer::create(&d).unwrap();
        // Two VAs map the same physical page; a third range is separate.
        w.emit(Event::PageMap { va: 0x10_0000, len: 0x10000, section: 1, offset: 0, kind: "rw".into() }).unwrap();
        w.emit(Event::PageMap { va: 0x90_0000, len: 0x10000, section: 1, offset: 0, kind: "rw".into() }).unwrap();
        w.emit(Event::PageMap { va: 0x20_0000, len: 0x10000, section: 1, offset: 0x10000, kind: "rw".into() })
            .unwrap();
        let mut title = vec![0u8; 0x10000];
        title[4] = 9;
        let mut gpu = title.clone();
        gpu[8] = 5;
        let t = w.put_chunks(&title).unwrap();
        let g = w.put_chunks(&gpu).unwrap();
        w.emit(Event::Copy { id: 1, va: 0x10_0000, len: 0x10000, phys: vec![], title: t.clone(), gpu: g }).unwrap();
        w.emit(Event::Copy { id: 2, va: 0x90_0000, len: 0x10000, phys: vec![], title: t, gpu: vec![] }).unwrap();
        w.emit(Event::Copy { id: 3, va: 0x20_0000, len: 0x100, phys: vec![], title: vec![], gpu: vec![] }).unwrap();
        let c = w.put_chunks(&[1, 2, 3, 4]).unwrap();
        let s4 = w.emit(Event::CpuWrite { copy: 1, off: 0x10, len: 4, chunks: c }).unwrap();
        let m = w.put_chunks(&[7u8; 3]).unwrap();
        w.emit(Event::Merge { va: 0x20_0010, len: 3, chunks: m }).unwrap();
        w.close().unwrap();

        let cap = Capsule::open(&d).unwrap();
        let s = State::at(&cap, Some(s4)).unwrap();
        assert_eq!(s.copy_read(1, 4, 6).unwrap(), vec![9, 0, 0, 0, 5, 0]);
        assert_eq!(s.copy_read(1, 0x10, 4).unwrap(), vec![1, 2, 3, 4]);
        // Copy 2 never saw the CPU write: its GPU bytes are stale, guest memory is not.
        assert_eq!(s.copy_read(2, 0x10, 4).unwrap(), vec![0, 0, 0, 0]);
        assert_eq!(s.guest_read(0x90_0010, 4).unwrap(), vec![1, 2, 3, 4]);
        assert_eq!(s.guest_read(0x10_0004, 1).unwrap(), vec![9]);
        assert_eq!(s.guest_aliases(0x10_0004), vec![0x90_0004]);
        assert!(s.guest_aliases(0x20_0004).is_empty());
        let al = s.aliases().unwrap();
        assert_eq!(al, vec![AliasPair { a: 1, b: 2, overlap: vec![(1, 0, 0x10000)] }]);
        // Directory: newest copy covering a page wins.
        assert_eq!(s.dir_lookup(0x90_0020).unwrap().0, 2);
        assert_eq!(s.gpu_read(0x10_0008, 1).unwrap(), vec![5]);
        assert!(s.gpu_read(0x30_0000, 1).is_err());
        let all = State::at(&cap, None).unwrap();
        assert_eq!(all.guest_read(0x20_0010, 4).unwrap(), vec![7, 7, 7, 0]);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn phys_list_and_unaligned_copy() {
        let d = tmp("phys");
        let w = Writer::create(&d).unwrap();
        let data: Vec<u8> = (0..0x18000u32).map(|i| (i % 251) as u8).collect();
        let t = w.put_chunks(&data).unwrap();
        w.emit(Event::Copy {
            id: 7,
            va: 0x1_0000_0100,
            len: data.len() as u64,
            phys: vec![(3, 0x100), (3, 0x20000)],
            title: t.clone(),
            gpu: t,
        })
        .unwrap();
        w.close().unwrap();
        let s = State::at(&Capsule::open(&d).unwrap(), None).unwrap();
        assert_eq!(s.copy_title(7).unwrap(), data);
        assert_eq!(s.guest_read(0x1_0000_0100 + 0x10000, 2).unwrap(), data[0x10000..0x10002].to_vec());
        assert_eq!(s.copy_extents(7).unwrap(), vec![(3, 0x100, 0x10100), (3, 0x20000, 0x28000)]);
        assert_eq!(s.copy_bytes(7).unwrap(), data);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
