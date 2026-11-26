//! Wave/group state, the scheduler (each wave runs to its next `s_barrier`), scalar ALU,
//! scalar memory, LDS (DS) and vector memory (MUBUF / GLOBAL / FLAT) execution.
//!
//! Semantics sources: RDNA2 ISA reference guide (AMD GPUOpen, "AMD RDNA 2 Instruction Set
//! Architecture", chapters 4-11), LLVM AMDGPU (`SIInstrInfo`, `AMDGPUInstructions.td`,
//! constant folding in `SIFoldOperands`/`AMDGPUISelLowering`), Mesa ACO (`aco_opcodes.py`,
//! `aco_optimizer_postRA`/constant folding) and Mesa `sid.h` for descriptor fields.

use crate::decode::{self, DecodeError, Fmt, Inst, NULL};
use crate::mem::Memory;
use crate::trace::{self, MemAccess, MemOp, MemSpace, RegFile, RegWrite};
use crate::valu;
use std::collections::HashMap;
use std::rc::Rc;

pub const WAVE: usize = 64;

#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    Unsupported { mnemonic: String, pc: u32, reason: String },
    Decode(DecodeError),
    Memory { mnemonic: String, pc: u32, msg: String },
    StepLimit { wave: u32, pc: u32 },
    Launch(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Unsupported { mnemonic, pc, reason } => write!(f, "Unsupported {{ mnemonic: {mnemonic}, pc: 0x{pc:x} }}: {reason}"),
            Error::Decode(d) => write!(f, "{d}"),
            Error::Memory { mnemonic, pc, msg } => write!(f, "memory fault at pc 0x{pc:x} ({mnemonic}): {msg}"),
            Error::StepLimit { wave, pc } => write!(f, "step limit reached (wave {wave}, pc 0x{pc:x})"),
            Error::Launch(s) => write!(f, "launch: {s}"),
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

pub fn unsupported(i: &Inst, reason: impl Into<String>) -> Error {
    Error::Unsupported { mnemonic: i.name.to_string(), pc: i.pc, reason: reason.into() }
}

#[derive(Clone, Debug)]
pub struct Config {
    /// Maximum instructions per wave.
    pub max_steps: u64,
    /// Execute transcendental ops (v_rcp/v_rsq/v_sqrt/v_exp/v_log/v_sin/v_cos) with correctly
    /// rounded host math. The hardware results are approximations with ~1 ulp error, so by
    /// default these ops are `Unsupported`.
    pub approx_transcendentals: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config { max_steps: 50_000_000, approx_transcendentals: false }
    }
}

/// Decoded program with a per-pc cache.
pub struct Program {
    pub words: Vec<u32>,
    cache: HashMap<u32, Rc<Inst>>,
}

impl Program {
    pub fn new(words: Vec<u32>) -> Program {
        Program { words, cache: HashMap::new() }
    }
    pub fn get(&mut self, pc: u32) -> Result<Rc<Inst>> {
        if let Some(i) = self.cache.get(&pc) {
            return Ok(i.clone());
        }
        let k = (pc / 4) as usize;
        if pc % 4 != 0 || k >= self.words.len() {
            return Err(Error::Decode(DecodeError { pc, word: 0, reason: "pc outside code".into() }));
        }
        let i = Rc::new(decode::decode(&self.words[k..], pc).map_err(Error::Decode)?);
        self.cache.insert(pc, i.clone());
        Ok(i)
    }
}

/// MODE register bits (RDNA2 ISA "MODE"): FP_ROUND[3:0], FP_DENORM[7:4], DX10_CLAMP[8], IEEE[9].
pub fn mode_bits(l: &capsule::event::Launch) -> u32 {
    let d32 = if l.denorm_f32 { 3 } else { 0 };
    let d64 = if l.denorm_f64_f16 { 3 } else { 0 };
    (d32 << 4) | (d64 << 6) | ((l.dx10_clamp as u32) << 8) | ((l.ieee as u32) << 9)
}

pub struct Wave {
    pub id: u32,
    /// Wave32: lanes 32..63 never run, EXEC/VCC and lane masks are single SGPRs.
    pub w32: bool,
    /// Scalar operand space 0..127: s0..s105, vcc (106/107), ttmp, m0 (124), exec (126/127).
    pub s: [u32; 128],
    pub v: Vec<[u32; WAVE]>,
    pub scc: bool,
    pub pc: u32,
    pub mode: u32,
    pub ended: bool,
    pub at_barrier: bool,
    pub steps: u64,
    pub visits: HashMap<u32, u32>,
    pub(crate) ch_s: Vec<u16>,
    pub(crate) ch_v: Vec<u16>,
    pub(crate) ch_scc: bool,
    pub(crate) ch_mem: Vec<MemAccess>,
}

impl Wave {
    pub fn new(id: u32) -> Wave {
        Wave {
            id,
            w32: false,
            s: [0; 128],
            v: vec![[0; WAVE]; 256],
            scc: false,
            pc: 0,
            mode: 0,
            ended: false,
            at_barrier: false,
            steps: 0,
            visits: HashMap::new(),
            ch_s: Vec::new(),
            ch_v: Vec::new(),
            ch_scc: false,
            ch_mem: Vec::new(),
        }
    }
    pub fn exec(&self) -> u64 {
        if self.w32 { self.s[126] as u64 } else { self.s[126] as u64 | (self.s[127] as u64) << 32 }
    }
    pub fn vcc(&self) -> u64 {
        if self.w32 { self.s[106] as u64 } else { self.s[106] as u64 | (self.s[107] as u64) << 32 }
    }
    /// Lanes per wave (32 or 64).
    pub fn lanes(&self) -> usize {
        if self.w32 { 32 } else { 64 }
    }
    /// Write a lane mask: one SGPR in wave32, a pair in wave64.
    pub fn set_mask(&mut self, code: u16, v: u64) {
        if self.w32 { self.sset(code, v as u32) } else { self.sset64(code, v) }
    }
    pub fn sget(&self, code: u16) -> u32 {
        if code == NULL { 0 } else { self.s[code as usize] }
    }
    pub fn sget64(&self, code: u16) -> u64 {
        self.sget(code) as u64 | (self.sget(code + 1) as u64) << 32
    }
    pub fn sset(&mut self, code: u16, v: u32) {
        if code == NULL || code >= 128 {
            return;
        }
        self.s[code as usize] = v;
        self.ch_s.push(code);
    }
    pub fn sset64(&mut self, code: u16, v: u64) {
        if code == NULL {
            return;
        }
        self.sset(code, v as u32);
        self.sset(code + 1, (v >> 32) as u32);
    }
    pub fn set_exec(&mut self, v: u64) {
        self.set_mask(126, v);
    }
    pub fn set_scc(&mut self, b: bool) {
        self.scc = b;
        self.ch_scc = true;
    }
    pub fn vset(&mut self, r: u16, lane: usize, v: u32) {
        self.v[r as usize][lane] = v;
        if !self.ch_v.contains(&r) {
            self.ch_v.push(r);
        }
    }
    pub fn mode_round(&self) -> u32 {
        self.mode & 0xF
    }
}

/// Destination of trace records.
pub trait TraceSink {
    fn record(&mut self, r: &trace::Record) -> std::io::Result<()>;
}
impl<W: std::io::Write> TraceSink for trace::TraceWriter<W> {
    fn record(&mut self, r: &trace::Record) -> std::io::Result<()> {
        trace::TraceWriter::record(self, r)
    }
}
impl TraceSink for Vec<trace::Record> {
    fn record(&mut self, r: &trace::Record) -> std::io::Result<()> {
        self.push(r.clone());
        Ok(())
    }
}

pub struct Ctx<'m> {
    pub mem: &'m mut dyn Memory,
    pub lds: Vec<u8>,
    pub cfg: Config,
}

pub(crate) enum Flow {
    Next,
    Jump(u32),
    Barrier,
    End,
}

/// Group-level launch parameters.
#[derive(Clone, Debug)]
pub struct GroupLaunch {
    pub launch: capsule::event::Launch,
    pub user_data: Vec<u32>,
    pub group: [u32; 3],
    /// Wave32 program (32 lanes per wave).
    pub w32: bool,
    /// Dispatch size in threads (DispatchX with flag 0x20): threads past it are not launched,
    /// so the last group has a partial EXEC and waves without threads do not run.
    pub limit: Option<[u32; 3]>,
}

/// Create the waves of one thread group with their initial register state:
/// s[0..user_sgprs) = user_data, then TGID x/y/z (if enabled); v0/v1/v2 = local thread id
/// x/y/z (unpacked, one per VGPR, as on GFX10.3 compute); EXEC = valid threads.
pub fn make_waves(gl: &GroupLaunch) -> Result<Vec<Wave>> {
    let l = &gl.launch;
    if l.tg_size {
        return Err(Error::Launch("TG_SIZE_EN SGPR is not modelled".into()));
    }
    if l.user_sgprs > 32 {
        return Err(Error::Launch("more than 32 user SGPRs".into()));
    }
    let n = (l.threads[0] * l.threads[1] * l.threads[2]) as usize;
    if n == 0 || n > 1024 {
        return Err(Error::Launch(format!("bad group size {:?}", l.threads)));
    }
    let lanes = if gl.w32 { 32 } else { WAVE };
    let nw = n.div_ceil(lanes);
    let mut waves = Vec::new();
    for wi in 0..nw {
        let mut w = Wave::new(wi as u32);
        w.w32 = gl.w32;
        w.mode = mode_bits(l);
        for k in 0..l.user_sgprs as usize {
            w.s[k] = gl.user_data.get(k).copied().unwrap_or(0);
        }
        let mut k = l.user_sgprs as usize;
        for d in 0..3 {
            if l.tgid[d] {
                w.s[k] = gl.group[d];
                k += 1;
            }
        }
        let mut exec = 0u64;
        for lane in 0..lanes {
            let t = wi * lanes + lane;
            if t >= n {
                break;
            }
            let tx = t as u32 % l.threads[0];
            let ty = (t as u32 / l.threads[0]) % l.threads[1];
            let tz = t as u32 / (l.threads[0] * l.threads[1]);
            let ids = [tx, ty, tz];
            if let Some(lim) = gl.limit
                && (0..3).any(|d| gl.group[d] as u64 * l.threads[d] as u64 + ids[d] as u64 >= lim[d] as u64)
            {
                continue;
            }
            exec |= 1 << lane;
            for (d, id) in ids.iter().enumerate().take(l.tid_dims.clamp(1, 3) as usize) {
                w.v[d][lane] = *id;
            }
        }
        w.s[126] = exec as u32;
        w.s[127] = if gl.w32 { 0 } else { (exec >> 32) as u32 };
        if exec == 0 && gl.limit.is_some() {
            continue;
        }
        waves.push(w);
    }
    Ok(waves)
}

