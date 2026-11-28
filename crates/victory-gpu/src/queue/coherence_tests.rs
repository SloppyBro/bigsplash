//! T4 coherence scenarios (TECH_PLAN 5.3), driven through the title's own
//! interfaces (queue, list, fence and resource tables) as the title does,
//! with every byte checked. Host device: the card, or the software adapter
//! with `VICTORY_D3D12_WARP=1` (diagnostics builds). Skipped without a host.
//! Run one at a time: `cargo test -p victory-gpu --features diagnostics
//! --lib coherence -- --test-threads=1`.

use super::*;
use crate::object::slot;

type Execute = extern "system" fn(This, u32, *const This);
type Signal = extern "system" fn(This, This, u64) -> HRESULT;
type Map = extern "system" fn(This, u32, *const std::ffi::c_void, *mut *mut u8) -> HRESULT;
type CopyRegion = extern "system" fn(This, This, u64, This, u64, u64);
type Close = extern "system" fn(This) -> HRESULT;

/// A direct queue, an allocator, a list on it and a fence.
struct Rig {
    queue: This,
    allocator: This,
    list: This,
    fence: This,
    value: u64,
}

/// The switches a game run has on by default that the crate's own tests turn
/// off (the relay's second stage and `VICTORY_THIN`, see `shadow::relay` and
/// `list::thin::wanted`): T4 judges what a game run does, so its "defaults"
/// column sets them the way a run without any variables gets them.
/// `VICTORY_T4_TEST_DEFAULTS=1` keeps the crate-test defaults instead. Either
/// way, a variable already set wins. The switches are read once per process:
/// when another test of the same run read them first (the whole crate's
/// tests in one process) T4 says so and skips; run it alone
/// (`cargo test ... coherence`). Whether the switches are as asked.
pub(crate) fn production_defaults() -> bool {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        if std::env::var_os("VICTORY_T4_TEST_DEFAULTS").is_some_and(|v| v == "1") {
            return;
        }
        for (name, value) in [("VICTORY_RELAY", "2"), ("VICTORY_THIN", "1")] {
            if std::env::var_os(name).is_none() {
                // SAFETY: before any of the layer's threads read the environment (the first
                // thing a T4 test does), and test threads run one at a time (--test-threads=1).
                unsafe { std::env::set_var(name, value) };
            }
        }
    });
    let relay = std::env::var("VICTORY_RELAY").is_ok_and(|v| v == "1" || v == "2")
        && std::env::var_os("VICTORY_KEEP_SNAPSHOTS").is_none_or(|v| v != "1");
    let thin = std::env::var("VICTORY_THIN").is_ok_and(|v| v == "1");
    let ok = crate::shadow::relay() == relay && crate::list::thin::wanted() == thin;
    if !ok {
        eprintln!("T4 skipped: VICTORY_RELAY/VICTORY_THIN were read by another test of this run before T4 set them; run T4 alone (filter `coherence`)");
    }
    ok
}

impl Rig {
    fn new() -> Option<Rig> {
        if !production_defaults() {
            return None;
        }
        // `VICTORY_T4_LOG=1`: the layer's log on stderr.
        if std::env::var_os("VICTORY_T4_LOG").is_some() {
            let _ = tracing_subscriber::fmt().with_writer(std::io::stderr).with_max_level(tracing::Level::INFO).try_init();
        }
        if crate::host::host().is_none() {
            // With the software adapter asked for, a missing host is a failure.
            assert!(std::env::var_os("VICTORY_D3D12_WARP").is_none(), "no host device on the software adapter");
            eprintln!("no host device: coherence scenario skipped");
            return None;
        }
        let null = std::ptr::null();
        let desc = QueueDesc { kind: 0, priority: 0, flags: 0, nodes: 0 };
        let mut queue = null;
        assert_eq!(create(null, &desc, &QUEUE_IIDS[0], &mut queue), S_OK);
        let mut allocator = null;
        assert_eq!(crate::list::create_allocator(null, 0, &crate::list::ALLOCATOR_IIDS[0], &mut allocator), S_OK);
        let mut list = null;
        assert_eq!(crate::list::create_list(null, 0, 0, allocator, null, &crate::list::LIST_IIDS[1], &mut list), S_OK);
        let mut fence = null;
        assert_eq!(crate::fence::create(null, 0, 0, &crate::fence::FENCE_IIDS[0], &mut fence), S_OK);
        Some(Rig { queue, allocator, list, fence, value: 0 })
    }

    /// Closes the list and submits it; `wait` waits for it.
    fn submit(&mut self) {
        assert_eq!(slot::<Close>(self.list, 0x48)(self.list), S_OK);
        slot::<Execute>(self.queue, 0x50)(self.queue, 1, &self.list);
        self.value += 1;
        // SAFETY: one of our queues; its first field is the table.
        let table = unsafe { *self.queue.cast::<*const *const ()>() };
        let at = if table == NEWER_FUNCTIONS.0.as_ptr() { 0x80 } else { 0x70 };
        assert_eq!(slot::<Signal>(self.queue, at)(self.queue, self.fence, self.value), S_OK);
    }

