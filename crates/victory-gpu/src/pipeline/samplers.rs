//! Static samplers given to the card's driver in one kept order in every
//! run (`VICTORY_SAMPLER_ORDER=0`: in the order each run meets them, as
//! before).
//!
//! The driver (NVIDIA) keeps the different static samplers of a device in a
//! table of its own, gives each a place when the first root signature that
//! holds it is made, and a compiled pipeline names its samplers by place. A
//! pipeline kept in the pipeline library keeps the places of the run that
//! compiled it; loaded in a run that met its samplers in another order, it
//! samples through other samplers (other filters, address modes, levels,
//! comparisons). The library's own check passes: the descriptions are equal.
//! Upstream measured it: fxceless/victory-gta6 issue #1459 (RTX 3090 Ti, the
//! prologue's cell: bright yellow hair and "a wall lit in blocks" for the
//! whole run, 20 of 20, from a library other launches had filled; right from
//! an empty one) and readmet3xt-lab 7fa0e958 (PS_CompositeNMB reading its
//! colour-grading tables unfiltered: posterized light; reproduced with a
//! probe on a 4070 SUPER).
//!
//! So every different static sampler is listed in a file beside the
//! library ([`FILE`], one line each, in the order first met), and when the
//! device is made ([`prime`]), before anything else has a static sampler,
//! each listed one is made in that order, alone in a root signature kept
//! for the run: a sampler's place is its line. A sampler met later
//! ([`before`] for the title's pipelines, [`know_own`] for the host's own
//! root signatures compiled from HLSL, the composer's) is made the same way
//! under one lock before the root signature that holds it, and added to the
//! end of the list.
//!
//! The library this keeps has its own file name
//! (`library::library_file`): a library filled in any order (by builds
//! without this, or with `VICTORY_SAMPLER_ORDER=0`, which share the cache
//! folder) is never loaded against the kept order.
//!
//! Ported from fxceless/victory-gta6 #1461 (21f03ceb, Kyle Soderlund) and
//! 9e907466 (sampler_order.rs), with trustno1-coder/VIctory-NVIDIA #1131
//! (326850e3, 101Leafy: the composer's sampler through the list, priming at
//! device creation).

use std::collections::HashSet;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D::ID3DBlob;
use windows::Win32::Graphics::Direct3D12::*;

/// The list, beside the pipeline library.
const FILE: &str = "static-samplers.txt";

/// The most samplers listed. (The card's table holds 2,032 distinct ones;
/// upstream's probe: the next removes the device.)
const MOST: usize = 1024;

/// A sampler as the host is given it, without where a shader finds it:
/// filter, the three address modes, the LOD bias (bits), the anisotropy,
/// the comparison, the border colour, the least and the greatest LOD (bits).
type Words = [u32; 10];

/// Those made so far in this run, for [`before`]'s quick answer.
static SEEN: RwLock<Option<HashSet<Words>>> = RwLock::new(None);

struct Made {
    known: HashSet<Words>,
    /// The root signatures that hold them: kept, so that the driver keeps
    /// their places.
    kept: Vec<ID3D12RootSignature>,
}

// SAFETY: D3D12 objects are free-threaded; these are only held.
unsafe impl Send for Made {}

static MADE: Mutex<Option<Made>> = Mutex::new(None);

/// Samplers added to the list in this run (the library's save line).
pub(crate) static NEW: AtomicU64 = AtomicU64::new(0);

/// Whether the order is kept (`VICTORY_SAMPLER_ORDER=0`: not).
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_SAMPLER_ORDER").is_none_or(|v| v != "0"))
}

fn folder() -> Option<PathBuf> {
    super::library::folder()
}

/// Makes the samplers of the list, in its order: called when the device is
/// made, before anything else has a static sampler.
pub(crate) fn prime(device: &ID3D12Device) {
    // Without the cache's folder yet (the device made before the run names
    // it), the list is made in its order at the first root signature with
    // a static sampler instead: [`sync`] makes every listed one first.
    if on() && folder().is_some() {
        let began = Instant::now();
        let made = sync(device, &[]);
        tracing::info!(
            samplers = made,
            ms = began.elapsed().as_secs_f64() * 1e3,
            "static samplers made in the order of the cache's list (VICTORY_SAMPLER_ORDER=0: not)"
        );
    }
}

/// A root signature with the static samplers `samplers` is about to be
/// made: those not yet in the list are added to it and made first.
pub(crate) fn before(device: &ID3D12Device, samplers: &[D3D12_STATIC_SAMPLER_DESC]) {
    if samplers.is_empty() || !on() {
        return;
    }
    let words: Vec<Words> = samplers.iter().map(words).collect();
    {
        let seen = SEEN.read().unwrap_or_else(|e| e.into_inner());
        if seen.as_ref().is_some_and(|seen| words.iter().all(|w| seen.contains(w))) {
            return;
        }
    }
    sync(device, &words);
}

