//! What the card wrote into title memory that the title unmapped before it
//! landed (the relay, `crate::shadow::relay`).
//!
//! A submission sent ahead runs on the card against the pages mapped at its
//! addresses when it was prepared; what it wrote comes back into title
//! memory when it lands, later. If the title unmapped those addresses in
//! between (and mapped other pages there), the console's card wrote the old
//! pages: the bytes must not land on the new ones (T4 scenario 4, drops lane;
//! old base: lab d5fdb98, `VICTORY_MAP_STALE_SKIP`; upstream: VIctory PR
//! #2612, Belobug `VICTORY_MAP_SETTLE`). A submission prepared after the
//! unmapping ran against the new pages, and what it declared lands as before.
//!
//! Where the old pages are a section's (physical pages the title may still
//! show elsewhere, a pool view for one), the bytes go into them through our
//! own view of the section, as the console's card wrote them, and the title's
//! other views of them are told ([`crate::watch::views_mapped`]). Where they
//! were the title's own memory (freed and taken again, VIctory #3077), the
//! bytes are dropped. The merges of copies in the PC's memory
//! (`Shadow::put_changed`) only drop: they know the card's bytes only against
//! what the title address shows now.
//!
//! On with the relay; `VICTORY_REMAP_LANDING=0` lands everything at the title
//! address (the old way).

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// Where the pages of an unmapped range still are: our view of their section
/// (the address of the range's first byte there), the section, and the
/// range's offset in it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Kept {
    pub(crate) at: usize,
    pub(crate) section: usize,
    pub(crate) offset: u64,
}

/// An unmapping told while submissions may be in the air.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Unmapped {
    at: usize,
    end: usize,
    /// Its number among the unmappings.
    number: u64,
    /// Where its pages still are, if they are a section's.
    kept: Option<Kept>,
}

/// A range the landing under way does not put at its title address: `to`,
/// where it goes instead, if anywhere.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Stale {
    pub(crate) at: usize,
    pub(crate) end: usize,
    pub(crate) to: Option<Kept>,
}

static UNMAPPED: Mutex<Vec<Unmapped>> = Mutex::new(Vec::new());
/// Unmappings told so far.
static UNMAPPINGS: AtomicU64 = AtomicU64::new(0);
/// The stale ranges of the landing under way, and whether there are any.
static STALE: Mutex<Vec<Stale>> = Mutex::new(Vec::new());
static STALE_ANY: AtomicBool = AtomicBool::new(false);
/// Merges that kept bytes out of their title address, the bytes, and of
/// those the bytes put into the old pages instead.
static KEPT: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

/// T4's broken mode (tests only): everything lands at its title address.
#[cfg(test)]
pub(crate) static BREAK: AtomicBool = AtomicBool::new(false);

pub(crate) fn on() -> bool {
    #[cfg(test)]
    if BREAK.load(Ordering::Relaxed) {
        return false;
    }
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| crate::shadow::relay() && std::env::var_os("VICTORY_REMAP_LANDING").is_none_or(|v| v != "0"))
}

/// The unmappings told so far: what a submission notes as it is prepared.
pub(crate) fn seen() -> u64 {
    UNMAPPINGS.load(Ordering::Acquire)
}

/// The runtime is about to unmap `[at, at + len)`
/// (`crate::watch::title_memory_unmapping`). Its views are still known
/// (`crate::inplace`): where its pages stay is noted, 64 KiB page by page.
pub(crate) fn unmapping(at: usize, len: usize) {
    if len == 0 || !on() {
        return;
    }
    const K64: usize = 64 << 10;
    let end = at.saturating_add(len);
    let mut pieces: Vec<(usize, usize, Option<Kept>)> = Vec::new();
    let mut p = at;
    while p < end {
        let e = ((p / K64 + 1) * K64).min(end);
        let kept = crate::inplace::section_of(p, e - p)
            .and_then(|(section, offset)| Some(Kept { at: crate::inplace::beside(p, e - p)?, section, offset }));
        match pieces.last_mut() {
            Some(last) if last.1 == p && last.2.is_none() && kept.is_none() => last.1 = e,
            _ => pieces.push((p, e, kept)),
        }
        p = e;
    }
    let mut unmapped = UNMAPPED.lock().unwrap_or_else(|e| e.into_inner());
    let number = UNMAPPINGS.fetch_add(1, Ordering::AcqRel) + 1;
    unmapped.extend(pieces.into_iter().map(|(at, end, kept)| Unmapped { at, end, number, kept }));
}

