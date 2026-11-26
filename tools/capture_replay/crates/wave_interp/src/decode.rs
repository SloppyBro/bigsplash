//! GFX10/GFX10.3 machine-code decoder and LLVM-style disassembler.
//!
//! Encoding layouts follow LLVM `lib/Target/AMDGPU/*Instructions.td` (`*_Real_gfx10` /
//! `*e_gfx10` classes: SOP*, VOP*, SMEM, DS, MUBUF, MTBUF, FLAT, MIMG) and the RDNA2 ISA
//! reference guide published on GPUOpen ("Microcode Formats" chapter). Opcode numbers come
//! from Mesa `src/amd/compiler/aco_opcodes.py` (see `opcodes.rs`). Operand-code meanings
//! (inline constants 128..208 and 240..248, DPP/SDWA markers, literal 255) follow LLVM
//! `SIDefines.h` / `AMDGPUOperandSyntax.rst`.

use crate::opcodes;
use crate::sig::{self, Ty};
use std::fmt::Write as _;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Fmt {
    Sop1,
    Sop2,
    Sopk,
    Sopp,
    Sopc,
    Smem,
    Vop1,
    Vop2,
    Vopc,
    Vop3,
    Vop3p,
    Ds,
    Mubuf,
    Mtbuf,
    Flat,
    Mimg,
    Exp,
    Vintrp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ext {
    None,
    /// DPP16 control word (operand code 250).
    Dpp16 { ctrl: u16, fi: bool, bound_ctrl: bool, neg: [bool; 2], abs: [bool; 2], bank_mask: u8, row_mask: u8 },
    /// DPP8 (operand code 233, or 234 with fetch-inactive).
    Dpp8 { sel: [u8; 8], fi: bool },
    /// SDWA (operand code 249).
    Sdwa {
        dst_sel: u8,
        dst_unused: u8,
        src_sel: [u8; 2],
        sext: [bool; 2],
        neg: [bool; 2],
        abs: [bool; 2],
        /// Source is an SGPR/constant instead of a VGPR.
        sgpr: [bool; 2],
        /// VOPC SDWA: explicit scalar destination (None = VCC).
        sdst: Option<u16>,
    },
}

/// A decoded instruction. Operand fields use the 9-bit source-operand code space
/// (0..255 scalar/constant, 256+n = VGPR n) unless stated otherwise.
#[derive(Clone, Debug, PartialEq)]
pub struct Inst {
    pub pc: u32,
    pub words: Vec<u32>,
    pub fmt: Fmt,
    /// Opcode in the format's own table; for VALU formats the VOP3-normalised opcode
    /// (VOPC: op, VOP2: 0x100+op, VOP1: 0x180+op).
    pub op: u16,
    pub name: &'static str,
    /// Destination: SGPR code for SALU/SMEM/VOPC-e64, VGPR index (0..255) for VALU/DS/MUBUF/FLAT.
    pub dst: u16,
    /// Up to three source operands.
    pub src: [u16; 3],
    pub nsrc: usize,
    pub literal: Option<u32>,
    pub simm16: u16,
    // VOP3/VOP3P modifiers
    pub abs: u8,
    pub neg: u8,
    pub neg_hi: u8,
    pub opsel: u8,
    pub opsel_hi: u8,
    pub clamp: bool,
    pub omod: u8,
    /// VOP3b scalar destination (carry-out / VCC-like); 0xFFFF if absent.
    pub sdst: u16,
    pub ext: Ext,
    // memory fields
    pub offset: i32,
    pub offset1: u32,
    pub glc: bool,
    pub slc: bool,
    pub dlc: bool,
    pub offen: bool,
    pub idxen: bool,
    pub lds: bool,
    pub gds: bool,
    pub tfe: bool,
    /// FLAT segment: 0 flat, 1 scratch, 2 global.
    pub seg: u8,
    pub vaddr: u16,
    pub vdata: u16,
    pub data1: u16,
    /// MUBUF SRSRC SGPR (base register) / SMEM SBASE (base register).
    pub srsrc: u16,
    /// MUBUF/SMEM SOFFSET code, FLAT SADDR code (0x7d = off / null).
    pub soffset: u16,
}

pub const NULL: u16 = 125;
pub const VCC: u16 = 106;
pub const EXEC: u16 = 126;
pub const M0: u16 = 124;
pub const LIT: u16 = 255;
pub const NO_SDST: u16 = 0xFFFF;

#[derive(Clone, Debug, PartialEq)]
pub struct DecodeError {
    pub pc: u32,
    pub word: u32,
    pub reason: String,
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "decode error at pc 0x{:x} (word 0x{:08x}): {}", self.pc, self.word, self.reason)
    }
}

pub fn lookup(table: &'static [(u16, &'static str)], op: u16) -> Option<&'static str> {
    table.iter().find(|(o, _)| *o == op).map(|(_, n)| *n)
}

pub fn valu_name(op3: u16) -> Option<&'static str> {
    match op3 {
        0..=0xFF => lookup(opcodes::VOPC, op3),
        0x100..=0x13F => lookup(opcodes::VOP2, op3 - 0x100),
        0x180..=0x1FF => lookup(opcodes::VOP1, op3 - 0x180),
        _ => lookup(opcodes::VOP3, op3),
    }
}

