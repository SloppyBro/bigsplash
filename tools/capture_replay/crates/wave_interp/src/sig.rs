//! Operand types of VALU/SALU instructions, derived from the mnemonic (the LLVM AMDGPU naming
//! convention `v_<op>_<type>` / `v_cvt_<dst>_<src>`) plus an explicit exception table. Types
//! decide register width (16/32-bit values live in one 32-bit register, 64-bit in a pair), how a
//! 32-bit literal is extended to 64 bits (LLVM `AMDGPUOperandSyntax`, "Conversion of Integer
//! Values": i64 sign-extends, u64/b64 zero-extend, f64 uses the literal as the high half), which
//! inline float constant encoding applies, and whether abs/neg/clamp/omod are float modifiers.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ty {
    None,
    B16,
    F16,
    I16,
    U16,
    B32,
    F32,
    I32,
    U32,
    B64,
    F64,
    I64,
    U64,
    /// A lane mask (VCC or an SGPR pair in wave64).
    Mask,
}

impl Ty {
    pub fn bits(self) -> u32 {
        match self {
            Ty::None => 0,
            Ty::B16 | Ty::F16 | Ty::I16 | Ty::U16 => 16,
            Ty::B32 | Ty::F32 | Ty::I32 | Ty::U32 => 32,
            Ty::B64 | Ty::F64 | Ty::I64 | Ty::U64 | Ty::Mask => 64,
        }
    }
    pub fn is_float(self) -> bool {
        matches!(self, Ty::F16 | Ty::F32 | Ty::F64)
    }
    pub fn is_64(self) -> bool {
        self.bits() == 64
    }
    pub fn is_16(self) -> bool {
        self.bits() == 16
    }
    fn from_suffix(s: &str) -> Option<Ty> {
        Some(match s {
            "f16" => Ty::F16,
            "f32" => Ty::F32,
            "f64" => Ty::F64,
            "b16" => Ty::B16,
            "i16" => Ty::I16,
            "u16" => Ty::U16,
            "b32" => Ty::B32,
            "i32" | "i24" => Ty::I32,
            "u32" | "u24" | "u8" => Ty::U32,
            "b64" => Ty::B64,
            "i64" => Ty::I64,
            "u64" => Ty::U64,
            _ => return Option::None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sig {
    pub dst: Ty,
    pub src: [Ty; 3],
}

const fn sig(dst: Ty, a: Ty, b: Ty, c: Ty) -> Sig {
    Sig { dst, src: [a, b, c] }
}

use Ty::*;

/// Operand types of a VALU instruction (VOP1/VOP2/VOPC/VOP3/VOP3P mnemonic).
pub fn valu_sig(name: &str) -> Sig {
    let n = name;
    let s = match n {
        "v_nop" => sig(None, None, None, None),
        "v_readfirstlane_b32" => sig(B32, B32, None, None),
        "v_readlane_b32" | "v_writelane_b32" => sig(B32, B32, U32, None),
        "v_cndmask_b32" => sig(F32, F32, F32, Mask),
        "v_add_co_u32" | "v_sub_co_u32" | "v_subrev_co_u32" => sig(U32, U32, U32, None),
        "v_add_co_ci_u32" | "v_sub_co_ci_u32" | "v_subrev_co_ci_u32" => sig(U32, U32, U32, Mask),
        "v_lshlrev_b64" | "v_lshrrev_b64" => sig(B64, U32, B64, None),
        "v_ashrrev_i64" => sig(I64, U32, I64, None),
        "v_mad_u64_u32" => sig(U64, U32, U32, U64),
        "v_mad_i64_i32" => sig(I64, I32, I32, I64),
        "v_mad_u32_u16" => sig(U32, U16, U16, U32),
        "v_mad_i32_i16" => sig(I32, I16, I16, I32),
        "v_ldexp_f32" => sig(F32, F32, I32, None),
        "v_ldexp_f64" => sig(F64, F64, I32, None),
        "v_ldexp_f16" => sig(F16, F16, I16, None),
        "v_trig_preop_f64" => sig(F64, F64, U32, None),
        "v_cvt_pkrtz_f16_f32" | "v_cvt_pknorm_i16_f32" | "v_cvt_pknorm_u16_f32" => sig(B32, F32, F32, None),
        "v_cvt_pknorm_i16_f16" | "v_cvt_pknorm_u16_f16" | "v_pack_b32_f16" => sig(B32, F16, F16, None),
        "v_cvt_pk_u16_u32" => sig(B32, U32, U32, None),
        "v_cvt_pk_i16_i32" => sig(B32, I32, I32, None),
        "v_cvt_pk_u8_f32" => sig(B32, F32, U32, U32),
        "v_cvt_f32_ubyte0" | "v_cvt_f32_ubyte1" | "v_cvt_f32_ubyte2" | "v_cvt_f32_ubyte3" | "v_cvt_off_f32_i4" => {
            sig(F32, U32, None, None)
        }
        "v_frexp_exp_i32_f64" => sig(I32, F64, None, None),
        "v_frexp_exp_i32_f32" => sig(I32, F32, None, None),
        "v_frexp_exp_i16_f16" => sig(I16, F16, None, None),
        "v_bcnt_u32_b32" | "v_mbcnt_lo_u32_b32" | "v_mbcnt_hi_u32_b32" => sig(U32, B32, U32, None),
        "v_sat_pk_u8_i16" => sig(B16, B32, None, None),
        "v_permlane16_b32" | "v_permlanex16_b32" => sig(B32, B32, U32, U32),
        "v_alignbit_b32" | "v_alignbyte_b32" => sig(B32, B32, B32, U32),
        "v_bfe_u32" | "v_bfe_i32" => sig(if n.ends_with("i32") { I32 } else { U32 }, B32, U32, U32),
        "v_cvt_f16_u16" => sig(F16, U16, None, None),
        "v_cvt_f16_i16" => sig(F16, I16, None, None),
        "v_cvt_u16_f16" => sig(U16, F16, None, None),
        "v_cvt_i16_f16" => sig(I16, F16, None, None),
        "v_lerp_u8" | "v_sad_u8" | "v_sad_hi_u8" | "v_msad_u8" | "v_sad_u16" | "v_sad_u32" => sig(U32, U32, U32, U32),
        "v_pk_fmac_f16" => sig(B32, B32, B32, None),
        _ => {
            if let Some(rest) = n.strip_prefix("v_cmp_class_").or_else(|| n.strip_prefix("v_cmpx_class_")) {
                let t = Ty::from_suffix(rest).unwrap_or(B32);
                return sig(Mask, t, U32, None);
            }
            if n.starts_with("v_cmp_") || n.starts_with("v_cmpx_") {
                let t = Ty::from_suffix(n.rsplit('_').next().unwrap()).unwrap_or(B32);
                return sig(Mask, t, t, None);
            }
            if n.starts_with("v_pk_") || n.starts_with("v_dot") || n.starts_with("v_fma_mix") {
                return sig(B32, B32, B32, B32);
            }
            if n.starts_with("v_cvt_") {
                let mut it = n.rsplit('_');
                let s = it.next().and_then(Ty::from_suffix);
                let d = it.next().and_then(Ty::from_suffix);
                if let (Some(d), Some(s)) = (d, s) {
                    return sig(d, s, None, None);
                }
            }
            let t = Ty::from_suffix(n.rsplit('_').next().unwrap()).unwrap_or(B32);
            sig(t, t, t, t)
        }
    };
    s
}

/// Number of explicit source operands of a VOP3-only instruction (VOP3 opcode >= 0x140 that has
/// no VOP1/VOP2/VOPC form).
pub fn vop3_only_arity(name: &str) -> usize {
    const THREE: &[&str] = &[
        "v_fma_legacy_f32", "v_mad_f32", "v_mad_i32_i24", "v_mad_u32_u24", "v_cubeid_f32", "v_cubesc_f32",
        "v_cubetc_f32", "v_cubema_f32", "v_bfe_u32", "v_bfe_i32", "v_bfi_b32", "v_fma_f32", "v_fma_f64",
        "v_lerp_u8", "v_alignbit_b32", "v_alignbyte_b32", "v_min3_f32", "v_min3_i32", "v_min3_u32",
        "v_max3_f32", "v_max3_i32", "v_max3_u32", "v_med3_f32", "v_med3_i32", "v_med3_u32", "v_sad_u8",
        "v_sad_hi_u8", "v_sad_u16", "v_sad_u32", "v_cvt_pk_u8_f32", "v_div_fixup_f32", "v_div_fixup_f64",
        "v_div_scale_f32", "v_div_scale_f64", "v_div_fmas_f32", "v_div_fmas_f64", "v_msad_u8",
        "v_qsad_pk_u16_u8", "v_mqsad_pk_u16_u8", "v_mqsad_u32_u8", "v_mad_u64_u32", "v_mad_i64_i32",
        "v_xor3_b32", "v_mad_u16", "v_interp_p1ll_f16", "v_interp_p1lv_f16", "v_perm_b32", "v_xad_u32",
        "v_lshl_add_u32", "v_add_lshl_u32", "v_fma_f16", "v_min3_f16", "v_min3_i16", "v_min3_u16",
        "v_max3_f16", "v_max3_i16", "v_max3_u16", "v_med3_f16", "v_med3_i16", "v_med3_u16",
        "v_interp_p2_f16", "v_mad_i16", "v_div_fixup_f16", "v_add3_u32", "v_lshl_or_b32", "v_and_or_b32",
        "v_or3_b32", "v_mad_u32_u16", "v_mad_i32_i16", "v_permlane16_b32", "v_permlanex16_b32",
    ];
    if THREE.contains(&name) { 3 } else { 2 }
}

/// VOP3P arity.
pub fn vop3p_arity(name: &str) -> usize {
    match name {
        "v_pk_mad_i16" | "v_pk_mad_u16" | "v_pk_fma_f16" | "v_fma_mix_f32" | "v_fma_mixlo_f16" | "v_fma_mixhi_f16" => 3,
        n if n.starts_with("v_dot") => 3,
        _ => 2,
    }
}

/// VOP3b instructions (scalar destination field instead of abs/op_sel).
pub fn is_vop3b(name: &str) -> bool {
    matches!(
        name,
        "v_add_co_u32"
            | "v_sub_co_u32"
            | "v_subrev_co_u32"
            | "v_add_co_ci_u32"
            | "v_sub_co_ci_u32"
            | "v_subrev_co_ci_u32"
            | "v_div_scale_f32"
            | "v_div_scale_f64"
            | "v_mad_u64_u32"
            | "v_mad_i64_i32"
    )
}

/// Widths (in dwords) of SALU destination and sources: (dst, src0, src1).
pub fn salu_widths(name: &str) -> (u32, u32, u32) {
    match name {
        "s_lshl_b64" | "s_lshr_b64" | "s_ashr_i64" | "s_bfe_u64" | "s_bfe_i64" => (2, 2, 1),
        "s_bfm_b64" => (2, 1, 1),
        "s_bcnt0_i32_b64" | "s_bcnt1_i32_b64" | "s_ff0_i32_b64" | "s_ff1_i32_b64" | "s_flbit_i32_b64"
        | "s_flbit_i32_i64" => (1, 2, 0),
        "s_bitset0_b64" | "s_bitset1_b64" | "s_bitreplicate_b64_b32" => (2, 1, 0),
        "s_bitcmp0_b64" | "s_bitcmp1_b64" => (0, 2, 1),
        "s_cmp_eq_u64" | "s_cmp_lg_u64" => (0, 2, 2),
        "s_getpc_b64" => (2, 0, 0),
        "s_setpc_b64" => (0, 2, 0),
        "s_swappc_b64" => (2, 2, 0),
        "s_quadmask_b64" => (2, 2, 0),
        n if n.ends_with("_b64") || n.ends_with("_u64") || n.ends_with("_i64") => (2, 2, 2),
        _ => (1, 1, 1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signatures() {
        assert_eq!(valu_sig("v_add_f32"), sig(F32, F32, F32, F32));
        assert_eq!(valu_sig("v_cvt_f32_f16").dst, F32);
        assert_eq!(valu_sig("v_cvt_f32_f16").src[0], F16);
        assert_eq!(valu_sig("v_cvt_rpi_i32_f32"), sig(I32, F32, None, None));
        assert_eq!(valu_sig("v_cmp_lt_i64").src[0], I64);
        assert_eq!(valu_sig("v_cmp_class_f64").src, [F64, U32, None]);
        assert_eq!(valu_sig("v_mul_u32_u24").dst, U32);
        assert_eq!(salu_widths("s_lshl_b64"), (2, 2, 1));
        assert_eq!(vop3_only_arity("v_mul_lo_u32"), 2);
        assert_eq!(vop3_only_arity("v_med3_f32"), 3);
    }
}
