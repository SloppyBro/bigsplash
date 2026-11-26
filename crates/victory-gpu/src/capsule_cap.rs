//! TOOLING_PLAN P1, capture side: `VICTORY_CAPSULE=<dir>` writes a capsule
//! (tools/capture_replay's format) of the compute dispatches that reach
//! title memory by raw address, for `capsule` / `replayer` / `wave_interp`
//! to work on offline.
//!
//! What is captured (v1):
//! - `label` per frame, `pipeline` once per program (`console` = the
//!   title's shader container, which holds the console code; `dxil` = our
//!   translation; `wave` = 32 or 64);
//! - `copy` for every numbered title-memory copy when the capture starts and
//!   for each one numbered later: title bytes and the host copy's bytes
//!   (empty for copies in the card's memory), with the physical page of
//!   each 64 KiB piece where the runtime's view registry knows it;
//! - `dispatch` with its groups, root constants as `user_data`, and root
//!   views as `(slot, u64::MAX, title address)` (the copy id is left to the
//!   reader: the address names it through the copies);
//! - `merge` for every write of GPU results into title memory.
//!
//! - `cpu_write` for each refresh of a copy the capsule holds (the title's
//!   CPU writes between dispatches), and `launch` per pipeline (RSRC2).
//!
//! Not yet: `submit`/`fence`,
//! `after` readbacks, heap slots and textures.
//!
//! `VICTORY_CAPSULE_WHEN=builder` (default) starts at the structure
//! builder's first stage, `always` at once; `VICTORY_CAPSULE_FRAMES=<n>`
//! (default 2) frames, then the capsule is closed; also at
//! `VICTORY_CAPSULE_MAX_GB` (default 8) of blob files on disk (blobs are
//! deduplicated by content and zstd-compressed).

use std::collections::HashSet;
use std::sync::{Arc, Mutex, OnceLock};

use std::cell::RefCell;
use std::io::Write;

use capsule::{Event, Writer};

use crate::shadow::Shadow;

struct Capture {
    writer: Arc<Writer>,
    first_frame: u64,
    frames: u64,
    pipelines: HashSet<String>,
    copies: HashSet<u64>,
    /// View records written to views.jsonl: (index, generation).
    views: HashSet<(u32, u32)>,
    /// Title ranges written as copies (`title_range`): start -> (length, piece hashes).
    ranges: std::collections::HashMap<u64, (u64, Vec<String>)>,
    /// The last heap_slot written per (root slot, dword): written again when it changes.
    slots: std::collections::HashMap<(u8, u32), (String, Option<(u64, u64)>)>,
    last_frame: u64,
    closed: bool,
    /// Frames done (or a guard): no new dispatches; closed once the read-backs in flight
    /// have arrived (or 30 s passed): (frame, when, why).
    closing: Option<(u64, std::time::Instant, &'static str)>,
}

static CAPTURE: Mutex<Option<Capture>> = Mutex::new(None);

fn dir() -> Option<&'static str> {
    static DIR: OnceLock<Option<String>> = OnceLock::new();
    DIR.get_or_init(|| std::env::var("VICTORY_CAPSULE").ok().filter(|d| !d.is_empty())).as_deref()
}

/// Whether captures are asked for at all (cheap; checked before any work).
pub(crate) fn wanted() -> bool {
    dir().is_some()
}

/// Whether a capture is open now (opening it if it is due). Never in trace mode.
pub(crate) fn active() -> bool {
    wanted()
        && trace_ranges().is_none()
        && (with(|_| ()).is_some() || CAPTURE.lock().unwrap_or_else(|e| e.into_inner()).is_none() && starts_now())
}

thread_local! {
    /// Set while a captured dispatch opens the capture (`open_now`): only such a dispatch
    /// opens it. cap3e opened at frame 1450 from the frame tick, in three light frames
    /// (0.4 s) with none of its pipelines, and closed with no dispatch at all.
    static OPENING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A dispatch of a pipeline the capture wants is being recorded: the capture is open
/// (opened now if it is due). Its FRAMES count from here.
pub(crate) fn open_now() -> bool {
    OPENING.with(|o| o.set(true));
    let open = with(|_| ()).is_some();
    OPENING.with(|o| o.set(false));
    open
}

/// `VICTORY_CAPSULE_TRACE=<va>:<len>,...` (hex or decimal): trace mode. No capsule; from
/// the WHEN frame on, for FRAMES frames (default 400), each frame the ranges are read as
/// title memory has them and as our host copy has them (copies in host memory; empty when
/// none), into `<dir>/trace/<va>.title.bin` and `.gpu.bin` (one record of `len` bytes per
/// frame, in frame order) and one line per frame in `<dir>/trace.txt`: the frame, then per
/// range the first 32 bytes of each side in hex and whether the two differ. `<dir>/closed`
/// marks the end (VG6_UNTIL=capture).
fn trace_ranges() -> Option<&'static [(u64, u64)]> {
    static RANGES: OnceLock<Option<Vec<(u64, u64)>>> = OnceLock::new();
    RANGES
        .get_or_init(|| {
            let parse = |t: &str| match t.trim().strip_prefix("0x") {
                Some(h) => u64::from_str_radix(h, 16).ok(),
                None => t.trim().parse().ok(),
            };
            let v: Vec<(u64, u64)> = std::env::var("VICTORY_CAPSULE_TRACE")
                .ok()?
                .split(',')
                .filter_map(|r| {
                    let (a, l) = r.split_once(':')?;
                    Some((parse(a)?, parse(l)?))
                })
                .collect();
            (!v.is_empty()).then_some(v)
        })
        .as_deref()
}

fn trace_tick() {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    static FIRST: AtomicU64 = AtomicU64::new(u64::MAX);
    static LAST: AtomicU64 = AtomicU64::new(u64::MAX);
    let (Some(ranges), Some(dir)) = (trace_ranges(), dir()) else {
        return;
    };
    let frame = crate::frame::current();
    if frame == LAST.swap(frame, Relaxed) || !starts_now() {
        return;
    }
    let frames = std::env::var("VICTORY_CAPSULE_FRAMES").ok().and_then(|v| v.parse().ok()).unwrap_or(400u64);
    let first = match FIRST.load(Relaxed) {
        u64::MAX => {
            FIRST.store(frame, Relaxed);
            tracing::info!(frame, frames, "VICTORY_CAPSULE_TRACE: trace starts");
            frame
        }
        f => f,
    };
    let dir = std::path::Path::new(dir);
    if frame >= first + frames {
        if !dir.join("closed").exists() {
            let _ = std::fs::write(dir.join("closed"), format!("frame {frame} trace done\n"));
            tracing::info!(frame, "VICTORY_CAPSULE_TRACE: trace done");
        }
        return;
    }
    let _ = std::fs::create_dir_all(dir.join("trace"));
    let hex = |b: &[u8]| b.iter().take(32).map(|x| format!("{x:02x}")).collect::<String>();
    let mut line = format!("frame {frame}");
    for &(va, len) in ranges {
        let mut title = vec![0u8; len as usize];
        let ok = crate::host::read_into(va as *const u8, &mut title);
        let gpu: Vec<u8> = crate::shadow::find(va, len.max(1))
            .and_then(|s| s.host_bytes(va as usize, len as usize).map(<[u8]>::to_vec))
            .unwrap_or_default();
        for (side, bytes) in [("title", &title), ("gpu", &gpu)] {
            let mut rec = bytes.clone();
            rec.resize(len as usize, 0);
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("trace").join(format!("{va:x}.{side}.bin"))) {
                let _ = f.write_all(&rec);
            }
        }
        let differ = !gpu.is_empty() && gpu != title;
        line.push_str(&format!(
            " | {va:#x} title={}{} gpu={}{}",
            if ok { hex(&title) } else { "unreadable".into() },
            if len > 32 { ".." } else { "" },
            if gpu.is_empty() { "none".into() } else { hex(&gpu) },
            if differ { " DIFFER" } else { "" }
        ));
    }
    line.push('\n');
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("trace.txt")) {
        let _ = f.write_all(line.as_bytes());
    }
}

fn starts_now() -> bool {
    // `VICTORY_CAPSULE_WHEN`, read once: builder (default), always, frame:<n>, or file:<path>
    // (once that file exists, looked for once a frame: e.g. the `take` file look's
    // shot_trigger.py drops when it recognises a scene, VG6_SHOT_SCENE=cell).
    enum When {
        Builder,
        Frame(u64),
        File(std::path::PathBuf),
    }
    static WHEN: OnceLock<When> = OnceLock::new();
    let when = WHEN.get_or_init(|| match std::env::var("VICTORY_CAPSULE_WHEN").as_deref() {
        Ok("always") => When::Frame(0),
        Ok(w) if w.starts_with("frame:") => When::Frame(w[6..].parse().unwrap_or(u64::MAX)),
        Ok(w) if w.starts_with("file:") => When::File(w[5..].into()),
        _ => When::Builder,
    });
    match when {
        When::Frame(f) => crate::frame::current() >= *f,
        When::Builder => crate::pipeline::builder_started(),
        When::File(path) => {
            use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
            // From the frame after the one the file was found in: a capture opened mid-frame
            // missed that frame's earlier passes (cgcap1: the probe chain and FinalGather).
            static SEEN: AtomicU64 = AtomicU64::new(u64::MAX);
            static LOOKED: AtomicU64 = AtomicU64::new(u64::MAX);
            let frame = crate::frame::current();
            if SEEN.load(Relaxed) == u64::MAX && LOOKED.swap(frame, Relaxed) != frame && path.exists() {
                SEEN.store(frame, Relaxed);
                tracing::info!(frame, path = %path.display(), "VICTORY_CAPSULE: trigger file found, capturing from the next frame");
            }
            let seen = SEEN.load(Relaxed);
            seen != u64::MAX && frame > seen
        }
    }
}

