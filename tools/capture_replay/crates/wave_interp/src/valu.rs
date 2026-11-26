//! Vector ALU: VOP1, VOP2, VOPC, VOP3(a/b), VOP3P, with DPP16, DPP8 and SDWA extensions and
//! the cross-lane operations.
//!
//! Sources per area (see REPORT.md for the per-opcode table):
//! * operand encoding, inline constants, literal extension, op_sel, DPP/SDWA fields:
//!   LLVM `AMDGPUOperandSyntax.rst`, `AMDGPUModifierSyntax.rst`, `SIDefines.h`, `VOP*Instructions.td`
//! * opcode semantics: RDNA2 ISA reference guide (GPUOpen) chapter 6/7 instruction descriptions,
//!   cross-checked with LLVM constant folding (`ConstantFolding.cpp`, AMDGPU InstCombine) and
//!   Mesa ACO `aco_opcodes.py` comments.
//! * GFX10 16-bit ops preserve the upper half of the destination:
//!   LLVM `GCNSubtarget::zeroesHigh16BitsOfDest` ("On gfx10, all 16-bit instructions preserve
//!   the high bits").
//! * omod is ignored when MODE.IEEE is set: LLVM `SIFoldOperands::tryFoldOMod`.

use crate::decode::{Ext, Fmt, Inst, VCC};
use crate::exec::{unsupported, Config, Result, Wave, WAVE};
use crate::float::{self as fl, FFmt, FMode, Round, D, H, S};
use crate::sig::{valu_sig, Sig, Ty};

/// Inline float constants 240..248: 0.5, -0.5, 1, -1, 2, -2, 4, -4, 1/(2*pi)
/// (LLVM AMDGPUOperandSyntax "Inline constants"; 1/(2pi) per operand width, GFX8+).
pub const INLINE_F16: [u16; 9] = [0x3800, 0xb800, 0x3c00, 0xbc00, 0x4000, 0xc000, 0x4400, 0xc400, 0x3118];
pub const INLINE_F32: [u32; 9] =
    [0x3f00_0000, 0xbf00_0000, 0x3f80_0000, 0xbf80_0000, 0x4000_0000, 0xc000_0000, 0x4080_0000, 0xc080_0000, 0x3e22_f983];
pub const INLINE_F64: [u64; 9] = [
    0x3fe0_0000_0000_0000,
    0xbfe0_0000_0000_0000,
    0x3ff0_0000_0000_0000,
    0xbff0_0000_0000_0000,
    0x4000_0000_0000_0000,
    0xc000_0000_0000_0000,
    0x4010_0000_0000_0000,
    0xc010_0000_0000_0000,
    0x3fc4_5f30_6dc9_c882,
];

pub fn ffmt(t: Ty) -> Option<FFmt> {
    match t {
        Ty::F16 => Some(H),
        Ty::F32 => Some(S),
        Ty::F64 => Some(D),
        _ => None,
    }
}

/// Float mode for one format from the MODE register: FP_DENORM bit0 = allow input denormals,
/// bit1 = allow output denormals (RDNA2 ISA "MODE" register; f32 in [5:4], f64/f16 in [7:6]).
pub fn fmode(mode: u32, f: FFmt) -> FMode {
    let d = if f == S { (mode >> 4) & 3 } else { (mode >> 6) & 3 };
    FMode { flush_in: d & 1 == 0, flush_out: d & 2 == 0, ieee: (mode >> 9) & 1 != 0, dx10_clamp: (mode >> 8) & 1 != 0 }
}

fn mask_bits(bits: u32) -> u64 {
    if bits >= 64 { u64::MAX } else { (1u64 << bits) - 1 }
}

fn is_const(code: u16) -> bool {
    (128..=255).contains(&code)
}

/// Raw operand bits for one lane, before op_sel/SDWA/modifiers. 16-bit operands return the
/// full 32-bit register (half selection happens later) and the 16-bit constant encoding.
fn raw(w: &Wave, i: &Inst, code: u16, ty: Ty, lane: usize) -> Result<u64> {
    let bits = ty.bits();
    Ok(match code {
        256..=511 => {
            let r = (code - 256) as usize;
            if bits == 64 { w.v[r][lane] as u64 | (w.v[r + 1][lane] as u64) << 32 } else { w.v[r][lane] as u64 }
        }
        0..=127 => {
            if bits == 64 { w.sget64(code) } else { w.sget(code) as u64 }
        }
        128..=208 => {
            let v = if code <= 192 { (code - 128) as i64 } else { -((code - 192) as i64) };
            (v as u64) & mask_bits(bits.max(32))
        }
        240..=248 => {
            let k = (code - 240) as usize;
            match bits {
                16 => INLINE_F16[k] as u64,
                64 => INLINE_F64[k],
                _ => INLINE_F32[k] as u64,
            }
        }
        251 => (w.vcc() == 0) as u64,
        252 => (w.exec() == 0) as u64,
        253 => w.scc as u64,
        255 => {
            let l = i.literal.unwrap_or(0);
            if bits == 64 {
                match ty {
                    Ty::F64 => (l as u64) << 32,
                    Ty::I64 => l as i32 as i64 as u64,
                    _ => l as u64,
                }
            } else {
                l as u64
            }
        }
        _ => return Err(unsupported(i, format!("operand code {code}"))),
    })
}

/// A lane-mask operand (VCC / SGPR pair / constant).
fn read_mask(w: &Wave, i: &Inst, code: u16) -> Result<u64> {
    raw(w, i, code, if w.w32 { Ty::B32 } else { Ty::B64 }, 0)
}

