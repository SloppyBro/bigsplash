//! Memory `allocate_upload` (`list.rs`) hands out: the title's CPU writes
//! it and its shaders read it at the same address (the structure builder's
//! instance descriptions lie there).
//!
//! The console's GPU addresses have 40 bits, and a translated shader that
//! reads by address has no more (`victory_shader`'s `Lower::memory`): memory
//! from the process heap lies above 2^40 and was read at another address, as
//! zeros. So this memory is taken in blocks of 64 KiB out of arenas in
//! [4 GiB, 2^37), as upstream VIctory 0f637570 and 6d021fe3 place it (there
//! an allocation of its own each). An arena is a title buffer to the host
//! copies ([`crate::shadow`]) and lives as long as the process: the directory
//! of memory by address ([`crate::memory`]) keeps the copy it found at an
//! address for good, so the same addresses must stay the same copy.
//! `VICTORY_UPLOAD_LOW=0`: from the process heap, as before.

use std::sync::{Mutex, OnceLock};

/// What blocks are cut on: a page of the directory of memory by address.
const BLOCK: usize = 64 << 10;
/// An arena's size, if one request does not need more.
const ARENA: usize = 4 << 20;

struct Arena {
    at: usize,
    /// Per block whether it is handed out.
    taken: Vec<bool>,
}

static ARENAS: Mutex<Vec<Arena>> = Mutex::new(Vec::new());

/// Upload memory of one request, zeroed, given back when dropped.
pub(crate) struct Upload(Kind);

enum Kind {
    /// Address, bytes.
    Low(usize, usize),
    Heap(Vec<u8>),
}

fn low() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_UPLOAD_LOW").is_none_or(|v| v != "0"))
}

/// The first place of `n` free blocks side by side.
fn gap(taken: &[bool], n: usize) -> Option<usize> {
    let mut free = 0;
    for (i, &t) in taken.iter().enumerate() {
        free = if t { 0 } else { free + 1 };
        if free == n {
            return Some(i + 1 - n);
        }
    }
    None
}

/// Address room in [4 GiB, 2^37) reserved before the title fills that window
/// (`VICTORY_ARENAS_MB`, lab 2026-11-28; unset or 0: none, as before). The
/// title's own mappings fill the window as it streams: memory by address
/// ([`crate::memory`]) then got no more arenas past 13 (832 MB; vrt,
/// burstprof4), and 1,200-2,700 pages a frame without a copy read zeros and
/// lost the structure builder's stores. [`reserve`] takes its places from
/// this room first (committed on demand), then from the window as before.
struct Room {
    at: usize,
    len: usize,
    /// The first byte never handed out.
    next: usize,
    /// Places given back (decommitted): address, bytes.
    free: Vec<(usize, usize)>,
}

impl Room {
    /// A place of `len` bytes (rounded up to 64 KiB) in the room, committed and zeroed.
    fn take(&mut self, len: usize) -> Option<usize> {
        use windows_sys::Win32::System::Memory::{MEM_COMMIT, PAGE_READWRITE, VirtualAlloc};
        let len = len.next_multiple_of(BLOCK);
        let at = match self.free.iter().position(|&(_, n)| n == len) {
            Some(i) => self.free.swap_remove(i).0,
            None if self.next + len <= self.at + self.len => {
                self.next += len;
                self.next - len
            }
            None => return None,
        };
        // SAFETY: a place of the reservation of ours; fresh committed pages are zero.
        let done = unsafe { VirtualAlloc(at as *const _, len, MEM_COMMIT, PAGE_READWRITE) } as usize;
        if done != at {
            self.free.push((at, len));
            return None;
        }
        Some(at)
    }

