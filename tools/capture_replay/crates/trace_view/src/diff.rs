//! First-difference search between two traces.

use std::collections::HashMap;
use std::fmt;

use wave_interp::trace::{MemAccess, RegFile, Record, reg_name};

use crate::Trace;

/// Identifies one instruction stream: `(thread group id, wave index within the group)`.
pub type StreamKey = ([u32; 3], u32);

/// Which of the two compared traces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    A,
    B,
}

/// Field of a memory access that differs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemField {
    /// Different number of accesses (values are the counts).
    Count,
    Op,
    Space,
    Lane,
    Size,
    Addr,
    Value,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffKind {
    /// Same step of the same wave executes a different pc (values are the two pcs).
    ControlFlow,
    /// EXEC before the instruction differs (lane = first differing bit, values = masks).
    Exec,
    /// Same register written with a different value.
    RegisterValue,
    /// The instructions write a different list of registers (register = first mismatch).
    WrittenRegisters,
    /// The `index`-th memory access of the instruction differs in `field`.
    Memory { index: usize, field: MemField },
    /// The `ended` trace has no record for this step of this wave (it ended early or never
    /// ran the wave); location fields describe the record of the other trace.
    EarlyEnd { ended: Side },
    /// All records match but the programs (code words / listing) differ. Location fields are
    /// zero except `pc`, the byte offset of the first differing code word or listing line.
    ProgramCode,
}

impl DiffKind {
    pub fn describe(&self) -> String {
        match self {
            DiffKind::ControlFlow => "control-flow divergence (different pc)".into(),
            DiffKind::Exec => "EXEC mismatch".into(),
            DiffKind::RegisterValue => "register value mismatch".into(),
            DiffKind::WrittenRegisters => "different set of written registers".into(),
            DiffKind::Memory { index, field } => {
                let f = match field {
                    MemField::Count => "number of accesses",
                    MemField::Op => "op",
                    MemField::Space => "space",
                    MemField::Lane => "lane",
                    MemField::Size => "size",
                    MemField::Addr => "address",
                    MemField::Value => "value",
                };
                format!("memory access mismatch ({f}, access #{index})")
            }
            DiffKind::EarlyEnd { ended } => {
                format!("trace {} ended early for this wave", if *ended == Side::A { "A" } else { "B" })
            }
            DiffKind::ProgramCode => "different program code (records identical)".into(),
        }
    }

    /// Short machine-friendly tag (used by the HTML viewer).
    pub fn tag(&self) -> &'static str {
        match self {
            DiffKind::ControlFlow => "pc",
            DiffKind::Exec => "exec",
            DiffKind::RegisterValue => "reg",
            DiffKind::WrittenRegisters => "regset",
            DiffKind::Memory { .. } => "mem",
            DiffKind::EarlyEnd { .. } => "end",
            DiffKind::ProgramCode => "code",
        }
    }
}

/// The first point where two traces disagree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Difference {
    pub group: [u32; 3],
    pub wave: u32,
    pub pc: u32,
    pub visit: u32,
    /// 0-based position of the record within its `(group, wave)` stream.
    pub step: usize,
    /// `None` when not applicable (control flow, SGPR/SCC, scalar memory access, ...).
    pub lane: Option<u8>,
    /// Register name (`v3`, `s5`, `vcc_lo`, `scc`, `exec`), when applicable.
    pub register: Option<String>,
    pub value_a: Option<u64>,
    pub value_b: Option<u64>,
    pub kind: DiffKind,
    /// Global record indices of the aligned records in A and B.
    pub index_a: Option<usize>,
    pub index_b: Option<usize>,
    /// The headers' code words or listings differ (a warning; records are still compared).
    pub program_differs: bool,
}

impl Difference {
    /// Hex width (digits) used for printing the values.
    fn value_digits(&self) -> usize {
        match self.kind {
            DiffKind::Exec => 16,
            DiffKind::Memory { field: MemField::Addr | MemField::Value, .. } => 16,
            DiffKind::ControlFlow => 4,
            DiffKind::Memory { .. } => 1,
            _ => 8,
        }
    }

    pub fn format_value(&self, v: Option<u64>) -> String {
        match v {
            Some(v) => format!("0x{:0w$x}", v, w = self.value_digits()),
            None => "n/a".into(),
        }
    }
}

