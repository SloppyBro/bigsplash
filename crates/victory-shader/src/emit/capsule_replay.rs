//! TOOLING_PLAN P1, minimal replay of one captured dispatch on the card (on lab's
//! `lab_replay` harness: the test host with root UAVs). Local captures only, never committed:
//! `VICTORY_CAPSULE_REPLAY=<capsule dir>;<dispatch seq>;<out dir>`.
//!
//! The capsule's state just before the dispatch (copies with the title's CPU writes applied),
//! the console program translated for a 32-lane host, its user data filled from the console
//! user-SGPR image (`dispatch.user_data`: each root constant at its RootParam SGPR). Bound:
//! - title memory by address: every captured copy as a raw UAV in the heap (index 1 + k) and
//!   the directory rebuilt from the copies (first copy covering a page wins), a faults UAV;
//! - title root CBV/SRVs from their copies; all title root UAVs over the copy that holds the
//!   first root view (the view's bias says where);
//! - title tables: each descriptor the program reads (the capsule's heap_slot events) as a raw
//!   buffer view over its copy (typed and structured views are bound raw; textures are not
//!   captured and stay null);
//! - the slot table (copy u64::MAX - 2, or zeros); indirect groups from the arguments the card
//!   read (after event of copy u64::MAX - 3), else those title memory held when recorded.
//!
//! Verdict: every copy this dispatch has an `after` event for, compared piece by piece with
//! what the replay left in it (through a table UAV, the root UAV buffer, or the by-address
//! view). Written to the out dir: `report.txt`.
use super::host::{Dispatch, Host, Root, Stride, TextureDesc, View};

/// Texture ids in capsules (`capsule_cap::texture_id`): bit 62, root slot << 32, table dword;
/// bit 61 marks the state before the dispatch.
const TEXTURE: u64 = 1 << 62;
const TEXTURE_BEFORE: u64 = 1 << 61;
/// A buffer copy's state on the card before the dispatch (`capsule_cap::BUFFER_BEFORE`).
const BUFFER_BEFORE: u64 = 1 << 60;

/// The textures of dispatch `seq` (`textures.jsonl`): id -> (description, UAV, bytes).
/// The textures of dispatch `seq` (`textures.jsonl`): id -> (description, UAV, bytes), and
/// where the before-state of each is when it was not read back for `seq` (capsule_cap reads
/// a texture a dispatch only reads once a frame): id -> (seq, id) of the latest earlier
/// read-back of the same resource.
type Textures = (std::collections::HashMap<u64, (TextureDesc, bool, u64)>, std::collections::HashMap<u64, (u64, u64)>);

fn textures_of(dir: &str, seq: u64) -> Textures {
    let mut out = std::collections::HashMap::new();
    let mut from = std::collections::HashMap::new();
    let Ok(text) = std::fs::read_to_string(format!("{dir}/textures.jsonl")) else {
        return (out, from);
    };
    // resource -> (seq, id) of its latest read-back before `seq`.
    let mut last: std::collections::HashMap<u64, (u64, u64)> = std::collections::HashMap::new();
    let mut unread: Vec<(u64, u64)> = Vec::new();
    for line in text.lines() {
        // Flat lines of numbers and booleans (written by capsule_cap): `"key":value`.
        let field = |k: &str| -> Option<&str> {
            let at = line.find(&format!("\"{k}\":"))? + k.len() + 3;
            let rest = &line[at..];
            Some(&rest[..rest.find([',', '}']).unwrap_or(rest.len())])
        };
        let n = |k: &str| field(k).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
        let at = field("seq").and_then(|v| v.parse::<u64>().ok()).unwrap_or(u64::MAX);
        // (Lines without "read" are of captures that read every texture back.)
        let read = field("read") != Some("false");
        if read && at < seq && field("resource").is_some() {
            last.insert(n("resource"), (at, n("copy")));
        }
        if at != seq {
            continue;
        }
        if !read {
            unread.push((n("copy"), n("resource")));
        }
        let desc = TextureDesc {
            dimension: n("dimension") as i32,
            format: n("format") as u32,
            width: n("width"),
            height: n("height") as u32,
            depth_or_array: n("depth_or_array") as u16,
            mips: n("mips") as u16,
        };
        out.insert(n("copy"), (desc, field("uav") == Some("true"), n("bytes")));
    }
    for (id, resource) in unread {
        if let Some(&earlier) = last.get(&resource) {
            from.insert(id, earlier);
        }
    }
    (out, from)
}
use super::lower;
use crate::native::{ResourceType, RootType};

