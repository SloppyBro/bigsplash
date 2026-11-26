//! Static dataflow of a program: what it reads and writes, in terms of its
//! root signature, from the same IR and resource tracking the translator
//! uses ([`crate::spill::build`], [`crate::resource::track`]).
//!
//! Every memory access becomes an [`Access`]: direction, the place it
//! reaches ([`Target`]: a descriptor-table entry, a root view, the dynamic
//! heap, title memory by address, LDS, GDS, scratch) and the byte offset
//! within it as an expression over the program's inputs ([`Expr`]: root
//! constants, thread and group ids, loaded values). Nothing is executed;
//! an offset the code computes from data stays symbolic.
//!
//! An expression over root constants alone can be evaluated against a
//! dispatch's user data ([`Expr::eval`]), which is how a frame's dispatch
//! list turns these into address ranges.

use std::collections::HashMap;
use std::fmt;

use crate::ShaderError;
use crate::gfx10::{Fields, NULL, Operand};
use crate::ir::{Inst, Program, Reg, Value};
use crate::native::{
    HwStage, NativeProgram, ResourceType, RootParam, RootType, StageIo, UsedResource,
};
use crate::resource::{self, Address, Resources, Source};
use crate::{Container, FourCC};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Dir {
    Read,
    Write,
    /// Read-modify-write (atomics).
    Atomic,
}

impl Dir {
    pub fn writes(self) -> bool {
        matches!(self, Dir::Write | Dir::Atomic)
    }
    pub fn tag(self) -> &'static str {
        match self {
            Dir::Read => "r",
            Dir::Write => "w",
            Dir::Atomic => "rw",
        }
    }
}

/// A value of the program as an expression over its inputs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Expr {
    Const(u32),
    /// Dword `dword` of root parameter `slot` (user-data dword `ud`).
    Param {
        root: RootType,
        slot: u8,
        dword: u32,
        ud: u32,
    },
    /// A system value: `tgid.x`, `tid.x`, a register read before any write.
    Sys(String),
    /// Dword `k` of what a load at an address reads.
    Load {
        at: Box<Expr>,
        k: u8,
    },
    /// Dword `k` of a descriptor-table entry: `slot` root slot, `dword` in the table.
    Desc {
        slot: u8,
        dword: u32,
        k: u8,
    },
    Op(&'static str, Vec<Expr>),
    /// Joined from several paths.
    Phi(Vec<Expr>),
    /// Not followed further (depth, or an operation not modelled).
    Opaque(&'static str),
}

impl Expr {
    /// The value under the dispatch's user data (`ud`, by user-data dword);
    /// `None` when it depends on anything else.
    pub fn eval(&self, ud: &[u32]) -> Option<u32> {
        Some(match self {
            Expr::Const(c) => *c,
            Expr::Param {
                root: RootType::Constants | RootType::Descriptor | RootType::Table,
                ud: i,
                ..
            } => *ud.get(*i as usize)?,
            Expr::Param { .. } => return None,
            Expr::Op(op, a) => {
                let x: Option<Vec<u32>> = a.iter().map(|e| e.eval(ud)).collect();
                let x = x?;
                let (a, b) = (x.first().copied()?, x.get(1).copied().unwrap_or(0));
                match *op {
                    "+" => x.iter().fold(0u32, |s, v| s.wrapping_add(*v)),
                    "-" => a.wrapping_sub(b),
                    "*" => a.wrapping_mul(b),
                    "<<" => a.wrapping_shl(b & 31),
                    ">>" => a.wrapping_shr(b & 31),
                    "&" => a & b,
                    "|" => a | b,
                    "^" => a ^ b,
                    _ => return None,
                }
            }
            Expr::Phi(a) => {
                let v = a.first()?.eval(ud)?;
                if a.iter().all(|e| e.eval(ud) == Some(v)) {
                    v
                } else {
                    return None;
                }
            }
            _ => return None,
        })
    }

    /// The part of a sum that does not depend on anything but user data
    /// (the lowest address it reaches, if the rest is non-negative), and
    /// whether there is a rest.
    pub fn base(&self, ud: &[u32]) -> (Option<u32>, bool) {
        if let Some(v) = self.eval(ud) {
            return (Some(v), false);
        }
        match self {
            Expr::Op("+", a) => {
                let mut sum = 0u32;
                let mut known = false;
                for e in a {
                    let (v, _) = e.base(ud);
                    if let Some(v) = v {
                        sum = sum.wrapping_add(v);
                        known = true;
                    }
                }
                (known.then_some(sum), true)
            }
            _ => (None, true),
        }
    }

    fn size(&self) -> usize {
        match self {
            Expr::Op(_, a) | Expr::Phi(a) => 1 + a.iter().map(Expr::size).sum::<usize>(),
            Expr::Load { at, .. } => 1 + at.size(),
            _ => 1,
        }
    }
}

impl fmt::Display for Expr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Expr::Const(c) if *c < 10 => write!(f, "{c}"),
            Expr::Const(c) if *c >= 0xFFFF_0000 => write!(f, "-{:#x}", c.wrapping_neg()),
            Expr::Const(c) => write!(f, "{c:#x}"),
            Expr::Param {
                root, slot, dword, ..
            } => match root {
                RootType::Constants => write!(f, "rc{slot}[{dword}]"),
                RootType::Descriptor => {
                    write!(f, "view{slot}.{}", if *dword == 0 { "lo" } else { "hi" })
                }
                RootType::Table => write!(f, "table{slot}"),
                RootType::ResourceHeap => write!(f, "heap"),
                RootType::SamplerHeap => write!(f, "sheap"),
                _ => write!(f, "root{slot}[{dword}]"),
            },
            Expr::Sys(s) => f.write_str(s),
            Expr::Load { at, k } => write!(f, "ld{k}[{at}]"),
            Expr::Desc { slot, dword, k } => write!(f, "t{slot}+{dword}.d{k}"),
            Expr::Op(op, a) if a.len() == 1 => write!(f, "{op}({})", a[0]),
            Expr::Op(op, a) if op.chars().all(|c| !c.is_alphabetic()) => {
                f.write_str("(")?;
                for (i, e) in a.iter().enumerate() {
                    if i > 0 {
                        write!(f, " {op} ")?;
                    }
                    write!(f, "{e}")?;
                }
                f.write_str(")")
            }
            Expr::Op(op, a) => {
                write!(f, "{op}(")?;
                for (i, e) in a.iter().enumerate() {
                    if i > 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{e}")?;
                }
                f.write_str(")")
            }
            Expr::Phi(a) => {
                f.write_str("phi(")?;
                for (i, e) in a.iter().enumerate() {
                    if i > 0 {
                        f.write_str(" | ")?;
                    }
                    write!(f, "{e}")?;
                }
                f.write_str(")")
            }
            Expr::Opaque(what) => write!(f, "?{what}"),
        }
    }
}

