//! The host trace (`VICTORY_HOST_TRACE=<directory>`; diagnostics builds): a
//! record of what the submitting thread does for each submission, for the
//! host-trace benchmark (drops lane, lanes/resident.md "Design: host-trace
//! benchmark"): it replays the record through the real refresh, watch,
//! guard and card-copy code, offline, so that a speed lever is screened in
//! minutes and a game run only confirms it.
//!
//! The record is `<directory>/trace.bin`: records of 48 bytes, a u64 kind
//! and five u64 words ([`Kind`] says what each holds), nanoseconds since the
//! trace began in the last. It covers `VICTORY_HOST_TRACE_FRAMES` frames
//! (30 unless given) from frame `VICTORY_HOST_TRACE_AT` (0: the first frame
//! after the switch is read) or, with `VICTORY_HOST_TRACE_WHEN=file:<path>`,
//! from the frame in which that file exists (port's VG6_TAKE_ON_LOG drops
//! one at a log line). The run's own timing is void while it records.

use std::io::Write;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// What a record holds (the words after the kind).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u64)]
pub(crate) enum Kind {
    /// A frame began: its number.
    Frame = 1,
    /// A submission's preparing began: its number.
    Submission = 2,
    /// It ended: its number, microseconds it took.
    SubmissionEnd = 3,
    /// A list's step (`crate::host` `Step`): step kind ([`Step`]), the
    /// copy's start and length (0 for none), offset or address, bytes.
    Step = 4,
    /// The card step's send-up for one copy: copy start, length, ranges,
    /// bytes.
    CardSend = 5,
    /// A host copy exists: start, length, kind (1 card, 2 PC, 3 window).
    Copy = 6,
    /// A refresh copied title memory into a copy: title address, bytes,
    /// where the bytes are in `bytes.bin`, the copy's start.
    Moved = 7,
}

/// Step kinds ([`Kind::Step`]'s first word).
pub(crate) mod step {
    pub(crate) const COPY: u64 = 1;
    pub(crate) const FILL: u64 = 2;
    pub(crate) const PLACED: u64 = 3;
    pub(crate) const REFRESH: u64 = 4;
    pub(crate) const RUN: u64 = 5;
    pub(crate) const HOST: u64 = 6;
    pub(crate) const GPU_WRITE: u64 = 7;
    pub(crate) const TEXTURE: u64 = 8;
    pub(crate) const PLANE: u64 = 9;
}

struct Settings {
    dir: std::path::PathBuf,
    frames: u64,
    at: u64,
    when: Option<std::path::PathBuf>,
}

fn settings() -> Option<&'static Settings> {
    static S: OnceLock<Option<Settings>> = OnceLock::new();
    S.get_or_init(|| {
        let dir = std::env::var_os("VICTORY_HOST_TRACE").filter(|d| !d.is_empty())?;
        let num = |name: &str, default: u64| std::env::var(name).ok().and_then(|v| v.trim().parse().ok()).unwrap_or(default);
        let when = std::env::var("VICTORY_HOST_TRACE_WHEN").ok().and_then(|w| w.strip_prefix("file:").map(std::path::PathBuf::from));
        Some(Settings { dir: dir.into(), frames: num("VICTORY_HOST_TRACE_FRAMES", 30), at: num("VICTORY_HOST_TRACE_AT", 0), when })
    })
    .as_ref()
}

/// Whether records are being taken now.
static RECORDING: AtomicBool = AtomicBool::new(false);
/// Frames left to record.
static LEFT: AtomicU64 = AtomicU64::new(0);
static DONE: AtomicBool = AtomicBool::new(false);
static OUT: Mutex<Option<(std::io::BufWriter<std::fs::File>, std::time::Instant)>> = Mutex::new(None);
/// `bytes.bin`: the title bytes refreshes copied ([`Kind::Moved`]), and its length.
static BYTES: Mutex<Option<(std::io::BufWriter<std::fs::File>, u64)>> = Mutex::new(None);

/// Whether records are being taken (cheap: one load).
#[inline]
pub(crate) fn recording() -> bool {
    RECORDING.load(Ordering::Relaxed)
}