fn reborrow<'s>(s: &'s mut Option<&mut dyn TraceSink>) -> Option<&'s mut dyn TraceSink> {
    match s {
        Some(x) => Some(&mut **x),
        None => None,
    }
}

/// Run one thread group to completion.
pub fn run_group(
    prog: &mut Program,
    gl: &GroupLaunch,
    mem: &mut dyn Memory,
    cfg: &Config,
    mut sink: Option<&mut dyn TraceSink>,
) -> Result<Vec<Wave>> {
    let mut waves = make_waves(gl)?;
    let mut cx = Ctx { mem, lds: vec![0; gl.launch.lds as usize], cfg: cfg.clone() };
    loop {
        for w in waves.iter_mut() {
            while !w.ended && !w.at_barrier {
                step(w, prog, &mut cx, gl.group, reborrow(&mut sink))?;
            }
        }
        if waves.iter().all(|w| w.ended) {
            break;
        }
        for w in waves.iter_mut() {
            w.at_barrier = false;
        }
    }
    Ok(waves)
}

/// Run every group of a dispatch (groups in x-fastest order).
pub fn run_dispatch(
    code: &[u32],
    launch: &capsule::event::Launch,
    user_data: &[u32],
    groups: [u32; 3],
    mem: &mut dyn Memory,
    cfg: &Config,
    sink: Option<&mut dyn TraceSink>,
) -> Result<u64> {
    run_dispatch_limited(code, launch, user_data, groups, None, false, mem, cfg, sink)
}

/// `run_dispatch` with an optional thread limit (DispatchX thread counts, see `GroupLaunch`).
#[allow(clippy::too_many_arguments)]
pub fn run_dispatch_limited(
    code: &[u32],
    launch: &capsule::event::Launch,
    user_data: &[u32],
    groups: [u32; 3],
    limit: Option<[u32; 3]>,
    w32: bool,
    mem: &mut dyn Memory,
    cfg: &Config,
    mut sink: Option<&mut dyn TraceSink>,
) -> Result<u64> {
    let mut prog = Program::new(code.to_vec());
    let mut n = 0;
    for z in 0..groups[2] {
        for y in 0..groups[1] {
            for x in 0..groups[0] {
                let gl = GroupLaunch { launch: launch.clone(), user_data: user_data.to_vec(), group: [x, y, z], w32, limit };
                run_group(&mut prog, &gl, mem, cfg, reborrow(&mut sink))?;
                n += 1;
            }
        }
    }
    Ok(n)
}

/// Execute one instruction of `w`.
pub fn step(w: &mut Wave, prog: &mut Program, cx: &mut Ctx, group: [u32; 3], sink: Option<&mut dyn TraceSink>) -> Result<()> {
    let i = prog.get(w.pc)?;
    w.steps += 1;
    if w.steps > cx.cfg.max_steps {
        return Err(Error::StepLimit { wave: w.id, pc: w.pc });
    }
    let visit = {
        let v = w.visits.entry(w.pc).or_insert(0);
        *v += 1;
        *v - 1
    };
    let exec_before = w.exec();
    w.ch_s.clear();
    w.ch_v.clear();
    w.ch_scc = false;
    w.ch_mem.clear();
    let flow = exec_inst(w, &i, cx)?;
    if let Some(sink) = sink {
        let mut writes = Vec::new();
        for &r in &w.ch_s {
            writes.push(RegWrite { file: RegFile::Sgpr, index: r, values: vec![w.s[r as usize]] });
        }
        for &r in &w.ch_v {
            writes.push(RegWrite { file: RegFile::Vgpr, index: r, values: w.v[r as usize].to_vec() });
        }
        if w.ch_scc {
            writes.push(RegWrite { file: RegFile::Scc, index: 0, values: vec![w.scc as u32] });
        }
        let rec = trace::Record { group, wave: w.id, pc: i.pc, visit, exec: exec_before, writes, mem: std::mem::take(&mut w.ch_mem) };
        sink.record(&rec).map_err(|e| Error::Launch(format!("trace write: {e}")))?;
    }
    match flow {
        Flow::Next => w.pc = i.pc + i.size(),
        Flow::Jump(t) => w.pc = t,
        Flow::Barrier => {
            w.pc = i.pc + i.size();
            w.at_barrier = true;
        }
        Flow::End => w.ended = true,
    }
    Ok(())
}

pub(crate) fn exec_inst(w: &mut Wave, i: &Inst, cx: &mut Ctx) -> Result<Flow> {
    match i.fmt {
        Fmt::Sop1 | Fmt::Sop2 | Fmt::Sopc | Fmt::Sopk => salu(w, i).map(|f| f.unwrap_or(Flow::Next)),
        Fmt::Sopp => sopp(w, i),
        Fmt::Smem => smem(w, i, cx).map(|_| Flow::Next),
        Fmt::Vop1 | Fmt::Vop2 | Fmt::Vopc | Fmt::Vop3 | Fmt::Vop3p => valu::exec(w, i, &cx.cfg).map(|_| Flow::Next),
        Fmt::Ds => ds(w, i, cx).map(|_| Flow::Next),
        Fmt::Mubuf => mubuf(w, i, cx).map(|_| Flow::Next),
        Fmt::Flat => flat(w, i, cx).map(|_| Flow::Next),
        Fmt::Mtbuf => Err(unsupported(i, "typed buffer access (MTBUF) not modelled")),
        Fmt::Mimg => crate::image::mimg(w, i, cx).map(|_| Flow::Next),
        Fmt::Exp => Err(unsupported(i, "export not valid in compute")),
        Fmt::Vintrp => Err(unsupported(i, "interpolation not valid in compute")),
    }
}

// ------------------------------------------------------------------------------ scalar ALU

/// Read a scalar source operand of `dw` dwords. Inline integer constants are sign-extended;
/// inline float constants use the f32 (dw == 1) or f64 (dw == 2) encoding; a 32-bit literal is
/// sign-extended for `_i64` operations and zero-extended otherwise (LLVM AMDGPUOperandSyntax).
pub(crate) fn ssrc(w: &Wave, i: &Inst, code: u16, dw: u32) -> Result<u64> {
    let signed64 = i.name.ends_with("_i64");
    Ok(match code {
        0..=127 => {
            if dw == 2 { w.sget64(code) } else { w.sget(code) as u64 }
        }
        128..=208 => {
            let v = if code <= 192 { (code - 128) as i64 } else { -((code - 192) as i64) };
            if dw == 2 { v as u64 } else { v as u32 as u64 }
        }
        240..=248 => {
            let k = (code - 240) as usize;
            if dw == 2 { crate::valu::INLINE_F64[k] } else { crate::valu::INLINE_F32[k] as u64 }
        }
        251 => (w.vcc() == 0) as u64,
        252 => (w.exec() == 0) as u64,
        253 => w.scc as u64,
        255 => {
            let l = i.literal.unwrap_or(0);
            if dw == 2 && signed64 { l as i32 as i64 as u64 } else { l as u64 }
        }
        _ => return Err(unsupported(i, format!("scalar operand code {code}"))),
    })
}

