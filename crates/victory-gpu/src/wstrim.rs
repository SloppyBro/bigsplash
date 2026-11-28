//! Working-set trimmer (`VICTORY_TRIM_BELOW_MB`, off by default): while the PC is short of memory,
//! the process's pages go back to the system a piece at a time, on a thread of its own.
//!
//! Port of advantyx/VIctyx 244afe77 (crates/victory-gpu/src/residency.rs: `trim`, `trim_gently`,
//! `working_set`), its measurements quoted as theirs. Most of what the process holds is touched once
//! and not again: the title's pages that streaming wrote, host copies made when the world loaded,
//! records and the driver's. Their run mem-trim, standing in the world at 380 s with 18.1 GB in the
//! working set: emptied, 3.2 GB came back in the next 45 s, the PC had 6 GB more free, and the frame
//! rate did not move (27.4-27.6 fps before and after). Windows trims a process like this only when it
//! is nearly out of memory. What is touched again comes back from the standby list, or from the page
//! file if the system used that memory meanwhile.
//!
//! Here (lab 2026-11-28): on cgbase runs the private commit is 36-38 GB and the working set 31-35 GB
//! on a 64 GB PC, the page file peaking at 33 GB, and the RT first-load bursts line up with the whole
//! process starving (vrt). Opt-in, unlike VIctyx (8 GiB there): `VICTORY_TRIM_BELOW_MB=<MB>` trims
//! while less than that much of the PC's memory is available; unset or 0, never.
//! `VICTORY_TRIM_GENTLE=0`: one `EmptyWorkingSet` call instead of pieces.

use std::sync::OnceLock;

const MIB: u64 = 1 << 20;
const GIB: u64 = 1 << 30;

/// Seconds at least between two trims.
const TRIM_EVERY_S: u64 = 30;
/// How much the working set grows from what came back after a trim before the next.
const TRIM_GROWTH: u64 = 2 * GIB;

fn memory_status() -> Option<windows_sys::Win32::System::SystemInformation::MEMORYSTATUSEX> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: the call fills in a correctly sized structure.
    let mut status: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    status.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    // SAFETY: as above.
    (unsafe { GlobalMemoryStatusEx(&mut status) } != 0).then_some(status)
}

/// The PC's memory for the memory minute line: (available physical, commit charge in use, commit
/// limit), in bytes (0s if not known).
pub(crate) fn pc_memory() -> [u64; 3] {
    memory_status().map_or([0; 3], |s| [s.ullAvailPhys, s.ullTotalPageFile.saturating_sub(s.ullAvailPageFile), s.ullTotalPageFile])
}

/// Below this much of the PC's memory available the working set is trimmed; 0: never (the default).
fn trim_below() -> u64 {
    static BELOW: OnceLock<u64> = OnceLock::new();
    *BELOW.get_or_init(|| {
        std::env::var("VICTORY_TRIM_BELOW_MB").ok().and_then(|v| v.trim().parse::<u64>().ok()).map_or(0, |mb| mb * MIB)
    })
}

/// Whether a trim goes a piece at a time ([`trim_gently`]).
fn gently() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_TRIM_GENTLE").is_none_or(|v| v != "0"))
}