/// The title frees `[at, at + len)` of its own memory (no length: the whole
/// allocation; `crate::watch::title_memory_freed`): an unmapping, its pages
/// gone for good.
pub(crate) fn freeing(at: usize, len: usize) {
    if !on() {
        return;
    }
    unmapping(at, if len != 0 { len } else { allocation_len(at) });
}

/// The bytes of the allocation whose base is `at` (0 if none is).
fn allocation_len(at: usize) -> usize {
    use windows_sys::Win32::System::Memory::{MEMORY_BASIC_INFORMATION, VirtualQuery};
    let mut end = at;
    loop {
        // SAFETY: plain data filled in by the query.
        let mut info: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: a valid out pointer of the right size.
        let n = unsafe { VirtualQuery(end as *const _, &mut info, size_of_val(&info)) };
        if n == 0 || info.AllocationBase as usize != at || info.RegionSize == 0 {
            return end - at;
        }
        end = info.BaseAddress as usize + info.RegionSize;
    }
}

/// `ranges` (address, end), sorted and joined.
fn joined(mut ranges: Vec<(usize, usize)>) -> Vec<(usize, usize)> {
    ranges.sort_unstable();
    let mut out: Vec<(usize, usize)> = Vec::with_capacity(ranges.len());
    for (a, e) in ranges {
        match out.last_mut() {
            Some(last) if a <= last.1 => last.1 = last.1.max(e),
            _ => out.push((a, e)),
        }
    }
    out
}

/// `from` without `cut` (both sorted and joined).
fn without(from: &[(usize, usize)], cut: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for &(mut a, e) in from {
        for &(c, d) in cut {
            if d <= a || c >= e {
                continue;
            }
            if c > a {
                out.push((a, c));
            }
            a = a.max(d);
            if a >= e {
                break;
            }
        }
        if a < e {
            out.push((a, e));
        }
    }
    out
}

/// Of `from` (sorted, joined), what lies in `[c, d)`.
fn within(from: &[(usize, usize)], c: usize, d: usize) -> Vec<(usize, usize)> {
    from.iter()
        .filter_map(|&(a, e)| {
            let (a, e) = (a.max(c), e.min(d));
            (a < e).then_some((a, e))
        })
        .collect()
}

/// The flights about to land: for each, the unmappings seen when it was
/// prepared and the title memory it declared (address, end). What of it the
/// landing must not put at its title address: unmapped after a flight that
/// declared it was prepared, and declared by no flight prepared after that
/// unmapping. Held until the returned guard goes, which forgets the
/// unmappings no later flight can have been prepared before.
pub(crate) fn landing(flights: &[(u64, Vec<(usize, usize)>)]) -> Option<Landing> {
    if !on() || flights.is_empty() {
        return None;
    }
    let oldest = flights.iter().map(|f| f.0).min().unwrap_or(0);
    let newest = flights.iter().map(|f| f.0).max().unwrap_or(0);
    let stale = {
        let unmapped = UNMAPPED.lock().unwrap_or_else(|e| e.into_inner());
        if !unmapped.iter().any(|u| u.number > oldest) {
            return Some(Landing { newest });
        }
        stale_of(&unmapped, flights)
    };
    if stale.is_empty() {
        return Some(Landing { newest });
    }
    tracing::info!(
        ranges = stale.len(),
        first = format_args!("{:#x}", stale[0].at),
        to_old_pages = stale.iter().filter(|s| s.to.is_some()).count(),
        "what the card wrote into title memory unmapped since does not land there (VICTORY_REMAP_LANDING)"
    );
    *STALE.lock().unwrap_or_else(|e| e.into_inner()) = stale;
    STALE_ANY.store(true, Ordering::Release);
    Some(Landing { newest })
}