/// A root signature of the host's own (`blob`, compiled from a
/// `[RootSignature]`) is about to be made: its static samplers take their
/// places in the list like the title's. Left out, such a sampler is made
/// where a run first asks for it (the composer's at the first present with
/// two planes), and the title's samplers met after it take other places
/// than in a run that asked for it later.
pub(crate) fn know_own(device: &ID3D12Device, blob: &[u8]) {
    if !on() {
        return;
    }
    // SAFETY: the blob lives through the calls; the deserializer owns the
    // description it hands back until it is dropped, after its last use.
    let samplers: Vec<D3D12_STATIC_SAMPLER_DESC> = unsafe {
        let mut d: Option<ID3D12VersionedRootSignatureDeserializer> = None;
        let made = D3D12CreateVersionedRootSignatureDeserializer(
            blob.as_ptr().cast(),
            blob.len(),
            &<ID3D12VersionedRootSignatureDeserializer as windows::core::Interface>::IID,
            std::ptr::from_mut(&mut d).cast(),
        );
        let Some(d) = d.filter(|_| made.is_ok()) else {
            tracing::warn!(error = ?made, "a root signature of the host's own was not read: its static samplers are not in the list");
            return;
        };
        let Ok(desc) = d.GetRootSignatureDescAtVersion(D3D_ROOT_SIGNATURE_VERSION_1_1) else {
            return;
        };
        let desc = &(*desc).Anonymous.Desc_1_1;
        if desc.NumStaticSamplers == 0 || desc.pStaticSamplers.is_null() {
            return;
        }
        std::slice::from_raw_parts(desc.pStaticSamplers, desc.NumStaticSamplers as usize).to_vec()
    };
    before(device, &samplers);
}

fn words(s: &D3D12_STATIC_SAMPLER_DESC) -> Words {
    [
        s.Filter.0 as u32,
        s.AddressU.0 as u32,
        s.AddressV.0 as u32,
        s.AddressW.0 as u32,
        s.MipLODBias.to_bits(),
        s.MaxAnisotropy,
        s.ComparisonFunc.0 as u32,
        s.BorderColor.0 as u32,
        s.MinLOD.to_bits(),
        s.MaxLOD.to_bits(),
    ]
}

fn line(w: &Words) -> String {
    w.iter().map(|v| format!("{v:x}")).collect::<Vec<_>>().join(" ")
}

/// A line of the list, or nothing for one that is not ten words (a line
/// cut short when a run ended).
fn parse(line: &str) -> Option<Words> {
    let mut words = [0u32; 10];
    let mut given = line.split_ascii_whitespace();
    for w in &mut words {
        *w = u32::from_str_radix(given.next()?, 16).ok()?;
    }
    given.next().is_none().then_some(words)
}

/// The list's file, open for this process alone (another victory process
/// on the same cache waits in its own call of this), or `None` without a
/// folder or after ten seconds.
fn open_alone() -> Option<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = folder()?;
    let _ = std::fs::create_dir_all(&dir);
    let began = Instant::now();
    loop {
        match std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .share_mode(0)
            .open(dir.join(FILE))
        {
            Ok(file) => return Some(file),
            Err(_) if began.elapsed() < Duration::from_secs(10) => std::thread::sleep(Duration::from_millis(5)),
            Err(e) => {
                tracing::warn!(error = %e, "the list of static samplers could not be opened; their order is this run's own");
                return None;
            }
        }
    }
}

/// Makes what the list holds and this run has not made yet, in the list's
/// order, then `mine` where new (added to the list's end). How many this
/// run has made in all.
fn sync(device: &ID3D12Device, mine: &[Words]) -> usize {
    let mut made = MADE.lock().unwrap_or_else(|e| e.into_inner());
    let made = made.get_or_insert_with(|| Made { known: HashSet::new(), kept: Vec::new() });
    let mut file = open_alone();
    let mut listed = String::new();
    if let Some(file) = &mut file {
        let _ = file.read_to_string(&mut listed);
    }
    let mut new = Vec::new();
    for w in listed.lines().filter_map(parse) {
        if made.known.len() < MOST && made.known.insert(w) {
            new.push(w);
        }
    }
    let mut added = String::new();
    for w in mine {
        if made.known.contains(w) {
            continue;
        }
        if made.known.len() >= MOST {
            // (Made where it comes, as before; not listed.)
            continue;
        }
        made.known.insert(*w);
        new.push(*w);
        added.push_str(&line(w));
        added.push('\n');
        NEW.fetch_add(1, Ordering::Relaxed);
        tracing::info!(place = made.known.len() - 1, sampler = %line(w), "a static sampler met for the first time takes the next place");
    }
    for w in &new {
        match root_with(device, w) {
            Ok(root) => made.kept.push(root),
            Err(e) => tracing::warn!(error = %e, sampler = line(w), "a static sampler of the list was refused"),
        }
    }
    if let Some(file) = &mut file
        && !added.is_empty()
    {
        if !listed.is_empty() && !listed.ends_with('\n') {
            added.insert(0, '\n');
        }
        if let Err(e) = file.seek(SeekFrom::End(0)).and_then(|_| file.write_all(added.as_bytes())) {
            tracing::warn!(error = %e, "the list of static samplers was not written");
        }
    }
    drop(file);
    let mut seen = SEEN.write().unwrap_or_else(|e| e.into_inner());
    seen.get_or_insert_default().extend(new);
    made.known.len()
}

