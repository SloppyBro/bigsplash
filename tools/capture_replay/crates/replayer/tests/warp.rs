//! End-to-end replays of the synthetic capsule on WARP.
//!
//! Needs `dxc` (env `LAYER_DXC` or PATH) to compile the synth HLSL; without it the tests print
//! "skipped: no dxc" and pass, unless the `require-dxc` feature is enabled. Without a D3D12 WARP
//! device they print "skipped: no D3D12/WARP device".

use capsule::WritesIdx;
use capsule::synth::{self, SynthOptions};
use capsule::tools::{Against, first_diff};
use replayer::{Options, Summary};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

fn root() -> PathBuf {
    Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("replayer_warp_{}", std::process::id()))
}

fn dxc() -> Option<PathBuf> {
    let d = synth::find_dxc();
    if d.is_none() {
        if cfg!(feature = "require-dxc") {
            panic!("no dxc found (set LAYER_DXC or put dxc on PATH); required by feature require-dxc");
        }
        println!("skipped: no dxc");
    }
    d
}

/// Synth shaders compiled once per test binary.
fn shaders() -> Option<&'static SynthOptions> {
    static S: OnceLock<Option<SynthOptions>> = OnceLock::new();
    S.get_or_init(|| {
        let dxc = dxc()?;
        Some(synth::compile_hlsl(&dxc, &root().join("hlsl")).expect("compile synth HLSL"))
    })
    .as_ref()
}

fn have_warp() -> bool {
    static W: OnceLock<bool> = OnceLock::new();
    *W.get_or_init(|| match replayer::d3d::Gpu::new(&replayer::d3d::DeviceOptions { warp: true, ..Default::default() }) {
        Ok(_) => true,
        Err(e) => {
            println!("skipped: no D3D12/WARP device ({e})");
            false
        }
    })
}

/// Write a synth capsule named `name` (with `opts`, default: compiled DXIL); None when the test
/// must be skipped.
fn setup_with(name: &str, opts: Option<&SynthOptions>) -> Option<(PathBuf, synth::SynthInfo)> {
    let sh = shaders()?;
    if !have_warp() {
        return None;
    }
    let dir = root().join(name);
    let _ = std::fs::remove_dir_all(&dir);
    let info = synth::write(&dir, opts.unwrap_or(sh)).expect("write synth capsule");
    Some((dir, info))
}

fn setup(name: &str) -> Option<(PathBuf, synth::SynthInfo)> {
    setup_with(name, None)
}

fn replay(dir: &Path, f: impl FnOnce(&mut Options)) -> Summary {
    let mut o = Options::new(dir);
    o.warp = true;
    o.strict = true;
    f(&mut o);
    replayer::run(&o).expect("replay")
}

fn written_copies(idx: &WritesIdx, seq: u64) -> Vec<u64> {
    let mut v: Vec<u64> = idx.get(seq).expect("dispatch entry").writes.iter().map(|w| w.copy).collect();
    v.dedup();
    v
}