/// Runs `f` with the open capture, opening it if it is due; None if no
/// capture is (or is still) open.
fn with<R>(f: impl FnOnce(&mut Capture) -> R) -> Option<R> {
    let dir = dir()?;
    let mut guard = CAPTURE.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        if !OPENING.with(std::cell::Cell::get) || !starts_now() {
            return None;
        }
        let writer = match Writer::create(dir) {
            Ok(w) => w,
            Err(e) => {
                tracing::warn!(dir, error = %e, "VICTORY_CAPSULE: cannot create the capsule");
                return None;
            }
        };
        let frames = std::env::var("VICTORY_CAPSULE_FRAMES").ok().and_then(|v| v.parse().ok()).unwrap_or(2);
        let frame = crate::frame::current();
        tracing::info!(dir, frame, frames, "VICTORY_CAPSULE: capture starts");
        // The capsule's slow frames are hidden from the title's clock (crate::title_clock).
        crate::title_clock::begin("capsule");
        // With the frame recorder on (the bridge): arm it now, by its trigger file, so the frame it
        // records falls inside the capsule's frames (it records a few frames' lists first; give
        // the capsule VICTORY_CAPSULE_FRAMES of 6 or more).
        if let Some(folder) = std::env::var_os("VICTORY_RECORD")
            && crate::replay::record::on()
        {
            let _ = std::fs::write(std::path::Path::new(&folder).join("go"), b"capsule
");
            tracing::info!(frame, "VICTORY_CAPSULE: frame recorder armed (go)");
        }
        *guard = Some(Capture {
            writer: Arc::new(writer),
            first_frame: frame,
            frames,
            pipelines: HashSet::new(),
            copies: HashSet::new(),
            views: HashSet::new(),
            ranges: std::collections::HashMap::new(),
            slots: std::collections::HashMap::new(),
            last_frame: u64::MAX,
            closed: false,
            closing: None,
        });
        if let Some(c) = guard.as_ref() {
            let _ = c.writer.emit(Event::List { id: 0, queue: 0 });
        }
    }
    let c = guard.as_mut()?;
    if c.closed {
        return None;
    }
    let frame = crate::frame::current();
    // `VICTORY_CAPSULE_MAX_GB` (default 8): blob bytes on disk, after
    // dedup and compression; reaching it closes the capsule like its end.
    static MAX: OnceLock<u64> = OnceLock::new();
    let max = *MAX.get_or_init(|| {
        std::env::var("VICTORY_CAPSULE_MAX_GB").ok().and_then(|v| v.parse::<u64>().ok()).unwrap_or(8) << 30
    });
    let low_memory = GUARD.load(std::sync::atomic::Ordering::Relaxed);
    let full = c.writer.stored_bytes() >= max || low_memory;
    if c.closing.is_none() && (full || frame >= c.first_frame + c.frames) {
        if low_memory {
            let _ = c.writer.emit(Event::Label { text: format!("closed: memory guard (free memory under VICTORY_CAPSULE_FREE_GB) at frame {frame}") });
            tracing::warn!(frame, "VICTORY_CAPSULE: memory guard, capsule closed early");
        }
        if full && !low_memory {
            let _ = c.writer.emit(Event::Label { text: format!("size cap {} GiB reached at frame {frame}", max >> 30) });
            tracing::warn!(frame, "VICTORY_CAPSULE: size cap reached, capsule closed early");
        }
        let why = if low_memory { "memory guard" } else if full { "size cap" } else { "frames done" };
        c.closing = Some((frame, std::time::Instant::now(), why));
    }
    if let Some((at, since, why)) = c.closing {
        // The last frames' read-backs arrive when their lists have run (and are written on
        // the writer thread): closing waits for them, 30 s at most.
        if IN_FLIGHT.load(std::sync::atomic::Ordering::Relaxed) > 0 && since.elapsed() < std::time::Duration::from_secs(30) {
            return None;
        }
        // The bridge: the frame recorder armed with the capsule writes its frame first (the run's
        // watcher ends the game at the closed marker), 5 minutes at most.
        if std::env::var_os("VICTORY_RECORD").is_some()
            && crate::replay::record::on()
            && crate::replay::record::finished().is_none()
            && since.elapsed() < std::time::Duration::from_secs(300)
        {
            return None;
        }
        let frame = at;
        c.closed = true;
        // Read-backs still in flight now are lost (counted as dropped, with those that arrive later).
        let late = IN_FLIGHT.load(std::sync::atomic::Ordering::Relaxed);
        let skipped = SKIPPED.load(std::sync::atomic::Ordering::Relaxed);
        if skipped > 0 {
            let _ = c.writer.emit(Event::Label {
                text: format!("read-backs skipped: {skipped} (VICTORY_CAPSULE_AFTER_MB in flight or memory guard): NOT VALID FOR VERDICTS"),
            });
            tracing::warn!(skipped, "VICTORY_CAPSULE: read-backs skipped over the in-flight cap");
        }
        match c.writer.close() {
            Ok(_) => tracing::info!(frame, "VICTORY_CAPSULE: capture closed"),
            Err(e) => tracing::warn!(error = %e, "VICTORY_CAPSULE: closing failed"),
        }
        crate::title_clock::end("capsule");
        // The done marker run watchers end the game on (harness capture_watch.py); vg6_try fails
        // the capture (CAPTURE PARTIAL) on skipped or late read-backs.
        let _ = std::fs::write(
            c.writer.dir().join("closed"),
            format!("frame {frame} {why} skipped={skipped} late_bytes={late}\n"),
        );
        if late > 0 {
            tracing::warn!(late, "VICTORY_CAPSULE: closed with read-backs still in flight (dropped)");
        }
        return None;
    }
    if frame != c.last_frame {
        c.last_frame = frame;
        let _ = c.writer.emit(Event::Label { text: format!("frame {frame}") });
        // (A run ended by a watcher keeps every frame but the last.)
        let _ = c.writer.flush();
    }
    Some(f(c))
}

fn chunks(c: &Capture, bytes: &[u8]) -> Vec<String> {
    c.writer.put_chunks(bytes).unwrap_or_default()
}

/// Copies numbered for title memory by address (`crate::memory`): each is
/// written once, with title and host bytes, when the capture sees it.
pub(crate) fn copies(numbered: &[Arc<Shadow>]) -> bool {
    if !wanted() {
        return false;
    }
    with(|c| {
        let before = c.copies.len();
        for s in numbered {
            let key = s.id();
            if !c.copies.insert(key) {
                continue;
            }
            let (start, len) = s.span();
            // Piece by piece: a page that cannot be read (guarded,
            // unmapped) is "-" alone, not the whole copy (cap1: 605 of 886
            // copies had no title bytes from one failed read).
            let mut title = Vec::new();
            let mut piece = vec![0u8; 64 << 10];
            let mut at = start;
            while at < start + len {
                let n = ((start + len - at) as usize).min(64 << 10);
                title.push(if crate::host::read_into(at as *const u8, &mut piece[..n]) {
                    c.writer.put_chunks(&piece[..n]).ok().and_then(|v| v.into_iter().next()).unwrap_or_default()
                } else {
                    "-".to_owned()
                });
                at += n as u64;
            }
            let gpu = s.host_bytes(start as usize, len as usize).map(|b| chunks(c, b)).unwrap_or_default();
            let mut phys = Vec::new();
            let mut at = start;
            while at < start + len {
                match crate::inplace::physical_of(at as usize) {
                    Some(((section, offset), _)) => phys.push((section as u32, offset)),
                    None => phys.push((u32::MAX, 0)),
                }
                at += 64 << 10;
            }
            let _ = c.writer.emit(Event::Copy { id: key, va: start, len, phys, title, gpu });
        }
        c.copies.len() > before
    })
    .unwrap_or(false)
}

/// Our view records in a descriptor table the dispatch reads (`[VIEW_TAG, index,
/// generation]` at each 32-byte entry): `views.jsonl` beside the capsule, one line per
/// distinct (index, generation): `{"frame","table","entry","index","generation","kind",
/// "buffer_va","bytes","stride","elements","dxgi_format","raw"}` (where it was first seen), so
/// readers of the title tables (wave_interp) can make console buffer descriptors of them.
pub(crate) fn table_views(table: u64, entries: u64) {
    if !wanted() {
        return;
    }
    let mut lines = String::new();
    // Constant buffers these tables view: their bytes as title-range copies (lab: the
    // console's s_buffer_load of them found no copy).
    let mut constants: Vec<(u64, u64)> = Vec::new();
    with(|c| {
        for k in 0..entries {
            let at = table + k * 32;
            let Some((index, generation)) = crate::descriptor::record_words(at) else {
                continue;
            };
            if !c.views.insert((index, generation)) {
                continue;
            }
            // (A texture view's resource: textures.jsonl lines carry the same "resource", and
            // the texture events of a dispatch name its descriptors: lab's texture join.)
            let mut resource = 0usize;
            let (kind, info) = match crate::descriptor::view(at) {
                Some(v) => {
                    let i = crate::descriptor::host::view_info(&v);
                    if i.kind == "texture"
                        && let Some((r, _)) = texture_of(&v)
                    {
                        resource = r as usize;
                    }
                    (i.kind, Some(i))
                }
                None => ("null", None),
            };
            let (va, bytes, stride, elements, format, raw) =
                info.map_or((0, 0, 0, 0, 0, false), |i| (i.va, i.bytes, i.stride, i.elements, i.format, i.raw));
            if kind == "cbv" && va != 0 && bytes != 0 {
                constants.push((va, bytes.min(64 << 10)));
            }
            let frame = crate::frame::current();
            lines.push_str(&format!(
                r#"{{"frame":{frame},"table":{table},"entry":{k},"index":{index},"generation":{generation},"kind":"{kind}","buffer_va":{va},"bytes":{bytes},"stride":{stride},"elements":{elements},"dxgi_format":{format},"raw":{raw},"resource":{resource}}}"#
            ));
            lines.push('\n');
        }
        if !lines.is_empty()
            && let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(c.writer.dir().join("views.jsonl"))
        {
            let _ = f.write_all(lines.as_bytes());
        }
    });
    for (va, bytes) in constants {
        title_range(va, bytes);
    }
}

