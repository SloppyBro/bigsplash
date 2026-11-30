//! Title memory by address, for translated shaders that read and write
//! through raw 40-bit addresses (`victory_shader::emit::SLOT_MEMORY`: the
//! console's ray-tracing structure builder and the programs that walk its
//! structures; the structures themselves lie in plain title memory, in no
//! buffer object).
//!
//! A 64 KiB page in a title buffer that holds all of it is in that buffer's
//! copy ([`crate::shadow`]), which every other access uses. A page outside
//! buffers has a page of its own in an **arena**: memory of ours with a copy
//! on the card ([`crate::shadow::by_address`]). The streamed structures lie
//! anywhere between other data (6.6 GB of title memory in 4 MiB windows, run
//! light-1; 8 GB in windows of 256 KiB, light-2), so a page is what is kept.
//!
//! This module keeps what a shader needs to find the pages:
//!
//! - the **directory**: per 64 KiB page of title address space the number
//!   of the copy that holds the page (0: none) and the page's byte offset
//!   in it; one for all lists, entries only ever go from empty to filled.
//!   The CPU writes it in memory of its own and shaders read a copy of that
//!   on the card, brought up to date as title memory is (over the bus, every
//!   step of every ray waited for it);
//! - per view heap a run of slots with a raw unordered access view of each
//!   numbered copy (slot 0 of the run: a null view, for pages without a
//!   copy);
//! - the **faults**: the page numbers shaders found empty, read back here
//!   once a frame, so the pages are there from the next frame on. A pointer a
//!   shader takes out of memory cannot be known before it runs.
//!
//! **A page that is not there when a shader touches it is a lost access**:
//! the read gives 0, the store is dropped, and the fault note only helps
//! the next frame. For the structure builder that is the same as a dropped
//! stage, so before one of its dispatches the host makes ready what it can
//! see the dispatch name:
//!
//! - 256 KiB from each root view outside buffers, and where title memory has a
//!   packed ("dehydrated") structure there, all of it: the title ships its
//!   structures packed, and the builder's rehydration stages unpack each in
//!   place once it is streamed in;
//! - 4 MiB from each unordered access view outside buffers (structures built);
//! - the page of each pair of root constants that is a title address and of
//!   each root constant that is one in 256-byte units;
//! - the first page of every structure a list's upload memory names
//!   (a top-level build's instances).
//!
//! **What comes back to title memory**: what the builder stores in title
//! buffers of at most [`BACK`] bytes it names (the sizes the title reads to
//! make a structure smaller). Structures and scratch memory stay on the card
//! (the first whole run of the builder wrote garbage over the title's
//! objects). So an arena's page is the only place a structure is whole, and
//! title memory must not go over it: of a page the title wrote only the
//! dwords that changed since they were last taken go up. A packed structure
//! goes up whole when the builder comes to it, whatever is known of it: the
//! same bytes streamed in again do not differ from those last taken, and the
//! card holds them unpacked (run light-3: a quarter of the structures
//! unpacked a second time, into garbage all over their neighbours).
//!
//! **Stores are bounded**: a structure the builder misreads makes it store
//! anywhere. Pages of title buffers take its stores only once one of its
//! dispatches was given that buffer as an unordered access view (its scratch
//! memory, its results); what else a store reaches is an arena's.
//!
//! A packed structure is gone when title memory has no header of it any more
//! (looked at over [`SWEEP`] frames); the pages it alone has are given back.
//!
//! shortcut: a page held for anything else is kept for the rest of the run.
//! shortcut: pages a list does not name are looked at again in turn, over
//! [`SWEEP`] frames.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use victory_shader::emit::{MEMORY_FAULTS, MEMORY_PAGES, MEMORY_READ_ONLY};
use windows::Win32::Graphics::Direct3D12::*;

use crate::descriptor::host::HostHeap;
use crate::host::{HostList, host};
use crate::shadow::Shadow;

/// Copies that can be numbered (the run of heap slots is one longer).
const COPIES: u32 = (1 << 12) - 1;
/// A directory page.
const PAGE: u64 = 1 << 16;
/// An arena's bytes.
const ARENA: u64 = 64 << 20;
/// What is compared at a time.
const PIECE: usize = 4096;
/// Pages held, at most (3 GiB).
const MOST: usize = 3 << 14;
/// Pages of title memory with small title buffers in them, at most.
const WINDOWS: usize = 512;
/// The biggest packed structure taken for one.
const PACKED: u64 = 64 << 20;
/// For so many frames what a page holds may still be on its way.
const YOUNG: u64 = 4;
/// Free pages there are, at least, when a list is recorded.
const SPARE: usize = 1024;
/// A packed structure not named for so many frames is another one.
const AGAIN: u64 = 8;
/// From a root view; from one that is written (a structure being built).
const VIEW: u64 = 256 << 10;
const BUILT: u64 = 4 << 20;
/// The biggest title buffer whose builder results come back.
const BACK: u64 = 256 << 10;
/// Pages taken from the faults, of one frame and in all, at most: a ray in a
/// structure that is not right goes anywhere, and 2,048 a frame took all the
/// pages there are in the first seconds (run light-4).
/// `VICTORY_FAULTS_ALL=<pages>` sets the second (default 2,048): with the
/// title's own structure builder on (RT), the 2,048 are used up while the
/// world loads, and every title page a walker finds empty after that reads
/// zeros for the rest of the run (rtperf 11-29: rtpt51/52 "faults in all
/// 2048" by frame ~1100, then 55-2,574 pages a frame without a copy).
const FAULTS: usize = 128;
fn faults_all() -> usize {
    static N: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *N.get_or_init(|| std::env::var("VICTORY_FAULTS_ALL").ok().and_then(|v| v.parse().ok()).unwrap_or(2048))
}
/// Frames over which every page is looked at once.
const SWEEP: usize = 128;

/// Halves of the faults' buffer (`VICTORY_FAULT_SPLIT`: unset or `1`; any
/// other value: one buffer, unless `VICTORY_TEX_BY_ADDRESS` is set at all): the
/// structure builder notes in the first, the programs that only read in the
/// second, so the memory line tells their pages apart (rtc lane: of 540-590
/// pages a frame, 95% were the builder's) and the builder's faults do not take
/// the readers' room. The play builds had it through `VICTORY_TEX_BY_ADDRESS=0`
/// (play-rt7, play-rt8); a default of its own since 11-30 (before: diagnostics
/// builds with `=1` only).
fn halves() -> usize {
    // (Texels by address are only for pages the readers found empty.)
    if crate::texaddr::armed() {
        return 2;
    }
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *ON.get_or_init(|| std::env::var("VICTORY_FAULT_SPLIT").map_or(true, |v| v == "1")) { 2 } else { 1 }
}

/// `VICTORY_MEMORY_ZERO=1` (off): pages shaders reach by address that cannot
/// be title memory (below 4 GiB, past the directory) or that no memory backs
/// (not committed, in no title buffer) read from one page of zeros of ours,
/// read-only, instead of no copy at all: the same zeros and dropped stores,
/// but no fault note (a store over the bus by every wave that finds the page
/// empty, and the page asked about again at every frame's start). The
/// builder lane (11-30, runs bfm/bfw on play-rt8): most of the 100-600 pages
/// a frame noted are such pages (null pointers plus offsets, vertex and node
/// addresses of memory no longer or never mapped). An unbacked page is
/// looked at again in turn ([`ZERO_SWEEP`] a frame) and as soon as the title
/// maps pages there; once backed it has no copy again and is noted as before.
/// A live switch (`VICTORY_LIVE_AT`): off again empties every entry on the
/// page of zeros at the next frame's start.
fn zero_pages() -> bool {
    if let Some(on) = crate::live::on(crate::live::Live::MemoryZero) {
        return on;
    }
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("VICTORY_MEMORY_ZERO").is_ok_and(|v| v == "1"))
}
/// Unbacked pages on the zero page looked at again a frame.
const ZERO_SWEEP: usize = 256;

/// Pages the title mapped since the last frame (`VICTORY_MEMORY_ZERO`).
static MAPPED: Mutex<Vec<(u64, u64)>> = Mutex::new(Vec::new());

/// The title mapped `pages` 64 KiB pages at `at` (or unmapped them).
pub(crate) fn title_mapped(at: u64, pages: usize, mapped: bool) {
    if mapped && zero_pages() {
        MAPPED.lock().unwrap_or_else(|e| e.into_inner()).push((at / PAGE, at / PAGE + pages as u64));
    }
    #[cfg(feature = "diagnostics")]
    bfaults::note_mapping(at, pages, mapped);
}

/// `VICTORY_FAULT_SITE` (translation): fault notes carry their instruction.
#[cfg(feature = "diagnostics")]
pub(crate) fn site_on() -> bool {
    victory_shader::emit::fault_site()
}

/// Sections of the faults' buffer: the halves above, or with
/// `VICTORY_BUILDER_FAULTS=1` (diagnostics) one per program ([`bfaults`]).
fn sections() -> usize {
    #[cfg(feature = "diagnostics")]
    if bfaults::on() {
        return bfaults::SECTIONS;
    }
    halves()
}

/// What a draw or dispatch does with title memory by address.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Use {
    Reads,
    /// Stores by address, as the structure builder; `back`: its results in
    /// small title buffers come back.
    Builds { back: bool },
}

/// A page of title memory in an arena.
struct Held {
    /// Where in the arena's memory, and the arena's place in `copies`.
    at: usize,
    copy: usize,
    /// The write-watch asking after which it was last taken (0: never).
    taken: u64,
    /// The frame it was last looked at in, and the one it came in.
    looked: u64,
    born: u64,
    /// Packed structures that have bytes in it, and whether it is held for
    /// them alone.
    owners: u32,
    theirs: bool,
}

/// A packed structure the builder came to.
struct Packed {
    /// The frame it last did.
    frame: u64,
    len: u64,
    /// Its first two dwords in title memory.
    header: u64,
}