    fn wait(&self) {
        let completed = slot::<extern "system" fn(This) -> u64>(self.fence, 0x40);
        let started = std::time::Instant::now();
        while completed(self.fence) < self.value {
            assert!(started.elapsed().as_secs() < 30, "the card did not finish the list");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    /// Closes the list, submits it, and waits until the card has run it.
    fn submit_and_wait(&mut self) {
        assert_eq!(slot::<Close>(self.list, 0x48)(self.list), S_OK);
        slot::<Execute>(self.queue, 0x50)(self.queue, 1, &self.list);
        self.value += 1;
        // SAFETY: one of our queues; its first field is the table.
        let table = unsafe { *self.queue.cast::<*const *const ()>() };
        let at = if table == NEWER_FUNCTIONS.0.as_ptr() { 0x80 } else { 0x70 };
        assert_eq!(slot::<Signal>(self.queue, at)(self.queue, self.fence, self.value), S_OK);
        let completed = slot::<extern "system" fn(This) -> u64>(self.fence, 0x40);
        let started = std::time::Instant::now();
        while completed(self.fence) < self.value {
            assert!(started.elapsed().as_secs() < 30, "the card did not finish the list");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let release = |o: This| slot::<extern "system" fn(This) -> u32>(o, 0x10)(o);
        for o in [self.list, self.allocator, self.fence, self.queue] {
            release(o);
        }
    }
}

/// A title buffer's CPU address (`Map`).
fn mapped(buffer: This) -> *mut u8 {
    let mut p = std::ptr::null_mut();
    assert_eq!(slot::<Map>(buffer, 0x40)(buffer, 0, std::ptr::null(), &mut p), S_OK);
    p
}

fn bytes(p: *const u8, n: usize) -> Vec<u8> {
    // SAFETY: `n` bytes of a mapped title buffer.
    unsafe { std::slice::from_raw_parts(p, n) }.to_vec()
}

/// Scenario 1: the CPU writes a buffer after a copy out of it is recorded and
/// before the list is submitted; the copy must take the bytes as they are at
/// submission (the console's card reads memory when it runs), not as they
/// were when it was recorded, and not bytes written after the card ran it.
fn scenario_1() -> Option<Vec<u8>> {
    let mut rig = Rig::new()?;
    const N: usize = 4096;
    let (src, dst) = (crate::resource::test_buffer(N as u64), crate::resource::test_buffer(N as u64));
    let (s, d) = (mapped(src), mapped(dst));
    // SAFETY: N bytes each, ours.
    unsafe {
        s.write_bytes(1, N);
        d.write_bytes(0, N);
    }
    slot::<CopyRegion>(rig.list, 0x78)(rig.list, dst, 0, src, 0, N as u64);
    // SAFETY: as above.
    unsafe { s.write_bytes(2, N) };
    rig.submit_and_wait();
    // SAFETY: as above.
    unsafe { s.write_bytes(3, N) };
    let got = bytes(d, N);
    let release = |o: This| slot::<extern "system" fn(This) -> u32>(o, 0x10)(o);
    release(src);
    release(dst);
    Some(got)
}

#[test]
fn coherence_1_a_copy_reads_its_source_as_it_is_when_submitted() {
    let _turn = crate::indirect::tests::warp_turn();
    let Some(got) = scenario_1() else { return };
    assert!(got.iter().all(|&b| b == 2), "the copy took {:?}.. instead of the submission's 2s", &got[..8]);
    use std::sync::atomic::Ordering::Relaxed;
    // Control (both switch sets): with the copy dropped the check must fail.
    crate::list::BREAK_COPY_DROPPED.store(true, Relaxed);
    let dropped = scenario_1();
    crate::list::BREAK_COPY_DROPPED.store(false, Relaxed);
    assert!(!dropped.expect("the same host").iter().all(|&b| b == 2), "the dropped-copy mode passed: the scenario cannot fail");
    // Control (the timing): with the copy taken when recorded the check must
    // fail. Under VICTORY_THIN the call is replayed at submission, so record
    // time is submission time there and this mode is the correct one.
    if !crate::list::thin::wanted() {
        crate::list::BREAK_COPY_AT_RECORD.store(true, Relaxed);
        let broken = scenario_1();
        crate::list::BREAK_COPY_AT_RECORD.store(false, Relaxed);
        assert!(!broken.expect("the same host").iter().all(|&b| b == 2), "the record-time mode passed: the scenario cannot fail");
    }
}

/// A console compute program, ours, that copies `threads` dwords from the
/// buffer view at dword 0 of the descriptor table in user SGPR 4 to the
/// buffer view at dword 8 of it, one dword per thread (wave32), wrapped as
/// the FSPX container victory-shader reads (`native::fspx_program`), inside a
/// DXBC container with that part as its DXIL part.
pub(crate) fn copy_program(threads: u16) -> Vec<u8> {
    let code: [u32; 13] = [
        0xBE85_0380,                                   // s_mov_b32 s5, 0 (table address high)
        0x3D << 26 | 0x02 << 18 | 8 << 6 | 2,          // s_load_dwordx4 s[8:11], s[4:5], 0x0
        125 << 25,
        0x3D << 26 | 0x02 << 18 | 12 << 6 | 2,         // s_load_dwordx4 s[12:15], s[4:5], 0x20
        125 << 25 | 0x20,
        0x340E_0082,                                   // v_lshlrev_b32 v7, 2, v0
        0xBF8C_0070,                                   // s_waitcnt lgkmcnt(0)
        0x38 << 26 | 0x0C << 18 | 1 << 12,             // buffer_load_dword v6, v7, s[8:11], 0 offen
        0x80 << 24 | 2 << 16 | 6 << 8 | 7,
        0xBF8C_0070,                                   // s_waitcnt vmcnt(0)
        0x38 << 26 | 0x1C << 18 | 1 << 12,             // buffer_store_dword v6, v7, s[12:15], 0 offen
        0x80 << 24 | 3 << 16 | 6 << 8 | 7,
        0xBF81_0000,                                   // s_endpgm
    ];
    let code: Vec<u8> = code.iter().flat_map(|w| w.to_le_bytes()).collect();
    // Pipeline registers: thread-group size, wave32, RSRC1 (VGPR granules
    // 0: 8 VGPRs), RSRC2 (user SGPRs 5, at bit 1).
    let mut packet = vec![0u8; 0x1c];
    packet[0x0c..0x0e].copy_from_slice(&threads.to_le_bytes());
    packet[0x0e..0x10].copy_from_slice(&1u16.to_le_bytes());
    packet[0x10..0x12].copy_from_slice(&1u16.to_le_bytes());
    packet[0x12..0x14].copy_from_slice(&(1u16 << 4).to_le_bytes());
    packet[0x14..0x18].copy_from_slice(&0u32.to_le_bytes());
    packet[0x18..0x1c].copy_from_slice(&(5u32 << 1).to_le_bytes());
    // Program metadata: two used resources (SRV at table dword 0, UAV at 8),
    // then the hash record.
    let record = |tag: u8, kind: u8, table: u32, register: u32| {
        let mut r = vec![0u8; 32];
        r[0] = tag;
        r[4] = kind;
        r[5] = 3; // root type: a table
        r[8..12].copy_from_slice(&table.to_le_bytes());
        r[12..16].copy_from_slice(&register.to_le_bytes());
        r[16..20].copy_from_slice(&1u32.to_le_bytes()); // a buffer view
        r[20] = 4; // descriptor dwords
        r[21] = 4; // user-data dword
        r[22] = 1; // root slot
        r[24..28].copy_from_slice(&u32::MAX.to_le_bytes());
        r
    };
    let mut meta = vec![0u8; 0x18];
    meta[0..4].copy_from_slice(&0x403u32.to_le_bytes());
    meta[8..12].copy_from_slice(&((code.len() / 4) as u32).to_le_bytes());
    meta[0x14] = 0x40;
    meta[0x15] = 4;
    meta[0x16] = 2;
    meta.extend(record(0x41, 0, 0, 0));
    meta.extend(record(0x41, 3, 8, 0));
    let mut hash = vec![0u8; 32];
    hash[0] = 0x43;
    meta.extend(hash);
    let size = meta.len() as u32;
    meta[4..8].copy_from_slice(&(size - 0x14).to_le_bytes());
    // FSPX: header, three 16-byte entries, then the parts.
    let parts: [(u32, &[u8]); 3] = [(0, &packet), (6, &code), (7, &meta)];
    let mut fspx = Vec::new();
    fspx.extend(b"FSPX");
    fspx.extend(1u32.to_le_bytes());
    fspx.extend(3u32.to_le_bytes());
    fspx.extend(0u32.to_le_bytes());
    let mut at = 0x10 + 16 * parts.len();
    for (kind, body) in &parts {
        fspx.extend(kind.to_le_bytes());
        fspx.extend((at as u32).to_le_bytes());
        fspx.extend((body.len() as u32).to_le_bytes());
        fspx.extend(0u32.to_le_bytes());
        at += body.len();
    }
    for (_, body) in &parts {
        fspx.extend(*body);
    }
    let total = (fspx.len() as u32 + 0x20 + 4 + 8).to_le_bytes();
    let mut dxbc = Vec::new();
    dxbc.extend(b"DXBC");
    dxbc.extend([0u8; 16]);
    dxbc.extend(1u16.to_le_bytes());
    dxbc.extend(0u16.to_le_bytes());
    dxbc.extend(total);
    dxbc.extend(1u32.to_le_bytes());
    dxbc.extend(0x24u32.to_le_bytes());
    dxbc.extend(b"DXIL");
    dxbc.extend((fspx.len() as u32).to_le_bytes());
    dxbc.extend(fspx);
    dxbc
}

/// The copy program translates, as any title program, and passes the validator.
#[test]
fn coherence_the_copy_program_translates() {
    let container = copy_program(64);
    let shader = victory_shader::emit::translate(&container).unwrap_or_else(|e| panic!("does not translate: {e}"));
    assert!(!shader.dxil.is_empty());
}

#[repr(C)]
struct HeapDesc {
    kind: u32,
    count: u32,
    flags: u32,
    nodes: u32,
}

#[repr(C)]
struct ComputeHead {
    root: This,
    code: *const u8,
    size: usize,
}

/// A GPU reader of host copies: [`copy_program`] bound through the title's
/// descriptor heap, pipeline and list methods; `record` puts its dispatch in
/// the rig's list, copying `n` dwords of `src` to `dst`.
struct Reader {
    heap: This,
    pipeline: This,
    container: Vec<u8>,
}

impl Reader {
    fn new() -> Reader {
        let null = std::ptr::null();
        let desc = HeapDesc { kind: 0, count: 16, flags: 1, nodes: 0 };
        let mut heap = null;
        let hr = crate::descriptor::create_heap(null, (&raw const desc).cast(), &crate::descriptor::HEAP_IIDS[0], &mut heap);
        assert_eq!(hr, S_OK);
        let container = copy_program(64);
        let head = ComputeHead { root: null, code: container.as_ptr(), size: container.len() };
        let mut pipeline = null;
        let hr = crate::pipeline::create_compute(null, (&raw const head).cast(), &crate::pipeline::PIPELINE_IIDS[0], &mut pipeline);
        assert_eq!(hr, S_OK);
        // The host pipeline is made on threads of ours: until it exists a
        // dispatch is dropped (as for the title's first frames).
        let started = std::time::Instant::now();
        while crate::pipeline::host_pipeline(pipeline).is_none() {
            assert!(started.elapsed().as_secs() < 60, "the copy program got no host pipeline");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        Reader { heap, pipeline, container }
    }

    fn record(&self, list: This, src: This, dst: This, n: u32) {
        self.views(src, dst, n);
        self.dispatch(list, n);
    }

    /// The two views the program reads, in the heap's first slots.
    fn views(&self, src: This, dst: This, n: u32) {
        self.views_at(0, src, dst, n);
    }

    /// The two views the program reads, in the heap's slots `2k` and `2k + 1`.
    fn views_at(&self, k: u64, src: This, dst: This, n: u32) {
        let step = u64::from(crate::descriptor::increment_size(std::ptr::null(), 0));
        let start = slot::<extern "system" fn(This) -> u64>(self.heap, 0x48)(self.heap) + 2 * k * step;
        // Raw buffer views of `n` dwords (D3D12's SRV and UAV descriptions as
        // dwords: R32_TYPELESS, BUFFER, ..., RAW).
        // (the SRV's buffer part is 8-byte aligned: from dword 4)
        let srv: [u32; 10] = [39, 1, 0x1688, 0, 0, 0, n, 0, 1, 0];
        let uav: [u32; 10] = [39, 1, 0, 0, n, 0, 0, 0, 1, 0];
        crate::descriptor::create_srv(std::ptr::null(), src, &srv, start);
        crate::descriptor::create_uav(std::ptr::null(), dst, std::ptr::null(), &uav, start + step);
        assert_eq!(step, 32, "the program reads its views 8 dwords apart");
    }

    /// The program bound and dispatched over the heap's first slots.
    fn dispatch(&self, list: This, n: u32) {
        self.bind(list, 0);
        slot::<extern "system" fn(This, u32, u32, u32)>(list, 0x70)(list, n.div_ceil(64), 1, 1);
    }

    /// The program bound over the heap's slots `2k` and `2k + 1`.
    fn bind(&self, list: This, k: u64) {
        slot::<extern "system" fn(This, This)>(list, 0xc8)(list, self.pipeline);
        slot::<extern "system" fn(This, u32, *const This)>(list, 0x100)(list, 1, &self.heap);
        let gpu = slot::<extern "system" fn(This) -> u64>(self.heap, 0x50)(self.heap) + 2 * k * 32;
        slot::<extern "system" fn(This, u32, u64)>(list, 0x118)(list, 1, gpu);
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        let release = |o: This| slot::<extern "system" fn(This) -> u32>(o, 0x10)(o);
        release(self.pipeline);
        release(self.heap);
        let _ = &self.container;
    }
}

/// Scenario 2's first half and the reader itself: a dispatch reads a buffer
/// through a table and writes another; the CPU sees the result after the
/// fence (what shaders wrote comes back into title memory).
#[test]
fn coherence_2a_a_dispatch_copies_a_buffer_and_the_cpu_sees_it() {
    let _turn = crate::indirect::tests::warp_turn();
    let Some(mut rig) = Rig::new() else { return };
    const N: usize = 64 * 4;
    let (src, dst) = (crate::resource::test_buffer(N as u64), crate::resource::test_buffer(N as u64));
    let (s, d) = (mapped(src), mapped(dst));
    // SAFETY: N bytes each, ours.
    unsafe {
        for i in 0..N / 4 {
            s.cast::<u32>().add(i).write(0x1000 + i as u32);
        }
        d.write_bytes(0xEE, N);
    }
    let reader = Reader::new();
    let (dispatched, _) = (crate::draw::dispatched(), crate::draw::take_dropped());
    let _ = crate::pipeline::take_drops();
    reader.record(rig.list, src, dst, (N / 4) as u32);
    rig.submit_and_wait();
    eprintln!(
        "dispatched {} dropped {} drops {:?}",
        crate::draw::dispatched() - dispatched,
        crate::draw::take_dropped(),
        crate::pipeline::take_drops()
    );
    let got: Vec<u32> = bytes(d, N).chunks(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    let want: Vec<u32> = (0..N as u32 / 4).map(|i| 0x1000 + i).collect();
    assert_eq!(got, want, "the dispatch's copy is not in title memory");
    let release = |o: This| slot::<extern "system" fn(This) -> u32>(o, 0x10)(o);
    release(src);
    release(dst);
}

/// A pagefile section mapped twice: the title's view (told to the layer as
/// title memory) and the runtime's own (DirectStorage writes physical pages
/// through one like it; the layer is not told of it).
fn two_views(bytes: usize) -> (usize, usize, usize) {
    use windows_sys::Win32::Foundation::{INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Memory::{CreateFileMappingW, FILE_MAP_WRITE, MapViewOfFile, PAGE_READWRITE};
    // SAFETY: a fresh section, mapped twice; the views keep it alive.
    unsafe {
        let section = CreateFileMappingW(INVALID_HANDLE_VALUE, std::ptr::null(), PAGE_READWRITE, 0, bytes as u32, std::ptr::null());
        assert!(!section.is_null());
        let title = MapViewOfFile(section, FILE_MAP_WRITE, 0, 0, bytes).Value as usize;
        let runtime = MapViewOfFile(section, FILE_MAP_WRITE, 0, 0, bytes).Value as usize;
        assert!(title != 0 && runtime != 0);
        crate::inplace::title_memory_view(title, bytes, section as usize, 0);
        (section as usize, title, runtime)
    }
}

fn scenario_5() -> Option<(Vec<u32>, Vec<u32>)> {
    let mut rig = Rig::new()?;
    const N: usize = 64 * 4;
    const BYTES: usize = 1 << 16;
    let (_section, title, runtime) = two_views(BYTES);
    let src = crate::resource::test_buffer_at(title as u64, BYTES as u64);
    let dst = crate::resource::test_buffer(N as u64);
    let d = mapped(dst);
    let fill = |at: usize, base: u32| {
        for i in 0..N / 4 {
            // SAFETY: inside the view.
            unsafe { (at as *mut u32).add(i).write(base + i as u32) };
        }
    };
    let reader = Reader::new();
    let read = |_: &mut Rig| -> Vec<u32> {
        // A list of its own each time (as the title, which resets a list
        // only once the card is done with it, frames later).
        let mut rig = Rig::new().expect("the same host");
        // SAFETY: N bytes of dst.
        unsafe { d.write_bytes(0xEE, N) };
        reader.record(rig.list, src, dst, (N / 4) as u32);
        rig.submit_and_wait();
        bytes(d, N).chunks(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
    };
    // The title writes; the card reads it (its host copy is made and taken).
    fill(title, 0x1000);
    let first = read(&mut rig);
    // DirectStorage writes the same pages through the runtime's view, and
    // the layer is told the bytes are there.
    fill(runtime, 0x2000);
    crate::watch::title_memory_written(title, BYTES, true);
    let second = read(&mut rig);
    let release = |o: This| slot::<extern "system" fn(This) -> u32>(o, 0x10)(o);
    release(src);
    release(dst);
    Some((first, second))
}

/// Scenario 5: a page write the guards do not see (DirectStorage into
/// physical pages, through the runtime's own view) must reach the card's
/// next read once the layer is told of it.
#[test]
fn coherence_5_a_physical_page_write_reaches_the_next_read() {
    let _turn = crate::indirect::tests::warp_turn();
    let Some((first, second)) = scenario_5() else { return };
    let want = |base: u32| (0..64u32).map(|i| base + i).collect::<Vec<_>>();
    assert_eq!(first, want(0x1000), "the first read");
    assert_eq!(second, want(0x2000), "the read after the page write has the bytes from before");
    // Control: the layer not told of the page write: the check must fail.
    crate::watch::BREAK_PAGE_WRITES.set(true);
    let broken = scenario_5();
    crate::watch::BREAK_PAGE_WRITES.set(false);
    let (_, broken) = broken.expect("the same host");
    assert_ne!(broken, want(0x2000), "the broken mode passed: the scenario cannot fail");
}

fn scenario_3(both_told: bool) -> Option<(Vec<u32>, Vec<u32>)> {
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::System::Memory::{CreateFileMappingW, FILE_MAP_WRITE, MapViewOfFile, PAGE_READWRITE};
    const N: usize = 64 * 4;
    const BYTES: usize = 1 << 16;
    Rig::new()?;
    // SAFETY: a fresh section, mapped twice; both views are title memory
    // (the title maps one physical page at two addresses).
    let (one, two) = unsafe {
        let section = CreateFileMappingW(INVALID_HANDLE_VALUE, std::ptr::null(), PAGE_READWRITE, 0, BYTES as u32, std::ptr::null());
        let one = MapViewOfFile(section, FILE_MAP_WRITE, 0, 0, BYTES).Value as usize;
        let two = MapViewOfFile(section, FILE_MAP_WRITE, 0, 0, BYTES).Value as usize;
        crate::inplace::title_memory_view(one, BYTES, section as usize, 0);
        if both_told {
            crate::inplace::title_memory_view(two, BYTES, section as usize, 0);
        }
        (one, two)
    };
    let src = crate::resource::test_buffer_at(one as u64, BYTES as u64);
    let dst = crate::resource::test_buffer(N as u64);
    let d = mapped(dst);
    let reader = Reader::new();
    let read = || -> Vec<u32> {
        let mut rig = Rig::new().expect("the same host");
        // SAFETY: N bytes of dst.
        unsafe { d.write_bytes(0xEE, N) };
        reader.record(rig.list, src, dst, (N / 4) as u32);
        rig.submit_and_wait();
        bytes(d, N).chunks(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
    };
    let fill = |at: usize, base: u32| {
        for i in 0..N / 4 {
            // SAFETY: inside the view (a guard may fault and open it).
            unsafe { (at as *mut u32).add(i).write_volatile(base + i as u32) };
        }
    };
    fill(one, 0x1000);
    let first = read();
    // The title writes the same page through its other address.
    fill(two, 0x3000);
    let second = read();
    let release = |o: This| slot::<extern "system" fn(This) -> u32>(o, 0x10)(o);
    release(src);
    release(dst);
    Some((first, second))
}

/// Scenario 3 (X3): two title addresses of one page; the CPU writes through
/// the one the card's buffer does not use, and the card's next read of the
/// buffer must see it.
#[test]
fn coherence_3_a_write_through_the_other_view_reaches_the_card() {
    let _turn = crate::indirect::tests::warp_turn();
    let Some((first, second)) = scenario_3(true) else { return };
    let want = |base: u32| (0..64u32).map(|i| base + i).collect::<Vec<_>>();
    assert_eq!(first, want(0x1000), "the first read");
    assert_eq!(second, want(0x3000), "the read after a write through the other view has the bytes from before");
    // Control: the layer not told of the second view: the check must fail.
    let (_, broken) = scenario_3(false).expect("the same host");
    assert_ne!(broken, want(0x3000), "the broken mode passed: the scenario cannot fail");
}

/// Scenario 6 (X4): the title writes a descriptor of a table after the
/// dispatch that reads the table is recorded and before the list is
/// submitted; the card must use the descriptor as it is at submission (the
/// console's card reads the heap when it runs).
#[test]
fn coherence_6_a_descriptor_written_after_recording_is_the_one_used() {
    let _turn = crate::indirect::tests::warp_turn();
    let Some(mut rig) = Rig::new() else { return };
    const N: usize = 64 * 4;
    let (a, b, dst) = (
        crate::resource::test_buffer(N as u64),
        crate::resource::test_buffer(N as u64),
        crate::resource::test_buffer(N as u64),
    );
    let (pa, pb, d) = (mapped(a), mapped(b), mapped(dst));
    // SAFETY: N bytes each, ours.
    unsafe {
        for i in 0..N / 4 {
            pa.cast::<u32>().add(i).write(0x1000 + i as u32);
            pb.cast::<u32>().add(i).write(0x5000 + i as u32);
        }
        d.write_bytes(0xEE, N);
    }
    let reader = Reader::new();
    reader.views(a, dst, (N / 4) as u32);
    reader.dispatch(rig.list, (N / 4) as u32);
    // After recording, before submission: the table's first view is b's.
    reader.views(b, dst, (N / 4) as u32);
    rig.submit_and_wait();
    let got: Vec<u32> = bytes(d, N).chunks(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    let want: Vec<u32> = (0..N as u32 / 4).map(|i| 0x5000 + i).collect();
    let release = |o: This| slot::<extern "system" fn(This) -> u32>(o, 0x10)(o);
    for o in [a, b, dst] {
        release(o);
    }
    assert_eq!(got, want, "the dispatch read the descriptor as it was when recorded");
}

/// `broken`: the control's order: queue A is waited for before queue B is
/// submitted (with A's wait dropped A then copies the old bytes, whatever the
/// line merges or how fast the threads run; t4_check at Idle priority once
/// saw the control pass by timing alone).
fn scenario_7(broken: bool) -> Option<Vec<u32>> {
    const N: usize = 256;
    let (mut a, mut b) = (Rig::new()?, Rig::new()?);
    let (flag, src, next, dst) = (
        crate::resource::test_buffer(256),
        crate::resource::test_buffer(N as u64),
        crate::resource::test_buffer(N as u64),
        crate::resource::test_buffer(N as u64),
    );
    let (f, s, n, d) = (mapped(flag), mapped(src), mapped(next), mapped(dst));
    // SAFETY: the buffers' bytes, ours.
    unsafe {
        f.write_bytes(0, 256);
        for i in 0..N / 4 {
            s.cast::<u32>().add(i).write(0x1000 + i as u32);
            n.cast::<u32>().add(i).write(0x7000 + i as u32);
        }
        d.write_bytes(0xEE, N);
    }
    let flag_gpu = slot::<extern "system" fn(This) -> u64>(flag, 0x58)(flag);
    // Queue A: wait until the flag is 1, then copy src to dst.
    slot::<extern "system" fn(This, u64, u32, u64)>(a.list, 0x238)(a.list, flag_gpu, 3, 1);
    slot::<CopyRegion>(a.list, 0x78)(a.list, dst, 0, src, 0, N as u64);
    // Queue B: put the next bytes in src, then set the flag.
    slot::<CopyRegion>(b.list, 0x78)(b.list, src, 0, next, 0, N as u64);
    slot::<extern "system" fn(This, u64, u32, u32, u32)>(b.list, 0x228)(b.list, flag_gpu, 1, 0, 0);
    a.submit();
    if broken {
        a.wait();
    }
    b.submit();
    b.wait();
    a.wait();
    let got = bytes(d, N).chunks(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    let release = |o: This| slot::<extern "system" fn(This) -> u32>(o, 0x10)(o);
    for o in [flag, src, next, dst] {
        release(o);
    }
    Some(got)
}

/// Scenario 7 (X10): a list on one queue waits for a memory value a list on
/// another queue writes after putting new bytes in a buffer; what the first
/// list copies after its wait must be those new bytes.
#[test]
fn coherence_7_a_wait_for_a_value_another_queue_writes_orders_the_copy() {
    let _turn = crate::indirect::tests::warp_turn();
    let Some(got) = scenario_7(false) else { return };
    let want: Vec<u32> = (0..64u32).map(|i| 0x7000 + i).collect();
    assert_eq!(got, want, "the copy after the wait has the bytes from before the other queue's write");
    use std::sync::atomic::Ordering::Relaxed;
    crate::list::BREAK_VALUE_WAITS.store(true, Relaxed);
    let broken = scenario_7(true);
    crate::list::BREAK_VALUE_WAITS.store(false, Relaxed);
    assert_ne!(broken.expect("the same host"), want, "the broken mode (waits dropped) passed: the scenario cannot fail");
}

fn scenario_4(tell: bool) -> Option<Vec<u32>> {
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::System::Memory::{
        CreateFileMappingW, FILE_MAP_WRITE, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile, MapViewOfFileEx, PAGE_READWRITE, UnmapViewOfFile,
    };
    const N: usize = 64 * 4;
    const BYTES: usize = 1 << 16;
    let (mut a, mut b) = (Rig::new()?, Rig::new()?);
    let section = |base: u32| -> (usize, usize) {
        // SAFETY: a fresh section with one view of ours to fill it.
        unsafe {
            let s = CreateFileMappingW(INVALID_HANDLE_VALUE, std::ptr::null(), PAGE_READWRITE, 0, BYTES as u32, std::ptr::null());
            let fill = MapViewOfFile(s, FILE_MAP_WRITE, 0, 0, BYTES).Value as usize;
            for i in 0..N / 4 {
                (fill as *mut u32).add(i).write(base + i as u32);
            }
            (s as usize, fill)
        }
    };
    let (old, _) = section(0x2000);
    let (new, _) = section(0x9000);
    // SAFETY: the first section's view at an address of the system's choice.
    let at = unsafe { MapViewOfFile(old as *mut _, FILE_MAP_WRITE, 0, 0, BYTES).Value as usize };
    crate::inplace::title_memory_view(at, BYTES, old, 0);
    let (flag, src) = (crate::resource::test_buffer(256), crate::resource::test_buffer(N as u64));
    let dst = crate::resource::test_buffer_at(at as u64, BYTES as u64);
    let (f, s) = (mapped(flag), mapped(src));
    // SAFETY: ours.
    unsafe {
        f.write_bytes(0, 256);
        for i in 0..N / 4 {
            s.cast::<u32>().add(i).write(0x1000 + i as u32);
        }
    }
    let flag_gpu = slot::<extern "system" fn(This) -> u64>(flag, 0x58)(flag);
    // Queue A: a dispatch writes dst (the first section's pages); it runs
    // on the card now, but what it wrote comes back into title memory only
    // when its submission lands, after the title has remapped those pages
    // (the console's card wrote the pages from before; the new ones stay).
    let reader = Reader::new();
    reader.record(a.list, src, dst, (N / 4) as u32);
    let _ = flag_gpu;
    // The title maps other pages at the same addresses. The change holds
    // off the landing (it reads and writes title memory), so the card runs
    // the dispatch before it and its bytes come back only after it.
    use std::sync::atomic::Ordering::Relaxed;
    crate::host::HOLD_LANDING.store(true, Relaxed);
    a.submit();
    // The card runs it meanwhile; its landing waits.
    std::thread::sleep(std::time::Duration::from_millis(300));
    {
        let _changing = crate::watch::title_memory_remapping();
        if tell {
            crate::watch::title_memory_unmapping(at, BYTES);
        }
        // SAFETY: our view; then the second section at the same address.
        unsafe {
            UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: at as *mut _ });
            let again = MapViewOfFileEx(new as *mut _, FILE_MAP_WRITE, 0, 0, BYTES, at as *const _).Value as usize;
            assert_eq!(again, at, "the address was taken meanwhile");
        }
        if tell {
            crate::watch::title_memory_remapped(at, BYTES);
            crate::inplace::title_memory_view(at, BYTES, new, 0);
        }
    }
    crate::host::HOLD_LANDING.store(false, Relaxed);
    b.submit();
    b.wait();
    a.wait();
    let got = bytes(at as *const u8, N).chunks(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    let release = |o: This| slot::<extern "system" fn(This) -> u32>(o, 0x10)(o);
    for o in [flag, src, dst] {
        release(o);
    }
    Some(got)
}

/// Scenario 4: a dispatch has written pages on the card, and before its
/// submission lands the title maps other pages at those addresses; what the
/// card wrote to the pages from before must not land on the new ones. (A
/// list that RUNS after the remap writes the new pages, on the console too:
/// that is not this case.)
#[test]
fn coherence_4_a_remap_under_a_list_in_flight_keeps_the_new_pages() {
    let _turn = crate::indirect::tests::warp_turn();
    if !production_defaults() {
        return;
    }
    if !crate::shadow::relay() {
        // Without the relay a submission lands at once: nothing is in the
        // air when the title remaps (this case does not arise).
        eprintln!("scenario 4 needs VICTORY_RELAY (the shipping set): skipped");
        return;
    }
    let Some(got) = scenario_4(true) else { return };
    assert!(crate::remapland::stats()[1] > 0, "the new pages kept, but not by leaving the card's bytes out");
    let want: Vec<u32> = (0..64u32).map(|i| 0x9000 + i).collect();
    assert_eq!(got, want, "the new pages hold what the card wrote to the old ones");
    let broken = scenario_4(false).expect("the same host");
    assert_ne!(broken, want, "the broken mode (remap not told) passed: the scenario cannot fail");
}

/// Scenario 2b (X9): a dispatch writes indirect arguments into a title
/// buffer; an indirect dispatch in the same list takes its group count from
/// them and copies that many groups; two submissions later (two frames) the
/// CPU reads the arguments and the copy. Returns (arguments, copy). (One
/// group at most: the program copies by thread index within its group, so
/// the check is one group against none.) `groups` is what the dispatch
/// writes as the group count, `before` what the CPU left there: arguments
/// read stale in either direction run the wrong count.
fn scenario_2b(groups: u32, before: u32) -> Option<(Vec<u32>, Vec<u32>)> {
    const N: usize = 64;
    let mut rig = Rig::new()?;
    let words = |p: *const u8, n: usize| -> Vec<u32> { bytes(p, n * 4).chunks(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect() };
    let (src, args) = (crate::resource::test_buffer(256), crate::resource::test_buffer(256));
    let (src2, dst2) = (crate::resource::test_buffer((N * 4) as u64), crate::resource::test_buffer((N * 4) as u64));
    let (other, other_dst) = (crate::resource::test_buffer(256), crate::resource::test_buffer(256));
    // SAFETY: ours, of these sizes.
    unsafe {
        let s = mapped(src).cast::<u32>();
        for i in 0..64 {
            s.add(i).write(match i {
                0 => groups,
                1 | 2 => 1,
                _ => 0xA000 + i as u32,
            });
        }
        mapped(args).write_bytes(0, 256);
        mapped(args).cast::<u32>().write(before);
        for i in 0..N {
            mapped(src2).cast::<u32>().add(i).write(0x5000 + i as u32);
        }
        mapped(dst2).write_bytes(0xEE, N * 4);
        mapped(other).write_bytes(7, 256);
    }
    let signature = crate::signature::test_signature(12, &[[2, 0, 0, 0]]);
    let reader = Reader::new();
    // The arguments: 64 dwords of `src` copied into `args` by a dispatch.
    reader.views_at(0, src, args, 64);
    reader.views_at(1, src2, dst2, N as u32);
    reader.dispatch(rig.list, 64);
    let barrier = crate::list::test_uav_barrier(args);
    slot::<extern "system" fn(This, u32, *const crate::list::Barrier) -> u32>(rig.list, 0xd0)(rig.list, 1, &barrier);
    // The indirect dispatch: groups from `args`, copying `src2` to `dst2`.
    reader.bind(rig.list, 1);
    slot::<extern "system" fn(This, This, u32, This, u64, This, u64)>(rig.list, 0x1d8)(rig.list, signature, 1, args, 0, std::ptr::null(), 0);
    rig.submit();
    // Two frames: each a list that copies something else.
    rig.wait();
    for _ in 0..2 {
        let mut frame = Rig::new().expect("the same host");
        slot::<CopyRegion>(frame.list, 0x78)(frame.list, other_dst, 0, other, 0, 256);
        frame.submit_and_wait();
    }
    let got = (words(mapped(args), 3), words(mapped(dst2), N));
    let release = |o: This| slot::<extern "system" fn(This) -> u32>(o, 0x10)(o);
    for o in [src, args, src2, dst2, other, other_dst, signature] {
        release(o);
    }
    Some(got)
}

#[test]
fn coherence_2b_indirect_arguments_a_dispatch_wrote_drive_the_next_and_the_cpu_sees_both() {
    let _turn = crate::indirect::tests::warp_turn();
    let Some((args, copy)) = scenario_2b(1, 0) else { return };
    let want: Vec<u32> = (0..64u32).map(|i| 0x5000 + i).collect();
    assert_eq!(args, vec![1, 1, 1], "the CPU does not see the arguments the dispatch wrote");
    assert_eq!(copy, want, "the indirect dispatch did not run the group the arguments say");
    // The other way: the dispatch writes no groups over the CPU's one.
    let (args, copy) = scenario_2b(0, 1).expect("the same host");
    assert_eq!(args, vec![0, 1, 1], "the CPU does not see the arguments the dispatch wrote");
    assert_eq!(copy, vec![0xEEEE_EEEE; 64], "the indirect dispatch ran the CPU's stale group");
    use std::sync::atomic::Ordering::Relaxed;
    crate::host::BREAK_GPU_WRITES.store(true, Relaxed);
    let broken = scenario_2b(1, 0);
    crate::host::BREAK_GPU_WRITES.store(false, Relaxed);
    let (args, copy) = broken.expect("the same host");
    assert!(args != vec![1, 1, 1] || copy != want, "the broken mode (shader writes not declared) passed: the scenario cannot fail");
}

/// Scenario 4's variants: what changes title memory while a dispatch's
/// landing is held, after the card ran it.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Remap {
    /// Other pages than the dispatch's are remapped: its bytes must still
    /// land.
    Other,
    /// The dispatch wrote through view B of a section also shown at A; A is
    /// remapped (VIctory #2414): the bytes must land through B.
    Shared,
    /// The dispatch wrote through view A of a section also shown at B; A is
    /// remapped: the console's card wrote the pages, so B shows the bytes and
    /// A the new pages.
    AliasKept,
    /// The title frees the memory and takes it again (VIctory #3077): the
    /// new memory keeps what the title put there.
    Freed,
    /// The queue's page-mapping copy (`CopyPageMappingsBatchX`, Belobug
    /// MAP_SETTLE's path) maps other pages there: they stay.
    Queue,
}

/// A pagefile section of `BYTES` filled with `base + i` dwords.
fn filled_section(bytes: usize, base: u32) -> usize {
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::System::Memory::{CreateFileMappingW, FILE_MAP_WRITE, MapViewOfFile, PAGE_READWRITE};
    // SAFETY: a fresh section with one view of ours to fill it.
    unsafe {
        let s = CreateFileMappingW(INVALID_HANDLE_VALUE, std::ptr::null(), PAGE_READWRITE, 0, bytes as u32, std::ptr::null());
        let fill = MapViewOfFile(s, FILE_MAP_WRITE, 0, 0, bytes).Value as usize;
        for i in 0..bytes / 4 {
            (fill as *mut u32).add(i).write(base + i as u32);
        }
        // Told as the runtime tells the sections it makes for physical pages.
        crate::inplace::title_memory_section(s as usize, bytes as u64, true);
        s as usize
    }
}

/// A view of `section` told to the layer as title memory.
fn title_view(section: usize, bytes: usize) -> usize {
    use windows_sys::Win32::System::Memory::{FILE_MAP_WRITE, MapViewOfFile};
    // SAFETY: a view of a section of ours.
    let at = unsafe { MapViewOfFile(section as *mut _, FILE_MAP_WRITE, 0, 0, bytes).Value as usize };
    assert_ne!(at, 0);
    crate::inplace::title_memory_view(at, bytes, section, 0);
    at
}

/// The title replaces the view at `at` by one of `section`, telling the
/// layer as the runtime does.
fn remap_view(at: usize, bytes: usize, section: usize) {
    use windows_sys::Win32::System::Memory::{FILE_MAP_WRITE, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFileEx, UnmapViewOfFile};
    let _changing = crate::watch::title_memory_remapping();
    crate::watch::title_memory_unmapping(at, bytes);
    // SAFETY: our view; then the section at the same address.
    unsafe {
        UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: at as *mut _ });
        let again = MapViewOfFileEx(section as *mut _, FILE_MAP_WRITE, 0, 0, bytes, at as *const _).Value as usize;
        assert_eq!(again, at, "the address was taken meanwhile");
    }
    crate::watch::title_memory_remapped(at, bytes);
    crate::inplace::title_memory_view(at, bytes, section, 0);
}

/// The queue path's mapper (tests): `from` is an address in [`QUEUE_POOL`]'s
/// view, mapped at `to` as the runtime's `map_alias` does.
static QUEUE_POOL: std::sync::Mutex<(usize, usize)> = std::sync::Mutex::new((0, 0));
fn queue_mapper(to: u64, from: u64, len: u64) -> bool {
    let (pool_at, pool_section) = *QUEUE_POOL.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(from as usize, pool_at, "the test maps the pool's first page");
    remap_view(to as usize, len as usize, pool_section);
    true
}

fn words(p: usize, n: usize) -> Vec<u32> {
    bytes(p as *const u8, n * 4).chunks(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

/// Runs a variant: (what the dispatch's destination shows, what the other
/// address the variant names shows), after the landing.
fn scenario_remap(how: Remap) -> Option<(Vec<u32>, Vec<u32>)> {
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc, VirtualFree};
    const N: usize = 64;
    const BYTES: usize = 1 << 16;
    let (mut a, mut b) = (Rig::new()?, Rig::new()?);
    let old = filled_section(BYTES, 0x2000);
    let new = filled_section(BYTES, 0x9000);
    // Where the dispatch writes, and the other address the variant changes or reads.
    let (dst_at, other_at) = match how {
        Remap::Other => (title_view(old, BYTES), title_view(filled_section(BYTES, 0x3000), BYTES)),
        Remap::Shared | Remap::AliasKept => {
            let (one, two) = (title_view(old, BYTES), title_view(old, BYTES));
            if how == Remap::Shared { (two, one) } else { (one, two) }
        }
        Remap::Freed => {
            // SAFETY: fresh memory of ours.
            let at = unsafe { VirtualAlloc(std::ptr::null(), BYTES, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) } as usize;
            assert_ne!(at, 0);
            crate::watch::title_memory_allocated(at, BYTES);
            // SAFETY: as above.
            unsafe {
                for i in 0..BYTES / 4 {
                    (at as *mut u32).add(i).write(0x2000 + i as u32);
                }
            }
            (at, at)
        }
        Remap::Queue => {
            let at = title_view(old, BYTES);
            let pool = title_view(new, BYTES);
            *QUEUE_POOL.lock().unwrap_or_else(|e| e.into_inner()) = (pool, new);
            crate::resource::use_page_mapper(queue_mapper);
            (at, at)
        }
    };
    let src = crate::resource::test_buffer((N * 4) as u64);
    let dst = crate::resource::test_buffer_at(dst_at as u64, BYTES as u64);
    // SAFETY: ours.
    unsafe {
        for i in 0..N {
            mapped(src).cast::<u32>().add(i).write(0x1000 + i as u32);
        }
    }
    let reader = Reader::new();
    reader.record(a.list, src, dst, N as u32);
    use std::sync::atomic::Ordering::Relaxed;
    crate::host::HOLD_LANDING.store(true, Relaxed);
    a.submit();
    // The card runs it meanwhile; its landing waits.
    std::thread::sleep(std::time::Duration::from_millis(300));
    match how {
        Remap::Other => remap_view(other_at, BYTES, new),
        Remap::Shared | Remap::AliasKept => remap_view(if how == Remap::Shared { other_at } else { dst_at }, BYTES, new),
        Remap::Freed => {
            crate::watch::title_memory_freed(dst_at, 0);
            // SAFETY: ours; then the same address taken again.
            unsafe {
                VirtualFree(dst_at as *mut _, 0, MEM_RELEASE);
                let again = VirtualAlloc(dst_at as *const _, BYTES, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) as usize;
                assert_eq!(again, dst_at, "the address was taken meanwhile");
                for i in 0..BYTES / 4 {
                    (dst_at as *mut u32).add(i).write(0x9000 + i as u32);
                }
            }
            crate::watch::title_memory_allocated(dst_at, BYTES);
        }
        Remap::Queue => {
            let (pool, _) = *QUEUE_POOL.lock().unwrap_or_else(|e| e.into_inner());
            let range = PageRange { kind: 0, start: 0, count: 1 };
            let batch = PageBatch { destination: dst_at as u64, count: 1, ranges: &range };
            assert_eq!(copy_page_mappings(b.queue, 1, &batch, pool as u64, 1, 0), S_OK);
        }
    }
    crate::host::HOLD_LANDING.store(false, Relaxed);
    b.submit();
    b.wait();
    a.wait();
    let got = (words(dst_at, N), words(other_at, N));
    let release = |o: This| slot::<extern "system" fn(This) -> u32>(o, 0x10)(o);
    for o in [src, dst] {
        release(o);
    }
    Some(got)
}

#[test]
fn coherence_4_variants_remaps_beside_a_held_landing() {
    let _turn = crate::indirect::tests::warp_turn();
    if !production_defaults() || !crate::shadow::relay() {
        eprintln!("scenario 4's variants need the relay: skipped");
        return;
    }
    let card: Vec<u32> = (0..64u32).map(|i| 0x1000 + i).collect();
    let new: Vec<u32> = (0..64u32).map(|i| 0x9000 + i).collect();
    let mut failed = Vec::new();
    let mut controls = Vec::new();
    for (how, broken) in [Remap::Other, Remap::Shared, Remap::AliasKept, Remap::Freed, Remap::Queue]
        .into_iter()
        .flat_map(|how| [(how, false), (how, true)])
    {
        // Broken mode: everything lands at its title address (the old way).
        crate::remapland::BREAK.store(broken, std::sync::atomic::Ordering::Relaxed);
        let got = scenario_remap(how);
        crate::remapland::BREAK.store(false, std::sync::atomic::Ordering::Relaxed);
        let Some((dst, other)) = got else { return };
        let (want_dst, want_other) = match how {
            // The landing lands where nothing changed.
            Remap::Other => (card.clone(), new.clone()),
            // B (the dispatch's view) has the card's bytes; A the new pages.
            Remap::Shared => (card.clone(), new.clone()),
            // A (the dispatch's view) has the new pages; B the card's bytes.
            Remap::AliasKept => (new.clone(), card.clone()),
            Remap::Freed | Remap::Queue => (new.clone(), new.clone()),
        };
        let ok = dst == want_dst && other == want_other;
        eprintln!(
            "T4 4 {how:?}{}: {} (dst {:#x}.., other {:#x}..)",
            if broken { " (broken mode)" } else { "" },
            if ok { "ok" } else { "WRONG" },
            dst[0],
            other[0]
        );
        if !broken && !ok {
            failed.push(how);
        }
        // The variants where the old way is wrong must fail in it.
        if broken && ok && matches!(how, Remap::AliasKept | Remap::Freed | Remap::Queue) {
            controls.push(how);
        }
    }
    assert!(failed.is_empty(), "scenario 4 variants wrong: {failed:?}");
    assert!(controls.is_empty(), "broken mode passed (the variant cannot fail): {controls:?}");
}

/// A console compute program, ours, that stores 9 into texels (x, 0) of the
/// 2D texture view at dword 0 of the descriptor table in user SGPR 4, x the
/// thread's index (image_store of four channels: the translator takes a
/// store of fewer only when it knows the view).
fn texel_program(threads: u16) -> Vec<u8> {
    let code: [u32; 9] = [
        0xBE85_0380,                           // s_mov_b32 s5, 0
        0x3D << 26 | 0x03 << 18 | 8 << 6 | 2,  // s_load_dwordx8 s[8:15], s[4:5], 0x0
        125 << 25,
        0x7E02_0280,                           // v_mov_b32 v1, 0
        0x7E04_0289,                           // v_mov_b32 v2, 9 (v[3:5] as they are)
        0xBF8C_0070,                           // s_waitcnt lgkmcnt(0)
        0xF020_3F08,                           // image_store v[2:5], v[0:1], s[8:15] dmask:0xf 2D glc
        0x0002_0200,
        0xBF81_0000,                           // s_endpgm
    ];
    // The container as copy_program builds it, with this code and one UAV
    // record.
    let mut program = Vec::new();
    let code: Vec<u8> = code.iter().flat_map(|w| w.to_le_bytes()).collect();
    let mut packet = vec![0u8; 0x1c];
    packet[0x0c..0x0e].copy_from_slice(&threads.to_le_bytes());
    packet[0x0e..0x10].copy_from_slice(&1u16.to_le_bytes());
    packet[0x10..0x12].copy_from_slice(&1u16.to_le_bytes());
    packet[0x12..0x14].copy_from_slice(&(1u16 << 4).to_le_bytes());
    packet[0x18..0x1c].copy_from_slice(&(5u32 << 1).to_le_bytes());
    let mut r = vec![0u8; 32];
    r[0] = 0x41;
    r[4] = 3; // UAV
    r[5] = 3; // a table
    r[16..20].copy_from_slice(&4u32.to_le_bytes()); // 2D
    r[20] = 8;
    r[21] = 4;
    r[22] = 1;
    r[24..28].copy_from_slice(&u32::MAX.to_le_bytes());
    let mut meta = vec![0u8; 0x18];
    meta[0..4].copy_from_slice(&0x403u32.to_le_bytes());
    meta[8..12].copy_from_slice(&((code.len() / 4) as u32).to_le_bytes());
    meta[0x14] = 0x40;
    meta[0x15] = 4;
    meta[0x16] = 1;
    meta.extend(r);
    let mut hash = vec![0u8; 32];
    hash[0] = 0x43;
    hash[4] = 0x7E; // not the copy program's
    meta.extend(hash);
    let size = meta.len() as u32;
    meta[4..8].copy_from_slice(&(size - 0x14).to_le_bytes());
    let parts: [(u32, &[u8]); 3] = [(0, &packet), (6, &code), (7, &meta)];
    let mut fspx = Vec::new();
    fspx.extend(b"FSPX");
    fspx.extend(1u32.to_le_bytes());
    fspx.extend(3u32.to_le_bytes());
    fspx.extend(0u32.to_le_bytes());
    let mut at = 0x10 + 16 * parts.len();
    for (kind, body) in &parts {
        fspx.extend(kind.to_le_bytes());
        fspx.extend((at as u32).to_le_bytes());
        fspx.extend((body.len() as u32).to_le_bytes());
        fspx.extend(0u32.to_le_bytes());
        at += body.len();
    }
    for (_, body) in &parts {
        fspx.extend(*body);
    }
    let total = (fspx.len() as u32 + 0x20 + 4 + 8).to_le_bytes();
    program.extend(b"DXBC");
    program.extend([0u8; 16]);
    program.extend(1u16.to_le_bytes());
    program.extend(0u16.to_le_bytes());
    program.extend(total);
    program.extend(1u32.to_le_bytes());
    program.extend(0x24u32.to_le_bytes());
    program.extend(b"DXIL");
    program.extend((fspx.len() as u32).to_le_bytes());
    program.extend(fspx);
    program
}

#[test]
fn coherence_the_texel_program_translates() {
    let shader = victory_shader::emit::translate(&texel_program(64)).unwrap_or_else(|e| panic!("does not translate: {e}"));
    assert!(!shader.dxil.is_empty());
}

/// Scenario 4's texture twin (DexNom PR #63, cgbase's #1170 water
/// read-back): a dispatch writes a texture of a kind copied back
/// (`crate::texback`, 256x256 R32_FLOAT) placed in a section's view; when
/// `remap`, the title maps other pages there before the read-back lands
/// (`early`: between recording and submission). Returns what the texture's
/// title memory shows after, as dwords.
fn scenario_texture(remap: bool, early: bool) -> Option<Vec<u32>> {
    const BYTES: usize = 1 << 20;
    let (mut a, mut b) = (Rig::new()?, Rig::new()?);
    let old = filled_section(BYTES, 0x2000);
    let new = filled_section(BYTES, 0x9000);
    let at = title_view(old, BYTES);
    let (texture, size) = crate::resource::test_texture_at(at as u64, 256, 256, 41);
    assert!(size > 0 && size <= BYTES, "the texture takes {size} bytes");
    // The program, bound through the heap's first slot.
    let reader = Reader::new();
    let container = texel_program(64);
    let head = ComputeHead { root: std::ptr::null(), code: container.as_ptr(), size: container.len() };
    let mut pipeline = std::ptr::null();
    assert_eq!(crate::pipeline::create_compute(std::ptr::null(), (&raw const head).cast(), &crate::pipeline::PIPELINE_IIDS[0], &mut pipeline), S_OK);
    let started = std::time::Instant::now();
    while crate::pipeline::host_pipeline(pipeline).is_none() {
        assert!(started.elapsed().as_secs() < 60, "the texel program got no host pipeline");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let start = slot::<extern "system" fn(This) -> u64>(reader.heap, 0x48)(reader.heap);
    let uav: [u32; 10] = [41, 4, 0, 0, 0, 0, 0, 0, 0, 0];
    crate::descriptor::create_uav(std::ptr::null(), texture, std::ptr::null(), &uav, start);
    slot::<extern "system" fn(This, This)>(a.list, 0xc8)(a.list, pipeline);
    slot::<extern "system" fn(This, u32, *const This)>(a.list, 0x100)(a.list, 1, &reader.heap);
    let gpu = slot::<extern "system" fn(This) -> u64>(reader.heap, 0x50)(reader.heap);
    slot::<extern "system" fn(This, u32, u64)>(a.list, 0x118)(a.list, 1, gpu);
    slot::<extern "system" fn(This, u32, u32, u32)>(a.list, 0x70)(a.list, 1, 1, 1);
    use std::sync::atomic::Ordering::Relaxed;
    if remap && early {
        remap_view(at, BYTES, new);
    }
    crate::host::HOLD_LANDING.store(true, Relaxed);
    a.submit();
    std::thread::sleep(std::time::Duration::from_millis(300));
    if remap && !early {
        remap_view(at, BYTES, new);
    }
    crate::host::HOLD_LANDING.store(false, Relaxed);
    b.submit();
    b.wait();
    a.wait();
    let got = words(at, size / 4);
    let release = |o: This| slot::<extern "system" fn(This) -> u32>(o, 0x10)(o);
    release(pipeline);
    release(texture);
    Some(got)
}

#[test]
fn coherence_4t_a_texture_read_back_keeps_off_pages_remapped_since() {
    let _turn = crate::indirect::tests::warp_turn();
    if !production_defaults() || !crate::shadow::relay() {
        eprintln!("scenario 4t needs the relay: skipped");
        return;
    }
    let Some(plain) = scenario_texture(false, false) else { return };
    let fill = |base: u32| (0..plain.len() as u32).map(|i| base + i).collect::<Vec<u32>>();
    let changed = plain.iter().zip(fill(0x2000)).filter(|(a, b)| *a != b).count();
    eprintln!("T4 4t: the read-back changed {changed} dwords of the texture's title memory");
    assert!(changed > 0, "the read-back landed nothing: the scenario cannot see one");
    eprintln!("T4 4t: after a plain read-back the first dwords are {:x?}, dword 0x10000-ish {:x?}", &plain[..2], plain.get(plain.len() / 2));
    // Remapped after submission, before the read-back lands: the console's
    // card wrote the old pages; the new ones keep what they hold.
    let got = scenario_texture(true, false).expect("the same host");
    assert!(got == fill(0x9000), "the read-back landed on pages remapped before it landed");
    use std::sync::atomic::Ordering::Relaxed;
    crate::texback::BREAK_TICKETS.store(true, Relaxed);
    let broken = scenario_texture(true, false).expect("the same host");
    crate::texback::BREAK_TICKETS.store(false, Relaxed);
    assert!(broken != fill(0x9000), "the broken mode (remaps leave tickets valid) passed: the scenario cannot fail");
    // Remapped between recording and submission: the console's card runs
    // the list after the remap and writes the new pages, so the read-back
    // lands there.
    let early = scenario_texture(true, true).expect("the same host");
    assert_eq!(early[0], 9, "the read-back of a list submitted after the remap did not land on the new pages");
}

/// Scenario 4p: the dispatch writes only row 0 of the 256x256 texture; once
/// the read-back has landed every other texel holds what title memory held
/// (the console's card wrote 64 texels and left the rest). Fails unless the
/// host copy is seeded from title memory (`VICTORY_TEXTURE_BACK_SEED`):
/// without it the read-back brings back zeros there.
#[test]
fn coherence_4p_a_partial_texture_write_keeps_the_other_texels() {
    let _turn = crate::indirect::tests::warp_turn();
    if !production_defaults() || !crate::shadow::relay() {
        eprintln!("scenario 4p needs the relay: skipped");
        return;
    }
    use std::sync::atomic::Ordering::Relaxed;
    let run = |seed: bool| {
        crate::texback::SEED.store(seed, Relaxed);
        let got = scenario_texture(false, false);
        crate::texback::SEED.store(false, Relaxed);
        got
    };
    let Some(seeded) = run(true) else { return };
    let fill: Vec<u32> = (0..seeded.len() as u32).map(|i| 0x2000 + i).collect();
    let differ = |got: &[u32]| got.iter().zip(&fill).filter(|(a, b)| a != b).count();
    let written = seeded.iter().zip(&fill).filter(|(a, b)| a != b).filter(|(a, _)| **a == 9).count();
    eprintln!("T4 4p: seeded, {} dwords differ from title memory, {written} of them the texels written", differ(&seeded));
    assert_eq!((differ(&seeded), written), (64, 64), "the read-back changed more than the 64 texels written");
    let unseeded = run(false).expect("the same host");
    eprintln!("T4 4p: not seeded, {} dwords differ", differ(&unseeded));
    assert!(differ(&unseeded) > 64, "the broken mode (no seed) passed: the scenario cannot fail");
}

/// Scenario 9 (VIctory PR #3125): title memory whose 64 KiB block has its
/// first 4 KiB reserved and the rest committed (write-watched, as the
/// title's heaps); a buffer in the committed part is read by the card, then
/// written and read again: both reads must have the bytes (not zeros of a
/// block taken for unmapped).
fn scenario_9() -> Option<(Vec<u32>, Vec<u32>)> {
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc};
    const MEM_WRITE_WATCH: u32 = 0x20_0000;
    const N: usize = 64;
    let _ = Rig::new()?;
    // SAFETY: a fresh reservation, its tail committed.
    let p = unsafe {
        let p = VirtualAlloc(std::ptr::null(), 1 << 16, MEM_RESERVE | MEM_WRITE_WATCH, PAGE_READWRITE) as usize;
        assert_ne!(p, 0);
        assert_ne!(VirtualAlloc((p + 4096) as *const _, (1 << 16) - 4096, MEM_COMMIT, PAGE_READWRITE) as usize, 0);
        p
    };
    let at = p + 4096;
    crate::watch::title_memory_allocated(p, 1 << 16);
    let src = crate::resource::test_buffer_at(at as u64, (N * 4) as u64);
    let dst = crate::resource::test_buffer((N * 4) as u64);
    let reader = Reader::new();
    let read = |base: u32| -> Vec<u32> {
        for i in 0..N {
            // SAFETY: committed title memory.
            unsafe { (at as *mut u32).add(i).write(base + i as u32) };
        }
        let mut rig = Rig::new().expect("the same host");
        // SAFETY: ours.
        unsafe { mapped(dst).write_bytes(0xEE, N * 4) };
        reader.record(rig.list, src, dst, N as u32);
        rig.submit_and_wait();
        words(mapped(dst) as usize, N)
    };
    let got = (read(0x1000), read(0x2000));
    let release = |o: This| slot::<extern "system" fn(This) -> u32>(o, 0x10)(o);
    release(src);
    release(dst);
    Some(got)
}

#[test]
fn coherence_9_a_partly_committed_block_is_read_and_followed() {
    let _turn = crate::indirect::tests::warp_turn();
    let Some((first, second)) = scenario_9() else { return };
    let want = |base: u32| (0..64u32).map(|i| base + i).collect::<Vec<_>>();
    assert_eq!(first, want(0x1000), "the first read of a partly committed block");
    assert_eq!(second, want(0x2000), "the read after a write into a partly committed block");
}

/// The host trace (`crate::hosttrace`) records a dispatch's submission: its
/// begin and end, the shader-written range of the destination's copy, and
/// the refresh of the source's.
#[test]
fn host_trace_records_a_submission_s_steps() {
    let _turn = crate::indirect::tests::warp_turn();
    let Some(mut rig) = Rig::new() else { return };
    const N: usize = 64 * 4;
    let (src, dst) = (crate::resource::test_buffer(N as u64), crate::resource::test_buffer(N as u64));
    let reader = Reader::new();
    let keep = std::env::var_os("VICTORY_HOST_TRACE_TEST_DIR");
    let dir = keep.clone().map_or_else(|| std::env::temp_dir().join(format!("hosttrace-test-{}", std::process::id())), std::path::PathBuf::from);
    crate::hosttrace::test_record(&dir, true);
    reader.record(rig.list, src, dst, (N / 4) as u32);
    rig.submit_and_wait();
    crate::hosttrace::test_record(&dir, false);
    let trace = crate::hosttrace::read(&dir.join("trace.bin")).unwrap();
    if keep.is_none() {
        let _ = std::fs::remove_dir_all(&dir);
    }
    use crate::hosttrace::{Kind, step};
    let kinds: Vec<u64> = trace.iter().map(|r| r.0).collect();
    let steps: Vec<u64> = trace.iter().filter(|r| r.0 == Kind::Step as u64).map(|r| r.1[0]).collect();
    eprintln!("host trace: {} records, kinds {kinds:?}, steps {steps:?}", trace.len());
    // (Its end is recorded on the path that prepares it; the synchronous one
    // of the crate's test defaults has none, which the bench allows for.)
    assert!(kinds.contains(&(Kind::Submission as u64)), "no submission recorded");
    assert!(steps.contains(&step::GPU_WRITE), "the dispatch's shader write is not recorded");
    let moved = trace.iter().filter(|r| r.0 == Kind::Moved as u64).count();
    eprintln!("host trace: {moved} moves recorded");
    let release = |o: This| slot::<extern "system" fn(This) -> u32>(o, 0x10)(o);
    release(src);
    release(dst);
}

/// Scenario 10 (peppa's VICTORY_SKIP_WC_BACK + VICTORY_SKIP_WC_KEEP, 6035add /
/// ca2432b): a dispatch writes `words` dwords of a title buffer in memory the
/// title reserved write-combining; whether the CPU then sees them. Only with
/// VICTORY_SKIP_WC_BACK=1 in the environment (the switch is read once).
fn scenario_wc(words: usize) -> Option<bool> {
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc, VirtualFree};
    let bytes = (words * 4).next_multiple_of(1 << 16);
    let mut rig = Rig::new()?;
    // SAFETY: fresh title memory of ours.
    let at = unsafe { VirtualAlloc(std::ptr::null(), bytes, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) } as usize;
    assert_ne!(at, 0);
    crate::watch::title_memory_allocated(at, bytes);
    // Reserved write-combining by the title (PAGE_READWRITE | PAGE_WRITECOMBINE).
    crate::census::title_memory_reserved(at, bytes, 0, 0, 0x404);
    let src = crate::resource::test_buffer((words * 4) as u64);
    let dst = crate::resource::test_buffer_at(at as u64, bytes as u64);
    // SAFETY: ours.
    unsafe {
        for i in 0..words {
            mapped(src).cast::<u32>().add(i).write(0x5000 + i as u32);
        }
    }
    let reader = Reader::new();
    reader.record(rig.list, src, dst, words as u32);
    rig.submit_and_wait();
    // Two more submissions: whatever lands late has landed.
    for _ in 0..2 {
        let mut frame = Rig::new().expect("the same host");
        frame.submit_and_wait();
    }
    let got = words_at(at, 64.min(words));
    let release = |o: This| slot::<extern "system" fn(This) -> u32>(o, 0x10)(o);
    release(src);
    release(dst);
    // SAFETY: ours.
    unsafe { VirtualFree(at as *mut _, 0, MEM_RELEASE) };
    Some(got == (0..64.min(words) as u32).map(|i| 0x5000 + i).collect::<Vec<_>>())
}

fn words_at(p: usize, n: usize) -> Vec<u32> {
    bytes(p as *const u8, n * 4).chunks(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

/// Scenario 10: what the title reads back on the CPU (small results:
/// exposure, counts, visibility lists) must land even with the
/// write-combining skip on; that is what VICTORY_SKIP_WC_KEEP keeps.
/// Runs only with VICTORY_SKIP_WC_BACK=1; with VICTORY_SKIP_WC_KEEP below the
/// small range's size (0) the small range must NOT land (the control), and a
/// declared range over KEEP does not land by design (the experiment's known
/// risk: a CPU read of it sees old bytes).
#[test]
fn coherence_10_write_combining_skip_keeps_small_read_backs() {
    let _turn = crate::indirect::tests::warp_turn();
    if !production_defaults() || !crate::census::skip_wc_back() {
        eprintln!("scenario 10 needs VICTORY_SKIP_WC_BACK=1: skipped");
        return;
    }
    let keep: usize = std::env::var("VICTORY_SKIP_WC_KEEP").ok().and_then(|v| v.parse().ok()).unwrap_or(1 << 20);
    let Some(small) = scenario_wc(256) else { return };
    let large = scenario_wc(1 << 19).expect("the same host");
    eprintln!("T4 10: KEEP {keep}: small (1 KiB) landed {small}, large (2 MiB) landed {large}");
    if keep >= 1024 {
        assert!(small, "a small result the title reads back did not land with KEEP {keep}");
    } else {
        assert!(!small, "the control (KEEP {keep}) landed the small range: the scenario cannot fail");
    }
    if keep < 2 << 20 {
        eprintln!("T4 10: the 2 MiB range is left on the card by design (landed {large})");
    }
}

/// A console compute program, ours: loads texel (0, 0) of the 2D texture
/// view at dword 0 of the table in user SGPR 4 and stores its first channel
/// at dword 0 of the raw buffer view at dword 8 (image_load, then
/// buffer_store_dword).
fn texel_read_program() -> Vec<u8> {
    let code: [u32; 14] = [
        0xBE85_0380,                           // s_mov_b32 s5, 0
        0x3D << 26 | 0x03 << 18 | 8 << 6 | 2,  // s_load_dwordx8 s[8:15], s[4:5], 0x0
        125 << 25,
        0x3D << 26 | 0x02 << 18 | 16 << 6 | 2, // s_load_dwordx4 s[16:19], s[4:5], 0x20
        125 << 25 | 0x20,
        0x7E00_0280,                           // v_mov_b32 v0, 0
        0x7E02_0280,                           // v_mov_b32 v1, 0
        0xBF8C_0070,                           // s_waitcnt lgkmcnt(0)
        0xF000_3F88,                           // image_load v[2:5], v[0:1], s[8:15] dmask:0xf 2D glc dlc
        0x0002_0200,
        0xBF8C_0070,                           // s_waitcnt (all)
        0x38 << 26 | 0x1C << 18 | 1 << 12,     // buffer_store_dword v2, v0, s[16:19], 0 offen
        0x80 << 24 | 4 << 16 | 2 << 8,
        0xBF81_0000,                           // s_endpgm
    ];
    let code: Vec<u8> = code.iter().flat_map(|w| w.to_le_bytes()).collect();
    let mut packet = vec![0u8; 0x1c];
    packet[0x0c..0x0e].copy_from_slice(&64u16.to_le_bytes());
    packet[0x0e..0x10].copy_from_slice(&1u16.to_le_bytes());
    packet[0x10..0x12].copy_from_slice(&1u16.to_le_bytes());
    packet[0x12..0x14].copy_from_slice(&(1u16 << 4).to_le_bytes());
    packet[0x14..0x18].copy_from_slice(&1u32.to_le_bytes()); // 16 VGPRs
    packet[0x18..0x1c].copy_from_slice(&(5u32 << 1).to_le_bytes());
    let record = |kind: u8, table: u32, dim: u32, dwords: u8| {
        let mut r = vec![0u8; 32];
        r[0] = 0x41;
        r[4] = kind;
        r[5] = 3;
        r[8..12].copy_from_slice(&table.to_le_bytes());
        r[16..20].copy_from_slice(&dim.to_le_bytes());
        r[20] = dwords;
        r[21] = 4;
        r[22] = 1;
        r[24..28].copy_from_slice(&u32::MAX.to_le_bytes());
        r
    };
    let mut meta = vec![0u8; 0x18];
    meta[0..4].copy_from_slice(&0x403u32.to_le_bytes());
    meta[8..12].copy_from_slice(&((code.len() / 4) as u32).to_le_bytes());
    meta[0x14] = 0x40;
    meta[0x15] = 4;
    meta[0x16] = 2;
    meta.extend(record(0, 0, 4, 8));
    meta.extend(record(3, 8, 1, 4));
    let mut hash = vec![0u8; 32];
    hash[0] = 0x43;
    hash[4] = 0x11;
    meta.extend(hash);
    let size = meta.len() as u32;
    meta[4..8].copy_from_slice(&(size - 0x14).to_le_bytes());
    let parts: [(u32, &[u8]); 3] = [(0, &packet), (6, &code), (7, &meta)];
    let mut fspx = Vec::new();
    fspx.extend(b"FSPX");
    fspx.extend(1u32.to_le_bytes());
    fspx.extend(3u32.to_le_bytes());
    fspx.extend(0u32.to_le_bytes());
    let mut at = 0x10 + 16 * parts.len();
    for (kind, body) in &parts {
        fspx.extend(kind.to_le_bytes());
        fspx.extend((at as u32).to_le_bytes());
        fspx.extend((body.len() as u32).to_le_bytes());
        fspx.extend(0u32.to_le_bytes());
        at += body.len();
    }
    for (_, body) in &parts {
        fspx.extend(*body);
    }
    let total = (fspx.len() as u32 + 0x20 + 4 + 8).to_le_bytes();
    let mut program = Vec::new();
    program.extend(b"DXBC");
    program.extend([0u8; 16]);
    program.extend(1u16.to_le_bytes());
    program.extend(0u16.to_le_bytes());
    program.extend(total);
    program.extend(1u32.to_le_bytes());
    program.extend(0x24u32.to_le_bytes());
    program.extend(b"DXIL");
    program.extend((fspx.len() as u32).to_le_bytes());
    program.extend(fspx);
    program
}

#[test]
fn coherence_the_texel_read_program_translates() {
    let shader = victory_shader::emit::translate(&texel_read_program()).unwrap_or_else(|e| panic!("does not translate: {e}"));
    assert!(!shader.dxil.is_empty());
}

/// Scenario 11 (lead 27 Nov, behind peppa 8c283dd): a texture the title fills
/// lies in VIEW memory; the card reads it, the title writes texel (0, 0)
/// through the view right after, and the card's next read must have the new
/// bytes. The texture's refresh first asks without the guards (port 6 says
/// "not watched" for view memory there) and must then ask with them.
/// Returns (first read, second read).
/// `recorded_first`: the second read's list is recorded BEFORE the title's
/// write and submitted after it (the general case: the list was clean when
/// recorded; without VICTORY_THIN recording really happens then).
fn scenario_11(recorded_first: bool) -> Option<(u32, u32)> {
    const BYTES: usize = 1 << 20;
    let _ = Rig::new()?;
    let (_section, title, _runtime) = two_views(BYTES);
    // SAFETY: inside the view.
    unsafe { (title as *mut u32).write(0x1111_1111) };
    let (texture, size) = crate::resource::test_texture_flags_at(title as u64, 64, 64, 42, 0);
    assert!(size > 0 && size <= BYTES);
    let dst = crate::resource::test_buffer(256);
    let reader = Reader::new();
    let container = texel_read_program();
    let head = ComputeHead { root: std::ptr::null(), code: container.as_ptr(), size: container.len() };
    let mut pipeline = std::ptr::null();
    assert_eq!(crate::pipeline::create_compute(std::ptr::null(), (&raw const head).cast(), &crate::pipeline::PIPELINE_IIDS[0], &mut pipeline), S_OK);
    let started = std::time::Instant::now();
    while crate::pipeline::host_pipeline(pipeline).is_none() {
        assert!(started.elapsed().as_secs() < 60, "the texel read program got no host pipeline");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let step = u64::from(crate::descriptor::increment_size(std::ptr::null(), 0));
    let start = slot::<extern "system" fn(This) -> u64>(reader.heap, 0x48)(reader.heap);
    // Texture2D SRV of R32_UINT (42): format, dimension, mapping, then Texture2D (mip 0, 1 level).
    let srv: [u32; 10] = [42, 4, 0x1688, 0, 0, 1, 0, 0, 0, 0];
    crate::descriptor::create_srv(std::ptr::null(), texture, &srv, start);
    let uav: [u32; 10] = [39, 1, 0, 0, 64, 0, 0, 0, 1, 0];
    crate::descriptor::create_uav(std::ptr::null(), dst, std::ptr::null(), &uav, start + step);
    // The title writes texel (0, 0) through the view (guarded: a fault, then the write).
    let write = || {
        // SAFETY: inside the view.
        unsafe { (title as *mut u32).write(0x2222_2222) };
    };
    let read = |between: Option<&dyn Fn()>| -> u32 {
        let mut rig = Rig::new().expect("the same host");
        // SAFETY: ours.
        unsafe { mapped(dst).write_bytes(0xEE, 256) };
        slot::<extern "system" fn(This, This)>(rig.list, 0xc8)(rig.list, pipeline);
        slot::<extern "system" fn(This, u32, *const This)>(rig.list, 0x100)(rig.list, 1, &reader.heap);
        let gpu = slot::<extern "system" fn(This) -> u64>(reader.heap, 0x50)(reader.heap);
        slot::<extern "system" fn(This, u32, u64)>(rig.list, 0x118)(rig.list, 1, gpu);
        slot::<extern "system" fn(This, u32, u32, u32)>(rig.list, 0x70)(rig.list, 1, 1, 1);
        if let Some(between) = between {
            between();
        }
        rig.submit_and_wait();
        words(mapped(dst) as usize, 1)[0]
    };
    let first = read(None);
    let second = if recorded_first {
        read(Some(&write))
    } else {
        write();
        if std::env::var_os("VICTORY_T4_NEXT_FRAME").is_some() {
            crate::frame::test_advance();
        }
        read(None)
    };
    if std::env::var_os("VICTORY_T4_THIRD").is_some() {
        eprintln!("T4 11: third read {:#x}", read(None));
    }
    let release = |o: This| slot::<extern "system" fn(This) -> u32>(o, 0x10)(o);
    release(pipeline);
    release(texture);
    release(dst);
    Some((first, second))
}

#[test]
fn coherence_11_a_cpu_write_to_a_texture_in_view_memory_reaches_the_next_read() {
    let _turn = crate::indirect::tests::warp_turn();
    if !production_defaults() {
        return;
    }
    for recorded_first in [false, true] {
        let Some((first, second)) = scenario_11(recorded_first) else { return };
        eprintln!("T4 11 (recorded first {recorded_first}): first {first:#x}, after the CPU write {second:#x}");
        assert_eq!(first, 0x1111_1111, "the texture's first read");
        assert_eq!(second, 0x2222_2222, "a CPU write to the texture's view memory did not reach the next read (recorded first {recorded_first})");
    }
    use std::sync::atomic::Ordering::Relaxed;
    // The late uploads off (the old way): how the recorded-first case does
    // without them (said, not judged: other orders may hide it).
    crate::texture::BREAK_LATE_UPLOADS.store(true, Relaxed);
    let without = scenario_11(true);
    crate::texture::BREAK_LATE_UPLOADS.store(false, Relaxed);
    eprintln!("T4 11: without late uploads, recorded first: {without:x?}");
    // With textures refreshed in front (VICTORY_JOIN_PARTS > 1, the shipping
    // set) the old way is a list late: the control.
    if crate::host::textures_in_front() {
        assert_ne!(without.map(|w| w.1), Some(0x2222_2222), "without late uploads the front-pass case passed: the control cannot fail");
    }
    crate::texture::BREAK_TEXTURE_FALLBACK.store(true, Relaxed);
    let broken = scenario_11(false);
    crate::texture::BREAK_TEXTURE_FALLBACK.store(false, Relaxed);
    let (_, broken) = broken.expect("the same host");
    eprintln!("T4 11: broken mode reads {broken:#x}");
    assert_ne!(broken, 0x2222_2222, "the broken mode (no guarded fallback) passed: the scenario cannot fail");
}

// ---- Neptune's unified-memory witnesses (ext/neptune_v102_src docs/unified-memory-tests.md) as T4 scenarios
// (lab 2026-11-28, UMA_PLAN.md). Each is a race-free title program with one required result.

impl Reader {
    /// A reader of `threads` threads a group (a group of fewer than 64: threads past them do not run).
    fn with_threads(threads: u16) -> Reader {
        let null = std::ptr::null();
        let desc = HeapDesc { kind: 0, count: 16, flags: 1, nodes: 0 };
        let mut heap = null;
        let hr = crate::descriptor::create_heap(null, (&raw const desc).cast(), &crate::descriptor::HEAP_IIDS[0], &mut heap);
        assert_eq!(hr, S_OK);
        let container = copy_program(threads);
        let head = ComputeHead { root: null, code: container.as_ptr(), size: container.len() };
        let mut pipeline = null;
        let hr = crate::pipeline::create_compute(null, (&raw const head).cast(), &crate::pipeline::PIPELINE_IIDS[0], &mut pipeline);
        assert_eq!(hr, S_OK);
        let started = std::time::Instant::now();
        while crate::pipeline::host_pipeline(pipeline).is_none() {
            assert!(started.elapsed().as_secs() < 60, "the copy program got no host pipeline");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        Reader { heap, pipeline, container }
    }

    /// Views in slots `2k` (source) and `2k + 1` (destination): `src_n` dwords of `src` from dword
    /// `src_first`, `dst_n` dwords of `dst` from dword `dst_first` (raw buffer views).
    fn views_range(&self, k: u64, src: This, src_first: u32, src_n: u32, dst: This, dst_first: u32, dst_n: u32) {
        let step = u64::from(crate::descriptor::increment_size(std::ptr::null(), 0));
        let start = slot::<extern "system" fn(This) -> u64>(self.heap, 0x48)(self.heap) + 2 * k * step;
        // D3D12's SRV (buffer part from dword 4: FirstElement, NumElements, stride, flags) and UAV
        // (from dword 2: FirstElement, NumElements, stride, counter offset, flags) as dwords.
        let srv: [u32; 10] = [39, 1, 0x1688, 0, src_first, 0, src_n, 0, 1, 0];
        let uav: [u32; 10] = [39, 1, dst_first, 0, dst_n, 0, 0, 0, 1, 0];
        crate::descriptor::create_srv(std::ptr::null(), src, &srv, start);
        crate::descriptor::create_uav(std::ptr::null(), dst, std::ptr::null(), &uav, start + step);
    }

    /// One group over the views in slots `2k`, `2k + 1`.
    fn dispatch_one(&self, list: This, k: u64) {
        self.bind(list, k);
        slot::<extern "system" fn(This, u32, u32, u32)>(list, 0x70)(list, 1, 1, 1);
    }
}

/// W1 and W1b: five words in one protection unit (one buffer, one page). The card stores some of
/// them (`gpu`: per dispatch (first dword, threads = dwords stored, dwords its destination view
/// binds from `first`): the bound range may hold words the dispatch does not store); after
/// submission, before the
/// fence, the CPU stores the others (`cpu`). After the fence every word holds the side's value
/// that stored it: a copy-back of the whole stretch (or of the whole bound range) would put the
/// CPU's words back to what the card's copy held. Returns the five words.
fn witness_1(gpu: &[(u32, u32, u32)], cpu: &[u32], held: bool) -> Option<Vec<u32>> {
    let mut rig = Rig::new()?;
    const N: usize = 5;
    let (src, dst) = (crate::resource::test_buffer(256), crate::resource::test_buffer(256));
    let (s, d) = (mapped(src), mapped(dst));
    // SAFETY: 256 bytes each, ours.
    unsafe {
        for i in 0..N {
            s.cast::<u32>().add(i).write(0x100 + i as u32);
            d.cast::<u32>().add(i).write(0);
        }
    }
    let threads = gpu.iter().map(|&(_, n, _)| n).max().unwrap_or(1) as u16;
    let reader = Reader::with_threads(threads);
    for (k, &(first, n, bound)) in gpu.iter().enumerate() {
        assert_eq!(u32::from(threads), n, "one program: every dispatch stores as many dwords");
        reader.views_range(k as u64, src, first, n, dst, first, bound);
        reader.dispatch_one(rig.list, k as u64);
    }
    // `held`: the landing of what the card wrote waits (`host::HOLD_LANDING`) until the CPU has
    // stored, so the card has run the list and its copy of the unit is older than the CPU's
    // store: the order the explorer of Neptune's model finds, made certain here.
    use std::sync::atomic::Ordering::Relaxed;
    if held {
        crate::host::HOLD_LANDING.store(true, Relaxed);
    }
    rig.submit();
    if held {
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
    for &w in cpu {
        // SAFETY: inside the buffer.
        unsafe { d.cast::<u32>().add(w as usize).write(0xC0 + w) };
    }
    crate::host::HOLD_LANDING.store(false, Relaxed);
    // A later submission (the copy-back may land at the next one).
    let mut later = Rig::new().expect("the same host");
    later.submit();
    later.wait();
    rig.wait();
    let got = words(d as usize, N);
    let release = |o: This| slot::<extern "system" fn(This) -> u32>(o, 0x10)(o);
    release(src);
    release(dst);
    Some(got)
}

/// W1: the card stores words 1 to 4 through a view of all five, the CPU word 5 after submission:
/// all five hold.
#[test]
fn coherence_w1_a_cpu_store_beside_a_dispatchs_stores_in_one_unit_survives() {
    let _turn = crate::indirect::tests::warp_turn();
    for held in [false, true] {
        let Some(got) = witness_1(&[(0, 4, 5)], &[4], held) else { return };
        eprintln!("T4 W1 (landing held {held}): {got:x?}");
        assert_eq!(got, vec![0x100, 0x101, 0x102, 0x103, 0xC4], "W1 (landing held {held}): a word lost (the CPU's word 5 or a card store)");
    }
}

/// W1b: the card stores words 1, 2, 4 and 5 (two dispatches of one list; the first one's view binds
/// all five), the CPU word 3 after submission, between them: all five hold. Catches a write-back of the stretch from the card's
/// first word to its last.
#[test]
fn coherence_w1b_a_cpu_store_between_a_lists_stores_in_one_unit_survives() {
    let _turn = crate::indirect::tests::warp_turn();
    for held in [false, true] {
        let Some(got) = witness_1(&[(0, 2, 5), (3, 2, 2)], &[2], held) else { return };
        eprintln!("T4 W1b (landing held {held}): {got:x?}");
        assert_eq!(got, vec![0x100, 0x101, 0xC2, 0x103, 0x104], "W1b (landing held {held}): a word lost (the CPU's word 3 or a card store)");
    }
}

/// W1 and W1b with the CPU's store made inside the landing, after it started and before its
/// stores (`shadow::DURING_LANDING`, called by `land::piece` and `shadow::put_changed`): the race
/// a write-back of whole parts loses. Returns the five words and whether the store was made (a
/// landing covered the buffer).
fn witness_1_during(gpu: &[(u32, u32, u32)], cpu: &[u32]) -> Option<(Vec<u32>, bool)> {
    let mut rig = Rig::new()?;
    const N: usize = 5;
    let (src, dst) = (crate::resource::test_buffer(256), crate::resource::test_buffer(256));
    let (s, d) = (mapped(src), mapped(dst));
    // SAFETY: 256 bytes each, ours.
    unsafe {
        for i in 0..N {
            s.cast::<u32>().add(i).write(0x100 + i as u32);
            d.cast::<u32>().add(i).write(0);
        }
    }
    let threads = gpu.iter().map(|&(_, n, _)| n).max().unwrap_or(1) as u16;
    let reader = Reader::with_threads(threads);
    for (k, &(first, n, bound)) in gpu.iter().enumerate() {
        reader.views_range(k as u64, src, first, n, dst, first, bound);
        reader.dispatch_one(rig.list, k as u64);
    }
    let stored = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    {
        let (stored, d, cpu) = (stored.clone(), d as usize, cpu.to_vec());
        *crate::shadow::DURING_LANDING.lock().unwrap_or_else(|e| e.into_inner()) = Some(Box::new(move |at, len| {
            if at <= d && d + 4 * N <= at + len && !stored.swap(true, std::sync::atomic::Ordering::Relaxed) {
                for &w in &cpu {
                    // SAFETY: inside the buffer (title memory the landing has read).
                    unsafe { (d as *mut u32).add(w as usize).write(0xC0 + w) };
                }
            }
        }));
    }
    rig.submit_and_wait();
    let mut later = Rig::new().expect("the same host");
    later.submit_and_wait();
    *crate::shadow::DURING_LANDING.lock().unwrap_or_else(|e| e.into_inner()) = None;
    let got = words(d as usize, N);
    let release = |o: This| slot::<extern "system" fn(This) -> u32>(o, 0x10)(o);
    release(src);
    release(dst);
    Some((got, stored.load(std::sync::atomic::Ordering::Relaxed)))
}

/// W1 and W1b inside the landing: the CPU's word (5, or 3 between the card's), stored after the
/// landing started, survives. Broken mode (`BREAK_WHOLE_BACK`): the landing puts what the card's
/// copy holds over every part whole (the bound range, as an old whole-range read-back did), which
/// must lose the CPU's word in both.
#[test]
fn coherence_w1_during_a_cpu_store_inside_the_landing_survives_and_the_control_fails() {
    let _turn = crate::indirect::tests::warp_turn();
    use std::sync::atomic::Ordering::Relaxed;
    for (gpu, cpu, want, control) in [
        (&[(0u32, 4u32, 5u32)][..], &[4u32][..], vec![0x100, 0x101, 0x102, 0x103, 0xC4], true),
        (&[(0, 2, 5), (3, 2, 2)][..], &[2][..], vec![0x100, 0x101, 0xC2, 0x103, 0x104], true),
    ] {
        let Some((got, stored)) = witness_1_during(gpu, cpu) else { return };
        eprintln!("T4 W1 during (cpu {cpu:?}): {got:x?}, stored inside the landing {stored}");
        assert!(stored, "no landing through put_changed covered the buffer: the witness did not run its race");
        assert_eq!(got, want, "W1 during (cpu {cpu:?}): a word lost");
        if !control {
            continue;
        }
        crate::shadow::BREAK_WHOLE_BACK.store(true, Relaxed);
        let broken = witness_1_during(gpu, cpu);
        crate::shadow::BREAK_WHOLE_BACK.store(false, Relaxed);
        let (broken, _) = broken.expect("the same host");
        eprintln!("T4 W1 during, broken mode (whole stretch): {broken:x?}");
        assert_ne!(broken, want, "the broken mode (whole-stretch landing) passed: the witness cannot fail");
    }
}

/// W3: x = y = 0. The card: wait(F), y = x, then x = 0, signal(D). The CPU: x = 1, signal(F),
/// wait(D), loads x and y: (0, 1). Catches an upload of title memory at submission (y = 0: the
/// card's copy of x taken before the CPU's store, which the gate orders before the card's load)
/// and a merge against a stale ancestor (x = 1: the card's 0 taken as "unchanged" against a
/// reference that already held 0). Two lists on one queue, behind one wait. Returns (x, y).
fn witness_3() -> Option<(u32, u32)> {
    let (mut a, b) = (Rig::new()?, Rig::new()?);
    let (x, y, z) = (crate::resource::test_buffer(256), crate::resource::test_buffer(256), crate::resource::test_buffer(256));
    let (xp, yp, zp) = (mapped(x), mapped(y), mapped(z));
    // SAFETY: 256 bytes each, ours.
    unsafe {
        xp.write_bytes(0, 256);
        yp.write_bytes(0, 256);
        zp.write_bytes(0, 256);
    }
    let null = std::ptr::null();
    let mut gate = null;
    assert_eq!(crate::fence::create(null, 0, 0, &crate::fence::FENCE_IIDS[0], &mut gate), S_OK);
    let reader = Reader::with_threads(1);
    // List 1 (a): y = x. List 2 (b): x = 0 (from z).
    reader.views_range(0, x, 0, 1, y, 0, 1);
    reader.dispatch_one(a.list, 0);
    reader.views_range(1, z, 0, 1, x, 0, 1);
    reader.dispatch_one(b.list, 1);
    assert_eq!(slot::<Close>(a.list, 0x48)(a.list), S_OK);
    assert_eq!(slot::<Close>(b.list, 0x48)(b.list), S_OK);
    // SAFETY: one of our queues; its first field is the table.
    let table = unsafe { *a.queue.cast::<*const *const ()>() };
    let newer = table == NEWER_FUNCTIONS.0.as_ptr();
    let (signal_at, wait_at) = if newer { (0x80, 0x88) } else { (0x70, 0x78) };
    assert_eq!(slot::<extern "system" fn(This, This, u64) -> HRESULT>(a.queue, wait_at)(a.queue, gate, 1), S_OK);
    slot::<Execute>(a.queue, 0x50)(a.queue, 1, &a.list);
    slot::<Execute>(a.queue, 0x50)(a.queue, 1, &b.list);
    a.value += 1;
    assert_eq!(slot::<Signal>(a.queue, signal_at)(a.queue, a.fence, a.value), S_OK);
    // The card waits; the CPU stores x = 1 and opens the gate.
    std::thread::sleep(std::time::Duration::from_millis(100));
    // SAFETY: ours.
    unsafe { xp.cast::<u32>().write(1) };
    assert_eq!(slot::<extern "system" fn(This, u64) -> HRESULT>(gate, 0x50)(gate, 1), S_OK);
    a.wait();
    // A later submission (what the card wrote may land at the next one).
    let mut later = Rig::new().expect("the same host");
    later.submit_and_wait();
    let got = (words(xp as usize, 1)[0], words(yp as usize, 1)[0]);
    let release = |o: This| slot::<extern "system" fn(This) -> u32>(o, 0x10)(o);
    for o in [x, y, z, gate] {
        release(o);
    }
    drop(b);
    Some(got)
}

/// W3 (Neptune's unified-memory witness): a gated list loads what the CPU stored before opening
/// the gate, and its own later store wins: (x, y) = (0, 1). Its broken mode is a process switch:
/// with `VICTORY_QUEUE_WAIT=0` (queue waits not kept) it reads (1, 0) (checked 11-28, WARP).
#[test]
fn coherence_w3_a_gated_list_loads_the_cpus_store_before_the_gate_and_its_store_wins() {
    let _turn = crate::indirect::tests::warp_turn();
    let Some(got) = witness_3() else { return };
    eprintln!("T4 W3: (x, y) = {got:?}");
    assert_eq!(got, (0, 1), "W3: (x, y) after the gated lists");
}

/// W12: x = 2. The card: x = 0, x = 1, signal(D1); behind it x = 0, x = 1, signal(D2) (four lists
/// on one queue, two flights). The CPU: wait(D2), load x: 1. Catches a fetch of the first flight
/// torn by the second (a piece fetched between the second flight's x = 0 and x = 1, kept as the
/// landing of the first). Returns x.
fn witness_12() -> Option<u32> {
    let mut rigs: Vec<Rig> = (0..4).map(|_| Rig::new()).collect::<Option<_>>()?;
    let (x, zero, one) = (crate::resource::test_buffer(256), crate::resource::test_buffer(256), crate::resource::test_buffer(256));
    let (xp, zp, op) = (mapped(x), mapped(zero), mapped(one));
    // SAFETY: 256 bytes each, ours.
    unsafe {
        xp.write_bytes(0, 256);
        xp.cast::<u32>().write(2);
        zp.write_bytes(0, 256);
        op.write_bytes(0, 256);
        op.cast::<u32>().write(1);
    }
    let reader = Reader::with_threads(1);
    reader.views_range(0, zero, 0, 1, x, 0, 1);
    reader.views_range(1, one, 0, 1, x, 0, 1);
    for (i, rig) in rigs.iter().enumerate() {
        reader.dispatch_one(rig.list, (i % 2) as u64);
        assert_eq!(slot::<Close>(rig.list, 0x48)(rig.list), S_OK);
    }
    let queue = rigs[0].queue;
    // SAFETY: one of our queues; its first field is the table.
    let table = unsafe { *queue.cast::<*const *const ()>() };
    let signal_at = if table == NEWER_FUNCTIONS.0.as_ptr() { 0x80 } else { 0x70 };
    let fence = rigs[0].fence;
    for (i, rig) in rigs.iter().enumerate() {
        slot::<Execute>(queue, 0x50)(queue, 1, &rig.list);
        if i % 2 == 1 {
            assert_eq!(slot::<Signal>(queue, signal_at)(queue, fence, (i / 2 + 1) as u64), S_OK);
        }
    }
    rigs[0].value = 2;
    rigs[0].wait();
    let mut later = Rig::new().expect("the same host");
    later.submit_and_wait();
    let got = words(xp as usize, 1)[0];
    let release = |o: This| slot::<extern "system" fn(This) -> u32>(o, 0x10)(o);
    for o in [x, zero, one] {
        release(o);
    }
    Some(got)
}

/// W12 (Neptune's unified-memory witness): two flights each clear x and fill it again with the same
/// value, as a counter is: after the second, x = 1.
#[test]
fn coherence_w12_two_flights_that_clear_and_fill_a_word_leave_it_filled() {
    let _turn = crate::indirect::tests::warp_turn();
    for round in 0..8 {
        let Some(got) = witness_12() else { return };
        assert_eq!(got, 1, "W12 (round {round}): x after two flights of clear-and-fill");
    }
}

/// W4: the card stores a payload, then a flag (two lists), then its queue waits on K. The CPU polls
/// the flag in title memory with no fence, loads the payload once the flag is set, signals K; the
/// card then signals D. Required: it completes, and the payload is seen with the flag. Catches
/// stores that reach title memory only at an observed fence (the CPU never sees the flag: the
/// card waits on K for ever) and a flag that arrives without its payload. Returns (flag seen
/// within the bound, payload when it was seen, completed).
fn witness_4() -> Option<(bool, u32, bool)> {
    let (mut a, b) = (Rig::new()?, Rig::new()?);
    let (payload, flag, src) = (crate::resource::test_buffer(256), crate::resource::test_buffer(256), crate::resource::test_buffer(256));
    let (pp, fp, sp) = (mapped(payload), mapped(flag), mapped(src));
    // SAFETY: 256 bytes each, ours.
    unsafe {
        pp.write_bytes(0, 256);
        fp.write_bytes(0, 256);
        sp.write_bytes(0, 256);
        sp.cast::<u32>().write(0x5EED);
        sp.cast::<u32>().add(1).write(1);
    }
    let null = std::ptr::null();
    let mut k = null;
    assert_eq!(crate::fence::create(null, 0, 0, &crate::fence::FENCE_IIDS[0], &mut k), S_OK);
    let reader = Reader::with_threads(1);
    reader.views_range(0, src, 0, 1, payload, 0, 1);
    reader.dispatch_one(a.list, 0);
    reader.views_range(1, src, 1, 1, flag, 0, 1);
    reader.dispatch_one(b.list, 1);
    assert_eq!(slot::<Close>(a.list, 0x48)(a.list), S_OK);
    assert_eq!(slot::<Close>(b.list, 0x48)(b.list), S_OK);
    // SAFETY: one of our queues; its first field is the table.
    let table = unsafe { *a.queue.cast::<*const *const ()>() };
    let (signal_at, wait_at) = if table == NEWER_FUNCTIONS.0.as_ptr() { (0x80, 0x88) } else { (0x70, 0x78) };
    slot::<Execute>(a.queue, 0x50)(a.queue, 1, &a.list);
    slot::<Execute>(a.queue, 0x50)(a.queue, 1, &b.list);
    assert_eq!(slot::<extern "system" fn(This, This, u64) -> HRESULT>(a.queue, wait_at)(a.queue, k, 1), S_OK);
    a.value += 1;
    assert_eq!(slot::<Signal>(a.queue, signal_at)(a.queue, a.fence, a.value), S_OK);
    // The CPU polls the flag, a bounded time (the card may never land it).
    let started = std::time::Instant::now();
    let mut seen = None;
    while started.elapsed().as_secs() < 5 {
        // SAFETY: ours; a load the title would make.
        if unsafe { std::ptr::read_volatile(fp.cast::<u32>()) } == 1 {
            // SAFETY: as above.
            seen = Some(unsafe { std::ptr::read_volatile(pp.cast::<u32>()) });
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(slot::<extern "system" fn(This, u64) -> HRESULT>(k, 0x50)(k, 1), S_OK);
    let completed = slot::<extern "system" fn(This) -> u64>(a.fence, 0x40);
    let waited = std::time::Instant::now();
    while completed(a.fence) < a.value && waited.elapsed().as_secs() < 10 {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let done = completed(a.fence) >= a.value;
    let release = |o: This| slot::<extern "system" fn(This) -> u32>(o, 0x10)(o);
    for o in [payload, flag, src, k] {
        release(o);
    }
    drop(b);
    Some((seen.is_some(), seen.unwrap_or(0), done))
}

/// W4 (Neptune's unified-memory witness): a flag the card stored before its queue waits on the
/// CPU reaches the CPU with no fence, with its payload, and the run completes.
#[test]
fn coherence_w4_a_flag_the_card_stored_before_a_wait_reaches_the_cpu_with_its_payload() {
    let _turn = crate::indirect::tests::warp_turn();
    let Some((seen, payload, done)) = witness_4() else { return };
    eprintln!("T4 W4: flag seen {seen}, payload {payload:#x}, completed {done}");
    assert!(seen, "W4: the CPU never saw the flag the card stored before waiting on it (stores land only at an observed fence)");
    assert_eq!(payload, 0x5EED, "W4: the flag arrived without its payload");
    assert!(done, "W4: the card did not complete after the CPU's signal");
}

/// W2: W1, gated. The card: wait(F), stores words 1 to 4 (through a view of all five), signal(D).
/// The CPU: stores word 5 (while the card's list waits behind F), signal(F), wait(D). Required: it
/// completes and all five hold. Catches a CPU store whose fault waits for the card's writer
/// (gated behind F, which only the CPU opens: a deadlock of a race-free title). The CPU's store
/// runs on a thread of its own, given 5 s. Returns the five words and whether the store returned.
fn witness_2() -> Option<(Vec<u32>, bool)> {
    let mut rig = Rig::new()?;
    const N: usize = 5;
    let (src, dst) = (crate::resource::test_buffer(256), crate::resource::test_buffer(256));
    let (s, d) = (mapped(src), mapped(dst));
    // SAFETY: 256 bytes each, ours.
    unsafe {
        for i in 0..N {
            s.cast::<u32>().add(i).write(0x100 + i as u32);
            d.cast::<u32>().add(i).write(0);
        }
    }
    let null = std::ptr::null();
    let mut gate = null;
    assert_eq!(crate::fence::create(null, 0, 0, &crate::fence::FENCE_IIDS[0], &mut gate), S_OK);
    let reader = Reader::with_threads(4);
    reader.views_range(0, src, 0, 4, dst, 0, 5);
    reader.dispatch_one(rig.list, 0);
    assert_eq!(slot::<Close>(rig.list, 0x48)(rig.list), S_OK);
    // SAFETY: one of our queues; its first field is the table.
    let table = unsafe { *rig.queue.cast::<*const *const ()>() };
    let (signal_at, wait_at) = if table == NEWER_FUNCTIONS.0.as_ptr() { (0x80, 0x88) } else { (0x70, 0x78) };
    assert_eq!(slot::<extern "system" fn(This, This, u64) -> HRESULT>(rig.queue, wait_at)(rig.queue, gate, 1), S_OK);
    slot::<Execute>(rig.queue, 0x50)(rig.queue, 1, &rig.list);
    rig.value += 1;
    assert_eq!(slot::<Signal>(rig.queue, signal_at)(rig.queue, rig.fence, rig.value), S_OK);
    std::thread::sleep(std::time::Duration::from_millis(100));
    let (tx, rx) = std::sync::mpsc::channel();
    let at = d as usize;
    std::thread::spawn(move || {
        // SAFETY: inside the buffer.
        unsafe { (at as *mut u32).add(4).write(0xC4) };
        let _ = tx.send(());
    });
    let stored = rx.recv_timeout(std::time::Duration::from_secs(5)).is_ok();
    assert_eq!(slot::<extern "system" fn(This, u64) -> HRESULT>(gate, 0x50)(gate, 1), S_OK);
    rig.wait();
    let mut later = Rig::new().expect("the same host");
    later.submit_and_wait();
    let got = words(d as usize, N);
    let release = |o: This| slot::<extern "system" fn(This) -> u32>(o, 0x10)(o);
    for o in [src, dst, gate] {
        release(o);
    }
    Some((got, stored))
}

/// W2 (Neptune's unified-memory witness): a CPU store beside a gated list's stores neither waits
/// for the gated list nor is lost.
#[test]
fn coherence_w2_a_cpu_store_beside_a_gated_lists_stores_does_not_wait_and_survives() {
    let _turn = crate::indirect::tests::warp_turn();
    let Some((got, stored)) = witness_2() else { return };
    eprintln!("T4 W2: {got:x?}, the CPU's store returned {stored}");
    assert!(stored, "W2: the CPU's store waited for a list gated behind a fence only the CPU opens");
    assert_eq!(got, vec![0x100, 0x101, 0x102, 0x103, 0xC4], "W2: a word lost");
}
