//! Process-wide state the implementations need.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

static MAIN_IMAGE_BASE: AtomicUsize = AtomicUsize::new(0);

/// Records where the title's main image is mapped. The title expects
/// `GetModuleHandle(NULL)` and friends to return this, not our own exe.
pub fn set_main_image(base: usize) {
    MAIN_IMAGE_BASE.store(base, Ordering::Release);
    crate::image_watch::start(base);
}

pub fn main_image() -> Option<usize> {
    match MAIN_IMAGE_BASE.load(Ordering::Acquire) {
        0 => None,
        base => Some(base),
    }
}

/// The title's hang watchdog (build b99f876b74d4a77f, the 1.0.2.1 exe): a
/// thread (exe+2215a60) wakes every second and, after 30 s with no main-loop
/// heartbeat (exe+22159f0 stores the time at exe+71b6338), calls its hang
/// callback (exe+23cf620), which writes 0x4d8bd421 to address 0 on purpose.
/// A long stall of ours (a capture writing gigabytes, a frame shot, running
/// out of card memory) then ends the run as "write 0x0: nothing mapped
/// there" at exe+23cf683 (cap3f, capb2, capb1, nc1). The title stops the
/// watchdog itself at shutdown by setting the byte at exe+71b6340 to 1
/// (exe+22161b0); the thread checks it every second and returns.
const WATCHDOG_BUILD: &str = "b99f876b74d4a77f";
const WATCHDOG_STOP_RVA: usize = 0x71b6340;

/// Debugging aids on the title's main image, before its code runs:
///
/// * The title's hang watchdog is stopped (see [`WATCHDOG_BUILD`]), as its
///   own shutdown does; only for that build. Unset or `0`: stopped (the play
///   launchers' `0` is a default since 11-30); any other value (`1`): left to run.
/// * `VICTORY_TITLE_POKE=<rva>=<hex bytes>[,...]` (e.g. `71b6340=01`)
///   writes bytes into the image (any build: the RVAs are the build's).
///
/// `hash` is the original file's BLAKE3 (hex); `size` the image's size.
/// Each write is logged with the bytes before and after.
pub fn poke_title(base: usize, size: usize, hash: &str) {
    let mut pokes: Vec<(usize, Vec<u8>)> = Vec::new();
    let watchdog = std::env::var_os("VICTORY_TITLE_WATCHDOG");
    if watchdog.as_ref().is_none_or(|v| v == "0") {
        if hash.starts_with(WATCHDOG_BUILD) {
            pokes.push((WATCHDOG_STOP_RVA, vec![1]));
        } else if watchdog.is_some() {
            tracing::warn!(
                hash,
                "VICTORY_TITLE_WATCHDOG=0: not the build whose watchdog we know; left alone"
            );
        }
    }
    for entry in std::env::var("VICTORY_TITLE_POKE")
        .unwrap_or_default()
        .split(',')
    {
        let Some((rva, bytes)) = entry.trim().split_once('=') else {
            continue;
        };
        let rva = usize::from_str_radix(rva.trim().trim_start_matches("0x"), 16);
        let hex = bytes.trim();
        let bytes: Option<Vec<u8>> = (0..hex.len() / 2)
            .map(|i| u8::from_str_radix(hex.get(2 * i..2 * i + 2)?, 16).ok())
            .collect();
        match (rva, bytes) {
            (Ok(rva), Some(bytes)) if !bytes.is_empty() && hex.len() % 2 == 0 => {
                pokes.push((rva, bytes))
            }
            _ => tracing::warn!(
                entry,
                "VICTORY_TITLE_POKE: not <hex rva>=<hex bytes>; skipped"
            ),
        }
    }
    for (rva, bytes) in pokes {
        if rva.checked_add(bytes.len()).is_none_or(|end| end > size) {
            tracing::warn!(
                rva = format_args!("{rva:#x}"),
                size,
                "title poke outside the image; skipped"
            );
            continue;
        }
        let at = base + rva;
        if let Some(before) = write_image(at, &bytes) {
            tracing::info!(
                rva = format_args!("{rva:#x}"),
                before = format_args!("{before:02x?}"),
                after = format_args!("{bytes:02x?}"),
                "title image poked"
            );
        } else {
            tracing::warn!(
                rva = format_args!("{rva:#x}"),
                "title poke: the page could not be made writable"
            );
        }
    }
}