/// Where an access lands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// A descriptor-table entry: root slot, dword in the table, and the
    /// used-resource range it falls in (kind, shader register).
    Table {
        slot: u8,
        dword: u32,
        /// The entry is picked by a computed index (`dword` is then the
        /// constant part).
        indexed: bool,
        kind: Option<ResourceType>,
        register: Option<u32>,
        /// Dword of the used range's first entry (what a capture records).
        range_dword: Option<u32>,
    },
    /// A root view (64-bit address in the root signature), and its shader register.
    View {
        slot: u8,
        kind: Option<ResourceType>,
        register: Option<u32>,
    },
    /// A view-heap descriptor at a computed index (SM 6.6 dynamic resources).
    Heap {
        index: Expr,
    },
    /// Title memory by address: the address as low and high dwords.
    Memory {
        lo: Expr,
        hi: Expr,
    },
    /// A descriptor the code builds from numbers, or loads from memory.
    Other(String),
    Lds,
    Gds,
    Scratch,
    /// The program's own constant table (after its code).
    Code,
}

impl Target {
    /// A short key for queries: `t2+8`, `view3`, `heap`, `mem`, `lds`.
    pub fn key(&self) -> String {
        match self {
            Target::Table {
                slot,
                dword,
                indexed,
                ..
            } => {
                format!("t{slot}+{dword}{}", if *indexed { "+i" } else { "" })
            }
            Target::View { slot, .. } => format!("view{slot}"),
            Target::Heap { .. } => "heap".into(),
            Target::Memory { .. } => "mem".into(),
            Target::Other(_) => "other".into(),
            Target::Lds => "lds".into(),
            Target::Gds => "gds".into(),
            Target::Scratch => "scratch".into(),
            Target::Code => "code".into(),
        }
    }

