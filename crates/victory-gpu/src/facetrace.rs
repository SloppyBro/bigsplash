//! Face trace (`VICTORY_FACE_TRACE=1`; faces lane, 2026-11-30). Off: nothing
//! is looked at.
//!
//! Faces show another texture's bytes in some runs (tints of one channel,
//! noise, an atlas of other textures), shading intact. A face's material
//! samples the atlas the title bakes ped decorations into: a bake draws a
//! corner of a target and the title copies it into a block-compressed atlas
//! (`crate::list` copy paths). The host copy of that atlas holds the card's
//! writes only; its title memory holds whatever lay there (another texture's
//! bytes). These lines tell:
//! - `ftrace card write`: copies and resolves into title textures, when
//!   recorded and when submitted (the first few per texture, then powers of 2);
//! - `ftrace UPLOAD OVER CARD WRITE`: an upload of title memory into a texture
//!   the card wrote, submitted after that write (in the list, in its prelude,
//!   or on the copy queue of uploads ahead): it lands over the card's texels;
//! - `ftrace face draw`: for draws that sample such a texture through a table
//!   (the faces), every table slot the shaders read -> the texture it views
//!   (title object, size, levels, format, title address; whether the host
//!   slot was made from the title's record at bind time), on first sight and
//!   whenever it changes for that pipeline, table place and atlas; WARN when
//!   a slot shows a texture of another size or format than it first did;
//! - `ftrace bake draw`: the title's decoration bakes (targets, list, frame).

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use crate::host::HostList;
use crate::object::This;

/// Whether it is on (`VICTORY_FACE_TRACE=1`).
pub(crate) fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("VICTORY_FACE_TRACE").is_some_and(|v| v == "1");
        if on {
            tracing::info!("ftrace: face trace on (VICTORY_FACE_TRACE=1)");
        }
        on
    })
}

/// Since the start: card writes submitted, uploads over them (in a list, in a
/// prelude, ahead), card writes submitted with an upload ahead on its way,
/// face slots that changed size or format, face draws logged.
static COUNTS: [AtomicU64; 7] = [const { AtomicU64::new(0) }; 7];

/// A title texture in short: object, size, levels, format, flags, title address.
pub(crate) fn brief(r: usize) -> String {
    match crate::resource::texture_brief(r as This) {
        Some((w, h, levels, format, flags, at)) => {
            format!("{r:#x} {w}x{h} l{levels} f{format} fl{flags:#x} at {at:#x}")
        }
        None => format!("{r:#x} (not a texture)"),
    }
}

/// What is known of the card's writes into one title texture.
#[derive(Default, Clone, Copy)]
struct Card {
    recorded: u64,
    submitted: u64,
    first_frame: u64,
    last_frame: u64,
    /// Uploads of title memory found submitted after a card write.
    over: u64,
    /// Its host copy's serial, for uploads ahead (which name only that).
    serial: u64,
}

static CARD: Mutex<Option<HashMap<usize, Card>>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut HashMap<usize, Card>) -> R) -> R {
    f(CARD.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Default::default))
}

fn often(n: u64) -> bool {
    n <= 3 || n.is_power_of_two()
}

/// A copy or resolve that `list` records writes title texture `dst` (`how`).
pub(crate) fn card_write(list: &HostList, dst: This, how: &'static str) {
    if !on() {
        return;
    }
    let r = dst as usize;
    let frame = crate::frame::current();
    let serial = crate::resource::made_copy(dst).map_or(0, |c| c.serial);
    let n = with(|m| {
        let c = m.entry(r).or_default();
        c.recorded += 1;
        c.serial = serial;
        c.recorded
    });
    let ahead = crate::texture::ahead::pending(dst);
    if often(n) || ahead {
        tracing::info!(
            "ftrace card write recorded: {how} into {}, recording {n}, frame {frame}, list {:#x}/{}, upload ahead on its way {ahead}",
            brief(r),
            std::ptr::from_ref(list) as usize,
            list.epoch()
        );
    }
    list.defer_host(move || {
        let frame = crate::frame::current();
        let n = with(|m| {
            let c = m.entry(r).or_default();
            c.submitted += 1;
            if c.first_frame == 0 {
                c.first_frame = frame;
            }
            c.last_frame = frame;
            c.submitted
        });
        COUNTS[0].fetch_add(1, Relaxed);
        let ahead = crate::texture::ahead::pending(r as This);
        if ahead {
            COUNTS[4].fetch_add(1, Relaxed);
            tracing::warn!(
                "ftrace card write submitted while an upload ahead into the same texture is on its way (it may land after): {how} into {}, frame {frame}",
                brief(r)
            );
        } else if often(n) {
            tracing::info!("ftrace card write submitted: {how} into {}, submission {n}, frame {frame}", brief(r));
        }
    });
}