/// Scalar (lane-uniform) operand as 32 bits.
fn scalar32(w: &Wave, i: &Inst, code: u16) -> Result<u32> {
    if code >= 256 {
        return Err(unsupported(i, "lane-select operand must be scalar"));
    }
    Ok(raw(w, i, code, Ty::B32, 0)? as u32)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dsrc {
    Lane(usize),
    Zero,
    Skip,
}

/// Per-lane source mapping of a DPP16/DPP8 src0 (LLVM AMDGPUModifierSyntax "DPP" and RDNA2 ISA
/// "Data Parallel Processing"). An invalid source lane (outside the row) or a source lane that
/// is disabled in EXEC (unless FI) reads 0 when BOUND_CTRL is set, otherwise the lane is not
/// written. ROW_MASK/BANK_MASK disable writes of whole rows/banks.
pub fn dpp_map(i: &Inst, exec: u64) -> Result<Option<Vec<Dsrc>>> {
    match i.ext {
        Ext::Dpp16 { ctrl, fi, bound_ctrl, bank_mask, row_mask, .. } => {
            let c = ctrl as usize;
            let n = c & 0xF;
            let mut map = Vec::with_capacity(WAVE);
            for lane in 0..WAVE {
                let row = lane / 16;
                let idx = lane % 16;
                let base = row * 16;
                let src: Option<usize> = match c {
                    0x000..=0x0FF => Some((lane & !3) | ((c >> (2 * (lane & 3))) & 3)),
                    0x101..=0x10F => (idx + n < 16).then_some(lane + n),
                    0x111..=0x11F => (idx >= n).then(|| lane - n),
                    0x121..=0x12F => Some(base + (idx + 16 - n) % 16),
                    0x140 => Some(base + 15 - idx),
                    0x141 => Some(base + (idx & 8) + 7 - (idx & 7)),
                    0x150..=0x15F => Some(base + n),
                    0x160..=0x16F => Some(base + (idx ^ n)),
                    _ => return Err(unsupported(i, format!("DPP control 0x{c:x} not valid on GFX10"))),
                };
                let enabled = (row_mask >> row) & 1 != 0 && (bank_mask >> (idx / 4)) & 1 != 0;
                let d = match src {
                    _ if !enabled => Dsrc::Skip,
                    Some(s) if (exec >> s) & 1 != 0 || fi => Dsrc::Lane(s),
                    _ if bound_ctrl => Dsrc::Zero,
                    _ => Dsrc::Skip,
                };
                map.push(d);
            }
            Ok(Some(map))
        }
        Ext::Dpp8 { sel, fi } => {
            let map = (0..WAVE)
                .map(|lane| {
                    let s = (lane & !7) | sel[lane & 7] as usize;
                    if (exec >> s) & 1 != 0 || fi { Dsrc::Lane(s) } else { Dsrc::Zero }
                })
                .collect();
            Ok(Some(map))
        }
        _ => Ok(None),
    }
}

/// SDWA source selection: 0..3 byte, 4/5 word, 6 dword; zero- or sign-extended to 32 bits.
fn sdwa_src(i: &Inst, v: u32, sel: u8, sext: bool, ty: Ty) -> Result<u32> {
    let (sh, width) = match sel {
        0..=3 => (8 * sel as u32, 8),
        4 => (0, 16),
        5 => (16, 16),
        6 => (0, 32),
        _ => return Err(unsupported(i, "reserved SDWA select")),
    };
    if (ty == Ty::F32 && width != 32) || (ty == Ty::F16 && width == 8) || ty.is_64() {
        return Err(unsupported(i, "SDWA selection of a partial float operand"));
    }
    let f = if width == 32 { v } else { (v >> sh) & ((1 << width) - 1) };
    Ok(if sext && width < 32 { (((f << (32 - width)) as i32) >> (32 - width)) as u32 } else { f })
}

/// SDWA destination: place the low bits of `val` in the selected field; other bits are zeroed
/// (UNUSED_PAD), sign-extended above / zeroed below (UNUSED_SEXT) or preserved (UNUSED_PRESERVE).
fn sdwa_dst(i: &Inst, old: u32, val: u32, sel: u8, unused: u8) -> Result<u32> {
    let (sh, width) = match sel {
        0..=3 => (8 * sel as u32, 8u32),
        4 => (0, 16),
        5 => (16, 16),
        6 => return Ok(val),
        _ => return Err(unsupported(i, "reserved SDWA dst_sel")),
    };
    let m = ((1u64 << width) - 1) as u32;
    let field = (val & m) << sh;
    Ok(match unused {
        0 => field,
        1 => {
            let top = (val >> (width - 1)) & 1;
            if top != 0 && sh + width < 32 { field | (u32::MAX << (sh + width)) } else { field }
        }
        2 => (old & !(m << sh)) | field,
        _ => return Err(unsupported(i, "reserved SDWA dst_unused")),
    })
}

const TRANSCENDENTAL: &[&str] = &["sqrt", "rcp", "rsq", "exp", "log", "sin", "cos", "rcp_iflag"];

/// Integer ops on which VOP3 `clamp` (saturation) is modelled.
fn int_clamp_ok(n: &str) -> bool {
    matches!(
        n,
        "v_add_nc_u32"
            | "v_sub_nc_u32"
            | "v_subrev_nc_u32"
            | "v_add_co_u32"
            | "v_sub_co_u32"
            | "v_subrev_co_u32"
            | "v_add_nc_i32"
            | "v_sub_nc_i32"
            | "v_add_nc_u16"
            | "v_sub_nc_u16"
            | "v_add_nc_i16"
            | "v_sub_nc_i16"
    )
}

fn has_carry_out(n: &str) -> bool {
    matches!(
        n,
        "v_add_co_u32" | "v_sub_co_u32" | "v_subrev_co_u32" | "v_add_co_ci_u32" | "v_sub_co_ci_u32" | "v_subrev_co_ci_u32" | "v_mad_u64_u32"
    )
}

/// Execute one VALU instruction.
pub fn exec(w: &mut Wave, i: &Inst, cfg: &Config) -> Result<()> {
    let n = i.name;
    match n {
        "v_nop" | "v_pipeflush" | "v_clrexcp" => return Ok(()),
        "v_readlane_b32" | "v_writelane_b32" | "v_readfirstlane_b32" | "v_swap_b32" | "v_permlane16_b32" | "v_permlanex16_b32" => {
            return crosslane(w, i);
        }
        "v_movrels_b32" | "v_movreld_b32" | "v_movrelsd_b32" | "v_movrelsd_2_b32" => return movrel(w, i),
        _ => {}
    }
    if i.fmt == Fmt::Vop3p || n == "v_pk_fmac_f16" {
        return vop3p(w, i);
    }
    generic(w, i, cfg)
}

fn modifiers_of(i: &Inst) -> ([bool; 3], [bool; 3]) {
    match i.ext {
        Ext::Dpp16 { abs, neg, .. } => ([abs[0], abs[1], false], [neg[0], neg[1], false]),
        Ext::Sdwa { abs, neg, .. } => ([abs[0], abs[1], false], [neg[0], neg[1], false]),
        _ => {
            let b = |m: u8, k: usize| (m >> k) & 1 != 0;
            ([b(i.abs, 0), b(i.abs, 1), b(i.abs, 2)], [b(i.neg, 0), b(i.neg, 1), b(i.neg, 2)])
        }
    }
}

fn generic(w: &mut Wave, i: &Inst, cfg: &Config) -> Result<()> {
    let n = i.name;
    let sg = valu_sig(n);
    let exec = w.exec();
    let any_float = sg.dst.is_float() || sg.src.iter().any(|t| t.is_float());
    if any_float && w.mode_round() != 0 {
        return Err(unsupported(i, "non-default MODE.FP_ROUND"));
    }
    let (abs, neg) = modifiers_of(i);
    let dpp = dpp_map(i, exec)?;
    if dpp.is_some() && (sg.dst.is_64() && sg.dst != Ty::Mask || sg.src.iter().any(|t| t.is_64() && *t != Ty::Mask)) {
        return Err(unsupported(i, "DPP with 64-bit operands"));
    }
    let sdwa = match i.ext {
        Ext::Sdwa { dst_sel, dst_unused, src_sel, sext, .. } => Some((dst_sel, dst_unused, src_sel, sext)),
        _ => None,
    };
    let mut lanes = exec;
    let mut ops = vec![[0u64; WAVE]; 3];
    for k in 0..i.nsrc {
        let ty = sg.src[k];
        let code = i.src[k];
        if (abs[k] || neg[k]) && !ty.is_float() {
            return Err(unsupported(i, format!("abs/neg modifier on non-float operand {k}")));
        }
        if ty == Ty::Mask {
            ops[k] = [read_mask(w, i, code)?; WAVE];
            continue;
        }
        let hi = i.fmt == Fmt::Vop3 && (i.opsel >> k) & 1 != 0;
        if hi && (!ty.is_16() || is_const(code)) {
            return Err(unsupported(i, format!("op_sel on operand {k} (32/64-bit or constant)")));
        }
        for lane in 0..WAVE {
            let mut v = match (&dpp, k) {
                (Some(map), 0) => match map[lane] {
                    Dsrc::Lane(s) => raw(w, i, code, ty, s)?,
                    Dsrc::Zero => 0,
                    Dsrc::Skip => {
                        lanes &= !(1u64 << lane);
                        0
                    }
                },
                _ => raw(w, i, code, ty, lane)?,
            };
            if let Some((_, _, sel, sext)) = sdwa {
                if k < 2 {
                    v = sdwa_src(i, v as u32, sel[k], sext[k], ty)? as u64;
                }
            }
            if ty.is_16() {
                if hi {
                    v >>= 16;
                }
                v &= 0xFFFF;
            } else if ty.bits() == 32 {
                v &= 0xFFFF_FFFF;
            }
            if let Some(f) = ffmt(ty) {
                v = fl::modifiers(v, f, abs[k], neg[k]);
            }
            ops[k][lane] = v;
        }
    }
    // implicit operands
    let base = n.trim_start_matches("v_");
    if base.starts_with("fmac_") {
        if i.fmt == Fmt::Vop3 && i.opsel != 0 {
            return Err(unsupported(i, "op_sel on v_fmac_f16"));
        }
        for lane in 0..WAVE {
            let d = w.v[i.dst as usize][lane] as u64;
            ops[2][lane] = if sg.dst.is_16() { d & 0xFFFF } else { d };
        }
    } else if base.starts_with("fmamk_") || base.starts_with("fmaak_") {
        let k = i.literal.unwrap_or(0) as u64 & mask_bits(sg.dst.bits());
        if base.starts_with("fmamk_") {
            ops[2] = ops[1];
            ops[1] = [k; WAVE];
        } else {
            ops[2] = [k; WAVE];
        }
    }
    let fm = [fmode(w.mode, H), fmode(w.mode, S), fmode(w.mode, D)];
    let ctx = Ectx { i, sg, fm, approx: cfg.approx_transcendentals, clamp: i.clamp };
    if !ctx.approx && is_transcendental(n) {
        return Err(unsupported(i, "transcendental op (hardware approximation; use --approx for correctly rounded values)"));
    }
    if i.clamp && !sg.dst.is_float() && !int_clamp_ok(n) {
        return Err(unsupported(i, "clamp on this integer/compare op"));
    }
    if i.omod != 0 && !sg.dst.is_float() {
        return Err(unsupported(i, "omod on a non-float result"));
    }
    if lanes == 0 {
        // Still decide supported/unsupported (keeps census and error reporting exec-independent).
        eval(&ctx, 0, 0, 0, 0)?;
    }
    let mut res = [0u64; WAVE];
    let mut flags = 0u64;
    for lane in 0..WAVE {
        if (lanes >> lane) & 1 == 0 {
            continue;
        }
        let (r, f) = eval(&ctx, ops[0][lane], ops[1][lane], ops[2][lane], lane)?;
        res[lane] = r;
        if f {
            flags |= 1u64 << lane;
        }
    }
    // output modifiers
    if let Some(f) = ffmt(sg.dst) {
        let m = fm[fidx(f)];
        let mut omod = i.omod;
        if omod != 0 && m.ieee {
            omod = 0;
        } else if omod != 0 && !m.flush_out {
            return Err(unsupported(i, "omod with output denormals enabled"));
        }
        if omod != 0 || i.clamp {
            for lane in 0..WAVE {
                if (lanes >> lane) & 1 != 0 {
                    res[lane] = fl::out_mods(res[lane], f, m, omod, i.clamp);
                }
            }
        }
    }
    match sg.dst {
        Ty::Mask => {
            if n.starts_with("v_cmpx") {
                w.set_exec(flags);
            } else {
                w.set_mask(i.dst, flags);
            }
        }
        Ty::None => {}
        t => {
            let d = i.dst;
            for lane in 0..WAVE {
                if (lanes >> lane) & 1 == 0 {
                    continue;
                }
                let r = res[lane];
                match t.bits() {
                    64 => {
                        w.vset(d, lane, r as u32);
                        w.vset(d + 1, lane, (r >> 32) as u32);
                    }
                    32 => {
                        let v = match sdwa {
                            Some((sel, unused, _, _)) => sdwa_dst(i, w.v[d as usize][lane], r as u32, sel, unused)?,
                            None => r as u32,
                        };
                        w.vset(d, lane, v);
                    }
                    _ => {
                        let old = w.v[d as usize][lane];
                        let v = match sdwa {
                            Some((sel, unused, _, _)) => {
                                if !(4..=5).contains(&sel) {
                                    return Err(unsupported(i, "SDWA 16-bit result with byte/dword dst_sel"));
                                }
                                sdwa_dst(i, old, r as u32 & 0xFFFF, sel, unused)?
                            }
                            None => {
                                if i.fmt == Fmt::Vop3 && i.opsel & 8 != 0 {
                                    (old & 0xFFFF) | ((r as u32 & 0xFFFF) << 16)
                                } else {
                                    (old & 0xFFFF_0000) | (r as u32 & 0xFFFF)
                                }
                            }
                        };
                        w.vset(d, lane, v);
                    }
                }
            }
        }
    }
    if has_carry_out(n) {
        let dst = if i.fmt == Fmt::Vop3 { i.sdst } else { VCC };
        w.set_mask(dst, flags);
    }
    Ok(())
}

fn fidx(f: FFmt) -> usize {
    if f == H {
        0
    } else if f == S {
        1
    } else {
        2
    }
}

fn is_transcendental(n: &str) -> bool {
    let b = n.trim_start_matches("v_");
    match b.rsplit_once('_') {
        Some((op, t)) if matches!(t, "f16" | "f32" | "f64") => TRANSCENDENTAL.contains(&op),
        _ => false,
    }
}

struct Ectx<'a> {
    i: &'a Inst,
    sg: Sig,
    fm: [FMode; 3],
    approx: bool,
    clamp: bool,
}