    /// What the key does not say: register, kind, raw address.
    pub fn detail(&self) -> String {
        let kind = |k: &Option<ResourceType>| match k {
            Some(ResourceType::Uav) => "uav",
            Some(ResourceType::Srv) => "srv",
            Some(ResourceType::Cbv) => "cbv",
            Some(ResourceType::Sampler) => "sampler",
            _ => "?",
        };
        let letter = |k: &Option<ResourceType>| match k {
            Some(ResourceType::Uav) => "u",
            Some(ResourceType::Srv) => "t",
            Some(ResourceType::Cbv) => "b",
            Some(ResourceType::Sampler) => "s",
            _ => "r",
        };
        match self {
            Target::Table {
                kind: k,
                register: Some(r),
                ..
            } => format!("{}{r} {}", letter(k), kind(k)),
            Target::Table { kind: k, .. } => kind(k).to_owned(),
            Target::View {
                kind: k,
                register: Some(r),
                ..
            } => format!("{}{r} {}", letter(k), kind(k)),
            Target::View { kind: k, .. } => kind(k).to_owned(),
            Target::Heap { index } => format!("index {index}"),
            Target::Memory { lo, hi } => format!("{lo} : {hi}"),
            Target::Other(s) => s.clone(),
            _ => String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Access {
    /// Byte offset of the instruction in the program.
    pub at: usize,
    pub op: &'static str,
    pub dir: Dir,
    pub target: Target,
    /// Byte offset within the target (for [`Target::Memory`], within the
    /// address the target names; for LDS, the LDS address).
    pub offset: Expr,
    /// Bytes per lane.
    pub bytes: u32,
}

/// The dataflow of one program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Flow {
    pub stage: HwStage,
    pub wave64: bool,
    /// Compute: thread-group size; LDS bytes per group.
    pub threads: [u32; 3],
    pub lds_bytes: u32,
    pub layout: Vec<RootParam>,
    pub used: Vec<UsedResource>,
    pub accesses: Vec<Access>,
    /// Resource tracking failed: accesses through descriptors are then
    /// listed as [`Target::Other`].
    pub tracking: Option<String>,
}

/// The program of a console container the translator would take (vertex,
/// pixel, compute or mesh).
pub fn native_of(container: &[u8]) -> Result<NativeProgram, ShaderError> {
    let c = Container::parse(container)?;
    let dxil = c
        .part(FourCC::DXIL)
        .or(c.part(FourCC::ACCC))
        .ok_or(ShaderError::Malformed("no DXIL part"))?;
    crate::native_programs(dxil.data)?
        .into_iter()
        .find(|p| {
            matches!(
                p.stage,
                HwStage::Vs | HwStage::Ps | HwStage::Cs | HwStage::Ms
            )
        })
        .ok_or(ShaderError::Unsupported {
            offset: 0,
            what: "a container without a vertex, pixel, compute or mesh program",
        })
}

/// The dataflow of a console shader container's program.
pub fn analyze(container: &[u8]) -> Result<Flow, ShaderError> {
    let native = native_of(container)?;
    analyze_native(&native)
}

pub fn analyze_native(native: &NativeProgram) -> Result<Flow, ShaderError> {
    let p = crate::spill::build(native)?;
    let st = crate::structure::structure(&p);
    let (res, tracking) = match resource::track(&p, &native.layout, native.stage, st.as_ref().ok())
    {
        Ok(r) => (r, None),
        Err(e) => match resource::track(&p, &native.layout, native.stage, None) {
            Ok(r) => (r, Some(format!("{e} (traced without lane paths)"))),
            Err(_) => (Resources::default(), Some(e.to_string())),
        },
    };
    let (threads, lds_bytes) = match &native.io {
        StageIo::Cs(cs) => (cs.threads, cs.lds_bytes()),
        StageIo::Ms(ms) => ([ms.threads, 1, 1], ms.lds_bytes),
        _ => ([0; 3], 0),
    };
    let w = Walker::new(&p, native, &res);
    let mut accesses = Vec::new();
    for (b, block) in p.blocks.iter().enumerate() {
        for (i, inst) in block.insts.iter().enumerate() {
            w.access(inst, (b, i), &mut accesses);
        }
    }
    // Loop entries are copied blocks: one access per instruction and place.
    let mut seen = std::collections::HashSet::new();
    accesses.retain(|a: &Access| seen.insert((a.at, a.dir, a.target.key(), a.offset.to_string())));
    accesses.sort_by_key(|a| a.at);
    Ok(Flow {
        stage: native.stage,
        wave64: native.wave64,
        threads,
        lds_bytes,
        layout: native.layout.clone(),
        used: native.used.clone(),
        accesses,
        tracking,
    })
}

struct Walker<'a> {
    p: &'a Program,
    native: &'a NativeProgram,
    res: &'a Resources,
    defs: HashMap<Value, (usize, usize)>,
    phis: HashMap<Value, (usize, usize)>,
    inputs: HashMap<Value, Reg>,
    params: HashMap<Value, (usize, u32)>,
    scalar: HashMap<(usize, usize), Address>,
}

/// Expressions deeper than this are cut ([`Expr::Opaque`]).
const DEPTH: u32 = 7;

impl<'a> Walker<'a> {
    fn new(p: &'a Program, native: &'a NativeProgram, res: &'a Resources) -> Self {
        let mut defs = HashMap::new();
        let mut phis = HashMap::new();
        for (b, block) in p.blocks.iter().enumerate() {
            for (k, phi) in block.phis.iter().enumerate() {
                phis.insert(phi.value, (b, k));
            }
            for (i, inst) in block.insts.iter().enumerate() {
                for &(_, v) in &inst.writes {
                    defs.insert(v, (b, i));
                }
            }
        }
        Walker {
            p,
            native,
            res,
            defs,
            phis,
            inputs: p.inputs.iter().map(|&(r, v)| (v, r)).collect(),
            params: res.params.iter().map(|&(v, l, d)| (v, (l, d))).collect(),
            scalar: res.scalar.iter().copied().collect(),
        }
    }

    fn inst(&self, site: (usize, usize)) -> &'a Inst {
        &self.p.blocks[site.0].insts[site.1]
    }

    /// The value dword `k` of operand `op` holds when `inst` reads it.
    fn operand(&self, inst: &Inst, op: &Operand, k: u8, depth: u32) -> Expr {
        match *op {
            Operand::Scalar { code: NULL, .. } => Expr::Const(0),
            Operand::Scalar { code, .. } => match inst.read(Reg::S(code + k)) {
                Some(v) => self.value(v, depth),
                None => Expr::Opaque("sgpr"),
            },
            Operand::Vector { reg, .. } => match inst.read(Reg::V(reg + k)) {
                Some(v) => self.value(v, depth),
                None => Expr::Opaque("vgpr"),
            },
            Operand::Const(code) => match resource::inline(code) {
                Some(c) => Expr::Const(c),
                None => Expr::Opaque("special"),
            },
            Operand::Literal(c) => Expr::Const(c),
            Operand::Attr { .. } => Expr::Opaque("attr"),
        }
    }

    fn param_expr(&self, layout: usize, dword: u32) -> Expr {
        match self.native.layout.get(layout) {
            Some(rp) => Expr::Param {
                root: rp.root,
                slot: rp.slot,
                dword,
                ud: u32::from(rp.user_data) + dword,
            },
            None => Expr::Opaque("param"),
        }
    }

