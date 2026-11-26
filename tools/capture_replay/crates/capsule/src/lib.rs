//! On-disk capture format ("capsule") for the RDNA2-on-D3D12 translation layer.
//!
//! A capsule is a directory:
//! * `events.jsonl` – one JSON object per line, `seq` strictly ascending, `type` names the event
//!   (`kind` is already a field of `page_map`).
//! * `blobs/<blake3 hex>.zst` – content-addressed, zstd-compressed blobs. Memory contents are
//!   split into 64 KiB chunks; a chunk that is entirely zero is the literal `"0"` and has no file.
//! * `index.json` – summary written by [`Writer::close`].
//!
//! See `REPORT.md` at the workspace root for the full specification.

pub mod blob;
pub mod diff;
pub mod event;
pub mod idx;
pub mod reader;
pub mod sidecar;
pub mod state;
pub mod synth;
pub mod tools;
pub mod writer;

pub use blob::BlobStore;
pub use event::{Event, Launch, Record};
pub use idx::{DispatchWrites, WriteRec, WritesIdx};
pub use reader::Capsule;
pub use state::State;
pub use writer::{Index, Writer};

/// Size of a memory chunk / copy piece.
pub const CHUNK: usize = 65536;
/// Chunk reference for an all-zero chunk.
pub const ZERO: &str = "0";
/// Chunk reference for a chunk removed by `capsule shrink` (contents unknown, read as zero).
pub const DROPPED: &str = "-";
/// Pseudo copy id that names the guest-address directory buffer in `root_views`.
pub const DIR_COPY: u64 = u64::MAX;
/// Pseudo heap id that names the replayer's per-copy raw-view region in `tables`.
pub const COPY_HEAP: u32 = u32::MAX;
/// Pseudo physical section used for guest addresses without a `page_map` (identity mapping).
pub const UNMAPPED_SECTION: u32 = u32::MAX;
/// Guest addresses are 40 bits wide.
pub const VA_BITS: u32 = 40;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error(format!("io: {e}"))
    }
}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Error(format!("json: {e}"))
    }
}

pub type Result<T> = std::result::Result<T, Error>;

#[macro_export]
macro_rules! err {
    ($($t:tt)*) => { $crate::Error(format!($($t)*)) };
}

/// blake3 hash of `bytes` as lowercase hex.
pub fn hash_hex(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

/// Chunk reference for `bytes`: `"0"` if all zero, otherwise the blake3 hex.
pub fn chunk_ref(bytes: &[u8]) -> String {
    if bytes.iter().all(|&b| b == 0) { ZERO.to_string() } else { hash_hex(bytes) }
}

/// Number of chunks needed for `len` bytes.
pub fn chunk_count(len: u64) -> usize {
    len.div_ceil(CHUNK as u64) as usize
}

/// Length of chunk `i` of a `len`-byte region.
pub fn chunk_len(len: u64, i: usize) -> usize {
    let start = i as u64 * CHUNK as u64;
    (len.saturating_sub(start)).min(CHUNK as u64) as usize
}

/// Parse a number written as decimal or `0x` hex.
pub fn parse_u64(s: &str) -> Result<u64> {
    let s = s.trim().replace('_', "");
    let r = if let Some(h) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u64::from_str_radix(h, 16)
    } else {
        s.parse()
    };
    r.map_err(|_| err!("bad number '{s}'"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunk_math() {
        assert_eq!(chunk_count(0), 0);
        assert_eq!(chunk_count(1), 1);
        assert_eq!(chunk_count(65536), 1);
        assert_eq!(chunk_count(65537), 2);
        assert_eq!(chunk_len(65537, 1), 1);
        assert_eq!(chunk_len(65537, 0), 65536);
        assert_eq!(chunk_ref(&[0; 10]), "0");
        assert_eq!(chunk_ref(b"abc").len(), 64);
        assert_eq!(parse_u64("0x10").unwrap(), 16);
        assert_eq!(parse_u64("1_000").unwrap(), 1000);
    }
}