/// `list` recorded an upload of title memory into `resource` (`how`: in the
/// list, or in its prelude if the submission's check finds it written).
pub(crate) fn upload(list: &HostList, resource: This, how: &'static str) {
    if !on() {
        return;
    }
    let r = resource as usize;
    let recorded = crate::frame::current();
    let late = how != "in the list";
    list.defer_host(move || {
        let Some(c) = with(|m| {
            m.get_mut(&r).filter(|c| c.submitted > 0).map(|c| {
                c.over += 1;
                *c
            })
        }) else {
            return;
        };
        COUNTS[if late { 2 } else { 1 }].fetch_add(1, Relaxed);
        tracing::warn!(
            "ftrace UPLOAD OVER CARD WRITE: an upload of title memory ({how}) into {}, recorded at frame {recorded}, is submitted at frame {} after {} card writes into it (frames {}-{}); {} such uploads into it so far",
            brief(r),
            crate::frame::current(),
            c.submitted,
            c.first_frame,
            c.last_frame,
            c.over
        );
    });
}

/// An upload ahead into the host copy `serial` has run (`crate::texture::ahead`).
pub(crate) fn ahead_done(serial: u64) {
    if !on() || serial == 0 {
        return;
    }
    let hit = with(|m| {
        m.iter_mut().find(|(_, c)| c.serial == serial && c.submitted > 0).map(|(r, c)| {
            c.over += 1;
            (*r, *c)
        })
    });
    if let Some((r, c)) = hit {
        COUNTS[3].fetch_add(1, Relaxed);
        tracing::warn!(
            "ftrace UPLOAD OVER CARD WRITE: an upload ahead (copy queue) of title memory into {} ran at frame {} after {} submitted card writes into it (frames {}-{})",
            brief(r),
            crate::frame::current(),
            c.submitted,
            c.first_frame,
            c.last_frame
        );
    }
}

/// Whether the card wrote `r` by a copy or resolve, and how many uploads over
/// that were seen.
pub(crate) fn card_written(r: usize) -> Option<u64> {
    with(|m| m.get(&r).map(|c| c.over))
}

/// The title released `r` (`crate::texture::forget`): an object made later
/// at its address is another texture.
pub(crate) fn forget(r: usize) {
    if on() {
        with(|m| m.remove(&r));
    }
}

/// What each heap slot the texture pass made last showed, for slots that
/// showed a texture the card wrote.
static PICKED: Mutex<Option<HashMap<u32, usize>>> = Mutex::new(None);

/// The pass over textures picked by index (`crate::draw`) handles view-heap
/// slot `index`, which views title texture `r`: a line when a slot comes to
/// show a texture the card wrote, or leaves one for another texture.
pub(crate) fn picked_slot(index: u32, r: usize) {
    let card = with(|m| m.get(&r).copied());
    let mut picked = PICKED.lock().unwrap_or_else(|e| e.into_inner());
    let picked = picked.get_or_insert_with(Default::default);
    let was = picked.get(&index).copied();
    if was == Some(r) {
        return;
    }
    match card {
        Some(c) => {
            picked.insert(index, r);
            tracing::info!(
                "ftrace picked slot {index} -> {} (card writes submitted {}, uploads over them {}), frame {}; it showed {}",
                brief(r),
                c.submitted,
                c.over,
                crate::frame::current(),
                was.map_or("nothing of the card's".to_owned(), brief)
            );
        }
        None => {
            if let Some(was) = was {
                picked.remove(&index);
                tracing::info!(
                    "ftrace picked slot {index} -> {}, frame {}: it showed {} (a texture the card wrote)",
                    brief(r),
                    crate::frame::current(),
                    brief(was)
                );
            }
        }
    }
}