fn blank(pc: u32, fmt: Fmt) -> Inst {
    Inst {
        pc,
        words: Vec::new(),
        fmt,
        op: 0,
        name: "",
        dst: 0,
        src: [0; 3],
        nsrc: 0,
        literal: None,
        simm16: 0,
        abs: 0,
        neg: 0,
        neg_hi: 0,
        opsel: 0,
        opsel_hi: 0,
        clamp: false,
        omod: 0,
        sdst: NO_SDST,
        ext: Ext::None,
        offset: 0,
        offset1: 0,
        glc: false,
        slc: false,
        dlc: false,
        offen: false,
        idxen: false,
        lds: false,
        gds: false,
        tfe: false,
        seg: 0,
        vaddr: 0,
        vdata: 0,
        data1: 0,
        srsrc: 0,
        soffset: NULL,
    }
}

fn bits(w: u32, lo: u32, n: u32) -> u32 {
    (w >> lo) & ((1u32 << n) - 1)
}

fn sext(v: u32, n: u32) -> i32 {
    ((v << (32 - n)) as i32) >> (32 - n)
}

/// Decode the instruction starting at `words[0]`, located at byte address `pc`.
pub fn decode(words: &[u32], pc: u32) -> Result<Inst, DecodeError> {
    let err = |reason: &str| DecodeError { pc, word: words.first().copied().unwrap_or(0), reason: reason.into() };
    let w = *words.first().ok_or_else(|| err("end of code"))?;
    let need = |n: usize| -> Result<(), DecodeError> {
        if words.len() < n { Err(err("truncated instruction")) } else { Ok(()) }
    };
    let mut i;
    let mut size = 1usize;
    let top9 = w >> 23;
    let top6 = w >> 26;
    let top7 = w >> 25;
    if top9 == 0x17D {
        i = blank(pc, Fmt::Sop1);
        i.op = bits(w, 8, 8) as u16;
        i.name = lookup(opcodes::SOP1, i.op).ok_or_else(|| err("unknown SOP1 opcode"))?;
        i.dst = bits(w, 16, 7) as u16;
        i.src[0] = bits(w, 0, 8) as u16;
        i.nsrc = 1;
    } else if top9 == 0x17E {
        i = blank(pc, Fmt::Sopc);
        i.op = bits(w, 16, 7) as u16;
        i.name = lookup(opcodes::SOPC, i.op).ok_or_else(|| err("unknown SOPC opcode"))?;
        i.src[0] = bits(w, 0, 8) as u16;
        i.src[1] = bits(w, 8, 8) as u16;
        i.nsrc = 2;
    } else if top9 == 0x17F {
        i = blank(pc, Fmt::Sopp);
        i.op = bits(w, 16, 7) as u16;
        i.name = lookup(opcodes::SOPP, i.op).ok_or_else(|| err("unknown SOPP opcode"))?;
        i.simm16 = w as u16;
    } else if w >> 28 == 0xB {
        i = blank(pc, Fmt::Sopk);
        i.op = bits(w, 23, 5) as u16;
        i.name = lookup(opcodes::SOPK, i.op).ok_or_else(|| err("unknown SOPK opcode"))?;
        i.dst = bits(w, 16, 7) as u16;
        i.simm16 = w as u16;
        if i.name == "s_setreg_imm32_b32" {
            need(2)?;
            i.literal = Some(words[1]);
            size = 2;
        }
    } else if w >> 30 == 2 {
        i = blank(pc, Fmt::Sop2);
        i.op = bits(w, 23, 7) as u16;
        i.name = lookup(opcodes::SOP2, i.op).ok_or_else(|| err("unknown SOP2 opcode"))?;
        i.dst = bits(w, 16, 7) as u16;
        i.src[0] = bits(w, 0, 8) as u16;
        i.src[1] = bits(w, 8, 8) as u16;
        i.nsrc = 2;
    } else if top6 == 0x3D {
        need(2)?;
        size = 2;
        let w1 = words[1];
        i = blank(pc, Fmt::Smem);
        i.op = bits(w, 18, 8) as u16;
        i.name = lookup(opcodes::SMEM, i.op).ok_or_else(|| err("unknown SMEM opcode"))?;
        i.srsrc = (bits(w, 0, 6) * 2) as u16;
        i.dst = bits(w, 6, 7) as u16;
        i.dlc = bits(w, 14, 1) != 0;
        i.glc = bits(w, 16, 1) != 0;
        i.offset = sext(bits(w1, 0, 21), 21);
        i.soffset = bits(w1, 25, 7) as u16;
    } else if top6 == 0x35 {
        need(2)?;
        size = 2;
        let w1 = words[1];
        i = blank(pc, Fmt::Vop3);
        i.op = bits(w, 16, 10) as u16;
        i.name = valu_name(i.op).ok_or_else(|| err("unknown VOP3 opcode"))?;
        i.dst = bits(w, 0, 8) as u16;
        if sig::is_vop3b(i.name) {
            i.sdst = bits(w, 8, 7) as u16;
        } else {
            i.abs = bits(w, 8, 3) as u8;
            i.opsel = bits(w, 11, 4) as u8;
        }
        i.clamp = bits(w, 15, 1) != 0;
        i.src = [bits(w1, 0, 9) as u16, bits(w1, 9, 9) as u16, bits(w1, 18, 9) as u16];
        i.omod = bits(w1, 27, 2) as u8;
        i.neg = bits(w1, 29, 3) as u8;
        i.nsrc = vop3_nsrc(i.op, i.name);
        if i.src[..i.nsrc].contains(&LIT) {
            need(3)?;
            i.literal = Some(words[2]);
            size = 3;
        }
    } else if top6 == 0x33 {
        need(2)?;
        size = 2;
        let w1 = words[1];
        i = blank(pc, Fmt::Vop3p);
        i.op = bits(w, 16, 7) as u16;
        i.name = lookup(opcodes::VOP3P, i.op).ok_or_else(|| err("unknown VOP3P opcode"))?;
        i.dst = bits(w, 0, 8) as u16;
        i.neg_hi = bits(w, 8, 3) as u8;
        i.opsel = bits(w, 11, 3) as u8;
        i.opsel_hi = (bits(w1, 27, 2) | (bits(w, 14, 1) << 2)) as u8;
        i.clamp = bits(w, 15, 1) != 0;
        i.src = [bits(w1, 0, 9) as u16, bits(w1, 9, 9) as u16, bits(w1, 18, 9) as u16];
        i.neg = bits(w1, 29, 3) as u8;
        i.nsrc = sig::vop3p_arity(i.name);
        if i.src[..i.nsrc].contains(&LIT) {
            need(3)?;
            i.literal = Some(words[2]);
            size = 3;
        }
    } else if top6 == 0x36 {
        need(2)?;
        size = 2;
        let w1 = words[1];
        i = blank(pc, Fmt::Ds);
        i.op = bits(w, 18, 8) as u16;
        i.name = lookup(opcodes::DS, i.op).ok_or_else(|| err("unknown DS opcode"))?;
        i.offset = bits(w, 0, 8) as i32;
        i.offset1 = bits(w, 8, 8);
        i.gds = bits(w, 17, 1) != 0;
        i.vaddr = bits(w1, 0, 8) as u16;
        i.vdata = bits(w1, 8, 8) as u16;
        i.data1 = bits(w1, 16, 8) as u16;
        i.dst = bits(w1, 24, 8) as u16;
    } else if top6 == 0x38 || top6 == 0x3A {
        need(2)?;
        size = 2;
        let w1 = words[1];
        let mtbuf = top6 == 0x3A;
        i = blank(pc, if mtbuf { Fmt::Mtbuf } else { Fmt::Mubuf });
        i.offset = bits(w, 0, 12) as i32;
        i.offen = bits(w, 12, 1) != 0;
        i.idxen = bits(w, 13, 1) != 0;
        i.glc = bits(w, 14, 1) != 0;
        i.dlc = bits(w, 15, 1) != 0;
        if mtbuf {
            i.op = (bits(w, 16, 3) | (bits(w1, 21, 1) << 3)) as u16;
            i.name = lookup(opcodes::MTBUF, i.op).ok_or_else(|| err("unknown MTBUF opcode"))?;
            i.offset1 = bits(w, 19, 7); // format
        } else {
            i.lds = bits(w, 16, 1) != 0;
            i.op = (bits(w, 18, 7) | (bits(w, 25, 1) << 7)) as u16;
            i.name = lookup(opcodes::MUBUF, i.op).ok_or_else(|| err("unknown MUBUF opcode"))?;
        }
        i.vaddr = bits(w1, 0, 8) as u16;
        i.vdata = bits(w1, 8, 8) as u16;
        i.srsrc = (bits(w1, 16, 5) * 4) as u16;
        i.slc = bits(w1, 22, 1) != 0;
        i.tfe = bits(w1, 23, 1) != 0;
        i.soffset = bits(w1, 24, 8) as u16;
    } else if top6 == 0x37 {
        need(2)?;
        size = 2;
        let w1 = words[1];
        i = blank(pc, Fmt::Flat);
        i.dlc = bits(w, 12, 1) != 0;
        i.lds = bits(w, 13, 1) != 0;
        i.seg = bits(w, 14, 2) as u8;
        i.glc = bits(w, 16, 1) != 0;
        i.slc = bits(w, 17, 1) != 0;
        i.op = bits(w, 18, 7) as u16;
        let table = match i.seg {
            0 => opcodes::FLAT,
            1 => opcodes::SCRATCH,
            2 => opcodes::GLOBAL,
            _ => return Err(err("reserved FLAT segment")),
        };
        // GFX10: flat offsets are 12-bit unsigned (bit 11 ignored by LLVM); global/scratch signed.
        i.offset = if i.seg == 0 { bits(w, 0, 11) as i32 } else { sext(bits(w, 0, 12), 12) };
        i.name = lookup(table, i.op).ok_or_else(|| err("unknown FLAT/GLOBAL/SCRATCH opcode"))?;
        i.vaddr = bits(w1, 0, 8) as u16;
        i.vdata = bits(w1, 8, 8) as u16;
        i.soffset = bits(w1, 16, 7) as u16;
        i.dst = bits(w1, 24, 8) as u16;
    } else if top6 == 0x3C {
        need(2)?;
        let nsa = bits(w, 1, 2) as usize;
        size = 2 + nsa;
        need(size)?;
        i = blank(pc, Fmt::Mimg);
        i.op = (bits(w, 18, 7) | (bits(w, 0, 1) << 7)) as u16;
        i.name = lookup(opcodes::MIMG, i.op).ok_or_else(|| err("unknown MIMG opcode"))?;
    } else if top6 == 0x3E {
        need(2)?;
        size = 2;
        i = blank(pc, Fmt::Exp);
        i.name = "exp";
    } else if top6 == 0x32 {
        i = blank(pc, Fmt::Vintrp);
        i.op = bits(w, 16, 2) as u16;
        i.name = lookup(opcodes::VINTRP, i.op).ok_or_else(|| err("unknown VINTRP opcode"))?;
    } else if top7 == 0x3F || top7 == 0x3E || w >> 31 == 0 {
        // VOP1 / VOPC / VOP2 (32-bit encodings, optionally followed by literal/DPP/SDWA)
        let src0 = bits(w, 0, 9) as u16;
        if top7 == 0x3F {
            i = blank(pc, Fmt::Vop1);
            let op = bits(w, 9, 8) as u16;
            i.op = 0x180 + op;
            i.name = lookup(opcodes::VOP1, op).ok_or_else(|| err("unknown VOP1 opcode"))?;
            i.dst = bits(w, 17, 8) as u16;
            i.src[0] = src0;
            i.nsrc = if matches!(i.name, "v_nop" | "v_pipeflush" | "v_clrexcp") { 0 } else { 1 };
        } else if top7 == 0x3E {
            i = blank(pc, Fmt::Vopc);
            i.op = bits(w, 17, 8) as u16;
            i.name = lookup(opcodes::VOPC, i.op).ok_or_else(|| err("unknown VOPC opcode"))?;
            i.dst = VCC;
            i.src = [src0, 256 + bits(w, 9, 8) as u16, 0];
            i.nsrc = 2;
        } else {
            i = blank(pc, Fmt::Vop2);
            let op = bits(w, 25, 6) as u16;
            i.op = 0x100 + op;
            i.name = lookup(opcodes::VOP2, op).ok_or_else(|| err("unknown VOP2 opcode"))?;
            i.dst = bits(w, 17, 8) as u16;
            i.src = [src0, 256 + bits(w, 9, 8) as u16, 0];
            i.nsrc = 2;
            if matches!(i.name, "v_add_co_ci_u32" | "v_sub_co_ci_u32" | "v_subrev_co_ci_u32" | "v_cndmask_b32") {
                i.src[2] = VCC;
                i.nsrc = 3;
            }
        }
        let has_k = matches!(i.name, "v_madmk_f32" | "v_madak_f32" | "v_fmamk_f32" | "v_fmaak_f32" | "v_fmamk_f16" | "v_fmaak_f16");
        if i.nsrc > 0 && (src0 == LIT || has_k) {
            if src0 == LIT && has_k {
                return Err(err("two literals"));
            }
            need(2)?;
            i.literal = Some(words[1]);
            size = 2;
        } else if i.nsrc > 0 && matches!(src0, 233 | 234 | 249 | 250) {
            need(2)?;
            let x = words[1];
            size = 2;
            match src0 {
                250 => {
                    i.src[0] = 256 + bits(x, 0, 8) as u16;
                    i.ext = Ext::Dpp16 {
                        ctrl: bits(x, 8, 9) as u16,
                        fi: bits(x, 18, 1) != 0,
                        bound_ctrl: bits(x, 19, 1) != 0,
                        neg: [bits(x, 20, 1) != 0, bits(x, 22, 1) != 0],
                        abs: [bits(x, 21, 1) != 0, bits(x, 23, 1) != 0],
                        bank_mask: bits(x, 24, 4) as u8,
                        row_mask: bits(x, 28, 4) as u8,
                    };
                }
                233 | 234 => {
                    i.src[0] = 256 + bits(x, 0, 8) as u16;
                    let mut sel = [0u8; 8];
                    for (k, s) in sel.iter_mut().enumerate() {
                        *s = bits(x, 8 + 3 * k as u32, 3) as u8;
                    }
                    i.ext = Ext::Dpp8 { sel, fi: src0 == 234 };
                }
                _ => {
                    let s0 = bits(x, 23, 1) != 0;
                    let s1 = bits(x, 31, 1) != 0;
                    i.src[0] = bits(x, 0, 8) as u16 + if s0 { 0 } else { 256 };
                    if i.fmt != Fmt::Vop1 && s1 {
                        i.src[1] -= 256;
                    }
                    let vopc = i.fmt == Fmt::Vopc;
                    let sdst = if vopc && bits(x, 15, 1) != 0 { Some(bits(x, 8, 7) as u16) } else { None };
                    if vopc {
                        if let Some(s) = sdst {
                            i.dst = s;
                        }
                    } else {
                        i.clamp = bits(x, 13, 1) != 0;
                        i.omod = bits(x, 14, 2) as u8;
                    }
                    i.ext = Ext::Sdwa {
                        dst_sel: if vopc { 6 } else { bits(x, 8, 3) as u8 },
                        dst_unused: if vopc { 0 } else { bits(x, 11, 2) as u8 },
                        src_sel: [bits(x, 16, 3) as u8, bits(x, 24, 3) as u8],
                        sext: [bits(x, 19, 1) != 0, bits(x, 27, 1) != 0],
                        neg: [bits(x, 20, 1) != 0, bits(x, 28, 1) != 0],
                        abs: [bits(x, 21, 1) != 0, bits(x, 29, 1) != 0],
                        sgpr: [s0, s1],
                        sdst,
                    };
                }
            }
        }
    } else {
        return Err(err("unknown encoding"));
    }
    if matches!(i.fmt, Fmt::Sop1 | Fmt::Sop2 | Fmt::Sopc) && i.src[..i.nsrc].contains(&LIT) {
        need(2)?;
        i.literal = Some(words[1]);
        size = 2;
    }
    i.words = words[..size].to_vec();
    Ok(i)
}

