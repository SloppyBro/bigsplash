//! Pure replay planning logic: descriptor heap layout, directory contents, root parameter
//! binding and per-piece diffing. Nothing here touches D3D12.

use capsule::state::{CopyState, HeapSlotInfo};
use capsule::{CHUNK, COPY_HEAP, DIR_COPY, Result, WriteRec, chunk_ref, err};
use std::collections::BTreeMap;
use std::path::Path;

/// Number of directory entries (one per 64 KiB page of the 40-bit guest address space).
pub const DIR_ENTRIES: u64 = 1 << 24;
/// Size of the directory buffer in bytes (uint2 per entry).
pub const DIR_BYTES: u64 = DIR_ENTRIES * 8;

/// Size of the GPU buffer backing a copy of `len` bytes (raw views need multiples of 4).
pub fn buffer_size(len: u64) -> u64 {
    len.max(1).div_ceil(4) * 4
}

/// Layout of the replayer's single shader-visible CBV_SRV_UAV heap.
///
/// Descriptor `i` for `i < copy_ids.len()` is the raw UAV of the i-th copy in ascending copy id
/// order (the [`COPY_HEAP`] region). Each guest heap id then gets `max slot + 1` consecutive
/// descriptors, in ascending heap id order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeapLayout {
    pub copy_ids: Vec<u64>,
    /// guest heap id -> (first descriptor index, descriptor count)
    pub regions: BTreeMap<u32, (u32, u32)>,
    pub total: u32,
}

impl HeapLayout {
    pub fn new(copy_ids: impl IntoIterator<Item = u64>, slots: impl IntoIterator<Item = (u32, u32)>) -> HeapLayout {
        let mut copy_ids: Vec<u64> = copy_ids.into_iter().collect();
        copy_ids.sort_unstable();
        copy_ids.dedup();
        let mut counts: BTreeMap<u32, u32> = BTreeMap::new();
        for (heap, slot) in slots {
            if heap == COPY_HEAP {
                continue;
            }
            let c = counts.entry(heap).or_insert(0);
            *c = (*c).max(slot + 1);
        }
        let mut next = copy_ids.len() as u32;
        let mut regions = BTreeMap::new();
        for (heap, n) in counts {
            regions.insert(heap, (next, n));
            next += n;
        }
        HeapLayout { copy_ids, regions, total: next }
    }

    /// Position of a copy in the COPY_HEAP region.
    pub fn copy_index(&self, id: u64) -> Option<u32> {
        self.copy_ids.binary_search(&id).ok().map(|i| i as u32)
    }

    /// Heap descriptor index of "descriptor `base` of guest heap `heap`".
    pub fn table_start(&self, heap: u32, base: u32) -> Result<u32> {
        if heap == COPY_HEAP {
            if base as usize >= self.copy_ids.len().max(1) {
                return Err(err!("table (COPY_HEAP, {base}): only {} copies", self.copy_ids.len()));
            }
            return Ok(base);
        }
        let &(start, n) = self.regions.get(&heap).ok_or_else(|| err!("table ({heap}, {base}): no heap_slot for heap {heap}"))?;
        if base >= n {
            return Err(err!("table ({heap}, {base}): heap {heap} has only {n} slots"));
        }
        Ok(start + base)
    }
}

/// What to put into one heap descriptor. `first`/`num` count 4-byte elements of a raw view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DescSpec {
    Null,
    Uav { copy: u64, first: u64, num: u32 },
    Srv { copy: u64, first: u64, num: u32 },
}

/// Decode a GFX10 buffer V#: (base address, num_records).
pub fn vsharp(desc: &[u32]) -> Option<(u64, u32)> {
    if desc.len() < 3 {
        return None;
    }
    Some((desc[0] as u64 | ((desc[1] & 0xFFFF) as u64) << 32, desc[2]))
}