    fn sys(&self, r: Reg) -> Expr {
        if let StageIo::Cs(cs) = &self.native.io {
            let (ids, info) = cs.system_sgprs();
            if let Reg::S(n) = r {
                for (c, id) in ids.iter().enumerate() {
                    if *id == Some(n) {
                        return Expr::Sys(format!("tgid.{}", ["x", "y", "z"][c]));
                    }
                }
                if info == Some(n) {
                    return Expr::Sys("tginfo".into());
                }
            }
            if let Reg::V(n) = r
                && n < cs.thread_id_vgprs()
            {
                return Expr::Sys(format!("tid.{}", ["x", "y", "z"][usize::from(n)]));
            }
        }
        Expr::Sys(match r {
            Reg::S(n) => format!("s{n}"),
            Reg::V(n) => format!("v{n}"),
            Reg::Scc => "scc".into(),
        })
    }

    /// `v` as an expression.
    fn value(&self, v: Value, depth: u32) -> Expr {
        if let Some(&(l, d)) = self.params.get(&v) {
            return self.param_expr(l, d);
        }
        if let Some(&r) = self.inputs.get(&v) {
            return self.sys(r);
        }
        if depth == 0 {
            return Expr::Opaque("deep");
        }
        if let Some(&(b, k)) = self.phis.get(&v) {
            let phi = &self.p.blocks[b].phis[k];
            let mut args: Vec<Expr> = Vec::new();
            for &a in &phi.args {
                if a == v {
                    continue;
                }
                let e = self.value(a, depth - 1);
                if !args.contains(&e) {
                    args.push(e);
                }
            }
            return match args.len() {
                0 => Expr::Opaque("phi"),
                1 => args.pop().unwrap(),
                _ if args.len() > 4 => Expr::Opaque("phi"),
                _ => Expr::Phi(args),
            };
        }
        let Some(&site) = self.defs.get(&v) else {
            return Expr::Opaque("undef");
        };
        let inst = self.inst(site);
        // Which dword of its result `v` is.
        let k = inst
            .writes
            .iter()
            .filter(|w| !matches!(w.0, Reg::Scc))
            .position(|w| w.1 == v)
            .unwrap_or(0) as u8;
        self.defined(inst, site, k, depth - 1)
    }