/// Explicit source count of a VALU instruction in VOP3 encoding.
fn vop3_nsrc(op: u16, name: &str) -> usize {
    match op {
        0..=0xFF => 2,
        0x100..=0x13F => match name {
            "v_cndmask_b32" | "v_add_co_ci_u32" | "v_sub_co_ci_u32" | "v_subrev_co_ci_u32" => 3,
            // v_fmac/v_mac read the destination as the addend; in VOP3 encoding src2 is unused.
            _ => 2,
        },
        0x180..=0x1FF => {
            if matches!(name, "v_nop" | "v_pipeflush" | "v_clrexcp") { 0 } else { 1 }
        }
        _ => sig::vop3_only_arity(name),
    }
}

impl Inst {
    pub fn size(&self) -> u32 {
        4 * self.words.len() as u32
    }
    pub fn is_valu(&self) -> bool {
        matches!(self.fmt, Fmt::Vop1 | Fmt::Vop2 | Fmt::Vopc | Fmt::Vop3 | Fmt::Vop3p)
    }
    /// Mnemonic with encoding suffix as LLVM prints it when a non-default encoding is used.
    pub fn full_name(&self) -> String {
        let mut s = self.name.to_string();
        match self.ext {
            Ext::Dpp16 { .. } | Ext::Dpp8 { .. } => s.push_str("_dpp"),
            Ext::Sdwa { .. } => s.push_str("_sdwa"),
            Ext::None => {
                if self.fmt == Fmt::Vop3 && self.op >= 0x100 - 0x100 && self.op < 0x200 && !(0x140..0x180).contains(&self.op) {
                    s.push_str("_e64");
                }
            }
        }
        s
    }
}