    /// Whether `[at, at + len)` is a place of the room; then it is decommitted and kept.
    fn give(&mut self, at: usize, len: usize) -> bool {
        use windows_sys::Win32::System::Memory::{MEM_DECOMMIT, VirtualFree};
        if at < self.at || at >= self.at + self.len {
            return false;
        }
        let len = len.next_multiple_of(BLOCK);
        // SAFETY: committed pages of the room, no longer used.
        unsafe { VirtualFree(at as *mut _, len, MEM_DECOMMIT) };
        self.free.push((at, len));
        true
    }
}

static ROOM: Mutex<Option<Room>> = Mutex::new(None);

/// The room's bytes once reserved (0: none), for [`reserve_room`] to run once.
static ROOM_ONCE: OnceLock<usize> = OnceLock::new();

/// A reservation of `len` bytes in [4 GiB, 2^37), write-watched, nothing committed; with
/// `commit` committed too.
fn window(len: usize, commit: bool) -> Option<usize> {
    use windows_sys::Win32::System::Memory::{
        MEM_ADDRESS_REQUIREMENTS, MEM_COMMIT, MEM_EXTENDED_PARAMETER, MEM_RESERVE, MemExtendedParameterAddressRequirements,
        PAGE_NOACCESS, PAGE_READWRITE, VirtualAlloc2,
    };
    const MEM_WRITE_WATCH: u32 = 0x20_0000;
    let mut requirements = MEM_ADDRESS_REQUIREMENTS {
        LowestStartingAddress: (1usize << 32) as *mut _,
        HighestEndingAddress: ((1usize << 37) - 1) as *mut _,
        Alignment: 0,
    };
    let mut parameter = MEM_EXTENDED_PARAMETER::default();
    parameter.Anonymous1._bitfield = MemExtendedParameterAddressRequirements as u64;
    parameter.Anonymous2.Pointer = (&raw mut requirements).cast();
    let (kind, protect) = if commit { (MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) } else { (MEM_RESERVE, PAGE_NOACCESS) };
    // SAFETY: a fresh allocation; the parameter points at `requirements`, which outlives the call.
    let at = unsafe {
        VirtualAlloc2(std::ptr::null_mut(), std::ptr::null(), len, kind | MEM_WRITE_WATCH, protect, &mut parameter, 1)
    } as usize;
    (at != 0).then_some(at)
}

/// Reserves the room once (`VICTORY_ARENAS_MB`), as early as the title lets us: its device
/// configuration and creation.
pub(crate) fn reserve_room() {
    ROOM_ONCE.get_or_init(|| {
        let mb = std::env::var("VICTORY_ARENAS_MB").ok().and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(0);
        if mb == 0 {
            return 0;
        }
        let len = (mb << 20).next_multiple_of(BLOCK);
        match window(len, false) {
            Some(at) => {
                *ROOM.lock().unwrap_or_else(|e| e.into_inner()) = Some(Room { at, len, next: at, free: Vec::new() });
                tracing::info!(mb, at = format_args!("{at:#x}"), "address room for memory by address reserved (VICTORY_ARENAS_MB)");
                len
            }
            None => {
                tracing::warn!(mb, "address room for memory by address: the window had no such room");
                0
            }
        }
    });
}

/// Gives back a place [`reserve`] handed out that holds nothing any more.
pub(crate) fn give_back(at: usize, len: usize) {
    use windows_sys::Win32::System::Memory::{MEM_RELEASE, VirtualFree};
    if ROOM.lock().unwrap_or_else(|e| e.into_inner()).as_mut().is_some_and(|r| r.give(at, len)) {
        return;
    }
    // SAFETY: a fresh allocation of ours alone.
    unsafe { VirtualFree(at as *mut _, 0, MEM_RELEASE) };
}

/// Fresh zeroed memory in [4 GiB, 2^37) (where the directory of memory by
/// address reaches, `MEMORY_PAGES`), write-watched as the title's own
/// pools are (copies then take only written pages): from the room first
/// ([`reserve_room`]), else the window.
pub(crate) fn reserve(len: usize) -> Option<usize> {
    if let Some(at) = ROOM.lock().unwrap_or_else(|e| e.into_inner()).as_mut().and_then(|r| r.take(len)) {
        return Some(at);
    }
    window(len, true)
}