    fn defined(&self, inst: &Inst, site: (usize, usize), k: u8, depth: u32) -> Expr {
        let name = inst.name();
        match &inst.fields {
            Fields::Smem { .. }
                if name.starts_with("s_load_") || name.starts_with("s_buffer_load_") =>
            {
                if let Some(a) = self.scalar.get(&site) {
                    let at = self.address(a, depth);
                    // Words of a descriptor-table entry read as data.
                    if let Some(rp) = self.native.layout.get(a.param)
                        && rp.root == RootType::Table
                        && a.dynamic.is_none()
                    {
                        return Expr::Desc {
                            slot: rp.slot,
                            dword: a.offset / 4,
                            k,
                        };
                    }
                    return Expr::Load {
                        at: Box::new(at),
                        k,
                    };
                }
                if name.starts_with("s_buffer_load_")
                    && let Some(t) = self.descriptor_target(site, depth)
                {
                    let Fields::Smem {
                        offset, soffset, ..
                    } = &inst.fields
                    else {
                        unreachable!()
                    };
                    let off = add(
                        self.operand(inst, soffset, 0, depth),
                        Expr::Const(*offset as u32),
                    );
                    return Expr::Load {
                        at: Box::new(Expr::Op("buf", vec![Expr::Sys(t.key()), off])),
                        k,
                    };
                }
                Expr::Opaque("s_load")
            }
            Fields::Flat {
                addr,
                saddr,
                offset,
                ..
            } if name.starts_with("global_load") => {
                let at = self.flat_address(inst, addr.as_ref(), saddr.as_ref(), *offset, depth);
                Expr::Load {
                    at: Box::new(at),
                    k,
                }
            }
            Fields::Buffer { .. }
                if name.starts_with("buffer_load") || name.starts_with("tbuffer_load") =>
            {
                let t = self
                    .descriptor_target(site, depth)
                    .map(|t| t.key())
                    .unwrap_or_else(|| "?".into());
                let off = self.buffer_offset(inst, depth);
                Expr::Load {
                    at: Box::new(Expr::Op("buf", vec![Expr::Sys(t), off])),
                    k,
                }
            }
            Fields::Sop { dst, src, imm } => {
                let s = |i: usize, kk: u8| match src.get(i) {
                    Some(op) => self.operand(inst, op, kk, depth),
                    None => Expr::Opaque("src"),
                };
                let wide = matches!(dst, Some(Operand::Scalar { dwords: 2, .. }));
                let kk = if wide { k } else { 0 };
                match name {
                    "s_mov_b32" | "s_mov_b64" | "s_cmov_b32" | "s_cmov_b64" => s(0, kk),
                    "s_movk_i32" => Expr::Const(imm.map_or(0, |i| i as i16 as i32 as u32)),
                    "s_add_u32" | "s_add_i32" | "s_addc_u32" => add(s(0, 0), s(1, 0)),
                    "s_addk_i32" => add(
                        s(0, 0),
                        Expr::Const(imm.map_or(0, |i| i as i16 as i32 as u32)),
                    ),
                    "s_sub_u32" | "s_sub_i32" | "s_subb_u32" => op2("-", s(0, 0), s(1, 0)),
                    "s_mul_i32" => op2("*", s(0, 0), s(1, 0)),
                    "s_mulk_i32" => op2(
                        "*",
                        s(0, 0),
                        Expr::Const(imm.map_or(0, |i| i as i16 as i32 as u32)),
                    ),
                    "s_lshl_b32" | "s_lshl_b64" => op2("<<", s(0, kk), s(1, 0)),
                    "s_lshr_b32" | "s_lshr_b64" => op2(">>", s(0, kk), s(1, 0)),
                    "s_and_b32" | "s_and_b64" => op2("&", s(0, kk), s(1, kk)),
                    "s_or_b32" | "s_or_b64" => op2("|", s(0, kk), s(1, kk)),
                    "s_xor_b32" => op2("^", s(0, 0), s(1, 0)),
                    "s_lshl1_add_u32" => add(op2("<<", s(0, 0), Expr::Const(1)), s(1, 0)),
                    "s_lshl2_add_u32" => add(op2("<<", s(0, 0), Expr::Const(2)), s(1, 0)),
                    "s_lshl3_add_u32" => add(op2("<<", s(0, 0), Expr::Const(3)), s(1, 0)),
                    "s_lshl4_add_u32" => add(op2("<<", s(0, 0), Expr::Const(4)), s(1, 0)),
                    "s_cselect_b32" | "s_cselect_b64" => phi(s(0, kk), s(1, kk)),
                    "s_getpc_b64" => Expr::Sys("pc".into()),
                    "s_bfe_u32" | "s_bfe_i32" => Expr::Op("bfe", vec![s(0, 0), s(1, 0)]),
                    _ => Expr::Opaque(name),
                }
            }
            Fields::Valu(va) => {
                let s = |i: usize| match va.src.get(i) {
                    Some(op) => self.operand(inst, op, 0, depth),
                    None => Expr::Opaque("src"),
                };
                match name {
                    "v_mov_b32" | "v_readfirstlane_b32" | "v_readlane_b32" | "v_mov_b32_sdwa" => {
                        s(0)
                    }
                    "v_add_nc_u32" | "v_add_co_u32" | "v_add_co_ci_u32" | "v_add_u32"
                    | "v_add3_u32" => {
                        let mut e = add(s(0), s(1));
                        if name == "v_add3_u32" {
                            e = add(e, s(2));
                        }
                        e
                    }
                    "v_sub_nc_u32" | "v_sub_co_u32" | "v_sub_co_ci_u32" => op2("-", s(0), s(1)),
                    "v_subrev_nc_u32" | "v_subrev_co_u32" => op2("-", s(1), s(0)),
                    "v_lshlrev_b32" | "v_lshlrev_b64" => op2("<<", s(1), s(0)),
                    "v_lshrrev_b32" | "v_lshrrev_b64" => op2(">>", s(1), s(0)),
                    "v_lshl_add_u32" => add(op2("<<", s(0), s(1)), s(2)),
                    "v_add_lshl_u32" => op2("<<", add(s(0), s(1)), s(2)),
                    "v_lshl_or_b32" => op2("|", op2("<<", s(0), s(1)), s(2)),
                    "v_and_b32" => op2("&", s(0), s(1)),
                    "v_or_b32" => op2("|", s(0), s(1)),
                    "v_xor_b32" => op2("^", s(0), s(1)),
                    "v_and_or_b32" => op2("|", op2("&", s(0), s(1)), s(2)),
                    "v_or3_b32" => op2("|", op2("|", s(0), s(1)), s(2)),
                    "v_mul_lo_u32" | "v_mul_u32_u24" | "v_mul_i32_i24" => op2("*", s(0), s(1)),
                    "v_mad_u32_u24" | "v_mad_i32_i24" => add(op2("*", s(0), s(1)), s(2)),
                    "v_mad_u64_u32" if k == 0 => add(op2("*", s(0), s(1)), s(2)),
                    "v_cndmask_b32" => phi(s(1), s(0)),
                    "v_bfe_u32" | "v_bfe_i32" => Expr::Op("bfe", vec![s(0), s(1), s(2)]),
                    "v_mbcnt_lo_u32_b32" | "v_mbcnt_hi_u32_b32" => Expr::Sys("lane".into()),
                    _ => Expr::Opaque(name),
                }
            }
            Fields::Ds { .. } if name.starts_with("ds_read") || name.starts_with("ds_load") => {
                Expr::Opaque("lds")
            }
            _ => Expr::Opaque(name),
        }
        .simplified()
    }

    fn address(&self, a: &Address, depth: u32) -> Expr {
        let base = match a.param {
            resource::CODE => Expr::Sys("code".into()),
            resource::MEMORY => Expr::Opaque("raw"),
            l => self.param_expr(l, 0),
        };
        let mut e = add(base, Expr::Const(a.offset));
        if let Some(d) = a.dynamic {
            e = add(e, self.value(d, depth.saturating_sub(1)));
        }
        e.simplified()
    }

    /// The low dword of a global access's address (plus its offset), and the high dword.
    fn flat_address(
        &self,
        inst: &Inst,
        addr: Option<&Operand>,
        saddr: Option<&Operand>,
        offset: i16,
        depth: u32,
    ) -> Expr {
        self.flat_words(inst, addr, saddr, offset, depth).0
    }

    fn flat_words(
        &self,
        inst: &Inst,
        addr: Option<&Operand>,
        saddr: Option<&Operand>,
        offset: i16,
        depth: u32,
    ) -> (Expr, Expr) {
        let off = Expr::Const(offset as i32 as u32);
        match (saddr, addr) {
            (Some(s @ Operand::Scalar { code, .. }), Some(v)) if *code != NULL => {
                let lo = add(
                    add(
                        self.operand(inst, s, 0, depth),
                        self.operand(inst, v, 0, depth),
                    ),
                    off,
                );
                (
                    lo.simplified(),
                    self.operand(inst, s, 1, depth).simplified(),
                )
            }
            (_, Some(v)) => (
                add(self.operand(inst, v, 0, depth), off).simplified(),
                self.operand(inst, v, 1, depth).simplified(),
            ),
            _ => (Expr::Opaque("addr"), Expr::Opaque("addr")),
        }
    }