struct Memory {
    /// The CPU's entries (number, offset), and the copy shaders read.
    directory: (*mut u32, Arc<Shadow>),
    faults: (ID3D12Resource, *mut u32, u64),
    /// Copy `n` is `copies[n - 1]`.
    copies: Vec<Arc<Shadow>>,
    /// Places of title buffers' copies among `copies`.
    numbers: HashMap<usize, usize>,
    /// Arenas: place in `copies`, address.
    arenas: Vec<(usize, usize)>,
    /// By title page.
    pages: HashMap<u64, Held>,
    /// Their numbers in the order they came, and where the sweep is.
    order: Vec<u64>,
    sweep: usize,
    /// Windows of title memory itself ([`Memory::map`]).
    windows: usize,
    /// Packed structures the builder came to: the frame it last did.
    packed: HashMap<u64, Packed>,
    /// Their addresses in the order they came, and where the sweep is.
    packed_order: Vec<u64>,
    packed_sweep: usize,
    /// Places of pages that are free: the copy, the address in the arena.
    free: Vec<(usize, usize)>,
    /// Copies of title buffers the builder may store in.
    open: std::collections::HashSet<usize>,
    /// Pages taken from faults.
    faulted: usize,
    /// Per host view heap (by address): the first slot of its run, and how
    /// many copies have their view there.
    heaps: HashMap<usize, (u32, u32)>,
    /// The frame the faults were last read in.
    frame: u64,
    /// Pages are being made ready for the structure builder: none of them is
    /// given a texture's texels ([`crate::texaddr`]).
    building: bool,
    /// Pages asked for this frame that are not the title's memory (or that found no place while
    /// no arena could be added).
    refused: std::collections::HashSet<u64>,
    /// When adding an arena last failed (vrt 11-28: once the window `crate::upload::reserve` places
    /// arenas in was full, every page without a copy asked again, a `VirtualAlloc2` searching the
    /// window and failing under the mutex: 85-90 % of the busy list samples of the first-load
    /// burst, burstprof4, at 13 arenas).
    full: Full,
    stats: Stats,
    /// The page of zeros (`VICTORY_MEMORY_ZERO`): its copy and address, the
    /// unbacked pages on it (not those below 4 GiB nor the last entry), where
    /// the look again is, and how many went back to no copy.
    zero: Option<(usize, usize)>,
    zeroed: Vec<u64>,
    zeroed_set: std::collections::HashSet<u64>,
    zero_sweep: usize,
    zero_back: u64,
    #[cfg(feature = "diagnostics")]
    dump: dump::Dump,
    #[cfg(feature = "diagnostics")]
    trace: trace::Trace,
    #[cfg(feature = "diagnostics")]
    bf: bfaults::Bf,
}

/// Since the last report.
#[derive(Default)]
struct Stats {
    from: Option<(std::time::Instant, u64)>,
    uses: [u64; 2],
    faults: u64,
    /// Of them, noted by programs that only read (`VICTORY_FAULT_SPLIT`).
    read_faults: u64,
    unknown: u64,
    back: u64,
    /// Pages looked at, bytes that changed, packed structures sent.
    looked: u64,
    changed: u64,
    packed: u64,
    packed_bytes: u64,
    gone: u64,
    /// Pages that came for an address in constants, a written view, another
    /// view, a structure named in upload memory.
    came: [u64; 4],
    micros: u64,
    /// Arenas that could not be added, and pages left without a place for that.
    full_tries: u64,
    full_drops: u64,
}

/// Whether an arena may be asked for: not again in a frame in which asking failed. (From vrt's
/// local/cg-memscope-vrt1 b4bf7c66, with its counters and `VICTORY_MEMORY_ARENAS_MOST`.)
#[derive(Default)]
struct Full {
    /// The frame of the last failure.
    failed: Option<u64>,
}

impl Full {
    fn may_try(&self, frame: u64) -> bool {
        self.failed != Some(frame)
    }

    fn failed(&mut self, frame: u64) {
        self.failed = Some(frame);
    }
}

// SAFETY: the mappings are of memory the struct owns; all access is under
// the mutex.
unsafe impl Send for Memory {}

static MEMORY: Mutex<Option<Memory>> = Mutex::new(None);

/// What a draw binds.
pub(crate) struct Ready {
    pub(crate) directory: u64,
    pub(crate) faults: u64,
    /// The view heap slot of the null view; copy `n`'s view is `n` further.
    pub(crate) base: u32,
}

impl Memory {
    fn new() -> Option<Memory> {
        let host = host()?;
        let bytes = u64::from(MEMORY_PAGES) * 8;
        // Zeroed, and watched for writes as the title's memory is.
        let entries = crate::upload::reserve(bytes as usize)?;
        let directory = crate::shadow::by_address(entries as u64, bytes)?;
        // Ours alone to write ([`fill`]): its writes are told, not asked for.
        crate::watch::own(entries, bytes as usize);
        crate::host::name(&directory.buffer, || "title memory by address: directory".into());
        let (faults, data) = host.shared_buffer(u64::from(MEMORY_FAULTS) * 4 * sections() as u64)?;
        crate::host::name(&faults, || "title memory by address: faults".into());
        // SAFETY: a fresh mapping of at least that many bytes.
        unsafe { std::ptr::write_bytes(data, 0, MEMORY_FAULTS as usize * 4 * sections()) };
        // SAFETY: a live buffer.
        let gpu = unsafe { faults.GetGPUVirtualAddress() };
        tracing::info!("title memory by address: a shader reads or writes through raw addresses");
        Some(Memory {
            directory: (entries as *mut u32, directory),
            faults: (faults, data.cast::<u32>(), gpu),
            copies: Vec::new(),
            numbers: HashMap::new(),
            arenas: Vec::new(),
            pages: HashMap::new(),
            order: Vec::new(),
            sweep: 0,
            windows: 0,
            packed: HashMap::new(),
            packed_order: Vec::new(),
            packed_sweep: 0,
            free: Vec::new(),
            open: Default::default(),
            faulted: 0,
            heaps: HashMap::new(),
            frame: u64::MAX,
            refused: Default::default(),
            building: false,
            full: Full::default(),
            stats: Stats::default(),
            zero: None,
            zeroed: Vec::new(),
            zeroed_set: Default::default(),
            zero_sweep: 0,
            zero_back: 0,
            #[cfg(feature = "diagnostics")]
            dump: Default::default(),
            #[cfg(feature = "diagnostics")]
            trace: Default::default(),
            #[cfg(feature = "diagnostics")]
            bf: Default::default(),
        })
    }

    /// The directory's entry of `page`.
    fn entry(&self, page: u64) -> *mut u32 {
        debug_assert!(page < u64::from(MEMORY_PAGES));
        // SAFETY: inside the directory.
        unsafe { self.directory.0.add(page as usize * 2) }
    }

    /// The place in `copies` of the copy that holds `page`, if one does.
    fn copy_of(&self, page: u64) -> Option<usize> {
        if page >= u64::from(MEMORY_PAGES) {
            return None;
        }
        if self.on_zero(page) {
            return None;
        }
        // SAFETY: an entry of the directory.
        ((unsafe { self.entry(page).read() } & !MEMORY_READ_ONLY) as usize).checked_sub(1)
    }

    /// Whether `page`'s entry is the page of zeros (`VICTORY_MEMORY_ZERO`):
    /// no copy, as far as the host is concerned.
    fn on_zero(&self, page: u64) -> bool {
        let Some((copy, at)) = self.zero else { return false };
        // SAFETY: an entry of the directory.
        let (n, offset) = unsafe { (self.entry(page).read(), self.entry(page).add(1).read()) };
        n == ((copy as u32 + 1) | MEMORY_READ_ONLY) && u64::from(offset) == at as u64 - self.copies[copy].span().0
    }

    /// Whether `page`'s entry is empty, or the page of zeros.
    fn empty(&self, page: u64) -> bool {
        // SAFETY: an entry of the directory.
        (unsafe { self.entry(page).read() }) == 0 || self.on_zero(page)
    }

    /// `page` reads the page of zeros, made the first time: an arena page
    /// cleared, and every entry below 4 GiB and the last one put on it.
    fn put_on_zero(&mut self, page: u64) -> bool {
        if self.zero.is_none() {
            if self.free.is_empty() && !self.another() {
                return false;
            }
            let Some((copy, at)) = self.free.pop() else { return false };
            // SAFETY: a page of an arena of ours, under the mutex.
            unsafe { std::ptr::write_bytes(at as *mut u8, 0, PAGE as usize) };
            crate::watch::owner_wrote(at, PAGE as usize);
            let shadow = &self.copies[copy];
            let base = at - shadow.span().0 as usize;
            shadow.resend(base, base + PAGE as usize);
            self.zero = Some((copy, at));
            let offset = at as u64 - self.copies[copy].span().0;
            for p in (0..0x1_0000).chain(std::iter::once(u64::from(MEMORY_PAGES) - 1)) {
                close(self.entry(p), copy, offset);
            }
            tracing::info!(at = format_args!("{at:#x}"), "title memory by address: a page of zeros for pages no memory backs (VICTORY_MEMORY_ZERO)");
        }
        let Some((copy, at)) = self.zero else { return false };
        if !self.empty(page) {
            return false;
        }
        close(self.entry(page), copy, at as u64 - self.copies[copy].span().0);
        true
    }

    /// `VICTORY_MEMORY_ZERO` turned off while running: every entry on the
    /// page of zeros is empty again, and the page goes back to the free ones.
    fn zero_off(&mut self) {
        let pages: Vec<u64> = (0..0x1_0000).chain(std::iter::once(u64::from(MEMORY_PAGES) - 1)).chain(self.zeroed.iter().copied()).collect();
        for page in pages {
            if self.on_zero(page) {
                // SAFETY: an entry of the directory, under the mutex.
                unsafe { self.entry(page).write_volatile(0) };
                crate::watch::owner_wrote(self.entry(page) as usize, 8);
            }
        }
        self.zeroed.clear();
        self.zeroed_set.clear();
        if let Some(place) = self.zero.take() {
            self.free.push(place);
        }
        tracing::info!(frame = self.frame, "title memory by address: the page of zeros is off (VICTORY_MEMORY_ZERO)");
    }

    /// Faulted pages no memory backs go on the page of zeros; those on it
    /// that are backed now (looked at in turn, and those the title mapped)
    /// have no copy again (`VICTORY_MEMORY_ZERO`). `pages` sorted.
    fn zero_unbacked(&mut self, pages: &[u64]) {
        let mapped = std::mem::take(&mut *MAPPED.lock().unwrap_or_else(|e| e.into_inner()));
        let mut back = Vec::new();
        for (from, to) in mapped {
            back.extend((from..to).filter(|p| self.zeroed_set.contains(p)));
        }
        for _ in 0..ZERO_SWEEP.min(self.zeroed.len()) {
            self.zero_sweep = (self.zero_sweep + 1) % self.zeroed.len();
            let page = self.zeroed[self.zero_sweep];
            if crate::texture::committed((page * PAGE) as *const u8, PAGE as usize)
                || crate::shadow::in_buffer(page * PAGE, PAGE).is_some()
            {
                back.push(page);
            }
        }
        let gone = !back.is_empty();
        for page in back {
            if self.zeroed_set.remove(&page) {
                if self.on_zero(page) {
                    // SAFETY: an entry of the directory, under the mutex.
                    unsafe { self.entry(page).write_volatile(0) };
                    crate::watch::owner_wrote(self.entry(page) as usize, 8);
                }
                self.zero_back += 1;
            }
        }
        if gone {
            let set = &self.zeroed_set;
            self.zeroed.retain(|p| set.contains(p));
        }
        let mut last = u64::MAX;
        for &page in pages {
            if page == last || page < 0x1_0000 || page >= u64::from(MEMORY_PAGES) - 1 {
                continue;
            }
            last = page;
            if self.zeroed_set.contains(&page)
                || !self.empty(page)
                || crate::shadow::in_buffer(page * PAGE, PAGE).is_some()
                || crate::texture::committed((page * PAGE) as *const u8, PAGE as usize)
            {
                continue;
            }
            if self.put_on_zero(page) {
                self.zeroed_set.insert(page);
                self.zeroed.push(page);
            }
        }
    }