fn salu(w: &mut Wave, i: &Inst) -> Result<Option<Flow>> {
    let n = i.name;
    let (dd, da, db) = crate::sig::salu_widths(n);
    if i.fmt == Fmt::Sopk {
        return sopk(w, i);
    }
    let a = if i.nsrc > 0 && da > 0 { ssrc(w, i, i.src[0], da)? } else { 0 };
    let b = if i.nsrc > 1 { ssrc(w, i, i.src[1], db.max(1))? } else { 0 };
    let (a32, b32) = (a as u32, b as u32);
    let scc = w.scc;
    let wr = |w: &mut Wave, v: u64| if dd == 2 { w.sset64(i.dst, v) } else { w.sset(i.dst, v as u32) };
    let nz = |v: u64| v != 0;
    let m = |v: u64| if dd == 2 || da == 2 { v } else { v as u32 as u64 };
    // Generic helper: write result and SCC = result != 0
    macro_rules! logic {
        ($v:expr) => {{
            let v = m($v);
            wr(w, v);
            w.set_scc(nz(v));
        }};
    }
    if i.fmt == Fmt::Sopc {
        let r = match n {
            "s_cmp_eq_i32" | "s_cmp_eq_u32" => a32 == b32,
            "s_cmp_lg_i32" | "s_cmp_lg_u32" => a32 != b32,
            "s_cmp_gt_i32" => (a32 as i32) > (b32 as i32),
            "s_cmp_ge_i32" => (a32 as i32) >= (b32 as i32),
            "s_cmp_lt_i32" => (a32 as i32) < (b32 as i32),
            "s_cmp_le_i32" => (a32 as i32) <= (b32 as i32),
            "s_cmp_gt_u32" => a32 > b32,
            "s_cmp_ge_u32" => a32 >= b32,
            "s_cmp_lt_u32" => a32 < b32,
            "s_cmp_le_u32" => a32 <= b32,
            "s_bitcmp0_b32" => (a32 >> (b32 & 31)) & 1 == 0,
            "s_bitcmp1_b32" => (a32 >> (b32 & 31)) & 1 == 1,
            "s_bitcmp0_b64" => (a >> (b32 & 63)) & 1 == 0,
            "s_bitcmp1_b64" => (a >> (b32 & 63)) & 1 == 1,
            "s_cmp_eq_u64" => a == b,
            "s_cmp_lg_u64" => a != b,
            _ => return Err(unsupported(i, "SOPC opcode not implemented")),
        };
        w.set_scc(r);
        return Ok(None);
    }
    let exec = w.exec();
    match n {
        // ---- SOP2
        "s_add_u32" => {
            let r = a32 as u64 + b32 as u64;
            wr(w, r as u32 as u64);
            w.set_scc(r >> 32 != 0);
        }
        "s_sub_u32" => {
            wr(w, a32.wrapping_sub(b32) as u64);
            w.set_scc(b32 > a32);
        }
        "s_add_i32" => {
            let (r, o) = (a32 as i32).overflowing_add(b32 as i32);
            wr(w, r as u32 as u64);
            w.set_scc(o);
        }
        "s_sub_i32" => {
            let (r, o) = (a32 as i32).overflowing_sub(b32 as i32);
            wr(w, r as u32 as u64);
            w.set_scc(o);
        }
        "s_addc_u32" => {
            let r = a32 as u64 + b32 as u64 + scc as u64;
            wr(w, r as u32 as u64);
            w.set_scc(r >> 32 != 0);
        }
        "s_subb_u32" => {
            let r = (a32 as u64).wrapping_sub(b32 as u64).wrapping_sub(scc as u64);
            wr(w, r as u32 as u64);
            w.set_scc((b32 as u64 + scc as u64) > a32 as u64);
        }
        "s_min_i32" => {
            let c = (a32 as i32) < (b32 as i32);
            wr(w, if c { a } else { b } as u32 as u64);
            w.set_scc(c);
        }
        "s_min_u32" => {
            let c = a32 < b32;
            wr(w, if c { a32 } else { b32 } as u64);
            w.set_scc(c);
        }
        "s_max_i32" => {
            let c = (a32 as i32) > (b32 as i32);
            wr(w, if c { a } else { b } as u32 as u64);
            w.set_scc(c);
        }
        "s_max_u32" => {
            let c = a32 > b32;
            wr(w, if c { a32 } else { b32 } as u64);
            w.set_scc(c);
        }
        "s_cselect_b32" | "s_cselect_b64" => wr(w, if scc { a } else { b }),
        "s_and_b32" | "s_and_b64" => logic!(a & b),
        "s_or_b32" | "s_or_b64" => logic!(a | b),
        "s_xor_b32" | "s_xor_b64" => logic!(a ^ b),
        "s_andn2_b32" | "s_andn2_b64" => logic!(a & !b),
        "s_orn2_b32" | "s_orn2_b64" => logic!(a | !b),
        "s_nand_b32" | "s_nand_b64" => logic!(!(a & b)),
        "s_nor_b32" | "s_nor_b64" => logic!(!(a | b)),
        "s_xnor_b32" | "s_xnor_b64" => logic!(!(a ^ b)),
        "s_lshl_b32" => logic!(((a32) << (b32 & 31)) as u64),
        "s_lshl_b64" => logic!(a << (b32 & 63)),
        "s_lshr_b32" => logic!((a32 >> (b32 & 31)) as u64),
        "s_lshr_b64" => logic!(a >> (b32 & 63)),
        "s_ashr_i32" => logic!(((a32 as i32) >> (b32 & 31)) as u32 as u64),
        "s_ashr_i64" => logic!(((a as i64) >> (b32 & 63)) as u64),
        "s_bfm_b32" => wr(w, (((1u64 << (a32 & 31)) - 1) << (b32 & 31)) as u32 as u64),
        "s_bfm_b64" => wr(w, ((1u128 << (a32 & 63)) - 1).wrapping_shl(b32 & 63) as u64),
        "s_mul_i32" => wr(w, (a32 as i32).wrapping_mul(b32 as i32) as u32 as u64),
        "s_mul_hi_u32" => wr(w, ((a32 as u64 * b32 as u64) >> 32) as u64),
        "s_mul_hi_i32" => wr(w, (((a32 as i32 as i64) * (b32 as i32 as i64)) >> 32) as u32 as u64),
        "s_bfe_u32" | "s_bfe_i32" | "s_bfe_u64" | "s_bfe_i64" => {
            let bits = if dd == 2 { 64 } else { 32 };
            let off = b32 & (bits - 1);
            let width = (b32 >> 16) & 0x7F;
            let x = if dd == 2 { a } else { a32 as u64 };
            let mut r = if width == 0 { 0 } else { (x >> off) & if width >= 64 { u64::MAX } else { (1u64 << width) - 1 } };
            if n.contains("_i") && width > 0 && width < 64 {
                let sh = 64 - width;
                r = (((r << sh) as i64) >> sh) as u64;
            }
            logic!(r);
        }
        "s_absdiff_i32" => logic!((a32 as i32 as i64 - b32 as i32 as i64).unsigned_abs() as u32 as u64),
        "s_lshl1_add_u32" | "s_lshl2_add_u32" | "s_lshl3_add_u32" | "s_lshl4_add_u32" => {
            let sh = (n.as_bytes()[6] - b'0') as u32;
            let r = ((a32 as u64) << sh) + b32 as u64;
            wr(w, r as u32 as u64);
            w.set_scc(r >> 32 != 0);
        }
        "s_pack_ll_b32_b16" => wr(w, ((a32 & 0xFFFF) | (b32 << 16)) as u64),
        "s_pack_lh_b32_b16" => wr(w, ((a32 & 0xFFFF) | (b32 & 0xFFFF_0000)) as u64),
        "s_pack_hh_b32_b16" => wr(w, ((a32 >> 16) | (b32 & 0xFFFF_0000)) as u64),
        // ---- SOP1
        "s_mov_b32" | "s_mov_b64" => wr(w, a),
        "s_cmov_b32" | "s_cmov_b64" => {
            if scc {
                wr(w, a)
            }
        }
        "s_not_b32" | "s_not_b64" => logic!(!a),
        "s_wqm_b32" | "s_wqm_b64" => {
            let mut r = 0u64;
            for q in 0..16 {
                if (a >> (4 * q)) & 0xF != 0 {
                    r |= 0xF << (4 * q);
                }
            }
            logic!(r)
        }
        "s_brev_b32" => wr(w, a32.reverse_bits() as u64),
        "s_brev_b64" => wr(w, a.reverse_bits()),
        "s_bcnt0_i32_b32" => logic!((32 - a32.count_ones()) as u64),
        "s_bcnt0_i32_b64" => logic!((64 - a.count_ones()) as u64),
        "s_bcnt1_i32_b32" => logic!(a32.count_ones() as u64),
        "s_bcnt1_i32_b64" => logic!(a.count_ones() as u64),
        "s_ff0_i32_b32" => wr(w, if a32 == u32::MAX { u32::MAX } else { a32.trailing_ones() } as u64),
        "s_ff0_i32_b64" => wr(w, if a == u64::MAX { u32::MAX } else { a.trailing_ones() } as u64),
        "s_ff1_i32_b32" => wr(w, if a32 == 0 { u32::MAX } else { a32.trailing_zeros() } as u64),
        "s_ff1_i32_b64" => wr(w, if a == 0 { u32::MAX } else { a.trailing_zeros() } as u64),
        "s_flbit_i32_b32" => wr(w, if a32 == 0 { u32::MAX } else { a32.leading_zeros() } as u64),
        "s_flbit_i32_b64" => wr(w, if a == 0 { u32::MAX } else { a.leading_zeros() } as u64),
        "s_flbit_i32" => {
            let x = a32 ^ ((a32 as i32 >> 31) as u32);
            wr(w, if x == 0 { u32::MAX } else { x.leading_zeros() } as u64)
        }
        "s_flbit_i32_i64" => {
            let x = a ^ ((a as i64 >> 63) as u64);
            wr(w, if x == 0 { u32::MAX } else { x.leading_zeros() } as u64)
        }
        "s_sext_i32_i8" => wr(w, a32 as i8 as i32 as u32 as u64),
        "s_sext_i32_i16" => wr(w, a32 as i16 as i32 as u32 as u64),
        "s_bitset0_b32" | "s_bitset1_b32" | "s_bitset0_b64" | "s_bitset1_b64" => {
            let old = if dd == 2 { w.sget64(i.dst) } else { w.sget(i.dst) as u64 };
            let bit = 1u64 << (a32 & if dd == 2 { 63 } else { 31 });
            wr(w, if n.contains("bitset1") { old | bit } else { old & !bit });
        }
        "s_getpc_b64" => wr(w, (i.pc + i.size()) as u64),
        "s_setpc_b64" => return Ok(Some(Flow::Jump(a as u32))),
        "s_swappc_b64" => {
            wr(w, (i.pc + i.size()) as u64);
            return Ok(Some(Flow::Jump(a as u32)));
        }
        _ if (n.ends_with("_saveexec_b64") || n.ends_with("_saveexec_b32") && w.w32) && n.starts_with("s_") => {
            let e = match &n[2..n.len() - 13] {
                "and" => a & exec,
                "or" => a | exec,
                "xor" => a ^ exec,
                "andn2" => a & !exec,
                "orn2" => a | !exec,
                "nand" => !(a & exec),
                "nor" => !(a | exec),
                "xnor" => !(a ^ exec),
                "andn1" => !a & exec,
                "orn1" => !a | exec,
                _ => return Err(unsupported(i, "scalar ALU opcode not implemented")),
            };
            let e = if w.w32 { e & 0xFFFF_FFFF } else { e };
            wr(w, exec);
            w.set_exec(e);
            w.set_scc(e != 0);
        }
        "s_andn1_wrexec_b64" | "s_andn2_wrexec_b64" | "s_andn1_wrexec_b32" | "s_andn2_wrexec_b32" if n.ends_with("b64") || w.w32 => {
            let e = if n.contains("andn1") { !a & exec } else { a & !exec };
            let e = if w.w32 { e & 0xFFFF_FFFF } else { e };
            w.set_exec(e);
            wr(w, e);
            w.set_scc(e != 0);
        }
        "s_quadmask_b32" | "s_quadmask_b64" => {
            let mut r = 0u64;
            let groups = if dd == 2 { 16 } else { 8 };
            for q in 0..groups {
                if (a >> (4 * q)) & 0xF != 0 {
                    r |= 1 << q;
                }
            }
            logic!(r)
        }
        "s_abs_i32" => logic!((a32 as i32).unsigned_abs() as u64),
        "s_bitreplicate_b64_b32" => {
            let mut r = 0u64;
            for k in 0..32 {
                if (a32 >> k) & 1 != 0 {
                    r |= 3 << (2 * k);
                }
            }
            wr(w, r)
        }
        "s_movrels_b32" | "s_movrels_b64" | "s_movreld_b32" | "s_movreld_b64" => {
            // RDNA2 ISA: MOVRELS D = SGPR[S0.addr + M0]; MOVRELD SGPR[D.addr + M0] = S0.
            let m0 = w.s[124] as u64;
            let rels = n.starts_with("s_movrels");
            let base = if rels { i.src[0] } else { i.dst } as u64;
            let r = base + m0;
            if base >= 106 || r + dd as u64 - 1 >= 106 {
                return Err(unsupported(i, "relative SGPR index outside s0..s105"));
            }
            let r = r as u16;
            if rels {
                let v = if dd == 2 { w.sget64(r) } else { w.sget(r) as u64 };
                wr(w, v);
            } else if dd == 2 {
                w.sset64(r, a);
            } else {
                w.sset(r, a as u32);
            }
        }
        _ => {
            if n.ends_with("_saveexec_b32") || n.ends_with("_wrexec_b32") {
                return Err(unsupported(i, "wave32 exec operation in a wave64 program"));
            }
            return Err(unsupported(i, "scalar ALU opcode not implemented"));
        }
    }
    Ok(None)
}