/// Raw view (first element, element count) of `copy` for a V# with `base`/`num_records`.
pub fn vsharp_view(base: u64, num_records: u32, copy: &CopyState) -> Result<(u64, u32)> {
    if base < copy.va || base - copy.va >= copy.len.max(1) {
        return Err(err!("V# base {base:#x} outside copy {} [{:#x}, +{:#x})", copy.id, copy.va, copy.len));
    }
    let off = base - copy.va;
    if off % 4 != 0 {
        return Err(err!("V# base {base:#x} is not 4-byte aligned inside copy {}", copy.id));
    }
    let elems_total = buffer_size(copy.len) / 4;
    let first = off / 4;
    let want = (num_records as u64).div_ceil(4);
    let num = want.min(elems_total - first);
    if num == 0 {
        return Err(err!("V# at {base:#x} has num_records 0"));
    }
    Ok((first, num as u32))
}

/// Descriptor contents for the whole heap, plus warnings.
pub fn heap_descriptors(
    layout: &HeapLayout,
    copies: &BTreeMap<u64, CopyState>,
    heap: &BTreeMap<(u32, u32), HeapSlotInfo>,
) -> (Vec<DescSpec>, Vec<String>) {
    let mut out = vec![DescSpec::Null; layout.total as usize];
    let mut warn = Vec::new();
    for (i, id) in layout.copy_ids.iter().enumerate() {
        if let Some(c) = copies.get(id) {
            out[i] = DescSpec::Uav { copy: *id, first: 0, num: (buffer_size(c.len) / 4) as u32 };
        }
    }
    for ((h, slot), info) in heap {
        let Some(&(start, n)) = layout.regions.get(h) else { continue };
        if *slot >= n {
            continue;
        }
        let idx = (start + slot) as usize;
        let spec = match info.kind.as_str() {
            "buffer_uav" | "buffer_srv" => {
                let r = copies
                    .get(&info.res)
                    .ok_or_else(|| err!("copy {} does not exist", info.res))
                    .and_then(|c| {
                        let (base, num) = vsharp(&info.desc).ok_or_else(|| err!("short V# ({} words)", info.desc.len()))?;
                        vsharp_view(base, num, c)
                    });
                match r {
                    Ok((first, num)) if info.kind == "buffer_uav" => DescSpec::Uav { copy: info.res, first, num },
                    Ok((first, num)) => DescSpec::Srv { copy: info.res, first, num },
                    Err(e) => {
                        warn.push(format!("heap {h} slot {slot}: {e}; using a null descriptor"));
                        DescSpec::Null
                    }
                }
            }
            k => {
                warn.push(format!("heap {h} slot {slot}: unsupported kind '{k}'; using a null descriptor"));
                DescSpec::Null
            }
        };
        out[idx] = spec;
    }
    (out, warn)
}

/// Directory contents: page -> [copy view index + 1, offset of the page start inside the copy].
pub fn dir_entries(
    dir: &BTreeMap<u64, u64>,
    copies: &BTreeMap<u64, CopyState>,
    layout: &HeapLayout,
) -> (BTreeMap<u64, [u32; 2]>, Vec<String>) {
    let mut out = BTreeMap::new();
    let mut warn = Vec::new();
    let mut high = 0;
    for (&page, id) in dir {
        if page >= DIR_ENTRIES {
            high += 1;
            continue;
        }
        let (Some(c), Some(i)) = (copies.get(id), layout.copy_index(*id)) else {
            warn.push(format!("directory page {page:#x}: copy {id} unknown"));
            continue;
        };
        out.insert(page, [i + 1, ((page << 16).wrapping_sub(c.va)) as u32]);
    }
    if high > 0 {
        warn.push(format!("{high} directory page(s) above the 40-bit address space ignored"));
    }
    (out, warn)
}

