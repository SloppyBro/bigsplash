//! Opcode census: which instructions a program uses and whether the interpreter implements them.
//!
//! "Implemented" is decided by execution, not by a list: each instruction (with the operands it
//! actually has) is stepped once on a scratch wave (EXEC = all ones, zeroed VGPRs, every SGPR
//! quad holding a raw buffer V#, 64 KiB LDS, a memory that accepts any address). If the step
//! returns `Unsupported` the form is counted as not implemented. `coverage()` does the same for
//! every opcode of the Mesa GFX10 tables with synthesized operands.

use crate::decode::{self, Fmt, Inst};
use crate::exec::{self, Config, Ctx, Error, Program, Wave};
use crate::mem::Memory;
use crate::opcodes;
use std::collections::BTreeMap;
use std::path::Path;

/// Memory that accepts every access (reads return zeros).
struct ProbeMemory;
impl Memory for ProbeMemory {
    fn read(&mut self, _addr: u64, len: usize) -> Result<Vec<u8>, String> {
        Ok(vec![0; len])
    }
    fn write(&mut self, _addr: u64, _bytes: &[u8]) -> Result<(), String> {
        Ok(())
    }
    fn descriptor(&mut self, _set: u32, _slot: u32) -> Result<Vec<u32>, String> {
        Ok(vec![0; 8])
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Probe {
    Implemented,
    Unsupported(String),
    DecodeError(String),
}

/// Step one instruction (given as its words) on a scratch wave.
pub fn probe(words: &[u32], cfg: &Config) -> Probe {
    let mut code = words.to_vec();
    code.extend_from_slice(&[0xBF81_0000; 4]); // s_endpgm padding
    let mut prog = Program::new(code);
    let mut w = Wave::new(0);
    let vsharp = [0u32, 0, 0x1000, 0x3000_0000];
    for k in 0..104 {
        w.s[k] = vsharp[k % 4];
    }
    w.s[126] = u32::MAX;
    w.s[127] = u32::MAX;
    w.mode = exec::mode_bits(&capsule::event::Launch { ieee: true, ..Default::default() });
    let mut mem = ProbeMemory;
    let mut cx = Ctx { mem: &mut mem, lds: vec![0; 65536], cfg: cfg.clone() };
    match exec::step(&mut w, &mut prog, &mut cx, [0; 3], None) {
        Err(Error::Unsupported { reason, .. }) => Probe::Unsupported(reason),
        Err(Error::Decode(e)) => Probe::DecodeError(e.to_string()),
        _ => Probe::Implemented,
    }
}

/// Load machine code: an ELF object/executable (its `.text`), hex text (whitespace or comma
/// separated 32-bit words, optional `0x`), or raw little-endian bytes.
pub fn load_code(path: &Path) -> Result<Vec<u32>, String> {
    let b = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if b.starts_with(b"DXBC") {
        let code = crate::run::container_code(&b).map_err(|e| format!("{}: {e}", path.display()))?;
        return Ok(decode::words_from_bytes(&code));
    }
    if b.starts_with(b"\x7fELF") {
        let t = elf_text(&b).ok_or_else(|| format!("{}: no .text section", path.display()))?;
        let mut w = decode::words_from_bytes(t);
        while w.last() == Some(&0xBF9F_0000) {
            w.pop();
        }
        return Ok(w);
    }
    if let Ok(s) = std::str::from_utf8(&b) {
        let toks: Vec<&str> = s.split(|c: char| c.is_whitespace() || c == ',').filter(|t| !t.is_empty()).collect();
        if !toks.is_empty() && toks.iter().all(|t| is_hex_word(t)) {
            return Ok(toks.iter().map(|t| u32::from_str_radix(t.trim_start_matches("0x"), 16).unwrap()).collect());
        }
    }
    Ok(decode::words_from_bytes(&b))
}

fn is_hex_word(t: &str) -> bool {
    let h = t.trim_start_matches("0x");
    !h.is_empty() && h.len() <= 8 && h.chars().all(|c| c.is_ascii_hexdigit()) && (t.starts_with("0x") || h.len() == 8)
}

/// `.text` section bytes of a little-endian ELF64 file.
pub fn elf_text(b: &[u8]) -> Option<&[u8]> {
    let u16_at = |o: usize| Some(u16::from_le_bytes(b.get(o..o + 2)?.try_into().ok()?));
    let u32_at = |o: usize| Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?));
    let u64_at = |o: usize| Some(u64::from_le_bytes(b.get(o..o + 8)?.try_into().ok()?));
    if b.get(4) != Some(&2) {
        return None;
    }
    let shoff = u64_at(0x28)? as usize;
    let shentsize = u16_at(0x3A)? as usize;
    let shnum = u16_at(0x3C)? as usize;
    let shstrndx = u16_at(0x3E)? as usize;
    let sh = |k: usize| shoff + k * shentsize;
    let stroff = u64_at(sh(shstrndx) + 0x18)? as usize;
    for k in 0..shnum {
        let name = u32_at(sh(k))? as usize;
        let n = b.get(stroff + name..)?;
        let end = n.iter().position(|&c| c == 0)?;
        if &n[..end] == b".text" {
            let off = u64_at(sh(k) + 0x18)? as usize;
            let size = u64_at(sh(k) + 0x20)? as usize;
            return b.get(off..off + size);
        }
    }
    None
}