/// [`landing`]'s ranges: of `unmapped`, what `flights` (unmappings seen,
/// ranges declared) must not put at its title address, in order.
fn stale_of(unmapped: &[Unmapped], flights: &[(u64, Vec<(usize, usize)>)]) -> Vec<Stale> {
    let mut stale = Vec::new();
    for u in unmapped {
        let inside = |before: bool| {
            joined(
                flights
                    .iter()
                    .filter(|f| (f.0 < u.number) == before)
                    .flat_map(|f| within(&f.1, u.at, u.end))
                    .collect(),
            )
        };
        stale.extend(without(&inside(true), &inside(false)).into_iter().map(|(a, e)| Stale {
            at: a,
            end: e,
            to: u.kept.map(|k| Kept { at: k.at + (a - u.at), section: k.section, offset: k.offset + (a - u.at) as u64 }),
        }));
    }
    stale.sort_by_key(|s| s.at);
    stale
}

/// While it lives, the landing keeps its stale ranges out of title memory.
pub(crate) struct Landing {
    /// The unmappings the newest flight landing had seen.
    newest: u64,
}

impl Drop for Landing {
    fn drop(&mut self) {
        STALE_ANY.store(false, Ordering::Release);
        STALE.lock().unwrap_or_else(|e| e.into_inner()).clear();
        // Flights still to land were prepared after these: unmappings up to
        // the newest one's are nothing to them.
        UNMAPPED.lock().unwrap_or_else(|e| e.into_inner()).retain(|u| u.number > self.newest);
    }
}

/// `merged` (what is to go into title memory at `at`; `title` what was read
/// there) with the bytes of the landing's stale ranges as read; `None` if
/// none are in it.
pub(crate) fn kept(at: usize, title: &[u8], merged: &[u8]) -> Option<Vec<u8>> {
    if !STALE_ANY.load(Ordering::Acquire) {
        return None;
    }
    let stale = STALE.lock().unwrap_or_else(|e| e.into_inner());
    let end = at + merged.len().min(title.len());
    let mut out: Option<Vec<u8>> = None;
    for s in stale.iter() {
        let (a, e) = (s.at.max(at), s.end.min(end));
        if a >= e {
            continue;
        }
        let out = out.get_or_insert_with(|| merged.to_vec());
        out[a - at..e - at].copy_from_slice(&title[a - at..e - at]);
        KEPT[1].fetch_add((e - a) as u64, Ordering::Relaxed);
    }
    if out.is_some() {
        KEPT[0].fetch_add(1, Ordering::Relaxed);
    }
    out
}

/// A piece's parts (offsets from its title address) the landing puts
/// elsewhere: `base` is where offset 0 is there, `section` and `offset` the
/// section and offset of `base`.
pub(crate) struct Elsewhere {
    pub(crate) base: usize,
    pub(crate) section: usize,
    pub(crate) offset: u64,
    pub(crate) parts: Vec<(usize, usize)>,
}

/// What the landing's stale ranges make of `parts` (offsets from `title`, in
/// order; `crate::land`'s pieces): `None` if they touch none of them; else
/// the parts left at `title`, and the parts that go elsewhere.
pub(crate) fn parts_left(title: usize, parts: &[(usize, usize)]) -> Option<(Vec<(usize, usize)>, Vec<Elsewhere>)> {
    if !STALE_ANY.load(Ordering::Acquire) {
        return None;
    }
    let (first, end) = (title + parts.first()?.0, title + parts.last()?.1);
    let hit: Vec<Stale> =
        STALE.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|s| s.at < end && s.end > first).copied().collect();
    if hit.is_empty() {
        return None;
    }
    let cut: Vec<(usize, usize)> = hit.iter().map(|s| (s.at.max(first) - title, s.end.min(end) - title)).collect();
    let left = without(parts, &cut);
    let before: usize = parts.iter().map(|p| p.1 - p.0).sum();
    let after: usize = left.iter().map(|p| p.1 - p.0).sum();
    KEPT[0].fetch_add(1, Ordering::Relaxed);
    KEPT[1].fetch_add((before - after) as u64, Ordering::Relaxed);
    let mut elsewhere = Vec::new();
    for (s, &(c, d)) in hit.iter().zip(&cut) {
        let Some(to) = s.to else { continue };
        let inside = within(parts, c, d);
        if inside.is_empty() {
            continue;
        }
        KEPT[2].fetch_add(inside.iter().map(|p| (p.1 - p.0) as u64).sum::<u64>(), Ordering::Relaxed);
        // `title + o` is `s.at + (title + o - s.at)`: there, `to.at` plus that.
        let shift = title.wrapping_sub(s.at);
        elsewhere.push(Elsewhere {
            base: to.at.wrapping_add(shift),
            section: to.section,
            offset: to.offset.wrapping_add(shift as u64),
            parts: inside,
        });
    }
    Some((left, elsewhere))
}

