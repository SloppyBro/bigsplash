//! Switches that change while the title runs, so that one run (same save,
//! same scene) measures both sides of an A/B, and the player can flip them.
//!
//! - `VICTORY_LIVE_AT="f2000:VICTORY_PLACED_FILLS=0;f2600:VICTORY_PLACED_FILLS=1"`:
//!   changes at presented frame numbers.
//! - `VICTORY_LIVE_FILE=<path>`: lines `VICTORY_X=value` (`#` comments),
//!   read again once a second; a line whose value differs from the file's
//!   last reading sets the switch (so the file and `VICTORY_LIVE_AT` do not
//!   fight: only edits of the file count).
//!
//! Changes take effect at the title's present, and every one is logged as
//! `live: frame=N VICTORY_X old->new (source)` (`vg6_judge.py` splits a run
//! at these lines). Without either variable nothing here runs past one
//! relaxed load per read.
//!
//! Only switches whose readers decide afresh at each use, and stay correct
//! when the value differs between two uses in one list or submission, are
//! here ([`LIVE`]). To add one: an entry in [`LIVE`] (name and its start
//! rule), and its reader asks [`value`] / [`on`] before its own `OnceLock`.
// (The readers are Windows-only host code.)
#![cfg_attr(not(windows), allow(dead_code))]

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// A switch that may change while the title runs.
#[derive(Clone, Copy)]
pub(crate) enum Live {
    PlacedOrder,
    PlacedFills,
    TexByAddress,
    MemoryZero,
    Profile,
}

struct Entry {
    name: &'static str,
    /// Its value at start, by its own rule, from its variable.
    start: fn(Option<&str>) -> u64,
}

/// The switches, in the order of [`Live`].
const LIVE: [Entry; 5] = [
    // `host/card_steps.rs::placed_order`: read by each submission's cut and
    // plan; a plan with it on still refuses a copy that stands in the way,
    // so a cut made one way and a plan the other only refuse more.
    Entry { name: "VICTORY_PLACED_ORDER", start: |v| u64::from(v.is_none_or(|v| v != "0")) },
    // `host/place.rs::placed_fills`: each fill of constants decides alone
    // (copied on the card at its place, or filled at submission).
    Entry { name: "VICTORY_PLACED_FILLS", start: |v| u64::from(v.is_none_or(|v| v == "1")) },
    // `texaddr.rs::on`: each list's pass decides when it would record; the
    // marking runs unless the variable is `off` (`texaddr::armed`).
    Entry { name: "VICTORY_TEX_BY_ADDRESS", start: |v| u64::from(v == Some("1")) },
    // `memory.rs::zero_pages`: looked at once a frame, when the faults are
    // read (off: every entry on the page of zeros is emptied there).
    Entry { name: "VICTORY_MEMORY_ZERO", start: |v| u64::from(v == Some("1")) },
    // `host/prof.rs::timing`: each list recording decides at its first
    // stamp whether it is timed (the card profile, `VICTORY_PROFILE=1`).
    Entry { name: "VICTORY_PROFILE", start: |v| u64::from(v.is_some_and(|v| v.trim() == "1")) },
];

/// Per switch: 0 = not changed while running (its start value holds), else
/// the value + 1.
static NOW: [AtomicU64; LIVE.len()] = [const { AtomicU64::new(0) }; LIVE.len()];

/// The switch's value if it was changed while running.
pub(crate) fn value(s: Live) -> Option<u64> {
    NOW[s as usize].load(Relaxed).checked_sub(1)
}

/// Whether the switch is on, if it was changed while running.
pub(crate) fn on(s: Live) -> Option<bool> {
    value(s).map(|v| v != 0)
}

fn index(name: &str) -> Option<usize> {
    LIVE.iter().position(|e| e.name == name)
}

fn current(i: usize) -> u64 {
    NOW[i].load(Relaxed).checked_sub(1).unwrap_or_else(|| (LIVE[i].start)(std::env::var(LIVE[i].name).ok().as_deref()))
}

/// `NAME=value` with a known name and a number.
fn setting(text: &str) -> Result<(usize, u64), String> {
    let (name, value) = text.split_once('=').ok_or_else(|| format!("'{text}' is not NAME=value"))?;
    let (name, value) = (name.trim(), value.trim());
    let i = index(name).ok_or_else(|| format!("{name} is not a live switch (read at start only)"))?;
    let v = value.parse().map_err(|_| format!("{name}: '{value}' is not a number"))?;
    Ok((i, v))
}

/// `f<frame>:NAME=value;...` (the `f` may be left out), in frame order.
fn parse_at(text: &str) -> (Vec<(u64, usize, u64)>, Vec<String>) {
    let (mut at, mut bad) = (Vec::new(), Vec::new());
    for item in text.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        let parsed = item.split_once(':').ok_or_else(|| format!("'{item}' is not f<frame>:NAME=value")).and_then(|(f, s)| {
            let frame = f.trim().trim_start_matches('f').parse::<u64>().map_err(|_| format!("'{item}': bad frame"))?;
            setting(s).map(|(i, v)| (frame, i, v))
        });
        match parsed {
            Ok(x) => at.push(x),
            Err(e) => bad.push(e),
        }
    }
    at.sort_by_key(|x| x.0);
    (at, bad)
}