/// Copy ids of title ranges with no host copy (`title_range`): bit 59 and the start.
pub(crate) const TITLE_RANGE: u64 = 1 << 59;

/// Title memory a dispatch reads that no host copy holds: the descriptor
/// tables its user SGPRs point at (the console program `s_load`s its
/// descriptors from there) and root views without a copy. Written as a
/// copy (id `TITLE_RANGE | va`, title bytes only), again whenever its bytes
/// changed since.
fn range_pieces(c: &Capture, va: u64, len: u64) -> Vec<String> {
    let mut title = Vec::new();
    let mut piece = vec![0u8; 64 << 10];
    let mut at = va;
    while at < va + len {
        let n = ((va + len - at) as usize).min(64 << 10);
        title.push(if crate::host::read_into(at as *const u8, &mut piece[..n]) {
            c.writer.put_chunks(&piece[..n]).ok().and_then(|v| v.into_iter().next()).unwrap_or_default()
        } else {
            "-".to_owned()
        });
        at += n as u64;
    }
    title
}

thread_local! {
    /// The title ranges the dispatch being recorded read (`title_range`), with their
    /// pieces then: read again at submission (`record_befores`).
    static PENDING: RefCell<Vec<(u64, u64, Vec<String>)>> = const { RefCell::new(Vec::new()) };
}

/// Copy ids of title ranges read again at submission: `TITLE_RANGE | AT_SUBMIT | start`.
pub(crate) const AT_SUBMIT: u64 = 1 << 58;

/// The ranges dispatch `seq` read, read again when its list is submitted: a
/// label `table-at-submit seq=<s> va=<a> len=<n> same|DIFFERS`, and for a
/// changed one a copy (id `TITLE_RANGE | AT_SUBMIT | va`) of what it holds then.
/// A difference means the descriptors the host bound at record time are not
/// the ones the console would read when the list runs.
fn ranges_at_submit(seq: u64, ranges: &[(u64, u64, Vec<String>)]) {
    with(|c| {
        for (va, len, then) in ranges {
            let now = range_pieces(c, *va, *len);
            let same = &now == then;
            let _ = c.writer.emit(Event::Label {
                text: format!("table-at-submit seq={seq} va={va:#x} len={len} {}", if same { "same" } else { "DIFFERS" }),
            });
            if !same {
                let _ = c.writer.emit(Event::Copy { id: TITLE_RANGE | AT_SUBMIT | va, va: *va, len: *len, phys: Vec::new(), title: now, gpu: Vec::new() });
            }
        }
    });
}

pub(crate) fn title_range(va: u64, len: u64) {
    if !wanted() || len == 0 {
        return;
    }
    with(|c| {
        let title = range_pieces(c, va, len);
        PENDING.with(|p| p.borrow_mut().push((va, len, title.clone())));
        if c.ranges.get(&va).is_some_and(|(l, t)| *l >= len && t.starts_with(&title)) {
            return;
        }
        c.ranges.insert(va, (len, title.clone()));
        let _ = c.writer.emit(Event::Copy { id: TITLE_RANGE | va, va, len, phys: Vec::new(), title, gpu: Vec::new() });
    });
}

/// A dispatch of a program that reaches title memory by address.
#[allow(clippy::too_many_arguments)]
pub(crate) fn dispatch(
    name: &str,
    container: &[u8],
    dxil: &[u8],
    wave: u32,
    root: usize,
    groups: [u32; 3],
    slots: Vec<Vec<u32>>,
    views: Vec<(u32, u64)>,
) -> Option<u64> {
    let user_data = sgpr_image(container, &slots);
    if !wanted() {
        return None;
    }
    with(|c| {
        if c.pipelines.insert(name.to_owned()) {
            let console = c.writer.put_blob(container).unwrap_or_default();
            let dxil = c.writer.put_blob(dxil).unwrap_or_default();
            let _ = c.writer.emit(Event::Pipeline {
                hash: name.to_owned(),
                stage: "compute".into(),
                console,
                dxil,
                rootsig: c.writer.put_blob(&root_bytes(root)).unwrap_or_default(),
                wave: launch_of(container).map_or(wave, |l| l.1),
                switches: Vec::new(),
                launch: launch_of(container).map(|l| l.0),
            });
        }
        let indirect = INDIRECT.with(|i| i.borrow_mut().take());
        INDIRECT_LAST.with(|l| *l.borrow_mut() = indirect.map(|(at, _, max)| (at, max)));
        let seq = c.writer.emit(Event::Dispatch {
            list: 0,
            pipeline: name.to_owned(),
            groups: if indirect.is_some() { None } else { Some(groups) },
            indirect: indirect.map(|(_, args, _)| c.writer.put_blob(&args).unwrap_or_default()),
            user_data,
            root_views: views.into_iter().map(|(slot, va)| (slot, u64::MAX, va)).collect(),
            tables: Vec::new(),
            declared_writes: {
                let d = DECLARED.with(|d| std::mem::take(&mut *d.borrow_mut()));
                // Read-backs: every range the list has declared so far (copy, offset, bytes).
                let list = CURRENT_LIST.with(std::cell::Cell::get);
                let ranges: Vec<(u64, u64, u64)> = LIST_DECLARED
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .as_ref()
                    .and_then(|(_, l)| l.get(&list))
                    .map_or_else(Vec::new, |v| v.iter().map(|(s, o, n)| (s.id(), *o, *n)).collect());
                LAST_DECLARED.with(|l| *l.borrow_mut() = ranges);
                READ_BACKS.with(|r| r.set(after_wanted(name)));
                d
            },
        });
        if let Ok(seq) = seq {
            sidecar(c, seq);
        }
        seq.ok()
    })
    .flatten()
}

/// The console's user SGPRs at the dispatch: each title root parameter's
/// words (`slots`, by root slot) at its user-data SGPR (`RootParam`
/// layout of the console program). Empty if the container has no program.
fn sgpr_image(container: &[u8], slots: &[Vec<u32>]) -> Vec<u32> {
    use victory_shader::{Container, FourCC, native_programs};
    let Some(native) = Container::parse(container)
        .ok()
        .and_then(|c| c.part(FourCC::DXIL).or(c.part(FourCC::ACCC)).map(|p| p.data.to_vec()))
        .and_then(|part| native_programs(&part).ok())
        .and_then(|p| p.into_iter().find(|n| matches!(n.io, victory_shader::native::StageIo::Cs(_))))
    else {
        return Vec::new();
    };
    let mut image = Vec::new();
    for r in &native.layout {
        let at = r.user_data as usize;
        let n = r.sgprs as usize;
        if image.len() < at + n {
            image.resize(at + n, 0);
        }
        if let Some(words) = slots.get(r.slot as usize) {
            for (k, w) in words.iter().take(n).enumerate() {
                image[at + k] = *w;
            }
        }
    }
    image
}

/// The launch record of a compute container's console program (what
/// `wave_interp` needs to run a dispatch) and its wave size, from
/// `COMPUTE_PGM_RSRC2` and the group size. Float mode bits (RSRC1) are not
/// in the container's record: the defaults stand.
fn launch_of(container: &[u8]) -> Option<(capsule::Launch, u32)> {
    use victory_shader::native::StageIo;
    use victory_shader::{Container, FourCC, native_programs};
    let c = Container::parse(container).ok()?;
    let part = c.part(FourCC::DXIL).or(c.part(FourCC::ACCC))?.data;
    // (The compute program among the container's, not just the first: lab saw wave 0 for
    // c09b4e91, 3357b774, 06c6e540.)
    let native = native_programs(part).ok()?.into_iter().find(|n| matches!(n.io, StageIo::Cs(_)))?;
    let StageIo::Cs(cs) = native.io else {
        return None;
    };
    let r = cs.rsrc2;
    let launch = capsule::Launch {
        threads: cs.threads,
        user_sgprs: r >> 1 & 0x1f,
        tgid: [r >> 7 & 1 != 0, r >> 8 & 1 != 0, r >> 9 & 1 != 0],
        tg_size: r >> 10 & 1 != 0,
        tid_dims: (r >> 11 & 3) + 1,
        lds: (r >> 15 & 0x1ff) * 512,
        ..capsule::Launch::default()
    };
    Some((launch, if native.wave64 { 64 } else { 32 }))
}