impl fmt::Display for Difference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let g = self.group;
        write!(f, "{}: ", self.kind.describe())?;
        if self.kind != DiffKind::ProgramCode {
            write!(f, "group ({},{},{}) wave {} step {} ", g[0], g[1], g[2], self.wave, self.step)?;
        }
        write!(f, "pc 0x{:04x} visit {}", self.pc, self.visit)?;
        let lane = self.lane.map_or("n/a".to_string(), |l| l.to_string());
        let reg = self.register.as_deref().unwrap_or("n/a");
        write!(f, " lane {lane} register {reg}")?;
        if self.value_a.is_some() || self.value_b.is_some() {
            write!(f, " A={} B={}", self.format_value(self.value_a), self.format_value(self.value_b))?;
        }
        Ok(())
    }
}

/// True when the two headers describe different programs (code words, listing or wave size).
pub fn program_differs(a: &Trace, b: &Trace) -> bool {
    a.0.code != b.0.code || a.0.listing != b.0.listing || a.0.wave_size != b.0.wave_size
}

fn first_program_difference_pc(a: &Trace, b: &Trace) -> u32 {
    let (ca, cb) = (&a.0.code, &b.0.code);
    if let Some(i) = (0..ca.len().max(cb.len())).find(|&i| ca.get(i) != cb.get(i)) {
        return (i * 4) as u32;
    }
    let (la, lb) = (&a.0.listing, &b.0.listing);
    (0..la.len().max(lb.len()))
        .find(|&i| la.get(i) != lb.get(i))
        .and_then(|i| la.get(i).or(lb.get(i)).map(|l| l.0))
        .unwrap_or(0)
}

/// Global record indices of every `(group, wave)` stream, in execution order.
pub(crate) fn streams(recs: &[Record]) -> HashMap<StreamKey, Vec<usize>> {
    let mut m: HashMap<StreamKey, Vec<usize>> = HashMap::new();
    for (i, r) in recs.iter().enumerate() {
        m.entry((r.group, r.wave)).or_default().push(i);
    }
    m
}

struct Mismatch {
    kind: DiffKind,
    lane: Option<u8>,
    register: Option<String>,
    value_a: Option<u64>,
    value_b: Option<u64>,
}

fn mm(kind: DiffKind, lane: Option<u8>, register: Option<String>, a: u64, b: u64) -> Option<Mismatch> {
    Some(Mismatch { kind, lane, register, value_a: Some(a), value_b: Some(b) })
}

fn compare_mem(i: usize, a: &MemAccess, b: &MemAccess) -> Option<Mismatch> {
    let lane = if a.lane == 255 { None } else { Some(a.lane) };
    let fields = [
        (MemField::Op, a.op as u64, b.op as u64),
        (MemField::Space, a.space as u64, b.space as u64),
        (MemField::Lane, a.lane as u64, b.lane as u64),
        (MemField::Size, a.size as u64, b.size as u64),
        (MemField::Addr, a.addr, b.addr),
        (MemField::Value, a.value, b.value),
    ];
    let (field, va, vb) = fields.into_iter().find(|(_, x, y)| x != y)?;
    mm(DiffKind::Memory { index: i, field }, lane, None, va, vb)
}

