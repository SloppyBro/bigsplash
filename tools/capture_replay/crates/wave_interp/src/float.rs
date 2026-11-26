//! Bit-exact floating-point helpers.
//!
//! All rounding is done here explicitly (round-to-nearest-even unless stated) instead of relying
//! on host conversions, so the result does not depend on the host FPU or C runtime:
//! * `compose` rounds an exact `mant * 2^exp` value to f16/f32/f64 (RNE or RTZ), including
//!   subnormals and overflow.
//! * f16 arithmetic is done in f64 (exact for add/sub/mul of f16 values) and rounded once.
//! * fused multiply-add for f16/f32 uses an exact product plus two-sum and a round-to-odd
//!   intermediate, which makes the final rounding correct (Boldo & Melquiond, "Emulation of FMA
//!   and correctly rounded sums: proved algorithms using rounding to odd", IEEE TC 2008).
//! * f64 fma uses `f64::mul_add` (correctly rounded per Rust's documented contract).
//!
//! NaN policy (documented in REPORT.md, unverified on hardware): an operation with a NaN input
//! returns the first NaN operand (in source order) quieted; an invalid operation (inf-inf, 0*inf,
//! sqrt(-x)) returns the default NaN 0x7fc00000 / 0x7ff8000000000000 / 0x7e00.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FFmt {
    pub frac: u32,
    pub exp: u32,
}

pub const H: FFmt = FFmt { frac: 10, exp: 5 };
pub const S: FFmt = FFmt { frac: 23, exp: 8 };
pub const D: FFmt = FFmt { frac: 52, exp: 11 };