/// A buffer view as a heap_slot event describes it (`kind`: the D3D12 view description's
/// words after `Some([`): SRV `[format, dimension, mapping, 0, first lo, first hi, elements,
/// stride, flags]`, UAV `[format, dimension, first lo, first hi, elements, stride, counter lo,
/// counter hi, flags]`. (format, stride, raw) of a buffer view; None for other kinds.
fn buffer_view(kind: &str) -> Option<(u32, u32, bool)> {
    let at = kind.find("Some([")? + 6;
    let words: Vec<u64> = kind[at..].split(']').next()?.split(',').filter_map(|w| w.trim().parse().ok()).collect();
    let uav = kind.starts_with("Uav");
    let (stride, flags) = if uav { (*words.get(5)?, *words.get(8)?) } else { (*words.get(7)?, *words.get(8)?) };
    if *words.get(1)? != 1 {
        return None; // not a buffer view
    }
    Some((*words.first()? as u32, stride as u32, flags & 1 != 0))
}

/// Bytes per element of a DXGI buffer format (the ones title views use), None if unknown.
fn format_bytes(format: u32) -> Option<u32> {
    Some(match format {
        1..=4 => 16,
        5..=8 => 12,
        9..=22 => 8,
        23..=47 => 4,
        48..=59 => 2,
        60..=65 => 1,
        _ => return None,
    })
}

fn words_of(bytes: &[u8]) -> Vec<u32> {
    let mut w: Vec<u32> = bytes
        .chunks(4)
        .map(|c| {
            let mut b = [0u8; 4];
            b[..c.len()].copy_from_slice(c);
            u32::from_le_bytes(b)
        })
        .collect();
    if w.is_empty() {
        w.push(0);
    }
    w
}

/// Copy bytes the replay itself left (chained replay): copy id -> its bytes.
type Overlay = std::collections::HashMap<u64, Vec<u8>>;