/// Takes the pages of the process's memory out of its working set a piece at a time, pausing
/// between pieces: everything committed but programs and libraries and write-combined memory
/// (buffers shared with the card, which the CPU writes and whose pages the driver holds anyway),
/// and no page without access (guards). Returns the calls made.
///
/// VIctyx: one call emptying the working set took 1-2 s, the process's page faults waiting all
/// that time (28 to 20 fps, 32 to 25 in the next 5 s). `VirtualUnlock` of pages that are not locked
/// takes them out of the working set; asked for 16 MiB at a time, with a pause of 2 ms after every
/// 64 MiB or 256 calls, no thread waits long.
fn trim_gently() -> u64 {
    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEM_IMAGE, MEMORY_BASIC_INFORMATION, PAGE_WRITECOMBINE, VirtualQuery, VirtualUnlock,
    };
    const PIECE: usize = 16 << 20;
    const PAUSE_BYTES: usize = 64 << 20;
    const PAUSE_CALLS: u64 = 256;
    let mut regions: Vec<(usize, usize)> = Vec::new();
    let mut at = 0usize;
    loop {
        // SAFETY: plain data filled in by the query.
        let mut m: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: a valid out pointer of the right size.
        if unsafe { VirtualQuery(at as *const _, &mut m, size_of_val(&m)) } == 0 {
            break;
        }
        let (base, len) = (m.BaseAddress as usize, m.RegionSize);
        if m.State == MEM_COMMIT && m.Type != MEM_IMAGE && m.Protect & PAGE_WRITECOMBINE == 0 && m.Protect & 0xff > 1 {
            regions.push((base, len));
        }
        match base.checked_add(len) {
            Some(next) if next > at => at = next,
            _ => break,
        }
    }
    let (mut calls, mut since_bytes, mut since_calls) = (0u64, 0usize, 0u64);
    for (base, len) in regions {
        let mut from = base;
        while from < base + len {
            let n = PIECE.min(base + len - from);
            // SAFETY: committed pages of ours; they leave the working set only (they are not
            // locked, so the call "fails" as documented).
            unsafe { VirtualUnlock(from as *const _, n) };
            calls += 1;
            since_calls += 1;
            since_bytes += n;
            from += n;
            if since_bytes >= PAUSE_BYTES || since_calls >= PAUSE_CALLS {
                std::thread::sleep(std::time::Duration::from_millis(2));
                (since_bytes, since_calls) = (0, 0);
            }
        }
    }
    calls
}

/// The process's working set, in bytes (0 if not known).
fn working_set() -> u64 {
    use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    // SAFETY: plain data the call fills in, of the size given.
    unsafe {
        let mut c: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        c.cb = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        if K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) == 0 {
            return 0;
        }
        c.WorkingSetSize as u64
    }
}

/// Since the start: trims, and the working set they gave back (MiB, before minus 5 s after).
pub(crate) static TRIMS: [std::sync::atomic::AtomicU64; 2] = [const { std::sync::atomic::AtomicU64::new(0) }; 2];

/// The trimmer's loop: every 2 s, while the PC has less than [`trim_below`] available, at most every
/// [`TRIM_EVERY_S`] and only once the working set grew [`TRIM_GROWTH`] past what came back after the
/// last trim.
fn trim() {
    use std::sync::atomic::Ordering::Relaxed;
    use windows_sys::Win32::System::ProcessStatus::K32EmptyWorkingSet;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let below = trim_below();
    let mut last: Option<std::time::Instant> = None;
    let mut kept = 0u64;
    loop {
        std::thread::sleep(std::time::Duration::from_secs(2));
        let Some(status) = memory_status() else { continue };
        if status.ullAvailPhys >= below || last.is_some_and(|t| t.elapsed().as_secs() < TRIM_EVERY_S) {
            continue;
        }
        let set = working_set();
        if set < kept + TRIM_GROWTH {
            continue;
        }
        let started = std::time::Instant::now();
        let frame = crate::frame::current();
        let (ok, calls) = if gently() {
            (true, trim_gently())
        } else {
            // SAFETY: our own process; pages leave the working set only.
            (unsafe { K32EmptyWorkingSet(GetCurrentProcess()) } != 0, 1)
        };
        let ms = started.elapsed().as_millis() as u64;
        let frames = crate::frame::current().saturating_sub(frame);
        last = Some(std::time::Instant::now());
        std::thread::sleep(std::time::Duration::from_secs(5));
        kept = working_set();
        let after = memory_status().map_or(0, |s| s.ullAvailPhys);
        TRIMS[0].fetch_add(1, Relaxed);
        TRIMS[1].fetch_add(set.saturating_sub(kept) >> 20, Relaxed);
        tracing::info!(
            ok,
            ms,
            calls,
            frames,
            working_set_before_mib = set >> 20,
            working_set_5s_after_mib = kept >> 20,
            available_before_mib = status.ullAvailPhys >> 20,
            available_after_mib = after >> 20,
            "working set trimmed: the PC was short of memory (VICTORY_TRIM_BELOW_MB)"
        );
    }
}

/// Starts the trimmer once, if it is asked for. Called by the texture sweep before submissions.
pub(crate) fn start() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        if trim_below() > 0 {
            let _ = std::thread::Builder::new().name("victory-trim".into()).stack_size(64 << 10).spawn(trim);
        }
    });
}
