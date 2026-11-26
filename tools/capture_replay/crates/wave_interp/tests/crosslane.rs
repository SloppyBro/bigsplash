//! Property tests for cross-lane operations: random data, random EXEC masks and random control
//! fields, compared against small independent models written from the RDNA2 ISA text
//! ("Data Parallel Processing", "DS_SWIZZLE_B32", "DS_PERMUTE/BPERMUTE", "V_READLANE_B32") and
//! LLVM's AMDGPUModifierSyntax documentation of DPP16/DPP8.
//!
//! Instructions are hand-encoded (field layouts from LLVM SIInstrFormats / VOP1/DS/VOP3/SOP1
//! TableGen, opcodes from Mesa aco_opcodes.py); every test asserts that the decoder names the
//! encoded word as intended so an encoding slip cannot silently test the wrong opcode.

use wave_interp::decode::decode;
use wave_interp::exec::{Config, Ctx, Program, Wave, step};
use wave_interp::mem::VecMemory;

const ENDPGM: u32 = 0xBF81_0000;

struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let x = self.0;
        x ^ (x >> 29)
    }
    fn u32(&mut self) -> u32 {
        (self.next() >> 16) as u32
    }
    fn exec(&mut self) -> u64 {
        // Mix dense, sparse and full masks.
        match self.next() % 4 {
            0 => u64::MAX,
            1 => self.next() & self.next(),
            _ => self.next() | 1,
        }
    }
}

fn expect_name(words: &[u32], name: &str) {
    let i = decode(words, 0).expect("decode");
    assert_eq!(i.name, name, "encoding of {name} decodes as {}", i.name);
}

/// Run `code` (one instruction, followed by s_endpgm) on a single wave.
fn run(code: &[u32], exec: u64, setup: impl FnOnce(&mut Wave)) -> Wave {
    let mut words = code.to_vec();
    words.push(ENDPGM);
    let mut prog = Program::new(words);
    let mut w = Wave::new(0);
    setup(&mut w);
    w.set_exec(exec);
    let mut mem = VecMemory::new();
    let mut cx = Ctx { mem: &mut mem, lds: vec![0; 65536], cfg: Config::default() };
    while !w.ended {
        step(&mut w, &mut prog, &mut cx, [0, 0, 0], None).expect("step");
    }
    w
}

fn active(exec: u64, l: usize) -> bool {
    (exec >> l) & 1 == 1
}

/// v_mov_b32_dpp v0, v1 <ctrl> row_mask bank_mask [bound_ctrl] [fi]
fn dpp16_word(ctrl: u32, row_mask: u32, bank_mask: u32, bc: bool, fi: bool) -> [u32; 2] {
    let vop1 = 0x7E00_0000 | (1 << 9) | 0xFA; // vdst v0, op v_mov_b32, src0 = DPP16
    let ext = 1 | (ctrl << 8) | ((fi as u32) << 18) | ((bc as u32) << 19) | (bank_mask << 24) | (row_mask << 28);
    [vop1, ext]
}

/// Independent DPP16 source-lane model: `None` = invalid source (outside the row).
fn dpp16_src(ctrl: u32, l: usize) -> Option<usize> {
    let row = l & !15;
    let i = (l & 15) as i32;
    let n = (ctrl & 15) as i32;
    let in_row = |j: i32| (0..16).contains(&j).then(|| row + j as usize);
    match ctrl {
        0x000..=0x0FF => {
            let q = (l & 3) as u32;
            Some((l & !3) + ((ctrl >> (q * 2)) & 3) as usize)
        }
        0x101..=0x10F => in_row(i + n),
        0x111..=0x11F => in_row(i - n),
        0x121..=0x12F => Some(row + (i - n).rem_euclid(16) as usize),
        0x140 => Some(row + (15 - i) as usize),
        0x141 => Some(row + if i < 8 { 7 - i } else { 23 - i } as usize),
        0x150..=0x15F => Some(row + n as usize),
        0x160..=0x16F => Some(row + (i ^ n) as usize),
        _ => unreachable!(),
    }
}

fn random_dpp16_ctrl(r: &mut Lcg) -> u32 {
    match r.next() % 8 {
        0 => (r.next() & 0xFF) as u32,
        1 => 0x101 + (r.next() % 15) as u32,
        2 => 0x111 + (r.next() % 15) as u32,
        3 => 0x121 + (r.next() % 15) as u32,
        4 => 0x140,
        5 => 0x141,
        6 => 0x150 + (r.next() % 16) as u32,
        _ => 0x160 + (r.next() % 16) as u32,
    }
}