/// Writes `bytes` at `at` in the title's image; the bytes that were there,
/// or `None` with nothing changed if a page could not be made writable.
/// Page by page (REVIEW_CODE2 #17): each page is made writable before its
/// bytes are read or written, and gets its own protection back (one call
/// over a range that crosses pages gave every page the first one's).
#[cfg(windows)]
pub(crate) fn write_image(at: usize, bytes: &[u8]) -> Option<Vec<u8>> {
    use windows_sys::Win32::System::Memory::{PAGE_READWRITE, VirtualProtect};
    const PAGE: usize = 4096;
    let end = at + bytes.len();
    let mut pages: Vec<(usize, u32)> = Vec::new();
    let mut page = at & !(PAGE - 1);
    while page < end {
        let mut old = 0;
        // SAFETY: a page of the title's image.
        if unsafe { VirtualProtect(page as *const _, PAGE, PAGE_READWRITE, &mut old) } == 0 {
            restore(&pages);
            return None;
        }
        pages.push((page, old));
        page += PAGE;
    }
    // SAFETY: every page of `[at, end)` is writable (and so readable) now.
    let before = unsafe { std::slice::from_raw_parts(at as *const u8, bytes.len()) }.to_vec();
    // SAFETY: as above.
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), at as *mut u8, bytes.len()) };
    restore(&pages);
    Some(before)
}

/// Gives each page its own protection back.
#[cfg(windows)]
fn restore(pages: &[(usize, u32)]) {
    use windows_sys::Win32::System::Memory::VirtualProtect;
    for &(page, old) in pages {
        let mut ignored = 0;
        // SAFETY: a page this call made writable.
        unsafe { VirtualProtect(page as *const _, 4096, old, &mut ignored) };
    }
}

#[cfg(not(windows))]
pub(crate) fn write_image(at: usize, bytes: &[u8]) -> Option<Vec<u8>> {
    // SAFETY: as above.
    let before = unsafe { std::slice::from_raw_parts(at as *const u8, bytes.len()) }.to_vec();
    // SAFETY: as above.
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), at as *mut u8, bytes.len()) };
    Some(before)
}

/// Original file of each title image we mapped, by base address.
static IMAGE_PATHS: Mutex<Vec<(usize, PathBuf)>> = Mutex::new(Vec::new());

/// Records the file a title image was mapped from: the title asks for its
/// own path (`GetModuleFileName`) to find its data, and must not get our
/// cache copy.
pub fn set_image_path(base: usize, path: &Path) {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
    let mut paths = IMAGE_PATHS.lock().unwrap_or_else(|e| e.into_inner());
    paths.retain(|(b, _)| *b != base);
    paths.push((base, path));
}

/// Forgets a title image that was unmapped again.
pub fn forget_image(base: usize) {
    let mut paths = IMAGE_PATHS.lock().unwrap_or_else(|e| e.into_inner());
    paths.retain(|(b, _)| *b != base);
}

pub fn image_path(base: usize) -> Option<PathBuf> {
    let paths = IMAGE_PATHS.lock().unwrap_or_else(|e| e.into_inner());
    paths
        .iter()
        .find(|(b, _)| *b == base)
        .map(|(_, p)| p.clone())
}

/// The title image whose original file is called `file` (any case).
pub fn image_named(file: &str) -> Option<usize> {
    let paths = IMAGE_PATHS.lock().unwrap_or_else(|e| e.into_inner());
    paths
        .iter()
        .find(|(_, p)| p.file_name().is_some_and(|n| n.eq_ignore_ascii_case(file)))
        .map(|(b, _)| *b)
}

static TITLE_ARGS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();

/// The arguments the title's `main` gets (those after `--`). Set once, before
/// the title starts; later calls are ignored.
pub fn set_title_args(args: Vec<String>) {
    let _ = TITLE_ARGS.set(args);
}

pub fn title_args() -> &'static [String] {
    TITLE_ARGS.get().map_or(&[], Vec::as_slice)
}

/// Maps a title DLL the title loads itself (`LoadLibrary`) and returns its
/// base; `Ok(None)` if `file` is not one of the title's DLLs.
pub type TitleDllLoader = Box<dyn Fn(&str) -> Result<Option<usize>, String> + Send + Sync>;