/// Render an operand code. `dwords` = register count, `ty` decides the inline float encoding.
pub fn operand(code: u16, dwords: u32, lit: Option<u32>) -> String {
    let range = |p: &str, base: u32| {
        if dwords <= 1 { format!("{p}{base}") } else { format!("{p}[{}:{}]", base, base + dwords - 1) }
    };
    match code {
        0..=105 => range("s", code as u32),
        106 => if dwords == 2 { "vcc".into() } else { "vcc_lo".into() },
        107 => "vcc_hi".into(),
        108..=123 => range("ttmp", code as u32 - 108),
        124 => "m0".into(),
        125 => "null".into(),
        126 => if dwords == 2 { "exec".into() } else { "exec_lo".into() },
        127 => "exec_hi".into(),
        128..=192 => format!("{}", code - 128),
        193..=208 => format!("{}", -((code - 192) as i32)),
        240 => "0.5".into(),
        241 => "-0.5".into(),
        242 => "1.0".into(),
        243 => "-1.0".into(),
        244 => "2.0".into(),
        245 => "-2.0".into(),
        246 => "4.0".into(),
        247 => "-4.0".into(),
        248 => "0.15915494".into(),
        251 => "vccz".into(),
        252 => "execz".into(),
        253 => "scc".into(),
        255 => format!("0x{:x}", lit.unwrap_or(0)),
        256..=511 => range("v", code as u32 - 256),
        _ => format!("?{code}"),
    }
}