impl Ectx<'_> {
    fn m(&self, f: FFmt) -> FMode {
        self.fm[fidx(f)]
    }
    fn uns(&self, why: &str) -> crate::exec::Error {
        unsupported(self.i, why)
    }
}

fn sx(v: u64, bits: u32) -> i64 {
    if bits >= 64 { v as i64 } else { ((v << (64 - bits)) as i64) >> (64 - bits) }
}

/// Per-lane evaluation. Returns (result bits, flag) where the flag is the carry/borrow-out or
/// the compare result.
fn eval(cx: &Ectx, a: u64, b: u64, c: u64, lane: usize) -> Result<(u64, bool)> {
    let n = cx.i.name;
    let base = n.trim_start_matches("v_");
    if let Some(rest) = base.strip_prefix("cmpx_").or_else(|| base.strip_prefix("cmp_")) {
        return Ok((0, compare(cx, rest, a, b)?));
    }
    if n == "v_cvt_pk_u8_f32" {
        // RDNA2 ISA: D = (S2 & ~(0xff << 8 * S1[1:0])) | (u8(S0) << 8 * S1[1:0]); the float goes
        // to an integer by the round mode (nearest even), clamped to [0, 255], NaN to 0.
        let x = fl::to_f64(fl::input(a, S, cx.m(S)), S);
        let q = if x.is_nan() { 0.0 } else { x.round_ties_even().clamp(0.0, 255.0) };
        let sh = 8 * (b & 3);
        return Ok(((c & !(0xFFu64 << sh) | ((q as u64) << sh)) & 0xFFFF_FFFF, false));
    }
    if base.starts_with("cvt_") || n == "v_pack_b32_f16" {
        return Ok((convert(cx, a, b)?, false));
    }
    let (a32, b32, c32) = (a as u32, b as u32, c as u32);
    let ok = |v: u64| Ok((v, false));
    let ok32 = |v: u32| Ok((v as u64, false));
    // ---- integer / bit ops
    match n {
        "v_mov_b32" => return ok32(a32),
        "v_cndmask_b32" => return ok32(if (c >> lane) & 1 != 0 { b32 } else { a32 }),
        "v_not_b32" => return ok32(!a32),
        "v_bfrev_b32" => return ok32(a32.reverse_bits()),
        "v_ffbh_u32" => return ok32(if a32 == 0 { u32::MAX } else { a32.leading_zeros() }),
        "v_ffbl_b32" => return ok32(if a32 == 0 { u32::MAX } else { a32.trailing_zeros() }),
        "v_ffbh_i32" => {
            let x = a32 ^ ((a32 as i32 >> 31) as u32);
            return ok32(if x == 0 { u32::MAX } else { x.leading_zeros() });
        }
        "v_add_nc_u32" | "v_add_co_u32" => {
            let r = a32 as u64 + b32 as u64;
            let v = if cx.clamp && r > u32::MAX as u64 { u32::MAX } else { r as u32 };
            return Ok((v as u64, r >> 32 != 0));
        }
        "v_sub_nc_u32" | "v_sub_co_u32" | "v_subrev_nc_u32" | "v_subrev_co_u32" => {
            let (x, y) = if base.starts_with("subrev") { (b32, a32) } else { (a32, b32) };
            let v = if cx.clamp && y > x { 0 } else { x.wrapping_sub(y) };
            return Ok((v as u64, y > x));
        }
        "v_add_nc_i32" | "v_sub_nc_i32" => {
            let r = if n == "v_add_nc_i32" { a32 as i32 as i64 + b32 as i32 as i64 } else { a32 as i32 as i64 - b32 as i32 as i64 };
            let v = if cx.clamp { r.clamp(i32::MIN as i64, i32::MAX as i64) } else { r };
            return ok32(v as u32);
        }
        "v_add_co_ci_u32" => {
            let r = a32 as u64 + b32 as u64 + ((c >> lane) & 1);
            return Ok((r as u32 as u64, r >> 32 != 0));
        }
        "v_sub_co_ci_u32" | "v_subrev_co_ci_u32" => {
            let (x, y) = if n == "v_subrev_co_ci_u32" { (b32, a32) } else { (a32, b32) };
            let ci = (c >> lane) & 1;
            let r = (x as u64).wrapping_sub(y as u64).wrapping_sub(ci);
            return Ok((r as u32 as u64, (y as u64 + ci) > x as u64));
        }
        "v_mul_lo_u32" | "v_mul_lo_i32" => return ok32(a32.wrapping_mul(b32)),
        "v_mul_hi_u32" => return ok32(((a32 as u64 * b32 as u64) >> 32) as u32),
        "v_mul_hi_i32" => return ok32(((a32 as i32 as i64 * b32 as i32 as i64) >> 32) as u32),
        "v_mul_u32_u24" => return ok32(((a32 & 0xFF_FFFF) as u64 * (b32 & 0xFF_FFFF) as u64) as u32),
        "v_mul_hi_u32_u24" => return ok32((((a32 & 0xFF_FFFF) as u64 * (b32 & 0xFF_FFFF) as u64) >> 32) as u32),
        "v_mul_i32_i24" => return ok32((sx(a, 24) * sx(b, 24)) as u32),
        "v_mul_hi_i32_i24" => return ok32(((sx(a, 24) * sx(b, 24)) >> 32) as u32),
        "v_mad_u32_u24" => return ok32((((a32 & 0xFF_FFFF) as u64 * (b32 & 0xFF_FFFF) as u64) as u32).wrapping_add(c32)),
        "v_mad_i32_i24" => return ok32(((sx(a, 24) * sx(b, 24)) as u32).wrapping_add(c32)),
        "v_and_b32" => return ok32(a32 & b32),
        "v_or_b32" => return ok32(a32 | b32),
        "v_xor_b32" => return ok32(a32 ^ b32),
        "v_xnor_b32" => return ok32(!(a32 ^ b32)),
        "v_lshlrev_b32" => return ok32(b32 << (a32 & 31)),
        "v_lshrrev_b32" => return ok32(b32 >> (a32 & 31)),
        "v_ashrrev_i32" => return ok32(((b32 as i32) >> (a32 & 31)) as u32),
        "v_lshlrev_b64" => return ok(b << (a32 & 63)),
        "v_lshrrev_b64" => return ok(b >> (a32 & 63)),
        "v_ashrrev_i64" => return ok(((b as i64) >> (a32 & 63)) as u64),
        "v_lshl_add_u32" => return ok32((a32 << (b32 & 31)).wrapping_add(c32)),
        "v_add_lshl_u32" => return ok32(a32.wrapping_add(b32) << (c32 & 31)),
        "v_lshl_or_b32" => return ok32((a32 << (b32 & 31)) | c32),
        "v_and_or_b32" => return ok32((a32 & b32) | c32),
        "v_or3_b32" => return ok32(a32 | b32 | c32),
        "v_xor3_b32" => return ok32(a32 ^ b32 ^ c32),
        "v_add3_u32" => return ok32(a32.wrapping_add(b32).wrapping_add(c32)),
        "v_xad_u32" => return ok32((a32 ^ b32).wrapping_add(c32)),
        "v_min_i32" => return ok32((a32 as i32).min(b32 as i32) as u32),
        "v_max_i32" => return ok32((a32 as i32).max(b32 as i32) as u32),
        "v_min_u32" => return ok32(a32.min(b32)),
        "v_max_u32" => return ok32(a32.max(b32)),
        "v_min3_i32" => return ok32((a32 as i32).min(b32 as i32).min(c32 as i32) as u32),
        "v_max3_i32" => return ok32((a32 as i32).max(b32 as i32).max(c32 as i32) as u32),
        "v_min3_u32" => return ok32(a32.min(b32).min(c32)),
        "v_max3_u32" => return ok32(a32.max(b32).max(c32)),
        "v_med3_i32" => {
            let (x, y, z) = (a32 as i32, b32 as i32, c32 as i32);
            return ok32(x.min(y).max(x.max(y).min(z)) as u32);
        }
        "v_med3_u32" => return ok32(a32.min(b32).max(a32.max(b32).min(c32))),
        "v_bfe_u32" => {
            let (off, wd) = (b32 & 31, c32 & 31);
            return ok32(if wd == 0 { 0 } else { (a32 >> off) & ((1u32 << wd) - 1) });
        }
        "v_bfe_i32" => {
            let (off, wd) = (b32 & 31, c32 & 31);
            if wd == 0 {
                return ok32(0);
            }
            return ok32(if off + wd < 32 { sx(((a32 >> off) & ((1u32 << wd) - 1)) as u64, wd) as u32 } else { ((a32 as i32) >> off) as u32 });
        }
        "v_bfi_b32" => return ok32((a32 & b32) | (!a32 & c32)),
        "v_bfm_b32" => return ok32((((1u64 << (a32 & 31)) - 1) as u32) << (b32 & 31)),
        "v_bcnt_u32_b32" => return ok32(a32.count_ones().wrapping_add(b32)),
        "v_mbcnt_lo_u32_b32" => return ok32((a32 & (((1u64 << lane) - 1) as u32)).count_ones().wrapping_add(b32)),
        "v_mbcnt_hi_u32_b32" => return ok32((a32 & ((((1u64 << lane) - 1) >> 32) as u32)).count_ones().wrapping_add(b32)),
        "v_alignbit_b32" => return ok32(((((a32 as u64) << 32) | b32 as u64) >> (c32 & 31)) as u32),
        "v_alignbyte_b32" => return ok32(((((a32 as u64) << 32) | b32 as u64) >> (8 * (c32 & 3))) as u32),
        "v_perm_b32" => {
            let comb = ((a32 as u64) << 32) | b32 as u64;
            let mut r = 0u32;
            for k in 0..4 {
                let sel = (c32 >> (8 * k)) & 0xFF;
                let byte = match sel {
                    0..=7 => ((comb >> (8 * sel)) & 0xFF) as u32,
                    8..=11 => {
                        let bit = [15, 31, 47, 63][(sel - 8) as usize];
                        if (comb >> bit) & 1 != 0 { 0xFF } else { 0 }
                    }
                    12 => 0,
                    _ => 0xFF,
                };
                r |= byte << (8 * k);
            }
            return ok32(r);
        }
        "v_sad_u32" => return ok32((a32 as i64 - b32 as i64).unsigned_abs() as u32 + c32),
        "v_sad_u8" | "v_sad_hi_u8" => {
            let mut s = 0u32;
            for k in 0..4 {
                s += (((a32 >> (8 * k)) & 0xFF) as i32 - ((b32 >> (8 * k)) & 0xFF) as i32).unsigned_abs();
            }
            return ok32(if n == "v_sad_hi_u8" { (s << 16).wrapping_add(c32) } else { s.wrapping_add(c32) });
        }
        "v_sad_u16" => {
            let mut s = 0u32;
            for k in 0..2 {
                s += (((a32 >> (16 * k)) & 0xFFFF) as i32 - ((b32 >> (16 * k)) & 0xFFFF) as i32).unsigned_abs();
            }
            return ok32(s.wrapping_add(c32));
        }
        "v_lerp_u8" => {
            let mut r = 0u32;
            for k in 0..4 {
                let x = (a32 >> (8 * k)) & 0xFF;
                let y = (b32 >> (8 * k)) & 0xFF;
                let z = (c32 >> (8 * k)) & 1;
                r |= ((x + y + z) >> 1) << (8 * k);
            }
            return ok32(r);
        }
        "v_mad_u64_u32" => {
            let r = a32 as u128 * b32 as u128 + c as u128;
            return Ok((r as u64, r >> 64 != 0));
        }
        "v_mad_i64_i32" => {
            if cx.i.sdst != crate::decode::NULL {
                return Err(cx.uns("v_mad_i64_i32 carry-out definition not modelled (only sdst=null)"));
            }
            return ok((a32 as i32 as i128 * b32 as i32 as i128 + c as i64 as i128) as u64);
        }
        // 16-bit integer
        "v_add_nc_u16" | "v_add_u16" => {
            let r = (a & 0xFFFF) + (b & 0xFFFF);
            return ok(if cx.clamp { r.min(0xFFFF) } else { r & 0xFFFF });
        }
        "v_sub_nc_u16" | "v_sub_u16" | "v_subrev_u16" => {
            let (x, y) = if n == "v_subrev_u16" { (b & 0xFFFF, a & 0xFFFF) } else { (a & 0xFFFF, b & 0xFFFF) };
            return ok(if cx.clamp && y > x { 0 } else { x.wrapping_sub(y) & 0xFFFF });
        }
        "v_add_nc_i16" | "v_sub_nc_i16" => {
            let r = if n == "v_add_nc_i16" { sx(a, 16) + sx(b, 16) } else { sx(a, 16) - sx(b, 16) };
            let v = if cx.clamp { r.clamp(i16::MIN as i64, i16::MAX as i64) } else { r };
            return ok(v as u64 & 0xFFFF);
        }
        "v_mul_lo_u16" => return ok((a & 0xFFFF).wrapping_mul(b & 0xFFFF) & 0xFFFF),
        "v_lshlrev_b16" => return ok(((b & 0xFFFF) << (a & 15)) & 0xFFFF),
        "v_lshrrev_b16" => return ok((b & 0xFFFF) >> (a & 15)),
        "v_ashrrev_i16" => return ok((sx(b, 16) >> (a & 15)) as u64 & 0xFFFF),
        "v_max_u16" => return ok((a & 0xFFFF).max(b & 0xFFFF)),
        "v_min_u16" => return ok((a & 0xFFFF).min(b & 0xFFFF)),
        "v_max_i16" => return ok(sx(a, 16).max(sx(b, 16)) as u64 & 0xFFFF),
        "v_min_i16" => return ok(sx(a, 16).min(sx(b, 16)) as u64 & 0xFFFF),
        "v_min3_u16" => return ok((a & 0xFFFF).min(b & 0xFFFF).min(c & 0xFFFF)),
        "v_max3_u16" => return ok((a & 0xFFFF).max(b & 0xFFFF).max(c & 0xFFFF)),
        "v_med3_u16" => {
            let (x, y, z) = (a & 0xFFFF, b & 0xFFFF, c & 0xFFFF);
            return ok(x.min(y).max(x.max(y).min(z)));
        }
        "v_min3_i16" => return ok(sx(a, 16).min(sx(b, 16)).min(sx(c, 16)) as u64 & 0xFFFF),
        "v_max3_i16" => return ok(sx(a, 16).max(sx(b, 16)).max(sx(c, 16)) as u64 & 0xFFFF),
        "v_med3_i16" => {
            let (x, y, z) = (sx(a, 16), sx(b, 16), sx(c, 16));
            return ok(x.min(y).max(x.max(y).min(z)) as u64 & 0xFFFF);
        }
        "v_mad_u16" => return ok(((a & 0xFFFF) * (b & 0xFFFF) + (c & 0xFFFF)) & 0xFFFF),
        "v_mad_i16" => return ok((sx(a, 16) * sx(b, 16) + sx(c, 16)) as u64 & 0xFFFF),
        "v_mad_u32_u16" => return ok32(((a & 0xFFFF) * (b & 0xFFFF)) as u32 + c32),
        "v_mad_i32_i16" => return ok32(((sx(a, 16) * sx(b, 16)) as u32).wrapping_add(c32)),
        _ => {}
    }
    // ---- floating point
    if let Some((op, t)) = base.rsplit_once('_') {
        let f = match t {
            "f16" => Some(H),
            "f32" => Some(S),
            "f64" => Some(D),
            _ => None,
        };
        if let Some(f) = f {
            return Ok((float_op(cx, op, f, a, b, c)?, false));
        }
    }
    Err(cx.uns("VALU opcode not implemented"))
}