    /// Whether `page` can be given a place: in the directory, not turned down
    /// this frame, and the title's GPU memory. (A shader's pointer, or a
    /// constant taken for an address, may be anything.)
    fn possible(&mut self, page: u64) -> bool {
        // Not the last entry: addresses past the directory read it, and it
        // stays empty.
        if page < 0x1_0000 || page >= u64::from(MEMORY_PAGES) - 1 || self.refused.contains(&page) {
            return false;
        }
        let at = (page * PAGE) as usize;
        let ours = crate::texture::committed(at as *const u8, PAGE as usize)
            && crate::watch::writes(at, at + PAGE as usize, true).is_some();
        if !ours {
            self.refused.insert(page);
            self.stats.unknown += 1;
        }
        ours
    }

    /// Gives a copy a number, if one is left.
    fn number(&mut self, shadow: Arc<Shadow>) -> Option<usize> {
        let key = Arc::as_ptr(&shadow) as usize;
        if let Some(&n) = self.numbers.get(&key) {
            return Some(n);
        }
        if self.copies.len() >= COPIES as usize {
            static ONCE: std::sync::Once = std::sync::Once::new();
            ONCE.call_once(|| tracing::warn!(COPIES, "title memory by address: no number left for another copy; its pages read zeros"));
            return None;
        }
        // SAFETY: a live buffer.
        let flags = unsafe { shadow.buffer.GetDesc() }.Flags;
        if flags.0 & D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS.0 == 0 {
            return None;
        }
        self.copies.push(shadow);
        let n = self.copies.len() - 1;
        self.numbers.insert(key, n);
        Some(n)
    }

    /// Gives `page` a place, if it has none and the memory is the title's;
    /// whether it has one then.
    fn map(&mut self, page: u64) -> bool {
        if self.copy_of(page).is_some() {
            return true;
        }
        if !self.possible(page) {
            return false;
        }
        let start = page * PAGE;
        if crate::shadow::in_buffer(start, PAGE).is_some() {
            let Some(shadow) = crate::shadow::find(start, PAGE) else {
                return false;
            };
            let fresh = !self.numbers.contains_key(&(Arc::as_ptr(&shadow) as usize));
            let Some(n) = self.number(shadow.clone()) else {
                return false;
            };
            // Every page the copy holds whole, not only the one asked for.
            // shortcut: a page of a title buffer inside this one that has a
            // copy of its own is given this copy too.
            if fresh {
                let (first, len) = shadow.span();
                let mut at = first.next_multiple_of(PAGE);
                while at + PAGE <= first + len && at / PAGE < u64::from(MEMORY_PAGES) - 1 {
                    let entry = self.entry(at / PAGE);
                    if self.empty(at / PAGE) {
                        close(entry, n, at - first);
                    }
                    at += PAGE;
                }
            }
            if self.empty(page) {
                close(self.entry(page), n, start - shadow.span().0);
            }
            return true;
        }
        // Small title buffers in it: what the builder stores in them comes
        // back, so title memory itself.
        if self.windows < WINDOWS && crate::shadow::small_buffer_in(start, PAGE, BACK) {
            if let Some(shadow) = crate::shadow::by_address(start, PAGE)
                && let Some(n) = self.number(shadow)
            {
                self.windows += 1;
                fill(self.entry(page), n, 0);
                return true;
            }
            return false;
        }
        if self.pages.len() >= MOST {
            static ONCE: std::sync::Once = std::sync::Once::new();
            ONCE.call_once(|| tracing::warn!(MOST, "title memory by address: no more pages are taken; others read zeros"));
            return false;
        }
        if let Some((copy, at)) = self.free.pop() {
            self.hold(page, at, copy);
            return true;
        }
        // No arena could be added this frame: not asked again before the next one. The page reads
        // zeros until then.
        if !self.full.may_try(self.frame) {
            self.stats.full_drops += 1;
            self.refused.insert(page);
            return false;
        }
        if !self.another() {
            self.full.failed(self.frame);
            self.stats.full_tries += 1;
            self.stats.full_drops += 1;
            self.refused.insert(page);
            static ONCE: std::sync::Once = std::sync::Once::new();
            let arenas = self.arenas.len();
            ONCE.call_once(|| {
                tracing::warn!(arenas, "title memory by address: no arena could be added; pages without a place read zeros, asked again next frame")
            });
            return false;
        }
        let Some((copy, at)) = self.free.pop() else {
            return false;
        };
        self.hold(page, at, copy);
        true
    }

    /// Another arena's pages.
    fn another(&mut self) -> bool {
        // `VICTORY_MEMORY_ARENAS_MOST=<n>`: at most n arenas (a test of the window being full).
        static MOST_ARENAS: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
        let most = *MOST_ARENAS.get_or_init(|| {
            std::env::var("VICTORY_MEMORY_ARENAS_MOST").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(usize::MAX)
        });
        if self.arenas.len() >= most {
            return false;
        }
        let Some(at) = crate::upload::reserve(ARENA as usize) else {
            return false;
        };
        // Written here alone ([`Memory::bring`], [`Memory::take`]), and every
        // write told: the kernel is not asked about 64 MiB for each list
        // that brings the arenas up to date.
        crate::watch::own(at, ARENA as usize);
        let Some(n) = crate::shadow::by_address(at as u64, ARENA).and_then(|s| self.number(s)) else {
            crate::watch::disown(at);
            // (The reservation goes back: it held nothing yet.)
            crate::upload::give_back(at, ARENA as usize);
            return false;
        };
        self.arenas.push((n, at));
        tracing::info!(arenas = self.arenas.len(), at = format_args!("{at:#x}"), "title memory by address: another arena");
        // The lowest first.
        self.free.extend((0..(ARENA / PAGE) as usize).rev().map(|i| (n, at + i * PAGE as usize)));
        true
    }

    /// `page` is held at `at` in the arena that is `copy`.
    fn hold(&mut self, page: u64, at: usize, copy: usize) {
        // A page of a texture whose texels go to memory by address (`VICTORY_TEX_BY_ADDRESS`).
        if !self.building && crate::texaddr::armed() {
            let shadow = &self.copies[copy];
            crate::texaddr::held(page, shadow, at as u64 - shadow.span().0, false);
        }
        self.pages.insert(page, Held { at, copy, taken: 0, looked: u64::MAX, born: self.frame, owners: 0, theirs: false });
        self.order.push(page);
        fill(self.entry(page), copy, at as u64 - self.copies[copy].span().0);
    }

    /// The packed structure at `address` is gone: the pages it alone had are
    /// given back.
    fn gone(&mut self, address: u64) {
        let Some(packed) = self.packed.remove(&address) else { return };
        for page in address / PAGE..=(address + packed.len - 1) / PAGE {
            let Some(held) = self.pages.get_mut(&page) else { continue };
            held.owners = held.owners.saturating_sub(1);
            if held.owners == 0 && held.theirs {
                // (Its place goes to other pages: no texture's texels go there.)
                if crate::texaddr::armed() {
                    crate::texaddr::unmark(page, page + 1);
                }
                self.free.push((held.copy, held.at));
                self.pages.remove(&page);
                // SAFETY: an entry of the directory, under the mutex.
                unsafe { self.entry(page).write_volatile(0) };
                crate::watch::owner_wrote(self.entry(page) as usize, 8);
            }
        }
        self.stats.gone += 1;
    }

    /// Whether the packed structure at `address` is still in title memory.
    fn there(&self, address: u64) -> bool {
        let mut header = [0u8; 8];
        crate::texture::committed(address as *const u8, 8) && {
            crate::host::copy_mapped(header.as_mut_ptr(), address as *const u8, 8, false);
            self.packed.get(&address).is_some_and(|p| p.header == u64::from_le_bytes(header))
        }
    }

    /// Looks at some of the pages and packed structures again.
    fn look_again(&mut self) {
        for _ in 0..self.order.len().div_ceil(SWEEP) {
            self.sweep = (self.sweep + 1) % self.order.len();
            let page = self.order[self.sweep];
            if self.pages.contains_key(&page) {
                self.bring(page, page + 1);
            } else {
                self.order.swap_remove(self.sweep);
                if self.order.is_empty() {
                    break;
                }
            }
        }
        for _ in 0..self.packed_order.len().div_ceil(SWEEP) {
            self.packed_sweep = (self.packed_sweep + 1) % self.packed_order.len();
            let address = self.packed_order[self.packed_sweep];
            if !self.packed.contains_key(&address) {
                self.packed_order.swap_remove(self.packed_sweep);
                if self.packed_order.is_empty() {
                    break;
                }
            } else if !self.there(address) {
                self.gone(address);
            }
        }
    }

    /// A dispatch of the builder was given `address` to write: if it is in a
    /// title buffer's copy, stores by address reach that from here on.
    fn opens(&mut self, address: u64) {
        let Some(n) = self.map(address / PAGE).then(|| self.copy_of(address / PAGE)).flatten() else {
            return;
        };
        if self.pages.contains_key(&(address / PAGE)) || !self.open.insert(n) {
            return;
        }
        // (Its pages hold what the CPU writes beside the builder's scratch.)
        self.copies[n].keep_stores();
        let (first, len) = self.copies[n].span();
        tracing::info!(
            start = format_args!("{first:#x}"),
            len,
            "title memory by address: the structure builder may store in a title buffer"
        );
        for page in first.div_ceil(PAGE)..(first + len) / PAGE {
            if self.copy_of(page) == Some(n) {
                fill(self.entry(page), n, page * PAGE - first);
            }
        }
    }

    /// [`Memory::map`] of the pages of `[address, address + len)`, up to the
    /// first that is not the title's, and what the title wrote there since
    /// they were taken goes into the arenas.
    fn ready(&mut self, address: u64, len: u64) {
        let first = address / PAGE;
        let mut end = first;
        while end * PAGE < address + len && self.map(end) {
            end += 1;
        }
        // The builder stores there: no texture's texels go over its pages.
        if self.building && crate::texaddr::armed() {
            crate::texaddr::unmark(first, end);
        }
        self.bring(first, end);
    }

