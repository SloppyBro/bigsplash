//! Diagnostic (`VICTORY_FILL_CHECK=1`; off: nothing is looked at): host
//! copies of textures the title fills that a slot shows while no fill was
//! submitted into them. Faces lane 11-30 (play-rt10): with
//! `VICTORY_CARD_WRITES_KEPT` Jason's face turns black / green in the late
//! boat shot in half the runs (0 of 22 without); no upload lands over a card
//! write there. A host copy is made empty (a pool piece holds whatever lay
//! there); something must fill it before a shader reads it: an upload in a
//! list or in a list's prelude, an upload ahead, a copy of the card's, the
//! zeros or texels of `crate::texture`. Each slot made to show one
//! (`HostHeap::keep`) is looked at again a few frames later: one still not
//! filled then is shown with another texture's bytes, and is named with what
//! was asked for it (uploads noted for a prelude, those a prelude dropped,
//! whether it is a copy made again after the sweep let one go).
//! Every 600 frames: the counts since the start.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;
use windows::core::Interface;

/// Whether it is on (`VICTORY_FILL_CHECK=1`).
pub(crate) fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("VICTORY_FILL_CHECK").is_some_and(|v| v == "1");
        if on {
            tracing::info!("fill check on (VICTORY_FILL_CHECK=1)");
        }
        on
    })
}

/// A host copy of a texture the title fills.
struct Copy {
    serial: u64,
    /// Its size, format and levels.
    what: String,
    made: u64,
    /// Made again after the sweep let the texture's last one go.
    again: bool,
    /// How it was first filled (`None`: not yet).
    filled: Option<&'static str>,
    /// Uploads noted for a list's prelude, and those the prelude dropped.
    noted: u32,
    dropped: u32,
    /// The last reason a prelude dropped one.
    why: &'static str,
    reported: bool,
}

static COPIES: Mutex<Option<HashMap<usize, Copy>>> = Mutex::new(None);
/// Slots made to show a copy not filled yet: the copy, the frame, how.
static SUSPECTS: Mutex<Vec<(usize, u64, &'static str)>> = Mutex::new(Vec::new());
/// Since the start: copies made, of them made again; slots made over an
/// unfilled copy; such copies still unfilled frames later (the bug);
/// uploads noted for a prelude; dropped by it; prelude uploads into a copy
/// the texture no longer has.
static COUNTS: [AtomicU64; 7] = [const { AtomicU64::new(0) }; 7];
/// Frames a slot may show a copy before its fill must have been submitted.
const LATER: u64 = 4;

fn key(texture: &ID3D12Resource) -> usize {
    texture.as_raw() as usize
}

/// A host copy was made.
pub(crate) fn made(texture: &ID3D12Resource, serial: u64, again: bool) {
    COUNTS[0].fetch_add(1, Relaxed);
    COUNTS[1].fetch_add(u64::from(again), Relaxed);
    // SAFETY: a live texture.
    let d = unsafe { texture.GetDesc() };
    let copy = Copy {
        serial,
        what: format!("{}x{}x{} f{} l{}", d.Width, d.Height, d.DepthOrArraySize, d.Format.0, d.MipLevels),
        made: crate::frame::current(),
        again,
        filled: None,
        noted: 0,
        dropped: 0,
        why: "",
        reported: false,
    };
    COPIES.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(key(texture), copy);
}

/// Something that fills it was recorded (a list's upload or copy, a
/// prelude's upload, an upload ahead that ran).
pub(crate) fn filled(texture: &ID3D12Resource, how: &'static str) {
    if let Some(c) = COPIES.lock().unwrap_or_else(|e| e.into_inner()).as_mut().and_then(|m| m.get_mut(&key(texture))) {
        c.filled.get_or_insert(how);
    }
}

/// An upload into it was noted for a list's prelude.
pub(crate) fn noted(texture: &ID3D12Resource) {
    COUNTS[4].fetch_add(1, Relaxed);
    if let Some(c) = COPIES.lock().unwrap_or_else(|e| e.into_inner()).as_mut().and_then(|m| m.get_mut(&key(texture))) {
        c.noted += 1;
    }
}

/// A prelude dropped an upload noted for it.
pub(crate) fn dropped(texture: &ID3D12Resource, why: &'static str) {
    COUNTS[5].fetch_add(1, Relaxed);
    if let Some(c) = COPIES.lock().unwrap_or_else(|e| e.into_inner()).as_mut().and_then(|m| m.get_mut(&key(texture))) {
        c.dropped += 1;
        c.why = why;
    }
}

/// A prelude uploads into `copy` of title texture `resource`, which has
/// another host copy now (or none): the slots show that one.
pub(crate) fn into_other(resource: usize, copy: &crate::resource::HostTexture) {
    let now = crate::resource::made_copy(resource as crate::object::This).map(|c| c.serial);
    if now == Some(copy.serial) {
        return;
    }
    let n = COUNTS[6].fetch_add(1, Relaxed) + 1;
    if n <= 16 || n.is_power_of_two() || crate::frame::current() >= 5000 && n <= 400 {
        tracing::info!(
            resource = format_args!("{resource:#x}"),
            serial = copy.serial,
            now = ?now,
            frame = crate::frame::current(),
            since_the_start = n,
            "fill check: a prelude uploads into a host copy the texture no longer has"
        );
    }
}

/// A slot was made to show `texture` (`HostHeap::keep`).
pub(crate) fn shown(texture: &ID3D12Resource, how: &'static str) {
    let k = key(texture);
    let unfilled = COPIES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|m| m.get(&k))
        .is_some_and(|c| c.filled.is_none());
    if unfilled {
        COUNTS[2].fetch_add(1, Relaxed);
        SUSPECTS.lock().unwrap_or_else(|e| e.into_inner()).push((k, crate::frame::current(), how));
    }
}