/// Whether `[at, at + len)` was unmapped after a flight that saw `seen`
/// unmappings was prepared (its bottom-of-pipe writes).
pub(crate) fn unmapped_after(seen: u64, at: usize, len: usize) -> bool {
    on() && UNMAPPED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .any(|u| u.number > seen && u.at < at + len && u.end > at)
}

/// Merges that kept bytes out of their title address, the bytes, and of
/// them the bytes put into the old pages instead.
pub(crate) fn stats() -> [u64; 3] {
    KEPT.each_ref().map(|k| k.load(Ordering::Relaxed))
}

/// The frame-rate line's part: since the start, when any.
pub(crate) fn line() {
    let [merges, bytes, old] = stats();
    if merges > 0 {
        tracing::info!(
            "landings kept what the card wrote out of title memory unmapped since its flight was prepared: {merges} pieces, {bytes} bytes since the start, {old} of them put into the old pages (VICTORY_REMAP_LANDING)"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_join_and_cut() {
        assert_eq!(joined(vec![(5, 8), (0, 2), (1, 4), (8, 9)]), vec![(0, 4), (5, 9)]);
        assert_eq!(without(&[(0, 10), (20, 30)], &[(2, 4), (8, 22)]), vec![(0, 2), (4, 8), (22, 30)]);
        assert_eq!(without(&[(0, 10)], &[]), vec![(0, 10)]);
        assert_eq!(without(&[(0, 10)], &[(0, 10)]), Vec::<(usize, usize)>::new());
        assert_eq!(within(&[(0, 10), (20, 30)], 5, 25), vec![(5, 10), (20, 25)]);
    }

    #[test]
    fn only_what_flights_from_before_an_unmapping_wrote_stays_out() {
        // [100, 200) unmapped as the 2nd unmapping.
        let unmapped = [Unmapped { at: 100, end: 200, number: 2, kept: None }];
        let r = |v: Vec<(usize, usize)>| v.into_iter().map(|(at, end)| Stale { at, end, to: None }).collect::<Vec<_>>();
        // Prepared before it: what it wrote there stays out.
        assert_eq!(stale_of(&unmapped, &[(1, vec![(50, 150)])]), r(vec![(100, 150)]));
        // Prepared after it: it ran against the new pages.
        assert_eq!(stale_of(&unmapped, &[(2, vec![(50, 150)])]), r(vec![]));
        // Both: the later one's bytes land; the rest of the earlier one's stays out.
        assert_eq!(stale_of(&unmapped, &[(1, vec![(100, 200)]), (3, vec![(120, 140)])]), r(vec![(100, 120), (140, 200)]));
        // Outside the unmapping: lands.
        assert_eq!(stale_of(&unmapped, &[(0, vec![(0, 100), (200, 300)])]), r(vec![]));
    }

    #[test]
    fn stale_ranges_of_a_section_go_to_its_pages() {
        let kept = Some(Kept { at: 50_000, section: 7, offset: 300 });
        let unmapped = [Unmapped { at: 1000, end: 2000, number: 2, kept }];
        let got = stale_of(&unmapped, &[(1, vec![(1100, 1200)])]);
        assert_eq!(got, vec![Stale { at: 1100, end: 1200, to: Some(Kept { at: 50_100, section: 7, offset: 400 }) }]);
    }
}
