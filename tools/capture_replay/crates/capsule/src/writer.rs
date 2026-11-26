//! Streaming, thread-safe, deduplicating capsule writer.

use crate::blob::write_blob;
use crate::event::{Event, Record};
use crate::{CHUNK, Result, ZERO, err};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Contents of `index.json`.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Index {
    pub format: u32,
    pub events: u64,
    pub last_seq: u64,
    pub kinds: BTreeMap<String, u64>,
    pub blobs: u64,
    pub blob_raw_bytes: u64,
    pub blob_stored_bytes: u64,
}

pub const FORMAT_VERSION: u32 = 1;

struct Inner {
    out: Option<BufWriter<File>>,
    next_seq: u64,
    index: Index,
}

pub struct Writer {
    dir: PathBuf,
    blobs_dir: PathBuf,
    inner: Mutex<Inner>,
    seen: Mutex<HashSet<String>>,
}

impl Writer {
    /// Open a closed capsule to add events after its last (`victory replay --capsule`: the
    /// replay's before/after states). Blobs already there are not written again; `close`
    /// writes `index.json` again with the new events counted.
    pub fn append(dir: impl AsRef<Path>) -> Result<Writer> {
        let dir = dir.as_ref().to_path_buf();
        let blobs_dir = dir.join("blobs");
        let index: Index = serde_json::from_str(&fs::read_to_string(dir.join("index.json"))?)?;
        let out = BufWriter::new(fs::OpenOptions::new().append(true).open(dir.join("events.jsonl"))?);
        let seen = fs::read_dir(&blobs_dir)?
            .filter_map(|e| e.ok()?.file_name().to_str()?.strip_suffix(".zst").map(str::to_owned))
            .collect();
        Ok(Writer {
            dir,
            blobs_dir,
            inner: Mutex::new(Inner { out: Some(out), next_seq: index.last_seq + 1, index }),
            seen: Mutex::new(seen),
        })
    }

    /// Create a new capsule directory (must not already contain `events.jsonl`).
    pub fn create(dir: impl AsRef<Path>) -> Result<Writer> {
        let dir = dir.as_ref().to_path_buf();
        let blobs_dir = dir.join("blobs");
        fs::create_dir_all(&blobs_dir)?;
        let ev = dir.join("events.jsonl");
        if ev.exists() {
            return Err(err!("{} already exists", ev.display()));
        }
        let out = BufWriter::new(File::create(ev)?);
        Ok(Writer {
            dir,
            blobs_dir,
            inner: Mutex::new(Inner {
                out: Some(out),
                next_seq: 0,
                index: Index { format: FORMAT_VERSION, ..Default::default() },
            }),
            seen: Mutex::new(HashSet::new()),
        })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Store a whole blob (any size) and return its hash. Empty input returns "".
    pub fn put_blob(&self, bytes: &[u8]) -> Result<String> {
        if bytes.is_empty() {
            return Ok(String::new());
        }
        let h = crate::hash_hex(bytes);
        if self.seen.lock().unwrap().contains(&h) {
            return Ok(h);
        }
        // Remembered as stored only once written (a failed write is tried again next time).
        let (h2, stored) = write_blob(&self.blobs_dir, bytes)?;
        debug_assert_eq!(h, h2);
        if !self.seen.lock().unwrap().insert(h.clone()) {
            return Ok(h);
        }
        let mut g = self.inner.lock().unwrap();
        g.index.blobs += 1;
        g.index.blob_raw_bytes += bytes.len() as u64;
        g.index.blob_stored_bytes += stored;
        Ok(h)
    }

    /// Split into 64 KiB chunks; all-zero chunks become "0". Big inputs are hashed, compressed
    /// and written on up to 8 threads (a blob is a file each: one 64 MiB copy is 1024 of them,
    /// about a second on one thread, which a capture spent inside the title's frame).
    pub fn put_chunks(&self, bytes: &[u8]) -> Result<Vec<String>> {
        let one = |c: &[u8]| if c.iter().all(|&b| b == 0) { Ok(ZERO.to_string()) } else { self.put_blob(c) };
        let chunks: Vec<&[u8]> = bytes.chunks(CHUNK).collect();
        if chunks.len() < 16 {
            return chunks.into_iter().map(one).collect();
        }
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8);
        let per = chunks.len().div_ceil(threads);
        let parts: Vec<Result<Vec<String>>> = std::thread::scope(|s| {
            let handles: Vec<_> = chunks.chunks(per).map(|part| s.spawn(move || part.iter().map(|c| one(c)).collect())).collect();
            handles.into_iter().map(|h| h.join().unwrap_or_else(|_| Err(crate::err!("put_chunks: a thread panicked")))).collect()
        });
        let mut out = Vec::with_capacity(chunks.len());
        for p in parts {
            out.extend(p?);
        }
        Ok(out)
    }

    /// Bytes of blob files written so far (after dedup and compression).
    pub fn stored_bytes(&self) -> u64 {
        self.inner.lock().unwrap().index.blob_stored_bytes
    }

    /// Append an event; returns its `seq`.
    pub fn emit(&self, ev: Event) -> Result<u64> {
        let mut g = self.inner.lock().unwrap();
        let seq = g.next_seq;
        let rec = Record { seq, ev };
        let line = serde_json::to_string(&rec)?;
        let out = g.out.as_mut().ok_or_else(|| err!("writer closed"))?;
        out.write_all(line.as_bytes())?;
        out.write_all(b"\n")?;
        g.next_seq += 1;
        g.index.events += 1;
        g.index.last_seq = seq;
        *g.index.kinds.entry(rec.ev.kind().to_string()).or_default() += 1;
        Ok(seq)
    }

    /// Write the buffered events to the file (a run that is killed keeps what was flushed).
    pub fn flush(&self) -> Result<()> {
        if let Some(out) = self.inner.lock().unwrap().out.as_mut() {
            out.flush()?;
        }
        Ok(())
    }

    /// Flush events and write `index.json`.
    pub fn close(&self) -> Result<Index> {
        let mut g = self.inner.lock().unwrap();
        if let Some(mut out) = g.out.take() {
            out.flush()?;
        }
        let idx = g.index.clone();
        fs::write(self.dir.join("index.json"), serde_json::to_string_pretty(&idx)?)?;
        Ok(idx)
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        if let Ok(mut g) = self.inner.lock() {
            if let Some(out) = g.out.as_mut() {
                let _ = out.flush();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reader::Capsule;
    use std::sync::Arc;

    #[test]
    fn concurrent_dedup() {
        let d = std::env::temp_dir().join(format!("capsule_writer_{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let w = Arc::new(Writer::create(&d).unwrap());
        let mut hs = Vec::new();
        for t in 0..4u8 {
            let w = w.clone();
            hs.push(std::thread::spawn(move || {
                for i in 0..10u8 {
                    let data = vec![i + 1; 1000];
                    let c = w.put_chunks(&data).unwrap();
                    w.emit(Event::Label { text: format!("{t}:{i}:{}", c[0]) }).unwrap();
                }
            }));
        }
        for h in hs {
            h.join().unwrap();
        }
        let idx = w.close().unwrap();
        assert_eq!(idx.events, 40);
        assert_eq!(idx.blobs, 10);
        let cap = Capsule::open(&d).unwrap();
        let evs = cap.read_events().unwrap();
        assert!(evs.windows(2).all(|p| p[0].seq < p[1].seq));
        assert_eq!(fs::read_dir(d.join("blobs")).unwrap().count(), 10);
        fs::remove_dir_all(&d).unwrap();
    }
}