/// Runs of consecutive pages whose directory entry changes from `old` to `new`
/// (removed pages become [0, 0]): (first page, entries).
pub fn dir_updates(old: &BTreeMap<u64, [u32; 2]>, new: &BTreeMap<u64, [u32; 2]>) -> Vec<(u64, Vec<[u32; 2]>)> {
    let mut changed: BTreeMap<u64, [u32; 2]> = BTreeMap::new();
    for (p, e) in new {
        if old.get(p) != Some(e) {
            changed.insert(*p, *e);
        }
    }
    for p in old.keys() {
        if !new.contains_key(p) {
            changed.insert(*p, [0, 0]);
        }
    }
    let mut runs: Vec<(u64, Vec<[u32; 2]>)> = Vec::new();
    for (p, e) in changed {
        match runs.last_mut() {
            Some((start, v)) if *start + v.len() as u64 == p => v.push(e),
            _ => runs.push((p, vec![e])),
        }
    }
    runs
}

// ------------------------------------------------------------------------ root signature

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewKind {
    Cbv,
    Srv,
    Uav,
}

/// One root signature parameter, as far as the replayer cares.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RootParam {
    Constants { num: u32 },
    View(ViewKind),
    Table,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewTarget {
    Copy(u64),
    Dir,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Binding {
    Constants { param: u32, values: Vec<u32> },
    View { param: u32, kind: ViewKind, target: ViewTarget, offset: u64 },
    Table { param: u32, heap: u32, base: u32 },
}

/// Map a dispatch's `user_data`, `root_views` and `tables` onto root parameters.
///
/// * `user_data` -> the first ROOT_CONSTANTS parameter (zero padded / truncated); further
///   constant parameters get zeros.
/// * `root_views` slot == root parameter index (must be a root CBV/SRV/UAV).
/// * `tables[i]` -> the i-th DESCRIPTOR_TABLE parameter; unbound tables get (COPY_HEAP, 0).
pub fn bind_plan(
    params: &[RootParam],
    user_data: &[u32],
    root_views: &[(u32, u64, u64)],
    tables: &[(u32, u32)],
) -> Result<(Vec<Binding>, Vec<String>)> {
    let mut out = Vec::new();
    let mut warn = Vec::new();
    let mut bound = vec![false; params.len()];
    let mut first_constants = true;
    let mut table_i = 0usize;
    for (p, rp) in params.iter().enumerate() {
        match rp {
            RootParam::Constants { num } => {
                let mut values = if first_constants { user_data.to_vec() } else { Vec::new() };
                if first_constants && user_data.len() > *num as usize {
                    warn.push(format!("user_data has {} dwords, root constants take {num}; truncated", user_data.len()));
                }
                first_constants = false;
                values.resize(*num as usize, 0);
                out.push(Binding::Constants { param: p as u32, values });
                bound[p] = true;
            }
            RootParam::Table => {
                let (heap, base) = match tables.get(table_i) {
                    Some(t) => *t,
                    None => {
                        warn.push(format!("root parameter {p} (table) not bound by dispatch; using (COPY_HEAP, 0)"));
                        (COPY_HEAP, 0)
                    }
                };
                table_i += 1;
                out.push(Binding::Table { param: p as u32, heap, base });
                bound[p] = true;
            }
            RootParam::View(_) => {}
        }
    }
    if user_data.iter().any(|&v| v != 0) && first_constants {
        warn.push("user_data given but the root signature has no root constants".to_string());
    }
    if tables.len() > table_i {
        return Err(err!("dispatch binds {} tables, root signature has {table_i}", tables.len()));
    }
    for &(slot, copy, offset) in root_views {
        let Some(RootParam::View(kind)) = params.get(slot as usize) else {
            return Err(err!("root view slot {slot} is not a root CBV/SRV/UAV parameter ({:?})", params.get(slot as usize)));
        };
        if bound[slot as usize] {
            return Err(err!("root view slot {slot} bound twice"));
        }
        bound[slot as usize] = true;
        let target = if copy == DIR_COPY { ViewTarget::Dir } else { ViewTarget::Copy(copy) };
        out.push(Binding::View { param: slot, kind: *kind, target, offset });
    }
    if let Some(p) = bound.iter().position(|b| !b) {
        return Err(err!("root parameter {p} ({:?}) is not bound by the dispatch", params[p]));
    }
    Ok((out, warn))
}

// ------------------------------------------------------------------------ pieces

/// Chunk reference of every 64 KiB piece of `bytes`.
pub fn piece_refs(bytes: &[u8]) -> Vec<String> {
    bytes.chunks(CHUNK).map(chunk_ref).collect()
}

/// Write records for the pieces of `copy` that differ between `before` and `after`; the
/// non-zero `after` pieces are stored as blobs in `blob_dir` when given.
pub fn write_records(copy: u64, before: &[u8], after: &[u8], blob_dir: Option<&Path>) -> Result<Vec<WriteRec>> {
    if before.len() != after.len() {
        return Err(err!("copy {copy}: length changed {} -> {}", before.len(), after.len()));
    }
    let mut out = Vec::new();
    for (i, (b, a)) in before.chunks(CHUNK).zip(after.chunks(CHUNK)).enumerate() {
        if a == b {
            continue;
        }
        let after_ref = match blob_dir {
            Some(d) if a.iter().any(|&x| x != 0) => capsule::blob::write_blob(d, a)?.0,
            _ => chunk_ref(a),
        };
        out.push(WriteRec { copy, off: (i * CHUNK) as u64, len: a.len() as u64, before: chunk_ref(b), after: after_ref });
    }
    Ok(out)
}

/// Half-open byte ranges where `a` and `b` differ (compares the common prefix; a length
/// difference counts as one more range).
pub fn byte_ranges(a: &[u8], b: &[u8]) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    let n = a.len().min(b.len());
    for i in 0..n {
        if a[i] != b[i] {
            match out.last_mut() {
                Some(r) if r.1 == i => r.1 = i + 1,
                _ => out.push((i, i + 1)),
            }
        }
    }
    if a.len() != b.len() {
        out.push((n, a.len().max(b.len())));
    }
    out
}