fn float_op(cx: &Ectx, op: &str, f: FFmt, a: u64, b: u64, c: u64) -> Result<u64> {
    let m = cx.m(f);
    let r = match op {
        "add" => fl::arith2(a, b, f, m, |x, y| x + y),
        "sub" => fl::arith2(a, b, f, m, |x, y| x - y),
        "subrev" => fl::arith2(b, a, f, m, |x, y| x - y),
        "mul" => fl::arith2(a, b, f, m, |x, y| x * y),
        "fma" | "fmac" | "fmamk" | "fmaak" => fl::fma(a, b, c, f, m),
        // lab: unfused mad/mac (RDNA2 ISA: v_mad_f32/v_mac_f32 do not support denormals: inputs
        // and the product flushed; product rounded, then the sum rounded)
        "mad" | "mac" | "madmk" | "madak" => {
            let (a, b, c) = (fl::flush(a, f), fl::flush(b, f), fl::flush(c, f));
            let p = fl::flush(fl::arith2(a, b, f, m, |x, y| x * y), f);
            fl::flush(fl::arith2(p, c, f, m, |x, y| x + y), f)
        }
        // lab: legacy multiply: 0 times anything (inf, NaN) is +0
        "mul_legacy" => {
            let z = |v: u64| fl::flush(v, f) & 0x7FFF_FFFF == 0;
            if z(a) || z(b) { 0 } else { fl::arith2(a, b, f, m, |x, y| x * y) }
        }
        "min" => fl::minmax(a, b, f, m, false),
        "max" => fl::minmax(a, b, f, m, true),
        "min3" => fl::minmax(fl::minmax(a, b, f, m, false), c, f, m, false),
        "max3" => fl::minmax(fl::minmax(a, b, f, m, true), c, f, m, true),
        "med3" => {
            let (x, y, z) = (fl::input(a, f, m), fl::input(b, f, m), fl::input(c, f, m));
            if fl::is_nan(x, f) || fl::is_nan(y, f) || fl::is_nan(z, f) {
                return Err(cx.uns("v_med3 with a NaN input (hardware NaN selection not modelled)"));
            }
            let lo = fl::minmax(x, y, f, m, false);
            let hi = fl::minmax(x, y, f, m, true);
            fl::minmax(lo, fl::minmax(hi, z, f, m, false), f, m, true)
        }
        "ldexp" => {
            let e = if f == H { b as u16 as i16 as i32 } else { b as u32 as i32 };
            fl::ldexp(a, e, f, m)
        }
        "frexp_mant" => fl::frexp_mant(a, f, m),
        "frexp_exp_i32" => fl::frexp_exp(a, f, m) as u32 as u64,
        "frexp_exp_i16" => fl::frexp_exp(a, f, m) as u32 as u64 & 0xFFFF,
        "fract" => fract(a, f, m),
        "trunc" => fl::round_int(a, f, m, 0),
        "floor" => fl::round_int(a, f, m, 1),
        "ceil" => fl::round_int(a, f, m, 2),
        "rndne" => fl::round_int(a, f, m, 3),
        op if TRANSCENDENTAL.contains(&op) && cx.approx => approx(op, a, f, m),
        _ => {
            let why = match op {
                "mad" | "mac" | "madmk" | "madak" => "unfused mad/mac (intermediate rounding/denormal behaviour not modelled)",
                "mul_legacy" | "fma_legacy" | "fmac_legacy" => "legacy (0*x=0) multiply not modelled",
                "div_scale" | "div_fmas" | "div_fixup" => "division helper ops not modelled",
                _ => "float opcode not implemented",
            };
            return Err(cx.uns(why));
        }
    };
    let _ = cx.sg;
    Ok(r)
}

