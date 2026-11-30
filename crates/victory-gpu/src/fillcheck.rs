//! Diagnostic (`VICTORY_FILL_CHECK=1`; off: nothing is looked at): host
//! copies of textures the title fills that are read before every
//! subresource of them was filled, and uploads into copies made again after
//! the sweep whose staging bytes are not what title memory holds. Faces lane
//! 11-30 (play-rt10): with `VICTORY_CARD_WRITES_KEPT` (every list upload in
//! the list's prelude) Jason's face turns black / green / brown in the late
//! boat shot in 7 of 16 runs (0 of 22 without), the colour another
//! texture's bytes; the onset follows a sweep that let 1.5-2.9k host copies
//! go. A host copy is made empty (a pool piece holds whatever lay there);
//! something must fill all of it before a shader reads it: an upload in a
//! list or in a list's prelude, an upload ahead, a copy of the card's, the
//! zeros or texels of `crate::texture`.
//! - Fills land in the order lists run: a list's uploads (prelude and list)
//!   count once its prelude is made at submission, list by list
//!   ([`prelude`], [`tick`]); a prelude recorded again for a list the
//!   submission names twice loses the first one's uploads (counted).
//! - Reads: the textures a list uses (its states) when its fills have been
//!   counted, and slots made to show a copy (`HostHeap::keep`), looked at
//!   again [`LATER`] frames on.
//! - Content: each upload into a copy made again is compared, at the
//!   submission, with title memory detiled now ("same" / "differs"; with
//!   whether title memory is still what the staging buffer was detiled
//!   from).
//! - The draw program that last asked for the texture is named.
//! Every 600 frames: the counts since the start.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use windows::Win32::Graphics::Direct3D12::{D3D12_RESOURCE_DIMENSION_TEXTURE3D, ID3D12Resource};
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