/// [`reserve`] without the room (the window as it was).
#[cfg_attr(not(test), allow(dead_code))]
fn reserve_window_only(len: usize) -> Option<usize> {
    use windows_sys::Win32::System::Memory::{
        MEM_ADDRESS_REQUIREMENTS, MEM_COMMIT, MEM_EXTENDED_PARAMETER, MEM_RESERVE, MemExtendedParameterAddressRequirements,
        PAGE_READWRITE, VirtualAlloc2,
    };
    const MEM_WRITE_WATCH: u32 = 0x20_0000;
    let mut requirements = MEM_ADDRESS_REQUIREMENTS {
        LowestStartingAddress: (1usize << 32) as *mut _,
        HighestEndingAddress: ((1usize << 37) - 1) as *mut _,
        Alignment: 0,
    };
    let mut parameter = MEM_EXTENDED_PARAMETER::default();
    parameter.Anonymous1._bitfield = MemExtendedParameterAddressRequirements as u64;
    parameter.Anonymous2.Pointer = (&raw mut requirements).cast();
    // SAFETY: a fresh allocation; the parameter points at `requirements`,
    // which outlives the call.
    let at = unsafe {
        VirtualAlloc2(
            std::ptr::null_mut(),
            std::ptr::null(),
            len,
            MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH,
            PAGE_READWRITE,
            &mut parameter,
            1,
        )
    } as usize;
    (at != 0).then_some(at)
}

impl Upload {
    pub(crate) fn new(len: usize) -> Option<Upload> {
        if !low() {
            return Some(Upload(Kind::Heap(vec![0; len])));
        }
        let n = len.max(1).div_ceil(BLOCK);
        let mut arenas = ARENAS.lock().unwrap_or_else(|e| e.into_inner());
        let found = arenas.iter().enumerate().find_map(|(a, arena)| Some((a, gap(&arena.taken, n)?)));
        let (a, first) = match found {
            Some(place) => place,
            None => {
                let blocks = n.max(ARENA / BLOCK);
                let at = reserve(blocks * BLOCK)?;
                crate::shadow::register(at, at as u64, (blocks * BLOCK) as u64);
                tracing::info!(at = format_args!("{at:#x}"), bytes = blocks * BLOCK, "memory for lists' uploads, where shaders reach it by address");
                arenas.push(Arena { at, taken: vec![false; blocks] });
                (arenas.len() - 1, 0)
            }
        };
        let arena = &mut arenas[a];
        arena.taken[first..first + n].fill(true);
        let at = arena.at + first * BLOCK;
        // SAFETY: the blocks are the arena's and nobody else's now.
        unsafe { std::ptr::write_bytes(at as *mut u8, 0, len) };
        Some(Upload(Kind::Low(at, len)))
    }

    pub(crate) fn start(&mut self) -> *mut u8 {
        match &mut self.0 {
            Kind::Low(at, _) => *at as *mut u8,
            Kind::Heap(block) => block.as_mut_ptr(),
        }
    }
}

impl Drop for Upload {
    fn drop(&mut self) {
        let Kind::Low(at, len) = self.0 else { return };
        let mut arenas = ARENAS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(arena) = arenas.iter_mut().find(|a| (a.at..a.at + a.taken.len() * BLOCK).contains(&at)) {
            let first = (at - arena.at) / BLOCK;
            arena.taken[first..first + len.max(1).div_ceil(BLOCK)].fill(false);
        }
    }
}