fn sopk(w: &mut Wave, i: &Inst) -> Result<Option<Flow>> {
    let imm = i.simm16;
    let sx = imm as i16 as i32;
    let d = w.sget(i.dst);
    match i.name {
        "s_movk_i32" => w.sset(i.dst, sx as u32),
        "s_cmovk_i32" => {
            if w.scc {
                w.sset(i.dst, sx as u32)
            }
        }
        "s_cmpk_eq_i32" => w.set_scc(d as i32 == sx),
        "s_cmpk_lg_i32" => w.set_scc(d as i32 != sx),
        "s_cmpk_gt_i32" => w.set_scc(d as i32 > sx),
        "s_cmpk_ge_i32" => w.set_scc(d as i32 >= sx),
        "s_cmpk_lt_i32" => w.set_scc((d as i32) < sx),
        "s_cmpk_le_i32" => w.set_scc(d as i32 <= sx),
        "s_cmpk_eq_u32" => w.set_scc(d == imm as u32),
        "s_cmpk_lg_u32" => w.set_scc(d != imm as u32),
        "s_cmpk_gt_u32" => w.set_scc(d > imm as u32),
        "s_cmpk_ge_u32" => w.set_scc(d >= imm as u32),
        "s_cmpk_lt_u32" => w.set_scc(d < imm as u32),
        "s_cmpk_le_u32" => w.set_scc(d <= imm as u32),
        "s_addk_i32" => {
            let (r, o) = (d as i32).overflowing_add(sx);
            w.sset(i.dst, r as u32);
            w.set_scc(o);
        }
        "s_mulk_i32" => w.sset(i.dst, (d as i32).wrapping_mul(sx) as u32),
        "s_call_b64" => {
            w.sset64(i.dst, (i.pc + 4) as u64);
            return Ok(Some(Flow::Jump((i.pc as i64 + 4 + 4 * sx as i64) as u32)));
        }
        "s_waitcnt_vscnt" | "s_waitcnt_vmcnt" | "s_waitcnt_expcnt" | "s_waitcnt_lgkmcnt" | "s_version" => {}
        "s_getreg_b32" | "s_setreg_b32" | "s_setreg_imm32_b32" => {
            // simm16 = hwreg(id[5:0], offset[10:6], size-1[15:11]) (LLVM SIDefines.h).
            let (id, off, size) = (imm & 0x3F, (imm >> 6) & 0x1F, ((imm >> 11) & 0x1F) + 1);
            // FLAT_SCRATCH_LO/HI (20/21): scratch setup; scratch memory is not modelled, so
            // writing them changes nothing the interpreter reads.
            if (id == 20 || id == 21) && i.name != "s_getreg_b32" {
                return Ok(None);
            }
            if id != 1 {
                return Err(unsupported(i, format!("hardware register {id} (only HW_REG_MODE is modelled)")));
            }
            let mask = if size >= 32 { u32::MAX } else { (1u32 << size) - 1 }.wrapping_shl(off as u32);
            if i.name == "s_getreg_b32" {
                w.sset(i.dst, (w.mode & mask) >> off);
            } else {
                let v = if i.name == "s_setreg_b32" { d } else { i.literal.unwrap_or(0) };
                let m = (w.mode & !mask) | (v.wrapping_shl(off as u32) & mask);
                // Bits above IEEE (exception enables, FP16_OVFL, ...) change behaviour we do not model.
                if m & !0x3FF != 0 {
                    return Err(unsupported(i, "MODE bits above [9:0] (exceptions, FP16_OVFL, ...) not modelled"));
                }
                w.mode = m;
            }
        }
        _ => return Err(unsupported(i, "SOPK opcode not implemented")),
    }
    Ok(None)
}

fn sopp(w: &mut Wave, i: &Inst) -> Result<Flow> {
    let target = (i.pc as i64 + 4 + 4 * (i.simm16 as i16 as i64)) as u32;
    let br = |c: bool| if c { Flow::Jump(target) } else { Flow::Next };
    Ok(match i.name {
        "s_nop" | "s_waitcnt" | "s_sleep" | "s_setprio" | "s_clause" | "s_inst_prefetch" | "s_waitcnt_depctr"
        | "s_icache_inv" | "s_wait_idle" => Flow::Next,
        "s_endpgm" | "s_code_end" => Flow::End,
        "s_branch" => Flow::Jump(target),
        "s_cbranch_scc0" => br(!w.scc),
        "s_cbranch_scc1" => br(w.scc),
        "s_cbranch_vccz" => br(w.vcc() == 0),
        "s_cbranch_vccnz" => br(w.vcc() != 0),
        "s_cbranch_execz" => br(w.exec() == 0),
        "s_cbranch_execnz" => br(w.exec() != 0),
        "s_barrier" => Flow::Barrier,
        "s_denorm_mode" => {
            w.mode = (w.mode & !0xF0) | ((i.simm16 as u32 & 0xF) << 4);
            Flow::Next
        }
        "s_round_mode" => {
            w.mode = (w.mode & !0xF) | (i.simm16 as u32 & 0xF);
            Flow::Next
        }
        _ => return Err(unsupported(i, "SOPP opcode not implemented")),
    })
}

// ------------------------------------------------------------------------------ memory helpers

fn mem_err(i: &Inst, msg: String) -> Error {
    Error::Memory { mnemonic: i.name.to_string(), pc: i.pc, msg }
}

fn rd(cx: &mut Ctx, w: &mut Wave, i: &Inst, space: MemSpace, lane: u8, addr: u64, len: usize) -> Result<Vec<u8>> {
    let b = cx.mem.read(addr, len).map_err(|e| mem_err(i, e))?;
    log_access(w, MemOp::Load, space, lane, addr, &b);
    Ok(b)
}

fn wrm(cx: &mut Ctx, w: &mut Wave, i: &Inst, space: MemSpace, lane: u8, addr: u64, b: &[u8]) -> Result<()> {
    cx.mem.write(addr, b).map_err(|e| mem_err(i, e))?;
    log_access(w, MemOp::Store, space, lane, addr, b);
    Ok(())
}

fn log_access(w: &mut Wave, op: MemOp, space: MemSpace, lane: u8, addr: u64, b: &[u8]) {
    for (k, c) in b.chunks(8).enumerate() {
        let mut v = [0u8; 8];
        v[..c.len()].copy_from_slice(c);
        w.ch_mem.push(MemAccess { op, space, lane, size: c.len() as u8, addr: addr + 8 * k as u64, value: u64::from_le_bytes(v) });
    }
}

fn le32(b: &[u8], k: usize) -> u32 {
    u32::from_le_bytes(b[4 * k..4 * k + 4].try_into().unwrap())
}

// ------------------------------------------------------------------------------ SMEM

fn smem(w: &mut Wave, i: &Inst, cx: &mut Ctx) -> Result<()> {
    let n = i.name;
    if matches!(n, "s_dcache_inv" | "s_gl1_inv" | "s_dcache_wb") {
        return Ok(());
    }
    let soff = if i.soffset == NULL { 0 } else { w.sget(i.soffset) as u64 };
    let cnt = decode::data_dwords(n) as usize;
    if n.starts_with("s_load_dword") {
        let base = w.sget64(i.srsrc) & 0xFFFF_FFFF_FFFF;
        let addr = (base.wrapping_add(i.offset as i64 as u64).wrapping_add(soff)) & !3;
        let b = rd(cx, w, i, MemSpace::Scalar, 255, addr, 4 * cnt)?;
        for k in 0..cnt {
            w.sset(i.dst + k as u16, le32(&b, k));
        }
        Ok(())
    } else if n.starts_with("s_buffer_load_dword") {
        let d = [w.sget(i.srsrc), w.sget(i.srsrc + 1), w.sget(i.srsrc + 2), w.sget(i.srsrc + 3)];
        let vs = Vsharp::parse(i, &d)?;
        let off = (i.offset as i64 as u64).wrapping_add(soff) & !3;
        for k in 0..cnt {
            let o = off + 4 * k as u64;
            let v = if o + 4 > vs.num_records as u64 {
                0
            } else {
                let b = rd(cx, w, i, MemSpace::Scalar, 255, vs.base + o, 4)?;
                le32(&b, 0)
            };
            w.sset(i.dst + k as u16, v);
        }
        Ok(())
    } else {
        Err(unsupported(i, "scalar memory opcode not implemented"))
    }
}

// ------------------------------------------------------------------------------ buffer descriptors

/// Buffer resource (V#) fields, GFX10 layout from Mesa `sid.h` (SQ_BUF_RSRC_WORD0..3).
#[derive(Clone, Copy, Debug)]
pub struct Vsharp {
    pub base: u64,
    pub stride: u32,
    pub num_records: u32,
    pub oob_select: u32,
}