/// v_fract: min(x - floor(x), largest value below 1), NaN propagated, +-inf -> NaN
/// (LLVM ConstantFolding.cpp `amdgcn_fract`).
fn fract(a: u64, f: FFmt, m: FMode) -> u64 {
    let a = fl::input(a, f, m);
    if fl::is_nan(a, f) {
        return fl::quiet(a, f);
    }
    let x = fl::to_f64(a, f);
    if x.is_infinite() {
        return f.default_nan();
    }
    let r = fl::from_f64(x - x.floor(), f);
    let below_one = fl::from_f64(1.0, f) - 1;
    let r = if fl::to_f64(r, f) > fl::to_f64(below_one, f) { below_one } else { r };
    fl::output(r, f, m)
}

/// Correctly rounded reference values for the transcendental approximations (opt-in).
fn approx(op: &str, a: u64, f: FFmt, m: FMode) -> u64 {
    let a = fl::input(a, f, m);
    if fl::is_nan(a, f) {
        return fl::quiet(a, f);
    }
    let x = fl::to_f64(a, f);
    let r = match op {
        "sqrt" => x.sqrt(),
        "rcp" | "rcp_iflag" => 1.0 / x,
        "rsq" => 1.0 / x.sqrt(),
        "exp" => x.exp2(),
        "log" => x.log2(),
        "sin" => (x * std::f64::consts::TAU).sin(),
        _ => (x * std::f64::consts::TAU).cos(),
    };
    if r.is_nan() {
        return f.default_nan();
    }
    fl::output(fl::from_f64(r, f), f, m)
}