#[test]
fn strict_replay_matches_after_events() {
    let Some((dir, info)) = setup("strict") else { return };
    let s = replay(&dir, |_| {});
    assert_eq!(s.exit_code(), 0, "{}", s.text);
    assert_eq!(s.dispatches, 3);
    let idx_path = dir.join("writes.idx");
    assert_eq!(s.idx_path.as_deref(), Some(idx_path.as_path()));
    let fd = first_diff(&dir, &idx_path, &Against::AfterEvents).unwrap();
    assert!(!fd.differs, "{}", fd.text);
    assert!(fd.text.contains("3 after-event(s) of 3 replayed"), "{}", fd.text);

    let idx = WritesIdx::read(&idx_path).unwrap();
    assert_eq!(idx.dispatches.len(), 3);
    let q: Vec<u64> = info.dispatches.iter().map(|d| d.2).collect();
    assert_eq!(written_copies(&idx, q[0]), vec![synth::COPY_B], "fill");
    assert_eq!(written_copies(&idx, q[1]), vec![synth::COPY_C], "combine");
    assert_eq!(written_copies(&idx, q[2]), vec![synth::COPY_B], "prefix");
    // The after pieces are stored next to writes.idx.
    let store = capsule::BlobStore::new(dir.join("blobs"));
    let w = &idx.get(q[2]).unwrap().writes[0];
    assert_eq!(store.chunk(&w.after, w.len as usize).unwrap(), synth::expected().b_prefix);

    // Every pipeline's root signature deserializes and has a constants parameter for user_data.
    let cap = capsule::Capsule::open(&dir).unwrap();
    let st = capsule::State::at(&cap, None).unwrap();
    for p in st.pipelines.values() {
        let params = replayer::d3d::root_params(&cap.store.get(&p.rootsig).unwrap()).unwrap();
        assert!(params.iter().any(|p| matches!(p, replayer::plan::RootParam::Constants { .. })), "{params:?}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn batched_replay_reports_final_match() {
    let Some((dir, _)) = setup("batched") else { return };
    let s = replay(&dir, |o| o.strict = false);
    assert_eq!(s.exit_code(), 0, "{}", s.text);
    assert!(s.idx_path.is_none());
    assert!(!dir.join("writes.idx").exists());
    for c in [synth::COPY_B, synth::COPY_C] {
        assert!(s.text.lines().any(|l| l.starts_with(&format!("copy {c}:")) && l.ends_with(" match")), "{}", s.text);
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn override_changes_fill_result() {
    let Some((dir, info)) = setup("override") else { return };
    let dxc = synth::find_dxc().unwrap();
    let src = dir.join("fill_plus1.hlsl");
    let hlsl = synth::FILL_HLSL.replace("A.Load(off) * 3 + k", "A.Load(off) * 3 + k + 1");
    assert_ne!(hlsl, synth::FILL_HLSL);
    std::fs::write(&src, hlsl).unwrap();
    let dxil = dir.join("fill_plus1.dxil");
    let o = std::process::Command::new(&dxc)
        .args(["-nologo", "-T", "cs_6_0", "-E", "main", "-Fo"])
        .arg(&dxil)
        .arg(&src)
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));

    let (_, fill_hash, fill_seq) = info.dispatches[0].clone();
    let out = dir.join("out");
    let s = replay(&dir, |o| {
        o.overrides.push((fill_hash.clone(), dxil.clone()));
        o.out = Some(out.clone());
    });
    assert_eq!(s.exit_code(), 1, "{}", s.text);
    assert!(s.mismatches >= 1);
    assert!(s.text.contains(&format!("dispatch seq={fill_seq} pipeline={fill_hash}")), "{}", s.text);
    assert!(s.text.contains("MISMATCH copy 2 piece 0x0"), "{}", s.text);

    let fd = first_diff(&dir, &out.join("writes.idx"), &Against::AfterEvents).unwrap();
    assert!(fd.differs, "{}", fd.text);
    assert!(fd.text.contains(&format!("first difference at dispatch seq={fill_seq} ")), "{}", fd.text);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn twice_reports_no_race() {
    let Some((dir, _)) = setup("twice") else { return };
    let s = replay(&dir, |o| {
        o.strict = false;
        o.twice = true;
    });
    assert_eq!(s.exit_code(), 0, "{}", s.text);
    assert_eq!(s.races, 0);
    assert!(!s.text.contains("RACE?"), "{}", s.text);
    assert!(s.text.contains("no differences between the two runs (3 dispatch(es))"), "{}", s.text);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn from_to_replays_only_prefix() {
    let Some((dir, info)) = setup("range") else { return };
    let prefix = info.dispatches[2].2;
    let s = replay(&dir, |o| {
        o.from = Some(prefix);
        o.to = Some(prefix);
    });
    assert_eq!(s.exit_code(), 0, "{}", s.text);
    assert_eq!(s.dispatches, 1);
    let idx_path = dir.join("writes.idx");
    let idx = WritesIdx::read(&idx_path).unwrap();
    assert_eq!(idx.dispatches.len(), 1);
    assert_eq!(written_copies(&idx, prefix), vec![synth::COPY_B]);
    let fd = first_diff(&dir, &idx_path, &Against::AfterEvents).unwrap();
    assert!(!fd.differs, "{}", fd.text);
    assert!(fd.text.contains("1 after-event(s) of 1 replayed"), "{}", fd.text);
    // No dispatch in the range uses the directory, so its buffer is not created.
    assert!(!s.text.contains("directory buffer"), "{}", s.text);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn missing_dxil_is_an_error() {
    // Every dispatch fails; their captured after-states are adopted so later ones could run.
    let Some(sh) = shaders() else { return };
    let mut no_dxil = sh.clone();
    no_dxil.shaders.values_mut().for_each(|b| b.dxil.clear());
    let Some((dir, _)) = setup_with("nodxil", Some(&no_dxil)) else { return };
    let s = replay(&dir, |_| {});
    assert_eq!(s.exit_code(), 2, "{}", s.text);
    assert_eq!(s.errors, 3);
    assert!(s.text.contains("capsule has no DXIL"), "{}", s.text);
    std::fs::remove_dir_all(&dir).unwrap();
}
