//! Synthetic capsules for tests: a few copies and a chain of three compute dispatches with
//! known results. The guest programs are real GFX10.3 wave64 machine code (sources in
//! `synth_asm/*.s`, assembled with `tools/amdgpu_asm.py`), and equivalent HLSL is provided so
//! a replayer can compile DXIL for them.
//!
//! Layout (section 1 holds A, B, C, T contiguously; VA_ALIAS maps A's first page again):
//! * copy 1 `A`  at VA_A, 128 KiB, `A[i] = 7*i + 1` (u32)
//! * copy 2 `B`  at VA_B, 64 KiB, zero
//! * copy 3 `C`  at VA_C, 64 KiB, zero
//! * copy 4 `T`  at VA_T, 4 KiB, buffer descriptors (V#) for A, B, C at offsets 0, 16, 32
//! * copy 5 `A'` at VA_ALIAS, 64 KiB, aliases A's first physical page
//!
//! Dispatches: `fill` (B[i] = 3*A[i] + 5, i < 1024), a `cpu_write` A[4..8] = 1000..1003,
//! `combine` (C[i] = B[i] + A[i+1] through raw guest addresses, i < 1024), `prefix`
//! (B[0x1000 + i] = C[0] + ... + C[i], i < 256, one 256-thread group using LDS + s_barrier).

use crate::event::{Event, Launch};
use crate::writer::Writer;
use crate::{COPY_HEAP, DIR_COPY, Result};
use std::collections::BTreeMap;
use std::path::Path;

pub const VA_A: u64 = 0x10_0000_0000;
pub const VA_B: u64 = 0x10_0002_0000;
pub const VA_C: u64 = 0x10_0003_0000;
pub const VA_T: u64 = 0x10_0004_0000;
pub const VA_ALIAS: u64 = 0x20_0000_0000;
pub const LEN_A: u64 = 0x20000;
pub const LEN_B: u64 = 0x10000;
pub const LEN_C: u64 = 0x10000;
pub const LEN_T: u64 = 0x1000;
pub const COPY_A: u64 = 1;
pub const COPY_B: u64 = 2;
pub const COPY_C: u64 = 3;
pub const COPY_T: u64 = 4;
pub const COPY_ALIAS: u64 = 5;
pub const K: u32 = 5;
pub const N: usize = 1024;
pub const PREFIX_N: usize = 256;
pub const PREFIX_OUT: usize = 0x1000;

/// Guest programs (assembled from `synth_asm/<name>.s`; see that file for the source text).
pub const FILL_CODE: &[u32] = &[
    0xf40c0100, 0xfa000000, 0xd7460001, 0x04010c03, 0x34020282, 0xbf8cc07f, 0xe0301000, 0x80010201,
    0xbf8c3f70, 0xd5690002, 0x02010702, 0x4a040402, 0xe0701000, 0x80020201, 0xbf810000,
];
pub const COMBINE_CODE: &[u32] = &[
    0xd7460001, 0x04010c06, 0x34020282, 0xdc308000, 0x02000001, 0x4a060284, 0xdc308000, 0x04020003,
    0xd70f6a05, 0x02020204, 0x7e0c0205, 0x500c0c80, 0xbf8c3f70, 0x4a040902, 0xdc708000, 0x007d0205,
    0xbf810000,
];
pub const PREFIX_CODE: &[u32] = &[
    0xf40c0100, 0xfa000010, 0x34020082, 0xb00d4000, 0xbf8cc07f, 0xe0301000, 0x80020201, 0xbf8c3f70,
    0xd8340000, 0x00000201, 0xbe8c0381, 0xbf8cc07f, 0xbf8a0000, 0x7d86000c, 0x4e06000c, 0x34060682,
    0xbe8e246a, 0xd8d80000, 0x04000003, 0xbf8cc07f, 0x4a040902, 0x88fe0e7e, 0xbf8a0000, 0xd8340000,
    0x00000201, 0x8f0c810c, 0xb68c0100, 0xbf85ffef, 0xe0701000, 0x0d010201, 0xbf810000,
];

pub const FILL_ASM: &str = include_str!("../synth_asm/fill.s");
pub const COMBINE_ASM: &str = include_str!("../synth_asm/combine.s");
pub const PREFIX_ASM: &str = include_str!("../synth_asm/prefix.s");