    /// Takes the pages `[first, end)` that are in arenas from title memory
    /// where it wrote them.
    fn bring(&mut self, first: u64, end: u64) {
        // Once a frame: the builder names the same pages list after list.
        let frame = self.frame;
        if !(first..end).any(|page| self.pages.get(&page).is_some_and(|h| h.looked != frame)) {
            return;
        }
        let started = std::time::Instant::now();
        let answer = crate::watch::writes((first * PAGE) as usize, (end * PAGE) as usize, true);
        for page in first..end {
            let Some(held) = self.pages.get_mut(&page) else {
                continue;
            };
            if held.looked == frame {
                continue;
            }
            held.looked = frame;
            self.stats.looked += 1;
            let wrote = answer
                .as_ref()
                .map(|(_, w)| w.binary_search_by_key(&(page as usize), |w| w.0).map_or(0, |i| w[i].1));
            let now = answer.as_ref().map_or(1, |a| a.0);
            let stale = held.taken == 0 || wrote.is_none_or(|w| w > held.taken);
            if !stale {
                continue;
            }
            let never = std::mem::replace(&mut held.taken, now.max(1)) == 0;
            let shadow = &self.copies[held.copy];
            let base = held.at - shadow.span().0 as usize;
            let mut title = [0u8; PIECE];
            // The pieces that took something: from the first to past the last.
            let mut wrote = (usize::MAX, 0);
            for piece in (0..PAGE as usize).step_by(PIECE) {
                let from = (page * PAGE) as usize + piece;
                // (Pages that are not there read as zeros.)
                crate::host::copy_mapped(title.as_mut_ptr(), from as *const u8, PIECE, false);
                // SAFETY: a page of an arena of ours, under the mutex.
                let ours = unsafe { std::slice::from_raw_parts_mut((held.at + piece) as *mut u8, PIECE) };
                let changed = merge(&title, ours, never);
                if changed != 0 {
                    wrote = (wrote.0.min(piece), piece + PIECE);
                }
                self.stats.changed += changed as u64 * 4;
            }
            if wrote.0 < wrote.1 {
                crate::watch::owner_wrote(held.at + wrote.0, wrote.1 - wrote.0);
            }
            if never {
                shadow.resend(base, base + PAGE as usize);
            }
        }
        self.stats.micros += started.elapsed().as_micros() as u64;
    }

    /// The bytes of a packed structure title memory has at `address` by now,
    /// and its first two dwords.
    fn packed_at(&self, address: u64) -> Option<(u64, u64)> {
        if address & 0xFF != 0 {
            return None;
        }
        let mut header = [0u8; 8];
        crate::host::copy_mapped(header.as_mut_ptr(), address as *const u8, 8, false);
        let header = u64::from_le_bytes(header);
        Some((packed_len(header)?, header))
    }

    /// At the submission of a list whose builder dispatch was given `address`
    /// outside buffers, in the order of its copies: what title memory has
    /// there now goes up. When the dispatch is recorded it may not be there
    /// yet: the title's queue waits for its streaming. (Nothing is asked of
    /// the write watch here: the submission's asking stands.)
    fn land(&mut self, address: u64) {
        // (The builder's: no texture's texels go to these pages.)
        self.building = true;
        let page = address / PAGE;
        if !crate::texture::committed((page * PAGE) as *const u8, PAGE as usize) {
            return;
        }
        let Some((len, header)) = self.packed_at(address) else {
            // (No texture's texels go over what the builder reads and writes here.)
            if crate::texaddr::armed() {
                crate::texaddr::unmark(page, (address + VIEW - 1) / PAGE + 1);
            }
            // Anything else: what came since its page was first taken.
            for page in page..=(address + VIEW - 1) / PAGE {
                if self.pages.get(&page).is_some_and(|h| h.born + YOUNG >= self.frame) {
                    self.take(page, 0, PAGE as usize, false);
                }
            }
            return;
        };
        if let Some(known) = self.packed.get_mut(&address) {
            let soon = known.frame + AGAIN >= self.frame;
            known.frame = self.frame;
            if known.header == header && soon {
                return;
            }
            if known.header != header {
                self.gone(address);
            }
        }
        let last = (address + len - 1) / PAGE;
        // A texture's pass writing its texels over a structure the builder
        // unpacks there would spoil it for good (rtc lane: rainbow faces that
        // stay once they come).
        if crate::texaddr::armed() {
            crate::texaddr::unmark(page, last + 1);
        }
        if !self.packed.contains_key(&address) {
            self.packed.insert(address, Packed { frame: self.frame, len, header });
            self.packed_order.push(address);
            for page in page..=last {
                let new = self.copy_of(page).is_none();
                if new && !self.place(page) {
                    continue;
                }
                if let Some(held) = self.pages.get_mut(&page) {
                    held.owners += 1;
                    held.theirs |= new;
                }
            }
            self.stats.packed_bytes += len;
        }
        for page in page..=last {
            let from = address.max(page * PAGE) - page * PAGE;
            let to = (address + len).min((page + 1) * PAGE) - page * PAGE;
            self.take(page, from as usize, to as usize, true);
        }
        self.stats.packed += 1;
    }

    /// A place in an arena for a page of committed title memory, at a
    /// submission: only one there is already (the list brings up the arenas
    /// it knew when it was recorded).
    fn place(&mut self, page: u64) -> bool {
        if page < 0x1_0000
            || page >= u64::from(MEMORY_PAGES) - 1
            || !crate::texture::committed((page * PAGE) as *const u8, PAGE as usize)
            || crate::shadow::in_buffer(page * PAGE, PAGE).is_some()
        {
            return false;
        }
        let Some((copy, at)) = self.free.pop() else {
            return false;
        };
        self.hold(page, at, copy);
        self.take(page, 0, PAGE as usize, true);
        true
    }

    /// Bytes `from..to` of `page` from title memory into its arena's page, at
    /// a submission; `whole`: sent whether they differ from those last taken
    /// or not.
    fn take(&mut self, page: u64, from: usize, to: usize, whole: bool) {
        let Some(held) = self.pages.get(&page) else { return };
        let shadow = &self.copies[held.copy];
        let base = held.at - shadow.span().0 as usize;
        let mut title = [0u8; PIECE];
        let mut at = from;
        while at < to {
            let n = (PIECE - at % PIECE).min(to - at);
            crate::host::copy_mapped(title.as_mut_ptr(), (page as usize * PAGE as usize + at) as *const u8, n, false);
            // SAFETY: a page of an arena of ours, under the mutex.
            let ours = unsafe { std::slice::from_raw_parts_mut((held.at + at) as *mut u8, n) };
            if *ours != title[..n] {
                ours.copy_from_slice(&title[..n]);
                crate::watch::owner_wrote(held.at + at, n);
            }
            at += n;
        }
        if whole {
            shadow.resend(base + from, base + to);
        }
    }

    /// The pages shaders found empty since the last frame.
    fn take_faults(&mut self) {
        let mut pages = Vec::new();
        let mut read = std::collections::HashSet::new();
        #[cfg(feature = "diagnostics")]
        let mut sites = Vec::new();
        for i in (1..MEMORY_FAULTS as usize * sections()).filter(|i| i % MEMORY_FAULTS as usize != 0) {
            // SAFETY: inside the faults' mapping; the GPU may be writing,
            // a number missed now is written again next frame.
            let at = unsafe { self.faults.1.add(i) };
            // SAFETY: as above.
            let noted = unsafe { at.read_volatile() };
            if noted != 0 {
                // (`VICTORY_FAULT_SITE`: the console instruction above the page's 21 bits.)
                let (page, _site) = if victory_shader::emit::fault_site() { (noted & (MEMORY_PAGES - 1), noted >> 21) } else { (noted, 0) };
                pages.push(u64::from(page));
                let section = i / MEMORY_FAULTS as usize;
                #[cfg(feature = "diagnostics")]
                let reader = if bfaults::on() { self.bf.reads(section) } else { section > 0 };
                #[cfg(not(feature = "diagnostics"))]
                let reader = section > 0;
                if reader {
                    read.insert(page);
                }
                #[cfg(feature = "diagnostics")]
                if bfaults::on() {
                    sites.push((section, u64::from(page), _site));
                }
                // SAFETY: as above.
                unsafe { at.write_volatile(0) };
            }
        }
        #[cfg(feature = "diagnostics")]
        if bfaults::on() {
            // Before any is given a place: what each was when found empty.
            let classes: Vec<(usize, u64, usize, u32)> = sites.iter().map(|&(s, p, site)| (s, p, self.bf_class(p), site)).collect();
            self.bf.frame(self.frame, &classes);
        }
        if zero_pages() {
            let mut sorted = pages.clone();
            sorted.sort_unstable();
            self.zero_unbacked(&sorted);
        } else if self.zero.is_some() {
            self.zero_off();
        }
        if pages.is_empty() {
            return;
        }
        pages.sort_unstable();
        let mut made = 0;
        for &page in &pages {
            // Past the cap: a page of a texture the card writes, whose texels
            // will go there (`VICTORY_TEX_BY_ADDRESS`).
            // (Noted by a program that only reads: the builder's pages, and the
            // many it finds through null pointers, are not marked.)
            let by_reader = read.contains(&(page as u32));
            let texels = || by_reader && crate::texaddr::on() && crate::texaddr::pages_left() && crate::resource::card_texture_at(page * PAGE).is_some();
            if made < FAULTS
                && (self.faulted < faults_all() || texels())
                && self.copy_of(page).is_none()
                && self.map(page)
            {
                made += 1;
                self.faulted += 1;
                self.bring(page, page + 1);
                // A page of a texture the card writes, read by address: its texels
                // go there whenever the texture is written (`VICTORY_TEX_BY_ADDRESS`).
                if by_reader
                    && crate::texaddr::armed()
                    && let Some(held) = self.pages.get(&page)
                {
                    let shadow = &self.copies[held.copy];
                    let spans = crate::texaddr::held(page, shadow, held.at as u64 - shadow.span().0, true);
                    // The pages of the textures marked now that are held already,
                    // but not those a packed structure of the builder's holds: the
                    // pass would write texels over it, and it is not taken again
                    // while it stays the same (`land`).
                    for (start, len) in spans {
                        for p in start / PAGE..(start + len).div_ceil(PAGE) {
                            if let Some(h) = self.pages.get(&p) {
                                if h.owners > 0 {
                                    static SAID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
                                    let n = SAID.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                                    if n <= 8 || n.is_power_of_two() {
                                        tracing::info!(n, page = format_args!("{:#x}", p * PAGE), frame = self.frame, "texels by address: a page of a texture marked now holds a structure of the builder's; left out");
                                    }
                                    continue;
                                }
                                let shadow = &self.copies[h.copy];
                                crate::texaddr::held(p, shadow, h.at as u64 - shadow.span().0, false);
                            }
                        }
                    }
                }
            }
        }
        self.stats.faults += pages.len() as u64;
        self.stats.read_faults += read.len() as u64;
        // Each is an access that read 0 or was dropped.
        static SAID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let said = SAID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if said < 40 || said.is_multiple_of(100) {
            let some: Vec<String> = pages
                .iter()
                .step_by(pages.len().div_ceil(12))
                .map(|&p| format!("{:#x}", p * PAGE))
                .collect();
            tracing::warn!(
                frame = self.frame,
                pages = pages.len(),
                made,
                held = self.pages.len(),
                ?some,
                "title memory by address: shaders touched pages that had no copy (those accesses read 0 or were dropped); those that are the title's are there now"
            );
        }
    }