static TITLE_DLL_LOADER: std::sync::OnceLock<TitleDllLoader> = std::sync::OnceLock::new();

/// Set once, by whoever mapped the title (it knows the folders and the
/// resolver); later calls are ignored.
pub fn set_title_dll_loader(loader: TitleDllLoader) {
    let _ = TITLE_DLL_LOADER.set(loader);
}

pub fn load_title_dll(file: &str) -> Result<Option<usize>, String> {
    TITLE_DLL_LOADER.get().map_or(Ok(None), |load| load(file))
}

/// What the title's manifest (`MicrosoftGame.config` beside its executable)
/// says about it, and where its persistent local storage lives.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Title {
    pub id: u32,
    /// The store's product id (empty if the manifest has none).
    pub store_id: String,
    /// Persistent local storage: our folder for it and the title's quota.
    /// Game saves live beside it ([`Title::saves`]).
    pub storage: PathBuf,
    pub storage_bytes: u64,
}

impl Title {
    /// Id, store id and storage quota from the manifest (zero or empty
    /// where it has none); the storage folder is left for the caller.
    pub fn from_manifest(text: &str) -> Title {
        let elements = elements(text);
        let get = |path: &str| {
            elements
                .iter()
                .find(|(p, _)| p == path)
                .map(|(_, text)| text.as_str())
        };
        let id = get("Game/TitleId").and_then(|v| u32::from_str_radix(v, 16).ok());
        let storage_mb = get("Game/PersistentLocalStorage/SizeMB").and_then(|v| v.parse().ok());
        Title {
            id: id.unwrap_or(0),
            store_id: get("Game/StoreId").unwrap_or_default().to_owned(),
            storage: PathBuf::new(),
            storage_bytes: storage_mb.unwrap_or(0) << 20,
        }
    }

    /// Where game saves live: next to persistent local storage, under the
    /// data directory, never the cache.
    pub fn saves(&self) -> PathBuf {
        self.storage.with_file_name("saves")
    }
}

/// The trimmed text of one element: comments inside it are skipped, not
/// treated as the end of its value. A manifest generator can write
/// `<TitleId><!-- generated -->639AA8DD</TitleId>`, which must still give
/// the title's id rather than an empty field.
fn field_text(rest: &str) -> String {
    let mut out = String::new();
    let mut rest = rest;
    loop {
        let Some(open) = rest.find('<') else {
            out.push_str(rest);
            break;
        };
        out.push_str(&rest[..open]);
        if rest[open..].starts_with("<!--") {
            let Some(end) = rest[open..].find("-->") else {
                break;
            };
            rest = &rest[open + end + 3..];
        } else {
            // A child element, a closing tag or anything else ends the text.
            break;
        }
    }
    out.trim().to_owned()
}

/// Each element of an XML text as its path from the root (`Game/TitleId`)
/// and its trimmed text up to the first child, the predefined entities
/// decoded; comments, CDATA sections, declarations and attributes are
/// skipped.
fn elements(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut path: Vec<&str> = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find('<') {
        rest = &rest[open..];
        let end = if rest.starts_with("<!--") {
            rest.find("-->").map(|e| e + 3)
        } else if rest.starts_with("<![CDATA[") {
            rest.find("]]>").map(|e| e + 3)
        } else {
            tag_end(rest)
        };
        let Some(end) = end else { break };
        let tag = &rest[1..end - 1];
        rest = &rest[end..];
        if tag.starts_with(['!', '?']) {
            continue;
        }
        if let Some(name) = tag.strip_prefix('/') {
            if let Some(at) = path.iter().rposition(|n| *n == name.trim()) {
                path.truncate(at);
            }
            continue;
        }
        let closed = tag.ends_with('/');
        let name = tag
            .trim_end_matches('/')
            .split_whitespace()
            .next()
            .unwrap_or("");
        path.push(name);
        let body = field_text(rest);
        let body = [("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&apos;", "'"), ("&amp;", "&")]
            .iter()
            .fold(body, |b, (entity, c)| b.replace(entity, c));
        out.push((path.join("/"), body));
        if closed {
            path.pop();
        }
    }
    out
}