/// A refresh brought `bytes` of the copy at `key` (its address) up to date
/// at offset `off`: the title's CPU writes since the last one. Only for
/// copies the capsule holds.
pub(crate) fn cpu_write(key: u64, off: usize, bytes: &[u8]) {
    if !wanted() {
        return;
    }
    with(|c| {
        if !c.copies.contains(&key) {
            return;
        }
        let chunks = chunks(c, bytes);
        let _ = c.writer.emit(Event::CpuWrite { copy: key, off: off as u64, len: bytes.len() as u64, chunks });
    });
}

/// A title copy command recorded into a list (`CopyBufferRegion`,
/// `CopyMemoryToMemoryX`, buffer `CopyResource`): a `label`
/// `title-copy recorded <kind> list=<list> dst=<a> src=<a> len=<n>`, in list
/// order with the dispatches. The host runs such copies on the CPU at
/// submission, not in the card's order: see `title_copy_ran`.
pub(crate) fn title_copy(kind: &str, list: usize, dst: u64, src: u64, len: u64) {
    if !wanted() {
        return;
    }
    with(|c| {
        let seq = c.writer.emit(Event::Label { text: format!("title-copy recorded {kind} list={list:#x} dst={dst:#x} src={src:#x} len={len}") });
        copy_line(c, seq.ok(), &format!(r#""when":"recorded","kind":"{kind}","list":{list},"to":{dst},"from":{src},"len":{len}"#));
    });
}

/// `title_copies.jsonl` beside the capsule (dataflow's graph reads it):
/// `{"seq":<label seq>,"when":"recorded"|"ran",["kind","list",]"to","from","len"}`.
fn copy_line(c: &Capture, seq: Option<u64>, fields: &str) {
    let Some(seq) = seq else { return };
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(c.writer.dir().join("title_copies.jsonl")) {
        let _ = writeln!(f, "{{\"seq\":{seq},{fields}}}");
    }
}

/// A title copy as it ran (at submission): a `label`
/// `title-copy ran dst=<a> src=<a> len=<n>` and then a `merge` of the bytes it
/// wrote at dst (16 MiB at most).
pub(crate) fn title_copy_ran(dst: usize, src: usize, len: usize) {
    if !wanted() {
        return;
    }
    with(|c| {
        let seq = c.writer.emit(Event::Label { text: format!("title-copy ran dst={dst:#x} src={src:#x} len={len}") });
        copy_line(c, seq.ok(), &format!(r#""when":"ran","to":{dst},"from":{src},"len":{len}"#));
        let n = len.min(16 << 20);
        let mut bytes = vec![0u8; n];
        if crate::host::read_into(src as *const u8, &mut bytes) {
            let chunks = chunks(c, &bytes);
            let _ = c.writer.emit(Event::Merge { va: dst as u64, len: n as u64, chunks });
        }
    });
}

/// GPU results written into title memory at `va`.
pub(crate) fn merge(va: usize, bytes: &[u8]) {
    if !wanted() {
        return;
    }
    with(|c| {
        let chunks = chunks(c, bytes);
        let _ = c.writer.emit(Event::Merge { va: va as u64, len: bytes.len() as u64, chunks });
    });
}

/// At every frame change (present): closes the capsule once its frames are
/// over, even if no raw-address dispatch comes any more.
pub(crate) fn frame_tick() {
    if !wanted() {
        return;
    }
    progress();
    if trace_ranges().is_some() {
        trace_tick();
        return;
    }
    let _ = with(|_| ());
}

/// `<capsule dir>.progress` (beside the capsule): the frame now, every 10 frames, from
/// the start of the run whether or not the capture is open; run watchers tell
/// progress from a stall by it (harness capture_watch.py).
fn progress() {
    static LAST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(u64::MAX);
    let frame = crate::frame::current();
    let last = LAST.load(std::sync::atomic::Ordering::Relaxed);
    if last != u64::MAX && frame < last + 10 && frame >= last {
        return;
    }
    LAST.store(frame, std::sync::atomic::Ordering::Relaxed);
    if let Some(dir) = dir() {
        let _ = std::fs::write(format!("{}.progress", dir.trim_end_matches(['/', '\\'])), format!("{frame}\n"));
    }
}

/// One host root binding of a compute dispatch (`host_bindings.jsonl`
/// beside the capsule, keyed by the dispatch's seq, until the format has a
/// field for it).
// (On local/capture-cg the host root bindings are not noted yet: the sidecar's params stay empty.)
#[allow(dead_code)]
pub(crate) enum Binding {
    /// Our root constants (not the console's SGPRs).
    Constants(Vec<u32>),
    /// The directory of title memory by address.
    Directory,
    /// Where shaders note pages they found empty.
    Faults,
    /// The per-heap-slot strides/addresses table.
    SlotTable,
    /// A root CBV/SRV at a title address (its copy holds it).
    View { class: &'static str, title: u64 },
    /// A root UAV at a host GPU address.
    Uav { gpu: u64 },
    /// A descriptor table at a GPU descriptor handle.
    Table { gpu: u64 },
}

thread_local! {
    /// An indirect dispatch's argument address, bytes and max count, for the
    /// next captured dispatch only.
    static INDIRECT: RefCell<Option<(u64, [u8; 12], u32)>> = const { RefCell::new(None) };
    static INDIRECT_LAST: RefCell<Option<(u64, u32)>> = const { RefCell::new(None) };
    /// `DispatchX(x, y, z, flags)` raw arguments of the dispatch being recorded.
    static DISPATCH_X: RefCell<Option<[u32; 4]>> = const { RefCell::new(None) };
    static BINDINGS: RefCell<Vec<(u32, Binding)>> = const { RefCell::new(Vec::new()) };
    /// The ranges the dispatch being bound declares its shaders write (copy id, offset,
    /// bytes): its dispatch event's `declared_writes`.
    static DECLARED: RefCell<Vec<(u64, u64, u64)>> = const { RefCell::new(Vec::new()) };
    /// The last captured dispatch's declared writes (its read-backs use them).
    static LAST_DECLARED: RefCell<Vec<(u64, u64, u64)>> = const { RefCell::new(Vec::new()) };
    /// The host list of the dispatch being recorded.
    static CURRENT_LIST: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Whether the last captured dispatch gets read-backs (`VICTORY_CAPSULE_AFTER_ONLY`).
    static READ_BACKS: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

/// Each list's declared writes so far (host list, by frame): a copy is declared once per list
/// (by-address copies at the list's first such dispatch), so a dispatch's read-backs take
/// every range its list has declared for the copies it reaches, not only those declared
/// since its own bind (REVIEW_CODE2 #4).
type ListDeclared = std::collections::HashMap<usize, Vec<(Arc<Shadow>, u64, u64)>>;
static LIST_DECLARED: Mutex<Option<(u64, ListDeclared)>> = Mutex::new(None);

/// List `list` declared that its shaders write `[address, address + len)` of `shadow`: for
/// the next captured dispatch's `declared_writes` and for the list's read-backs.
pub(crate) fn declared_write(list: usize, shadow: &Arc<Shadow>, address: u64, len: u64) {
    let (copy, start) = (shadow.id(), shadow.span().0);
    let w = (copy, address.saturating_sub(start), len);
    DECLARED.with(|d| {
        let mut d = d.borrow_mut();
        if !d.contains(&w) {
            d.push(w);
        }
    });
    let frame = crate::frame::current();
    let mut all = LIST_DECLARED.lock().unwrap_or_else(|e| e.into_inner());
    let (at, lists) = all.get_or_insert_with(|| (frame, Default::default()));
    if *at != frame {
        *at = frame;
        lists.clear();
    }
    let v = lists.entry(list).or_default();
    if !v.iter().any(|(s, o, n)| s.id() == copy && *o == w.1 && *n == len) {
        v.push((shadow.clone(), w.1, len));
    }
}

/// The copies list `list` has declared writes to so far (a by-address program may write any).
pub(crate) fn list_declared_copies(list: usize) -> Vec<Arc<Shadow>> {
    let all = LIST_DECLARED.lock().unwrap_or_else(|e| e.into_inner());
    let mut out: Vec<Arc<Shadow>> = Vec::new();
    for (s, ..) in all.as_ref().and_then(|(_, l)| l.get(&list)).map_or(&[][..], Vec::as_slice) {
        if !out.iter().any(|o| o.id() == s.id()) {
            out.push(s.clone());
        }
    }
    out
}

/// The list the dispatch being recorded is in (set by `draw::capsule_dispatch`).
pub(crate) fn set_list(list: usize) {
    CURRENT_LIST.with(|l| l.set(list));
}

/// A compute pipeline is bound with this root signature: bindings noted
/// under another one are dropped (they would show in the sidecar for
/// params this dispatch never set).
pub(crate) fn bind_root(root: usize) {
    // A compute bind starts: what earlier dispatches declared is theirs.
    DECLARED.with(|d| d.borrow_mut().clear());
    thread_local! {
        static ROOT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }
    if ROOT.with(|r| r.replace(root)) != root {
        BINDINGS.with(|v| v.borrow_mut().clear());
    }
}

/// Notes a compute root binding for the next captured dispatch.
#[allow(dead_code)]
pub(crate) fn bind(param: u32, b: Binding) {
    if !wanted() {
        return;
    }
    BINDINGS.with(|v| {
        let mut v = v.borrow_mut();
        v.retain(|(p, _)| *p != param);
        v.push((param, b));
    });
}

fn bindings_json() -> String {
    BINDINGS.with(|v| {
        let v = v.borrow();
        let items: Vec<String> = v
            .iter()
            .map(|(p, b)| match b {
                Binding::Constants(w) => format!("{{\"param\":{p},\"kind\":\"constants\",\"words\":{w:?}}}"),
                Binding::Directory => format!("{{\"param\":{p},\"kind\":\"directory\"}}"),
                Binding::Faults => format!("{{\"param\":{p},\"kind\":\"faults\"}}"),
                Binding::SlotTable => format!("{{\"param\":{p},\"kind\":\"slot_table\"}}"),
                Binding::View { class, title } => format!("{{\"param\":{p},\"kind\":\"view\",\"class\":\"{class}\",\"title\":{title}}}"),
                Binding::Uav { gpu } => format!("{{\"param\":{p},\"kind\":\"uav\",\"gpu\":{gpu}}}"),
                Binding::Table { gpu } => format!("{{\"param\":{p},\"kind\":\"table\",\"gpu\":{gpu}}}"),
            })
            .collect();
        format!("[{}]", items.join(","))
    })
}

fn sidecar(c: &Capture, seq: u64) {
    let line = format!("{{\"seq\":{seq},\"params\":{}}}
", bindings_json());
    let line = match INDIRECT_LAST.with(|l| l.borrow_mut().take()) {
        Some((at, max)) => line.replacen("{", &format!("{{\"indirect_at\":{at},\"indirect_max\":{max},"), 1),
        None => line,
    };
    // Whether this dispatch's read-backs are taken (else: "not captured", not "not written").
    let line = line.replacen("{", &format!("{{\"read_backs\":{},", afters_on() && READ_BACKS.with(std::cell::Cell::get)), 1);
    // DispatchX: raw x/y/z and flags (0x20: x/y/z count threads, not groups).
    let line = match DISPATCH_X.with(|d| *d.borrow()) {
        Some([x, y, z, f]) => line.replacen("{", &format!("{{\"dispatch_x\":[{x},{y},{z}],\"dispatch_x_flags\":{f},\"threads\":{},", f & 0x20 != 0), 1),
        None => line,
    };
    let path = c.writer.dir().join("host_bindings.jsonl");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = f.write_all(line.as_bytes());
    }
}

/// Serialized host root signatures by their object, for `pipeline.rootsig`.
static ROOTS: Mutex<Option<std::collections::HashMap<usize, Vec<u8>>>> = Mutex::new(None);

/// A host root signature was made: kept for capsules.
pub(crate) fn root_blob(root: usize, blob: &[u8]) {
    ROOTS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Default::default).insert(root, blob.to_vec());
}

fn root_bytes(root: usize) -> Vec<u8> {
    ROOTS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(&root).cloned()).unwrap_or_default()
}

/// `VICTORY_CAPSULE_ALSO=<text>,...`: dispatches of pipelines whose name
/// holds one of these (e.g. shader hashes) are captured too, by-address or
/// not (the irradiance-cache passes beside the builder).
pub(crate) fn also(name: &str) -> bool {
    static ALSO: OnceLock<Vec<String>> = OnceLock::new();
    ALSO.get_or_init(|| {
        std::env::var("VICTORY_CAPSULE_ALSO")
            .unwrap_or_default()
            .split(',')
            .map(|t| t.trim().to_owned())
            .filter(|t| !t.is_empty())
            .collect()
    })
    .iter()
    .any(|t| name.contains(t.as_str()))
}

/// `VICTORY_CAPSULE_WINDOW=<A>..<B>,...` (dataflow): every compute dispatch recorded after a
/// dispatch of pipeline A and before the next dispatch of pipeline B in the same list is
/// captured (A = `start`: from the start of the list). Names match as in `ALSO` (substrings).
/// Called for every compute dispatch while the capture is open: whether this one is in a
/// window. Lists are told apart by their host list (state dropped at every frame change).
pub(crate) fn window_step(list: usize, name: &str) -> bool {
    static PAIRS: OnceLock<Vec<(String, String)>> = OnceLock::new();
    static OPEN: Mutex<Option<(u64, std::collections::HashMap<usize, Vec<bool>>)>> = Mutex::new(None);
    let pairs = PAIRS.get_or_init(|| {
        std::env::var("VICTORY_CAPSULE_WINDOW")
            .unwrap_or_default()
            .split(',')
            .filter_map(|p| p.split_once("..").map(|(a, b)| (a.trim().to_owned(), b.trim().to_owned())))
            .filter(|(a, b)| !a.is_empty() && !b.is_empty())
            .collect()
    });
    if pairs.is_empty() {
        return false;
    }
    let frame = crate::frame::current();
    let mut open = OPEN.lock().unwrap_or_else(|e| e.into_inner());
    let (at, lists) = open.get_or_insert_with(|| (frame, Default::default()));
    if *at != frame {
        *at = frame;
        lists.clear();
    }
    let state = lists.entry(list).or_insert_with(|| pairs.iter().map(|(a, _)| a == "start").collect());
    // B ends its window before itself, A opens one after itself.
    for (k, (_, b)) in pairs.iter().enumerate() {
        if name.contains(b.as_str()) {
            state[k] = false;
        }
    }
    let inside = state.iter().any(|o| *o);
    for (k, (a, _)) in pairs.iter().enumerate() {
        if name.contains(a.as_str()) {
            state[k] = true;
        }
    }
    inside
}

/// The title descriptors the next dispatch reads through its tables:
/// (root slot, dword in the table, what it is, the title memory a buffer
/// view reads). Written as heap_slot events (heap = root slot, slot = the
/// dword), each distinct one once per capture.
pub(crate) fn heap_slots(slots: &[(u8, u32, String, Option<(u64, u64)>)]) {
    if !wanted() || slots.is_empty() {
        return;
    }
    with(|c| {
        for (root, dword, what, range) in slots {
            let now = (what.clone(), *range);
            if c.slots.get(&(*root, *dword)) == Some(&now) {
                continue;
            }
            c.slots.insert((*root, *dword), now);
            let (va, len) = range.unwrap_or((0, 0));
            let _ = c.writer.emit(Event::HeapSlot {
                heap: u32::from(*root),
                slot: *dword,
                kind: what.clone(),
                desc: vec![len as u32, (len >> 32) as u32],
                res: 0,
                title_va: va,
            });
        }
    });
}

/// Our directory of title memory by address (per 64 KiB page: the copy's
/// number plus one, byte offset in it), as a copy with id `u64::MAX - 1`, written again
/// whenever copies were numbered since (blobs dedupe the unchanged pieces).
pub(crate) fn directory(words: &[u32]) {
    if !wanted() {
        return;
    }
    with(|c| {
        // SAFETY: plain reinterpretation of the dwords as bytes.
        let bytes = unsafe { std::slice::from_raw_parts(words.as_ptr().cast::<u8>(), words.len() * 4) };
        let gpu = chunks(c, bytes);
        let _ = c.writer.emit(Event::Copy { id: u64::MAX - 1, va: 0, len: bytes.len() as u64, phys: Vec::new(), title: Vec::new(), gpu });
    });
}

/// The next captured dispatch is indirect.
pub(crate) fn set_dispatch_x(x: u32, y: u32, z: u32, flags: u32) {
    DISPATCH_X.with(|d| *d.borrow_mut() = Some([x, y, z, flags]));
}

pub(crate) fn set_dispatch_x_clear() {
    DISPATCH_X.with(|d| *d.borrow_mut() = None);
}

/// The pending indirect dispatch's argument address (to capture a copy over it).
pub(crate) fn indirect_at() -> Option<u64> {
    INDIRECT.with(|i| i.borrow().map(|(at, ..)| at))
}

pub(crate) fn set_indirect(at: u64, args: [u8; 12], max: u32) {
    INDIRECT.with(|i| *i.borrow_mut() = Some((at, args, max)));
}

/// What a captured dispatch's after-readbacks need: its seq and the host
/// copies its root views name.
/// And the textures behind its table descriptors: (texture id, resource,
/// written through a UAV).
pub(crate) type Afters = Option<(u64, Vec<Arc<Shadow>>, Vec<(u64, crate::object::This, bool)>)>;

/// Texture ids in `after` events: bit 62, the root slot and the dword of the
/// descriptor in its table (unique within a dispatch, and what the replay
/// binds it by). Bit 61 marks the state before the dispatch.
pub(crate) const fn texture_id(slot: u8, dword: u32) -> u64 {
    1 << 62 | (slot as u64) << 32 | dword as u64
}
pub(crate) const TEXTURE_BEFORE: u64 = 1 << 61;

/// The title texture a table view is of, and whether it is a UAV.
pub(crate) fn texture_of(view: &crate::descriptor::View) -> Option<(crate::object::This, bool)> {
    use crate::descriptor::View;
    let buffer = |r: usize| crate::resource::buffer_bytes(r as crate::object::This).is_some();
    match view {
        View::Shader(r, _) if *r != 0 && !buffer(*r) => Some((*r as crate::object::This, false)),
        View::Unordered(r, _, _) if *r != 0 && !buffer(*r) => Some((*r as crate::object::This, true)),
        View::Placed(uav, resource, desc) if resource[0] != 1 => {
            let address = u64::from(desc[10]) | u64::from(desc[11]) << 32;
            crate::resource::texture_at(address, resource).map(|t| (t, *uav))
        }
        _ => None,
    }
}

/// `VICTORY_CAPSULE_TEXTURE_MB` (default 256): textures larger than this are not read back.
/// `VICTORY_CAPSULE_BY_ADDRESS=1`: also every dispatch of a program that reaches title memory
/// by address (the structure builder's, for WHEN=builder). Off by default: only ALSO and
/// WINDOW pipelines (cap3h caught 955 dispatches, the read-backs spilled into shared memory).
pub(crate) fn by_address() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_CAPSULE_BY_ADDRESS").is_some_and(|v| v == "1"))
}

/// `VICTORY_CAPSULE_READ_TEXTURE_MB` (default 4): textures a dispatch only reads are read back
/// (once a frame) up to this size; bigger ones are noted (textures.jsonl) but not read.
fn read_texture_cap() -> u64 {
    static CAP: OnceLock<u64> = OnceLock::new();
    *CAP.get_or_init(|| std::env::var("VICTORY_CAPSULE_READ_TEXTURE_MB").ok().and_then(|v| v.parse().ok()).unwrap_or(4) << 20)
}

/// Bytes read back since the start (tests, and the closing label).
pub(crate) static READ_BACK_BYTES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn texture_cap() -> u64 {
    static CAP: OnceLock<u64> = OnceLock::new();
    *CAP.get_or_init(|| std::env::var("VICTORY_CAPSULE_TEXTURE_MB").ok().and_then(|v| v.parse().ok()).unwrap_or(256) << 20)
}

/// Every subresource of a title texture's host copy, copied in list order into
/// a read-back buffer (laid out by the host's copyable footprints), to arrive
/// as an `after` event of `copy`; its layout goes to `textures.jsonl`.
fn texture_back(list: &crate::host::HostList, seq: u64, copy: u64, r: crate::object::This, uav: bool, read: bool) {
    use windows::Win32::Graphics::Direct3D12::*;
    use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_D24_UNORM_S8_UINT, DXGI_FORMAT_D32_FLOAT_S8X24_UINT};
    const COPY_SOURCE: u32 = 0x800;
    let (Some(host), Some(texture)) = (crate::host::host(), crate::resource::host_resource(r)) else {
        return;
    };
    // SAFETY: a live texture.
    let desc = unsafe { texture.GetDesc() };
    let slices = if desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D { 1 } else { u32::from(desc.DepthOrArraySize.max(1)) };
    let planes = if matches!(desc.Format, DXGI_FORMAT_D24_UNORM_S8_UINT | DXGI_FORMAT_D32_FLOAT_S8X24_UINT) { 2 } else { 1 };
    let n = (u32::from(desc.MipLevels.max(1)) * slices * planes) as usize;
    let mut feet = vec![D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default(); n];
    let mut total = 0u64;
    // SAFETY: outputs for `n` subresources.
    unsafe { host.device.GetCopyableFootprints(&desc, 0, n as u32, 0, Some(feet.as_mut_ptr()), None, None, Some(&mut total)) };
    if total == 0 || total > texture_cap() {
        return;
    }
    let read = read && (uav || total <= read_texture_cap());
    // The layout once per texture and dispatch (with the before-state, or the after-state of
    // a texture nothing read back before), and the resource: a texture not read back for this
    // dispatch (read once a frame) has its state in the last one of the resource read before.
    if copy & TEXTURE_BEFORE != 0 || !uav {
        let feet: Vec<String> = feet
            .iter()
            .map(|f| format!("[{},{},{},{},{},{}]", f.Offset, f.Footprint.Format.0, f.Footprint.Width, f.Footprint.Height, f.Footprint.Depth, f.Footprint.RowPitch))
            .collect();
        let mut line = format!(
            r#"{{"seq":{seq},"copy":{},"resource":{},"read":{read},"uav":{uav},"dimension":{},"format":{},"width":{},"height":{},"depth_or_array":{},"mips":{},"bytes":{total},"footprints":[{}]}}"#,
            copy & !TEXTURE_BEFORE,
            r as usize,
            desc.Dimension.0,
            desc.Format.0,
            desc.Width,
            desc.Height,
            desc.DepthOrArraySize,
            desc.MipLevels,
            feet.join(",")
        );
        line.push('\n');
        let dir = CAPTURE.lock().unwrap_or_else(|e| e.into_inner()).as_ref().filter(|c| !c.closed).map(|c| c.writer.dir().to_owned());
        if let Some(dir) = dir
            && let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("textures.jsonl"))
        {
            let _ = f.write_all(line.as_bytes());
        }
    }
    if !read || !reserve(total) {
        return;
    }
    let Some(rb) = host.read_back_buffer(total) else {
        release(total);
        return;
    };
    let back = list.transition(r, COPY_SOURCE).map(|(t, before)| {
        let state = crate::host::legal_state(t, COPY_SOURCE);
        // SAFETY: an open list and a live texture.
        unsafe { list.list.ResourceBarrier(&[crate::host::transition(t, D3D12_RESOURCE_STATES(before as i32), D3D12_RESOURCE_STATES(state as i32))]) };
        before
    });
    for (i, f) in feet.iter().enumerate() {
        // SAFETY: borrowed pointers the locations never release; an open list.
        unsafe {
            let to = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&rb),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: *f },
            };
            let from = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(texture),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: i as u32 },
            };
            list.list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
        }
    }
    if let Some(before) = back {
        crate::list::ensure_state(list, r, before);
    }
    list.keep(&rb);
    list.defer_capsule_after(rb, seq, copy, total);
}