fn mem_dwords(name: &str) -> u32 {
    for (suf, n) in [("x16", 16), ("x8", 8), ("x4", 4), ("x3", 3), ("x2", 2), ("b128", 4), ("b96", 3), ("b64", 2), ("_u64", 2), ("_i64", 2), ("_f64", 2)] {
        if name.contains(suf) {
            return n;
        }
    }
    1
}

/// Number of data dwords moved by a memory instruction.
pub fn data_dwords(name: &str) -> u32 {
    mem_dwords(name)
}

/// LLVM-like assembly text.
pub fn disasm(i: &Inst) -> String {
    let mut s = i.full_name();
    let lit = i.literal;
    let w = |t: Ty| if t.is_64() { 2 } else { 1 };
    match i.fmt {
        Fmt::Sop1 | Fmt::Sop2 | Fmt::Sopc => {
            let (d, a, b) = sig::salu_widths(i.name);
            let mut ops = Vec::new();
            if i.fmt != Fmt::Sopc && d > 0 && !matches!(i.name, "s_setpc_b64") {
                ops.push(operand(i.dst, d, lit));
            }
            if a > 0 && i.nsrc > 0 && !matches!(i.name, "s_getpc_b64") {
                ops.push(operand(i.src[0], a, lit));
            }
            if i.nsrc > 1 {
                ops.push(operand(i.src[1], b.max(1), lit));
            }
            if !ops.is_empty() {
                let _ = write!(s, " {}", ops.join(", "));
            }
        }
        Fmt::Sopk => {
            let _ = write!(s, " {}, 0x{:x}", operand(i.dst, 1, None), i.simm16);
        }
        Fmt::Sopp => match i.name {
            "s_endpgm" | "s_barrier" | "s_code_end" | "s_icache_inv" | "s_wakeup" => {}
            n if n.starts_with("s_branch") || n.starts_with("s_cbranch") => {
                let tgt = i.pc as i64 + 4 + 4 * (i.simm16 as i16 as i64);
                let _ = write!(s, " {} // 0x{:x}", i.simm16 as i16, tgt);
            }
            _ => {
                let _ = write!(s, " 0x{:x}", i.simm16);
            }
        },
        Fmt::Smem => {
            let n = mem_dwords(i.name);
            let _ = write!(s, " {}, {}, 0x{:x}", operand(i.dst, n, None), operand(i.srsrc, if i.name.contains("buffer") { 4 } else { 2 }, None), i.offset);
            if i.soffset != NULL {
                let _ = write!(s, ", {}", operand(i.soffset, 1, None));
            }
            if i.glc {
                s.push_str(" glc");
            }
            if i.dlc {
                s.push_str(" dlc");
            }
        }
        Fmt::Vop1 | Fmt::Vop2 | Fmt::Vopc | Fmt::Vop3 | Fmt::Vop3p => {
            let sg = sig::valu_sig(i.name);
            let mut ops = Vec::new();
            if i.name != "v_nop" {
                if i.fmt == Fmt::Vopc || (i.fmt == Fmt::Vop3 && i.op < 0x100) {
                    if !i.name.starts_with("v_cmpx") {
                        ops.push(operand(i.dst, 2, None));
                    }
                } else if matches!(i.name, "v_readlane_b32" | "v_readfirstlane_b32") {
                    ops.push(operand(i.dst, 1, None));
                } else {
                    ops.push(operand(256 + i.dst, w(sg.dst), None));
                }
                if i.sdst != NO_SDST {
                    ops.push(operand(i.sdst, 2, None));
                }
            }
            for k in 0..i.nsrc {
                let t = if k == 2 && sg.src[2] == Ty::Mask { Ty::Mask } else { sg.src[k] };
                let mut o = operand(i.src[k], w(t), lit);
                if i.neg & (1 << k) != 0 {
                    o = format!("-{o}");
                }
                if i.abs & (1 << k) != 0 {
                    o = format!("|{o}|");
                }
                ops.push(o);
            }
            if let Some(k) = lit {
                if matches!(i.name, "v_madmk_f32" | "v_fmamk_f32" | "v_fmamk_f16") {
                    ops.insert(2, format!("0x{k:x}"));
                } else if matches!(i.name, "v_madak_f32" | "v_fmaak_f32" | "v_fmaak_f16") {
                    ops.push(format!("0x{k:x}"));
                }
            }
            if i.fmt == Fmt::Vop2 && i.src[2] == VCC && i.nsrc == 3 {
                // e32 form with implicit VCC: LLVM prints it explicitly
            }
            let _ = write!(s, " {}", ops.join(", "));
            if i.fmt == Fmt::Vop3 && i.opsel != 0 {
                let _ = write!(s, " op_sel:[{},{},{},{}]", i.opsel & 1, (i.opsel >> 1) & 1, (i.opsel >> 2) & 1, (i.opsel >> 3) & 1);
            }
            if i.fmt == Fmt::Vop3p {
                let _ = write!(s, " op_sel:0x{:x} op_sel_hi:0x{:x}", i.opsel, i.opsel_hi);
                if i.neg_hi != 0 {
                    let _ = write!(s, " neg_hi:0x{:x}", i.neg_hi);
                }
            }
            if i.clamp {
                s.push_str(" clamp");
            }
            match i.omod {
                1 => s.push_str(" mul:2"),
                2 => s.push_str(" mul:4"),
                3 => s.push_str(" div:2"),
                _ => {}
            }
            match i.ext {
                Ext::Dpp16 { ctrl, fi, bound_ctrl, row_mask, bank_mask, .. } => {
                    let c = match ctrl {
                        0..=0xFF => format!("quad_perm:[{},{},{},{}]", ctrl & 3, (ctrl >> 2) & 3, (ctrl >> 4) & 3, (ctrl >> 6) & 3),
                        0x101..=0x10F => format!("row_shl:{}", ctrl & 15),
                        0x111..=0x11F => format!("row_shr:{}", ctrl & 15),
                        0x121..=0x12F => format!("row_ror:{}", ctrl & 15),
                        0x140 => "row_mirror".into(),
                        0x141 => "row_half_mirror".into(),
                        0x150..=0x15F => format!("row_share:{}", ctrl & 15),
                        0x160..=0x16F => format!("row_xmask:{}", ctrl & 15),
                        _ => format!("dpp_ctrl:0x{ctrl:x}"),
                    };
                    let _ = write!(s, " {c} row_mask:0x{row_mask:x} bank_mask:0x{bank_mask:x}");
                    if bound_ctrl {
                        s.push_str(" bound_ctrl:1");
                    }
                    if fi {
                        s.push_str(" fi:1");
                    }
                }
                Ext::Dpp8 { sel, fi } => {
                    let _ = write!(s, " dpp8:[{}]", sel.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","));
                    if fi {
                        s.push_str(" fi:1");
                    }
                }
                Ext::Sdwa { dst_sel, dst_unused, src_sel, .. } => {
                    let sel = |x: u8| ["BYTE_0", "BYTE_1", "BYTE_2", "BYTE_3", "WORD_0", "WORD_1", "DWORD"].get(x as usize).copied().unwrap_or("?");
                    if i.fmt != Fmt::Vopc {
                        let _ = write!(s, " dst_sel:{} dst_unused:{}", sel(dst_sel), ["UNUSED_PAD", "UNUSED_SEXT", "UNUSED_PRESERVE"].get(dst_unused as usize).copied().unwrap_or("?"));
                    }
                    let _ = write!(s, " src0_sel:{}", sel(src_sel[0]));
                    if i.fmt != Fmt::Vop1 {
                        let _ = write!(s, " src1_sel:{}", sel(src_sel[1]));
                    }
                }
                Ext::None => {}
            }
        }
        Fmt::Ds => {
            let n = mem_dwords(i.name);
            let rtn = i.name.contains("rtn") || i.name.contains("read") || i.name.contains("swizzle") || i.name.contains("permute");
            let mut ops = Vec::new();
            if rtn {
                let rn = if i.name.contains("read2") { 2 * n } else { n };
                ops.push(operand(256 + i.dst, rn, None));
            }
            ops.push(operand(256 + i.vaddr, 1, None));
            if !i.name.contains("read") && !i.name.contains("swizzle") {
                ops.push(operand(256 + i.vdata, n, None));
                if i.name.contains("2") || i.name.contains("cmpst") || i.name.contains("mskor") {
                    ops.push(operand(256 + i.data1, n, None));
                }
            }
            let _ = write!(s, " {}", ops.join(", "));
            if i.name.contains("2") && !i.name.contains("b32") || i.name.contains("read2") || i.name.contains("write2") {
                let _ = write!(s, " offset0:{} offset1:{}", i.offset, i.offset1);
            } else {
                let off = i.offset as u32 | (i.offset1 << 8);
                if off != 0 {
                    let _ = write!(s, " offset:{off}");
                }
            }
            if i.gds {
                s.push_str(" gds");
            }
        }
        Fmt::Mubuf | Fmt::Mtbuf => {
            let n = mem_dwords(i.name);
            let va = match (i.offen, i.idxen) {
                (true, true) => operand(256 + i.vaddr, 2, None),
                (false, false) => "off".into(),
                _ => operand(256 + i.vaddr, 1, None),
            };
            let _ = write!(s, " {}, {}, {}, {}", operand(256 + i.vdata, n, None), va, operand(i.srsrc, 4, None), operand(i.soffset, 1, None));
            if i.idxen {
                s.push_str(" idxen");
            }
            if i.offen {
                s.push_str(" offen");
            }
            if i.offset != 0 {
                let _ = write!(s, " offset:{}", i.offset);
            }
            for (f, t) in [(i.glc, " glc"), (i.slc, " slc"), (i.dlc, " dlc")] {
                if f {
                    s.push_str(t);
                }
            }
        }
        Fmt::Flat => {
            let n = mem_dwords(i.name);
            let saddr = i.seg != 0 && i.soffset != NULL && i.soffset != 0x7f;
            let atomic_rtn = i.name.contains("atomic") && i.glc;
            let mut ops = Vec::new();
            if i.name.contains("load") || atomic_rtn {
                ops.push(operand(256 + i.dst, n, None));
            }
            ops.push(operand(256 + i.vaddr, if saddr { 1 } else { 2 }, None));
            if i.name.contains("store") || i.name.contains("atomic") {
                let dn = if i.name.contains("cmpswap") { 2 * n } else { n };
                ops.push(operand(256 + i.vdata, dn, None));
            }
            if i.seg != 0 {
                ops.push(if saddr { operand(i.soffset, 2, None) } else { "off".into() });
            }
            let _ = write!(s, " {}", ops.join(", "));
            if i.offset != 0 {
                let _ = write!(s, " offset:{}", i.offset);
            }
            for (f, t) in [(i.glc, " glc"), (i.slc, " slc"), (i.dlc, " dlc")] {
                if f {
                    s.push_str(t);
                }
            }
        }
        Fmt::Mimg => {
            // RDNA2 MIMG: NSA[2:1] DIM[5:3] DMASK[11:8] UNRM[12] GLC[13] TFE[16]; VADDR, VDATA,
            // SRSRC/4, SSAMP/4, A16[62], D16[63].
            let (w0, w1) = (i.words[0], i.words[1]);
            let mut a = vec![bits(w1, 0, 8)];
            for x in i.words.iter().skip(2) {
                a.extend((0..4).map(|b| (x >> (8 * b)) & 0xFF));
            }
            let addr = if a.len() == 1 { format!("v{}", a[0]) } else { format!("[{}]", a.iter().map(|v| format!("v{v}")).collect::<Vec<_>>().join(", ")) };
            let (srsrc, ssamp) = (bits(w1, 16, 5) * 4, bits(w1, 21, 5) * 4);
            let _ = write!(s, " v{}, {addr}, s[{}:{}]", bits(w1, 8, 8), srsrc, srsrc + 7);
            if i.name.contains("sample") || i.name.contains("gather") || i.name.contains("get_lod") {
                let _ = write!(s, ", s[{}:{}]", ssamp, ssamp + 3);
            }
            let _ = write!(s, " dmask:0x{:x} dim:{}", bits(w0, 8, 4), bits(w0, 3, 3));
            for (f, t) in [(bits(w0, 12, 1), " unorm"), (bits(w0, 13, 1), " glc"), (bits(w0, 16, 1), " tfe"), (bits(w1, 30, 1), " a16"), (bits(w1, 31, 1), " d16")] {
                if f != 0 {
                    s.push_str(t);
                }
            }
        }
        Fmt::Exp | Fmt::Vintrp => {
            s.push_str(" ...");
        }
    }
    s
}