/// At each submission: slots made over a copy that is still not filled
/// [`LATER`] frames on are named.
pub(crate) fn tick() {
    let frame = crate::frame::current();
    let due: Vec<(usize, u64, &'static str)> = {
        let mut s = SUSPECTS.lock().unwrap_or_else(|e| e.into_inner());
        if s.is_empty() || s[0].1 + LATER > frame {
            Vec::new()
        } else {
            let split = s.partition_point(|x| x.1 + LATER <= frame);
            s.drain(..split).collect()
        }
    };
    if !due.is_empty() {
        let mut copies = COPIES.lock().unwrap_or_else(|e| e.into_inner());
        for (k, at, how) in due {
            let Some(c) = copies.as_mut().and_then(|m| m.get_mut(&k)) else {
                continue;
            };
            if c.filled.is_some() || c.reported {
                continue;
            }
            c.reported = true;
            let n = COUNTS[3].fetch_add(1, Relaxed) + 1;
            if n <= 24 || n.is_power_of_two() || frame >= 5000 && n <= 600 {
                tracing::info!(
                    texture = c.what,
                    serial = c.serial,
                    made_at = c.made,
                    made_again = c.again,
                    shown_at = at,
                    shown_by = how,
                    noted_for_prelude = c.noted,
                    dropped_by_prelude = c.dropped,
                    dropped_why = c.why,
                    frame,
                    since_the_start = n,
                    "fill check: A SLOT SHOWS A HOST COPY NOTHING FILLED"
                );
            }
        }
    }
    static LAST: AtomicU64 = AtomicU64::new(0);
    let block = frame / 600;
    if block > LAST.load(Relaxed) && LAST.swap(block, Relaxed) < block {
        let [made, again, shown, unfilled, noted, dropped, other] = COUNTS.each_ref().map(|c| c.load(Relaxed));
        tracing::info!(
            made,
            made_again = again,
            shown_before_filled = shown,
            shown_never_filled = unfilled,
            prelude_noted = noted,
            prelude_dropped = dropped,
            prelude_into_other_copy = other,
            frame,
            "fill check: counts since the start (VICTORY_FILL_CHECK)"
        );
    }
}
