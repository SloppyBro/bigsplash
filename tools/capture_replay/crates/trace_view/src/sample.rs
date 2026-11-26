//! Small synthetic traces used by tests (two waves, a loop, VGPR/SGPR writes, LDS, global and
//! scalar memory accesses). Hidden from the docs; not part of the stable API.

use std::collections::HashMap;

use wave_interp::trace::{Header, MemAccess, MemOp, MemSpace, Record, RegFile, RegWrite, TraceWriter};

use crate::Trace;

pub const LISTING: [(u32, &str); 13] = [
    (0, "s_mov_b32 s0, 0"),
    (4, "v_mov_b32 v1, 0"),
    (8, "v_add_u32 v3, v1, v0"),
    (12, "ds_write_b32 v2, v3"),
    (16, "s_add_u32 s0, s0, 1"),
    (20, "s_cmp_lt_u32 s0, 4"),
    (24, "s_cbranch_scc1 0xfffc"),
    (28, "s_barrier"),
    (32, "global_load_dword v4, v[5:6], off"),
    (36, "v_cmp_gt_u32 vcc, 32, v0"),
    (40, "s_and_saveexec_b64 s[2:3], vcc"),
    (44, "s_load_dword s4, s[0:1], 0x10"),
    (48, "s_endpgm"),
];

/// Loop iterations of the `pc 8..=24` loop (so those pcs have visits `0..4`).
pub const ITERATIONS: u32 = 4;
/// EXEC of wave 0 and wave 1 at entry.
pub const EXEC: [u64; 2] = [u64::MAX, 0x0000_00ff_ffff_ffff];

fn v(file: RegFile, index: u16, values: Vec<u32>) -> RegWrite {
    RegWrite { file, index, values }
}
fn s(index: u16, value: u32) -> RegWrite {
    v(RegFile::Sgpr, index, vec![value])
}
fn scc(value: bool) -> RegWrite {
    v(RegFile::Scc, 0, vec![value as u32])
}
fn active(exec: u64) -> impl Iterator<Item = u8> {
    (0..64u8).filter(move |l| (exec >> l) & 1 == 1)
}

struct Wave {
    id: u32,
    exec: u64,
    visits: HashMap<u32, u32>,
}

impl Wave {
    fn rec(&mut self, pc: u32, writes: Vec<RegWrite>, mem: Vec<MemAccess>) -> Record {
        let n = self.visits.entry(pc).or_insert(0);
        let visit = *n;
        *n += 1;
        Record { group: [0, 0, 0], wave: self.id, pc, visit, exec: self.exec, writes, mem }
    }

    fn part1(&mut self, out: &mut Vec<Record>) {
        let w = self.id;
        out.push(self.rec(0, vec![s(0, 0)], vec![]));
        out.push(self.rec(4, vec![v(RegFile::Vgpr, 1, vec![0; 64])], vec![]));
        for it in 0..ITERATIONS {
            let v3: Vec<u32> = (0..64).map(|l| l * 7 + it * 1000 + w * 100_000).collect();
            let lds = active(self.exec)
                .map(|l| MemAccess {
                    op: MemOp::Store,
                    space: MemSpace::Lds,
                    lane: l,
                    size: 4,
                    addr: (w * 256 + l as u32 * 4) as u64,
                    value: v3[l as usize] as u64,
                })
                .collect();
            out.push(self.rec(8, vec![v(RegFile::Vgpr, 3, v3)], vec![]));
            out.push(self.rec(12, vec![], lds));
            out.push(self.rec(16, vec![s(0, it + 1), scc(false)], vec![]));
            out.push(self.rec(20, vec![scc(it + 1 < ITERATIONS)], vec![]));
            out.push(self.rec(24, vec![], vec![]));
        }
        out.push(self.rec(28, vec![], vec![]));
    }

    fn part2(&mut self, out: &mut Vec<Record>) {
        let w = self.id;
        let v4: Vec<u32> = (0..64).map(|l| l * 3 + w).collect();
        let loads = active(self.exec)
            .map(|l| MemAccess {
                op: MemOp::Load,
                space: MemSpace::Global,
                lane: l,
                size: 4,
                addr: 0x1000_0000 + w as u64 * 0x100 + l as u64 * 4,
                value: v4[l as usize] as u64,
            })
            .collect();
        out.push(self.rec(32, vec![v(RegFile::Vgpr, 4, v4)], loads));
        let vcc = self.exec & 0xffff_ffff;
        out.push(self.rec(36, vec![s(106, vcc as u32), s(107, (vcc >> 32) as u32)], vec![]));
        let old = self.exec;
        let new = old & vcc;
        out.push(self.rec(
            40,
            vec![s(2, old as u32), s(3, (old >> 32) as u32), s(126, new as u32), s(127, (new >> 32) as u32), scc(new != 0)],
            vec![],
        ));
        self.exec = new;
        let sm = MemAccess { op: MemOp::Load, space: MemSpace::Scalar, lane: 255, size: 4, addr: 0x2000_0010, value: 42 };
        out.push(self.rec(44, vec![s(4, 42)], vec![sm]));
        out.push(self.rec(48, vec![], vec![]));
    }
}

pub fn header() -> Header {
    Header {
        wave_size: 64,
        name: "sample_loop".into(),
        code: LISTING.iter().map(|(pc, _)| 0xbe80_0000 | pc).collect(),
        listing: LISTING.iter().map(|(pc, t)| (*pc, t.to_string())).collect(),
    }
}

/// Records of the sample program in interpreter order (wave 0 and 1 interleaved at a barrier).
pub fn records() -> Vec<Record> {
    let mut waves: Vec<Wave> = (0..2).map(|id| Wave { id, exec: EXEC[id as usize], visits: HashMap::new() }).collect();
    let mut out = Vec::new();
    for w in &mut waves {
        w.part1(&mut out);
    }
    for w in &mut waves {
        w.part2(&mut out);
    }
    out
}

/// Serialise a trace with [`TraceWriter`].
pub fn to_bytes(t: &Trace) -> Vec<u8> {
    let mut w = TraceWriter::new(Vec::new(), &t.0).expect("write header");
    for r in &t.1 {
        w.record(r).expect("write record");
    }
    w.finish().expect("finish")
}

/// The sample trace, written with [`TraceWriter`] and parsed back.
pub fn trace() -> Trace {
    wave_interp::trace::parse(&to_bytes(&(header(), records()))).expect("parse sample trace")
}