/// Decode a whole code buffer linearly. Stops at the first `s_code_end` padding run or at the
/// end of the buffer; an undecodable word is returned as an error entry and decoding resumes at
/// the next word.
pub fn decode_all(words: &[u32]) -> Vec<Result<Inst, DecodeError>> {
    let mut out = Vec::new();
    let mut k = 0usize;
    while k < words.len() {
        if words[k] == 0xBF9F_0000 {
            break;
        }
        match decode(&words[k..], 4 * k as u32) {
            Ok(i) => {
                k += i.words.len();
                out.push(Ok(i));
            }
            Err(e) => {
                out.push(Err(e));
                k += 1;
            }
        }
    }
    out
}

/// Code words from bytes (little-endian).
pub fn words_from_bytes(b: &[u8]) -> Vec<u32> {
    b.chunks(4).map(|c| {
        let mut x = [0u8; 4];
        x[..c.len()].copy_from_slice(c);
        u32::from_le_bytes(x)
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(w: &[u32]) -> Inst {
        decode(w, 0).unwrap()
    }

    // Vectors below were produced by LLVM's AMDGPU assembler (via rustc's amdgcn target,
    // `-C target-cpu=gfx1030 -C target-feature=+wavefrontsize64`), see tools/amdgpu_asm.py.
    #[test]
    fn scalar_formats() {
        // s_mov_b32 s0, 0x12345678
        let i = d(&[0xbe8003ff, 0x12345678]);
        assert_eq!((i.name, i.dst, i.src[0], i.literal), ("s_mov_b32", 0, 255, Some(0x12345678)));
        // s_add_u32 s2, s3, 4
        let i = d(&[0x80028403]);
        assert_eq!((i.name, i.dst, i.src), ("s_add_u32", 2, [3, 132, 0]));
        // s_cmp_eq_u32 s1, 0
        let i = d(&[0xbf068001]);
        assert_eq!((i.name, i.src[0], i.src[1]), ("s_cmp_eq_u32", 1, 128));
        // s_movk_i32 s5, 0x1234
        let i = d(&[0xb0051234]);
        assert_eq!((i.name, i.dst, i.simm16), ("s_movk_i32", 5, 0x1234));
        // s_endpgm
        assert_eq!(d(&[0xbf810000]).name, "s_endpgm");
        // s_load_dwordx8 s[4:11], s[0:1], 0x10
        let i = d(&[0xf40c0100, 0xfa000010]);
        assert_eq!((i.name, i.dst, i.srsrc, i.offset, i.soffset), ("s_load_dwordx8", 4, 0, 0x10, NULL));
    }

    #[test]
    fn vector_formats() {
        // v_add_nc_u32_e32 v1, v2, v3  (VOP2 op 0x25)
        let w = (0x25 << 25) | (1 << 17) | (3 << 9) | (256 + 2);
        let i = d(&[w]);
        assert_eq!((i.name, i.dst, i.src[0], i.src[1]), ("v_add_nc_u32", 1, 258, 259));
        // v_mov_b32_dpp v0, v1 row_shr:1
        let w0 = (0x3F << 25) | (1 << 9) | 250;
        let i = d(&[w0, 1 | (0x111 << 8) | (0xF << 24) | (0xF << 28)]);
        assert!(matches!(i.ext, Ext::Dpp16 { ctrl: 0x111, .. }));
        assert_eq!(i.src[0], 257);
        assert!(disasm(&i).contains("row_shr:1"));
        // VOP3: v_fma_f32 v0, v1, v2, v3
        let i = d(&[0xd54b0000, 0x040e0501]);
        assert_eq!((i.name, i.src), ("v_fma_f32", [257, 258, 259]));
        assert_eq!(i.nsrc, 3);
    }
}