#[derive(Clone, Debug, Default)]
pub struct Entry {
    pub uses: u64,
    pub unsupported: u64,
    pub reason: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Census {
    pub entries: BTreeMap<String, Entry>,
    pub decode_errors: Vec<String>,
    pub instructions: u64,
}

impl Census {
    pub fn add_code(&mut self, label: &str, words: &[u32], cfg: &Config) {
        for r in decode::decode_all(words) {
            match r {
                Err(e) => self.decode_errors.push(format!("{label}: {e}")),
                Ok(i) => {
                    self.instructions += 1;
                    let e = self.entries.entry(i.full_name()).or_default();
                    e.uses += 1;
                    if let Probe::Unsupported(r) | Probe::DecodeError(r) = probe(&i.words, cfg) {
                        e.unsupported += 1;
                        e.reason.get_or_insert(r);
                    }
                }
            }
        }
    }

    pub fn report(&self) -> String {
        let mut v: Vec<(&String, &Entry)> = self.entries.iter().collect();
        v.sort_by(|a, b| b.1.uses.cmp(&a.1.uses).then(a.0.cmp(b.0)));
        let mut o = format!("{:<32} {:>8}  status\n", "opcode", "uses");
        for (n, e) in &v {
            let st = if e.unsupported == 0 {
                "implemented".to_string()
            } else if e.unsupported == e.uses {
                format!("UNSUPPORTED: {}", e.reason.as_deref().unwrap_or(""))
            } else {
                format!("partial ({}/{} unsupported): {}", e.unsupported, e.uses, e.reason.as_deref().unwrap_or(""))
            };
            o += &format!("{n:<32} {:>8}  {st}\n", e.uses);
        }
        let full = v.iter().filter(|(_, e)| e.unsupported == 0).count();
        let bad: u64 = v.iter().map(|(_, e)| e.unsupported).sum();
        o += &format!(
            "{} distinct opcodes, {} fully implemented; {} instructions, {} unsupported; {} decode errors\n",
            v.len(),
            full,
            self.instructions,
            bad,
            self.decode_errors.len()
        );
        for d in &self.decode_errors {
            o += &format!("decode error: {d}\n");
        }
        o
    }