    /// The structures named in a list's upload memory around `address`
    /// (instances of a top-level build: a structure's address is their last
    /// 8 bytes): the first page of each.
    fn named_in_upload(&mut self, address: u64) {
        let Some((from, len)) = crate::upload::block(address as usize) else {
            return;
        };
        // SAFETY: the block is handed out and stays mapped; the title wrote
        // it before it recorded the dispatch.
        let words = unsafe { std::slice::from_raw_parts(from as *const u64, len / 8) };
        let mut seen = std::collections::HashSet::new();
        for &word in words {
            // (`VICTORY_BUILDER_FAULTS`: what the structures named are when the list is recorded.)
            #[cfg(feature = "diagnostics")]
            if bfaults::on() && word & 0xFF == 0 && (1 << 32..1 << 37).contains(&word) && !seen.contains(&(word / PAGE)) {
                let class = self.bf_class(word / PAGE);
                self.bf.upload(class, word);
            }
            if word & 0xFF == 0 && (1 << 32..1 << 37).contains(&word) && seen.insert(word / PAGE) && self.map(word / PAGE) {
                let page = word / PAGE;
                self.bring(page, page + 1);
            }
        }
    }

    /// A small title buffer whose results come back, if its pages are
    /// windows of title memory itself (or a copy of the buffer's own).
    fn small(&mut self, list: &HostList, start: u64, len: u64) {
        let mut at = start;
        while at < start + len {
            let page = at / PAGE;
            let n = ((page + 1) * PAGE).min(start + len) - at;
            self.map(page);
            if let Some(k) = self.copy_of(page)
                && !self.pages.contains_key(&page)
            {
                self.copies[k].refresh(list, at, n);
                self.copies[k].gpu_writes(list, at, n);
                self.stats.back += 1;
            }
            at += n;
        }
    }

    /// Every copy is brought up to date when `list` is submitted, after what
    /// it deferred so far (once until a copy of the title's intervenes).
    fn bring_up(&self, list: &HostList) {
        let (start, len) = self.directory.1.span();
        self.directory.1.refresh(list, start, len);
        for shadow in &self.copies {
            let (start, len) = shadow.span();
            shadow.refresh(list, start, len);
        }
    }

    /// Every ten seconds or so, what was used.
    fn report(&mut self) {
        let now = std::time::Instant::now();
        let (since, frame) = *self.stats.from.get_or_insert((now, self.frame));
        if now.duration_since(since).as_secs_f64() < 10.0 {
            return;
        }
        let frames = self.frame.wrapping_sub(frame).max(1) as f64;
        let s = std::mem::take(&mut self.stats);
        tracing::info!(
            "title memory by address: {} pages ({} MB) in {} arenas, {} copies in all; per frame {:.0} dispatches that read, {:.0} that build, \
             {:.1} pages that had no copy ({:.1} by programs that only read), {:.1} pages turned down, {:.1} results brought back; {:.0} pages looked at, {:.1} KB changed, \
             {:.1} packed structures ({} there), {:.2} ms; {} windows; since the last line {} KB of packed structures came and {} of them went, \
             and pages for constants {}, views written {}, others {}, upload memory {}, faults in all {}; \
             no arena could be added {:.1} times a frame, pages left without a place for that {:.1}",
            self.pages.len(),
            (self.pages.len() as u64 * PAGE) >> 20,
            self.arenas.len(),
            self.copies.len(),
            s.uses[0] as f64 / frames,
            s.uses[1] as f64 / frames,
            s.faults as f64 / frames,
            s.read_faults as f64 / frames,
            s.unknown as f64 / frames,
            s.back as f64 / frames,
            s.looked as f64 / frames,
            s.changed as f64 / 1024.0 / frames,
            s.packed as f64 / frames,
            self.packed.len(),
            s.micros as f64 / 1000.0 / frames,
            self.windows,
            s.packed_bytes >> 10,
            s.gone,
            s.came[0],
            s.came[1],
            s.came[2],
            s.came[3],
            self.faulted,
            s.full_tries as f64 / frames,
            s.full_drops as f64 / frames
        );
        if self.zero.is_some() {
            tracing::info!(
                on_zero = self.zeroed.len(),
                back = self.zero_back,
                "title memory by address: pages no memory backs that read the page of zeros without a note (VICTORY_MEMORY_ZERO), and those backed again since the start"
            );
        }
        self.stats.from = Some((now, self.frame));
    }
}

/// A list with this key ([`HostList::used`]) asks the builder for sizes.
const SIZES: usize = usize::MAX - (9 << 33);

/// Whether a submission that asks for the sizes of structures is waited for,
/// and landed, before the title goes on (`VICTORY_BVH_SIZES_WAIT=1`; off).
///
/// Off: it does not help. In run light-15, with it, 33 of 154 copies had the
/// slot's old size still (all of them recorded one frame after the size was
/// asked for) against 53 of 230 in light-11, 48 of 275 dynamic structures
/// were good, and the title asks in every frame, so every frame waits (109 ms
/// against 90). The title reads the slot before our submission of the asking
/// list is through, or reads it for another purpose; not known.
///
/// The title asks for a new structure's compacted size (a program of one
/// thread stores it into a small buffer), reads it a frame or two later
/// without looking whether it is there, takes memory of that size and copies
/// the structure into it. With submissions that land up to two frames late it
/// read what the slot held before, some other structure's size, and the copy
/// wrote over its neighbours: of 230 such copies of run light-11, 99 were
/// asked for two frames earlier and landed in that frame, none of those with
/// the right size.
fn sizes_wait() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_BVH_SIZES_WAIT").is_some_and(|v| v == "1"))
}

/// Whether a dispatch of the builder is its program of a structure's size:
/// one thread, the structure's address and what to store (1: the compacted
/// size) as constants, a small title buffer to store into.
fn asks_size(written: &[u64], constants: &[u32], threads: Option<[u32; 3]>) -> bool {
    threads == Some([1, 1, 1])
        && matches!(*constants, [_, hi, 1..=3, ..] if (1..0x20).contains(&hi))
        && written.first().is_some_and(|&at| crate::shadow::in_buffer(at, 1).is_some_and(|b| b.1 <= BACK))
}

/// Whether one of `lists` asks for sizes.
pub(crate) fn asked_sizes<'a>(lists: impl Iterator<Item = &'a HostList>) -> bool {
    let mut lists = lists;
    let asked = sizes_wait() && lists.any(|l| l.used(SIZES));
    if asked {
        static TIMES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = TIMES.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        if n.is_power_of_two() || n.is_multiple_of(100) {
            tracing::info!(n, frame = crate::frame::current(), "submissions that ask for structures' sizes, waited for");
        }
    }
    asked
}

/// [`fill`] of a page stores by address do not reach.
fn close(entry: *mut u32, n: usize, offset: u64) {
    fill(entry, n | MEMORY_READ_ONLY as usize, offset);
}

/// The offset first: a shader that sees the number sees it too.
fn fill(entry: *mut u32, n: usize, offset: u64) {
    // SAFETY: an entry of the directory, under the mutex.
    unsafe {
        entry.add(1).write_volatile(offset as u32);
        entry.write_volatile(n as u32 + 1);
    }
    crate::watch::owner_wrote(entry as usize, 8);
}

/// The bytes of a packed structure whose first two dwords these are: the
/// version (6) with the marks of a bottom level and of one that is packed,
/// and its size unpacked in 64-byte nodes.
fn packed_len(header: u64) -> Option<u64> {
    let (version, nodes) = (header as u32, header >> 32);
    let marks = version >> 16;
    // The header counts its nodes of 64 bytes without the last one: the
    // builder's own program of a structure's size stores one more.
    let len = (nodes + 1) * 64;
    (version & 0xFFFF == 6 && marks & 0x8100 == 0x8100 && nodes > 0 && len <= PACKED).then_some(len)
}

/// Puts what `title` holds into `ours` (what was last taken): the dwords that
/// differ. How many.
fn merge(title: &[u8; PIECE], ours: &mut [u8], never: bool) -> usize {
    if never {
        ours.copy_from_slice(title);
        return PIECE / 4;
    }
    if ours == title {
        return 0;
    }
    let mut changed = 0;
    for (t, o) in title.chunks_exact(4).zip(ours.chunks_exact_mut(4)) {
        if t != o {
            o.copy_from_slice(t);
            changed += 1;
        }
    }
    changed
}

