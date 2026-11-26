//! Binary instruction trace (`*.trace`), written by the interpreter and read by `trace_view`.
//!
//! All integers little-endian.
//!
//! ```text
//! header:
//!   [8]  magic "LTRACE01"
//!   u32  version (1)
//!   u32  wave size (64)
//!   u32  name length, then UTF-8 name (program label, e.g. pipeline hash)
//!   u32  number of code words, then u32 words (machine code; pc 0 = first word)
//!   u32  number of listing lines, then per line: u32 pc, u32 text length, UTF-8 disassembly
//! records (until end of file), one per executed instruction:
//!   u32  record length in bytes, not counting this field
//!   u32  group x, u32 group y, u32 group z      thread group id
//!   u32  wave                                    wave index within the group
//!   u32  pc                                      byte offset of the instruction
//!   u32  visit                                   0-based count of earlier executions of this pc
//!                                                by this wave
//!   u64  exec                                    EXEC before the instruction
//!   u8   number of register writes, u8 reserved, u16 number of memory accesses
//!   writes: u8 file (0 SGPR, 1 VGPR, 2 SCC), u8 reserved, u16 register index,
//!           then 64 x u32 lane values for VGPRs (all lanes, inactive lanes unchanged),
//!           or one u32 for SGPR/SCC. 64-bit results are two consecutive writes.
//!   accesses: u8 op (0 load, 1 store, 2 atomic), u8 space (0 global/raw address, 1 buffer,
//!           2 LDS, 3 scalar), u8 lane (255 = scalar), u8 size in bytes,
//!           u64 address (guest VA, or LDS byte offset), u64 value (first <= 8 bytes of the
//!           data loaded or stored, zero-extended; for atomics the value returned)
//! ```

use std::io::{self, Read, Write};