/// The block handed out that holds `address`: its start and bytes (whole
/// [`BLOCK`]s).
pub(crate) fn block(address: usize) -> Option<(usize, usize)> {
    let arenas = ARENAS.lock().unwrap_or_else(|e| e.into_inner());
    let arena = arenas.iter().find(|a| (a.at..a.at + a.taken.len() * BLOCK).contains(&address))?;
    let first = (address - arena.at) / BLOCK;
    let n = arena.taken[first..].iter().take_while(|t| **t).count();
    (n > 0).then_some((arena.at + first * BLOCK, n * BLOCK))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_lie_below_40_bits_and_are_used_again_zeroed() {
        let mut a = Upload::new(100).unwrap();
        let mut b = Upload::new(BLOCK + 1).unwrap();
        let (pa, pb) = (a.start(), b.start());
        assert!((pa as usize) >= 1 << 32 && (pb as usize) + 2 * BLOCK <= 1 << 40);
        assert!((pa as usize).is_multiple_of(BLOCK) && pa != pb);
        // SAFETY: 100 bytes were handed out.
        unsafe { pa.write_bytes(0xab, 100) };
        drop(a);
        // The lowest free place (another test may have taken it meanwhile;
        // zeroed either way).
        let mut c = Upload::new(100).unwrap();
        // SAFETY: as above.
        assert!(unsafe { std::slice::from_raw_parts(c.start(), 100) }.iter().all(|&x| x == 0));
        // More than an arena.
        let mut d = Upload::new(ARENA + 1).unwrap();
        // SAFETY: the bytes were handed out.
        unsafe { d.start().add(ARENA).write(1) };
        drop(b);
    }

    /// T4 (lab 11-28): with the window [4 GiB, 2^37) full of other reservations (as the title's
    /// mappings fill it), a room reserved before still hands out 64 MiB arenas, committed, zeroed
    /// and writable; the window alone has none. (A room of its own, not the process's.)
    #[test]
    fn coherence_arena_room_holds_arenas_when_the_window_is_full() {
        use windows_sys::Win32::System::Memory::{MEM_RELEASE, VirtualFree};
        const ARENA_BYTES: usize = 64 << 20;
        let at = window(4 * ARENA_BYTES, false).expect("room for the test");
        let mut room = Room { at, len: 4 * ARENA_BYTES, next: at, free: Vec::new() };
        // Fill the window: reservations of 1 GiB, then smaller, until none is had.
        let mut fill = Vec::new();
        for size in [1usize << 30, 64 << 20, 1 << 20, 64 << 10] {
            while let Some(p) = window(size, false) {
                fill.push(p);
            }
        }
        let none = reserve_window_only(ARENA_BYTES);
        let got: Vec<usize> = (0..4).filter_map(|_| room.take(ARENA_BYTES)).collect();
        let fifth = room.take(ARENA_BYTES);
        for &a in &got {
            // SAFETY: committed pages of the room.
            unsafe {
                assert_eq!((a as *const u8).read(), 0);
                (a as *mut u8).add(ARENA_BYTES - 1).write(7);
            }
        }
        // One given back is taken again.
        let given = got.first().is_some_and(|&g| room.give(g, ARENA_BYTES));
        let again = room.take(ARENA_BYTES);
        for p in fill {
            // SAFETY: our reservations.
            unsafe { VirtualFree(p as *mut _, 0, MEM_RELEASE) };
        }
        // SAFETY: the room's reservation and, if any, the window's.
        unsafe {
            VirtualFree(at as *mut _, 0, MEM_RELEASE);
            if let Some(n) = none {
                VirtualFree(n as *mut _, 0, MEM_RELEASE);
            }
        }
        assert!(none.is_none(), "the window still had room: the test did not fill it");
        assert_eq!(got.len(), 4, "the room did not hand out its four arenas");
        assert!(fifth.is_none(), "the room handed out more than it holds");
        assert!(given, "an arena of the room was not taken back");
        assert_eq!(again, got.first().copied(), "a place given back was not taken again");
    }

    #[test]
    fn a_gap_is_blocks_side_by_side() {
        assert_eq!(gap(&[true, false, true, false, false, true], 1), Some(1));
        assert_eq!(gap(&[true, false, true, false, false, true], 2), Some(3));
        assert_eq!(gap(&[true, false, true, false, false, true], 3), None);
    }
}