impl Vsharp {
    pub fn parse(i: &Inst, d: &[u32; 4]) -> Result<Vsharp> {
        let base = d[0] as u64 | ((d[1] & 0xFFFF) as u64) << 32;
        let stride = (d[1] >> 16) & 0x3FFF;
        if d[1] >> 30 != 0 {
            return Err(unsupported(i, "swizzled buffer (V# SWIZZLE_ENABLE) not modelled"));
        }
        if d[3] & (1 << 23) != 0 {
            return Err(unsupported(i, "V# ADD_TID_ENABLE not modelled"));
        }
        Ok(Vsharp { base, stride, num_records: d[2], oob_select: (d[3] >> 28) & 3 })
    }
}

// ------------------------------------------------------------------------------ MUBUF

/// Atomic read-modify-write. `data` is the source (2 values for cmpswap: [src, cmp]).
pub(crate) fn atomic_op(i: &Inst, op: &str, old: u64, data: u64, cmp: u64, bits: u32) -> Result<u64> {
    let mask = if bits == 64 { u64::MAX } else { (1u64 << bits) - 1 };
    let sx = |v: u64| if bits == 64 { v as i64 } else { v as u32 as i32 as i64 };
    Ok(mask
        & match op {
            "swap" | "wrxchg" => data,
            "cmpswap" => {
                if old == cmp { data } else { old }
            }
            "add" => old.wrapping_add(data),
            "sub" => old.wrapping_sub(data),
            "rsub" => data.wrapping_sub(old),
            "smin" | "min_i32" | "min_i64" => if sx(old) < sx(data) { old } else { data },
            "smax" | "max_i32" | "max_i64" => if sx(old) > sx(data) { old } else { data },
            "umin" | "min_u32" | "min_u64" => old.min(data),
            "umax" | "max_u32" | "max_u64" => old.max(data),
            "and" => old & data,
            "or" => old | data,
            "xor" => old ^ data,
            "inc" => {
                if old >= data { 0 } else { old + 1 }
            }
            "dec" => {
                if old == 0 || old > data { data } else { old - 1 }
            }
            _ => return Err(unsupported(i, format!("atomic '{op}' not implemented"))),
        })
}

#[allow(dead_code)]
struct MemShape {
    load: bool,
    store: bool,
    atomic: Option<String>,
    bytes: usize,
    signed: bool,
    d16: bool,
    d16_hi: bool,
    bits64: bool,
}

fn mem_shape(i: &Inst) -> Result<MemShape> {
    let n = i.name;
    let rest = n.split_once('_').map(|x| x.1).unwrap_or("");
    if n.contains("format") {
        return Err(unsupported(i, "formatted buffer access not modelled"));
    }
    if let Some(a) = rest.strip_prefix("atomic_") {
        let bits64 = a.ends_with("_x2");
        let op = a.trim_end_matches("_x2").to_string();
        if matches!(op.as_str(), "fcmpswap" | "fmin" | "fmax" | "csub") {
            return Err(unsupported(i, "float/csub atomics not modelled"));
        }
        return Ok(MemShape { load: false, store: false, atomic: Some(op), bytes: if bits64 { 8 } else { 4 }, signed: false, d16: false, d16_hi: false, bits64 });
    }
    let load = rest.starts_with("load_");
    let store = rest.starts_with("store_");
    if !load && !store {
        return Err(unsupported(i, "memory opcode not implemented"));
    }
    let ty = rest.split_once('_').map(|x| x.1).unwrap_or("");
    let d16_hi = ty.ends_with("_d16_hi");
    let d16 = ty.contains("d16");
    let base = ty.trim_end_matches("_d16_hi").trim_end_matches("_d16");
    let (bytes, signed) = match base {
        "ubyte" | "byte" => (1, false),
        "sbyte" => (1, true),
        "ushort" | "short" => (2, false),
        "sshort" => (2, true),
        "dword" => (4, false),
        "dwordx2" => (8, false),
        "dwordx3" => (12, false),
        "dwordx4" => (16, false),
        _ => return Err(unsupported(i, "memory opcode not implemented")),
    };
    Ok(MemShape { load, store, atomic: None, bytes, signed, d16, d16_hi, bits64: false })
}

/// Write `bytes` of loaded data into VGPRs starting at `vd` for one lane, applying sign/zero
/// extension and the d16 (low/high half, other half preserved) rules.
fn load_to_vgpr(w: &mut Wave, vd: u16, lane: usize, s: &MemShape, b: &[u8]) {
    if s.bytes >= 4 {
        for k in 0..s.bytes / 4 {
            w.vset(vd + k as u16, lane, le32(b, k));
        }
        return;
    }
    let raw = if s.bytes == 1 { b[0] as u32 } else { u16::from_le_bytes([b[0], b[1]]) as u32 };
    let ext = if s.signed {
        if s.bytes == 1 { raw as u8 as i8 as i32 as u32 } else { raw as u16 as i16 as i32 as u32 }
    } else {
        raw
    };
    let old = w.v[vd as usize][lane];
    let v = if s.d16_hi {
        (old & 0xFFFF) | (ext << 16)
    } else if s.d16 {
        (old & 0xFFFF_0000) | (ext & 0xFFFF)
    } else {
        ext
    };
    w.vset(vd, lane, v);
}

fn store_bytes(w: &Wave, vd: u16, lane: usize, s: &MemShape) -> Vec<u8> {
    if s.bytes >= 4 {
        return (0..s.bytes / 4).flat_map(|k| w.v[(vd + k as u16) as usize][lane].to_le_bytes()).collect();
    }
    let v = w.v[vd as usize][lane];
    let v = if s.d16_hi { v >> 16 } else { v };
    v.to_le_bytes()[..s.bytes].to_vec()
}

// ------------------------------------------------------------------------------ typed / structured buffers

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Numeric {
    Unorm,
    Snorm,
    Uscaled,
    Sscaled,
    Uint,
    Sint,
    Float,
}

/// A GFX10 unified buffer format (V# word 3 bits 18:12): channel widths from the lowest bits
/// up, and the numeric conversion. Numbering and families from LLVM `UfmtGFX10`
/// (SIDefines.h) and Mesa `ac_formats.c` (10_11_11 = R11G11B10; 10_10_10_2 has its 2-bit
/// channel lowest): per family unorm, snorm, uscaled, sscaled, uint, sint[, float].
pub fn buffer_format(format: u32) -> Option<(&'static [u32], Numeric)> {
    use Numeric::*;
    const NORM: &[Numeric] = &[Unorm, Snorm, Uscaled, Sscaled, Uint, Sint];
    const ALL: &[Numeric] = &[Unorm, Snorm, Uscaled, Sscaled, Uint, Sint, Float];
    const WIDE: &[Numeric] = &[Uint, Sint, Float];
    const FAMILIES: [(&[u32], &[Numeric]); 14] = [
        (&[8], NORM),
        (&[16], ALL),
        (&[8, 8], NORM),
        (&[32], WIDE),
        (&[16, 16], ALL),
        (&[11, 11, 10], ALL),
        (&[10, 11, 11], ALL),
        (&[2, 10, 10, 10], NORM),
        (&[10, 10, 10, 2], NORM),
        (&[8, 8, 8, 8], NORM),
        (&[32, 32], WIDE),
        (&[16, 16, 16, 16], ALL),
        (&[32, 32, 32], WIDE),
        (&[32, 32, 32, 32], WIDE),
    ];
    let mut n = (format as usize).checked_sub(1)?;
    for (bits, numerics) in FAMILIES {
        if n < numerics.len() {
            return Some((bits, numerics[n]));
        }
        n -= numerics.len();
    }
    None
}

/// An f32 as an unsigned small float (R11G11B10 channels): 5-bit exponent (bias 15), `mant`
/// mantissa bits, round to nearest even; negatives and -0 become 0, NaN stays NaN, values past
/// the largest finite one become infinity.
pub(crate) fn small_float(v: u32, mant: u32) -> u64 {
    let f = f32::from_bits(v);
    let inf = 0x1Fu64 << mant;
    if f.is_nan() {
        return inf | 1 << (mant - 1);
    }
    if f <= 0.0 {
        return 0;
    }
    let e = ((v >> 23) & 0xFF) as i32 - 127 + 15;
    let m = (v & 0x7F_FFFF) | 0x80_0000;
    // significand with the hidden bit, shifted to `mant` fraction bits (more for denormals)
    let shift = 23 - mant as i32 + if e < 1 { 1 - e } else { 0 };
    if shift > 31 {
        return 0;
    }
    let keep = (m >> shift) as u64;
    let rest = m & ((1u32 << shift) - 1);
    let half = 1u32 << (shift - 1);
    let mut r = keep + u64::from(rest > half || (rest == half && keep & 1 == 1));
    // normal: drop the hidden bit and add the exponent (a carry into it is the right result)
    if e >= 1 {
        r = r - (1 << mant) + ((e as u64) << mant);
    }
    r.min(inf)
}

/// One channel of `width` bits converted to its 32-bit register value.
pub(crate) fn convert_channel(i: &Inst, raw: u64, width: u32, num: Numeric) -> Result<u32> {
    let max = if width == 64 { u64::MAX } else { (1u64 << width) - 1 };
    let raw = raw & max;
    let signed = || (raw << (64 - width)) as i64 >> (64 - width);
    Ok(match num {
        Numeric::Uint => raw as u32,
        Numeric::Sint => signed() as i32 as u32,
        Numeric::Uscaled => (raw as f32).to_bits(),
        Numeric::Sscaled => (signed() as f32).to_bits(),
        Numeric::Unorm => ((raw as f64 / max as f64) as f32).to_bits(),
        Numeric::Snorm => {
            let m = ((1u64 << (width - 1)) - 1) as f64;
            ((signed() as f64 / m).max(-1.0) as f32).to_bits()
        }
        Numeric::Float => match width {
            32 => raw as u32,
            16 => crate::float::f16_to_f32(raw as u16),
            // unsigned 11/10-bit floats: a half's exponent and top mantissa bits, no sign
            11 | 10 => crate::float::f16_to_f32((raw << (15 - width)) as u16),
            _ => return Err(unsupported(i, format!("{width}-bit float channel"))),
        },
    })
}