    /// A buffer access's byte offset: soffset + offset + VGPR offset, plus
    /// the index (times the descriptor's stride) when indexed.
    fn buffer_offset(&self, inst: &Inst, depth: u32) -> Expr {
        let Fields::Buffer {
            addr,
            soffset,
            offset,
            offen,
            idxen,
            ..
        } = &inst.fields
        else {
            return Expr::Opaque("buffer");
        };
        let mut e = add(
            self.operand(inst, soffset, 0, depth),
            Expr::Const(u32::from(*offset)),
        );
        match (*idxen, *offen) {
            (true, true) => {
                e = add(e, Expr::Op("idx", vec![self.operand(inst, addr, 0, depth)]));
                e = add(e, self.operand(inst, addr, 1, depth));
            }
            (true, false) => e = add(e, Expr::Op("idx", vec![self.operand(inst, addr, 0, depth)])),
            (false, true) => e = add(e, self.operand(inst, addr, 0, depth)),
            _ => {}
        }
        e.simplified()
    }

    /// The target of the resource descriptor an access at `site` reads.
    fn descriptor_target(&self, site: (usize, usize), depth: u32) -> Option<Target> {
        let d = self
            .res
            .descriptors
            .iter()
            .find(|d| d.site == site && d.role == resource::Role::Resource)?;
        let leaves = d.source.leaves();
        let mut targets: Vec<Target> = Vec::new();
        for leaf in leaves {
            let t = self.source_target(leaf, depth);
            if !targets.contains(&t) {
                targets.push(t);
            }
        }
        match targets.len() {
            1 => targets.pop(),
            0 => None,
            _ => Some(Target::Other(format!(
                "one of {}",
                targets
                    .iter()
                    .map(|t| t.key())
                    .collect::<Vec<_>>()
                    .join(", ")
            ))),
        }
    }

    fn source_target(&self, s: &Source, depth: u32) -> Target {
        match s {
            Source::Loaded { load, first } | Source::Fetched { load, first } => {
                let Some(a) = self.scalar.get(load) else {
                    return Target::Other("a descriptor loaded from an untraced address".into());
                };
                match a.param {
                    resource::MEMORY => Target::Other(format!(
                        "descriptor loaded from memory {}",
                        self.address(a, depth.saturating_sub(1))
                    )),
                    resource::CODE => Target::Other("descriptor in the code".into()),
                    l => {
                        let rp = self.native.layout[l];
                        match rp.root {
                            RootType::Table => {
                                let dword = a.offset / 4 + u32::from(*first);
                                let used = self.used_range(&rp, dword);
                                Target::Table {
                                    slot: rp.slot,
                                    dword,
                                    indexed: a.dynamic.is_some(),
                                    kind: used.map(|u| u.kind),
                                    register: used.map(|u| {
                                        let per = (u.stride.max(u32::from(u.dwords)) / 4).max(1);
                                        u.lower_bound + (dword - u.table_offset_dwords) / per.max(1)
                                    }),
                                    range_dword: used.map(|u| u.table_offset_dwords),
                                }
                            }
                            RootType::ResourceHeap | RootType::SamplerHeap => Target::Heap {
                                index: add(
                                    Expr::Const(a.offset + u32::from(*first) * 4),
                                    a.dynamic.map_or(Expr::Const(0), |v| self.value(v, depth.saturating_sub(1))),
                                )
                                .simplified(),
                            },
                            _ => Target::Other(format!(
                                "descriptor loaded from root {} {}",
                                rp.slot,
                                self.address(a, depth.saturating_sub(1))
                            )),
                        }
                    }
                }
            }
            Source::Built { address, .. } => match address.param {
                resource::MEMORY | resource::CODE => {
                    Target::Other("descriptor built from numbers".into())
                }
                l => {
                    let rp = self.native.layout[l];
                    match rp.root {
                        RootType::Descriptor => self.view(&rp),
                        _ => Target::Memory {
                            lo: self.address(address, depth.saturating_sub(1)),
                            hi: self.param_expr(l, 1),
                        },
                    }
                }
            },
            Source::Constant(_) => Target::Other("a constant descriptor".into()),
            _ => Target::Other("descriptor chosen per lane".into()),
        }
    }

    fn view(&self, rp: &RootParam) -> Target {
        let used = self
            .native
            .used
            .iter()
            .find(|u| u.user_data == rp.user_data);
        Target::View {
            slot: rp.slot,
            kind: used.map(|u| u.kind),
            register: used.map(|u| u.lower_bound),
        }
    }

    fn used_range(&self, rp: &RootParam, dword: u32) -> Option<UsedResource> {
        self.native
            .used
            .iter()
            .filter(|u| {
                u.root == RootType::Table
                    && u.user_data == rp.user_data
                    && u.table_offset_dwords <= dword
            })
            .max_by_key(|u| u.table_offset_dwords)
            .copied()
    }

