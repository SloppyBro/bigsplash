//! End-to-end tests on `capsule synth` capsules: the interpreter replays the recorded dispatches
//! through `capsule::State`, and the results are compared with the capsule's `after` events and
//! with independently computed expectations (`capsule::synth::expected`).

use capsule::synth::{self, LEN_B, LEN_C, PREFIX_N, PREFIX_OUT, VA_B, VA_C};
use capsule::tools::{Against, first_diff, who_wrote};
use std::path::PathBuf;
use wave_interp::diff::{Against as DAgainst, DiffOptions};
use wave_interp::exec::{Config, GroupLaunch, Program, run_group};
use wave_interp::mem::VecMemory;
use wave_interp::run::{RunOptions, run_capsule};
use wave_interp::trace::{self, Record};

fn scratch(name: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn rd(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap())
}

#[test]
fn replay_matches_after_events() {
    let d = scratch("synth_full");
    let cap = d.join("cap");
    let info = synth::write(&cap, &synth::SynthOptions::default()).unwrap();
    let out = d.join("run");
    let o = RunOptions { out: out.clone(), trace: Some(d.join("t.trace")), ..Default::default() };
    let (results, idx) = run_capsule(&cap, &o).unwrap();
    assert_eq!(results.len(), 3);
    for r in &results {
        assert!(r.error.is_none(), "dispatch {} failed: {:?}", r.seq, r.error);
        assert!(r.pieces_changed > 0, "dispatch {} changed nothing", r.seq);
    }
    assert_eq!(idx.dispatches.len(), 3);
    let fd = first_diff(&cap, &out.join("writes.idx"), &Against::AfterEvents).unwrap();
    assert!(!fd.differs, "{}", fd.text);

    // who-wrote attributes C[3] to the combine dispatch and B's prefix area to the prefix dispatch.
    let combine = info.dispatches[1].2;
    let prefix = info.dispatches[2].2;
    let w = who_wrote(&cap, &out.join("writes.idx"), VA_C + 12, 4).unwrap();
    assert!(w.text.contains(&format!("seq={combine}")) || w.text.contains(&format!("{combine}")), "{}", w.text);
    let w = who_wrote(&cap, &out.join("writes.idx"), VA_B + PREFIX_OUT as u64 * 4, 4).unwrap();
    assert!(w.text.contains(&format!("{prefix}")), "{}", w.text);

    // One trace per dispatch; each parses and starts at pc 0.
    for (_, _, seq) in &info.dispatches {
        let (h, recs) = trace::read(&d.join(format!("t.{seq}.trace"))).unwrap();
        assert_eq!(h.wave_size, 64);
        assert!(!recs.is_empty());
        assert_eq!(recs[0].pc, 0);
    }
}

#[test]
fn skipping_a_producer_is_reported_at_the_consumer() {
    let d = scratch("synth_skip");
    let cap = d.join("cap");
    let info = synth::write(&cap, &synth::SynthOptions::default()).unwrap();
    let combine = info.dispatches[1].2;
    let out = d.join("run");
    // Only `combine` runs, as a pure chain: the fill dispatch that produces B is skipped and
    // its captured after-state not adopted, so C comes out wrong.
    let o = RunOptions { out: out.clone(), only: Some(combine), chain: true, ..Default::default() };
    let (results, _) = run_capsule(&cap, &o).unwrap();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].verdict(), "DIFF");
    let fd = first_diff(&cap, &out.join("writes.idx"), &Against::AfterEvents).unwrap();
    assert!(fd.differs);
    assert!(fd.text.contains(&format!("seq={combine}")), "{}", fd.text);

    // The diff report names the divergent words and the store that wrote them.
    let (rep, differs) = wave_interp::diff::interp_diff(&cap, &DiffOptions { run: o.clone(), against: DAgainst::AfterEvents, words: 4 }).unwrap();
    assert!(differs, "{rep}");
    assert!(rep.contains(&format!("FIRST DIVERGENT DISPATCH seq={combine}")), "{rep}");
    assert!(rep.contains(&format!("{:#x}: ", VA_C)) && rep.contains("store") && rep.contains("lane 0"), "{rep}");

    // Default: the captured after-state of `fill` is adopted, so `combine` alone is correct.
    let o = RunOptions { out: out.clone(), only: Some(combine), ..Default::default() };
    let (results, _) = run_capsule(&cap, &o).unwrap();
    assert_eq!(results[0].verdict(), "ok", "{:?}", results[0].after);
    let (rep, differs) = wave_interp::diff::interp_diff(&cap, &DiffOptions { run: o, against: DAgainst::AfterEvents, words: 4 }).unwrap();
    assert!(!differs, "{rep}");
}

/// The 4-wave LDS prefix-sum program (Hillis-Steele scan with s_barrier) on plain memory.
#[test]
fn multi_wave_prefix_sum_with_barriers() {
    let e = synth::expected();
    let t_va = 0x1000_0000u64;
    let mut t = vec![0u8; 0x100];
    for (k, (va, len)) in [(VA_B, LEN_B), (VA_C, LEN_C)].iter().enumerate() {
        for (j, d) in synth::buffer_vsharp(*va, *len as u32).iter().enumerate() {
            let o = 16 + k * 16 + j * 4;
            t[o..o + 4].copy_from_slice(&d.to_le_bytes());
        }
    }
    let mut mem = VecMemory::new();
    mem.map(t_va, t);
    mem.map(VA_B, vec![0; LEN_B as usize]);
    mem.map(VA_C, e.c_combine.clone());
    let launch = capsule::event::Launch {
        threads: [256, 1, 1],
        user_sgprs: 2,
        tgid: [false, false, false],
        lds: 1024,
        ..Default::default()
    };
    let gl = GroupLaunch { launch, user_data: vec![t_va as u32, (t_va >> 32) as u32], group: [0, 0, 0], w32: false, limit: None };
    let mut prog = Program::new(synth::PREFIX_CODE.to_vec());
    let mut recs: Vec<Record> = Vec::new();
    let waves = run_group(&mut prog, &gl, &mut mem, &Config::default(), Some(&mut recs)).unwrap();
    assert_eq!(waves.len(), 4);
    assert!(waves.iter().all(|w| w.ended));
    let b = wave_interp::mem::Memory::read(&mut mem, VA_B, LEN_B as usize).unwrap();
    let mut acc = 0u32;
    for i in 0..PREFIX_N {
        acc = acc.wrapping_add(rd(&e.c_combine, i));
        assert_eq!(rd(&b, PREFIX_OUT + i), acc, "prefix[{i}]");
    }
    assert_eq!(b, e.b_prefix[..].iter().enumerate().map(|(k, &x)| if (PREFIX_OUT * 4..(PREFIX_OUT + PREFIX_N) * 4).contains(&k) { x } else { 0 }).collect::<Vec<_>>());
    // All four waves appear in the trace, and LDS traffic is recorded.
    let waves_seen: std::collections::BTreeSet<u32> = recs.iter().map(|r| r.wave).collect();
    assert_eq!(waves_seen.len(), 4);
    assert!(recs.iter().any(|r| r.mem.iter().any(|m| m.space == trace::MemSpace::Lds)));
}