#[test]
fn dpp16_matches_model() {
    let mut r = Lcg(0x5eed_0001);
    expect_name(&dpp16_word(0x111, 15, 15, false, false), "v_mov_b32");
    for _ in 0..2000 {
        let ctrl = random_dpp16_ctrl(&mut r);
        let (row_mask, bank_mask) = if r.next() % 2 == 0 { (15, 15) } else { ((r.next() & 15) as u32, (r.next() & 15) as u32) };
        let (bc, fi) = (r.next() % 2 == 0, r.next() % 3 == 0);
        let exec = r.exec();
        let old: Vec<u32> = (0..64).map(|_| r.u32()).collect();
        let src: Vec<u32> = (0..64).map(|_| r.u32()).collect();
        let w = run(&dpp16_word(ctrl, row_mask, bank_mask, bc, fi), exec, |w| {
            for l in 0..64 {
                w.v[0][l] = old[l];
                w.v[1][l] = src[l];
            }
        });
        for l in 0..64 {
            let enabled = active(exec, l) && (row_mask >> (l / 16)) & 1 == 1 && (bank_mask >> ((l & 15) / 4)) & 1 == 1;
            let want = if !enabled {
                old[l]
            } else {
                match dpp16_src(ctrl, l) {
                    Some(s) if active(exec, s) || fi => src[s],
                    _ if bc => 0,
                    _ => old[l],
                }
            };
            assert_eq!(
                w.v[0][l], want,
                "ctrl 0x{ctrl:x} row_mask {row_mask:x} bank_mask {bank_mask:x} bc {bc} fi {fi} exec {exec:016x} lane {l}"
            );
        }
    }
}

#[test]
fn dpp8_matches_model() {
    let mut r = Lcg(0x5eed_0002);
    for _ in 0..1000 {
        let sel: Vec<u32> = (0..8).map(|_| (r.next() & 7) as u32).collect();
        let fi = r.next() % 2 == 0;
        let ext = 1 | sel.iter().enumerate().fold(0u32, |a, (k, s)| a | (s << (8 + 3 * k)));
        let code = [0x7E00_0000 | (1 << 9) | if fi { 0xEA } else { 0xE9 }, ext];
        expect_name(&code, "v_mov_b32");
        let exec = r.exec();
        let src: Vec<u32> = (0..64).map(|_| r.u32()).collect();
        let w = run(&code, exec, |w| {
            for l in 0..64 {
                w.v[0][l] = 0xDEAD_0000 | l as u32;
                w.v[1][l] = src[l];
            }
        });
        for l in 0..64 {
            let s = (l / 8) * 8 + sel[l % 8] as usize;
            let want = if !active(exec, l) {
                0xDEAD_0000 | l as u32
            } else if active(exec, s) || fi {
                src[s]
            } else {
                0
            };
            assert_eq!(w.v[0][l], want, "sel {sel:?} fi {fi} exec {exec:016x} lane {l}");
        }
    }
}

fn ds_word(op: u32, offset: u32, addr: u32, data0: u32, vdst: u32) -> [u32; 2] {
    [0xD800_0000 | (op << 18) | offset, addr | (data0 << 8) | (vdst << 24)]
}

#[test]
fn ds_swizzle_matches_model() {
    let mut r = Lcg(0x5eed_0003);
    for k in 0..1000 {
        // Alternate between QDMode (bit 15 set) and bitmask mode (bit 15 clear).
        let offset = if k % 2 == 0 { 0x8000 | (r.next() & 0xFF) as u32 } else { (r.next() & 0x7FFF) as u32 };
        let code = ds_word(0x35, offset, 1, 0, 0); // ds_swizzle_b32 v0, v1 offset:...
        expect_name(&code, "ds_swizzle_b32");
        let exec = r.exec();
        let src: Vec<u32> = (0..64).map(|_| r.u32()).collect();
        let w = run(&code, exec, |w| {
            for l in 0..64 {
                w.v[0][l] = !(l as u32);
                w.v[1][l] = src[l];
            }
        });
        for l in 0..64 {
            let s = if offset & 0x8000 != 0 {
                (l / 4) * 4 + ((offset >> (2 * (l % 4))) & 3) as usize
            } else {
                let (and_m, or_m, xor_m) = (offset & 31, (offset >> 5) & 31, (offset >> 10) & 31);
                (l / 32) * 32 + ((((l as u32 % 32) & and_m) | or_m) ^ xor_m) as usize
            };
            let want = if !active(exec, l) {
                !(l as u32)
            } else if active(exec, s) {
                src[s]
            } else {
                0
            };
            assert_eq!(w.v[0][l], want, "offset 0x{offset:x} exec {exec:016x} lane {l}");
        }
    }
}