/// Before a captured dispatch is recorded: every texture it reads through its
/// tables, read back as the dispatch finds it (`after` event of
/// `id | TEXTURE_BEFORE`), so a replay can bind it.
pub(crate) fn record_befores(list: &crate::host::HostList, afters: &Afters) {
    let ranges = PENDING.with(|p| std::mem::take(&mut *p.borrow_mut()));
    let Some((seq, copies, textures)) = afters else {
        return;
    };
    tag(list, *seq);
    if !ranges.is_empty() {
        let seq = *seq;
        list.defer(move || ranges_at_submit(seq, &ranges));
    }
    if !afters_on() || !READ_BACKS.with(std::cell::Cell::get) {
        return;
    }
    // `VICTORY_CAPSULE_BEFORE=0`: no before-states (buffers and textures).
    static BEFORE: OnceLock<bool> = OnceLock::new();
    if !*BEFORE.get_or_init(|| std::env::var_os("VICTORY_CAPSULE_BEFORE").is_none_or(|v| v != "0")) {
        return;
    }
    if let Some(host) = crate::host::host() {
        let mut done = HashSet::new();
        for s in copies {
            if done.insert(s.id()) {
                buffer_back(list, host, *seq, s, s.id() | BUFFER_BEFORE);
            }
        }
    }
    // Textures it only reads: once a frame each (cap3h: 25,578 read-backs skipped, mostly the
    // same read-only textures read back before every one of 955 dispatches).
    static READ: Mutex<Option<(u64, HashSet<usize>)>> = Mutex::new(None);
    let frame = crate::frame::current();
    for (id, r, uav) in textures {
        let first = {
            let mut g = READ.lock().unwrap_or_else(|e| e.into_inner());
            let (at, seen) = g.get_or_insert_with(|| (frame, HashSet::new()));
            if *at != frame {
                *at = frame;
                seen.clear();
            }
            seen.insert(*r as usize)
        };
        texture_back(list, *seq, id | TEXTURE_BEFORE, *r, *uav, *uav || first);
    }
}