/// `<seq>`: that dispatch alone, from the captured state before it.
/// `<a>-<b>`: every dispatch with seq in [a, b], in order, chained: each starts from the
/// captured state before it with the copies earlier replayed dispatches wrote replaced by
/// what the replay left in them (CPU writes between them to those copies are lost).
/// `<a>-<b>` with `VICTORY_CAPSULE_CHAIN=0`: each from the captured state, not chained.
/// Writes `report.txt` and per dispatch `<seq>.txt`.
#[test]
fn capsule_replay_dispatch() {
    let Ok(spec) = std::env::var("VICTORY_CAPSULE_REPLAY") else { return };
    let parts: Vec<&str> = spec.split(';').collect();
    let (dir, which, out) = (parts[0], parts[1], parts[2]);
    std::fs::create_dir_all(out).expect("out dir");
    let cap = capsule::Capsule::open(dir).expect("capsule");
    let events = cap.read_events().expect("events");
    let (from, to) = match which.split_once('-') {
        Some((a, b)) => (a.parse::<u64>().expect("from"), b.parse::<u64>().expect("to")),
        None => {
            let s = which.parse::<u64>().expect("seq");
            (s, s)
        }
    };
    let chain = std::env::var_os("VICTORY_CAPSULE_CHAIN").is_none_or(|v| v != "0");
    let seqs: Vec<u64> = events
        .iter()
        .filter(|r| (from..=to).contains(&r.seq) && matches!(r.ev, capsule::Event::Dispatch { .. }))
        .map(|r| r.seq)
        .collect();
    let mut overlay = Overlay::new();
    let mut all = String::new();
    let mut last = String::new();
    let mut first_bad = None;
    // The capsule's state, carried forward event by event (rebuilt from event 0 for every
    // dispatch, cap3d's 100 dispatches took 16 minutes, most of it here).
    let mut state = capsule::State::new(cap.store.clone());
    let mut applied = 0;
    for seq in &seqs {
        while applied < events.len() && events[applied].seq < *seq {
            state.apply(&events[applied]).expect("state");
            applied += 1;
        }
        let report = replay_one(dir, &state, &events, *seq, &mut overlay);
        // One file per dispatch, also for a single one (capsule_check.sh reads `<seq>.txt`).
        std::fs::write(format!("{out}/{seq}.txt"), &report).unwrap();
        let verdict = report.lines().find(|l| l.starts_with("verdict")).unwrap_or("verdict: none").to_owned();
        if first_bad.is_none() && verdict.contains(" differ") && !verdict.contains(" 0 differ") {
            first_bad = Some(*seq);
        }
        all.push_str(&format!("seq {seq} {} | {verdict}
", report.lines().next().unwrap_or("")));
        if !chain {
            overlay.clear();
        }
        last = report;
    }
    if from != to {
        all.push_str(&format!("first divergent dispatch: {}
", first_bad.map_or("none".into(), |s| s.to_string())));
    } else {
        all = last;
    }
    std::fs::write(format!("{out}/report.txt"), &all).unwrap();
    eprintln!("{all}");
}

fn replay_one(dir: &str, state: &capsule::State, events: &[capsule::Record], seq: u64, overlay: &mut Overlay) -> String {
    // The card's copies just before this dispatch (`after` events of id | BUFFER_BEFORE,
    // local/capture after 47c1986): what earlier, uncaptured work of the list left in them.
    let card_before: std::collections::HashMap<u64, Vec<u8>> = events
        .iter()
        .filter_map(|r| match &r.ev {
            capsule::Event::Before { dispatch, copy, piece_hashes } if *dispatch == seq => {
                let id = *copy;
                let len = state.copies.get(&id)?.len as usize;
                let mut b = Vec::with_capacity(len);
                for (k, h) in piece_hashes.iter().enumerate() {
                    let n = (len - k * 0x10000).min(0x10000);
                    b.extend(match h.as_str() {
                        "0" => vec![0; n],
                        "-" | "" => state.copy_read(id, (k * 0x10000) as u64, n as u64).unwrap_or_else(|_| vec![0; n]),
                        h => state.store.get(h).unwrap_or_else(|_| vec![0; n]),
                    });
                }
                Some((id, b))
            }
            _ => None,
        })
        .collect();
    // A copy's bytes as this replay sees them: the replay's own (chained), else the card's just
    // before the dispatch, else the capture's.
    let bytes = |id: u64| -> Vec<u8> {
        overlay
            .get(&id)
            .or_else(|| card_before.get(&id))
            .cloned()
            .unwrap_or_else(|| state.copy_bytes(id).unwrap_or_default())
    };
    let read = |id: u64, off: u64, len: u64| -> Vec<u8> {
        let b = bytes(id);
        b.get(off as usize..(off + len).min(b.len() as u64) as usize).map(<[u8]>::to_vec).unwrap_or_default()
    };
    let rec = events.iter().find(|r| r.seq == seq).expect("no event at that seq").clone();
    let capsule::Event::Dispatch { pipeline, groups, indirect, user_data, root_views, .. } = rec.ev else {
        panic!("seq {seq} is not a dispatch");
    };
    let info = state.pipelines.get(&pipeline).expect("pipeline");
    let container = state.store.get(&info.console).expect("container blob");
    let afters: Vec<(u64, Vec<String>)> = events
        .iter()
        .filter_map(|r| match &r.ev {
            capsule::Event::After { dispatch, copy, piece_hashes } if *dispatch == seq => Some((*copy, piece_hashes.clone())),
            // (Textures by their tagged ids, as textures.jsonl names them.)
            capsule::Event::Texture { dispatch, texture, before, piece_hashes } if *dispatch == seq => {
                Some((texture | if *before { TEXTURE_BEFORE } else { 0 }, piece_hashes.clone()))
            }
            _ => None,
        })
        .collect();
    let piece = |h: &str, len: usize| -> Option<Vec<u8>> {
        match h {
            "0" => Some(vec![0; len]),
            "-" | "" => None,
            h => state.store.get(h).ok(),
        }
    };
    // The textures it reads, as they were before it (whole, in footprint layout).
    let (textures, earlier) = textures_of(dir, seq);
    let texture_before: std::collections::HashMap<u64, Vec<u8>> = textures
        .iter()
        .filter_map(|(id, (_, _, total))| {
            let hashes = match afters.iter().find(|a| a.0 == id | TEXTURE_BEFORE) {
                Some(a) => a.1.clone(),
                // Not read back for this dispatch: the resource's latest earlier read-back.
                None => {
                    let &(at, was) = earlier.get(id)?;
                    events.iter().find_map(|r| match &r.ev {
                        capsule::Event::Texture { dispatch, texture, before: true, piece_hashes } if *dispatch == at && *texture == was => {
                            Some(piece_hashes.clone())
                        }
                        _ => None,
                    })?
                }
            };
            let mut b = Vec::with_capacity(*total as usize);
            for (k, h) in hashes.iter().enumerate() {
                let len = (*total as usize - k * 0x10000).min(0x10000);
                b.extend(piece(h, len).unwrap_or_else(|| vec![0; len]));
            }
            Some((*id, b))
        })
        .collect();

    // Groups: direct, or the indirect arguments (as the card read them when captured).
    let groups = groups.unwrap_or_else(|| {
        let args = afters
            .iter()
            .find(|a| a.0 == u64::MAX - 3)
            .and_then(|a| a.1.first().and_then(|h| piece(h, 12)))
            .or_else(|| indirect.as_ref().and_then(|h| state.store.get(h).ok()))
            .unwrap_or_default();
        let w = words_of(&args);
        [w[0], *w.get(1).unwrap_or(&1), *w.get(2).unwrap_or(&1)]
    });

    // The console layout: RootParam slot -> its first user-data SGPR.
    let part = crate::Container::parse(&container).expect("container");
    let native = crate::native_programs(part.part(crate::FourCC::DXIL).or(part.part(crate::FourCC::ACCC)).expect("DXIL or ACCC part").data)
        .expect("native")
        .into_iter()
        .next()
        .expect("program");
    let sgpr_of = |slot: u8| native.layout.iter().find(|r| r.slot == slot).map(|r| r.user_data as usize);
    let copy_of = |va: u64| {
        state
            .copies
            .values()
            .filter(|c| c.va <= va && va < c.va + c.len && c.id < u64::MAX - 8)
            // Of copies that overlap (a 4 MiB block and an 88-byte counter copy inside it),
            // the one this dispatch has after events for, then the newest.
            .max_by_key(|c| (afters.iter().any(|a| a.0 == c.id), c.created_seq))
    };

    // Each root view: the copy holding it and its bias in that copy (one root UAV buffer per copy).
    let root_at = |slot: u8| -> Option<(u64, u32)> {
        let &(_, _, va) = root_views.iter().find(|v| v.0 == u32::from(slot))?;
        copy_of(va).map(|c| (c.id, (va - c.va) as u32))
    };

    let was = lower::TEST_HOST_WAVE.replace(Some(32));
    let shader = super::translate(&container);
    lower::TEST_HOST_WAVE.set(was);
    let shader = shader.expect("translation");

    // The heap: null, the by-address copies, then one run per title table.
    let ids: Vec<u64> = state.copies.keys().copied().filter(|id| *id < u64::MAX - 8).collect();
    let copy_words: Vec<Vec<u32>> = ids.iter().map(|id| words_of(&bytes(*id))).collect();
    let mut table_words: Vec<(u8, u32, ResourceType, Option<(u64, u64, u64)>, Vec<u32>)> = Vec::new();
    // Typed or structured buffer views by (slot, dword): (format, stride).
    let mut view_shape: std::collections::HashMap<(u8, u32), (u32, u32)> = std::collections::HashMap::new();
    for u in native.used.iter().filter(|u| u.root == RootType::Table) {
        // (copy, offset in it, bytes) of the buffer this descriptor views.
        let at = state.heap.get(&(u32::from(u.slot), u.table_offset_dwords));
        if let Some((format, stride, false)) = at.and_then(|h| buffer_view(&h.kind))
            && (format != 0 || stride != 0)
        {
            view_shape.insert((u.slot, u.table_offset_dwords), (format, stride));
        }
        let range = at.and_then(|h| {
            let len = u64::from(h.desc.first().copied().unwrap_or(0)) | u64::from(h.desc.get(1).copied().unwrap_or(0)) << 32;
            copy_of(h.title_va).map(|c| (c.id, h.title_va - c.va, len.min(c.va + c.len - h.title_va)))
        });
        let mut data = range.map_or(vec![0], |(id, off, len)| words_of(&read(id, off, len.max(4))));
        // A constant buffer view (`Constant(address, bytes)`): its bytes from title memory as
        // the capsule holds it (cap3d 546's cb3 thresholds and counts; bound as zeros before,
        // every thread left at its first count test and the dispatch wrote nothing).
        if range.is_none()
            && let Some(h) = at
            && let Some(rest) = h.kind.split("Constant(").nth(1)
        {
            let nums: Vec<u64> = rest.split(')').next().unwrap_or("").split(',').filter_map(|w| w.trim().parse().ok()).collect();
            if let [va, len] = nums[..]
                && let Ok(b) = state.guest_read(va, len.max(4))
            {
                data = words_of(&b);
            }
        }
        table_words.push((u.slot, u.table_offset_dwords, u.kind, range, data));
    }
    let first_table = 1 + ids.len() as u32;
    let mut table_base: Vec<(u8, u32)> = Vec::new();
    let mut table_len: Vec<(u8, u32)> = Vec::new();
    for (slot, off, ..) in &table_words {
        let n = off / 8 + 1;
        match table_len.iter_mut().find(|t| t.0 == *slot) {
            Some(t) => t.1 = t.1.max(n),
            None => table_len.push((*slot, n)),
        }
    }
    let mut next = first_table;
    for (slot, n) in &table_len {
        table_base.push((*slot, next));
        next += n;
    }
    let mut views: Vec<View> = vec![View::RawUav(1)];
    views.extend(copy_words.iter().map(|d| View::RawUavInit(d)));
    // Which heap UAV result is which (heap index -> (copy, offset)) for the verdict.
    // (Result index = position: the null view first, then the copies at 1 + k.)
    let mut uav_at: Vec<(usize, Option<(u64, u64)>)> = vec![(0, None)];
    for k in 0..ids.len() {
        uav_at.push((1 + k, Some((ids[k], 0))));
    }
    for (slot, n) in &table_len {
        let base = table_base.iter().find(|t| t.0 == *slot).unwrap().1;
        for i in 0..*n {
            let entry = table_words.iter().find(|t| t.0 == *slot && t.1 / 8 == i);
            let index = (base + i) as usize;
            let tex = entry.and_then(|e| {
                let id = TEXTURE | u64::from(e.0) << 32 | u64::from(e.1);
                textures.get(&id).map(|t| (id, t))
            });
            if let Some((id, (desc, uav, _))) = tex {
                views.push(View::Captured { desc: *desc, uav: *uav, data: texture_before.get(&id).map_or(&[][..], |b| &b[..]) });
                if *uav {
                    uav_at.push((index, Some((id, 0))));
                }
                continue;
            }
            match entry {
                Some((slot, off, ResourceType::Uav, range, data)) => {
                    // Typed views as typed UAVs: the program's typed stores and atomics go
                    // through a typed descriptor (a raw one there wrote nothing: cap3d 546).
                    match view_shape.get(&(*slot, *off)).and_then(|&(f, _)| Some((f, format_bytes(f)?))) {
                        Some((format, elem)) => views.push(View::TypedUavInit {
                            data,
                            format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT(format as i32),
                            elem,
                        }),
                        None => views.push(View::RawUavInit(data)),
                    }
                    uav_at.push((index, range.map(|(id, off, _)| (id, off))));
                }
                Some((_, _, ResourceType::Cbv, _, data)) => views.push(View::Cbv(data)),
                Some((slot, off, _, _, data)) => {
                    let stride = match view_shape.get(&(*slot, *off)) {
                        Some(&(f, _)) if f != 0 => format_bytes(f).map_or(Stride::Raw, |b| {
                            Stride::Format(windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT(f as i32), b)
                        }),
                        Some(&(_, s)) if s != 0 => Stride::Structured(s),
                        _ => Stride::Raw,
                    };
                    views.push(View::Buffer { data, stride })
                }
                None => {
                    views.push(View::RawUav(1));
                    uav_at.push((index, None));
                }
            }
        }
    }

    // DispatchX with USE_THREAD_DIMENSIONS (host_bindings.jsonl): x counts threads.
    let thread_limit = std::fs::read_to_string(format!("{dir}/host_bindings.jsonl"))
        .ok()
        .and_then(|text| {
            let key = format!("\"seq\":{seq},");
            let line = text.lines().find(|l| l.contains(&key))?.to_owned();
            if !line.contains("\"threads\":true") {
                return None;
            }
            let at = line.find("\"dispatch_x\":[")? + 14;
            line[at..].split([',', ']']).next()?.trim().parse::<u32>().ok()
        })
        .unwrap_or(u32::MAX);
    let mut ud = vec![0u32; shader.user_data_dwords().max(1) as usize];
    for u in &shader.user_data {
        let v = match u.root {
            // Captures before 37ca349 (cap1) hold the root constants alone.
            RootType::Constants if std::env::var_os("VICTORY_CAPSULE_OLD").is_some() => {
                user_data.get(u.dword as usize).copied().unwrap_or(0)
            }
            RootType::Constants => sgpr_of(u.slot).and_then(|at| user_data.get(at + u.dword as usize)).copied().unwrap_or(0),
            // A table's first heap index.
            RootType::Table => table_base.iter().find(|t| t.0 == u.slot).map_or(0, |t| t.1),
            RootType::Other(super::shader::USER_VIEW_BIAS) => root_at(u.slot).map_or(0, |r| r.1),
            // The heap run of copies starts at index 0 (null view), copy k at 1 + k.
            RootType::Other(super::shader::USER_MEMORY_BASE) => 0,
            // USER_THREAD_LIMIT (local/thread-limit): a DispatchX thread count, else no limit.
            RootType::Other(0x104) => thread_limit,
            _ => 0,
        };
        ud[u.index as usize] = v;
    }
    let host = Host::new(false).expect("device");
    let (root, pso) = host.compute_pipeline(&shader).expect("pipeline");

    let mut directory = vec![0u32; super::shader::MEMORY_PAGES as usize * 2];
    for (k, id) in ids.iter().enumerate() {
        let c = &state.copies[id];
        let mut at = c.va.next_multiple_of(0x10000);
        while at + 0x10000 <= c.va + c.len {
            let page = (at >> 16) as usize;
            if page + 1 < super::shader::MEMORY_PAGES as usize && directory[page * 2] == 0 {
                directory[page * 2] = k as u32 + 1;
                directory[page * 2 + 1] = (at - c.va) as u32;
            }
            at += 0x10000;
        }
    }
    let mut roots = vec![(0, Root::Constants(ud))];
    let view_data = |slot: u8, cbv: bool| -> Vec<u32> {
        let Some(&(_, _, va)) = root_views.iter().find(|v| v.0 == u32::from(slot)) else {
            return vec![0; 16];
        };
        let Some(c) = copy_of(va) else {
            return vec![0; 16];
        };
        let len = if cbv { (c.va + c.len - va).min(64 << 10) } else { c.va + c.len - va };
        words_of(&read(c.id, va - c.va, len))
    };
    for (k, slot) in shader.root_cbvs.iter().enumerate() {
        roots.push((1 + k as u32, Root::View { srv: false, data: view_data(*slot, true) }));
    }
    for (k, slot) in shader.root_srvs.iter().enumerate() {
        let param = 1 + shader.root_cbvs.len() as u32 + k as u32;
        let data = if *slot == super::SLOT_MEMORY {
            directory.clone()
        } else if *slot == super::shader::SLOT_STRIDES {
            // The slot table as captured (copy u64::MAX - 2), else zeros (no strides).
            words_of(&state.copy_bytes(u64::MAX - 2).unwrap_or_else(|_| vec![0; super::shader::SLOT_STRIDES_COUNT as usize * 4]))
        } else {
            view_data(*slot, false)
        };
        roots.push((param, Root::View { srv: true, data }));
    }
    // (copy, root param, result index) of each root UAV buffer.
    let mut root_bufs: Vec<(Option<u64>, u32, usize)> = Vec::new();
    let root_span = root_views
        .iter()
        .filter_map(|&(_, _, va)| copy_of(va).map(|c| c.len as usize / 4))
        .max()
        .unwrap_or(0)
        .max(1 << 20);
    let mut uav_count = uav_at.len();
    for (k, slot) in shader.root_uavs.iter().enumerate() {
        let param = 1 + shader.root_cbvs.len() as u32 + shader.root_srvs.len() as u32 + k as u32;
        if *slot == super::SLOT_FAULTS {
            roots.push((param, Root::Uav { data: vec![0; super::shader::MEMORY_FAULTS as usize], same: None }));
            uav_count += 1;
            continue;
        }
        let id = root_at(*slot).map(|r| r.0);
        match root_bufs.iter().find(|b| b.0 == id && id.is_some()) {
            Some(b) => roots.push((param, Root::Uav { data: Vec::new(), same: Some(b.1) })),
            None => {
                // Root descriptors have no bounds: pad every buffer to the largest root-view
                // copy (a view past its own copy's end then lands in zeros, not off the card).
                let mut data = id.map_or(vec![0; 16], |id| words_of(&bytes(id)));
                data.resize(data.len().max(root_span), 0);
                roots.push((param, Root::Uav { data, same: None }));
                root_bufs.push((id, param, uav_count));
                uav_count += 1;
            }
        }
    }
    let result = host
        .dispatch(&root, &pso, &Dispatch { roots, views: &views, samplers: &[], groups })
        .expect("dispatch");
    // Heap UAVs come back in heap order (counting only UAVs), then the root UAVs.
    let bytes_of = |i: usize| -> Vec<u8> { result.get(i).map(|w| w.iter().flat_map(|x| x.to_le_bytes()).collect()).unwrap_or_default() };
    let mut report = format!(
        "pipeline {pipeline} seq {seq} groups {groups:?} root views {} table descriptors {} afters {}\n",
        root_views.len(),
        table_words.len(),
        afters.len()
    );
    // Each table descriptor: where its buffer lies (copy, offset, bytes) and how it is viewed.
    for (slot, off, kind, range, data) in &table_words {
        let shape = view_shape.get(&(*slot, *off));
        let heap_kind = state.heap.get(&(u32::from(*slot), *off)).map_or("-", |h| h.kind.as_str());
        report.push_str(&format!(
            "table t{slot}+{off}: {kind:?} range {range:x?} dwords {} shape {shape:?} ({})
",
            data.len(),
            heap_kind.chars().take(90).collect::<String>()
        ));
    }
    // The replay's view of a copy after the dispatch: a table UAV over it, else the root UAV
    // buffer if it is that copy, else its by-address view.
    let heap_uavs: Vec<&(usize, Option<(u64, u64)>)> = uav_at.iter().collect();
    // Small table UAVs (counters): before, the replay's result and the game's after, in dwords.
    for (n, (_, at)) in uav_at.iter().enumerate() {
        let Some((id, off)) = at else { continue };
        let Some(t) = table_words.iter().find(|t| t.2 == ResourceType::Uav && t.3.is_some_and(|r| r.0 == *id && r.1 == *off)) else {
            continue;
        };
        if t.4.len() > 64 || n <= ids.len() {
            continue;
        }
        let ours = words_of(&bytes_of(n));
        let game = afters.iter().find(|a| a.0 == *id).and_then(|a| {
            let k = (*off >> 16) as usize;
            let lo = (*off & 0xFFFF) as usize;
            let len = state.copies.get(id).map_or(0, |c| c.len as usize);
            let p = piece(a.1.get(k)?, (len - (k << 16)).min(0x10000))?;
            Some(words_of(p.get(lo..lo + t.4.len() * 4)?))
        });
        report.push_str(&format!(
            "small UAV t{}+{}: before {:?}\n  replay {:?}\n  game   {:?}\n",
            t.0,
            t.1,
            t.4,
            &ours[..ours.len().min(t.4.len())],
            game
        ));
    }
    // Each differing piece by what changed it, from its state before the dispatch (B), the
    // replay's (R) and the game's after it (G): `wrong` both changed it and differ, `missed`
    // the game changed it and the replay did not (a write the replay lacks, or other work of
    // the game's between the capture of B and G), `extra` the replay wrote it and the game
    // left it as it was.
    let (mut same, mut differ, mut unknown) = (0, 0, 0);
    let (mut wrong, mut missed, mut extra) = (0, 0, 0);
    for (copy, hashes) in afters.iter().filter(|a| a.0 < u64::MAX - 8 && a.0 & (TEXTURE_BEFORE | BUFFER_BEFORE) == 0) {
        let len = state.copies.get(copy).map_or_else(|| textures.get(copy).map_or(0, |t| t.2), |c| c.len) as usize;
        let before: Vec<u8> = if *copy & TEXTURE != 0 { texture_before.get(copy).cloned().unwrap_or_default() } else { bytes(*copy) };
        let mut ours = vec![None::<u8>; len];
        let mut put = |off: usize, bytes: &[u8]| {
            for (i, b) in bytes.iter().enumerate() {
                if off + i < ours.len() {
                    ours[off + i] = Some(*b);
                }
            }
        };
        if let Some(k) = ids.iter().position(|i| i == copy) {
            put(0, &bytes_of(k + 1));
        }
        for (id, _, i) in &root_bufs {
            if *id == Some(*copy) {
                put(0, &bytes_of(*i));
            }
        }
        for (n, (_, at)) in heap_uavs.iter().enumerate() {
            if let Some((id, off)) = at
                && id == copy
                && n > ids.len()
            {
                put(*off as usize, &bytes_of(n));
            }
        }
        for (k, h) in hashes.iter().enumerate() {
            let lo = k << 16;
            let hi = ((k + 1) << 16).min(len);
            let Some(theirs) = piece(h, hi - lo) else {
                unknown += 1;
                continue;
            };
            let mut bad = None;
            for i in lo..hi {
                if let Some(b) = ours[i]
                    && b != theirs[i - lo]
                {
                    bad = Some(i);
                    break;
                }
            }
            match bad {
                None => same += 1,
                Some(i) => {
                    differ += 1;
                    let b = before.get(lo..hi);
                    let game_changed = b.is_none_or(|b| b != &theirs[..hi - lo]);
                    let replay_changed = (lo..hi).any(|j| ours[j].is_some_and(|o| before.get(j) != Some(&o)));
                    let kind = match (replay_changed, game_changed) {
                        (true, true) => {
                            wrong += 1;
                            "wrong"
                        }
                        (false, _) => {
                            missed += 1;
                            "missed"
                        }
                        (true, false) => {
                            extra += 1;
                            "extra"
                        }
                    };
                    if differ <= 20 || (kind == "wrong" && wrong <= 20) {
                        let va = state.copies.get(copy).map_or(0, |c| c.va);
                        report.push_str(&format!("differs from in-game ({kind}): copy {copy:#x} piece {:#x} first byte {:#x}\n", va + lo as u64, va + i as u64));
                    }
                }
            }
        }
    }
    if let Some(a) = afters.iter().find(|a| a.0 == u64::MAX - 3) {
        let args = a.1.first().and_then(|h| piece(h, 12)).unwrap_or_default();
        report.push_str(&format!("indirect arguments the card read: {:?}\n", words_of(&args)));
    }
    report.push_str(&format!(
        "verdict: {same} pieces equal the in-game after-state, {differ} differ (wrong {wrong}, missed {missed}, extra {extra}), {unknown} unknown\n"
    ));
    // What the replay left: into the overlay for the dispatches after this one.
    let mut left: Overlay = Overlay::new();
    for (k, id) in ids.iter().enumerate() {
        let now = bytes_of(k + 1);
        let len = state.copies.get(id).map_or(0, |c| c.len) as usize;
        if now.len() >= len && now[..len] != bytes(*id)[..] {
            left.insert(*id, now[..len].to_vec());
        }
    }
    for (id, _, i) in &root_bufs {
        if let Some(id) = id {
            let len = state.copies.get(id).map_or(0, |c| c.len) as usize;
            let now = bytes_of(*i);
            if now.len() >= len && now[..len] != bytes(*id)[..] {
                left.insert(*id, now[..len].to_vec());
            }
        }
    }
    for (n, (_, at)) in uav_at.iter().enumerate() {
        if let Some((id, off)) = at
            && n > ids.len()
        {
            let now = bytes_of(n);
            let mut whole = left.remove(id).unwrap_or_else(|| bytes(*id));
            let off = *off as usize;
            let end = (off + now.len()).min(whole.len());
            if off < end && whole[off..end] != now[..end - off] {
                whole[off..end].copy_from_slice(&now[..end - off]);
                left.insert(*id, whole);
            }
        }
    }
    report.push_str(&format!("copies written by the replay: {}
", left.len()));
    // (Texture ids name a descriptor of this dispatch only: not carried on.)
    overlay.extend(left.into_iter().filter(|(id, _)| id & TEXTURE == 0));
    report
}