/// One table slot a face draw reads: root parameter, dword in the table, title
/// slot index, the texture it views (object or 0 for a placed view), size and
/// format, title address, and whether the host slot was made from the title's
/// record at bind time.
pub(crate) struct Row {
    pub(crate) slot: u8,
    pub(crate) dword: u32,
    pub(crate) index: u32,
    pub(crate) texture: usize,
    pub(crate) size: (u64, u32),
    pub(crate) format: u32,
    pub(crate) address: u64,
    pub(crate) made: bool,
}

/// What a face slot first showed and last showed, by (pipeline, atlas, root
/// parameter, dword).
type Seen = HashMap<(String, usize, u8, u32), ((u64, u32, u32), (usize, u64))>;
static SEEN: Mutex<Option<Seen>> = Mutex::new(None);
/// Face draw lines at most (then only the WARN ones).
const LINES: u64 = 20_000;

/// A draw of pipeline `name` that samples `atlas` (a texture the card wrote)
/// reads `rows`.
pub(crate) fn face_draw(list: &HostList, name: &str, atlas: usize, rows: &[Row]) {
    let frame = crate::frame::current();
    let mut changed = Vec::new();
    let mut odd = Vec::new();
    {
        let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
        let seen = seen.get_or_insert_with(Default::default);
        for (i, row) in rows.iter().enumerate() {
            let now = (row.size.0, row.size.1, row.format);
            let shows = (row.texture, row.address);
            match seen.get_mut(&(name.to_owned(), atlas, row.slot, row.dword)) {
                Some((first, last)) => {
                    if *last != shows {
                        *last = shows;
                        changed.push(i);
                        if *first != now {
                            odd.push((i, *first));
                        }
                    }
                }
                None => {
                    seen.insert((name.to_owned(), atlas, row.slot, row.dword), (now, shows));
                    changed.push(i);
                }
            }
        }
    }
    if changed.is_empty() {
        return;
    }
    let over = card_written(atlas).unwrap_or(0);
    let text = |i: usize| {
        let r = &rows[i];
        format!(
            "[{}/{} idx {} {:#x} {}x{} f{} at {:#x} made {}]",
            r.slot, r.dword, r.index, r.texture, r.size.0, r.size.1, r.format, r.address, r.made
        )
    };
    for (i, first) in &odd {
        COUNTS[5].fetch_add(1, Relaxed);
        tracing::warn!(
            "ftrace FACE SLOT CHANGED KIND: frame {frame} pipeline {name} atlas {} (uploads over it {over}): {} first showed {}x{} f{}",
            brief(atlas),
            text(*i),
            first.0,
            first.1,
            first.2
        );
    }
    if COUNTS[6].fetch_add(1, Relaxed) < LINES {
        let all: Vec<String> = (0..rows.len()).map(|i| (if changed.contains(&i) { "*" } else { "" }).to_owned() + &text(i)).collect();
        tracing::info!(
            "ftrace face draw: frame {frame} pipeline {name} list {:#x} atlas {} (uploads over it {over}): {}",
            std::ptr::from_ref(list) as usize,
            brief(atlas),
            all.join(" ")
        );
    }
}

/// A draw of the title's decoration bake, of pipeline `name`, into `targets`.
pub(crate) fn bake_draw(list: &HostList, name: &str, targets: &[usize]) {
    static N: AtomicU64 = AtomicU64::new(0);
    let n = N.fetch_add(1, Relaxed) + 1;
    if n <= 400 || n.is_power_of_two() {
        let targets: Vec<String> = targets.iter().filter(|&&t| t != 0).map(|&t| brief(t)).collect();
        tracing::info!(
            "ftrace bake draw {n}: frame {} pipeline {name} list {:#x}/{} targets {}",
            crate::frame::current(),
            std::ptr::from_ref(list) as usize,
            list.epoch(),
            targets.join(", ")
        );
    }
}

/// The counts, every 600 frames from the presenting thread (`crate::queue`).
pub(crate) fn line() {
    if !on() {
        return;
    }
    let c = COUNTS.each_ref().map(|c| c.load(Relaxed));
    tracing::info!(
        "ftrace counts at frame {}: card writes submitted {}, uploads over them: in lists {}, in preludes {}, ahead {}; card writes with an upload ahead on its way {}; face slots of another kind {}; face draw lines {}",
        crate::frame::current(),
        c[0],
        c[1],
        c[2],
        c[3],
        c[4],
        c[5],
        c[6]
    );
}
