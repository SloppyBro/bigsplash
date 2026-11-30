//! Which host lists the card began and finished, for the report of a
//! removed device (`VICTORY_LIST_TRAIL`, on unless 0; every build).
//!
//! Device-removed data (`VICTORY_D3D12_DRED`) names the list a hang stopped
//! in, but only in diagnostics builds and with breadcrumbs on from the start,
//! which costs every list. Here each list of ours (the ones a recording or a
//! submission makes, [`crate::host::HostList`]) gets a number when it is
//! opened, and the card writes that number into one word of a read-back
//! buffer when it begins the list (`WriteBufferImmediate`, marker in) and
//! into another when it has finished all of it (marker out). The buffer is
//! the PC's memory and stays readable after the device is gone, so the
//! report says which lists the card was inside when it stopped, which it
//! finished last, and what those lists bind (noted when they close).
//! Two writes a list, about 200 lists a frame.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
use windows::core::Interface;

/// Lists kept track of at once (a ring); a number's slot is `number % SLOTS`.
const SLOTS: usize = 8192;

/// Whether it is on: `VICTORY_LIST_TRAIL=0` turns it off.
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_LIST_TRAIL").is_none_or(|v| v != "0"))
}

struct Trail {
    /// Two words a slot: the number of the last list begun there and of the
    /// last one finished.
    buffer: ID3D12Resource,
    at: u64,
    words: *const u32,
}

// SAFETY: the mapped pointer is only read; the buffer is the runtime's.
unsafe impl Send for Trail {}
// SAFETY: as above.
unsafe impl Sync for Trail {}

static TRAIL: OnceLock<Option<Trail>> = OnceLock::new();
/// Numbers given (the first list is 1).
static NUMBER: AtomicU32 = AtomicU32::new(0);

/// What a list was when it closed: its number, the frame, and the
/// pipelines it binds.
struct Closed {
    number: u32,
    frame: u64,
    pipelines: Arc<Mutex<BTreeSet<String>>>,
    lists_in_flight: u32,
}

static CLOSED: Mutex<Vec<Option<Closed>>> = Mutex::new(Vec::new());

fn trail(list: &ID3D12GraphicsCommandList) -> Option<&'static Trail> {
    TRAIL
        .get_or_init(|| {
            // SAFETY: plain object creation on the list's device; the
            // read-back buffer stays mapped for the process's life.
            let made = unsafe {
                (|| -> windows::core::Result<Trail> {
                    let mut device: Option<ID3D12Device> = None;
                    list.GetDevice(&mut device)?;
                    let device = device.ok_or_else(windows::core::Error::empty)?;
                    let mut made: Option<ID3D12Resource> = None;
                    device.CreateCommittedResource(
                        &D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() },
                        D3D12_HEAP_FLAG_NONE,
                        &D3D12_RESOURCE_DESC {
                            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                            Width: (SLOTS * 8) as u64,
                            Height: 1,
                            DepthOrArraySize: 1,
                            MipLevels: 1,
                            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                            ..Default::default()
                        },
                        D3D12_RESOURCE_STATE_COPY_DEST,
                        None,
                        &mut made,
                    )?;
                    let buffer = made.ok_or_else(windows::core::Error::empty)?;
                    let _ = buffer.SetName(windows::core::w!("victory list trail"));
                    let mut words = std::ptr::null_mut();
                    buffer.Map(0, None, Some(&mut words))?;
                    Ok(Trail { at: buffer.GetGPUVirtualAddress(), buffer, words: words.cast() })
                })()
            };
            match made {
                Ok(t) => {
                    tracing::info!(slots = SLOTS, "list trail on (VICTORY_LIST_TRAIL): a removed device names the lists the card was in");
                    Some(t)
                }
                Err(e) => {
                    tracing::warn!(error = %e, "no list trail");
                    None
                }
            }
        })
        .as_ref()
}