fn afters_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_CAPSULE_AFTER").is_none_or(|v| v != "0"))
}

/// After a captured dispatch is recorded: each copy its root views name is
/// copied, on the card and in list order, into a read-back buffer; when
/// the list has run, an `after` event gives that copy's pieces as this
/// dispatch left them (`VICTORY_CAPSULE_AFTER=0` turns it off).
pub(crate) fn record_afters(list: &crate::host::HostList, afters: Afters) {
    let Some((seq, copies, textures)) = afters else {
        return;
    };
    if !afters_on() || !READ_BACKS.with(std::cell::Cell::get) {
        return;
    }
    let Some(host) = crate::host::host() else {
        return;
    };
    let mut done = HashSet::new();
    for s in copies {
        if done.insert(s.id()) {
            buffer_back(list, host, seq, &s, s.id());
        }
    }
    // Textures it writes, as it left them.
    if textures.iter().any(|t| t.2) {
        // SAFETY: an open list.
        unsafe {
            list.list.ResourceBarrier(&[windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_BARRIER {
                Type: windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_BARRIER_TYPE_UAV,
                ..Default::default()
            }]);
        }
    }
    for (id, r, uav) in textures {
        if uav {
            texture_back(list, seq, id, r, true, true);
        }
    }
}

/// Read-back bytes recorded and not yet read (`after`): capped by
/// `VICTORY_CAPSULE_AFTER_MB` (default 2048: read-back staging at once; the capture is narrow, cap3h spilled at 6144). capb1 read every 64 MiB copy back after
/// every structure-builder dispatch: 43 GB of read-back memory in 20 s, the title's
/// own allocations then failed and it crashed. Past the cap a read-back is skipped
/// (counted, and said in a label when the capture closes).
static IN_FLIGHT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static SKIPPED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The memory guard: free physical memory under `VICTORY_CAPSULE_FREE_GB` (default 8) stops
/// the capture's read-backs and closes the capsule ("closed: memory guard"). capb1 took the
/// PC's free memory to 3 MB.
static GUARD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn memory_low() -> bool {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    static MIN: OnceLock<u64> = OnceLock::new();
    let min = *MIN.get_or_init(|| std::env::var("VICTORY_CAPSULE_FREE_GB").ok().and_then(|v| v.parse().ok()).unwrap_or(8) << 30);
    // SAFETY: plain data the call fills in.
    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    // SAFETY: a sized structure.
    unsafe { GlobalMemoryStatusEx(&mut m) };
    m.ullAvailPhys < min
}