/// Before a draw whose shader reads title memory by address: what its
/// root arguments name is made ready (`addresses`: its root views, of them
/// `written` those it writes; `constants`: its root constants, see the
/// module), every numbered copy
/// has its view in `heap`'s run and is brought up to date when `list` is
/// submitted. None if the host cannot hold it; the draw is then dropped.
pub(crate) fn ready(
    list: &HostList,
    heap: &HostHeap,
    addresses: &[u64],
    written: &[u64],
    constants: &[u32],
    use_: Use,
    threads: Option<[u32; 3]>,
    pipeline: usize,
) -> Option<Ready> {
    let mut guard = MEMORY.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        *guard = Memory::new();
    }
    let m = guard.as_mut()?;
    #[cfg(not(feature = "diagnostics"))]
    let _ = pipeline;
    m.building = false;
    let frame = crate::frame::current();
    if m.frame != frame {
        m.frame = frame;
        m.refused.clear();
        m.take_faults();
        m.look_again();
        m.report();
        #[cfg(feature = "diagnostics")]
        m.trace.look(frame);
    }
    #[cfg(feature = "diagnostics")]
    if use_ != Use::Reads {
        m.trace.dispatch(frame, list, addresses, written, constants, threads);
    }
    // `VICTORY_CAPSULE`: the numbered copies and the directory (harness/docs/tools/capture.md).
    #[cfg(windows)]
    if crate::capsule_cap::wanted() && crate::capsule_cap::copies(&m.copies) {
        // SAFETY: the directory's mapping holds MEMORY_PAGES * 2 dwords.
        let words = unsafe { std::slice::from_raw_parts(m.directory.0.cast_const(), MEMORY_PAGES as usize * 2) };
        crate::capsule_cap::directory(words);
    }
    let builds = use_ != Use::Reads;
    m.building = builds;
    if builds && sizes_wait() && asks_size(written, constants, threads) {
        list.first_use(SIZES);
    }
    while builds && m.free.len() < SPARE && m.pages.len() + m.free.len() < MOST && m.another() {}
    m.stats.uses[usize::from(builds)] += 1;
    // Once per list and page named: the builder dispatches hundreds of times
    // a frame with the same arguments.
    const READ: usize = usize::MAX - 0x6d;
    let named = |kind: usize, at: u64| list.first_use(usize::MAX - (kind << 26) - (at / PAGE) as usize);
    // A title address in two constants (low dword, then bits 32 to 39), or
    // in one in 256-byte units (the builder's alone). A constant that only
    // looks like one names memory nothing reads; one that is not the title's
    // memory is refused.
    let held = |m: &Memory| m.pages.len() as u64;
    let before = held(m);
    for (i, &c) in constants.iter().enumerate() {
        if let Some(&high) = constants.get(i + 1)
            && (1..=0x1F).contains(&high)
            && c >= 0x1_0000
        {
            let at = u64::from(c) | u64::from(high) << 32;
            if named(1, at) {
                m.ready(at, 1);
            }
        }
        if builds && (0x0100_0000..0x2000_0000).contains(&c) {
            let at = u64::from(c) << 8;
            if named(1, at) {
                m.ready(at, 1);
            }
        }
    }
    let mut came = [held(m) - before, 0, 0, 0];
    for &at in addresses.iter().filter(|&&a| a >= 1 << 32) {
        // (Several structures to a page.)
        let mut packed = false;
        if builds
            && list.first_use(usize::MAX - (3 << 33) - (at >> 8) as usize)
            && crate::shadow::in_buffer(at, 1).is_none()
            && m.possible(at / PAGE)
        {
            // What it needs, as far as it is known now; the rest when the
            // list is submitted ([`Memory::land`]).
            if let Some((len, _)) = m.packed_at(at) {
                packed = true;
                for page in at / PAGE..=(at + len - 1) / PAGE {
                    let new = m.copy_of(page).is_none();
                    if m.map(page)
                        && new
                        && let Some(held) = m.pages.get_mut(&page)
                    {
                        held.theirs = true;
                    }
                }
                m.bring(at / PAGE, (at + len - 1) / PAGE + 1);
            }
            list.defer_host(move || {
                if let Some(m) = MEMORY.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
                    m.land(at);
                }
            });
            m.bring_up(list);
        }
        if builds && written.contains(&at) && list.first_use(usize::MAX - (4 << 33) - (at >> 2 & 0x7FFF_FFFF) as usize) {
            if let Some((start, len)) = crate::shadow::in_buffer(at, 1)
                && len <= BACK
                && use_ == (Use::Builds { back: true })
                && list.first_use(usize::MAX - (5 << 33) - (start >> 2 & 0x7FFF_FFFF) as usize)
            {
                m.small(list, start, len);
            }
            m.opens(at);
            if !packed && crate::shadow::in_buffer(at, 1).is_none() {
                #[cfg(feature = "diagnostics")]
                {
                    let built = m.dump.built.entry(at).or_insert((frame, frame, 0));
                    (built.1, built.2) = (frame, built.2 + 1);
                }
                let before = held(m);
                m.ready(at, BUILT);
                came[1] += held(m).saturating_sub(before);
            }
        }
        if packed || !named(2, at) {
            continue;
        }
        let before = held(m);
        match crate::shadow::in_buffer(at, 1) {
            Some(_) => {
                m.ready(at, 1);
                m.named_in_upload(at);
                came[3] += held(m).saturating_sub(before);
            }
            None => {
                m.ready(at, if builds { VIEW } else { PAGE });
                came[2] += held(m).saturating_sub(before);
            }
        }
    }
    for (sum, n) in m.stats.came.iter_mut().zip(came) {
        *sum += n;
    }
    let key = std::ptr::from_ref(heap) as usize;
    let (base, made) = match m.heaps.get(&key) {
        Some(&run) => run,
        None => {
            // Held for the heap's life: not given back with a list's slots.
            let base = heap.dynamic(COPIES + 1)?;
            // Every slot of the run: a number shows no view of another kind.
            for n in 0..=COPIES {
                heap.null_raw_uav_at(base + n);
            }
            (base, 0)
        }
    };
    for (n, shadow) in m.copies.iter().enumerate().skip(made as usize) {
        let (_, len) = shadow.span();
        heap.raw_uav_at(base + 1 + n as u32, &shadow.buffer, 0, len);
    }
    m.heaps.insert(key, (base, m.copies.len() as u32));
    // Every copy by every list that has come to by-address memory, whoever
    // numbered it: an arena another list made while this one was being
    // recorded was brought up to date by that list's submission alone, which
    // may run after this one's (structures unpacked from zeros, and then
    // written over by the arena's first upload: in frames that stream much in
    // half of them, run light-8).
    let first_read = list.first_use(READ);
    if list.first_use(usize::MAX - (6 << 33) - m.copies.len()) {
        m.bring_up(list);
    }
    if first_read {
        list.keep(&m.faults.0);
        #[cfg(feature = "diagnostics")]
        m.dump(list, addresses);
    }
    #[cfg(feature = "diagnostics")]
    if use_ == Use::Reads {
        m.dump.walked(addresses);
    }
    #[allow(unused_mut)]
    let mut faults = m.faults.2 + if use_ == Use::Reads && halves() > 1 { u64::from(MEMORY_FAULTS) * 4 } else { 0 };
    #[cfg(feature = "diagnostics")]
    if bfaults::on() {
        let section = m.bf.section(pipeline, use_ == Use::Reads, frame, addresses, written, constants, threads);
        faults = m.faults.2 + (section * MEMORY_FAULTS as usize * 4) as u64;
    }
    let directory = &m.directory.1;
    Some(Ready { directory: directory.gpu(directory.span().0), faults, base })
}

/// `VICTORY_BVH_TRACE=1`: the sizes the builder is asked for (its program of
/// one thread that stores a structure's compacted size) and when title memory
/// has them, and the copies to a place of that size.
#[cfg(feature = "diagnostics")]
mod trace {
    use super::*;

    #[derive(Default)]
    pub(super) struct Trace {
        /// Frame, where the size goes, the structure, what title memory had.
        asked: Vec<(u64, u64, u64, u64)>,
        /// By structure, what its size was when last seen to change.
        sizes: HashMap<u64, (u64, u64)>,
        said: u32,
    }

    fn on() -> bool {
        static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *ON.get_or_init(|| std::env::var_os("VICTORY_BVH_TRACE").is_some_and(|v| v == "1"))
    }

    fn value(at: u64) -> u64 {
        let mut b = [0u8; 8];
        crate::host::copy_mapped(b.as_mut_ptr(), at as *const u8, 8, false);
        u64::from_le_bytes(b)
    }

    impl Trace {
        fn say(&mut self, text: String) {
            self.said += 1;
            if self.said < 6000 {
                tracing::info!("bvh trace: {text}");
            }
        }

        pub(super) fn look(&mut self, frame: u64) {
            if !on() {
                return;
            }
            let mut gone = Vec::new();
            for i in 0..self.asked.len() {
                let (then, at, structure, was) = self.asked[i];
                let now = value(at);
                if now != was {
                    self.sizes.insert(structure, (now, frame));
                    gone.push(i);
                    self.say(format!("frame {frame}: size of {structure:#x} at {at:#x} asked in {then}: {was:#x} -> {now:#x}"));
                } else if frame > then + 60 {
                    gone.push(i);
                    self.say(format!("frame {frame}: size of {structure:#x} at {at:#x} asked in {then}: still {was:#x}"));
                }
            }
            for i in gone.into_iter().rev() {
                self.asked.swap_remove(i);
            }
        }

        pub(super) fn dispatch(
            &mut self,
            frame: u64,
            list: &HostList,
            addresses: &[u64],
            written: &[u64],
            constants: &[u32],
            threads: Option<[u32; 3]>,
        ) {
            if !on() {
                return;
            }
            let _ = addresses;
            let list = std::ptr::from_ref(list) as usize & 0xFFFF_FFFF;
            if threads == Some([1, 1, 1])
                && let [lo, hi, mode, ..] = *constants
                && (1..=3).contains(&mode)
                && hi < 0x20
                && let Some(&at) = written.first()
                && crate::shadow::in_buffer(at, 1).is_some_and(|b| b.1 <= BACK)
            {
                let structure = u64::from(lo) | u64::from(hi) << 32;
                let was = value(at);
                self.say(format!("frame {frame} list {list:x}: asks mode {mode} of {structure:#x} to {at:#x}, there {was:#x}"));
                if mode == 1 {
                    self.asked.push((frame, at, structure, was));
                }
            } else if threads == Some([32, 1, 1])
                && let [from, to] = *written
                && [from, to].iter().all(|&a| a >= 1 << 32 && crate::shadow::in_buffer(a, 1).is_none())
            {
                let known = self.sizes.get(&from).copied();
                self.say(format!("frame {frame} list {list:x}: copies {from:#x} to {to:#x} constants {:x?}, its size was {known:x?}", &constants[..constants.len().min(4)]));
            }
        }
    }
}

/// `VICTORY_MEMORY_DUMP=<folder>`: when a file `go` appears there, the arenas
/// as the card holds them are copied out and written (`arena-<n>.bin`), with
/// `pages.txt` (title page, arena, offset) and the structures the walking
/// programs were given: to look at the structures offline.
#[cfg(feature = "diagnostics")]
mod dump {
    use super::*;

    #[derive(Default)]
    pub(super) struct Dump {
        walked: std::collections::BTreeSet<u64>,
        /// Views the builder was given to write outside buffers: the first
        /// and the last frame, how often.
        pub(super) built: std::collections::BTreeMap<u64, (u64, u64, u64)>,
        /// The frame it is written at, and the copies.
        due: Option<(u64, Vec<(ID3D12Resource, usize)>)>,
        done: bool,
    }

    impl Dump {
        pub(super) fn walked(&mut self, addresses: &[u64]) {
            if !self.done && self.walked.len() < 64 {
                self.walked.extend(addresses);
            }
        }
    }