thread_local! {
    /// The program of the draw this thread records (its textures are asked
    /// for after this is set).
    static PROGRAM: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

/// A draw with program `name` is being recorded on this thread.
pub(crate) fn program(name: &str) {
    PROGRAM.with(|p| {
        let mut p = p.borrow_mut();
        if *p != name {
            p.clear();
            p.push_str(name);
        }
    });
}

/// A host copy of a texture the title fills.
struct Copy {
    serial: u64,
    /// Its size, format and levels.
    what: String,
    made: u64,
    /// Made again after the sweep let the texture's last one go.
    again: bool,
    /// Subresources written whole by a fill that landed.
    full: Vec<bool>,
    /// How it was first filled, if at all (also a copy of part of a
    /// subresource).
    filled: Option<&'static str>,
    /// Uploads noted for a list's prelude, and those the prelude dropped.
    noted: u32,
    dropped: u32,
    /// The last reason a prelude dropped one.
    why: &'static str,
    /// The program of the draw that last asked for it.
    program: String,
    /// Named already: as shown by a slot unfilled, as read by a list before
    /// a full fill.
    reported: bool,
    read_reported: bool,
    /// Uploads into it whose bytes were compared with title memory.
    compared: u32,
}

impl Copy {
    fn whole(&self) -> usize {
        self.full.iter().filter(|&&f| f).count()
    }

    fn is_full(&self) -> bool {
        self.full.iter().all(|&f| f)
    }

    fn missing(&self) -> usize {
        self.full.iter().position(|&f| !f).unwrap_or(self.full.len())
    }
}

/// An upload of a staging buffer into a host copy.
pub(crate) type Upload = (Arc<crate::texture::Staging>, Arc<crate::resource::HostTexture>);

/// What a list's prelude counted at a submission, in the order lists run.
struct Pending {
    list: usize,
    prelude: Vec<Upload>,
    in_list: Vec<Upload>,
    reads: Vec<usize>,
}

static COPIES: Mutex<Option<HashMap<usize, Copy>>> = Mutex::new(None);
static PENDING: Mutex<Vec<Pending>> = Mutex::new(Vec::new());
/// Slots made to show a copy not filled whole yet: the copy, the frame, how.
static SUSPECTS: Mutex<Vec<(usize, u64, &'static str)>> = Mutex::new(Vec::new());

/// Since the start (indices below).
static COUNTS: [AtomicU64; 18] = [const { AtomicU64::new(0) }; 18];
const MADE: usize = 0;
const AGAIN: usize = 1;
const SHOWN_UNFILLED: usize = 2;
const SHOWN_NEVER: usize = 3;
const NOTED: usize = 4;
const DROPPED: usize = 5;
const OTHER: usize = 6;
const SHOWN_PART: usize = 7;
const READ_PART: usize = 8;
const READ_PART_AGAIN: usize = 9;
const READ_NONE: usize = 10;
const READ_NONE_AGAIN: usize = 11;
const SAME: usize = 12;
const DIFFERS: usize = 13;
const DIFFERS_UNCHANGED: usize = 14;
const NOT_COMPARED: usize = 15;
const TWICE: usize = 16;
const TWICE_LOST: usize = 17;

/// Frames a slot may show a copy before its fill must have been submitted.
const LATER: u64 = 4;
/// Uploads into one copy made again that are compared with title memory.
const COMPARED: u32 = 4;

fn key(texture: &ID3D12Resource) -> usize {
    texture.as_raw() as usize
}

fn copies() -> std::sync::MutexGuard<'static, Option<HashMap<usize, Copy>>> {
    COPIES.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether to log the `n`th line of a kind at `frame`.
fn say(n: u64, frame: u64) -> bool {
    n <= 24 || n.is_power_of_two() || frame >= 5000 && n <= 600
}

/// A host copy was made.
pub(crate) fn made(texture: &ID3D12Resource, serial: u64, again: bool) {
    COUNTS[MADE].fetch_add(1, Relaxed);
    COUNTS[AGAIN].fetch_add(u64::from(again), Relaxed);
    // SAFETY: a live texture.
    let d = unsafe { texture.GetDesc() };
    let subs = if d.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D {
        u32::from(d.MipLevels)
    } else {
        u32::from(d.MipLevels) * u32::from(d.DepthOrArraySize)
    };
    let copy = Copy {
        serial,
        what: format!("{}x{}x{} f{} l{}", d.Width, d.Height, d.DepthOrArraySize, d.Format.0, d.MipLevels),
        made: crate::frame::current(),
        again,
        full: vec![false; subs.max(1) as usize],
        filled: None,
        noted: 0,
        dropped: 0,
        why: "",
        program: String::new(),
        reported: false,
        read_reported: false,
        compared: 0,
    };
    copies().get_or_insert_with(HashMap::new).insert(key(texture), copy);
}

/// Subresources `first..first + count` of it were written whole by a fill
/// that landed (`count` `u32::MAX`: all of them).
pub(crate) fn filled_subs(texture: &ID3D12Resource, first: u32, count: u32, how: &'static str) {
    if let Some(c) = copies().as_mut().and_then(|m| m.get_mut(&key(texture))) {
        mark(c, first, count, how);
    }
}

fn mark(c: &mut Copy, first: u32, count: u32, how: &'static str) {
    c.filled.get_or_insert(how);
    let end = (first as usize).saturating_add(count as usize).min(c.full.len());
    for f in c.full.iter_mut().take(end).skip(first as usize) {
        *f = true;
    }
}

/// All of it was filled (zeros, the texels of the texture it aliases).
pub(crate) fn filled_all(texture: &ID3D12Resource, how: &'static str) {
    filled_subs(texture, 0, u32::MAX, how);
}

/// A copy or resolve of the card's into it landed: its host subresource and
/// whether that is written whole (`None`: all of it).
pub(crate) fn card_copy(texture: &ID3D12Resource, sub: Option<(u32, bool)>) {
    if let Some(c) = copies().as_mut().and_then(|m| m.get_mut(&key(texture))) {
        match sub {
            None => mark(c, 0, u32::MAX, "a copy of the card's"),
            Some((sub, true)) => mark(c, sub, 1, "a copy of the card's"),
            Some((_, false)) => {
                c.filled.get_or_insert("a copy of the card's (part of a subresource)");
            }
        }
    }
}

/// A draw asks for it (an upload in its list or prelude).
pub(crate) fn asked(texture: &ID3D12Resource) {
    if let Some(c) = copies().as_mut().and_then(|m| m.get_mut(&key(texture))) {
        PROGRAM.with(|p| c.program.clone_from(&p.borrow()));
    }
}

/// An upload into it was noted for a list's prelude.
pub(crate) fn noted(texture: &ID3D12Resource) {
    COUNTS[NOTED].fetch_add(1, Relaxed);
    if let Some(c) = copies().as_mut().and_then(|m| m.get_mut(&key(texture))) {
        c.noted += 1;
    }
}

/// A prelude dropped an upload noted for it.
pub(crate) fn dropped(texture: &ID3D12Resource, why: &'static str) {
    COUNTS[DROPPED].fetch_add(1, Relaxed);
    if let Some(c) = copies().as_mut().and_then(|m| m.get_mut(&key(texture))) {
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
    let n = COUNTS[OTHER].fetch_add(1, Relaxed) + 1;
    let frame = crate::frame::current();
    if say(n, frame) {
        tracing::info!(
            resource = format_args!("{resource:#x}"),
            serial = copy.serial,
            now = ?now,
            frame,
            since_the_start = n,
            "fill check: a prelude uploads into a host copy the texture no longer has"
        );
    }
}

/// A slot was made to show `texture` (`HostHeap::keep`).
pub(crate) fn shown(texture: &ID3D12Resource, how: &'static str) {
    let k = key(texture);
    let unfilled = {
        let mut copies = copies();
        let Some(c) = copies.as_mut().and_then(|m| m.get_mut(&k)) else {
            return;
        };
        PROGRAM.with(|p| {
            let p = p.borrow();
            if !p.is_empty() {
                c.program.clone_from(&p);
            }
        });
        !c.is_full()
    };
    if unfilled {
        COUNTS[SHOWN_UNFILLED].fetch_add(1, Relaxed);
        SUSPECTS.lock().unwrap_or_else(|e| e.into_inner()).push((k, crate::frame::current(), how));
    }
}

/// A list's prelude at a submission (`list` the host list; `recorded`:
/// its prelude list was recorded now, `false`: it had nothing to do):
/// the uploads in it and in the list, and the textures the list uses.
/// Counted at [`tick`], list by list in this order.
pub(crate) fn prelude(list: usize, recorded: bool, prelude: Vec<Upload>, in_list: Vec<Upload>, reads: Vec<usize>) {
    let mut pending = PENDING.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(first) = pending.iter_mut().find(|p| p.list == list) {
        // Named twice by the submission: the one prelude list is recorded
        // anew, and both places in the submission run what was recorded
        // last.
        let n = COUNTS[TWICE].fetch_add(1, Relaxed) + 1;
        let lost = if recorded { std::mem::take(&mut first.prelude) } else { Vec::new() };
        COUNTS[TWICE_LOST].fetch_add(lost.len() as u64, Relaxed);
        let frame = crate::frame::current();
        if say(n, frame) || !lost.is_empty() {
            let copies = copies();
            let named: Vec<String> = lost
                .iter()
                .take(8)
                .map(|(_, copy)| {
                    let c = copies.as_ref().and_then(|m| m.get(&key(&copy.texture)));
                    c.map_or_else(
                        || format!("serial {}", copy.serial),
                        |c| format!("{} serial {} again {} by {}", c.what, c.serial, c.again, c.program),
                    )
                })
                .collect();
            tracing::info!(
                list = format_args!("{list:#x}"),
                recorded_again = recorded,
                uploads_lost = lost.len(),
                lost = ?named,
                frame,
                since_the_start = n,
                "fill check: A SUBMISSION NAMES A LIST TWICE: its prelude is recorded again, the first one's uploads are lost"
            );
        }
    }
    pending.push(Pending { list, prelude, in_list, reads });
}

/// At each submission, once its preludes are made: the fills of its lists
/// counted and their reads looked at, in the order the lists run; slots
/// made over a copy that is still not filled whole [`LATER`] frames on
/// named.
pub(crate) fn tick() {
    let frame = crate::frame::current();
    let pending = std::mem::take(&mut *PENDING.lock().unwrap_or_else(|e| e.into_inner()));
    for p in pending {
        for (uploads, place) in [(&p.prelude, "an upload in a prelude"), (&p.in_list, "an upload in a list")] {
            for (staging, copy) in uploads {
                land(staging, copy, place, frame);
            }
        }
        let mut copies = copies();
        let Some(map) = copies.as_mut() else {
            continue;
        };
        for k in p.reads {
            let Some(c) = map.get_mut(&k) else {
                continue;
            };
            if c.is_full() || c.read_reported {
                continue;
            }
            c.read_reported = true;
            let none = c.filled.is_none();
            let (all, again) = if none { (READ_NONE, READ_NONE_AGAIN) } else { (READ_PART, READ_PART_AGAIN) };
            let n = COUNTS[all].fetch_add(1, Relaxed) + 1;
            COUNTS[again].fetch_add(u64::from(c.again), Relaxed);
            if say(n, frame) || c.again && frame >= 5000 {
                tracing::info!(
                    texture = c.what,
                    serial = c.serial,
                    made_at = c.made,
                    made_again = c.again,
                    whole = format_args!("{}/{}", c.whole(), c.full.len()),
                    first_missing = c.missing(),
                    first_fill = c.filled.unwrap_or("none"),
                    noted_for_prelude = c.noted,
                    dropped_by_prelude = c.dropped,
                    dropped_why = c.why,
                    program = c.program,
                    list = format_args!("{:#x}", p.list),
                    frame,
                    since_the_start = n,
                    "fill check: A LIST READS A HOST COPY BEFORE EVERY SUBRESOURCE OF IT WAS FILLED ({})",
                    if none { "nothing filled" } else { "part filled" }
                );
            }
        }
    }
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
        let mut copies = copies();
        for (k, at, how) in due {
            let Some(c) = copies.as_mut().and_then(|m| m.get_mut(&k)) else {
                continue;
            };
            if c.is_full() || c.reported {
                continue;
            }
            c.reported = true;
            let none = c.filled.is_none();
            let n = COUNTS[if none { SHOWN_NEVER } else { SHOWN_PART }].fetch_add(1, Relaxed) + 1;
            if say(n, frame) {
                tracing::info!(
                    texture = c.what,
                    serial = c.serial,
                    made_at = c.made,
                    made_again = c.again,
                    whole = format_args!("{}/{}", c.whole(), c.full.len()),
                    first_missing = c.missing(),
                    first_fill = c.filled.unwrap_or("none"),
                    shown_at = at,
                    shown_by = how,
                    noted_for_prelude = c.noted,
                    dropped_by_prelude = c.dropped,
                    dropped_why = c.why,
                    program = c.program,
                    frame,
                    since_the_start = n,
                    "fill check: A SLOT SHOWS A HOST COPY {} LATER",
                    if none { "NOTHING FILLED" } else { "NOT FILLED WHOLE" }
                );
            }
        }
    }
    static LAST: AtomicU64 = AtomicU64::new(0);
    let block = frame / 600;
    if block > LAST.load(Relaxed) && LAST.swap(block, Relaxed) < block {
        let c = COUNTS.each_ref().map(|c| c.load(Relaxed));
        tracing::info!(
            made = c[MADE],
            made_again = c[AGAIN],
            read_part_filled = c[READ_PART],
            read_part_filled_again = c[READ_PART_AGAIN],
            read_nothing_filled = c[READ_NONE],
            read_nothing_filled_again = c[READ_NONE_AGAIN],
            uploads_again_same = c[SAME],
            uploads_again_differ = c[DIFFERS],
            uploads_again_differ_title_unchanged = c[DIFFERS_UNCHANGED],
            uploads_again_not_compared = c[NOT_COMPARED],
            lists_named_twice = c[TWICE],
            prelude_uploads_lost = c[TWICE_LOST],
            shown_before_filled = c[SHOWN_UNFILLED],
            shown_never_filled = c[SHOWN_NEVER],
            shown_part_filled = c[SHOWN_PART],
            prelude_noted = c[NOTED],
            prelude_dropped = c[DROPPED],
            prelude_into_other_copy = c[OTHER],
            frame,
            "fill check: counts since the start (VICTORY_FILL_CHECK)"
        );
    }
}

/// An upload landed (its list's prelude was made): the subresources it
/// writes count; for a copy made again its bytes are compared with title
/// memory detiled now (its first [`COMPARED`] uploads).
fn land(staging: &crate::texture::Staging, copy: &crate::resource::HostTexture, place: &'static str, frame: u64) {
    let (first, count) = staging.subresources();
    let compare = {
        let mut copies = copies();
        let Some(c) = copies.as_mut().and_then(|m| m.get_mut(&key(&copy.texture))) else {
            return;
        };
        mark(c, first, count, place);
        let compare = c.again && c.compared < COMPARED;
        if compare {
            c.compared += 1;
        }
        compare.then(|| (c.what.clone(), c.serial, c.made, c.program.clone()))
    };
    let Some((what, serial, made, program)) = compare else {
        return;
    };
    let Some((same, unchanged)) = staging.compare_with_title() else {
        COUNTS[NOT_COMPARED].fetch_add(1, Relaxed);
        return;
    };
    if same {
        COUNTS[SAME].fetch_add(1, Relaxed);
        return;
    }
    let n = COUNTS[DIFFERS].fetch_add(1, Relaxed) + 1;
    COUNTS[DIFFERS_UNCHANGED].fetch_add(u64::from(unchanged == Some(true)), Relaxed);
    if say(n, frame) || unchanged == Some(true) && n <= 2000 {
        tracing::info!(
            texture = what,
            serial,
            made_at = made,
            subresources = format_args!("{first}+{count}"),
            place,
            title_as_detiled = ?unchanged,
            program,
            frame,
            since_the_start = n,
            "fill check: AN UPLOAD INTO A HOST COPY MADE AGAIN HOLDS OTHER BYTES THAN TITLE MEMORY"
        );
    }
}