/// The file's settings; lines it cannot use go to `bad`.
fn parse_file(text: &str, bad: &mut Vec<String>) -> Vec<(usize, u64)> {
    let lines = text.lines().map(|l| l.split('#').next().unwrap_or("").trim()).filter(|l| !l.is_empty());
    lines.filter_map(|l| setting(l).map_err(|e| bad.push(e)).ok()).collect()
}

struct Plan {
    at: Vec<(u64, usize, u64)>,
    file: Option<std::path::PathBuf>,
}

fn plan() -> Option<&'static Plan> {
    static PLAN: OnceLock<Option<Plan>> = OnceLock::new();
    PLAN.get_or_init(|| {
        let at_text = std::env::var("VICTORY_LIVE_AT").ok().filter(|s| !s.trim().is_empty());
        let file = std::env::var_os("VICTORY_LIVE_FILE").filter(|s| !s.is_empty()).map(std::path::PathBuf::from);
        if at_text.is_none() && file.is_none() {
            return None;
        }
        let (at, bad) = at_text.as_deref().map(parse_at).unwrap_or_default();
        for e in bad {
            tracing::warn!("live: VICTORY_LIVE_AT: {e}: left out");
        }
        let start: Vec<String> = (0..LIVE.len()).map(|i| format!("{}={}", LIVE[i].name, current(i))).collect();
        tracing::info!(
            "live: start {} (VICTORY_LIVE_AT {} changes, VICTORY_LIVE_FILE {})",
            start.join(" "),
            at.len(),
            file.as_ref().map_or("none".into(), |f| f.display().to_string())
        );
        Some(Plan { at, file })
    })
    .as_ref()
}

struct State {
    next: usize,
    read: Option<Instant>,
    /// The file's value per switch at its last reading.
    seen: [Option<u64>; LIVE.len()],
    /// The file's last unusable lines (logged when they change).
    bad: Vec<String>,
}

static STATE: Mutex<State> = Mutex::new(State { next: 0, read: None, seen: [None; LIVE.len()], bad: Vec::new() });

fn set(frame: u64, i: usize, new: u64, source: &str) {
    let old = current(i);
    if old != new {
        NOW[i].store(new + 1, Relaxed);
        tracing::info!("live: frame={frame} {} {old}->{new} ({source})", LIVE[i].name);
    }
}

/// The title presented frame `frame`: the changes due are made.
pub(crate) fn presented(frame: u64) {
    let Some(plan) = plan() else {
        return;
    };
    let mut st = STATE.lock().unwrap_or_else(|e| e.into_inner());
    while let Some(&(_, i, v)) = plan.at.get(st.next).filter(|x| x.0 <= frame) {
        set(frame, i, v, "VICTORY_LIVE_AT");
        st.next += 1;
    }
    let Some(path) = &plan.file else {
        return;
    };
    let now = Instant::now();
    if st.read.is_some_and(|t| now - t < Duration::from_secs(1)) {
        return;
    }
    st.read = Some(now);
    // (A missing file is no change: the player may make it later.)
    let Ok(text) = std::fs::read_to_string(path) else {
        return;
    };
    let mut bad = Vec::new();
    for (i, v) in parse_file(&text, &mut bad) {
        if st.seen[i] != Some(v) {
            st.seen[i] = Some(v);
            set(frame, i, v, "VICTORY_LIVE_FILE");
        }
    }
    if bad != st.bad {
        for e in &bad {
            tracing::warn!("live: VICTORY_LIVE_FILE: {e}: left out");
        }
        st.bad = bad;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_lists_are_read_in_frame_order_and_bad_items_named() {
        let (at, bad) = parse_at("f2600:VICTORY_PLACED_FILLS=1; f1900:VICTORY_PLACED_FILLS=0;2000:VICTORY_PLACED_ORDER=0");
        assert_eq!(at, vec![(1900, 1, 0), (2000, 0, 0), (2600, 1, 1)]);
        assert!(bad.is_empty());
        let (at, bad) = parse_at("f10:VICTORY_ARENAS_MB=0;fx:VICTORY_PLACED_FILLS=1;f5:VICTORY_PLACED_FILLS=on;f7");
        assert!(at.is_empty());
        assert_eq!(bad.len(), 4);
        assert!(bad[0].contains("not a live switch"));
    }

    #[test]
    fn file_lines_with_comments() {
        let mut bad = Vec::new();
        let got = parse_file("# A/B\nVICTORY_PLACED_FILLS = 0  # off\n\nVICTORY_LATE_WAIT=1\n", &mut bad);
        assert_eq!(got, vec![(1, 0)]);
        assert_eq!(bad.len(), 1);
    }

    #[test]
    fn start_rules_follow_each_switch() {
        assert_eq!((LIVE[0].start)(Some("2")), 1);
        assert_eq!((LIVE[0].start)(Some("0")), 0);
        assert_eq!((LIVE[0].start)(None), 1);
        assert_eq!((LIVE[1].start)(Some("2")), 0);
        assert_eq!((LIVE[1].start)(Some("1")), 1);
        assert_eq!((LIVE[1].start)(None), 1);
        assert_eq!((LIVE[2].start)(Some("1")), 1);
        assert_eq!((LIVE[2].start)(Some("0")), 0);
        assert_eq!(value(Live::PlacedFills), None);
    }
}
