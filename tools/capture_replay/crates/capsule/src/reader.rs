//! Capsule reader.

use crate::blob::BlobStore;
use crate::event::Record;
use crate::writer::Index;
use crate::{Result, err};
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

pub struct Capsule {
    pub dir: PathBuf,
    pub store: BlobStore,
}

impl Capsule {
    pub fn open(dir: impl AsRef<Path>) -> Result<Capsule> {
        let dir = dir.as_ref().to_path_buf();
        if !dir.join("events.jsonl").exists() {
            return Err(err!("{} is not a capsule (no events.jsonl)", dir.display()));
        }
        let store = BlobStore::new(dir.join("blobs"));
        Ok(Capsule { dir, store })
    }

    pub fn index(&self) -> Option<Index> {
        let s = std::fs::read_to_string(self.dir.join("index.json")).ok()?;
        serde_json::from_str(&s).ok()
    }

    /// Streaming iterator over events (checks that `seq` ascends).
    pub fn events(&self) -> Result<EventIter> {
        let f = File::open(self.dir.join("events.jsonl"))?;
        Ok(EventIter { lines: BufReader::new(f).lines(), line_no: 0, last: None })
    }

    pub fn read_events(&self) -> Result<Vec<Record>> {
        self.events()?.collect()
    }
}

pub struct EventIter {
    lines: std::io::Lines<BufReader<File>>,
    line_no: usize,
    last: Option<u64>,
}

impl Iterator for EventIter {
    type Item = Result<Record>;
    fn next(&mut self) -> Option<Result<Record>> {
        loop {
            let line = match self.lines.next()? {
                Ok(l) => l,
                Err(e) => return Some(Err(e.into())),
            };
            self.line_no += 1;
            if line.trim().is_empty() {
                continue;
            }
            let r: Record = match serde_json::from_str::<Record>(&line) {
                Ok(r) => Record { seq: r.seq, ev: r.ev.normalized() },
                Err(e) => return Some(Err(err!("events.jsonl line {}: {e}", self.line_no))),
            };
            if let Some(l) = self.last {
                if r.seq <= l {
                    return Some(Err(err!("events.jsonl line {}: seq {} not above {l}", self.line_no, r.seq)));
                }
            }
            self.last = Some(r.seq);
            return Some(Ok(r));
        }
    }
}