/// A root signature with the one static sampler `w`.
fn root_with(device: &ID3D12Device, w: &Words) -> windows::core::Result<ID3D12RootSignature> {
    let sampler = D3D12_STATIC_SAMPLER_DESC {
        Filter: D3D12_FILTER(w[0] as i32),
        AddressU: D3D12_TEXTURE_ADDRESS_MODE(w[1] as i32),
        AddressV: D3D12_TEXTURE_ADDRESS_MODE(w[2] as i32),
        AddressW: D3D12_TEXTURE_ADDRESS_MODE(w[3] as i32),
        MipLODBias: f32::from_bits(w[4]),
        MaxAnisotropy: w[5],
        ComparisonFunc: D3D12_COMPARISON_FUNC(w[6] as i32),
        BorderColor: D3D12_STATIC_BORDER_COLOR(w[7] as i32),
        MinLOD: f32::from_bits(w[8]),
        MaxLOD: f32::from_bits(w[9]),
        ShaderRegister: 0,
        RegisterSpace: 0,
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
    };
    let desc = D3D12_VERSIONED_ROOT_SIGNATURE_DESC {
        Version: D3D_ROOT_SIGNATURE_VERSION_1_1,
        Anonymous: D3D12_VERSIONED_ROOT_SIGNATURE_DESC_0 {
            Desc_1_1: D3D12_ROOT_SIGNATURE_DESC1 {
                NumStaticSamplers: 1,
                pStaticSamplers: &sampler,
                ..Default::default()
            },
        },
    };
    // SAFETY: the description points at `sampler`, which lives through the
    // call; the blob is read in full before it is released.
    unsafe {
        let mut blob: Option<ID3DBlob> = None;
        D3D12SerializeVersionedRootSignature(&desc, &mut blob, None)?;
        let blob = blob.ok_or_else(windows::core::Error::empty)?;
        let bytes = std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
        device.CreateRootSignature(0, bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_reads_back_as_its_sampler() {
        let w: Words = [0x15, 3, 3, 3, 0, 1, 1, 0, 0, 0x4140_0000];
        assert_eq!(parse(&line(&w)), Some(w));
        assert_eq!(parse("15 3 3"), None);
        assert_eq!(parse("15 3 3 3 0 1 1 0 0 41400000 7"), None);
        assert_eq!(parse("zz 3 3 3 0 1 1 0 0 0"), None);
        assert_eq!(parse(""), None);
    }

    /// The words leave out where a shader finds the sampler: the same state
    /// at another register or stage is one sampler to the driver.
    #[test]
    fn where_a_sampler_is_found_is_not_part_of_it() {
        let a = D3D12_STATIC_SAMPLER_DESC {
            Filter: D3D12_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressV: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressW: D3D12_TEXTURE_ADDRESS_MODE_WRAP,
            MaxAnisotropy: 16,
            ComparisonFunc: D3D12_COMPARISON_FUNC_LESS_EQUAL,
            MaxLOD: f32::MAX,
            ShaderRegister: 0,
            ..Default::default()
        };
        let b = D3D12_STATIC_SAMPLER_DESC { ShaderRegister: 5, RegisterSpace: 3, ShaderVisibility: D3D12_SHADER_VISIBILITY_PIXEL, ..a };
        assert_eq!(words(&a), words(&b));
        let c = D3D12_STATIC_SAMPLER_DESC { Filter: D3D12_FILTER_MIN_MAG_MIP_POINT, ..a };
        assert_ne!(words(&a), words(&c));
    }

    /// A sampler gets a root signature of its own (the call the driver
    /// gives places at), on the software adapter.
    #[test]
    fn a_sampler_gets_a_root_signature_of_its_own() {
        use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
        let Ok(adapter) = crate::host::warp_adapter() else { return };
        let mut device: Option<ID3D12Device> = None;
        // SAFETY: device creation on the software adapter; a card is never opened.
        if unsafe { D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_12_0, &mut device) }.is_err() {
            return;
        }
        let Some(device) = device else { return };
        let sampler = D3D12_STATIC_SAMPLER_DESC {
            Filter: D3D12_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressV: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressW: D3D12_TEXTURE_ADDRESS_MODE_WRAP,
            MaxAnisotropy: 16,
            ComparisonFunc: D3D12_COMPARISON_FUNC_LESS_EQUAL,
            MaxLOD: f32::MAX,
            ..Default::default()
        };
        assert!(root_with(&device, &words(&sampler)).is_ok());
    }
}