fn compare(a: &Record, b: &Record) -> Option<Mismatch> {
    if a.pc != b.pc || a.visit != b.visit {
        return mm(DiffKind::ControlFlow, None, None, a.pc as u64, b.pc as u64);
    }
    if a.exec != b.exec {
        let lane = (a.exec ^ b.exec).trailing_zeros() as u8;
        return mm(DiffKind::Exec, Some(lane), Some("exec".into()), a.exec, b.exec);
    }
    let n = a.writes.len().max(b.writes.len());
    for i in 0..n {
        let (wa, wb) = (a.writes.get(i), b.writes.get(i));
        if wa.map(|w| (w.file, w.index)) != wb.map(|w| (w.file, w.index)) {
            let w = wa.or(wb).unwrap();
            let register = Some(reg_name(w.file, w.index));
            return Some(Mismatch { kind: DiffKind::WrittenRegisters, lane: None, register, value_a: None, value_b: None });
        }
    }
    for (wa, wb) in a.writes.iter().zip(&b.writes) {
        let name = || Some(reg_name(wa.file, wa.index));
        if wa.file == RegFile::Vgpr {
            for lane in 0..64usize {
                if (a.exec >> lane) & 1 == 0 {
                    continue;
                }
                let (x, y) = (wa.values.get(lane).copied(), wb.values.get(lane).copied());
                if x != y {
                    let (x, y) = (x.unwrap_or(0) as u64, y.unwrap_or(0) as u64);
                    return mm(DiffKind::RegisterValue, Some(lane as u8), name(), x, y);
                }
            }
        } else {
            let (x, y) = (wa.values.first().copied(), wb.values.first().copied());
            if x != y {
                return mm(DiffKind::RegisterValue, None, name(), x.unwrap_or(0) as u64, y.unwrap_or(0) as u64);
            }
        }
    }
    if a.mem.len() != b.mem.len() {
        let i = a.mem.len().min(b.mem.len());
        let kind = DiffKind::Memory { index: i, field: MemField::Count };
        return mm(kind, None, None, a.mem.len() as u64, b.mem.len() as u64);
    }
    a.mem.iter().zip(&b.mem).enumerate().find_map(|(i, (x, y))| compare_mem(i, x, y))
}

/// Find the first point where traces `a` and `b` disagree; `None` when they are identical.
///
/// Alignment: records are grouped into streams by `(group, wave)`; the k-th record of a stream
/// in A is paired with the k-th record of the same stream in B (so the interleaving of waves,
/// which depends on scheduling, does not matter). Pairs are visited in A's global order, and
/// within a pair the checks are, in order: pc/visit (control flow), EXEC, the list of written
/// registers, register values in write order, then memory accesses in order. After all of A,
/// any stream that has more records in B than in A reports "A ended early" at B's first extra
/// record (in B's global order). If all records match but the program code differs, a
/// [`DiffKind::ProgramCode`] difference is returned.
///
/// VGPR values are compared only for lanes active in the record's EXEC: inactive lanes keep
/// stale contents and are not results of the instruction. SGPR/SCC writes are compared as one
/// scalar value (lane = `None`).
pub fn first_difference(a: &Trace, b: &Trace) -> Option<Difference> {
    let program_differs = program_differs(a, b);
    let streams_b = streams(&b.1);
    let mut pos_a: HashMap<StreamKey, usize> = HashMap::new();
    let at = |r: &Record, step: usize, ia: Option<usize>, ib: Option<usize>, m: Mismatch| Difference {
        group: r.group,
        wave: r.wave,
        pc: r.pc,
        visit: r.visit,
        step,
        lane: m.lane,
        register: m.register,
        value_a: m.value_a,
        value_b: m.value_b,
        kind: m.kind,
        index_a: ia,
        index_b: ib,
        program_differs,
    };
    let end = |ended| Mismatch { kind: DiffKind::EarlyEnd { ended }, lane: None, register: None, value_a: None, value_b: None };
    for (ia, ra) in a.1.iter().enumerate() {
        let key = (ra.group, ra.wave);
        let slot = pos_a.entry(key).or_insert(0);
        let step = *slot;
        *slot += 1;
        match streams_b.get(&key).and_then(|s| s.get(step)) {
            None => return Some(at(ra, step, Some(ia), None, end(Side::B))),
            Some(&ib) => {
                if let Some(m) = compare(ra, &b.1[ib]) {
                    return Some(at(ra, step, Some(ia), Some(ib), m));
                }
            }
        }
    }
    let mut pos_b: HashMap<StreamKey, usize> = HashMap::new();
    for (ib, rb) in b.1.iter().enumerate() {
        let key = (rb.group, rb.wave);
        let slot = pos_b.entry(key).or_insert(0);
        let step = *slot;
        *slot += 1;
        if step >= pos_a.get(&key).copied().unwrap_or(0) {
            return Some(at(rb, step, None, Some(ib), end(Side::A)));
        }
    }
    program_differs.then(|| Difference {
        group: [0; 3],
        wave: 0,
        pc: first_program_difference_pc(a, b),
        visit: 0,
        step: 0,
        lane: None,
        register: None,
        value_a: None,
        value_b: None,
        kind: DiffKind::ProgramCode,
        index_a: None,
        index_b: None,
        program_differs,
    })
}