fn reserve(bytes: u64) -> bool {
    use std::sync::atomic::Ordering::Relaxed;
    if GUARD.load(Relaxed) || memory_low() {
        GUARD.store(true, Relaxed);
        SKIPPED.fetch_add(1, Relaxed);
        return false;
    }
    static CAP: OnceLock<u64> = OnceLock::new();
    let cap = *CAP.get_or_init(|| std::env::var("VICTORY_CAPSULE_AFTER_MB").ok().and_then(|v| v.parse().ok()).unwrap_or(2048) << 20);
    let ok = IN_FLIGHT.fetch_update(Relaxed, Relaxed, |n| (n + bytes <= cap).then_some(n + bytes)).is_ok();
    if ok {
        READ_BACK_BYTES.fetch_add(bytes, Relaxed);
    } else {
        SKIPPED.fetch_add(1, Relaxed);
    }
    ok
}

fn release(bytes: u64) {
    let _ = IN_FLIGHT.fetch_update(std::sync::atomic::Ordering::Relaxed, std::sync::atomic::Ordering::Relaxed, |n| Some(n.saturating_sub(bytes)));
}

/// A host copy's buffer, copied in list order into a read-back buffer, to arrive as an
/// `after` event of `dispatch` with id `id` (the copy's, or `| BUFFER_BEFORE`).
fn buffer_back(list: &crate::host::HostList, host: &crate::host::Host, dispatch: u64, s: &Arc<Shadow>, id: u64) {
    // (Card and in-place copies too: the copy reads their buffer on the card.)
    let (_, whole) = s.span();
    // Default: only the 64 KiB pieces holding what the dispatch declared it writes in this copy
    // (none declared: nothing read back); `VICTORY_CAPSULE_AFTER_DECLARED=0`: all of them.
    let pieces: Vec<usize> = if after_declared() {
        let copy = s.id();
        let ranges: Vec<(u64, u64)> = LAST_DECLARED.with(|d| d.borrow().iter().filter(|w| w.0 == copy).map(|w| (w.1, w.2)).collect());
        declared_pieces(&ranges, whole)
    } else {
        (0..whole.div_ceil(0x10000) as usize).collect()
    };
    let runs = piece_runs(&pieces, whole);
    let len: u64 = runs.iter().map(|r| r.1).sum();
    if len == 0 || !reserve(len) {
        return;
    }
    let Some(rb) = host.read_back_buffer(len) else {
        release(len);
        return;
    };
    if len != whole {
        PARTIAL.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Default::default).insert((dispatch, id), (pieces, whole.div_ceil(0x10000) as usize));
    }
    // SAFETY: an open list; both buffers live as long as the list (kept).
    unsafe {
        list.list.ResourceBarrier(&[windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_BARRIER {
            Type: windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_BARRIER_TYPE_UAV,
            ..Default::default()
        }]);
        let mut at = 0;
        for &(from, n) in &runs {
            list.list.CopyBufferRegion(&rb, at, &s.buffer, from, n);
            at += n;
        }
    }
    list.keep(&rb);
    list.defer_capsule_after(rb, dispatch, id, len);
}

/// The 64 KiB pieces of a copy of `whole` bytes that `ranges` (offset, bytes) touch, in order.
fn declared_pieces(ranges: &[(u64, u64)], whole: u64) -> Vec<usize> {
    let mut pieces: Vec<usize> = ranges
        .iter()
        .filter(|r| r.1 > 0 && r.0 < whole)
        .flat_map(|&(off, n)| (off >> 16) as usize..=(((off + n).min(whole) - 1) >> 16) as usize)
        .collect();
    pieces.sort_unstable();
    pieces.dedup();
    pieces
}

/// Consecutive pieces as byte runs (offset, bytes) of a copy of `whole` bytes.
fn piece_runs(pieces: &[usize], whole: u64) -> Vec<(u64, u64)> {
    let mut runs: Vec<(u64, u64)> = Vec::new();
    for &p in pieces {
        let from = (p as u64) << 16;
        let n = (whole - from).min(0x10000);
        match runs.last_mut() {
            Some(r) if r.0 + r.1 == from => r.1 += n,
            _ => runs.push((from, n)),
        }
    }
    runs
}

/// Read-backs of part of a copy (declared pieces): (dispatch, id) -> (the pieces read, in
/// order; the copy's pieces). The other pieces are "-" in the event.
static PARTIAL: Mutex<Option<std::collections::HashMap<(u64, u64), (Vec<usize>, usize)>>> = Mutex::new(None);

/// On by default (`VICTORY_CAPSULE_AFTER_DECLARED=0`: whole copies): cap3f and capb2 read
/// whole copies before and after every dispatch, and the title's frame took over 30 s,
/// after which it ended itself (null write in its own code, ~30 s after the capture opened,
/// both runs).
fn after_declared() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_CAPSULE_AFTER_DECLARED").is_none_or(|v| v != "0"))
}

/// `VICTORY_CAPSULE_AFTER_ONLY=<text>,...`: read-backs (before and after) only for the
/// dispatches of pipelines whose name holds one of these (capb1: the builder's passes).
fn after_wanted(name: &str) -> bool {
    static ONLY: OnceLock<Vec<String>> = OnceLock::new();
    let only = ONLY.get_or_init(|| {
        std::env::var("VICTORY_CAPSULE_AFTER_ONLY")
            .unwrap_or_default()
            .split(',')
            .map(|t| t.trim().to_owned())
            .filter(|t| !t.is_empty())
            .collect()
    });
    only.is_empty() || only.iter().any(|t| name.contains(t.as_str()))
}

/// With the frame recorder on (`VICTORY_RECORD`, diagnostics): the capsule seq of the dispatch
/// about to be recorded, written into a small buffer of ours ("capsule tag") with
/// `WriteBufferImmediate`. The recorder keeps it as a command of the list, so a replay of the
/// recorded frame knows which `<list>:<command>` each capsule dispatch is (the bridge,
/// TECH_PLAN 5.3: `victory replay <capture> --capsule <dir>`). The buffer is ours alone; the
/// frame's own work does not read it.
fn tag(list: &crate::host::HostList, seq: u64) {
    use windows::Win32::Graphics::Direct3D12::*;
    use windows::core::Interface;
    if !crate::replay::record::on() {
        return;
    }
    static TAG: OnceLock<Option<ID3D12Resource>> = OnceLock::new();
    let Some(buffer) = TAG
        .get_or_init(|| {
            let b = crate::host::host()?.uav_buffer(4096)?;
            crate::host::name(&b, || "capsule tag".to_owned());
            Some(b)
        })
        .as_ref()
    else {
        return;
    };
    let Ok(list2) = list.list.cast::<ID3D12GraphicsCommandList2>() else {
        return;
    };
    // SAFETY: a live buffer of ours; an open list; the buffer rests in the common state
    // between lists (as `zero_card_budget`'s does).
    unsafe {
        let at = buffer.GetGPUVirtualAddress();
        let word = [D3D12_WRITEBUFFERIMMEDIATE_PARAMETER { Dest: at, Value: seq as u32 }];
        list.list.ResourceBarrier(&[crate::host::transition(buffer, D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_COPY_DEST)]);
        list2.WriteBufferImmediate(1, word.as_ptr(), None);
        list.list.ResourceBarrier(&[crate::host::transition(buffer, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COMMON)]);
    }
    list.keep(buffer);
}

/// After-event ids of a copy's state on the card just BEFORE the dispatch: the copy id | bit 60.
/// (Title bytes at record time are not what the card holds then: earlier work of the
/// same list, uncaptured, has written it; cap3d's verdicts were all `missed`.)
pub(crate) const BUFFER_BEFORE: u64 = 1 << 60;

/// When the list has run: the read-back of a copy after dispatch `seq`.
pub(crate) fn after(seq: u64, copy: u64, bytes: &[u8]) {
    // Hashed, compressed and written on the writer thread, not here (the list's read-back
    // step, inside the title's frame): cap3f's captured frame stalled 26+ s writing them.
    // The bytes stay counted in flight until written (`_AFTER_MB`, the memory guard).
    static TX: OnceLock<Mutex<std::sync::mpsc::Sender<(u64, u64, Vec<u8>)>>> = OnceLock::new();
    let tx = TX.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<(u64, u64, Vec<u8>)>();
        let _ = std::thread::Builder::new().name("capsule writer".into()).spawn(move || {
            for (seq, copy, bytes) in rx {
                after_now(seq, copy, &bytes);
            }
        });
        Mutex::new(tx)
    });
    let sent = tx.lock().unwrap_or_else(|e| e.into_inner()).send((seq, copy, bytes.to_vec()));
    if let Err(e) = sent {
        let (seq, copy, bytes) = e.0;
        after_now(seq, copy, &bytes);
    }
}

