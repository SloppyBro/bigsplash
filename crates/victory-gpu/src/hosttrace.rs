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
    /// A host copy exists: start, length, kind (1 card, 2 PC, 3 window),
    /// the memory's type (VirtualQuery: 0x40000 a view, 0x20000 private).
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

/// The host-trace benchmark (step 2): replays a trace's submissions through
/// the real submission code, single-threaded, and reports milliseconds per
/// frame by phase. `VICTORY_HOST_BENCH=<trace directory>`, run by hand:
/// `cargo test --release --features diagnostics -p victory-gpu --lib hostbench -- --ignored --nocapture`
/// (with the run's switch set exported, `VICTORY_D3D12_WARP=1` or on the
/// card with no game running).
///
/// v1: title memory is private, write-watched memory at the recorded
/// addresses (views and their guards are not modelled yet), filled with
/// zeros and then with the bytes refreshes moved, each submission's before
/// it; refresh, shader-write and copy steps are replayed; fills, closures,
/// textures and planes are counted, not replayed.
#[cfg(test)]
mod bench {
    use super::{Kind, step};
    use crate::object::This;

    #[test]
    #[ignore = "the host-trace benchmark, run by hand on a recorded trace"]
    fn hostbench() {
        let Some(dir) = std::env::var_os("VICTORY_HOST_BENCH").map(std::path::PathBuf::from) else {
            eprintln!("hostbench: set VICTORY_HOST_BENCH=<trace directory>");
            return;
        };
        let Some(host) = crate::host::host() else {
            eprintln!("hostbench: no host device");
            return;
        };
        let trace = super::read(&dir.join("trace.bin")).expect("trace.bin");
        // (Read as needed: a trace's bytes are gigabytes.)
        let mut bytes = std::fs::File::open(dir.join("bytes.bin")).expect("bytes.bin");
        let bytes_len = bytes.metadata().map_or(0, |m| m.len());
        let mut scratch: Vec<u8> = Vec::new();
        // The copies the steps name, joined into the memory to map.
        let mut spans: Vec<(u64, u64)> = trace
            .iter()
            .filter(|r| r.0 == Kind::Step as u64 && matches!(r.1[0], step::REFRESH | step::GPU_WRITE))
            .map(|r| (r.1[1], r.1[1] + r.1[2]))
            .filter(|&(a, e)| a >= 1 << 20 && e > a)
            .collect();
        spans.sort_unstable();
        spans.dedup();
        const GRAIN: u64 = 64 << 10;
        let mut memory: Vec<(u64, u64)> = Vec::new();
        for &(a, e) in &spans {
            let (a, e) = (a / GRAIN * GRAIN, e.div_ceil(GRAIN) * GRAIN);
            match memory.last_mut() {
                Some(last) if a <= last.1 => last.1 = last.1.max(e),
                _ => memory.push((a, e)),
            }
        }
        use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc};
        const MEM_WRITE_WATCH: u32 = 0x20_0000;
        let (mut mapped, mut refused) = (0u64, 0u64);
        for &(a, e) in &memory {
            // SAFETY: fresh memory at a fixed address of this process.
            let at = unsafe { VirtualAlloc(a as *const _, (e - a) as usize, MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE) } as u64;
            if at != a {
                refused += e - a;
                continue;
            }
            crate::watch::title_memory_allocated(a as usize, (e - a) as usize);
            mapped += e - a;
        }
        eprintln!("hostbench: {} MB of title memory could not be had at its address (left out)", refused >> 20);
        let ok = |a: u64| memory.iter().any(|&(m, e)| a >= m && a < e) && {
            use windows_sys::Win32::System::Memory::{MEMORY_BASIC_INFORMATION, VirtualQuery};
            // SAFETY: plain data filled in by the query.
            let mut info: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
            // SAFETY: a valid out pointer.
            unsafe { VirtualQuery(a as *const _, &mut info, size_of_val(&info)) };
            info.State == windows_sys::Win32::System::Memory::MEM_COMMIT && info.Type == 0x20000
        };
        spans.retain(|&(a, _)| ok(a));
        // Title buffers for the copies (windows are made by the lookups).
        let mut buffers: Vec<This> = Vec::new();
        for &(a, e) in &spans {
            buffers.push(crate::resource::test_buffer_at(a, e - a));
        }
        eprintln!(
            "hostbench: {} records, {} copies, {} MB of title memory mapped, {} MB of moved bytes",
            trace.len(),
            spans.len(),
            mapped >> 20,
            bytes_len >> 20
        );
        // Per submission: its moved bytes first (the title's writes), then
        // its steps, then the submission.
        let mut frames = 0u64;
        let mut skipped = [0u64; 10];
        let mut wall = std::time::Duration::ZERO;
        let mut submissions = 0u64;
        use crate::copystat::{C, peek};
        let take = || [peek(C::MoveUs), peek(C::WatchUs), peek(C::GuardUs), peek(C::Refreshes), peek(C::Watches), peek(C::GuardFaults)];
        // The first frames copy every copy whole (the bench starts from
        // nothing): measured from the third frame on.
        const WARM: u64 = 2;
        let mut before = take();
        let mut at = 0;
        while at < trace.len() {
            let (kind, words, _) = trace[at];
            if kind == Kind::Frame as u64 {
                frames += 1;
                if frames == WARM {
                    before = take();
                    wall = std::time::Duration::ZERO;
                    submissions = 0;
                }
            }
            if kind != Kind::Submission as u64 {
                at += 1;
                continue;
            }
            // Its records run to its end, or to the next submission's begin
            // (a submission that ended on another path has no end record).
            let end = (at + 1..trace.len())
                .find(|&i| {
                    (trace[i].0 == Kind::SubmissionEnd as u64 && trace[i].1[0] == words[0]) || trace[i].0 == Kind::Submission as u64
                })
                .unwrap_or(trace.len());
            let records = &trace[at + 1..end];
            for &(k, w, _) in records {
                if k == Kind::Moved as u64 {
                    let (dst, len, off) = (w[0], w[1] as usize, w[2] as usize);
                    use std::io::{Read, Seek, SeekFrom};
                    scratch.resize(len, 0);
                    if spans.iter().any(|&(a, e)| dst >= a && dst + len as u64 <= e)
                        && bytes.seek(SeekFrom::Start(off as u64)).is_ok()
                        && bytes.read_exact(&mut scratch).is_ok()
                    {
                        // SAFETY: mapped above (a refresh copies a copy's own memory).
                        unsafe { std::ptr::copy_nonoverlapping(scratch.as_ptr(), dst as *mut u8, len) };
                    }
                }
            }
            let list = host.new_list().expect("a host list");
            for &(k, w, _) in records {
                if k != Kind::Step as u64 {
                    continue;
                }
                match w[0] {
                    step::REFRESH | step::GPU_WRITE if spans.binary_search(&(w[1], w[1] + w[2])).is_ok() => {
                        let Some(shadow) = crate::shadow::find(w[1], w[2]) else { continue };
                        if w[0] == step::REFRESH {
                            list.defer_refresh(&shadow, w[3] as usize, w[4] as usize);
                        } else {
                            list.defer_gpu_write(&shadow, w[3] as usize, w[4] as usize);
                        }
                    }
                    step::COPY if spans.iter().any(|&(a, e)| w[3] >= a && w[3] + w[4] <= e) && spans.iter().any(|&(a, e)| w[1] >= a && w[1] + w[4] <= e) => {
                        list.defer_copy(w[3] as *mut u8, w[1] as *const u8, w[4] as usize)
                    }
                    other => skipped[other as usize % 10] += 1,
                }
            }
            list.close();
            let started = std::time::Instant::now();
            host.execute(&[&list]);
            wall += started.elapsed();
            list.reset();
            submissions += 1;
            at = if end < trace.len() && trace[end].0 == Kind::Submission as u64 { end } else { end + 1 };
        }
        let after = take();
        let frames = frames.saturating_sub(WARM);
        let per = |i: usize| (after[i] - before[i]) as f64 / frames.max(1) as f64;
        eprintln!(
            "hostbench: {frames} frames, {submissions} submissions: {:.1} ms a frame in submissions (wall); moves {:.1} ms, watch {:.1} ms, guards {:.1} ms a frame; {:.0} refreshes, {:.0} watches, {:.0} guard faults a frame; steps not replayed (by kind) {skipped:?}",
            wall.as_secs_f64() * 1e3 / frames.max(1) as f64,
            per(0) / 1e3,
            per(1) / 1e3,
            per(2) / 1e3,
            per(3),
            per(4),
            per(5)
        );
        let release = |o: This| crate::object::slot::<extern "system" fn(This) -> u32>(o, 0x10)(o);
        for b in buffers {
            release(b);
        }
    }
}