fn write(list: &ID3D12GraphicsCommandList, at: u64, value: u32, mode: D3D12_WRITEBUFFERIMMEDIATE_MODE) {
    let Ok(list2) = list.cast::<ID3D12GraphicsCommandList2>() else {
        return;
    };
    let word = [D3D12_WRITEBUFFERIMMEDIATE_PARAMETER { Dest: at, Value: value }];
    // SAFETY: an open list; the buffer lives for the process and is always
    // in the copy-destination state (a read-back buffer).
    unsafe { list2.WriteBufferImmediate(1, word.as_ptr(), Some([mode].as_ptr())) };
}

/// The list, just opened, begins: its number (0: no trail).
pub(crate) fn begin(list: &ID3D12GraphicsCommandList) -> u32 {
    if !on() {
        return 0;
    }
    let Some(t) = trail(list) else { return 0 };
    let number = NUMBER.fetch_add(1, Ordering::Relaxed).wrapping_add(1).max(1);
    let slot = (number as usize % SLOTS) as u64;
    write(list, t.at + slot * 8, number, D3D12_WRITEBUFFERIMMEDIATE_MODE_MARKER_IN);
    number
}

/// The list `number` is about to close: the card notes when all of it is
/// done, and we what it binds.
pub(crate) fn end(list: &ID3D12GraphicsCommandList, number: u32, pipelines: &Arc<Mutex<BTreeSet<String>>>) {
    if number == 0 {
        return;
    }
    let Some(t) = TRAIL.get().and_then(Option::as_ref) else { return };
    let slot = number as usize % SLOTS;
    write(list, t.at + slot as u64 * 8 + 4, number, D3D12_WRITEBUFFERIMMEDIATE_MODE_MARKER_OUT);
    let mut closed = CLOSED.lock().unwrap_or_else(|e| e.into_inner());
    if closed.is_empty() {
        closed.resize_with(SLOTS, || None);
    }
    closed[slot] = Some(Closed {
        number,
        frame: crate::frame::current(),
        pipelines: pipelines.clone(),
        lists_in_flight: NUMBER.load(Ordering::Relaxed).wrapping_sub(number),
    });
}

/// For the report of a removed device: the lists the card began and did
/// not finish, newest first, with what they bind; the last it finished.
pub(crate) fn at_loss() -> String {
    let Some(t) = TRAIL.get().and_then(Option::as_ref) else {
        return String::new();
    };
    let newest = NUMBER.load(Ordering::Relaxed);
    let oldest = newest.saturating_sub(SLOTS as u32 - 1).max(1);
    let read = |k: usize| -> u32 {
        // SAFETY: inside the mapped buffer; the card may still write.
        unsafe { std::ptr::read_volatile(t.words.add(k)) }
    };
    let mut inside = Vec::new();
    let mut finished_last = 0u32;
    let mut begun_last = 0u32;
    for number in oldest..=newest {
        let slot = number as usize % SLOTS;
        let (begun, done) = (read(2 * slot), read(2 * slot + 1));
        if begun == number {
            begun_last = begun_last.max(number);
            if done == number {
                finished_last = finished_last.max(number);
            } else {
                inside.push(number);
            }
        }
    }
    let closed = CLOSED.lock().unwrap_or_else(|e| e.into_inner());
    let describe = |number: u32| -> String {
        match closed.get(number as usize % SLOTS).and_then(Option::as_ref) {
            Some(c) if c.number == number => {
                let pipelines = c.pipelines.lock().unwrap_or_else(|e| e.into_inner());
                let names: Vec<&String> = pipelines.iter().take(6).collect();
                format!(
                    "list {number} (closed in frame {}, {} lists opened after it then; {} pipelines {names:?})",
                    c.frame,
                    c.lists_in_flight,
                    pipelines.len()
                )
            }
            _ => format!("list {number} (not closed, or its note was reused)"),
        }
    };
    let mut text = format!(
        "; list trail: lists opened up to {newest}, the card began up to {begun_last}, finished all of {finished_last}"
    );
    if inside.is_empty() {
        text.push_str(", inside none");
    } else {
        let n = inside.len();
        inside.reverse();
        let named: Vec<String> = inside.iter().take(4).map(|&k| describe(k)).collect();
        text.push_str(&format!(", inside {n} (newest first): {}", named.join("; ")));
    }
    let _ = &t.buffer;
    text
}