pub const MAGIC: &[u8; 8] = b"LTRACE01";
pub const VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegFile {
    Sgpr = 0,
    Vgpr = 1,
    Scc = 2,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegWrite {
    pub file: RegFile,
    pub index: u16,
    /// 64 values for VGPRs, one for SGPR/SCC.
    pub values: Vec<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemOp {
    Load = 0,
    Store = 1,
    Atomic = 2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemSpace {
    Global = 0,
    Buffer = 1,
    Lds = 2,
    Scalar = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemAccess {
    pub op: MemOp,
    pub space: MemSpace,
    /// 255 for scalar accesses.
    pub lane: u8,
    pub size: u8,
    pub addr: u64,
    pub value: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Header {
    pub wave_size: u32,
    pub name: String,
    pub code: Vec<u32>,
    pub listing: Vec<(u32, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub group: [u32; 3],
    pub wave: u32,
    pub pc: u32,
    pub visit: u32,
    pub exec: u64,
    pub writes: Vec<RegWrite>,
    pub mem: Vec<MemAccess>,
}

fn put_u32(b: &mut Vec<u8>, v: u32) {
    b.extend_from_slice(&v.to_le_bytes());
}

fn put_str(b: &mut Vec<u8>, s: &str) {
    put_u32(b, s.len() as u32);
    b.extend_from_slice(s.as_bytes());
}

pub struct TraceWriter<W: Write> {
    w: W,
    buf: Vec<u8>,
    pub records: u64,
}

impl<W: Write> TraceWriter<W> {
    pub fn new(mut w: W, h: &Header) -> io::Result<Self> {
        let mut b = Vec::new();
        b.extend_from_slice(MAGIC);
        put_u32(&mut b, VERSION);
        put_u32(&mut b, h.wave_size);
        put_str(&mut b, &h.name);
        put_u32(&mut b, h.code.len() as u32);
        for &c in &h.code {
            put_u32(&mut b, c);
        }
        put_u32(&mut b, h.listing.len() as u32);
        for (pc, t) in &h.listing {
            put_u32(&mut b, *pc);
            put_str(&mut b, t);
        }
        w.write_all(&b)?;
        Ok(TraceWriter { w, buf: Vec::new(), records: 0 })
    }

    pub fn record(&mut self, r: &Record) -> io::Result<()> {
        let b = &mut self.buf;
        b.clear();
        put_u32(b, 0);
        for g in r.group {
            put_u32(b, g);
        }
        put_u32(b, r.wave);
        put_u32(b, r.pc);
        put_u32(b, r.visit);
        b.extend_from_slice(&r.exec.to_le_bytes());
        b.push(r.writes.len().min(255) as u8);
        b.push(0);
        b.extend_from_slice(&(r.mem.len().min(65535) as u16).to_le_bytes());
        for w in r.writes.iter().take(255) {
            b.push(w.file as u8);
            b.push(0);
            b.extend_from_slice(&w.index.to_le_bytes());
            let n = if w.file == RegFile::Vgpr { 64 } else { 1 };
            for i in 0..n {
                put_u32(b, w.values.get(i).copied().unwrap_or(0));
            }
        }
        for m in r.mem.iter().take(65535) {
            b.extend_from_slice(&[m.op as u8, m.space as u8, m.lane, m.size]);
            b.extend_from_slice(&m.addr.to_le_bytes());
            b.extend_from_slice(&m.value.to_le_bytes());
        }
        let len = (b.len() - 4) as u32;
        b[..4].copy_from_slice(&len.to_le_bytes());
        self.records += 1;
        self.w.write_all(b)
    }

    pub fn finish(mut self) -> io::Result<W> {
        self.w.flush()?;
        Ok(self.w)
    }
}

struct Cur<'a> {
    b: &'a [u8],
    p: usize,
}

impl Cur<'_> {
    fn take(&mut self, n: usize) -> io::Result<&[u8]> {
        if self.p + n > self.b.len() {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "truncated trace"));
        }
        let s = &self.b[self.p..self.p + n];
        self.p += n;
        Ok(s)
    }
    fn u8(&mut self) -> io::Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> io::Result<u16> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn u32(&mut self) -> io::Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn u64(&mut self) -> io::Result<u64> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
    fn str(&mut self) -> io::Result<String> {
        let n = self.u32()? as usize;
        Ok(String::from_utf8_lossy(self.take(n)?).into_owned())
    }
}

fn bad(m: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, m.to_string())
}

/// Parse a whole trace held in memory.
pub fn parse(bytes: &[u8]) -> io::Result<(Header, Vec<Record>)> {
    let mut c = Cur { b: bytes, p: 0 };
    if c.take(8)? != MAGIC {
        return Err(bad("not a trace file (bad magic)"));
    }
    if c.u32()? != VERSION {
        return Err(bad("unsupported trace version"));
    }
    let mut h = Header { wave_size: c.u32()?, name: c.str()?, ..Default::default() };
    let n = c.u32()? as usize;
    for _ in 0..n {
        h.code.push(c.u32()?);
    }
    let n = c.u32()? as usize;
    for _ in 0..n {
        let pc = c.u32()?;
        h.listing.push((pc, c.str()?));
    }
    let mut recs = Vec::new();
    while c.p < bytes.len() {
        let len = c.u32()? as usize;
        let body = c.take(len)?;
        let mut r = Cur { b: body, p: 0 };
        let group = [r.u32()?, r.u32()?, r.u32()?];
        let (wave, pc, visit, exec) = (r.u32()?, r.u32()?, r.u32()?, r.u64()?);
        let nw = r.u8()? as usize;
        r.u8()?;
        let nm = r.u16()? as usize;
        let mut writes = Vec::with_capacity(nw);
        for _ in 0..nw {
            let file = match r.u8()? {
                0 => RegFile::Sgpr,
                1 => RegFile::Vgpr,
                2 => RegFile::Scc,
                _ => return Err(bad("bad register file")),
            };
            r.u8()?;
            let index = r.u16()?;
            let n = if file == RegFile::Vgpr { 64 } else { 1 };
            let mut values = Vec::with_capacity(n);
            for _ in 0..n {
                values.push(r.u32()?);
            }
            writes.push(RegWrite { file, index, values });
        }
        let mut mem = Vec::with_capacity(nm);
        for _ in 0..nm {
            let op = match r.u8()? {
                0 => MemOp::Load,
                1 => MemOp::Store,
                2 => MemOp::Atomic,
                _ => return Err(bad("bad memory op")),
            };
            let space = match r.u8()? {
                0 => MemSpace::Global,
                1 => MemSpace::Buffer,
                2 => MemSpace::Lds,
                3 => MemSpace::Scalar,
                _ => return Err(bad("bad memory space")),
            };
            let (lane, size) = (r.u8()?, r.u8()?);
            mem.push(MemAccess { op, space, lane, size, addr: r.u64()?, value: r.u64()? });
        }
        recs.push(Record { group, wave, pc, visit, exec, writes, mem });
    }
    Ok((h, recs))
}

pub fn read(path: &std::path::Path) -> io::Result<(Header, Vec<Record>)> {
    let mut b = Vec::new();
    std::fs::File::open(path)?.read_to_end(&mut b)?;
    parse(&b)
}

/// Register name as used in the disassembly (`s5`, `v3`, `vcc_lo`, `exec_hi`, `scc`, ...).
pub fn reg_name(file: RegFile, index: u16) -> String {
    match file {
        RegFile::Vgpr => format!("v{index}"),
        RegFile::Scc => "scc".into(),
        RegFile::Sgpr => match index {
            106 => "vcc_lo".into(),
            107 => "vcc_hi".into(),
            124 => "m0".into(),
            126 => "exec_lo".into(),
            127 => "exec_hi".into(),
            108..=123 => format!("ttmp{}", index - 108),
            i => format!("s{i}"),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let h = Header { wave_size: 64, name: "t".into(), code: vec![1, 2], listing: vec![(0, "s_nop 0".into())] };
        let r = Record {
            group: [1, 2, 3],
            wave: 1,
            pc: 4,
            visit: 2,
            exec: u64::MAX,
            writes: vec![
                RegWrite { file: RegFile::Vgpr, index: 3, values: (0..64).collect() },
                RegWrite { file: RegFile::Scc, index: 0, values: vec![1] },
            ],
            mem: vec![MemAccess { op: MemOp::Store, space: MemSpace::Lds, lane: 5, size: 4, addr: 20, value: 7 }],
        };
        let mut w = TraceWriter::new(Vec::new(), &h).unwrap();
        w.record(&r).unwrap();
        w.record(&r).unwrap();
        let b = w.finish().unwrap();
        let (h2, rs) = parse(&b).unwrap();
        assert_eq!(h2, h);
        assert_eq!(rs, vec![r.clone(), r]);
        assert!(parse(&b[..b.len() - 1]).is_err());
        assert_eq!(reg_name(RegFile::Sgpr, 106), "vcc_lo");
    }
}