#[test]
fn ds_permute_and_bpermute_match_model() {
    let mut r = Lcg(0x5eed_0004);
    for k in 0..1000 {
        let permute = k % 2 == 0;
        let offset = (r.next() % 4) as u32 * 4;
        let code = ds_word(if permute { 0xB2 } else { 0xB3 }, offset, 1, 2, 0);
        expect_name(&code, if permute { "ds_permute_b32" } else { "ds_bpermute_b32" });
        let exec = r.exec();
        let addr: Vec<u32> = (0..64).map(|_| r.u32() & 0x3FF).collect();
        let data: Vec<u32> = (0..64).map(|_| r.u32()).collect();
        let w = run(&code, exec, |w| {
            for l in 0..64 {
                w.v[0][l] = 0xAAAA_0000 | l as u32;
                w.v[1][l] = addr[l];
                w.v[2][l] = data[l];
            }
        });
        let lane_of = |l: usize| (((addr[l] + offset) >> 2) & 63) as usize;
        let mut want: Vec<u32> = (0..64).map(|l| 0xAAAA_0000 | l as u32).collect();
        if permute {
            // Forward permute: each active lane pushes its data to lane_of(l); the highest
            // writing lane wins; active lanes nobody writes to receive 0.
            let mut out = [0u32; 64];
            for l in (0..64).filter(|&l| active(exec, l)) {
                out[lane_of(l)] = data[l];
            }
            for l in (0..64).filter(|&l| active(exec, l)) {
                want[l] = out[l];
            }
        } else {
            for l in (0..64).filter(|&l| active(exec, l)) {
                let s = lane_of(l);
                want[l] = if active(exec, s) { data[s] } else { 0 };
            }
        }
        for l in 0..64 {
            assert_eq!(w.v[0][l], want[l], "permute {permute} offset {offset} exec {exec:016x} lane {l}");
        }
    }
}

#[test]
fn readlane_readfirstlane_writelane_match_model() {
    let mut r = Lcg(0x5eed_0005);
    for _ in 0..500 {
        let exec = r.exec();
        let sel = r.u32();
        let data: Vec<u32> = (0..64).map(|_| r.u32()).collect();
        let val = r.u32();
        // v_readlane_b32 s4, v1, s2 ; v_readfirstlane_b32 s5, v1 ; v_writelane_b32 v3, s6, s2
        let readlane = [0xD400_0000 | (0x360 << 16) | 4, (256 + 1) | (2 << 9)];
        let readfirst = [0x7E00_0000 | (5 << 17) | (2 << 9) | (256 + 1)];
        let writelane = [0xD400_0000 | (0x361 << 16) | 3, 6 | (2 << 9)];
        expect_name(&readlane, "v_readlane_b32");
        expect_name(&readfirst, "v_readfirstlane_b32");
        expect_name(&writelane, "v_writelane_b32");
        let code: Vec<u32> = readlane.iter().chain(&readfirst).chain(&writelane).copied().collect();
        let w = run(&code, exec, |w| {
            w.s[2] = sel;
            w.s[6] = val;
            for l in 0..64 {
                w.v[1][l] = data[l];
                w.v[3][l] = l as u32;
            }
        });
        let lane = (sel & 63) as usize;
        assert_eq!(w.s[4], data[lane], "readlane sel {sel}");
        let first = if exec == 0 { 0 } else { exec.trailing_zeros() as usize };
        assert_eq!(w.s[5], data[first], "readfirstlane exec {exec:016x}");
        for l in 0..64 {
            // v_writelane ignores EXEC.
            let want = if l == lane { val } else { l as u32 };
            assert_eq!(w.v[3][l], want, "writelane sel {sel} lane {l}");
        }
    }
}