fn after_now(seq: u64, copy: u64, bytes: &[u8]) {
    let partial = PARTIAL.lock().unwrap_or_else(|e| e.into_inner()).as_mut().and_then(|m| m.remove(&(seq, copy)));
    // The blobs are written without the capture's lock (dispatches being recorded need it).
    let writer = {
        let guard = CAPTURE.lock().unwrap_or_else(|e| e.into_inner());
        match guard.as_ref() {
            Some(c) if !c.closed => Some(c.writer.clone()),
            _ => None,
        }
    };
    if let Some(writer) = writer {
        let mut piece_hashes = writer.put_chunks(bytes).unwrap_or_default();
        if let Some((read, total)) = partial {
            let mut all = vec!["-".to_owned(); total];
            for (p, h) in read.into_iter().zip(piece_hashes) {
                if let Some(slot) = all.get_mut(p) {
                    *slot = h;
                }
            }
            piece_hashes = all;
        }
        // (The ids from u64::MAX - 8 up are copies of ours, the indirect arguments among them.)
        let ev = if copy < u64::MAX - 8 && copy & (1 << 62) != 0 {
            Event::Texture { dispatch: seq, texture: copy & !TEXTURE_BEFORE, before: copy & TEXTURE_BEFORE != 0, piece_hashes }
        } else if copy < u64::MAX - 8 && copy & BUFFER_BEFORE != 0 {
            Event::Before { dispatch: seq, copy: copy & !BUFFER_BEFORE, piece_hashes }
        } else {
            Event::After { dispatch: seq, copy, piece_hashes }
        };
        // Emitted under the lock, so not after the capsule closed.
        let guard = CAPTURE.lock().unwrap_or_else(|e| e.into_inner());
        if guard.as_ref().is_some_and(|c| !c.closed) {
            let _ = writer.emit(ev);
        }
    }
    // Counted in flight until written: closing waits for it.
    release(bytes.len() as u64);
}

/// The view heap's slot table (strides by slot) as a dispatch reads it:
/// copy `u64::MAX - 2`, written when its bytes changed since the last time.
pub(crate) fn slot_table(bytes: &[u8]) {
    if !wanted() {
        return;
    }
    static LAST: Mutex<u64> = Mutex::new(0);
    let hash = {
        use std::hash::Hasher;
        let mut h = std::hash::DefaultHasher::new();
        h.write(bytes);
        h.finish()
    };
    {
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if *last == hash {
            return;
        }
        *last = hash;
    }
    with(|c| {
        let gpu = chunks(c, bytes);
        let _ = c.writer.emit(Event::Copy { id: u64::MAX - 2, va: 0, len: bytes.len() as u64, phys: Vec::new(), title: Vec::new(), gpu });
    });
}

#[cfg(test)]
mod tests {
    /// On WARP, end to end: a captured dispatch with a declared write gets a `before` and an
    /// `after` event for that copy, holding the declared piece and "-" elsewhere. Its own
    /// process (the capture's switches are read once):
    /// `VICTORY_CAPSULE_WARP_TEST=1 VICTORY_D3D12_WARP=1 cargo test -p victory-gpu --features
    /// diagnostics capsule_warp`.
    #[test]
    fn capsule_warp_declared_write_gives_before_and_after() {
        use std::sync::atomic::Ordering::Relaxed;
        if std::env::var_os("VICTORY_CAPSULE_WARP_TEST").is_none() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("capsule_warp_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // SAFETY: set before anything reads them; this test runs alone in its process.
        unsafe {
            std::env::set_var("VICTORY_CAPSULE", &dir);
            std::env::set_var("VICTORY_CAPSULE_WHEN", "always");
            std::env::set_var("VICTORY_CAPSULE_FRAMES", "1000");
            std::env::set_var("VICTORY_CARD_BUFFERS", "0");
        }
        let Some(host) = crate::host::host() else {
            eprintln!("capsule_warp: no host device");
            return;
        };
        const LEN: usize = 1 << 20;
        let mut title = vec![0x5Au8; LEN];
        let start = title.as_mut_ptr() as u64;
        crate::shadow::register(0x77_7777, start, LEN as u64);
        let shadow = crate::shadow::find(start, LEN as u64).expect("a host copy");
        assert!(shadow.host_bytes(start as usize, 0).is_some(), "the copy is in host memory");
        let list = host.new_list().expect("a list");
        super::bind_root(1);
        shadow.refresh(&list, start, LEN as u64);
        // Declared: 16 bytes in piece 5.
        shadow.gpu_writes(&list, start + 5 * 0x10000 + 32, 16);
        assert!(super::open_now(), "the capture opens");
        super::set_list(std::ptr::from_ref(&list) as usize);
        super::copies(std::slice::from_ref(&shadow));
        let seq = super::dispatch("[compute warp-test]", &[], &[], 32, 0, [1, 1, 1], Vec::new(), Vec::new()).expect("a dispatch event");
        let afters: super::Afters = Some((seq, vec![shadow.clone()], Vec::new()));
        super::record_befores(&list, &afters);
        super::record_afters(&list, afters);
        // A second dispatch of the list, bound again, declares nothing new (a copy is declared
        // once per list): its read-backs still take the list's declared piece (REVIEW_CODE2 #4).
        super::bind_root(1);
        let seq2 = super::dispatch("[compute warp-test]", &[], &[], 32, 0, [1, 1, 1], Vec::new(), Vec::new()).expect("a second dispatch");
        let afters2: super::Afters = Some((seq2, vec![shadow.clone()], Vec::new()));
        super::record_befores(&list, &afters2);
        super::record_afters(&list, afters2);
        // 28 more: a 30-dispatch scope reads back 30 x (before + after) x one 64 KiB piece of
        // its 1 MiB copy, 3.75 MiB, far under the 2 GB staging budget, none skipped.
        for _ in 2..30 {
            super::bind_root(1);
            let s = super::dispatch("[compute warp-test]", &[], &[], 32, 0, [1, 1, 1], Vec::new(), Vec::new()).expect("a dispatch");
            let a: super::Afters = Some((s, vec![shadow.clone()], Vec::new()));
            super::record_befores(&list, &a);
            super::record_afters(&list, a);
        }
        assert_eq!(super::READ_BACK_BYTES.load(Relaxed), 30 * 2 * 0x10000, "bytes read back for 30 dispatches");
        list.close();
        host.execute(&[&list]);
        crate::host::settle_now(2);
        let t = std::time::Instant::now();
        while super::IN_FLIGHT.load(Relaxed) > 0 && t.elapsed() < std::time::Duration::from_secs(20) {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(super::IN_FLIGHT.load(Relaxed), 0, "read-backs still in flight");
        assert_eq!(super::SKIPPED.load(Relaxed), 0, "read-backs skipped");
        if let Some(c) = super::CAPTURE.lock().unwrap().as_mut() {
            c.closed = true;
            c.writer.close().expect("closing");
        }
        let events = std::fs::read_to_string(dir.join("events.jsonl")).expect("events");
        let kind = |k: &str, seq: u64| {
            events
                .lines()
                .find(|l| l.contains(&format!("\"type\":\"{k}\"")) && l.contains(&format!("\"dispatch\":{seq},")))
                .map(str::to_owned)
        };
        for (k, seq) in [("before", seq), ("after", seq), ("before", seq2), ("after", seq2)] {
            let line = kind(k, seq).unwrap_or_else(|| panic!("no {k} event for dispatch {seq}:
{events}"));
            let pieces: Vec<&str> = line.split("\"piece_hashes\":[").nth(1).unwrap().split(']').next().unwrap().split(',').collect();
            assert_eq!(pieces.len(), 16, "{k}: one hash per 64 KiB piece");
            for (i, h) in pieces.iter().enumerate() {
                assert_eq!(i == 5, *h != "\"-\"", "{k}: piece {i} is {h}");
            }
        }
        drop(title);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn declared_ranges_give_their_pieces_and_runs() {
        let whole = 10 * 0x10000 + 100;
        // Two ranges in piece 1, one across 3..4, one in the short last piece, one empty.
        let p = super::declared_pieces(&[(0x10010, 8), (0x1ff00, 0x100), (0x3fff0, 0x20), (10 * 0x10000 + 4, 8), (0x50000, 0)], whole);
        assert_eq!(p, vec![1, 3, 4, 10]);
        assert_eq!(super::piece_runs(&p, whole), vec![(0x10000, 0x10000), (0x30000, 0x20000), (0xa0000, 100)]);
    }

    /// Only a captured dispatch opens the capture (not the frame tick or a title copy), and a
    /// WINDOW opens after A and closes at B, per list.
    #[test]
    fn opens_on_a_captured_dispatch_and_windows_follow_a_to_b() {
        let dir = std::env::temp_dir().join(format!("capsule_open_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // SAFETY: set before any of the module's OnceLocks read them, single test.
        unsafe {
            std::env::set_var("VICTORY_CAPSULE", &dir);
            std::env::set_var("VICTORY_CAPSULE_WHEN", "always");
            std::env::set_var("VICTORY_CAPSULE_WINDOW", "aaaa..bbbb,start..cccc");
        }
        super::frame_tick();
        super::title_copy("memory", 1, 0x1000, 0x2000, 16);
        assert!(!dir.join("events.jsonl").exists(), "opened by the frame tick or a copy");
        assert!(super::active(), "due, so dispatches are looked at");
        assert!(super::open_now());
        assert!(dir.join("events.jsonl").exists());
        // Windows: list 1 starts inside start..cccc; list 2 opens at aaaa until bbbb.
        assert!(super::window_step(1, "x"));
        assert!(!super::window_step(1, "cccc"), "cccc closes start..cccc only after itself");
        assert!(!super::window_step(1, "y"));
        assert!(super::window_step(2, "aaaa"), "list 2 is inside start..cccc");
        assert!(super::window_step(2, "cccc"), "start..cccc ended, but aaaa..bbbb holds it");
        assert!(super::window_step(2, "z"), "aaaa..bbbb open");
        assert!(!super::window_step(2, "bbbb"));
        assert!(!super::window_step(2, "w"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