/// Where the tag that starts `text` ends, past its `>`; a `>` in a quoted
/// attribute value is part of the value (XML allows it there unescaped).
fn tag_end(text: &str) -> Option<usize> {
    let mut quote = None;
    for (at, c) in text.char_indices() {
        match (quote, c) {
            (None, '"' | '\'') => quote = Some(c),
            (Some(open), _) if c == open => quote = None,
            (None, '>') => return Some(at + 1),
            _ => {}
        }
    }
    None
}

static TITLE: Mutex<Option<Title>> = Mutex::new(None);

pub fn set_title(title: Title) {
    *TITLE.lock().unwrap_or_else(|e| e.into_inner()) = Some(title);
}

/// The running title; the default (id 0, no storage) until set.
pub fn title() -> Title {
    TITLE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .unwrap_or_default()
}

/// Gives the process the console's millisecond timers. Titles pace
/// themselves with short waits (the title's audio mixer sleeps
/// about 4 ms per 5.3 ms block) and cannot tune the timer on the console;
/// a desktop process waits in 15.6 ms ticks unless it asks for finer ones,
/// and Windows 11 drops that request while the window is hidden unless the
/// process opts out. Process-wide, for the whole run.
#[cfg(windows)]
pub fn use_console_timers() {
    use windows_sys::Win32::Media::timeBeginPeriod;
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION,
        PROCESS_POWER_THROTTLING_STATE, ProcessPowerThrottling, SetProcessInformation,
    };
    // Also: the system does not run this process at reduced speed (its
    // "efficiency mode": lower clock, the slow cores of a hybrid processor)
    // when its window is not the one in front, as while its owner works in
    // another window or streams. The console has eight cores alike and no
    // such mode. `VICTORY_EFFICIENCY_MODE=1` leaves the system its choice.
    let execution = if std::env::var_os("VICTORY_EFFICIENCY_MODE").is_some_and(|v| v == "1") {
        0
    } else {
        PROCESS_POWER_THROTTLING_EXECUTION_SPEED
    };
    let keep = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION | execution,
        StateMask: 0,
    };
    // SAFETY: plain process settings; `keep` outlives the call.
    unsafe {
        SetProcessInformation(
            GetCurrentProcess(),
            ProcessPowerThrottling,
            (&raw const keep).cast(),
            size_of_val(&keep) as u32,
        );
        timeBeginPeriod(1);
    }
    ahead_of_other_programs();
}

/// The title's streaming thread runs below normal priority (on the console
/// nobody else wants its core) and does all of the title's loading: a
/// program that keeps the processors busy at normal priority (a build, a
/// virus scan) starved it, loading took 40 to 60 s instead of 28 to 33, and
/// the opening ran without the models that were to be there (runs cpu-1,
/// play-1125-0203). The process runs above normal, as long as it runs.
/// `VICTORY_PROCESS_PRIORITY=normal`: as it was started.
#[cfg(windows)]
fn ahead_of_other_programs() {
    use windows_sys::Win32::System::Threading::{ABOVE_NORMAL_PRIORITY_CLASS, GetCurrentProcess, SetPriorityClass};
    if std::env::var_os("VICTORY_PROCESS_PRIORITY").is_some_and(|v| v == "normal" || v == "0") {
        return;
    }
    // SAFETY: a plain process setting.
    let set = unsafe { SetPriorityClass(GetCurrentProcess(), ABOVE_NORMAL_PRIORITY_CLASS) } != 0;
    tracing::info!(set, "the process runs above normal priority (VICTORY_PROCESS_PRIORITY=normal: not)");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quoted_angle_bracket_does_not_end_its_tag() {
        let text = "<Game><ShellVisuals DefaultDisplayName=\"A > B\" Description='x>y'/>\
                    <TitleId>639AA8DD</TitleId>\
                    <PersistentLocalStorage><SizeMB>64</SizeMB></PersistentLocalStorage></Game>";
        let t = Title::from_manifest(text);
        assert_eq!((t.id, t.storage_bytes), (0x639A_A8DD, 64 << 20));
    }

    #[test]
    fn reads_title_id_store_id_and_storage_quota() {
        let text = "\u{feff}<?xml version=\"1.0\"?>\n<Game configVersion=\"1\">\
                    <!-- <TitleId>00000000</TitleId> -->\
                    <Identity Name=\"x\"/>\n  <TitleId>639AA8DD</TitleId>\n\
                    <![CDATA[ <TitleId>1</TitleId> ]]>                    <StoreId>9&amp;C</StoreId><Other><SizeMB>7</SizeMB></Other>\
                    <PersistentLocalStorage>\n  <SizeMB>1024</SizeMB> <!-- c -->\n\
                    </PersistentLocalStorage></Game>";
        let t = Title::from_manifest(text);
        assert_eq!((t.id, t.storage_bytes), (0x639A_A8DD, 1024 << 20));
        assert_eq!(t.store_id, "9&C");
        assert_eq!(Title::from_manifest("").storage_bytes, 0);
    }

    #[test]
    fn inline_comments_do_not_truncate_a_field() {
        let text = "<Game>\
            <TitleId><!-- generated -->639AA8DD</TitleId>\
            <StoreId>9&amp;<!-- keep -->C</StoreId>\
            <PersistentLocalStorage><SizeMB><!-- n -->1024</SizeMB></PersistentLocalStorage>\
            </Game>";
        let t = Title::from_manifest(text);
        assert_eq!(t.id, 0x639A_A8DD);
        assert_eq!(t.store_id, "9&C");
        assert_eq!(t.storage_bytes, 1024 << 20);
    }
}