    pub fn all_implemented(&self) -> bool {
        self.decode_errors.is_empty() && self.entries.values().all(|e| e.unsupported == 0)
    }
}

// ------------------------------------------------------------------ synthesized encodings

const V1: u32 = 257;
const V2: u32 = 258;
const V3: u32 = 259;

fn vop3(op: u32, dst: u32, s: [u32; 3]) -> Vec<u32> {
    vec![0x35 << 26 | op << 16 | dst, s[0] | s[1] << 9 | s[2] << 18]
}

/// Operand variants tried for each VALU opcode (any success counts as implemented). The last
/// form (VGPR, SGPR, SGPR) is the one v_permlane16/x16 require.
const VARIANTS: [[u32; 3]; 4] = [[V1, V2, V3], [V1, 5, V3], [6, 5, V3], [V1, 5, 6]];

/// Encodings to probe for one table entry.
fn encodings(table: &str, op: u32, name: &str) -> Vec<Vec<u32>> {
    match table {
        "SOP1" => vec![vec![0x17D << 23 | 20 << 16 | op << 8 | 8]],
        "SOP2" => vec![vec![2 << 30 | op << 23 | 20 << 16 | 9 << 8 | 8]],
        "SOPC" => vec![vec![0x17E << 23 | op << 16 | 9 << 8 | 8]],
        "SOPP" => vec![vec![0x17F << 23 | op << 16]],
        "SOPK" => {
            // hwreg(HW_REG_MODE, 0, 32) for s_getreg/s_setreg.
            let imm = if name.contains("reg") { 31 << 11 | 1 } else { 4 };
            let mut v = vec![0xB << 28 | op << 23 | 20 << 16 | imm];
            if name == "s_setreg_imm32_b32" {
                v.push(0);
            }
            vec![v]
        }
        "SMEM" => vec![vec![0x3D << 26 | op << 18 | 20 << 6 | 4, 0x7D << 25]],
        "VOP1" => [V1, 6].iter().map(|&s| vec![0x3F << 25 | 4 << 17 | op << 9 | s]).collect(),
        "VOP2" => {
            let mut v: Vec<Vec<u32>> = [V1, 6].iter().map(|&s| vec![op << 25 | 4 << 17 | 2 << 9 | s]).collect();
            if name.contains("mk_") || name.contains("ak_") {
                for e in &mut v {
                    e.push(0x3F80_0000);
                }
            }
            v
        }
        "VOPC" => [V1, 6].iter().map(|&s| vec![0x3E << 25 | op << 17 | 2 << 9 | s]).collect(),
        "VOP3" => VARIANTS.iter().map(|s| vop3(op, 20, *s)).collect(),
        "VOP3P" => vec![vec![0x33 << 26 | op << 16 | 1 << 14 | 4, V1 | V2 << 9 | V3 << 18 | 3 << 27]],
        "DS" => vec![vec![0x36 << 26 | op << 18, 1 | 2 << 8 | 3 << 16 | 4 << 24]],
        "MUBUF" => vec![vec![0x38 << 26 | (op & 0x7F) << 18 | (op >> 7) << 25, 1 | 4 << 8 | 2 << 16 | 0x80 << 24]],
        "MTBUF" => vec![vec![0x3A << 26 | (op & 7) << 16 | 1 << 19, 1 | 4 << 8 | 2 << 16 | (op >> 3) << 21 | 0x80 << 24]],
        "FLAT" | "GLOBAL" | "SCRATCH" => {
            let seg = match table {
                "FLAT" => 0,
                "SCRATCH" => 1,
                _ => 2,
            };
            vec![vec![0x37 << 26 | op << 18 | seg << 14, 1 | 4 << 8 | 0x7D << 16 | 8 << 24]]
        }
        "MIMG" => vec![vec![0x3C << 26 | (op & 0x7F) << 18 | (op >> 7), 0]],
        "EXP" => vec![vec![0x3E << 26, 0]],
        "VINTRP" => vec![vec![0x32 << 26 | op << 16]],
        _ => vec![],
    }
}

/// Coverage of one opcode-table entry.
#[derive(Clone, Debug)]
pub struct Coverage {
    pub table: &'static str,
    pub op: u16,
    pub name: &'static str,
    pub result: Probe,
}

pub const TABLES: [(&str, &[(u16, &str)]); 20] = [
    ("SOP1", opcodes::SOP1),
    ("SOP2", opcodes::SOP2),
    ("SOPK", opcodes::SOPK),
    ("SOPP", opcodes::SOPP),
    ("SOPC", opcodes::SOPC),
    ("SMEM", opcodes::SMEM),
    ("VOP1", opcodes::VOP1),
    ("VOP2", opcodes::VOP2),
    ("VOPC", opcodes::VOPC),
    ("VOP3", opcodes::VOP3),
    ("VOP3P", opcodes::VOP3P),
    ("DS", opcodes::DS),
    ("MUBUF", opcodes::MUBUF),
    ("MTBUF", opcodes::MTBUF),
    ("FLAT", opcodes::FLAT),
    ("GLOBAL", opcodes::GLOBAL),
    ("SCRATCH", opcodes::SCRATCH),
    ("MIMG", opcodes::MIMG),
    ("EXP", opcodes::EXP),
    ("VINTRP", opcodes::VINTRP),
];

/// Probe every opcode of the GFX10 tables.
pub fn coverage(cfg: &Config) -> Vec<Coverage> {
    let mut out = Vec::new();
    for (table, entries) in TABLES {
        for &(op, name) in entries {
            let mut best: Option<Probe> = None;
            for enc in encodings(table, op as u32, name) {
                // Make sure the synthesized encoding really decodes to this opcode.
                match decode::decode(&enc, 0) {
                    Ok(i) if i.name == name => {}
                    Ok(i) => {
                        best.get_or_insert(Probe::DecodeError(format!("encoded as {}", i.name)));
                        continue;
                    }
                    Err(e) => {
                        best.get_or_insert(Probe::DecodeError(e.reason));
                        continue;
                    }
                }
                let r = probe(&enc, cfg);
                let better = match (&best, &r) {
                    (None, _) => true,
                    (Some(Probe::Implemented), _) => false,
                    (_, Probe::Implemented) => true,
                    (Some(Probe::DecodeError(_)), Probe::Unsupported(_)) => true,
                    _ => false,
                };
                if better {
                    best = Some(r);
                }
            }
            out.push(Coverage { table, op, name, result: best.unwrap_or(Probe::DecodeError("no encoding".into())) });
        }
    }
    out
}

/// Text coverage table: per encoding table, implemented/total, then the unsupported opcodes.
pub fn coverage_report(cov: &[Coverage], verbose: bool) -> String {
    let mut o = String::new();
    o += &format!("{:<8} {:>5} {:>5}\n", "table", "impl", "total");
    let mut ti = 0;
    let mut tt = 0;
    for (t, _) in TABLES {
        let rows: Vec<&Coverage> = cov.iter().filter(|c| c.table == t).collect();
        let n = rows.iter().filter(|c| c.result == Probe::Implemented).count();
        ti += n;
        tt += rows.len();
        o += &format!("{t:<8} {n:>5} {:>5}\n", rows.len());
    }
    o += &format!("{:<8} {ti:>5} {tt:>5}\n", "all");
    for c in cov {
        let show = verbose || c.result != Probe::Implemented;
        if show {
            let st = match &c.result {
                Probe::Implemented => "implemented".to_string(),
                Probe::Unsupported(r) => format!("unsupported: {r}"),
                Probe::DecodeError(r) => format!("decode: {r}"),
            };
            o += &format!("{:<7} {:#05x} {:<36} {st}\n", c.table, c.op, c.name);
        }
    }
    o
}

/// Decoded listing (pc, text) of a code buffer, with undecodable words as `.long`.
pub fn listing(words: &[u32]) -> Vec<(u32, String)> {
    let mut out = Vec::new();
    let mut k = 0usize;
    while k < words.len() {
        if words[k] == 0xBF9F_0000 && words[k..].iter().all(|&w| w == 0xBF9F_0000) {
            break;
        }
        match decode::decode(&words[k..], 4 * k as u32) {
            Ok(i) => {
                out.push((i.pc, decode::disasm(&i)));
                k += i.words.len();
            }
            Err(_) => {
                out.push((4 * k as u32, format!(".long {:#010x}", words[k])));
                k += 1;
            }
        }
    }
    out
}

#[allow(dead_code)]
fn is_memory(i: &Inst) -> bool {
    matches!(i.fmt, Fmt::Smem | Fmt::Ds | Fmt::Mubuf | Fmt::Mtbuf | Fmt::Flat)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn census_of_synth_programs_is_complete() {
        let cfg = Config::default();
        let mut c = Census::default();
        for (name, code, _) in capsule::synth::programs() {
            c.add_code(name, code, &cfg);
        }
        assert!(c.all_implemented(), "{}", c.report());
        assert!(c.entries.contains_key("s_barrier"));
    }

    #[test]
    fn coverage_encodings_decode_to_their_opcode() {
        let cov = coverage(&Config::default());
        let bad: Vec<String> = cov
            .iter()
            .filter(|c| matches!(c.result, Probe::DecodeError(_)) && !matches!(c.table, "MIMG" | "EXP" | "VINTRP" | "MTBUF"))
            .map(|c| format!("{} {} {:?}", c.table, c.name, c.result))
            .collect();
        assert!(bad.is_empty(), "{bad:#?}");
        let n = cov.iter().filter(|c| c.result == Probe::Implemented).count();
        assert!(n > 500, "only {n} opcodes implemented");
    }

    #[test]
    fn hex_and_unknown_are_handled() {
        let d = std::env::temp_dir().join(format!("wi_census_{}.hex", std::process::id()));
        std::fs::write(&d, "0xbe8003ff 0x12345678\nbf810000").unwrap();
        assert_eq!(load_code(&d).unwrap(), vec![0xbe8003ff, 0x12345678, 0xbf810000]);
        let _ = std::fs::remove_file(&d);
        // MIMG sampling is not modelled.
        assert!(matches!(probe(&[0xF080_0F00, 0x0000_0000], &Config::default()), Probe::Unsupported(_) | Probe::DecodeError(_)));
    }
}