/// A 32-bit register value converted to one channel of `width` bits (typed stores).
/// Normalized formats round to nearest after clamping (D3D conversion rules).
pub(crate) fn pack_channel(i: &Inst, v: u32, width: u32, num: Numeric) -> Result<u64> {
    let max = (1u64 << width) - 1;
    let f = f32::from_bits(v);
    Ok(match num {
        Numeric::Uint | Numeric::Sint => v as u64 & max,
        Numeric::Unorm => {
            let x = if f.is_nan() { 0.0 } else { f.clamp(0.0, 1.0) };
            (x as f64 * max as f64).round() as u64
        }
        Numeric::Snorm => {
            let m = ((1u64 << (width - 1)) - 1) as f64;
            let x = if f.is_nan() { 0.0 } else { f.clamp(-1.0, 1.0) };
            ((x as f64 * m).round() as i64 as u64) & max
        }
        Numeric::Uscaled => (f.max(0.0).min(max as f32) as u64) & max,
        Numeric::Sscaled => (f as i64 as u64) & max,
        Numeric::Float => match width {
            32 => v as u64,
            16 => crate::float::f32_to_f16(v, crate::float::Round::Nearest) as u64,
            11 | 10 => small_float(v, width - 5),
            _ => return Err(unsupported(i, format!("{width}-bit float channel store"))),
        },
    })
}

/// The address of a buffer access of `size` bytes for one lane, or None when it is out of
/// range (loads read 0, stores are dropped). Raw (no idxen): offset = vgpr (offen) + inst
/// offset. Structured (idxen): index = vgpr, offset = next vgpr (offen) + inst offset,
/// address = base + soffset + index * stride + offset. Range check by V# OOB_SELECT
/// (RDNA2 ISA, buffer addressing): 0 index >= num_records or offset + size > stride;
/// 1 index >= num_records; 2 num_records == 0; 3 raw: offset + size > num_records
/// (stride 0 or no index) else index >= num_records.
fn buffer_lane_addr(vs: &Vsharp, i: &Inst, w: &Wave, lane: usize, soff: u32, size: u64) -> Option<u64> {
    let v = |k: u16| w.v[(i.vaddr + k) as usize][lane];
    let (index, voff) = match (i.idxen, i.offen) {
        (true, true) => (v(0) as u64, v(1) as u64),
        (true, false) => (v(0) as u64, 0),
        (false, true) => (0, v(0) as u64),
        (false, false) => (0, 0),
    };
    let off = voff + i.offset as u64;
    let n = vs.num_records as u64;
    let stride = vs.stride as u64;
    let ok = match vs.oob_select {
        0 => index < n && off + size <= stride.max(1),
        1 => index < n,
        2 => n != 0,
        _ => {
            if stride == 0 || !i.idxen {
                off + size <= n
            } else {
                index < n
            }
        }
    };
    ok.then(|| vs.base + soff as u64 + index * stride + off)
}

/// buffer_load_format_{x,xy,xyz,xyzw} and structured (idxen) dword loads and stores.
fn mubuf_typed(w: &mut Wave, i: &Inst, cx: &mut Ctx, d: &[u32; 4], vs: &Vsharp) -> Result<()> {
    let n = i.name;
    let soff = if i.soffset == NULL { 0 } else { ssrc(w, i, i.soffset, 1)? as u32 };
    let exec = w.exec();
    if let Some(comps) = n.strip_prefix("buffer_load_format_") {
        let count = match comps {
            "x" => 1,
            "xy" => 2,
            "xyz" => 3,
            "xyzw" => 4,
            _ => return Err(unsupported(i, "d16 formatted buffer access not modelled")),
        };
        let fmt = (d[3] >> 12) & 0x7F;
        let (bits, num) = buffer_format(fmt).ok_or_else(|| unsupported(i, format!("buffer format {fmt} (V# {:08x} {:08x} {:08x} {:08x})", d[0], d[1], d[2], d[3])))?;
        let total: u32 = bits.iter().sum();
        let size = (total / 8) as u64;
        let sel = [d[3] & 7, (d[3] >> 3) & 7, (d[3] >> 6) & 7, (d[3] >> 9) & 7];
        let one = if matches!(num, Numeric::Uint | Numeric::Sint) { 1 } else { 1.0f32.to_bits() };
        for lane in 0..w.lanes() {
            if exec >> lane & 1 == 0 {
                continue;
            }
            // channels in register form; past the format's channels: 0, alpha 1
            let mut ch = [0u32, 0, 0, one];
            if let Some(addr) = buffer_lane_addr(vs, i, w, lane, soff, size) {
                let b = rd(cx, w, i, MemSpace::Buffer, lane as u8, addr, size as usize)?;
                let mut x = [0u8; 16];
                x[..b.len()].copy_from_slice(&b);
                let all = u128::from_le_bytes(x);
                let mut at = 0;
                for (k, &wd) in bits.iter().enumerate() {
                    ch[k] = convert_channel(i, (all >> at) as u64, wd, num)?;
                    at += wd;
                }
            } else {
                ch = [0, 0, 0, 0];
            }
            for (k, &s) in sel.iter().enumerate().take(count) {
                let v = match s {
                    0 => 0,
                    1 => one,
                    4..=7 => ch[(s - 4) as usize],
                    s => return Err(unsupported(i, format!("V# DST_SEL {s}"))),
                };
                w.vset(i.vdata + k as u16, lane, v);
            }
        }
        return Ok(());
    }
    if let Some(comps) = n.strip_prefix("buffer_store_format_") {
        let count = match comps {
            "x" => 1,
            "xy" => 2,
            "xyz" => 3,
            "xyzw" => 4,
            _ => return Err(unsupported(i, "d16 formatted buffer access not modelled")),
        };
        let fmt = (d[3] >> 12) & 0x7F;
        let (bits, num) = buffer_format(fmt).ok_or_else(|| unsupported(i, format!("buffer format {fmt} (V# {:08x} {:08x} {:08x} {:08x})", d[0], d[1], d[2], d[3])))?;
        let total: u32 = bits.iter().sum();
        let size = (total / 8) as u64;
        for lane in 0..w.lanes() {
            if exec >> lane & 1 == 0 {
                continue;
            }
            let Some(addr) = buffer_lane_addr(vs, i, w, lane, soff, size) else { continue };
            // Channels the instruction does not supply keep the bytes in memory.
            let old = if count < bits.len() { rd(cx, w, i, MemSpace::Buffer, lane as u8, addr, size as usize)? } else { vec![0; size as usize] };
            let mut x = [0u8; 16];
            x[..old.len()].copy_from_slice(&old);
            let mut all = u128::from_le_bytes(x);
            let mut at = 0;
            for (k, &wd) in bits.iter().enumerate() {
                if k < count {
                    let v = w.v[(i.vdata + k as u16) as usize][lane];
                    let c = pack_channel(i, v, wd, num)? as u128;
                    let m = if wd == 64 { u64::MAX as u128 } else { (1u128 << wd) - 1 };
                    all = (all & !(m << at)) | ((c & m) << at);
                }
                at += wd;
            }
            wrm(cx, w, i, MemSpace::Buffer, lane as u8, addr, &all.to_le_bytes()[..size as usize])?;
        }
        return Ok(());
    }
    let s = mem_shape(i)?;
    if let Some(op) = &s.atomic {
        for lane in 0..w.lanes() {
            if exec >> lane & 1 == 0 {
                continue;
            }
            let nd = if s.bits64 { 2 } else { 1 };
            let vd = i.vdata as usize;
            let data = if s.bits64 { w.v[vd][lane] as u64 | (w.v[vd + 1][lane] as u64) << 32 } else { w.v[vd][lane] as u64 };
            let cmp = if op == "cmpswap" {
                if s.bits64 { w.v[vd + nd][lane] as u64 | (w.v[vd + nd + 1][lane] as u64) << 32 } else { w.v[vd + nd][lane] as u64 }
            } else {
                0
            };
            let mut old = 0u64;
            if let Some(addr) = buffer_lane_addr(vs, i, w, lane, soff, s.bytes as u64) {
                let b = cx.mem.read(addr, s.bytes).map_err(|e| mem_err(i, e))?;
                let mut x = [0u8; 8];
                x[..s.bytes].copy_from_slice(&b);
                old = u64::from_le_bytes(x);
                let new = atomic_op(i, op, old, data, cmp, 8 * s.bytes as u32)?;
                cx.mem.write(addr, &new.to_le_bytes()[..s.bytes]).map_err(|e| mem_err(i, e))?;
                w.ch_mem.push(MemAccess { op: MemOp::Atomic, space: MemSpace::Buffer, lane: lane as u8, size: s.bytes as u8, addr, value: new });
            }
            if i.glc {
                w.vset(i.vdata, lane, old as u32);
                if s.bits64 {
                    w.vset(i.vdata + 1, lane, (old >> 32) as u32);
                }
            }
        }
        return Ok(());
    }
    for lane in 0..w.lanes() {
        if exec >> lane & 1 == 0 {
            continue;
        }
        let addr = buffer_lane_addr(vs, i, w, lane, soff, s.bytes as u64);
        if s.load {
            let b = match addr {
                Some(a) => rd(cx, w, i, MemSpace::Buffer, lane as u8, a, s.bytes)?,
                None => vec![0; s.bytes],
            };
            load_to_vgpr(w, i.vdata, lane, &s, &b);
        } else if let Some(a) = addr {
            let b = store_bytes(w, i.vdata, lane, &s);
            wrm(cx, w, i, MemSpace::Buffer, lane as u8, a, &b)?;
        }
    }
    Ok(())
}