#[cfg(test)]
mod poke_tests {
    /// Pokes land inside the image and are bounds-checked; the watchdog
    /// switch acts only on the build it knows.
    #[test]
    fn title_pokes_write_their_bytes() {
        let mut image = vec![0u8; 0x1000];
        let base = image.as_mut_ptr() as usize;
        // SAFETY: the only test that sets these variables.
        unsafe {
            std::env::set_var(
                "VICTORY_TITLE_POKE",
                "10=a1b2,0xff0=0102030405060708090a0b0c0d0e0f1011,zz=01",
            );
            std::env::set_var("VICTORY_TITLE_WATCHDOG", "0");
        }
        super::poke_title(base, image.len(), "0123456789abcdef");
        unsafe {
            std::env::remove_var("VICTORY_TITLE_POKE");
            std::env::remove_var("VICTORY_TITLE_WATCHDOG");
        }
        assert_eq!(&image[0x10..0x12], &[0xa1, 0xb2]);
        assert!(
            image[0xff0..].iter().all(|&b| b == 0),
            "past the end: skipped"
        );
        assert_eq!(
            image.iter().filter(|&&b| b != 0).count(),
            2,
            "an unknown build's watchdog is left alone"
        );
    }
}

/// REVIEW_CODE2 #17: a write across a page boundary gives each page its own protection
/// back and returns the bytes that were there.
#[cfg(all(test, windows))]
#[test]
fn an_image_write_across_pages_keeps_each_pages_protection() {
    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READ, PAGE_READONLY, PAGE_READWRITE,
        VirtualAlloc, VirtualFree, VirtualProtect, VirtualQuery, MEMORY_BASIC_INFORMATION,
    };
    // SAFETY: two pages of our own, protected, written through write_image, read back.
    unsafe {
        let base = VirtualAlloc(std::ptr::null(), 8192, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) as usize;
        assert_ne!(base, 0);
        std::ptr::write_bytes(base as *mut u8, 0xAB, 8192);
        let mut old = 0;
        VirtualProtect(base as *const _, 4096, PAGE_READONLY, &mut old);
        VirtualProtect((base + 4096) as *const _, 4096, PAGE_EXECUTE_READ, &mut old);
        let before = write_image(base + 4094, &[1, 2, 3, 4]).expect("writable");
        assert_eq!(before, [0xAB; 4]);
        assert_eq!(std::slice::from_raw_parts((base + 4094) as *const u8, 4), [1, 2, 3, 4]);
        let protect = |at: usize| {
            let mut m: MEMORY_BASIC_INFORMATION = std::mem::zeroed();
            VirtualQuery(at as *const _, &mut m, size_of::<MEMORY_BASIC_INFORMATION>());
            m.Protect
        };
        assert_eq!(protect(base), PAGE_READONLY);
        assert_eq!(protect(base + 4096), PAGE_EXECUTE_READ);
        VirtualFree(base as *mut _, 0, MEM_RELEASE);
    }
}
