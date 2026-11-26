//! What the card wrote into title memory that the title unmapped before it
//! landed (the relay, `crate::shadow::relay`).
//!
//! A submission sent ahead runs on the card against the pages mapped at its
//! addresses when it was prepared; what it wrote comes back into title
//! memory when it lands, later. If the title unmapped those addresses in
//! between (and mapped other pages there), the console's card wrote the old
//! pages: the bytes must not land on the new ones (T4 scenario 4, drops lane;
//! old base: lab d5fdb98, `VICTORY_MAP_STALE_SKIP`). A submission prepared
//! after the unmapping ran against the new pages, and what it declared lands
//! as before.
//!
//! On with the relay; `VICTORY_REMAP_LANDING=0` lands everything (the old
//! way).

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// Unmappings told while submissions may be in the air: (address, end, its
/// number among the unmappings).
static UNMAPPED: Mutex<Vec<(usize, usize, u64)>> = Mutex::new(Vec::new());
/// Unmappings told so far.
static UNMAPPINGS: AtomicU64 = AtomicU64::new(0);
/// The ranges the landing under way leaves as they are, and whether there
/// are any.
static STALE: Mutex<Vec<(usize, usize)>> = Mutex::new(Vec::new());
static STALE_ANY: AtomicBool = AtomicBool::new(false);
/// Landings that left bytes as they were, and the bytes.
static KEPT: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

pub(crate) fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        crate::shadow::relay() && std::env::var_os("VICTORY_REMAP_LANDING").is_none_or(|v| v != "0")
    })
}

/// The unmappings told so far: what a submission notes as it is prepared.
pub(crate) fn seen() -> u64 {
    UNMAPPINGS.load(Ordering::Acquire)
}