#[test]
fn ballot_bcnt_ff1_match_model() {
    let mut r = Lcg(0x5eed_0006);
    for _ in 0..500 {
        let exec = r.exec();
        let a: Vec<u32> = (0..64).map(|_| r.u32() % 8).collect();
        let b: Vec<u32> = (0..64).map(|_| r.u32() % 8).collect();
        // v_cmp_gt_u32 vcc, v1, v2 ; s_bcnt1_i32_b64 s4, vcc ; s_ff1_i32_b64 s5, vcc
        let cmp = 0x7C00_0000 | (0xC4 << 17) | (2 << 9) | (256 + 1);
        let bcnt = 0xBE80_0000 | (4 << 16) | (0x10 << 8) | 106;
        let ff1 = 0xBE80_0000 | (5 << 16) | (0x14 << 8) | 106;
        expect_name(&[cmp], "v_cmp_gt_u32");
        expect_name(&[bcnt], "s_bcnt1_i32_b64");
        expect_name(&[ff1], "s_ff1_i32_b64");
        let w = run(&[cmp, bcnt, ff1], exec, |w| {
            for l in 0..64 {
                w.v[1][l] = a[l];
                w.v[2][l] = b[l];
            }
        });
        let mask = (0..64).filter(|&l| active(exec, l) && a[l] > b[l]).fold(0u64, |m, l| m | 1 << l);
        assert_eq!(w.vcc(), mask);
        assert_eq!(w.s[4], mask.count_ones());
        assert_eq!(w.s[5], if mask == 0 { u32::MAX } else { mask.trailing_zeros() });
        assert_eq!(w.scc, mask != 0, "s_ff1 does not write SCC; s_bcnt1 sets SCC = result != 0");
    }
}

/// Wave32: lane masks are single SGPRs (vcc_lo, the VOP3 sdst, exec_lo); the high halves are
/// never written; v_readlane takes the lane modulo 32; s_and_saveexec_b32 works on exec_lo.
#[test]
fn wave32_masks_are_single_sgprs() {
    let mut r = Lcg(0x5eed_0032);
    for _ in 0..200 {
        let exec = r.exec() & 0xFFFF_FFFF;
        let a: Vec<u32> = (0..32).map(|_| r.u32() % 8).collect();
        let b: Vec<u32> = (0..32).map(|_| r.u32() % 8).collect();
        // v_cmp_gt_u32 vcc_lo, v1, v2 ; s_bcnt1_i32_b32 s4, vcc_lo ;
        // v_cmp_gt_u32_e64 s10, v1, v2 ; v_readlane_b32 s6, v1, 33 ; s_and_saveexec_b32 s8, s10
        let cmp = 0x7C00_0000 | (0xC4 << 17) | (2 << 9) | (256 + 1);
        let bcnt = 0xBE80_0000 | (4 << 16) | (0x0F << 8) | 106;
        let cmp3 = [0xD400_0000 | (0xC4 << 16) | 10, (2 + 256) << 9 | (256 + 1)];
        let rl = [0xD760_0000 | 6, (0xA1 << 9) | (256 + 1)];
        let sae = 0xBE80_0000 | (8 << 16) | (0x3C << 8) | 10;
        expect_name(&[bcnt], "s_bcnt1_i32_b32");
        expect_name(&cmp3, "v_cmp_gt_u32");
        expect_name(&rl, "v_readlane_b32");
        expect_name(&[sae], "s_and_saveexec_b32");
        let w = run(&[cmp, bcnt, cmp3[0], cmp3[1], rl[0], rl[1], sae], exec, |w| {
            w.w32 = true;
            w.s[107] = 0xDEAD;
            w.s[11] = 0xBEEF;
            w.s[127] = 0;
            for l in 0..32 {
                w.v[1][l] = a[l];
                w.v[2][l] = b[l];
            }
        });
        let mask = (0..32).filter(|&l| active(exec, l) && a[l] > b[l]).fold(0u64, |m, l| m | 1 << l);
        assert_eq!(w.vcc(), mask);
        assert_eq!((w.s[107], w.s[11]), (0xDEAD, 0xBEEF), "wave32 must not write the high mask halves");
        assert_eq!(w.s[4], mask.count_ones());
        assert_eq!(w.s[10] as u64, mask);
        assert_eq!(w.s[6], a[1], "v_readlane lane 33 wraps to lane 1 in wave32");
        assert_eq!(w.s[8] as u64, exec, "saveexec returns the old exec_lo");
        assert_eq!(w.exec(), mask);
        assert_eq!(w.scc, mask != 0);
    }
}