fn mubuf(w: &mut Wave, i: &Inst, cx: &mut Ctx) -> Result<()> {
    if matches!(i.name, "buffer_gl0_inv" | "buffer_gl1_inv") {
        return Ok(());
    }
    if i.lds {
        return Err(unsupported(i, "buffer load to LDS not modelled"));
    }
    if i.tfe {
        return Err(unsupported(i, "TFE not modelled"));
    }
    let d = [w.sget(i.srsrc), w.sget(i.srsrc + 1), w.sget(i.srsrc + 2), w.sget(i.srsrc + 3)];
    let vs = Vsharp::parse(i, &d)?;
    if i.name.starts_with("buffer_load_format_") || i.name.starts_with("buffer_store_format_") || i.idxen {
        return mubuf_typed(w, i, cx, &d, &vs);
    }
    let s = mem_shape(i)?;
    // lab: OOB_SELECT=1 with stride <= 1 and num_records = 0xffffffff, offset-only addressing,
    // has no bound that can trip: the same bytes as a raw buffer
    let raw_like = vs.oob_select == 1 && vs.stride <= 1 && vs.num_records == u32::MAX && !i.idxen;
    if !raw_like && (vs.oob_select != 3 || vs.stride != 0 && !i.idxen) {
        // Not a raw buffer: the general (structured / range-checked) path.
        return mubuf_typed(w, i, cx, &d, &vs);
    }
    if i.idxen {
        return Err(unsupported(i, "structured (idxen) buffer access not modelled"));
    }
    let soff = if i.soffset == NULL { 0 } else { ssrc(w, i, i.soffset, 1)? as u32 };
    let exec = w.exec();
    for lane in 0..WAVE {
        if exec >> lane & 1 == 0 {
            continue;
        }
        let voff = if i.offen { w.v[i.vaddr as usize][lane] } else { 0 };
        // Range check (raw buffer): bytes at offset (vgpr + inst offset) beyond num_records are
        // out of bounds; loads return 0, stores/atomics are dropped. The SGPR offset is added
        // to the address but not range-checked (unverified, see REPORT.md).
        let off = voff as u64 + i.offset as u64;
        let addr = vs.base + soff as u64 + off;
        let in_range = |o: u64, n: u64| o + n <= vs.num_records as u64;
        if let Some(op) = &s.atomic {
            let nd = if s.bits64 { 2 } else { 1 };
            let data = if s.bits64 { w.v[i.vdata as usize][lane] as u64 | (w.v[i.vdata as usize + 1][lane] as u64) << 32 } else { w.v[i.vdata as usize][lane] as u64 };
            let cmp = if op == "cmpswap" {
                let c = i.vdata as usize + nd;
                if s.bits64 { w.v[c][lane] as u64 | (w.v[c + 1][lane] as u64) << 32 } else { w.v[c][lane] as u64 }
            } else {
                0
            };
            let mut old = 0u64;
            if in_range(off, s.bytes as u64) {
                let b = cx.mem.read(addr, s.bytes).map_err(|e| mem_err(i, e))?;
                let mut x = [0u8; 8];
                x[..s.bytes].copy_from_slice(&b);
                old = u64::from_le_bytes(x);
                let new = atomic_op(i, op, old, data, cmp, 8 * s.bytes as u32)?;
                cx.mem.write(addr, &new.to_le_bytes()[..s.bytes]).map_err(|e| mem_err(i, e))?;
                w.ch_mem.push(MemAccess { op: MemOp::Atomic, space: MemSpace::Buffer, lane: lane as u8, size: s.bytes as u8, addr, value: new });
            }
            if i.glc {
                w.vset(i.vdata, lane, old as u32);
                if s.bits64 {
                    w.vset(i.vdata + 1, lane, (old >> 32) as u32);
                }
            }
            continue;
        }
        if s.load {
            let mut b = vec![0u8; s.bytes];
            let dw = s.bytes.div_ceil(4).max(1);
            for k in 0..dw {
                let n = s.bytes.min(4);
                let o = off + 4 * k as u64;
                if in_range(o, n as u64) {
                    let x = rd(cx, w, i, MemSpace::Buffer, lane as u8, addr + 4 * k as u64, n)?;
                    b[4 * k..4 * k + n].copy_from_slice(&x);
                }
            }
            load_to_vgpr(w, i.vdata, lane, &s, &b);
        } else {
            let b = store_bytes(w, i.vdata, lane, &s);
            for (k, c) in b.chunks(4).enumerate() {
                let o = off + 4 * k as u64;
                if in_range(o, c.len() as u64) {
                    wrm(cx, w, i, MemSpace::Buffer, lane as u8, addr + 4 * k as u64, c)?;
                }
            }
        }
    }
    Ok(())
}

// ------------------------------------------------------------------------------ FLAT / GLOBAL

fn flat(w: &mut Wave, i: &Inst, cx: &mut Ctx) -> Result<()> {
    if i.seg == 1 {
        return Err(unsupported(i, "scratch memory not modelled"));
    }
    if i.lds {
        return Err(unsupported(i, "FLAT LDS bit not modelled"));
    }
    if i.name.contains("addtid") {
        return Err(unsupported(i, "addtid forms not modelled"));
    }
    let s = mem_shape(i)?;
    let saddr = i.seg == 2 && i.soffset != NULL && i.soffset != 0x7f;
    let sbase = if saddr { w.sget64(i.soffset) } else { 0 };
    let exec = w.exec();
    // FLAT (seg 0) addresses are treated as global addresses: the LDS/scratch apertures are not
    // modelled (an access in them would need the aperture registers).
    for lane in 0..WAVE {
        if exec >> lane & 1 == 0 {
            continue;
        }
        let va = if saddr {
            sbase.wrapping_add(w.v[i.vaddr as usize][lane] as u64)
        } else {
            w.v[i.vaddr as usize][lane] as u64 | (w.v[i.vaddr as usize + 1][lane] as u64) << 32
        };
        let addr = va.wrapping_add(i.offset as i64 as u64);
        if let Some(op) = &s.atomic {
            let nd = if s.bits64 { 2 } else { 1 };
            let get = |r: usize| if s.bits64 { w.v[r][lane] as u64 | (w.v[r + 1][lane] as u64) << 32 } else { w.v[r][lane] as u64 };
            let data = get(i.vdata as usize);
            let cmp = if op == "cmpswap" { get(i.vdata as usize + nd) } else { 0 };
            let b = cx.mem.read(addr, s.bytes).map_err(|e| mem_err(i, e))?;
            let mut x = [0u8; 8];
            x[..s.bytes].copy_from_slice(&b);
            let old = u64::from_le_bytes(x);
            let new = atomic_op(i, op, old, data, cmp, 8 * s.bytes as u32)?;
            cx.mem.write(addr, &new.to_le_bytes()[..s.bytes]).map_err(|e| mem_err(i, e))?;
            w.ch_mem.push(MemAccess { op: MemOp::Atomic, space: MemSpace::Global, lane: lane as u8, size: s.bytes as u8, addr, value: new });
            if i.glc {
                w.vset(i.dst, lane, old as u32);
                if s.bits64 {
                    w.vset(i.dst + 1, lane, (old >> 32) as u32);
                }
            }
        } else if s.load {
            let b = rd(cx, w, i, MemSpace::Global, lane as u8, addr, s.bytes)?;
            load_to_vgpr(w, i.dst, lane, &s, &b);
        } else {
            let b = store_bytes(w, i.vdata, lane, &s);
            wrm(cx, w, i, MemSpace::Global, lane as u8, addr, &b)?;
        }
    }
    Ok(())
}

// ------------------------------------------------------------------------------ DS (LDS)

fn lds_read(cx: &Ctx, w: &mut Wave, lane: usize, addr: u32, n: usize) -> Vec<u8> {
    // Out-of-range LDS reads return 0 (RDNA2 ISA "LDS ... out-of-range").
    let a = addr as usize;
    let b = if a + n <= cx.lds.len() { cx.lds[a..a + n].to_vec() } else { vec![0; n] };
    log_access(w, MemOp::Load, MemSpace::Lds, lane as u8, addr as u64, &b);
    b
}

fn lds_write(cx: &mut Ctx, w: &mut Wave, lane: usize, addr: u32, b: &[u8]) {
    let a = addr as usize;
    if a + b.len() <= cx.lds.len() {
        cx.lds[a..a + b.len()].copy_from_slice(b);
    }
    log_access(w, MemOp::Store, MemSpace::Lds, lane as u8, addr as u64, b);
}

