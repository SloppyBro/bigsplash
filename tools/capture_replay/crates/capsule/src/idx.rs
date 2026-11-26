//! `writes.idx`: per-dispatch record of the 64 KiB copy pieces a replay changed.
//!
//! Binary layout (all integers little-endian):
//! ```text
//! header   : magic "LWIDX\0\0\x01" (8 bytes) | u32 version = 1 | u32 reserved = 0
//! repeated : u64 dispatch_seq | u32 n_writes
//!            n_writes x { u64 copy | u64 off | u64 len | [u8;32] before | [u8;32] after }
//! ```
//! `before`/`after` are blake3 hashes of the piece bytes; 32 zero bytes stand for the all-zero
//! chunk `"0"`. `off` is piece-aligned (multiple of 65536) and `len` is the piece length. One
//! record is written for every dispatch that ran, even when it changed nothing (n_writes = 0),
//! so two files can be aligned dispatch by dispatch. The bytes of every `after` piece are stored
//! as blobs in `blobs/` next to the idx file.

use crate::{Result, ZERO, err};
use std::io::{Read, Write};
use std::path::Path;

pub const MAGIC: &[u8; 8] = b"LWIDX\0\0\x01";
pub const VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WriteRec {
    pub copy: u64,
    pub off: u64,
    pub len: u64,
    pub before: String,
    pub after: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct DispatchWrites {
    pub dispatch: u64,
    pub writes: Vec<WriteRec>,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct WritesIdx {
    pub dispatches: Vec<DispatchWrites>,
}

fn ref_to_bytes(r: &str) -> Result<[u8; 32]> {
    let mut out = [0u8; 32];
    if r == ZERO {
        return Ok(out);
    }
    if r.len() != 64 {
        return Err(err!("bad chunk ref '{r}'"));
    }
    for i in 0..32 {
        out[i] = u8::from_str_radix(&r[2 * i..2 * i + 2], 16).map_err(|_| err!("bad chunk ref '{r}'"))?;
    }
    Ok(out)
}

fn bytes_to_ref(b: &[u8; 32]) -> String {
    if b.iter().all(|&x| x == 0) {
        return ZERO.to_string();
    }
    b.iter().map(|x| format!("{x:02x}")).collect()
}

impl WritesIdx {
    pub fn get(&self, dispatch: u64) -> Option<&DispatchWrites> {
        self.dispatches.iter().find(|d| d.dispatch == dispatch)
    }

    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        let mut o = Vec::new();
        o.extend_from_slice(MAGIC);
        o.extend_from_slice(&VERSION.to_le_bytes());
        o.extend_from_slice(&0u32.to_le_bytes());
        for d in &self.dispatches {
            o.extend_from_slice(&d.dispatch.to_le_bytes());
            o.extend_from_slice(&(d.writes.len() as u32).to_le_bytes());
            for w in &d.writes {
                o.extend_from_slice(&w.copy.to_le_bytes());
                o.extend_from_slice(&w.off.to_le_bytes());
                o.extend_from_slice(&w.len.to_le_bytes());
                o.extend_from_slice(&ref_to_bytes(&w.before)?);
                o.extend_from_slice(&ref_to_bytes(&w.after)?);
            }
        }
        Ok(o)
    }

    pub fn from_bytes(b: &[u8]) -> Result<WritesIdx> {
        let mut r = b;
        let mut magic = [0u8; 8];
        r.read_exact(&mut magic).map_err(|_| err!("writes.idx: truncated header"))?;
        if &magic != MAGIC {
            return Err(err!("writes.idx: bad magic"));
        }
        let ver = rd_u32(&mut r)?;
        if ver != VERSION {
            return Err(err!("writes.idx: unsupported version {ver}"));
        }
        rd_u32(&mut r)?;
        let mut out = WritesIdx::default();
        while !r.is_empty() {
            let dispatch = rd_u64(&mut r)?;
            let n = rd_u32(&mut r)?;
            let mut writes = Vec::with_capacity(n as usize);
            for _ in 0..n {
                let copy = rd_u64(&mut r)?;
                let off = rd_u64(&mut r)?;
                let len = rd_u64(&mut r)?;
                let mut h = [0u8; 32];
                r.read_exact(&mut h).map_err(|_| err!("writes.idx: truncated"))?;
                let before = bytes_to_ref(&h);
                r.read_exact(&mut h).map_err(|_| err!("writes.idx: truncated"))?;
                let after = bytes_to_ref(&h);
                writes.push(WriteRec { copy, off, len, before, after });
            }
            out.dispatches.push(DispatchWrites { dispatch, writes });
        }
        Ok(out)
    }

    pub fn read(path: &Path) -> Result<WritesIdx> {
        let b = std::fs::read(path).map_err(|e| err!("{}: {e}", path.display()))?;
        Self::from_bytes(&b).map_err(|e| err!("{}: {}", path.display(), e.0))
    }

    pub fn write(&self, path: &Path) -> Result<()> {
        let mut f = std::fs::File::create(path)?;
        f.write_all(&self.to_bytes()?)?;
        Ok(())
    }
}

fn rd_u32(r: &mut &[u8]) -> Result<u32> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b).map_err(|_| err!("writes.idx: truncated"))?;
    Ok(u32::from_le_bytes(b))
}

fn rd_u64(r: &mut &[u8]) -> Result<u64> {
    let mut b = [0u8; 8];
    r.read_exact(&mut b).map_err(|_| err!("writes.idx: truncated"))?;
    Ok(u64::from_le_bytes(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let h = crate::hash_hex(b"x");
        let idx = WritesIdx {
            dispatches: vec![
                DispatchWrites { dispatch: 4, writes: vec![] },
                DispatchWrites {
                    dispatch: 9,
                    writes: vec![WriteRec { copy: 2, off: 65536, len: 100, before: "0".into(), after: h.clone() }],
                },
            ],
        };
        let b = idx.to_bytes().unwrap();
        assert_eq!(b.len(), 16 + 12 + 12 + 24 + 64);
        assert_eq!(WritesIdx::from_bytes(&b).unwrap(), idx);
        assert!(WritesIdx::from_bytes(&b[..b.len() - 1]).is_err());
    }
}