fn compare(cx: &Ectx, rest: &str, a: u64, b: u64) -> Result<bool> {
    let (pred, t) = rest.rsplit_once('_').ok_or_else(|| cx.uns("compare"))?;
    let ty = cx.sg.src[0];
    if pred == "class" {
        let f = ffmt(ty).ok_or_else(|| cx.uns("class on non-float"))?;
        // Denormal inputs are classified as denormals (no flush) — unverified.
        return Ok((b >> fl::class_bit(a, f)) & 1 != 0);
    }
    if let Some(f) = ffmt(ty) {
        let m = cx.m(f);
        let (a, b) = (fl::input(a, f, m), fl::input(b, f, m));
        let un = fl::is_nan(a, f) || fl::is_nan(b, f);
        let (x, y) = (fl::to_f64(a, f), fl::to_f64(b, f));
        return Ok(match pred {
            "f" => false,
            "lt" => x < y,
            "eq" => x == y,
            "le" => x <= y,
            "gt" => x > y,
            "lg" => !un && x != y,
            "ge" => x >= y,
            "o" => !un,
            "u" => un,
            "nge" => !(x >= y),
            "nlg" => un || x == y,
            "ngt" => !(x > y),
            "nle" => !(x <= y),
            "neq" => x != y,
            "nlt" => !(x < y),
            "tru" | "t" => true,
            _ => return Err(cx.uns("float compare predicate")),
        });
    }
    let bits = ty.bits();
    let signed = t.starts_with('i');
    let (x, y): (i128, i128) = if signed {
        (sx(a, bits) as i128, sx(b, bits) as i128)
    } else {
        ((a & mask_bits(bits)) as i128, (b & mask_bits(bits)) as i128)
    };
    Ok(match pred {
        "f" => false,
        "lt" => x < y,
        "eq" => x == y,
        "le" => x <= y,
        "gt" => x > y,
        "ne" | "lg" => x != y,
        "ge" => x >= y,
        "t" | "tru" => true,
        _ => return Err(cx.uns("integer compare predicate")),
    })
}