fn ds(w: &mut Wave, i: &Inst, cx: &mut Ctx) -> Result<()> {
    if i.gds {
        return Err(unsupported(i, "GDS not modelled"));
    }
    let n = i.name;
    let exec = w.exec();
    let off16 = i.offset as u32 | (i.offset1 << 8);
    let vget = |w: &Wave, r: u16, lane: usize, dw: usize| -> u64 {
        if dw == 2 { w.v[r as usize][lane] as u64 | (w.v[r as usize + 1][lane] as u64) << 32 } else { w.v[r as usize][lane] as u64 }
    };
    // cross-lane DS ops (no LDS access)
    match n {
        "ds_swizzle_b32" => {
            let src = w.v[i.vaddr as usize];
            let mut out = [0u32; WAVE];
            for lane in 0..WAVE {
                let s = if off16 & 0x8000 != 0 {
                    if off16 & 0x7F00 != 0 {
                        return Err(unsupported(i, format!("ds_swizzle offset 0x{off16:x} (rotate/FFT modes) not modelled")));
                    }
                    (lane & !3) | ((off16 as usize >> (2 * (lane & 3))) & 3)
                } else {
                    let (and_m, or_m, xor_m) = (off16 as usize & 31, (off16 as usize >> 5) & 31, (off16 as usize >> 10) & 31);
                    (lane & 32) | ((((lane & 31) & and_m) | or_m) ^ xor_m)
                };
                out[lane] = if exec >> s & 1 != 0 { src[s] } else { 0 };
            }
            for lane in 0..WAVE {
                if exec >> lane & 1 != 0 {
                    w.vset(i.dst, lane, out[lane]);
                }
            }
            return Ok(());
        }
        "ds_permute_b32" | "ds_bpermute_b32" => {
            let mut out = [0u32; WAVE];
            for lane in 0..WAVE {
                if exec >> lane & 1 == 0 {
                    continue;
                }
                let sel = ((w.v[i.vaddr as usize][lane].wrapping_add(off16)) / 4 % w.lanes() as u32) as usize;
                if n == "ds_permute_b32" {
                    out[sel] = w.v[i.vdata as usize][lane];
                } else {
                    out[lane] = if exec >> sel & 1 != 0 { w.v[i.vdata as usize][sel] } else { 0 };
                }
            }
            for lane in 0..WAVE {
                if exec >> lane & 1 != 0 {
                    w.vset(i.dst, lane, out[lane]);
                }
            }
            return Ok(());
        }
        "ds_nop" => return Ok(()),
        _ => {}
    }
    for lane in 0..WAVE {
        if exec >> lane & 1 == 0 {
            continue;
        }
        let base = w.v[i.vaddr as usize][lane];
        if let Some(rest) = n.strip_prefix("ds_write2").or_else(|| n.strip_prefix("ds_read2")) {
            let st64 = rest.starts_with("st64");
            let sz = if n.ends_with("b64") { 8u32 } else { 4 };
            let mul = sz * if st64 { 64 } else { 1 };
            let a0 = base.wrapping_add(i.offset as u32 * mul);
            let a1 = base.wrapping_add(i.offset1 * mul);
            let dw = (sz / 4) as usize;
            if n.starts_with("ds_write2") {
                let d0 = vget(w, i.vdata, lane, dw).to_le_bytes();
                let d1 = vget(w, i.data1, lane, dw).to_le_bytes();
                lds_write(cx, w, lane, a0, &d0[..sz as usize]);
                lds_write(cx, w, lane, a1, &d1[..sz as usize]);
            } else {
                let b0 = lds_read(cx, w, lane, a0, sz as usize);
                let b1 = lds_read(cx, w, lane, a1, sz as usize);
                for k in 0..dw {
                    w.vset(i.dst + k as u16, lane, le32(&b0, k));
                    w.vset(i.dst + (dw + k) as u16, lane, le32(&b1, k));
                }
            }
            continue;
        }
        let addr = base.wrapping_add(off16);
        if let Some(t) = n.strip_prefix("ds_write_") {
            let (bytes, hi) = match t {
                "b8" => (1, false),
                "b16" => (2, false),
                "b32" => (4, false),
                "b64" => (8, false),
                "b96" => (12, false),
                "b128" => (16, false),
                "b8_d16_hi" => (1, true),
                "b16_d16_hi" => (2, true),
                _ => return Err(unsupported(i, "DS write form not implemented")),
            };
            let b: Vec<u8> = if bytes >= 4 {
                (0..bytes / 4).flat_map(|k| w.v[i.vdata as usize + k][lane].to_le_bytes()).collect()
            } else {
                let v = w.v[i.vdata as usize][lane];
                let v = if hi { v >> 16 } else { v };
                v.to_le_bytes()[..bytes].to_vec()
            };
            lds_write(cx, w, lane, addr, &b);
            continue;
        }
        if let Some(t) = n.strip_prefix("ds_read_") {
            let shape = match t {
                "b32" => MemShape { load: true, store: false, atomic: None, bytes: 4, signed: false, d16: false, d16_hi: false, bits64: false },
                "b64" => MemShape { bytes: 8, ..mem_shape_default() },
                "b96" => MemShape { bytes: 12, ..mem_shape_default() },
                "b128" => MemShape { bytes: 16, ..mem_shape_default() },
                "u8" => MemShape { bytes: 1, ..mem_shape_default() },
                "i8" => MemShape { bytes: 1, signed: true, ..mem_shape_default() },
                "u16" => MemShape { bytes: 2, ..mem_shape_default() },
                "i16" => MemShape { bytes: 2, signed: true, ..mem_shape_default() },
                "u8_d16" => MemShape { bytes: 1, d16: true, ..mem_shape_default() },
                "u8_d16_hi" => MemShape { bytes: 1, d16: true, d16_hi: true, ..mem_shape_default() },
                "i8_d16" => MemShape { bytes: 1, signed: true, d16: true, ..mem_shape_default() },
                "i8_d16_hi" => MemShape { bytes: 1, signed: true, d16: true, d16_hi: true, ..mem_shape_default() },
                "u16_d16" => MemShape { bytes: 2, d16: true, ..mem_shape_default() },
                "u16_d16_hi" => MemShape { bytes: 2, d16: true, d16_hi: true, ..mem_shape_default() },
                _ => return Err(unsupported(i, "DS read form not implemented")),
            };
            let b = lds_read(cx, w, lane, addr, shape.bytes);
            load_to_vgpr(w, i.dst, lane, &shape, &b);
            continue;
        }
        // atomics: ds_<op>[_rtn]_<ty>
        let body = &n[3..];
        let rtn = body.contains("_rtn_");
        let body = body.replace("_rtn", "");
        if body.contains("src2") || body.contains("f32") || body.contains("f64") || body.contains("wrap") || body.contains("condxchg") || body.contains("gws") || body.contains("append") || body.contains("consume") || body.contains("ordered") || body.contains("addtid") || body.contains("wrxchg2") {
            return Err(unsupported(i, "DS operation not implemented"));
        }
        let (op, ty) = body.rsplit_once('_').ok_or_else(|| unsupported(i, "DS operation not implemented"))?;
        let bits64 = ty.ends_with("64");
        let dw = if bits64 { 2 } else { 1 };
        let sz = 4 * dw;
        let data0 = vget(w, i.vdata, lane, dw);
        let data1 = vget(w, i.data1, lane, dw);
        let old_b = if (addr as usize) + sz <= cx.lds.len() { cx.lds[addr as usize..addr as usize + sz].to_vec() } else { vec![0; sz] };
        let mut x = [0u8; 8];
        x[..sz].copy_from_slice(&old_b);
        let old = u64::from_le_bytes(x);
        let new = match op {
            // DS_CMPST: compare with DATA0, store DATA1 (RDNA2 ISA DS_CMPST_B32).
            "cmpst" => {
                if old == data0 { data1 } else { old }
            }
            "mskor" => (old & !data0) | data1,
            "min" | "max" => {
                let o = format!("{op}_{ty}");
                atomic_op(i, &o, old, data0, 0, 8 * sz as u32)?
            }
            _ => atomic_op(i, op, old, data0, 0, 8 * sz as u32)?,
        };
        if (addr as usize) + sz <= cx.lds.len() {
            cx.lds[addr as usize..addr as usize + sz].copy_from_slice(&new.to_le_bytes()[..sz]);
        }
        w.ch_mem.push(MemAccess { op: MemOp::Atomic, space: MemSpace::Lds, lane: lane as u8, size: sz as u8, addr: addr as u64, value: new });
        if rtn {
            w.vset(i.dst, lane, old as u32);
            if bits64 {
                w.vset(i.dst + 1, lane, (old >> 32) as u32);
            }
        }
    }
    Ok(())
}

fn mem_shape_default() -> MemShape {
    MemShape { load: true, store: false, atomic: None, bytes: 4, signed: false, d16: false, d16_hi: false, bits64: false }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buffer_formats_and_channel_conversions() {
        use Numeric::*;
        assert_eq!(buffer_format(5), Some((&[8u32][..], Uint)));
        assert_eq!(buffer_format(13), Some((&[16u32][..], Float)));
        assert_eq!(buffer_format(20), Some((&[32u32][..], Uint)));
        assert_eq!(buffer_format(22), Some((&[32u32][..], Float)));
        assert_eq!(buffer_format(56), Some((&[8u32, 8, 8, 8][..], Unorm)));
        assert_eq!(buffer_format(77), Some((&[32u32, 32, 32, 32][..], Float)));
        assert_eq!(buffer_format(0), None);
        assert_eq!(buffer_format(78), None);
        let i = crate::decode::decode(&[0xBF81_0000], 0).unwrap();
        for raw in [0u64, 1, 128, 255] {
            let f = convert_channel(&i, raw, 8, Unorm).unwrap();
            assert_eq!(pack_channel(&i, f, 8, Unorm).unwrap(), raw);
            let s = convert_channel(&i, raw, 8, Uint).unwrap();
            assert_eq!(pack_channel(&i, s, 8, Uint).unwrap(), raw);
        }
        assert_eq!(convert_channel(&i, 0xFF, 8, Sint).unwrap(), u32::MAX);
        assert_eq!(f32::from_bits(convert_channel(&i, 0x81, 8, Snorm).unwrap()), -1.0);
        assert_eq!(pack_channel(&i, 300, 8, Uint).unwrap(), 300 & 0xFF);
        // small floats: pack then unpack is the identity on representable values
        for raw in [0u64, 1, 0x3F, 15 << 6, (15 << 6) | 0x2A, 30 << 6 | 0x3F] {
            let f = convert_channel(&i, raw, 11, Float).unwrap();
            assert_eq!(pack_channel(&i, f, 11, Float).unwrap(), raw, "{raw:#x}");
        }
        assert_eq!(pack_channel(&i, 1.0f32.to_bits(), 10, Float).unwrap(), 15 << 5);
        assert_eq!(pack_channel(&i, (-2.0f32).to_bits(), 11, Float).unwrap(), 0);
        assert_eq!(pack_channel(&i, 1.0e9f32.to_bits(), 11, Float).unwrap(), 0x1F << 6);
    }

    #[test]
    fn thread_limit_trims_exec_and_waves() {
        let launch = capsule::event::Launch { threads: [128, 1, 1], ..Default::default() };
        let gl = |g: u32, limit| GroupLaunch { launch: launch.clone(), user_data: vec![], group: [g, 0, 0], w32: false, limit };
        assert_eq!(make_waves(&gl(1, None)).unwrap().len(), 2);
        // 130 threads: group 0 full, group 1 has 2 threads in wave 0 and no wave 1.
        let w = make_waves(&gl(0, Some([130, 1, 1]))).unwrap();
        assert_eq!(w.len(), 2);
        assert_eq!(w[1].exec(), !0);
        let w = make_waves(&gl(1, Some([130, 1, 1]))).unwrap();
        assert_eq!(w.len(), 1);
        assert_eq!(w[0].exec(), 0b11);
        assert_eq!(w[0].v[0][1], 1);
    }
}
