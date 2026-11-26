//! Content-addressed blob storage: `blobs/<blake3 hex>.zst`.

use crate::{CHUNK, DROPPED, Result, ZERO, chunk_count, chunk_len, err, hash_hex};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

/// zstd level used for all blobs (1: captures write them inside the title's frame).
pub const ZSTD_LEVEL: i32 = 1;

/// A list of blob directories searched in order (a capsule's `blobs/` first, then extra stores
/// such as a replay output directory).
#[derive(Clone, Debug, Default)]
pub struct BlobStore {
    pub dirs: Vec<PathBuf>,
}

impl BlobStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        BlobStore { dirs: vec![dir.into()] }
    }

    pub fn add_dir(&mut self, dir: impl Into<PathBuf>) {
        let d = dir.into();
        if !self.dirs.contains(&d) {
            self.dirs.push(d);
        }
    }

    pub fn path(&self, hash: &str) -> Option<PathBuf> {
        self.dirs.iter().map(|d| d.join(format!("{hash}.zst"))).find(|p| p.exists())
    }

    pub fn contains(&self, hash: &str) -> bool {
        hash == ZERO || self.path(hash).is_some()
    }

    /// Decompressed contents of a blob (not valid for `"0"`/`"-"`, whose length is contextual).
    pub fn get(&self, hash: &str) -> Result<Vec<u8>> {
        if hash.is_empty() {
            return Ok(Vec::new());
        }
        let p = self.path(hash).ok_or_else(|| err!("blob {hash} missing"))?;
        let raw = fs::read(&p)?;
        zstd::decode_all(&raw[..]).map_err(|e| err!("blob {hash}: zstd: {e}"))
    }

    /// Contents of a chunk reference with expected length `len`.
    pub fn chunk(&self, r: &str, len: usize) -> Result<Vec<u8>> {
        if r == ZERO || r == DROPPED {
            return Ok(vec![0; len]);
        }
        let mut b = self.get(r)?;
        if b.len() != len {
            return Err(err!("chunk {r}: length {} != expected {len}", b.len()));
        }
        b.truncate(len);
        Ok(b)
    }

    /// Concatenate `chunks` describing a `len`-byte region.
    pub fn read_chunks(&self, chunks: &[String], len: u64) -> Result<Vec<u8>> {
        if chunks.len() != chunk_count(len) {
            return Err(err!("{} chunks for {len} bytes (expected {})", chunks.len(), chunk_count(len)));
        }
        let mut out = Vec::with_capacity(len as usize);
        for (i, c) in chunks.iter().enumerate() {
            out.extend_from_slice(&self.chunk(c, chunk_len(len, i))?);
        }
        Ok(out)
    }

    /// Verify that the blob exists, decompresses and hashes to its name. Returns raw length.
    pub fn verify(&self, hash: &str) -> Result<usize> {
        let b = self.get(hash)?;
        let h = hash_hex(&b);
        if h != hash {
            return Err(err!("blob {hash}: content hashes to {h}"));
        }
        Ok(b.len())
    }
}

/// Write `bytes` as a blob into `dir` unless it already exists. Returns (hash, stored size or 0
/// when it already existed).
pub fn write_blob(dir: &Path, bytes: &[u8]) -> Result<(String, u64)> {
    let h = hash_hex(bytes);
    let p = dir.join(format!("{h}.zst"));
    if p.exists() {
        return Ok((h, 0));
    }
    let z = zstd::encode_all(bytes, ZSTD_LEVEL).map_err(|e| err!("zstd: {e}"))?;
    let tmp = dir.join(format!("{h}.zst.tmp{:?}", std::thread::current().id()).replace(['(', ')'], ""));
    {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(&z)?;
    }
    if fs::rename(&tmp, &p).is_err() {
        // Another writer won the race; keep theirs.
        let _ = fs::remove_file(&tmp);
    }
    Ok((h, z.len() as u64))
}

/// Split `bytes` into chunk references, writing non-zero chunks into `dir`.
pub fn write_chunks(dir: &Path, bytes: &[u8]) -> Result<Vec<String>> {
    bytes
        .chunks(CHUNK)
        .map(|c| if c.iter().all(|&b| b == 0) { Ok(ZERO.to_string()) } else { write_blob(dir, c).map(|r| r.0) })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_zero() {
        let d = std::env::temp_dir().join(format!("capsule_blob_{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        let mut data = vec![0u8; CHUNK * 2 + 10];
        data[CHUNK + 5] = 7;
        let refs = write_chunks(&d, &data).unwrap();
        assert_eq!(refs.len(), 3);
        assert_eq!(refs[0], "0");
        assert_eq!(refs[2], "0");
        let s = BlobStore::new(&d);
        assert_eq!(s.read_chunks(&refs, data.len() as u64).unwrap(), data);
        assert_eq!(s.verify(&refs[1]).unwrap(), CHUNK);
        assert!(s.read_chunks(&refs, 5).is_err());
        fs::remove_dir_all(&d).unwrap();
    }
}