impl FFmt {
    pub fn bias(self) -> i32 {
        (1 << (self.exp - 1)) - 1
    }
    pub fn sign_bit(self) -> u64 {
        1u64 << (self.frac + self.exp)
    }
    pub fn exp_mask(self) -> u64 {
        ((1u64 << self.exp) - 1) << self.frac
    }
    pub fn frac_mask(self) -> u64 {
        (1u64 << self.frac) - 1
    }
    pub fn quiet_bit(self) -> u64 {
        1u64 << (self.frac - 1)
    }
    pub fn default_nan(self) -> u64 {
        self.exp_mask() | self.quiet_bit()
    }
    pub fn inf(self, neg: bool) -> u64 {
        self.exp_mask() | if neg { self.sign_bit() } else { 0 }
    }
    pub fn mask(self) -> u64 {
        if self.frac + self.exp + 1 == 64 { u64::MAX } else { (1u64 << (self.frac + self.exp + 1)) - 1 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    Zero { neg: bool },
    Inf { neg: bool },
    Nan { quiet: bool },
    /// value = (-1)^neg * mant * 2^exp, mant != 0
    Finite { neg: bool, mant: u64, exp: i32, denorm: bool },
}

pub fn classify(bits: u64, f: FFmt) -> Class {
    let neg = bits & f.sign_bit() != 0;
    let e = ((bits & f.exp_mask()) >> f.frac) as i32;
    let m = bits & f.frac_mask();
    let emax = (1 << f.exp) - 1;
    if e == emax {
        if m == 0 { Class::Inf { neg } } else { Class::Nan { quiet: m & f.quiet_bit() != 0 } }
    } else if e == 0 {
        if m == 0 {
            Class::Zero { neg }
        } else {
            Class::Finite { neg, mant: m, exp: 1 - f.bias() - f.frac as i32, denorm: true }
        }
    } else {
        Class::Finite { neg, mant: m | (1u64 << f.frac), exp: e - f.bias() - f.frac as i32, denorm: false }
    }
}

pub fn is_nan(bits: u64, f: FFmt) -> bool {
    matches!(classify(bits, f), Class::Nan { .. })
}
pub fn is_snan(bits: u64, f: FFmt) -> bool {
    matches!(classify(bits, f), Class::Nan { quiet: false })
}
pub fn is_denorm(bits: u64, f: FFmt) -> bool {
    matches!(classify(bits, f), Class::Finite { denorm: true, .. })
}
pub fn quiet(bits: u64, f: FFmt) -> u64 {
    bits | f.quiet_bit()
}
/// Denormal flushed to a signed zero.
pub fn flush(bits: u64, f: FFmt) -> u64 {
    if is_denorm(bits, f) { bits & f.sign_bit() } else { bits }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Round {
    Nearest,
    Zero,
}

/// Round `(-1)^neg * mant * 2^exp` (exact; `sticky` = there are further nonzero bits below
/// `mant`'s LSB) into format `f`.
pub fn compose(neg: bool, mant: u128, exp: i32, sticky: bool, f: FFmt, rnd: Round) -> u64 {
    let sign = if neg { f.sign_bit() } else { 0 };
    if mant == 0 {
        return sign;
    }
    let p = f.frac as i32 + 1;
    // normalise: position of MSB
    let msb = 127 - mant.leading_zeros() as i32;
    // unbiased exponent of the value: value = 1.xxx * 2^(msb + exp)
    let e_val = msb + exp;
    let emin = 1 - f.bias();
    // target LSB exponent
    let lsb_exp = if e_val < emin { emin - (p - 1) } else { e_val - (p - 1) };
    let shift = lsb_exp - exp; // bits to drop from mant
    let (mut q, round_bit, mut st) = if shift <= 0 {
        ((mant << (-shift) as u32) as u128, false, false)
    } else if shift >= 128 {
        (0u128, false, true)
    } else {
        let q = mant >> shift as u32;
        let rem = mant & ((1u128 << shift as u32) - 1);
        let half = 1u128 << (shift as u32 - 1);
        (q, rem & half != 0, rem & (half - 1) != 0)
    };
    st |= sticky;
    let mut lsb_e = lsb_exp;
    let inc = match rnd {
        Round::Nearest => round_bit && (st || q & 1 != 0),
        Round::Zero => false,
    };
    if inc {
        q += 1;
        if q >> p != 0 {
            q >>= 1;
            lsb_e += 1;
        }
    }
    // q now has at most p bits
    if q == 0 {
        return sign;
    }
    let qmsb = 127 - q.leading_zeros() as i32;
    let e_res = qmsb + lsb_e;
    if e_res > f.bias() {
        return match rnd {
            Round::Nearest => f.inf(neg),
            Round::Zero => sign | (f.exp_mask() - (1u64 << f.frac)) | f.frac_mask(),
        };
    }
    if qmsb < p - 1 {
        // subnormal (lsb_e == emin - (p-1))
        sign | q as u64
    } else {
        let be = (e_res + f.bias()) as u64;
        sign | (be << f.frac) | (q as u64 & f.frac_mask())
    }
}

/// Convert between formats (exact or RNE/RTZ). NaNs: payload kept as far as it fits, quieted.
pub fn convert(bits: u64, from: FFmt, to: FFmt, rnd: Round) -> u64 {
    match classify(bits, from) {
        Class::Zero { neg } => if neg { to.sign_bit() } else { 0 },
        Class::Inf { neg } => to.inf(neg),
        Class::Nan { .. } => {
            let neg = bits & from.sign_bit() != 0;
            let payload = bits & from.frac_mask();
            let p = if to.frac >= from.frac { payload << (to.frac - from.frac) } else { payload >> (from.frac - to.frac) };
            (if neg { to.sign_bit() } else { 0 }) | to.exp_mask() | p | to.quiet_bit()
        }
        Class::Finite { neg, mant, exp, .. } => compose(neg, mant as u128, exp, false, to, rnd),
    }
}

pub fn f16_to_f64(h: u16) -> f64 {
    f64::from_bits(convert(h as u64, H, D, Round::Nearest))
}
pub fn f64_to_f16(x: f64) -> u16 {
    convert(x.to_bits(), D, H, Round::Nearest) as u16
}
pub fn f32_to_f16(x: u32, rnd: Round) -> u16 {
    convert(x as u64, S, H, rnd) as u16
}
pub fn f16_to_f32(h: u16) -> u32 {
    convert(h as u64, H, S, Round::Nearest) as u32
}
pub fn f64_to_f32(x: u64) -> u32 {
    convert(x, D, S, Round::Nearest) as u32
}

/// Round an f64 value that carries a round-to-odd sticky bit into the narrower format.
fn round_odd_f64(s: f64, e: f64) -> f64 {
    if e == 0.0 || !s.is_finite() {
        return s;
    }
    let b = s.to_bits();
    if b & 1 == 1 {
        return s;
    }
    // move one ulp toward the exact value so that the LSB becomes 1 (round to odd)
    let toward_up = (e > 0.0) == (s > 0.0) || s == 0.0;
    let nb = if s == 0.0 {
        if e > 0.0 { 1 } else { 0x8000_0000_0000_0001 }
    } else if toward_up {
        b + 1
    } else {
        b - 1
    };
    f64::from_bits(nb)
}

/// Exactly rounded a*b+c for formats with <= 24-bit significands, via f64 round-to-odd.
pub fn fma_narrow(a: u64, b: u64, c: u64, f: FFmt) -> u64 {
    let to64 = |x: u64| f64::from_bits(convert(x, f, D, Round::Nearest));
    let (x, y, z) = (to64(a), to64(b), to64(c));
    let p = x * y; // exact: <= 48 significant bits, exponent range fits
    let s = p + z;
    if !s.is_finite() || p.is_nan() {
        return convert(s.to_bits(), D, f, Round::Nearest);
    }
    // two-sum error term
    let bb = s - p;
    let e = (p - (s - bb)) + (z - bb);
    if s == 0.0 && e == 0.0 {
        // exact zero: sign per IEEE (x*y + z with RNE)
        return convert(s.to_bits(), D, f, Round::Nearest);
    }
    convert(round_odd_f64(s, e).to_bits(), D, f, Round::Nearest)
}

/// Mode-dependent behaviour of one VALU operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FMode {
    pub flush_in: bool,
    pub flush_out: bool,
    pub ieee: bool,
    pub dx10_clamp: bool,
}

/// Apply abs/neg source modifiers (float operands only).
pub fn modifiers(bits: u64, f: FFmt, abs: bool, neg: bool) -> u64 {
    let mut b = bits;
    if abs {
        b &= !f.sign_bit();
    }
    if neg {
        b ^= f.sign_bit();
    }
    b
}

/// Prepare a float input: denormal flush per mode.
pub fn input(bits: u64, f: FFmt, m: FMode) -> u64 {
    if m.flush_in { flush(bits, f) } else { bits }
}

pub fn output(bits: u64, f: FFmt, m: FMode) -> u64 {
    if m.flush_out { flush(bits, f) } else { bits }
}

/// First NaN operand quieted, if any.
pub fn nan_prop(ops: &[u64], f: FFmt) -> Option<u64> {
    ops.iter().find(|&&x| is_nan(x, f)).map(|&x| quiet(x, f))
}

/// Replace a host NaN result by the default NaN (inputs were not NaN, so it is an invalid op).
pub fn canon(bits: u64, f: FFmt) -> u64 {
    if is_nan(bits, f) { f.default_nan() } else { bits }
}

fn sign_of(bits: u64, f: FFmt) -> bool {
    bits & f.sign_bit() != 0
}

/// Total order for non-NaN values with -0 < +0.
pub fn lt_signed_zero(a: u64, b: u64, f: FFmt) -> bool {
    let (x, y) = (to_f64(a, f), to_f64(b, f));
    if x == y { sign_of(a, f) && !sign_of(b, f) } else { x < y }
}

pub fn to_f64(bits: u64, f: FFmt) -> f64 {
    if f == D { f64::from_bits(bits) } else { f64::from_bits(convert(bits, f, D, Round::Nearest)) }
}

/// Exact conversion back from an f64 known to be representable or to be rounded once (RNE).
pub fn from_f64(x: f64, f: FFmt) -> u64 {
    if f == D { x.to_bits() } else { convert(x.to_bits(), D, f, Round::Nearest) }
}

/// v_min/v_max: IEEE mode follows IEEE 754-2008 minNum/maxNum with sNaN -> qNaN; non-IEEE mode
/// returns the non-NaN operand. -0 is ordered below +0 (unverified on hardware).
pub fn minmax(a: u64, b: u64, f: FFmt, m: FMode, max: bool) -> u64 {
    let (a, b) = (input(a, f, m), input(b, f, m));
    let (an, bn) = (is_nan(a, f), is_nan(b, f));
    if m.ieee && (is_snan(a, f) || is_snan(b, f)) {
        return if is_snan(a, f) { quiet(a, f) } else { quiet(b, f) };
    }
    let r = match (an, bn) {
        (true, true) => quiet(a, f),
        (true, false) => b,
        (false, true) => a,
        _ => {
            let a_lt_b = lt_signed_zero(a, b, f);
            if max { if a_lt_b { b } else { a } } else if a_lt_b { a } else { b }
        }
    };
    output(r, f, m)
}

/// Binary arithmetic computed in f64 and rounded once into `f`. Exact for add/sub/mul when the
/// operands are f16/f32 (a sum/product of two such values fits in 53 bits), so the single final
/// rounding is the correct IEEE rounding. For f64 the host operation is used directly.
pub fn arith2(a: u64, b: u64, f: FFmt, m: FMode, op: fn(f64, f64) -> f64) -> u64 {
    let (a, b) = (input(a, f, m), input(b, f, m));
    if let Some(n) = nan_prop(&[a, b], f) {
        return n;
    }
    let r = op(to_f64(a, f), to_f64(b, f));
    if r.is_nan() {
        return f.default_nan();
    }
    output(from_f64(r, f), f, m)
}

pub fn fma(a: u64, b: u64, c: u64, f: FFmt, m: FMode) -> u64 {
    let (a, b, c) = (input(a, f, m), input(b, f, m), input(c, f, m));
    if let Some(n) = nan_prop(&[a, b, c], f) {
        return n;
    }
    let r = if f == D {
        f64::from_bits(a).mul_add(f64::from_bits(b), f64::from_bits(c)).to_bits()
    } else {
        fma_narrow(a, b, c, f)
    };
    output(canon(r, f), f, m)
}

/// Correctly rounded division (f32/f16 via f64 is exact enough: a 53-bit quotient of 24-bit
/// operands rounds correctly to 24 bits, since double rounding is innocuous for p >= 2q+2).
pub fn div(a: u64, b: u64, f: FFmt, m: FMode) -> u64 {
    arith2(a, b, f, m, |x, y| x / y)
}

pub fn sqrt(a: u64, f: FFmt, m: FMode) -> u64 {
    let a = input(a, f, m);
    if let Some(n) = nan_prop(&[a], f) {
        return n;
    }
    let r = to_f64(a, f).sqrt();
    if r.is_nan() {
        return f.default_nan();
    }
    output(from_f64(r, f), f, m)
}

/// Integer-valued rounding (trunc/floor/ceil/rndne) — exact.
pub fn round_int(a: u64, f: FFmt, m: FMode, kind: u8) -> u64 {
    let a = input(a, f, m);
    if let Some(n) = nan_prop(&[a], f) {
        return n;
    }
    let x = to_f64(a, f);
    let r = match kind {
        0 => x.trunc(),
        1 => x.floor(),
        2 => x.ceil(),
        _ => {
            let r = x.round();
            if (r - x).abs() == 0.5 { 2.0 * (x / 2.0).round_ties_even_compat() } else { r }
        }
    };
    // keep the sign of zero results (e.g. trunc(-0.3) = -0)
    let r = if r == 0.0 && x.is_sign_negative() { -0.0 } else { r };
    output(from_f64(r, f), f, m)
}

trait TiesEven {
    fn round_ties_even_compat(self) -> f64;
}
impl TiesEven for f64 {
    fn round_ties_even_compat(self) -> f64 {
        self.round_ties_even()
    }
}

/// x * 2^n, exact single rounding.
pub fn ldexp(a: u64, n: i32, f: FFmt, m: FMode) -> u64 {
    let a = input(a, f, m);
    match classify(a, f) {
        Class::Nan { .. } => quiet(a, f),
        Class::Zero { .. } | Class::Inf { .. } => a,
        Class::Finite { neg, mant, exp, .. } => {
            let e = (exp as i64 + n as i64).clamp(-4000, 4000) as i32;
            output(compose(neg, mant as u128, e, false, f, Round::Nearest), f, m)
        }
    }
}

/// frexp mantissa in [0.5, 1) with the input's sign; inf/NaN return the input (NaN quieted).
pub fn frexp_mant(a: u64, f: FFmt, m: FMode) -> u64 {
    let a = input(a, f, m);
    match classify(a, f) {
        Class::Nan { .. } => quiet(a, f),
        Class::Zero { .. } | Class::Inf { .. } => a,
        Class::Finite { neg, mant, .. } => {
            let msb = 63 - mant.leading_zeros() as i32;
            compose(neg, mant as u128, -msb - 1, false, f, Round::Nearest)
        }
    }
}

pub fn frexp_exp(a: u64, f: FFmt, m: FMode) -> i32 {
    let a = input(a, f, m);
    match classify(a, f) {
        Class::Finite { mant, exp, .. } => {
            let msb = 63 - mant.leading_zeros() as i32;
            msb + exp + 1
        }
        _ => 0,
    }
}

/// v_cmp_class mask bits: 0 sNaN, 1 qNaN, 2 -inf, 3 -normal, 4 -denorm, 5 -0, 6 +0,
/// 7 +denorm, 8 +normal, 9 +inf (LLVM SIInstrInfo / RDNA2 ISA "V_CMP_CLASS").
pub fn class_bit(a: u64, f: FFmt) -> u32 {
    match classify(a, f) {
        Class::Nan { quiet: false } => 0,
        Class::Nan { quiet: true } => 1,
        Class::Inf { neg: true } => 2,
        Class::Finite { neg: true, denorm: false, .. } => 3,
        Class::Finite { neg: true, denorm: true, .. } => 4,
        Class::Zero { neg: true } => 5,
        Class::Zero { neg: false } => 6,
        Class::Finite { neg: false, denorm: true, .. } => 7,
        Class::Finite { neg: false, denorm: false, .. } => 8,
        Class::Inf { neg: false } => 9,
    }
}

/// Float -> integer conversion, truncating toward zero, saturating; NaN -> 0.
pub fn to_int(a: u64, f: FFmt, m: FMode, signed: bool, bits: u32) -> u64 {
    let x = to_f64(input(a, f, m), f);
    if x.is_nan() {
        return 0;
    }
    let t = x.trunc();
    if signed {
        let lo = -(2f64.powi(bits as i32 - 1));
        let hi = 2f64.powi(bits as i32 - 1) - 1.0;
        let v = t.clamp(lo, hi) as i64;
        (v as u64) & if bits == 64 { u64::MAX } else { (1u64 << bits) - 1 }
    } else {
        let hi = 2f64.powi(bits as i32) - 1.0;
        t.clamp(0.0, hi) as u64
    }
}

/// Integer -> float, RNE.
pub fn from_int(v: i128, f: FFmt) -> u64 {
    if v == 0 {
        return 0;
    }
    compose(v < 0, v.unsigned_abs(), 0, false, f, Round::Nearest)
}

/// Output modifiers: omod (1: *2, 2: *4, 3: /2) then clamp to [0,1]. Clamp maps NaN to 0 when
/// DX10_CLAMP is set (RDNA2 ISA, MODE.DX10_CLAMP), otherwise passes it through.
pub fn out_mods(bits: u64, f: FFmt, m: FMode, omod: u8, clamp: bool) -> u64 {
    let mut r = bits;
    if omod != 0 && !is_nan(r, f) {
        let k = match omod {
            1 => 1,
            2 => 2,
            _ => -1,
        };
        r = ldexp(r, k, f, FMode { flush_in: false, ..m });
        r = output(r, f, m);
    }
    if clamp {
        if is_nan(r, f) {
            r = if m.dx10_clamp { 0 } else { r };
        } else {
            let x = to_f64(r, f);
            if x < 0.0 || (x == 0.0 && sign_of(r, f)) {
                r = 0;
            } else if x > 1.0 {
                r = from_f64(1.0, f);
            }
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    const M: FMode = FMode { flush_in: false, flush_out: false, ieee: true, dx10_clamp: true };

    #[test]
    fn f16_conversions() {
        // IEEE 754 binary16 reference values.
        assert_eq!(f32_to_f16(1.0f32.to_bits(), Round::Nearest), 0x3c00);
        assert_eq!(f32_to_f16(65504.0f32.to_bits(), Round::Nearest), 0x7bff);
        assert_eq!(f32_to_f16(65520.0f32.to_bits(), Round::Nearest), 0x7c00); // rounds to inf
        assert_eq!(f32_to_f16(65520.0f32.to_bits(), Round::Zero), 0x7bff);
        assert_eq!(f32_to_f16(5.960464477539063e-8f32.to_bits(), Round::Nearest), 0x0001); // min subnormal
        assert_eq!(f32_to_f16(2.98e-8f32.to_bits(), Round::Nearest), 0x0000); // below half -> 0
        assert_eq!(f32_to_f16(1.0009765625f32.to_bits(), Round::Nearest), 0x3c01);
        assert_eq!(f32_to_f16(1.00048828125f32.to_bits(), Round::Nearest), 0x3c00); // tie -> even
        assert_eq!(f16_to_f32(0x0001), 5.960464477539063e-8f32.to_bits());
        assert_eq!(f16_to_f32(0xfc00), f32::NEG_INFINITY.to_bits());
        for h in 0..=0xffffu32 {
            let h = h as u16;
            if is_nan(h as u64, H) {
                continue;
            }
            assert_eq!(f64_to_f16(f16_to_f64(h)), h);
        }
    }

    #[test]
    fn compose_matches_host_casts() {
        let mut x: u64 = 0x1234_5678_9abc_def1;
        for _ in 0..20000 {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            let d = f64::from_bits(x);
            if d.is_nan() {
                continue;
            }
            assert_eq!(f64_to_f32(x), (d as f32).to_bits(), "{d:e}");
        }
    }

    #[test]
    fn fma_double_rounding_case() {
        // a*b+c where naive f64-then-f32 double rounding is wrong:
        // a = 1+2^-23, b = 1+2^-23 -> a*b = 1 + 2^-22 + 2^-46; c = -2^-24 ... checked against
        // host f32::mul_add (correctly rounded fmaf).
        let cases = [(1.0000001f32, 1.0000001f32, -1.0f32), (3.4028235e38, 2.0, -3.4028235e38), (1e-30, 1e-10, 1e-45)];
        for (a, b, c) in cases {
            let r = fma(a.to_bits() as u64, b.to_bits() as u64, c.to_bits() as u64, S, M) as u32;
            assert_eq!(r, a.mul_add(b, c).to_bits(), "{a} {b} {c}");
        }
        let mut x: u64 = 99;
        for _ in 0..20000 {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            let (a, b, c) = (x as u32, (x >> 21) as u32 ^ 0x5555_1234, (x >> 32) as u32);
            let (fa, fb, fc) = (f32::from_bits(a), f32::from_bits(b), f32::from_bits(c));
            if fa.is_nan() || fb.is_nan() || fc.is_nan() {
                continue;
            }
            let host = fa.mul_add(fb, fc);
            let r = fma(a as u64, b as u64, c as u64, S, M) as u32;
            if host.is_nan() {
                assert_eq!(r, 0x7fc00000);
            } else {
                assert_eq!(r, host.to_bits(), "{fa:e} {fb:e} {fc:e}");
            }
        }
    }

    #[test]
    fn minmax_rules() {
        let qnan = 0x7fc00001u64;
        let snan = 0x7f800001u64;
        let one = 1.0f32.to_bits() as u64;
        assert_eq!(minmax(qnan, one, S, M, false), one);
        assert_eq!(minmax(snan, one, S, M, false), 0x7fc00001);
        assert_eq!(minmax(snan, one, S, FMode { ieee: false, ..M }, false), one);
        assert_eq!(minmax(0x8000_0000, 0, S, M, false), 0x8000_0000);
        assert_eq!(minmax(0x8000_0000, 0, S, M, true), 0);
    }

    #[test]
    fn misc() {
        assert_eq!(ldexp(1.5f32.to_bits() as u64, 3, S, M), 12.0f32.to_bits() as u64);
        assert_eq!(ldexp(1.0f32.to_bits() as u64, -149, S, M), 1);
        assert_eq!(ldexp(1.5f32.to_bits() as u64, -149, S, M), 2); // 1.5 ulp -> tie to even 2
        assert_eq!(frexp_exp(8.0f32.to_bits() as u64, S, M), 4);
        assert_eq!(frexp_mant(8.0f32.to_bits() as u64, S, M), 0.5f32.to_bits() as u64);
        assert_eq!(round_int(2.5f32.to_bits() as u64, S, M, 3), 2.0f32.to_bits() as u64);
        assert_eq!(round_int(3.5f32.to_bits() as u64, S, M, 3), 4.0f32.to_bits() as u64);
        assert_eq!(round_int((-0.3f32).to_bits() as u64, S, M, 0), 0x8000_0000);
        assert_eq!(to_int((-1.5f32).to_bits() as u64, S, M, false, 32), 0);
        assert_eq!(to_int(3e9f32.to_bits() as u64, S, M, true, 32), 0x7fff_ffff);
        assert_eq!(to_int(f32::NAN.to_bits() as u64, S, M, true, 32), 0);
        assert_eq!(from_int(16777217, S), 16777216.0f32.to_bits() as u64);
        assert_eq!(class_bit(0x0000_0001, S), 7);
        assert_eq!(arith2(f32::INFINITY.to_bits() as u64, f32::NEG_INFINITY.to_bits() as u64, S, M, |a, b| a + b), 0x7fc00000);
        let ftz = FMode { flush_in: true, flush_out: true, ..M };
        assert_eq!(arith2(1, 0, S, ftz, |a, b| a + b), 0);
        assert_eq!(arith2(1, 0, S, M, |a, b| a + b), 1);
    }
}