fn convert(cx: &Ectx, a: u64, b: u64) -> Result<u64> {
    let n = cx.i.name;
    let (mh, ms, md) = (cx.m(H), cx.m(S), cx.m(D));
    let cvt = |x: u64, from: FFmt, to: FFmt, rnd: Round| {
        let mf = cx.m(from);
        let mt = cx.m(to);
        let x = fl::input(x, from, mf);
        fl::output(fl::convert(x, from, to, rnd), to, mt)
    };
    let sat_i32 = |x: f64| -> u64 {
        if x.is_nan() { 0 } else { x.clamp(i32::MIN as f64, i32::MAX as f64) as i32 as u32 as u64 }
    };
    Ok(match n {
        "v_cvt_f32_i32" => fl::from_int(a as u32 as i32 as i128, S),
        "v_cvt_f32_u32" => fl::from_int(a as u32 as i128, S),
        "v_cvt_i32_f32" => fl::to_int(a, S, ms, true, 32),
        "v_cvt_u32_f32" => fl::to_int(a, S, ms, false, 32),
        "v_cvt_f64_i32" => fl::from_int(a as u32 as i32 as i128, D),
        "v_cvt_f64_u32" => fl::from_int(a as u32 as i128, D),
        "v_cvt_i32_f64" => fl::to_int(a, D, md, true, 32),
        "v_cvt_u32_f64" => fl::to_int(a, D, md, false, 32),
        "v_cvt_f16_f32" => cvt(a, S, H, Round::Nearest),
        "v_cvt_f32_f16" => cvt(a, H, S, Round::Nearest),
        "v_cvt_f32_f64" => cvt(a, D, S, Round::Nearest),
        "v_cvt_f64_f32" => cvt(a, S, D, Round::Nearest),
        "v_cvt_f16_u16" => fl::output(fl::from_int((a & 0xFFFF) as i128, H), H, mh),
        "v_cvt_f16_i16" => fl::output(fl::from_int(a as u16 as i16 as i128, H), H, mh),
        "v_cvt_u16_f16" => fl::to_int(a, H, mh, false, 16),
        "v_cvt_i16_f16" => fl::to_int(a, H, mh, true, 16),
        "v_cvt_rpi_i32_f32" => sat_i32((fl::to_f64(fl::input(a, S, ms), S) + 0.5).floor()),
        "v_cvt_flr_i32_f32" => sat_i32(fl::to_f64(fl::input(a, S, ms), S).floor()),
        "v_cvt_off_f32_i4" => fl::from_f64(sx(a & 0xF, 4) as f64 / 16.0, S),
        "v_cvt_f32_ubyte0" | "v_cvt_f32_ubyte1" | "v_cvt_f32_ubyte2" | "v_cvt_f32_ubyte3" => {
            let k = (n.as_bytes()[n.len() - 1] - b'0') as u64;
            fl::from_int(((a >> (8 * k)) & 0xFF) as i128, S)
        }
        "v_cvt_pkrtz_f16_f32" => cvt(a, S, H, Round::Zero) | cvt(b, S, H, Round::Zero) << 16,
        "v_pack_b32_f16" => (a & 0xFFFF) | (b & 0xFFFF) << 16,
        _ => return Err(cx.uns("conversion not implemented")),
    })
}

// ------------------------------------------------------------------------------ cross-lane

/// Relative VGPR moves indexed by M0 (RDNA2 ISA V_MOVRELS/MOVRELD/MOVRELSD/MOVRELSD_2).
fn movrel(w: &mut Wave, i: &Inst) -> Result<()> {
    if i.ext != Ext::None || i.abs != 0 || i.neg != 0 || i.clamp || i.omod != 0 || i.opsel != 0 {
        return Err(unsupported(i, "modifiers/DPP/SDWA on v_movrel*"));
    }
    let m0 = w.s[124];
    let (so, d_off) = match i.name {
        "v_movrels_b32" => (m0, 0),
        "v_movreld_b32" => (0, m0),
        "v_movrelsd_b32" => (m0, m0),
        _ => (m0 & 0x3FF, (m0 >> 16) & 0x3FF),
    };
    let dst = i.dst as u32 + d_off;
    let reads_rel = i.name != "v_movreld_b32";
    if reads_rel && i.src[0] < 256 {
        return Err(unsupported(i, "relative source must be a VGPR"));
    }
    let src = if reads_rel { (i.src[0] - 256) as u32 + so } else { 0 };
    if dst > 255 || src > 255 {
        return Err(unsupported(i, "relative VGPR index beyond v255"));
    }
    let exec = w.exec();
    let mut vals = [0u32; WAVE];
    for (lane, v) in vals.iter_mut().enumerate() {
        if (exec >> lane) & 1 != 0 {
            *v = if reads_rel { w.v[src as usize][lane] } else { raw(w, i, i.src[0], Ty::B32, lane)? as u32 };
        }
    }
    for (lane, v) in vals.iter().enumerate() {
        if (exec >> lane) & 1 != 0 {
            w.vset(dst as u16, lane, *v);
        }
    }
    Ok(())
}

fn crosslane(w: &mut Wave, i: &Inst) -> Result<()> {
    let exec = w.exec();
    match i.name {
        "v_readlane_b32" => {
            let lane = (scalar32(w, i, i.src[1])? as usize) & (w.lanes() - 1);
            if i.src[0] < 256 {
                return Err(unsupported(i, "v_readlane source must be a VGPR"));
            }
            let v = w.v[(i.src[0] - 256) as usize][lane];
            w.sset(i.dst, v);
        }
        "v_readfirstlane_b32" => {
            let lane = if exec == 0 { 0 } else { exec.trailing_zeros() as usize };
            let v = raw(w, i, i.src[0], Ty::B32, lane)? as u32;
            w.sset(i.dst, v);
        }
        "v_writelane_b32" => {
            let v = scalar32(w, i, i.src[0])?;
            let lane = (scalar32(w, i, i.src[1])? as usize) & (w.lanes() - 1);
            w.vset(i.dst, lane, v);
        }
        "v_swap_b32" => {
            if i.ext != Ext::None {
                return Err(unsupported(i, "v_swap_b32 with DPP/SDWA"));
            }
            if i.src[0] < 256 {
                return Err(unsupported(i, "v_swap_b32 source must be a VGPR"));
            }
            let s = i.src[0] - 256;
            for lane in 0..WAVE {
                if (exec >> lane) & 1 != 0 {
                    let (x, y) = (w.v[i.dst as usize][lane], w.v[s as usize][lane]);
                    w.vset(i.dst, lane, y);
                    w.vset(s, lane, x);
                }
            }
        }
        _ => {
            // v_permlane16_b32 / v_permlanex16_b32 (RDNA2 ISA; LLVM: op_sel[0] = FI,
            // op_sel[1] = BOUND_CTRL — inactive-lane handling unverified).
            if i.src[0] < 256 {
                return Err(unsupported(i, "permlane source must be a VGPR"));
            }
            if i.abs != 0 || i.neg != 0 || i.clamp || i.omod != 0 {
                return Err(unsupported(i, "modifiers on permlane"));
            }
            let s1 = scalar32(w, i, i.src[1])? as u64;
            let s2 = scalar32(w, i, i.src[2])? as u64;
            let sel = s1 | s2 << 32;
            let fi = i.opsel & 1 != 0;
            let bc = i.opsel & 2 != 0;
            let x16 = i.name == "v_permlanex16_b32";
            let src = w.v[(i.src[0] - 256) as usize];
            for lane in 0..WAVE {
                if (exec >> lane) & 1 == 0 {
                    continue;
                }
                let row = lane / 16;
                let idx = lane % 16;
                let srow = if x16 { row ^ 1 } else { row };
                let sl = srow * 16 + ((sel >> (4 * idx)) & 0xF) as usize;
                if (exec >> sl) & 1 != 0 || fi {
                    w.vset(i.dst, lane, src[sl]);
                } else if bc {
                    w.vset(i.dst, lane, 0);
                }
            }
        }
    }
    Ok(())
}