    fn access(&self, inst: &Inst, site: (usize, usize), out: &mut Vec<Access>) {
        let name = inst.name();
        let at = inst.machine.offset;
        let dir = if name.contains("atomic") || name.contains("_cmpswap") {
            Dir::Atomic
        } else if name.contains("store") || name.contains("write") {
            Dir::Write
        } else {
            Dir::Read
        };
        let bytes = bytes_of(name);
        let push = |out: &mut Vec<Access>, target: Target, offset: Expr, dir: Dir| {
            out.push(Access {
                at,
                op: name,
                dir,
                target,
                offset,
                bytes,
            });
        };
        match &inst.fields {
            Fields::Buffer { lds, .. } if !name.ends_with("_inv") && !name.is_empty() => {
                let t = self
                    .descriptor_target(site, DEPTH)
                    .unwrap_or_else(|| Target::Other("untraced buffer descriptor".into()));
                let off = self.buffer_offset(inst, DEPTH);
                push(out, t, off, dir);
                if *lds {
                    push(out, Target::Lds, Expr::Sys("m0".into()), Dir::Write);
                }
            }
            Fields::Image { .. } if name.starts_with("image_") => {
                if name.starts_with("image_get_") {
                    return;
                }
                let t = self.descriptor_target(site, DEPTH).unwrap_or_else(|| {
                    match self.res.bvh.iter().find(|b| b.0 == site) {
                        Some(_) => Target::Other("ray-tracing structure in title memory".into()),
                        None => Target::Other("untraced image descriptor".into()),
                    }
                });
                push(out, t, Expr::Sys("texel".into()), dir);
            }
            Fields::Smem {
                base,
                offset,
                soffset,
                ..
            } => {
                if name.starts_with("s_buffer_") {
                    let t = self
                        .descriptor_target(site, DEPTH)
                        .unwrap_or_else(|| Target::Other("untraced buffer descriptor".into()));
                    let off = add(
                        self.operand(inst, soffset, 0, DEPTH),
                        Expr::Const(*offset as u32),
                    )
                    .simplified();
                    push(out, t, off, dir);
                } else if name.starts_with("s_load_")
                    || name.starts_with("s_store_")
                    || name.starts_with("s_atomic")
                {
                    match self.scalar.get(&site) {
                        Some(a) => match a.param {
                            resource::CODE => push(out, Target::Code, Expr::Const(a.offset), dir),
                            resource::MEMORY => {
                                let lo = add(
                                    add(
                                        self.operand(inst, base, 0, DEPTH),
                                        self.operand(inst, soffset, 0, DEPTH),
                                    ),
                                    Expr::Const(*offset as u32),
                                )
                                .simplified();
                                let hi = self.operand(inst, base, 1, DEPTH).simplified();
                                push(out, Target::Memory { lo, hi }, Expr::Const(0), dir);
                            }
                            l => {
                                let rp = self.native.layout[l];
                                let off = match a.dynamic {
                                    Some(d) => add(Expr::Const(a.offset), self.value(d, DEPTH))
                                        .simplified(),
                                    None => Expr::Const(a.offset),
                                };
                                match rp.root {
                                    // Descriptor words: what the accesses through them name.
                                    RootType::Table
                                    | RootType::ResourceHeap
                                    | RootType::SamplerHeap => {}
                                    RootType::Descriptor => push(out, self.view(&rp), off, dir),
                                    _ => push(
                                        out,
                                        Target::Memory {
                                            lo: self.param_expr(l, 0),
                                            hi: self.param_expr(l, 1),
                                        },
                                        off,
                                        dir,
                                    ),
                                }
                            }
                        },
                        None => push(
                            out,
                            Target::Other("untraced scalar address".into()),
                            Expr::Const(0),
                            dir,
                        ),
                    }
                }
            }
            Fields::Flat {
                addr,
                saddr,
                offset,
                ..
            } => {
                if name.starts_with("scratch_") {
                    push(
                        out,
                        Target::Scratch,
                        Expr::Const(*offset as i32 as u32),
                        dir,
                    );
                    return;
                }
                if !name.starts_with("global_") {
                    let (lo, hi) =
                        self.flat_words(inst, addr.as_ref(), saddr.as_ref(), *offset, DEPTH);
                    push(
                        out,
                        Target::Memory { lo, hi },
                        Expr::Sys("flat".into()),
                        dir,
                    );
                    return;
                }
                let traced = self.scalar.get(&site);
                match traced.map(|a| (a, a.param)) {
                    Some((a, l)) if l != resource::MEMORY && l != resource::CODE => {
                        let rp = self.native.layout[l];
                        let off = match a.dynamic {
                            Some(d) => {
                                add(Expr::Const(a.offset), self.value(d, DEPTH)).simplified()
                            }
                            None => Expr::Const(a.offset),
                        };
                        let t = match rp.root {
                            RootType::Descriptor => self.view(&rp),
                            _ => Target::Memory {
                                lo: self.param_expr(l, 0),
                                hi: self.param_expr(l, 1),
                            },
                        };
                        push(out, t, off, dir);
                    }
                    _ => {
                        let (lo, hi) =
                            self.flat_words(inst, addr.as_ref(), saddr.as_ref(), *offset, DEPTH);
                        push(out, Target::Memory { lo, hi }, Expr::Const(0), dir);
                    }
                }
            }
            Fields::Ds {
                addr,
                offset0,
                offset1,
                gds,
                ..
            } => {
                // Lane exchanges, not memory.
                if matches!(
                    name,
                    "ds_swizzle_b32" | "ds_permute_b32" | "ds_bpermute_b32" | "ds_nop"
                ) {
                    return;
                }
                let t = if *gds || name.starts_with("ds_gws") || name.starts_with("ds_ordered") {
                    Target::Gds
                } else {
                    Target::Lds
                };
                let dir = if name.starts_with("ds_append") || name.starts_with("ds_consume") {
                    Dir::Atomic
                } else if name.starts_with("ds_read") || name.starts_with("ds_load") {
                    Dir::Read
                } else if name.starts_with("ds_write") || name.starts_with("ds_store") {
                    Dir::Write
                } else {
                    Dir::Atomic
                };
                let base = match addr {
                    Some(a) => self.operand(inst, a, 0, DEPTH),
                    None => Expr::Sys("m0".into()),
                };
                let two =
                    name.contains("2st64") || name.contains("read2") || name.contains("write2");
                let off = if two {
                    let scale = if name.contains("st64") { 64 } else { 1 } * bytes.max(4);
                    Expr::Phi(vec![
                        add(base.clone(), Expr::Const(u32::from(*offset0) * scale)).simplified(),
                        add(base, Expr::Const(u32::from(*offset1) * scale)).simplified(),
                    ])
                } else {
                    add(
                        base,
                        Expr::Const(u32::from(*offset1) << 8 | u32::from(*offset0)),
                    )
                    .simplified()
                };
                out.push(Access {
                    at,
                    op: name,
                    dir,
                    target: t,
                    offset: off,
                    bytes,
                });
            }
            _ => {}
        }
    }
}