/// "[0x20, 0x24) [0x40, 0x41) ..." with offsets shifted by `base`, at most `max` ranges.
pub fn fmt_ranges(r: &[(usize, usize)], base: u64, max: usize) -> String {
    let mut s: Vec<String> = r.iter().take(max).map(|(a, b)| format!("[{:#x}, {:#x})", base + *a as u64, base + *b as u64)).collect();
    if r.len() > max {
        s.push(format!("... ({} more)", r.len() - max));
    }
    s.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use capsule::state::Piece;

    fn copy(id: u64, va: u64, len: u64) -> CopyState {
        CopyState { id, va, len, phys: vec![], pieces: vec![Piece::Ref("0".into()); capsule::chunk_count(len)], created_seq: 0 }
    }

    #[test]
    fn layout_and_tables() {
        let l = HeapLayout::new([5, 1, 3, 1], [(2, 0), (0, 3), (2, 1), (COPY_HEAP, 9)]);
        assert_eq!(l.copy_ids, vec![1, 3, 5]);
        assert_eq!(l.regions[&0], (3, 4));
        assert_eq!(l.regions[&2], (7, 2));
        assert_eq!(l.total, 9);
        assert_eq!(l.copy_index(5), Some(2));
        assert_eq!(l.copy_index(4), None);
        assert_eq!(l.table_start(COPY_HEAP, 1).unwrap(), 1);
        assert_eq!(l.table_start(0, 2).unwrap(), 5);
        assert_eq!(l.table_start(2, 1).unwrap(), 8);
        assert!(l.table_start(2, 2).is_err());
        assert!(l.table_start(7, 0).is_err());
        assert!(l.table_start(COPY_HEAP, 3).is_err());
    }

    #[test]
    fn descriptors_from_heap_slots() {
        let mut copies = BTreeMap::new();
        copies.insert(1, copy(1, 0x10_0000_0000, 0x20000));
        copies.insert(3, copy(3, 0x10_0003_0000, 0x10001));
        let l = HeapLayout::new([1, 3, 9], [(0, 0), (0, 1), (0, 2), (0, 3)]);
        let v = |base: u64, n: u32| vec![base as u32, (base >> 32) as u32 | 0xABCD_0000, n, 0];
        let mut heap = BTreeMap::new();
        let slot = |kind: &str, desc: Vec<u32>, res: u64| HeapSlotInfo { kind: kind.into(), desc, res, title_va: 0 };
        heap.insert((0, 0), slot("buffer_uav", v(0x10_0003_0000, 0x10000), 3));
        heap.insert((0, 1), slot("buffer_srv", v(0x10_0000_0100, 0x100_0000), 1));
        heap.insert((0, 3), slot("image", vec![0; 8], 1));
        let (d, w) = heap_descriptors(&l, &copies, &heap);
        assert_eq!(d.len(), 7);
        assert_eq!(d[0], DescSpec::Uav { copy: 1, first: 0, num: 0x8000 });
        assert_eq!(d[1], DescSpec::Uav { copy: 3, first: 0, num: 0x4001 });
        assert_eq!(d[2], DescSpec::Null, "copy 9 does not exist yet");
        assert_eq!(d[3], DescSpec::Uav { copy: 3, first: 0, num: 0x4000 });
        // clamped to the end of the copy
        assert_eq!(d[4], DescSpec::Srv { copy: 1, first: 0x40, num: 0x8000 - 0x40 });
        assert_eq!(d[5], DescSpec::Null);
        assert_eq!(d[6], DescSpec::Null);
        assert_eq!(w.len(), 1);
        assert!(w[0].contains("image"));
    }

    #[test]
    fn vsharp_errors() {
        let c = copy(2, 0x1000, 0x100);
        assert!(vsharp_view(0x800, 16, &c).is_err());
        assert!(vsharp_view(0x1002, 16, &c).is_err());
        assert!(vsharp_view(0x1100, 16, &c).is_err());
        assert_eq!(vsharp_view(0x10F0, 64, &c).unwrap(), (0x3C, 4));
        assert_eq!(vsharp(&[0x10, 0xFFFF_0012, 7]), Some((0x12_0000_0010, 7)));
    }

    #[test]
    fn directory() {
        let mut copies = BTreeMap::new();
        copies.insert(1, copy(1, 0x10_0000_8000, 0x20000));
        copies.insert(4, copy(4, 0x20_0000_0000, 0x10000));
        let mut dir = BTreeMap::new();
        dir.insert(0x10_0000, 1);
        dir.insert(0x10_0001, 1);
        dir.insert(0x10_0002, 1);
        dir.insert(0x20_0000, 4);
        dir.insert(0x1_0000_0000, 4);
        let l = HeapLayout::new([1, 4], []);
        let (e, w) = dir_entries(&dir, &copies, &l);
        assert_eq!(e[&0x10_0000], [1, (-0x8000i32) as u32]);
        assert_eq!(e[&0x10_0001], [1, 0x8000]);
        assert_eq!(e[&0x10_0002], [1, 0x18000]);
        assert_eq!(e[&0x20_0000], [2, 0]);
        assert_eq!(e.len(), 4);
        assert_eq!(w.len(), 1);
        // The shader computes entry.y + (va & 0xFFFF): page start - 0x8000 + 0x8000 = copy offset 0.
        assert_eq!(e[&0x10_0000][1].wrapping_add(0x8000), 0);

        let mut new = e.clone();
        new.remove(&0x10_0001);
        new.insert(0x10_0003, [1, 0x28000]);
        new.insert(0x20_0000, [2, 4]);
        let u = dir_updates(&e, &new);
        assert_eq!(u, vec![(0x10_0001, vec![[0, 0]]), (0x10_0003, vec![[1, 0x28000]]), (0x20_0000, vec![[2, 4]])]);
        assert!(dir_updates(&new, &new).is_empty());
        let mut run = BTreeMap::new();
        run.insert(5, [1, 0]);
        run.insert(6, [1, 1]);
        assert_eq!(dir_updates(&BTreeMap::new(), &run), vec![(5, vec![[1, 0], [1, 1]])]);
    }

    #[test]
    fn root_binding() {
        use RootParam::*;
        // combine: RootConstants(6), SRV(t0), DescriptorTable(...)
        let p = [Constants { num: 6 }, View(ViewKind::Srv), Table];
        let (b, w) = bind_plan(&p, &[1, 2, 3, 4, 5, 6, 7], &[(1, DIR_COPY, 0)], &[(COPY_HEAP, 0)]).unwrap();
        assert_eq!(
            b,
            vec![
                Binding::Constants { param: 0, values: vec![1, 2, 3, 4, 5, 6] },
                Binding::Table { param: 2, heap: COPY_HEAP, base: 0 },
                Binding::View { param: 1, kind: ViewKind::Srv, target: ViewTarget::Dir, offset: 0 },
            ]
        );
        assert_eq!(w.len(), 1, "truncation warning");
        let p2 = [Constants { num: 3 }, View(ViewKind::Uav), View(ViewKind::Uav)];
        let (b, w) = bind_plan(&p2, &[9], &[(1, 1, 0), (2, 2, 16)], &[]).unwrap();
        assert!(w.is_empty());
        assert_eq!(b[0], Binding::Constants { param: 0, values: vec![9, 0, 0] });
        assert_eq!(b[2], Binding::View { param: 2, kind: ViewKind::Uav, target: ViewTarget::Copy(2), offset: 16 });
        assert!(bind_plan(&p2, &[], &[(1, 1, 0)], &[]).is_err(), "param 2 unbound");
        assert!(bind_plan(&p2, &[], &[(0, 1, 0), (1, 1, 0), (2, 1, 0)], &[]).is_err(), "slot 0 is constants");
        assert!(bind_plan(&p2, &[], &[(1, 1, 0), (2, 1, 0)], &[(0, 0)]).is_err(), "no table param");
        assert!(bind_plan(&p2, &[], &[(1, 1, 0), (1, 1, 0), (2, 1, 0)], &[]).is_err(), "twice");
        let (b, w) = bind_plan(&[Table, Table], &[], &[], &[(0, 1)]).unwrap();
        assert_eq!(b[1], Binding::Table { param: 1, heap: COPY_HEAP, base: 0 });
        assert_eq!(w.len(), 1);
    }

    #[test]
    fn piece_diffs() {
        let d = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../target/replayer_unit_{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let before = vec![0u8; CHUNK * 2 + 8];
        let mut after = before.clone();
        after[CHUNK + 3] = 1;
        after[CHUNK * 2 + 7] = 2;
        let w = write_records(7, &before, &after, Some(&d)).unwrap();
        assert_eq!(w.len(), 2);
        assert_eq!((w[0].copy, w[0].off, w[0].len, w[0].before.as_str()), (7, CHUNK as u64, CHUNK as u64, "0"));
        assert_eq!(w[1].len, 8);
        let s = capsule::BlobStore::new(&d);
        assert_eq!(s.chunk(&w[1].after, 8).unwrap(), &after[CHUNK * 2..]);
        let back = write_records(7, &after, &before, Some(&d)).unwrap();
        assert_eq!(back[0].after, "0");
        assert_eq!(piece_refs(&after)[0], "0");
        assert_eq!(piece_refs(&after)[1], w[0].after);
        assert_eq!(byte_ranges(&[0, 1, 2, 3, 4], &[0, 9, 9, 3, 5]), vec![(1, 3), (4, 5)]);
        assert_eq!(byte_ranges(&[0], &[0, 1]), vec![(1, 2)]);
        assert_eq!(fmt_ranges(&[(1, 3), (4, 5)], 0x100, 1), "[0x101, 0x103) ... (1 more)");
        std::fs::remove_dir_all(&d).unwrap();
    }
}