// ------------------------------------------------------------------------------ packed (VOP3P)

/// v_fma_mix_f32 / v_fma_mixlo_f16 / v_fma_mixhi_f16 (RDNA2 ISA, VOP3P): each source is an f32,
/// or with op_sel_hi[k] an f16 taken from the half op_sel[k] names and widened exactly;
/// neg[k] negates and neg_hi[k] takes the absolute value (LLVM: abs for mix ops); a fused f32
/// multiply-add; mixlo/mixhi round the result to f16 into the low/high half, the other half kept.
fn fma_mix(w: &mut Wave, i: &Inst) -> Result<()> {
    if i.ext != Ext::None {
        return Err(unsupported(i, "DPP/SDWA on v_fma_mix"));
    }
    let m = fmode(w.mode, S);
    let exec = w.exec();
    for lane in 0..WAVE {
        if (exec >> lane) & 1 == 0 {
            continue;
        }
        let mut src = [0u64; 3];
        for (k, s) in src.iter_mut().enumerate() {
            let half = (i.opsel_hi >> k) & 1 != 0;
            let mut v = if half {
                let r = raw(w, i, i.src[k], Ty::B32, lane)? as u32;
                let h = if (i.opsel >> k) & 1 != 0 { r >> 16 } else { r & 0xFFFF };
                let h = if (128..=248).contains(&i.src[k]) { raw(w, i, i.src[k], Ty::F16, lane)? as u32 & 0xFFFF } else { h };
                fl::f16_to_f32(h as u16)
            } else {
                raw(w, i, i.src[k], Ty::F32, lane)? as u32
            };
            if (i.neg_hi >> k) & 1 != 0 {
                v &= 0x7FFF_FFFF;
            }
            if (i.neg >> k) & 1 != 0 {
                v ^= 0x8000_0000;
            }
            *s = v as u64;
        }
        let r = fl::fma(src[0], src[1], src[2], S, m);
        let r = if i.clamp { fl::out_mods(r, S, m, 0, true) } else { r };
        let out = match i.name {
            "v_fma_mix_f32" => r as u32,
            name => {
                let h = fl::f32_to_f16(r as u32, fl::Round::Nearest) as u32;
                let old = w.v[i.dst as usize][lane];
                if name == "v_fma_mixlo_f16" { (old & 0xFFFF_0000) | h } else { (old & 0xFFFF) | h << 16 }
            }
        };
        w.vset(i.dst, lane, out);
    }
    Ok(())
}

fn vop3p(w: &mut Wave, i: &Inst) -> Result<()> {
    let n = i.name;
    if matches!(n, "v_fma_mix_f32" | "v_fma_mixlo_f16" | "v_fma_mixhi_f16") {
        return fma_mix(w, i);
    }
    let op = n.strip_prefix("v_pk_").ok_or_else(|| unsupported(i, "VOP3P opcode not implemented (dot)"))?;
    let float = op.ends_with("_f16");
    if float && w.mode_round() != 0 {
        return Err(unsupported(i, "non-default MODE.FP_ROUND"));
    }
    if !float && (i.neg != 0 || i.neg_hi != 0) {
        return Err(unsupported(i, "neg on integer packed op"));
    }
    if !float && i.clamp {
        return Err(unsupported(i, "clamp on integer packed op"));
    }
    if i.ext != Ext::None {
        return Err(unsupported(i, "DPP/SDWA on packed op"));
    }
    let vop2 = i.fmt == Fmt::Vop2;
    let nsrc = if vop2 { 2 } else { i.nsrc };
    let m = fmode(w.mode, H);
    let exec = w.exec();
    let known = [
        "add_f16", "mul_f16", "fma_f16", "fmac_f16", "min_f16", "max_f16", "add_u16", "add_i16", "sub_u16", "sub_i16", "mul_lo_u16",
        "lshlrev_b16", "lshrrev_b16", "ashrrev_i16", "max_i16", "min_i16", "max_u16", "min_u16", "mad_u16", "mad_i16",
    ];
    if !known.contains(&op) {
        return Err(unsupported(i, "packed opcode not implemented"));
    }
    for lane in 0..WAVE {
        if (exec >> lane) & 1 == 0 {
            continue;
        }
        let mut src = [[0u64; 2]; 3];
        for k in 0..nsrc {
            let code = i.src[k];
            let r32 = if (128..=248).contains(&code) {
                // Inline constants are replicated into both halves (unverified, see REPORT.md).
                let v = raw(w, i, code, if float { Ty::F16 } else { Ty::B16 }, lane)? & 0xFFFF;
                (v | v << 16) as u32
            } else {
                raw(w, i, code, Ty::B32, lane)? as u32
            };
            for h in 0..2 {
                let hi = if vop2 { h == 1 } else if h == 0 { (i.opsel >> k) & 1 != 0 } else { (i.opsel_hi >> k) & 1 != 0 };
                let mut v = if hi { r32 >> 16 } else { r32 & 0xFFFF } as u64;
                let ng = if vop2 { false } else if h == 0 { (i.neg >> k) & 1 != 0 } else { (i.neg_hi >> k) & 1 != 0 };
                if float && ng {
                    v ^= 0x8000;
                }
                src[k][h] = v;
            }
        }
        if op == "fmac_f16" {
            let d = w.v[i.dst as usize][lane];
            src[2] = [(d & 0xFFFF) as u64, (d >> 16) as u64];
        }
        let mut out = 0u32;
        for h in 0..2 {
            let (a, b, c) = (src[0][h], src[1][h], src[2][h]);
            let r = match op {
                "add_f16" => fl::arith2(a, b, H, m, |x, y| x + y),
                "mul_f16" => fl::arith2(a, b, H, m, |x, y| x * y),
                "fma_f16" | "fmac_f16" => fl::fma(a, b, c, H, m),
                "min_f16" => fl::minmax(a, b, H, m, false),
                "max_f16" => fl::minmax(a, b, H, m, true),
                "add_u16" | "add_i16" => a.wrapping_add(b),
                "sub_u16" | "sub_i16" => a.wrapping_sub(b),
                "mul_lo_u16" => a.wrapping_mul(b),
                "lshlrev_b16" => b << (a & 15),
                "lshrrev_b16" => b >> (a & 15),
                "ashrrev_i16" => (sx(b, 16) >> (a & 15)) as u64,
                "max_i16" => sx(a, 16).max(sx(b, 16)) as u64,
                "min_i16" => sx(a, 16).min(sx(b, 16)) as u64,
                "max_u16" => a.max(b),
                "min_u16" => a.min(b),
                "mad_u16" => a.wrapping_mul(b).wrapping_add(c),
                _ => (sx(a, 16) * sx(b, 16) + sx(c, 16)) as u64,
            };
            let r = if float && i.clamp { fl::out_mods(r, H, m, 0, true) } else { r };
            out |= ((r & 0xFFFF) as u32) << (16 * h);
        }
        w.vset(i.dst, lane, out);
    }
    Ok(())
}