/// The runtime is about to unmap `[at, at + len)` (`crate::watch::title_memory_unmapping`).
pub(crate) fn unmapping(at: usize, len: usize) {
    if len == 0 || !on() {
        return;
    }
    let mut unmapped = UNMAPPED.lock().unwrap_or_else(|e| e.into_inner());
    let number = UNMAPPINGS.fetch_add(1, Ordering::AcqRel) + 1;
    unmapped.push((at, at.saturating_add(len), number));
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

/// The flights about to land: for each, the unmappings seen when it was
/// prepared and the title memory it declared (address, end). What of it the
/// landing must leave as it is: unmapped after a flight that declared it was
/// prepared, and declared by no flight prepared after that unmapping. Held
/// until the returned guard goes, which forgets the unmappings no later
/// flight can have been prepared before.
pub(crate) fn landing(flights: &[(u64, Vec<(usize, usize)>)]) -> Option<Landing> {
    if !on() || flights.is_empty() {
        return None;
    }
    let oldest = flights.iter().map(|f| f.0).min().unwrap_or(0);
    let newest = flights.iter().map(|f| f.0).max().unwrap_or(0);
    let stale = {
        let unmapped = UNMAPPED.lock().unwrap_or_else(|e| e.into_inner());
        if !unmapped.iter().any(|u| u.2 > oldest) {
            return Some(Landing { newest });
        }
        stale_of(&unmapped, flights)
    };
    if stale.is_empty() {
        return Some(Landing { newest });
    }
    tracing::info!(
        ranges = stale.len(),
        first = format_args!("{:#x}", stale[0].0),
        "what the card wrote into title memory unmapped since is left out of the landing (VICTORY_REMAP_LANDING)"
    );
    *STALE.lock().unwrap_or_else(|e| e.into_inner()) = stale;
    STALE_ANY.store(true, Ordering::Release);
    Some(Landing { newest })
}

/// [`landing`]'s ranges: of `unmapped` (address, end, number), what
/// `flights` (unmappings seen, ranges declared) must leave, joined.
fn stale_of(
    unmapped: &[(usize, usize, u64)],
    flights: &[(u64, Vec<(usize, usize)>)],
) -> Vec<(usize, usize)> {
    let mut stale = Vec::new();
    for &(at, end, number) in unmapped {
        let inside = |before: bool| {
            joined(
                flights
                    .iter()
                    .filter(|f| (f.0 < number) == before)
                    .flat_map(|f| f.1.iter())
                    .filter_map(|&(a, e)| {
                        let (a, e) = (a.max(at), e.min(end));
                        (a < e).then_some((a, e))
                    })
                    .collect(),
            )
        };
        stale.extend(without(&inside(true), &inside(false)));
    }
    joined(stale)
}

/// While it lives, the landing leaves its stale ranges as they are.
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
        UNMAPPED
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|u| u.2 > self.newest);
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
    for &(a, e) in stale.iter() {
        let (a, e) = (a.max(at), e.min(end));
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

/// Of `parts` (offsets from `title` to `title` + end, in order), those the
/// landing's stale ranges leave; `None` if none are in them
/// (`crate::land`'s pieces).
pub(crate) fn parts_left(title: usize, parts: &[(usize, usize)]) -> Option<Vec<(usize, usize)>> {
    if !STALE_ANY.load(Ordering::Acquire) {
        return None;
    }
    let stale = STALE.lock().unwrap_or_else(|e| e.into_inner());
    let (first, end) = (title + parts.first()?.0, title + parts.last()?.1);
    let cut: Vec<(usize, usize)> = stale
        .iter()
        .filter(|&&(a, e)| a < end && e > first)
        .map(|&(a, e)| (a.max(first) - title, e.min(end) - title))
        .collect();
    drop(stale);
    if cut.is_empty() {
        return None;
    }
    let left = without(parts, &cut);
    let before: usize = parts.iter().map(|p| p.1 - p.0).sum();
    let after: usize = left.iter().map(|p| p.1 - p.0).sum();
    KEPT[0].fetch_add(1, Ordering::Relaxed);
    KEPT[1].fetch_add((before - after) as u64, Ordering::Relaxed);
    Some(left)
}

/// Whether `[at, at + len)` was unmapped after a flight that saw `seen`
/// unmappings was prepared (its bottom-of-pipe writes).
pub(crate) fn unmapped_after(seen: u64, at: usize, len: usize) -> bool {
    on() && UNMAPPED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .any(|&(a, e, number)| number > seen && a < at + len && e > at)
}

/// Merges that left bytes out, and the bytes.
pub(crate) fn stats() -> [u64; 2] {
    [
        KEPT[0].load(Ordering::Relaxed),
        KEPT[1].load(Ordering::Relaxed),
    ]
}

/// The frame-rate line's part: since the start, when any.
pub(crate) fn line() {
    let [merges, bytes] = stats();
    if merges > 0 {
        tracing::info!(
            "landings left out what the card wrote into title memory unmapped since its flight was prepared: {merges} pieces, {bytes} bytes since the start (VICTORY_REMAP_LANDING)"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_join_and_cut() {
        assert_eq!(
            joined(vec![(5, 8), (0, 2), (1, 4), (8, 9)]),
            vec![(0, 4), (5, 9)]
        );
        assert_eq!(
            without(&[(0, 10), (20, 30)], &[(2, 4), (8, 22)]),
            vec![(0, 2), (4, 8), (22, 30)]
        );
        assert_eq!(without(&[(0, 10)], &[]), vec![(0, 10)]);
        assert_eq!(
            without(&[(0, 10)], &[(0, 10)]),
            Vec::<(usize, usize)>::new()
        );
    }

    #[test]
    fn only_what_flights_from_before_an_unmapping_wrote_stays_out() {
        // [100, 200) unmapped as the 2nd unmapping.
        let unmapped = [(100, 200, 2)];
        // Prepared before it: what it wrote there stays out.
        assert_eq!(
            stale_of(&unmapped, &[(1, vec![(50, 150)])]),
            vec![(100, 150)]
        );
        // Prepared after it: it ran against the new pages.
        assert_eq!(stale_of(&unmapped, &[(2, vec![(50, 150)])]), vec![]);
        // Both: the later one's bytes land; the rest of the earlier one's stays out.
        assert_eq!(
            stale_of(&unmapped, &[(1, vec![(100, 200)]), (3, vec![(120, 140)])]),
            vec![(100, 120), (140, 200)]
        );
        // Outside the unmapping: lands.
        assert_eq!(
            stale_of(&unmapped, &[(0, vec![(0, 100), (200, 300)])]),
            vec![]
        );
    }
}