/// HLSL equivalents. Each defines its root signature as the macro `RS`
/// (compile with `dxc -T cs_6_0 -E main` and `dxc -T rootsig_1_1 -E RS`).
pub const FILL_HLSL: &str = r#"#define RS "RootConstants(num32BitConstants=3, b0), UAV(u0), UAV(u1)"
cbuffer UserData : register(b0) { uint t_lo; uint t_hi; uint k; };
RWByteAddressBuffer A : register(u0);
RWByteAddressBuffer B : register(u1);
[RootSignature(RS)]
[numthreads(64, 1, 1)]
void main(uint3 gid : SV_DispatchThreadID) {
    uint off = gid.x * 4;
    B.Store(off, A.Load(off) * 3 + k);
}
"#;

pub const COMBINE_HLSL: &str = r#"#define RS "RootConstants(num32BitConstants=6, b0), SRV(t0), DescriptorTable(UAV(u0, space=1, numDescriptors=unbounded))"
cbuffer UserData : register(b0) { uint b_lo; uint b_hi; uint a_lo; uint a_hi; uint c_lo; uint c_hi; };
ByteAddressBuffer Dir : register(t0);
RWByteAddressBuffer Copies[] : register(u0, space1);
// Directory entry per 64 KiB guest page: x = copy view index + 1 (0 = unmapped),
// y = byte offset of the page start inside that copy.
uint2 locate(uint lo, uint hi, uint off) {
    uint lo2 = lo + off;
    uint hi2 = hi + (lo2 < lo ? 1u : 0u);
    uint page = (lo2 >> 16) | ((hi2 & 0xFFu) << 16);
    uint2 e = Dir.Load2(page * 8);
    return uint2(e.x - 1, e.y + (lo2 & 0xFFFFu));
}
uint load_raw(uint lo, uint hi, uint off) {
    uint2 l = locate(lo, hi, off);
    return Copies[NonUniformResourceIndex(l.x)].Load(l.y);
}
void store_raw(uint lo, uint hi, uint off, uint v) {
    uint2 l = locate(lo, hi, off);
    Copies[NonUniformResourceIndex(l.x)].Store(l.y, v);
}
[RootSignature(RS)]
[numthreads(64, 1, 1)]
void main(uint3 gid : SV_DispatchThreadID) {
    uint off = gid.x * 4;
    store_raw(c_lo, c_hi, off, load_raw(b_lo, b_hi, off) + load_raw(a_lo, a_hi, off + 4));
}
"#;

pub const PREFIX_HLSL: &str = r#"#define RS "RootConstants(num32BitConstants=2, b0), UAV(u0), DescriptorTable(UAV(u1))"
RWByteAddressBuffer B : register(u0);
RWByteAddressBuffer C : register(u1);
groupshared uint xs[256];
[RootSignature(RS)]
[numthreads(256, 1, 1)]
void main(uint tid : SV_GroupIndex) {
    uint x = C.Load(tid * 4);
    xs[tid] = x;
    for (uint d = 1; d < 256; d <<= 1) {
        GroupMemoryBarrierWithGroupSync();
        uint y = tid >= d ? xs[tid - d] : 0;
        GroupMemoryBarrierWithGroupSync();
        x += y;
        xs[tid] = x;
    }
    B.Store(0x4000 + tid * 4, x);
}
"#;

/// (name, guest code, HLSL)
pub fn programs() -> [(&'static str, &'static [u32], &'static str); 3] {
    [("fill", FILL_CODE, FILL_HLSL), ("combine", COMBINE_CODE, COMBINE_HLSL), ("prefix", PREFIX_CODE, PREFIX_HLSL)]
}

/// Host shader binaries for one synth program.
#[derive(Clone, Debug, Default)]
pub struct ShaderBins {
    pub dxil: Vec<u8>,
    pub rootsig: Vec<u8>,
}

#[derive(Clone, Debug, Default)]
pub struct SynthOptions {
    /// Keyed by program name ("fill", "combine", "prefix"); missing entries get empty blobs.
    pub shaders: BTreeMap<String, ShaderBins>,
}

#[derive(Clone, Debug, Default)]
pub struct SynthInfo {
    /// (program name, pipeline hash, dispatch seq)
    pub dispatches: Vec<(String, String, u64)>,
}

/// Expected copy contents after each step.
#[derive(Clone, Debug)]
pub struct Expected {
    pub a0: Vec<u8>,
    pub a1: Vec<u8>,
    pub b_fill: Vec<u8>,
    pub c_combine: Vec<u8>,
    pub b_prefix: Vec<u8>,
}

fn words_to_bytes(w: &[u32]) -> Vec<u8> {
    w.iter().flat_map(|x| x.to_le_bytes()).collect()
}

fn rd(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap())
}