fn add(a: Expr, b: Expr) -> Expr {
    op2("+", a, b)
}

fn op2(op: &'static str, a: Expr, b: Expr) -> Expr {
    Expr::Op(op, vec![a, b])
}

fn phi(a: Expr, b: Expr) -> Expr {
    if a == b { a } else { Expr::Phi(vec![a, b]) }
}

impl Expr {
    /// Sums flattened, constants folded, zero terms dropped; cut to a size.
    fn simplified(self) -> Expr {
        let e = match self {
            Expr::Op("+", a) => {
                let mut terms = Vec::new();
                let mut c = 0u32;
                for e in a.into_iter().map(Expr::simplified) {
                    match e {
                        Expr::Const(v) => c = c.wrapping_add(v),
                        Expr::Op("+", inner) => {
                            for t in inner {
                                match t {
                                    Expr::Const(v) => c = c.wrapping_add(v),
                                    t => terms.push(t),
                                }
                            }
                        }
                        t => terms.push(t),
                    }
                }
                if c != 0 || terms.is_empty() {
                    terms.push(Expr::Const(c));
                }
                if terms.len() == 1 {
                    terms.pop().unwrap()
                } else {
                    Expr::Op("+", terms)
                }
            }
            Expr::Op(op, a) => {
                let a: Vec<Expr> = a.into_iter().map(Expr::simplified).collect();
                match (op, a.first(), a.get(1)) {
                    ("<<" | ">>" | "|" | "-" | "^", Some(x), Some(Expr::Const(0))) => x.clone(),
                    ("*", Some(x), Some(Expr::Const(1))) => x.clone(),
                    ("*", Some(Expr::Const(1)), Some(x)) => x.clone(),
                    ("*" | "&", Some(Expr::Const(0)), _) | ("*" | "&", _, Some(Expr::Const(0))) => {
                        Expr::Const(0)
                    }
                    _ => {
                        let all: Option<Vec<u32>> = a
                            .iter()
                            .map(|e| {
                                if let Expr::Const(c) = e {
                                    Some(*c)
                                } else {
                                    None
                                }
                            })
                            .collect();
                        let folded = all.and_then(|_| Expr::Op(op, a.clone()).eval(&[]));
                        match folded {
                            Some(c) => Expr::Const(c),
                            None => Expr::Op(op, a),
                        }
                    }
                }
            }
            e => e,
        };
        if e.size() > 64 {
            Expr::Opaque("large")
        } else {
            e
        }
    }
}

/// Bytes per lane an access moves, from its name.
fn bytes_of(name: &str) -> u32 {
    let n = name;
    let x = |s: &str| n.contains(s);
    if x("dwordx4") || x("b128") || x("xyzw") {
        16
    } else if x("dwordx3") || x("b96") || x("xyz") {
        12
    } else if x("dwordx2") || x("b64") || x("x2") || x("_xy") {
        8
    } else if x("dwordx16") {
        64
    } else if x("dwordx8") {
        32
    } else if x("ubyte") || x("sbyte") || x("byte") || x("_u8") || x("_i8") || x("_b8") {
        1
    } else if x("short") || x("_u16") || x("_i16") || x("_b16") || x("d16") {
        2
    } else {
        4
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums_fold() {
        let e = add(
            add(Expr::Const(4), Expr::Sys("tid.x".into())),
            Expr::Const(8),
        )
        .simplified();
        assert_eq!(e.to_string(), "(tid.x + 0xc)");
        let p = Expr::Param {
            root: RootType::Constants,
            slot: 0,
            dword: 2,
            ud: 6,
        };
        let e = add(p, Expr::Const(0x10)).simplified();
        assert_eq!(e.eval(&[0, 0, 0, 0, 0, 0, 0x100]), Some(0x110));
        let e = add(e, Expr::Sys("tid.x".into())).simplified();
        assert_eq!(e.base(&[0, 0, 0, 0, 0, 0, 0x100]), (Some(0x110), true));
    }
}