    fn folder() -> Option<&'static std::path::PathBuf> {
        static FOLDER: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
        FOLDER.get_or_init(|| std::env::var_os("VICTORY_MEMORY_DUMP").map(Into::into)).as_ref()
    }

    fn turn(buffer: &ID3D12Resource, before: D3D12_RESOURCE_STATES, after: D3D12_RESOURCE_STATES) -> D3D12_RESOURCE_BARRIER {
        D3D12_RESOURCE_BARRIER {
            Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
            Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
            Anonymous: D3D12_RESOURCE_BARRIER_0 {
                Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                    // SAFETY: the same pointer, not counted; the barrier is
                    // used while the buffer lives.
                    pResource: unsafe { std::mem::transmute_copy(buffer) },
                    Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                    StateBefore: before,
                    StateAfter: after,
                }),
            },
        }
    }

    impl Memory {
        /// At a list's first use: the copies are recorded into it.
        pub(super) fn dump(&mut self, list: &HostList, _: &[u64]) {
            let Some(folder) = folder() else { return };
            if let Some((due, _)) = &self.dump.due {
                if self.frame < *due {
                    return;
                }
                let copies = self.dump.due.take().map(|d| d.1).unwrap_or_default();
                let mut text = String::new();
                for a in &self.dump.walked {
                    text += &format!("walked {a:#x}\n");
                }
                for (a, (first, last, n)) in &self.dump.built {
                    text += &format!("built {a:#x} {first} {last} {n}\n");
                }
                for (a, p) in &self.packed {
                    text += &format!("packed {a:#x} {} {}\n", p.len, p.frame);
                }
                text += &format!("frame {}\n", self.frame);
                for (page, held) in &self.pages {
                    let arena = self.arenas.iter().position(|a| a.0 == held.copy).unwrap_or(usize::MAX);
                    let at = held.at - self.arenas[arena].1;
                    text += &format!("{:#x} {arena} {at:#x}\n", page * PAGE);
                }
                let _ = std::fs::write(folder.join("pages.txt"), text);
                for (n, (_, data)) in copies.iter().enumerate() {
                    // SAFETY: a mapping of an arena's bytes; the copies ran
                    // frames ago.
                    let bytes = unsafe { std::slice::from_raw_parts(*data as *const u8, ARENA as usize) };
                    let _ = std::fs::write(folder.join(format!("arena-{n}.bin")), bytes);
                }
                tracing::info!(arenas = copies.len(), "title memory by address: the arenas are written out");
                return;
            }
            if self.dump.done || !folder.join("go").exists() {
                return;
            }
            self.dump.done = true;
            let Some(host) = host() else { return };
            let mut copies = Vec::new();
            for &(n, _) in &self.arenas {
                let buffer = &self.copies[n].buffer;
                let Some((to, data)) = host.shared_buffer(ARENA) else { break };
                // SAFETY: an open list; live buffers of those sizes. The list
                // has not used the arena yet.
                unsafe {
                    list.list.ResourceBarrier(&[turn(buffer, D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
                    list.list.CopyBufferRegion(&to, 0, buffer, 0, ARENA);
                    list.list.ResourceBarrier(&[turn(buffer, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_COMMON)]);
                }
                list.keep(&to);
                copies.push((to, data as usize));
            }
            self.dump.due = Some((self.frame + 12, copies));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_piece_takes_what_changed() {
        let mut title = [7u8; PIECE];
        let mut ours = vec![0u8; PIECE];
        assert_eq!(merge(&title, &mut ours, true), PIECE / 4);
        assert_eq!(ours, title);
        assert_eq!(merge(&title, &mut ours, false), 0);
        // A dword of it.
        title[41] = 8;
        assert_eq!(merge(&title, &mut ours, false), 1);
        assert_eq!(ours, title);
    }

    #[test]
    fn a_failed_arena_is_not_asked_for_again_that_frame() {
        let mut full = Full::default();
        // Before any failure, every frame (the first frame number is u64::MAX until faults are read).
        assert!(full.may_try(u64::MAX) && full.may_try(0) && full.may_try(7));
        full.failed(7);
        assert!(!full.may_try(7));
        assert!(full.may_try(8));
        full.failed(u64::MAX);
        assert!(!full.may_try(u64::MAX));
        assert!(full.may_try(0));
    }

    #[test]
    fn a_packed_structure_is_known_by_its_header() {
        let header = |version: u32, nodes: u32| u64::from(version) | u64::from(nodes) << 32;
        assert_eq!(packed_len(header(0x8102_0006, 0x9a1a)), Some(0x9a1b * 64));
        // Unpacked, a top level, another version, no size, too big.
        assert_eq!(packed_len(header(0x8002_0006, 0x9a1a)), None);
        assert_eq!(packed_len(header(0x0000_0006, 5)), None);
        assert_eq!(packed_len(header(0x8102_0007, 5)), None);
        assert_eq!(packed_len(header(0x8102_0006, 0)), None);
        assert_eq!(packed_len(header(0x8102_0006, 1 << 21)), None);
    }
}


#[cfg(feature = "diagnostics")]
impl Memory {
    /// What a page a shader found empty is ([`bfaults`]), asked before it
    /// is given a place.
    fn bf_class(&self, page: u64) -> usize {
        use bfaults::*;
        if page < 0x10 {
            NEAR_NULL
        } else if page < 0x1_0000 {
            LOW
        } else if page >= u64::from(MEMORY_PAGES) - 1 {
            TOP
        } else if self.copy_of(page).is_some() {
            HELD
        } else if !crate::texture::committed((page * PAGE) as *const u8, PAGE as usize) {
            match bfaults::mapping(page) {
                None => UNCOMMITTED,
                Some((map, unmap)) if unmap > map => UNMAPPED,
                Some(_) => MAPPED,
            }
        } else if crate::shadow::in_buffer(page * PAGE, PAGE).is_some() {
            BUFFER
        } else if self.faulted >= faults_all() {
            CAPPED
        } else {
            TITLE
        }
    }
}

/// `VICTORY_BUILDER_FAULTS=1` (diagnostics): every program that comes to
/// title memory by address (the structure builder's stages and the walkers)
/// gets a section of the faults' buffer of its own (the first
/// [`SECTIONS`]` - 1`; the rest share section 0), and each page a program
/// found without a copy is put in a class when the faults are read: near
/// null (below 1 MiB), low (below 4 GiB: no title memory there), top (past
/// the directory, 2^37 and up, all read as its last entry), held (it had a
/// place by then: the directory on the card did not have it yet, or it came
/// this frame for another), uncommitted (no memory there), in a title buffer,
/// title memory past the faults' cap (never brought), title memory (brought
/// now). Every [`EVERY`] frames one `bfault` line per section: pages a frame
/// by class, distinct pages, examples (uncommitted ones with the allocation
/// they lie in), and each program's first dispatch (`bfault_prog`).
#[cfg(feature = "diagnostics")]
mod bfaults {
    use std::collections::{BTreeMap, HashMap, HashSet};

    pub(super) const SECTIONS: usize = 64;
    const EVERY: u64 = 200;
    pub(super) const NEAR_NULL: usize = 0;
    pub(super) const LOW: usize = 1;
    pub(super) const TOP: usize = 2;
    pub(super) const HELD: usize = 3;
    pub(super) const UNCOMMITTED: usize = 4;
    pub(super) const BUFFER: usize = 5;
    pub(super) const CAPPED: usize = 6;
    pub(super) const TITLE: usize = 7;
    /// Not readable, and the title unmapped it last; mapped it last.
    pub(super) const UNMAPPED: usize = 8;
    pub(super) const MAPPED: usize = 9;
    const CLASSES: usize = 10;
    const NAMES: [&str; CLASSES] = ["null", "low", "top", "held", "uncommitted", "buffer", "capped", "title", "unmapped", "mapped_unreadable"];

    /// Per 64 KiB page the title mapped or unmapped: the frame of the last
    /// mapping and the last unmapping (1 + frame; 0 none).
    static MAPPINGS: std::sync::Mutex<Option<HashMap<u64, (u64, u64)>>> = std::sync::Mutex::new(None);

    pub(super) fn note_mapping(at: u64, pages: usize, mapped: bool) {
        if !on() {
            return;
        }
        let frame = crate::frame::current() + 1;
        let mut g = MAPPINGS.lock().unwrap_or_else(|e| e.into_inner());
        let m = g.get_or_insert_with(HashMap::new);
        for p in at / super::PAGE..(at / super::PAGE + pages as u64) {
            let e = m.entry(p).or_insert((0, 0));
            if mapped { e.0 = frame } else { e.1 = frame }
        }
    }

    pub(super) fn mapping(page: u64) -> Option<(u64, u64)> {
        MAPPINGS.lock().unwrap_or_else(|e| e.into_inner()).as_ref()?.get(&page).copied()
    }

    pub(super) fn on() -> bool {
        static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *ON.get_or_init(|| std::env::var("VICTORY_BUILDER_FAULTS").is_ok_and(|v| v == "1"))
    }

    #[derive(Default)]
    struct Section {
        name: String,
        reads: bool,
        /// Dispatches since the last line.
        uses: u64,
        counts: [u64; CLASSES],
        distinct: [HashSet<u64>; CLASSES],
        /// Low pages by how often noted.
        low: BTreeMap<u64, u32>,
        /// By console instruction (`VICTORY_FAULT_SITE`, byte offset mod 8 KiB) and class: notes.
        sites: HashMap<(u32, usize), u64>,
        /// By console instruction and the address's bits 32-39 (`VICTORY_FAULT_PROBE`): notes.
        high: BTreeMap<(u32, u64), u64>,
    }

    #[derive(Default)]
    pub(super) struct Bf {
        /// Pages of structures named in upload memory, by class when recorded, and examples.
        uploads: [u64; CLASSES],
        upload_some: BTreeMap<usize, Vec<u64>>,
        by_pipeline: HashMap<usize, usize>,
        sections: Vec<Section>,
        from: u64,
        frames: u64,
        instances_at: u64,
    }

    /// `n` instance descriptions of 64 bytes at `at`: the structure each
    /// names (dword 14-15, if its mask, the top byte of dword 12, is not 0),
    /// by kind of address, with examples, and how many of them shifted left
    /// by 3 would be held memory.
    fn instances(frame: u64, at: u64, n: usize) {
        let mut bytes = vec![0u8; n * 64];
        if !crate::texture::committed(at as *const u8, bytes.len()) {
            tracing::info!(target: "bfault", "bfault_instances frame={frame} at={at:#x} n={n}: not readable");
            return;
        }
        crate::host::copy_mapped(bytes.as_mut_ptr(), at as *const u8, bytes.len(), false);
        let (mut masked, mut null, mut heap, mut shifted, mut other, mut shifted_there) = (0, 0, 0, 0, 0, 0);
        let mut some: Vec<String> = Vec::new();
        for d in bytes.chunks_exact(64) {
            let w12 = u32::from_le_bytes(d[48..52].try_into().unwrap_or_default());
            let blas = u64::from_le_bytes(d[56..64].try_into().unwrap_or_default());
            if w12 >> 24 == 0 {
                masked += 1;
                continue;
            }
            if blas == 0 {
                null += 1;
            } else if (0x1_0000_0000..1 << 37).contains(&blas) && crate::texture::committed(blas as *const u8, 64) {
                heap += 1;
            } else if (0x3_0000_0000..0x4_0000_0000).contains(&blas) {
                shifted += 1;
                if crate::texture::committed((blas << 3) as *const u8, 64) {
                    shifted_there += 1;
                }
                if some.len() < 6 {
                    some.push(format!("{blas:#x}(<<3 {:#x})", blas << 3));
                }
            } else {
                other += 1;
                if some.len() < 10 {
                    some.push(format!("other:{blas:#x}"));
                }
            }
        }
        tracing::info!(
            target: "bfault",
            "bfault_instances frame={frame} at={at:#x} n={n} masked={masked} null={null} readable={heap} in_0x3xxxxxxxx={shifted} (<<3 readable {shifted_there}) other={other} e.g. [{}]",
            some.join(",")
        );
        roots(frame, &bytes);
    }

    /// Where the instances' structures live (the GPU-only heap 0x1c00000000.., the CPU heap
    /// 0x1800000000.., other title memory below) and what the top-level stage's node load
    /// (190fbf0e 0x4b24: structure + ((dword 12 of the header & 0x3fffffff) >> 3 << 6)) names
    /// from the header as the CPU has it: committed, in [0x300000000, 0x400000000), other.
    fn roots(frame: u64, bytes: &[u8]) {
        let mut region = [0u32; 4];
        let mut root = [[0u32; 4]; 4];
        let mut some: Vec<String> = Vec::new();
        for d in bytes.chunks_exact(64) {
            let w12 = u32::from_le_bytes(d[48..52].try_into().unwrap_or_default());
            let blas = u64::from_le_bytes(d[56..64].try_into().unwrap_or_default());
            if w12 >> 24 == 0 || blas == 0 {
                continue;
            }
            let r = match blas {
                0x1c_0000_0000..0x20_0000_0000 => 0,
                0x18_0000_0000..0x1c_0000_0000 => 1,
                0x1_0000_0000..0x18_0000_0000 => 2,
                _ => 3,
            };
            region[r] += 1;
            if !crate::texture::committed((blas + 48) as *const u8, 4) {
                continue;
            }
            let mut h = [0u8; 4];
            crate::host::copy_mapped(h.as_mut_ptr(), (blas + 48) as *const u8, 4, false);
            let h = u32::from_le_bytes(h);
            let node = blas.wrapping_add((u64::from(h & 0x3fff_ffff) >> 3) << 6);
            let c = if h & 0x3fff_ffff == 0 {
                0
            } else if crate::texture::committed(node as *const u8, 16) {
                1
            } else if (0x3_0000_0000..0x4_0000_0000).contains(&node) {
                2
            } else {
                3
            };
            root[r][c] += 1;
            if c >= 2 && some.len() < 8 {
                some.push(format!("{blas:#x}+h{h:#x}->{node:#x}"));
            }
        }
        tracing::info!(
            target: "bfault",
            "bfault_roots frame={frame} structures gpuheap/cpuheap/title/other={region:?} root by region [zero,committed,in_0x3,other]={root:?} e.g. [{}]",
            some.join(",")
        );
    }

    impl Bf {
        fn ensure(&mut self) {
            if self.sections.is_empty() {
                self.sections.resize_with(SECTIONS, Section::default);
                self.sections[0].name = "shared".into();
            }
        }

        pub(super) fn upload(&mut self, class: usize, word: u64) {
            self.uploads[class] += 1;
            let some = self.upload_some.entry(class).or_default();
            if some.len() < 4 {
                some.push(word);
            }
        }

        /// Whether the programs of `section` only read.
        pub(super) fn reads(&self, section: usize) -> bool {
            self.sections.get(section).is_some_and(|s| s.reads && section > 0)
        }

        /// The section of `pipeline`'s fault notes.
        #[allow(clippy::too_many_arguments)]
        pub(super) fn section(
            &mut self,
            pipeline: usize,
            reads: bool,
            frame: u64,
            addresses: &[u64],
            written: &[u64],
            constants: &[u32],
            threads: Option<[u32; 3]>,
        ) -> usize {
            self.ensure();
            let next = self.by_pipeline.len() + 1;
            let section = match self.by_pipeline.get(&pipeline) {
                Some(&k) => k,
                None => {
                    let name = crate::pipeline::short_hash(pipeline as crate::object::This);
                    let k = if next < SECTIONS { next } else { 0 };
                    let hex = |v: &[u64]| v.iter().map(|a| format!("{a:#x}")).collect::<Vec<_>>().join(",");
                    tracing::info!(
                        target: "bfault",
                        "bfault_prog frame={frame} section={k} prog={name} reads={reads} builder={} threads={threads:?} addresses=[{}] written=[{}] constants=[{}]",
                        crate::pipeline::is_builder(pipeline as crate::object::This),
                        hex(addresses),
                        hex(written),
                        constants.iter().take(24).map(|c| format!("{c:#x}")).collect::<Vec<_>>().join(",")
                    );
                    if k > 0 {
                        self.sections[k].name = name;
                        self.sections[k].reads = reads;
                    }
                    self.by_pipeline.insert(pipeline, k);
                    k
                }
            };
            self.sections[section].uses += 1;
            // The top-level stage 190fbf0e: what its instances name (title memory as the CPU has it).
            if self.sections[section].name == "190fbf0e" && frame >= self.instances_at && constants.len() > 7 {
                self.instances_at = frame + EVERY;
                instances(frame, u64::from(constants[2]) | u64::from(constants[3]) << 32, constants[7].max(constants[6]).min(8192) as usize);
            }
            section
        }

        /// The faults read at the start of `frame`: (section, page, class).
        pub(super) fn frame(&mut self, frame: u64, noted: &[(usize, u64, usize, u32)]) {
            self.ensure();
            if self.from == 0 {
                self.from = frame;
            }
            self.frames += 1;
            for &(s, page, class, site) in noted {
                let sec = &mut self.sections[s];
                if crate::memory::site_on() {
                    *sec.sites.entry((site, class)).or_insert(0) += 1;
                    if std::env::var_os("VICTORY_FAULT_PROBE").is_some() {
                        *sec.high.entry((site, page >> 16)).or_insert(0) += 1;
                    }
                }
                sec.counts[class] += 1;
                sec.distinct[class].insert(page);
                if class == NEAR_NULL || class == LOW {
                    *sec.low.entry(page).or_insert(0) += 1;
                }
            }
            if frame < self.from + EVERY {
                return;
            }
            let frames = self.frames.max(1) as f64;
            let per: Vec<String> =
                (0..CLASSES).filter(|&c| self.uploads[c] > 0).map(|c| format!("{}={:.1}", NAMES[c], self.uploads[c] as f64 / frames)).collect();
            let some: Vec<String> = self
                .upload_some
                .iter()
                .flat_map(|(&c, v)| {
                    v.iter().map(move |&w| {
                        let (m, u) = mapping(w >> 16).unwrap_or_default();
                        format!("{}:{w:#x}(m{} u{})", NAMES[c], m.saturating_sub(1), u.saturating_sub(1))
                    })
                })
                .collect();
            tracing::info!(target: "bfault", "bfault_upload frame={frame} per_frame [{}] e.g. [{}]", per.join(" "), some.join(","));
            self.uploads = [0; CLASSES];
            self.upload_some.clear();
            for (k, sec) in self.sections.iter_mut().enumerate() {
                let all: u64 = sec.counts.iter().sum();
                if all == 0 && sec.uses == 0 {
                    continue;
                }
                let per: Vec<String> = (0..CLASSES)
                    .filter(|&c| sec.counts[c] > 0)
                    .map(|c| format!("{}={:.1}/{}", NAMES[c], sec.counts[c] as f64 / frames, sec.distinct[c].len()))
                    .collect();
                let mut top: Vec<(u64, u32)> = sec.low.iter().map(|(&p, &n)| (p, n)).collect();
                top.sort_by(|a, b| b.1.cmp(&a.1));
                let low: Vec<String> = top.iter().take(8).map(|(p, n)| format!("{:#x}x{}", p << 16, n)).collect();
                let pick = |c: usize, n: usize| -> Vec<u64> {
                    let mut v: Vec<u64> = sec.distinct[c].iter().copied().collect();
                    v.sort_unstable();
                    let step = v.len().div_ceil(n).max(1);
                    v.into_iter().step_by(step).collect()
                };
                let unc: Vec<String> = pick(UNCOMMITTED, 3).into_iter().map(|p| format!("{:#x}{}", p << 16, region(p << 16))).collect();
                let unmapped: Vec<String> = pick(UNMAPPED, 3)
                    .into_iter()
                    .map(|p| {
                        let (m, u) = mapping(p).unwrap_or_default();
                        format!("{:#x}(mapped f{} unmapped f{})", p << 16, m.saturating_sub(1), u.saturating_sub(1))
                    })
                    .collect();
                let other: Vec<String> = [HELD, BUFFER, CAPPED, TITLE, MAPPED]
                    .into_iter()
                    .flat_map(|c| pick(c, 3).into_iter().map(move |p| format!("{}:{:#x}", NAMES[c], p << 16)))
                    .collect();
                if !sec.sites.is_empty() {
                    let mut by: Vec<((u32, usize), u64)> = sec.sites.drain().collect();
                    by.sort_by(|a, b| b.1.cmp(&a.1));
                    let top: Vec<String> =
                        by.iter().take(16).map(|((site, c), n)| format!("{:#x}:{}={:.1}", site << 2, NAMES[*c], *n as f64 / frames)).collect();
                    tracing::info!(target: "bfault", "bfault_site frame={frame} section={k} prog={} sites=[{}]", sec.name, top.join(","));
                    if !sec.high.is_empty() {
                        let high: Vec<String> = std::mem::take(&mut sec.high)
                            .into_iter()
                            .map(|((site, hi), n)| format!("{:#x}:hi{hi:#x}={n}", site << 2))
                            .collect();
                        tracing::info!(target: "bfault", "bfault_probe frame={frame} section={k} prog={} [{}]", sec.name, high.join(","));
                    }
                }
                tracing::info!(
                    target: "bfault",
                    "bfault frame={frame} section={k} prog={} reads={} uses={:.1} pages={:.1} [{}] low=[{}] uncommitted=[{}] unmapped=[{}] other=[{}]",
                    sec.name,
                    sec.reads,
                    sec.uses as f64 / frames,
                    all as f64 / frames,
                    per.join(" "),
                    low.join(","),
                    unc.join(","),
                    unmapped.join(","),
                    other.join(",")
                );
                sec.uses = 0;
                sec.counts = [0; CLASSES];
                sec.distinct.iter_mut().for_each(HashSet::clear);
                sec.low.clear();
            }
            self.from = frame;
            self.frames = 0;
        }
    }

    /// The state of the memory at `at` and the allocation it lies in.
    fn region(at: u64) -> String {
        use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_FREE, MEM_RESERVE, MEMORY_BASIC_INFORMATION, VirtualQuery};
        // SAFETY: plain data filled in by the query.
        let mut info: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: a valid out pointer of the right size.
        let n = unsafe { VirtualQuery(at as *const _, &mut info, size_of_val(&info)) };
        if n == 0 {
            return "(?)".into();
        }
        let state = match info.State {
            MEM_FREE => "free",
            MEM_RESERVE => "reserved",
            MEM_COMMIT => "commit",
            _ => "other",
        };
        format!("({state} in {:#x} type {:#x} protect {:#x})", info.AllocationBase as u64, info.Type, info.Protect)
    }
}
