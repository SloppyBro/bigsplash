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

impl Rig {
    fn new() -> Option<Rig> {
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
    // Control: with the copy taken when recorded, the check must fail.
    crate::list::BREAK_COPY_AT_RECORD.set(true);
    let broken = scenario_1();
    crate::list::BREAK_COPY_AT_RECORD.set(false);
    let broken = broken.expect("the same host");
    assert!(!broken.iter().all(|&b| b == 2), "the broken mode passed the check: the scenario cannot fail");
}