fn wr(b: &mut [u8], i: usize, v: u32) {
    b[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
}

/// GFX10 raw buffer descriptor (V#): stride 0, `num_records` bytes, OOB_SELECT = raw.
/// Field layout from Mesa `sid.h` (SQ_BUF_RSRC_WORD0..3, GFX10 variants).
pub fn buffer_vsharp(base: u64, num_records: u32) -> [u32; 4] {
    let dst_sel = 4 | (5 << 3) | (6 << 6) | (7 << 9);
    let format_32_float = 22u32 << 12;
    let resource_level = 1 << 24;
    let oob_raw = 3 << 28;
    [base as u32, (base >> 32) as u32 & 0xFFFF, num_records, dst_sel | format_32_float | resource_level | oob_raw]
}

pub fn pipeline_hash(code: &[u32]) -> String {
    crate::hash_hex(&words_to_bytes(code))[..16].to_string()
}

pub fn expected() -> Expected {
    let mut a0 = vec![0u8; LEN_A as usize];
    for i in 0..(LEN_A as usize / 4) {
        wr(&mut a0, i, 7 * i as u32 + 1);
    }
    let mut b = vec![0u8; LEN_B as usize];
    for i in 0..N {
        wr(&mut b, i, rd(&a0, i).wrapping_mul(3).wrapping_add(K));
    }
    let b_fill = b.clone();
    let mut a1 = a0.clone();
    for i in 0..4 {
        wr(&mut a1, 4 + i, 1000 + i as u32);
    }
    let mut c = vec![0u8; LEN_C as usize];
    for i in 0..N {
        wr(&mut c, i, rd(&b, i).wrapping_add(rd(&a1, i + 1)));
    }
    let mut acc = 0u32;
    for i in 0..PREFIX_N {
        acc = acc.wrapping_add(rd(&c, i));
        wr(&mut b, PREFIX_OUT + i, acc);
    }
    Expected { a0, a1, b_fill, c_combine: c, b_prefix: b }
}

fn launch(threads: u32, user_sgprs: u32, tgid_x: bool, lds: u32) -> Launch {
    Launch { threads: [threads, 1, 1], user_sgprs, tgid: [tgid_x, false, false], lds, ..Launch::default() }
}

/// Locate a DXC compiler: `LAYER_DXC`, then `dxc.exe`/`dxc` on `PATH`.
pub fn find_dxc() -> Option<std::path::PathBuf> {
    if let Some(p) = std::env::var_os("LAYER_DXC") {
        let p = std::path::PathBuf::from(p);
        if p.is_file() {
            return Some(p);
        }
    }
    let path = std::env::var_os("PATH")?;
    for d in std::env::split_paths(&path) {
        for n in ["dxc.exe", "dxc"] {
            let p = d.join(n);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

/// Compile the synth HLSL programs with `dxc` (`cs_6_0` + `rootsig_1_1`), using `work` for
/// temporary files.
pub fn compile_hlsl(dxc: &Path, work: &Path) -> Result<SynthOptions> {
    std::fs::create_dir_all(work)?;
    let mut opts = SynthOptions::default();
    for (name, _, hlsl) in programs() {
        let src = work.join(format!("{name}.hlsl"));
        std::fs::write(&src, hlsl)?;
        let mut bins = ShaderBins::default();
        for (profile, entry, ext) in [("cs_6_0", "main", "dxil"), ("rootsig_1_1", "RS", "rs")] {
            let out = work.join(format!("{name}.{ext}"));
            let o = std::process::Command::new(dxc)
                .arg("-nologo")
                .args(["-T", profile, "-E", entry, "-Fo"])
                .arg(&out)
                .arg(&src)
                .output()?;
            if !o.status.success() {
                return Err(crate::err!(
                    "dxc {name} {profile}: {}{}",
                    String::from_utf8_lossy(&o.stdout),
                    String::from_utf8_lossy(&o.stderr)
                ));
            }
            let b = std::fs::read(&out)?;
            if ext == "dxil" { bins.dxil = b } else { bins.rootsig = b }
        }
        opts.shaders.insert(name.to_string(), bins);
    }
    Ok(opts)
}

/// Write the synthetic capsule into `dir`.
pub fn write(dir: &Path, opts: &SynthOptions) -> Result<SynthInfo> {
    let w = Writer::create(dir)?;
    let e = expected();
    w.emit(Event::Label { text: "capsule synth v1".into() })?;
    w.emit(Event::PageMap { va: VA_A, len: 0x50000, section: 1, offset: 0, kind: "rw".into() })?;
    w.emit(Event::PageMap { va: VA_ALIAS, len: 0x10000, section: 1, offset: 0, kind: "rw".into() })?;

    let mut t = vec![0u8; LEN_T as usize];
    for (k, (va, len)) in [(VA_A, LEN_A), (VA_B, LEN_B), (VA_C, LEN_C)].iter().enumerate() {
        for (j, d) in buffer_vsharp(*va, *len as u32).iter().enumerate() {
            wr(&mut t, k * 4 + j, *d);
        }
    }
    let zero_b = vec![0u8; LEN_B as usize];
    let copies: [(u64, u64, u64, u64, &[u8]); 5] = [
        (COPY_A, VA_A, LEN_A, 0, &e.a0),
        (COPY_B, VA_B, LEN_B, 0x20000, &zero_b),
        (COPY_C, VA_C, LEN_C, 0x30000, &zero_b),
        (COPY_T, VA_T, LEN_T, 0x40000, &t),
        (COPY_ALIAS, VA_ALIAS, 0x10000, 0, &e.a0[..0x10000]),
    ];
    for (id, va, len, phys_off, bytes) in copies {
        let chunks = w.put_chunks(bytes)?;
        let phys = (0..chunks.len()).map(|i| (1u32, phys_off + i as u64 * 0x10000)).collect();
        w.emit(Event::Copy { id, va, len, phys, title: chunks.clone(), gpu: chunks })?;
    }

    let mut hashes = BTreeMap::new();
    for (name, code, _) in programs() {
        let bins = opts.shaders.get(name).cloned().unwrap_or_default();
        let hash = pipeline_hash(code);
        hashes.insert(name, hash.clone());
        let l = match name {
            "fill" => launch(64, 3, true, 0),
            "combine" => launch(64, 6, true, 0),
            _ => launch(256, 2, false, 1024),
        };
        w.emit(Event::Pipeline {
            hash,
            stage: "cs".into(),
            console: w.put_blob(&words_to_bytes(code))?,
            dxil: w.put_blob(&bins.dxil)?,
            rootsig: w.put_blob(&bins.rootsig)?,
            wave: 64,
            switches: vec![],
            launch: Some(l),
        })?;
    }
    let vc = buffer_vsharp(VA_C, LEN_C as u32);
    w.emit(Event::HeapSlot { heap: 0, slot: 0, kind: "buffer_uav".into(), desc: vc.to_vec(), res: COPY_C, title_va: VA_C })?;
    w.emit(Event::List { id: 1, queue: 0 })?;

    let mut info = SynthInfo::default();
    let lo = |v: u64| v as u32;
    let hi = |v: u64| (v >> 32) as u32;
    let after = |seq: u64, copy: u64, bytes: &[u8]| -> Result<()> {
        let piece_hashes = w.put_chunks(bytes)?;
        w.emit(Event::After { dispatch: seq, copy, piece_hashes })?;
        Ok(())
    };

    let s = w.emit(Event::Dispatch {
        list: 1,
        pipeline: hashes["fill"].clone(),
        groups: Some([(N / 64) as u32, 1, 1]),
        indirect: None,
        user_data: vec![lo(VA_T), hi(VA_T), K],
        root_views: vec![(1, COPY_A, 0), (2, COPY_B, 0)],
        tables: vec![],
        declared_writes: vec![(COPY_B, 0, N as u64 * 4)],
    })?;
    info.dispatches.push(("fill".into(), hashes["fill"].clone(), s));
    after(s, COPY_B, &e.b_fill)?;

    let upd: Vec<u8> = (1000u32..1004).flat_map(|v| v.to_le_bytes()).collect();
    let chunks = w.put_chunks(&upd)?;
    w.emit(Event::CpuWrite { copy: COPY_A, off: 16, len: 16, chunks })?;

    let s = w.emit(Event::Dispatch {
        list: 1,
        pipeline: hashes["combine"].clone(),
        groups: Some([(N / 64) as u32, 1, 1]),
        indirect: None,
        user_data: vec![lo(VA_B), hi(VA_B), lo(VA_A), hi(VA_A), lo(VA_C), hi(VA_C)],
        root_views: vec![(1, DIR_COPY, 0)],
        tables: vec![(COPY_HEAP, 0)],
        declared_writes: vec![(COPY_C, 0, N as u64 * 4)],
    })?;
    info.dispatches.push(("combine".into(), hashes["combine"].clone(), s));
    after(s, COPY_C, &e.c_combine)?;

    let s = w.emit(Event::Dispatch {
        list: 1,
        pipeline: hashes["prefix"].clone(),
        groups: Some([1, 1, 1]),
        indirect: None,
        user_data: vec![lo(VA_T), hi(VA_T)],
        root_views: vec![(1, COPY_B, 0)],
        tables: vec![(0, 0)],
        declared_writes: vec![(COPY_B, PREFIX_OUT as u64 * 4, PREFIX_N as u64 * 4)],
    })?;
    info.dispatches.push(("prefix".into(), hashes["prefix"].clone(), s));
    after(s, COPY_B, &e.b_prefix)?;

    w.emit(Event::Submit { list: 1, fence: 1 })?;
    for (va, off, len, src) in [
        (VA_B, 0usize, N * 4, &e.b_prefix),
        (VA_B + PREFIX_OUT as u64 * 4, PREFIX_OUT * 4, PREFIX_N * 4, &e.b_prefix),
        (VA_C, 0, N * 4, &e.c_combine),
    ] {
        let chunks = w.put_chunks(&src[off..off + len])?;
        w.emit(Event::Merge { va, len: len as u64, chunks })?;
    }
    w.emit(Event::Fence { value: 1 })?;
    w.emit(Event::Label { text: "end".into() })?;
    w.close()?;
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reader::Capsule;
    use crate::state::State;

    #[test]
    fn synth_state_matches_expected() {
        let d = std::env::temp_dir().join(format!("capsule_synth_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let info = write(&d, &SynthOptions::default()).unwrap();
        assert_eq!(info.dispatches.len(), 3);
        let e = expected();
        let cap = Capsule::open(&d).unwrap();
        let mut s = State::at(&cap, Some(info.dispatches[0].2)).unwrap();
        assert_eq!(s.copy_bytes(COPY_A).unwrap(), e.a0);
        assert_eq!(s.copy_bytes(COPY_B).unwrap(), vec![0; LEN_B as usize]);
        assert_eq!(s.guest_aliases(VA_A + 8), vec![VA_ALIAS + 8]);
        let al = s.aliases().unwrap();
        assert_eq!(al.len(), 1);
        assert_eq!((al[0].a, al[0].b), (COPY_A, COPY_ALIAS));
        s = State::at(&cap, None).unwrap();
        assert_eq!(s.copy_bytes(COPY_A).unwrap(), e.a1);
        assert_eq!(s.copy_bytes(COPY_B).unwrap(), e.b_prefix);
        assert_eq!(s.copy_bytes(COPY_C).unwrap(), e.c_combine);
        // Guest memory saw the CPU write and the merges; the alias copy's GPU bytes are stale.
        assert_eq!(s.guest_read(VA_ALIAS + 16, 4).unwrap(), 1000u32.to_le_bytes());
        assert_eq!(s.copy_read(COPY_ALIAS, 16, 4).unwrap(), 29u32.to_le_bytes());
        assert_eq!(s.guest_read(VA_B, LEN_B).unwrap(), e.b_prefix);
        assert_eq!(rd(&e.b_fill, 2), 3 * 15 + 5);
        assert_eq!(rd(&e.c_combine, 3), rd(&e.b_fill, 3) + 1000);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
