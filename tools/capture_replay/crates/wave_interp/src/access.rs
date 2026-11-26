//! Trace sinks for inspection: guest memory read/write ranges per dispatch (`access.jsonl`,
//! for `capsule who-read`) and the last interpreter store to watched guest bytes (for
//! `wave_interp diff`: which instruction/lane produced a divergent value).

use crate::exec::TraceSink;
use crate::trace::{MemOp, MemSpace, Record};
use capsule::sidecar::coalesce;
use std::collections::BTreeMap;

/// One store (or atomic) to a watched byte.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoreHit {
    pub pc: u32,
    pub group: [u32; 3],
    pub wave: u32,
    pub lane: u8,
    pub visit: u32,
    pub atomic: bool,
    pub addr: u64,
    pub size: u8,
    pub value: u64,
    /// Order of the store among all watched stores of the dispatch.
    pub n: u64,
}

#[derive(Default)]
pub struct AccessSink {
    /// Collect read/write ranges (`access.jsonl`).
    pub ranges: bool,
    pub reads: Vec<(u64, u64)>,
    pub writes: Vec<(u64, u64)>,
    /// Sorted, coalesced guest ranges whose stores are recorded.
    pub watch: Vec<(u64, u64)>,
    /// Last store per watched byte address (keyed by the store's start address).
    pub last: BTreeMap<u64, StoreHit>,
    pub watched_stores: u64,
}

impl AccessSink {
    pub fn watching(mut watch: Vec<(u64, u64)>) -> AccessSink {
        coalesce(&mut watch);
        AccessSink { watch, ..Default::default() }
    }

    fn watched(&self, a: u64, b: u64) -> bool {
        let i = self.watch.partition_point(|&(_, e)| e <= a);
        self.watch.get(i).is_some_and(|&(s, _)| s < b)
    }

    /// Merged (va, len) lists.
    pub fn take_ranges(&mut self) -> (Vec<(u64, u64)>, Vec<(u64, u64)>) {
        coalesce(&mut self.reads);
        coalesce(&mut self.writes);
        let f = |v: &mut Vec<(u64, u64)>| std::mem::take(v).into_iter().map(|(a, b)| (a, b - a)).collect();
        (f(&mut self.reads), f(&mut self.writes))
    }

    /// The last store that wrote byte `va`, if any.
    pub fn writer_of(&self, va: u64) -> Option<&StoreHit> {
        self.last.range(va.saturating_sub(16)..=va).map(|(_, h)| h).filter(|h| va < h.addr + h.size as u64).max_by_key(|h| h.n)
    }
}

impl TraceSink for AccessSink {
    fn record(&mut self, r: &Record) -> std::io::Result<()> {
        for m in &r.mem {
            if m.space == MemSpace::Lds {
                continue;
            }
            let iv = (m.addr, m.addr + m.size as u64);
            let store = matches!(m.op, MemOp::Store | MemOp::Atomic);
            if self.ranges {
                if m.op != MemOp::Store {
                    self.reads.push(iv);
                }
                if store {
                    self.writes.push(iv);
                }
            }
            if store && !self.watch.is_empty() && self.watched(iv.0, iv.1) {
                self.watched_stores += 1;
                let h = StoreHit {
                    pc: r.pc,
                    group: r.group,
                    wave: r.wave,
                    lane: m.lane,
                    visit: r.visit,
                    atomic: m.op == MemOp::Atomic,
                    addr: m.addr,
                    size: m.size,
                    value: m.value,
                    n: self.watched_stores,
                };
                // A later store at a different start address may cover part of an older one:
                // drop older entries it fully covers so `writer_of` finds the newest.
                let (a, b) = iv;
                let old: Vec<u64> = self.last.range(a..b).filter(|(_, o)| o.addr + o.size as u64 <= b).map(|(&k, _)| k).collect();
                for k in old {
                    self.last.remove(&k);
                }
                self.last.insert(a, h);
            }
        }
        if self.reads.len() > 1 << 20 {
            coalesce(&mut self.reads);
        }
        if self.writes.len() > 1 << 20 {
            coalesce(&mut self.writes);
        }
        Ok(())
    }
}

/// Fan one record out to several sinks.
pub struct Tee<'a>(pub Vec<&'a mut dyn TraceSink>);

impl TraceSink for Tee<'_> {
    fn record(&mut self, r: &Record) -> std::io::Result<()> {
        for s in self.0.iter_mut() {
            s.record(r)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trace::MemAccess;

    fn rec(pc: u32, op: MemOp, addr: u64, size: u8, lane: u8) -> Record {
        Record { group: [1, 0, 0], wave: 0, pc, visit: 0, exec: !0, writes: vec![], mem: vec![MemAccess { op, space: MemSpace::Global, lane, size, addr, value: pc as u64 }] }
    }

    #[test]
    fn ranges_and_watch() {
        let mut s = AccessSink::watching(vec![(0x104, 0x108)]);
        s.ranges = true;
        s.record(&rec(4, MemOp::Load, 0x100, 8, 0)).unwrap();
        s.record(&rec(8, MemOp::Store, 0x100, 8, 3)).unwrap();
        s.record(&rec(12, MemOp::Store, 0x104, 4, 5)).unwrap();
        s.record(&rec(16, MemOp::Store, 0x200, 4, 6)).unwrap();
        assert_eq!(s.watched_stores, 2);
        let h = s.writer_of(0x105).unwrap();
        assert_eq!((h.pc, h.lane), (12, 5));
        assert_eq!(s.writer_of(0x101).map(|h| h.pc), Some(8));
        assert!(s.writer_of(0x200).is_none());
        let (r, w) = s.take_ranges();
        assert_eq!(r, vec![(0x100, 8)]);
        assert_eq!(w, vec![(0x100, 8), (0x200, 4)]);
    }
}