/// A frame began (`crate::queue`, beside the fault book's): arms, counts
/// and ends the window.
pub(crate) fn frame(number: u64) {
    let Some(s) = settings() else { return };
    if DONE.load(Ordering::Relaxed) {
        return;
    }
    if !recording() {
        let due = match &s.when {
            Some(file) => file.exists(),
            None => number >= s.at,
        };
        if !due {
            return;
        }
        if std::fs::create_dir_all(&s.dir).is_err() {
            DONE.store(true, Ordering::Relaxed);
            return;
        }
        let Ok(file) = std::fs::File::create(s.dir.join("trace.bin")) else {
            DONE.store(true, Ordering::Relaxed);
            return;
        };
        *OUT.lock().unwrap_or_else(|e| e.into_inner()) = Some((std::io::BufWriter::with_capacity(1 << 22, file), std::time::Instant::now()));
        if let Ok(file) = std::fs::File::create(s.dir.join("bytes.bin")) {
            *BYTES.lock().unwrap_or_else(|e| e.into_inner()) = Some((std::io::BufWriter::with_capacity(1 << 24, file), 0));
        }
        LEFT.store(s.frames, Ordering::Relaxed);
        RECORDING.store(true, Ordering::Release);
        tracing::info!(frame = number, frames = s.frames, dir = %s.dir.display(), "host trace: recording (this run's timing is void)");
        crate::shadow::trace_copies();
    } else if LEFT.fetch_sub(1, Ordering::Relaxed) <= 1 {
        RECORDING.store(false, Ordering::Release);
        DONE.store(true, Ordering::Relaxed);
        if let Some((mut out, _)) = OUT.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = out.flush();
        }
        if let Some((mut out, _)) = BYTES.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = out.flush();
        }
        tracing::info!(frame = number, "host trace: done");
        return;
    }
    note(Kind::Frame, [number, 0, 0, 0, 0]);
}

/// One record ([`Kind`] says what `words` hold).
pub(crate) fn note(kind: Kind, words: [u64; 5]) {
    if !recording() {
        return;
    }
    let mut out = OUT.lock().unwrap_or_else(|e| e.into_inner());
    let Some((out, began)) = out.as_mut() else { return };
    let ns = began.elapsed().as_nanos() as u64;
    let mut record = [0u8; 56];
    record[0..8].copy_from_slice(&(kind as u64).to_le_bytes());
    for (i, w) in words.iter().enumerate() {
        record[8 + 8 * i..16 + 8 * i].copy_from_slice(&w.to_le_bytes());
    }
    record[48..56].copy_from_slice(&ns.to_le_bytes());
    let _ = out.write_all(&record);
}

/// A refresh copied `bytes` of title memory at `at` into the copy that
/// starts at `copy`.
pub(crate) fn moved(at: u64, bytes: &[u8], copy: u64) {
    if !recording() {
        return;
    }
    let offset = {
        let mut out = BYTES.lock().unwrap_or_else(|e| e.into_inner());
        let Some((out, len)) = out.as_mut() else { return };
        let offset = *len;
        if out.write_all(bytes).is_err() {
            return;
        }
        *len += bytes.len() as u64;
        offset
    };
    note(Kind::Moved, [at, bytes.len() as u64, offset, copy, 0]);
}

/// A list's step ([`step`] kinds).
pub(crate) fn step(kind: u64, copy: (u64, u64), at: u64, len: u64) {
    note(Kind::Step, [kind, copy.0, copy.1, at, len]);
}

/// Reads a trace back (the benchmark, tests): (kind, words, nanoseconds).
pub(crate) fn read(path: &std::path::Path) -> std::io::Result<Vec<(u64, [u64; 5], u64)>> {
    let bytes = std::fs::read(path)?;
    Ok(bytes
        .chunks_exact(56)
        .map(|r| {
            let w = |i: usize| u64::from_le_bytes(r[i..i + 8].try_into().unwrap_or_default());
            (w(0), [w(8), w(16), w(24), w(32), w(40)], w(48))
        })
        .collect())
}

/// Tests: starts and stops a recording into `dir` by hand.
#[cfg(test)]
pub(crate) fn test_record(dir: &std::path::Path, on: bool) {
    if on {
        std::fs::create_dir_all(dir).unwrap();
        let file = std::fs::File::create(dir.join("trace.bin")).unwrap();
        *OUT.lock().unwrap_or_else(|e| e.into_inner()) = Some((std::io::BufWriter::new(file), std::time::Instant::now()));
        let bytes = std::fs::File::create(dir.join("bytes.bin")).unwrap();
        *BYTES.lock().unwrap_or_else(|e| e.into_inner()) = Some((std::io::BufWriter::new(bytes), 0));
        RECORDING.store(true, Ordering::Release);
    } else {
        RECORDING.store(false, Ordering::Release);
        if let Some((mut out, _)) = OUT.lock().unwrap_or_else(|e| e.into_inner()).take() {
            out.flush().unwrap();
        }
        if let Some((mut out, _)) = BYTES.lock().unwrap_or_else(|e| e.into_inner()).take() {
            out.flush().unwrap();
        }
    }
}
