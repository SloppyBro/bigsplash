//! Lab: a one-dispatch capsule from a stage snapshot (local data, never committed).
//! lab_capsule <out dir> <code.hex> <before.bin> <after.bin> <buffer VA hex> <groups> <threads>
//!   <lds bytes> <user sgprs> <root constants hex, comma separated>
//! The user-data table (root constants from index 16, both root UAVs = buffer VA at 35-38) sits
//! at VA 0x1000_0000; s0/s1 point at it.
use capsule::event::{Event, Launch};
use capsule::writer::Writer;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let out = &a[0];
    let code: Vec<u32> = std::fs::read_to_string(&a[1]).unwrap().split_whitespace().map(|w| u32::from_str_radix(w, 16).unwrap()).collect();
    let before = std::fs::read(&a[2]).unwrap();
    let after = std::fs::read(&a[3]).unwrap();
    let va = u64::from_str_radix(a[4].trim_start_matches("0x"), 16).unwrap();
    let groups: u32 = a[5].parse().unwrap();
    let threads: u32 = a[6].parse().unwrap();
    let lds: u32 = a[7].parse().unwrap();
    let user_sgprs: u32 = a[8].parse().unwrap();
    let consts: Vec<u32> = a[9].split(',').map(|w| u32::from_str_radix(w.trim(), 16).unwrap()).collect();
    let mut code = code;
    // the first 0x18 bytes are the container's marker words, not code
    for w in code.iter_mut().take(6) {
        *w = 0xBF80_0000;
    }
    let w = Writer::create(out).unwrap();
    const T: u64 = 0x1000_0000;
    let mut table = vec![0u8; 0x10000];
    let mut put = |i: usize, v: u32| table[(i - 16) * 4..(i - 16) * 4 + 4].copy_from_slice(&v.to_le_bytes());
    for (k, &c) in consts.iter().enumerate() {
        put(16 + k, c);
    }
    for base in [35, 37, 39] {
        put(base, va as u32);
        put(base + 1, (va >> 32) as u32);
    }
    let start = va & !0xFFFF;
    let pre = (va - start) as usize;
    let mut buf = vec![0u8; pre];
    buf.extend_from_slice(&before);
    buf.resize(buf.len().next_multiple_of(0x10000), 0);
    let mut aft = vec![0u8; pre];
    aft.extend_from_slice(&after);
    aft.resize(buf.len(), 0);
    w.emit(Event::PageMap { va: T, len: 0x10000, section: 1, offset: 0, kind: "rw".into() }).unwrap();
    w.emit(Event::PageMap { va: start, len: buf.len() as u64, section: 2, offset: 0, kind: "rw".into() }).unwrap();
    for (id, at, bytes, sec) in [(1u64, T, &table, 1u32), (2, start, &buf, 2)] {
        let chunks = w.put_chunks(bytes).unwrap();
        let phys = (0..chunks.len()).map(|i| (sec, i as u64 * 0x10000)).collect();
        w.emit(Event::Copy { id, va: at, len: bytes.len() as u64, phys, title: chunks.clone(), gpu: chunks }).unwrap();
    }
    let mut launch = Launch::default();
    launch.threads = [threads, 1, 1];
    launch.user_sgprs = user_sgprs;
    launch.tgid = [true, false, false];
    launch.lds = lds;
    let bytes: Vec<u8> = code.iter().flat_map(|w| w.to_le_bytes()).collect();
    w.emit(Event::Pipeline {
        hash: "stage".into(),
        stage: "cs".into(),
        console: w.put_blob(&bytes).unwrap(),
        dxil: w.put_blob(&[]).unwrap(),
        rootsig: w.put_blob(&[]).unwrap(),
        wave: 64,
        switches: vec![],
        launch: Some(launch),
    })
    .unwrap();
    w.emit(Event::List { id: 1, queue: 0 }).unwrap();
    let mut ud = vec![T as u32, (T >> 32) as u32];
    ud.resize(user_sgprs as usize, 0);
    let s = w
        .emit(Event::Dispatch {
            list: 1,
            pipeline: "stage".into(),
            groups: Some([groups, 1, 1]),
            indirect: None,
            user_data: ud,
            root_views: vec![],
            tables: vec![],
            declared_writes: vec![(2, 0, buf.len() as u64)],
        })
        .unwrap();
    let piece_hashes = w.put_chunks(&aft).unwrap();
    w.emit(Event::After { dispatch: s, copy: 2, piece_hashes }).unwrap();
    w.close().unwrap();
    println!("dispatch seq {s}");
}
