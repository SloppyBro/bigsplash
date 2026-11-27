//! `amd_fidelityfx_loader_xbox.dll` served by NVIDIA DLSS (through
//! Streamline) when `VICTORY_DLSS` (or `VICTORY_FRAMEGEN`) asks for it and
//! the host GPU has it; otherwise this module stays out of the registry and
//! the title's own FidelityFX (FSR 4) runs as before. Design:
//! harness/DLSS_FG.md.
//!
//! The title upscales with AMD's FidelityFX API: five functions over chains
//! of descriptions, each starting with a type id and the next one's address
//! (`ffx_api.h`, `ffx_upscale.h`, MIT). DexNom's fork served the same five
//! with the PC FSR 4 DLL (ext/dexnom ab34a8b); here the upscaling is DLSS
//! and everything else the title asks is answered here: the jitter sequence
//! and render sizes by FidelityFX's own formulas (DLSS's sizes for the mode
//! asked), versions, memory use. Other effects (frame generation) are
//! refused, as the title's DLLs would without them.
#![allow(non_snake_case)]
// Title code calls these through its import table.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::collections::BTreeMap;
use std::ffi::{c_char, c_void};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use victory_gpu::external::{self, ListRef};
use victory_gpu::object::Object;
use victory_gpu::streamline::{self, Extent, Input, Mode, Upscale};

use crate::{HleModule, hle_export};

// Return codes.
const OK: u32 = 0;
const UNKNOWN_TYPE: u32 = 2;
const NO_PROVIDER: u32 = 4;
const PARAMETER: u32 = 6;

// Description types.
const CONFIGURE_GLOBAL_DEBUG: u64 = 7;
const GET_VERSIONS: u64 = 4;
const GET_PROVIDER_VERSION: u64 = 6;
const CREATE_UPSCALE: u64 = 0x1_0000;
const DISPATCH_UPSCALE: u64 = 0x1_0001;
const QUERY_UPSCALE_RATIO: u64 = 0x1_0002;
const QUERY_RENDER_RESOLUTION: u64 = 0x1_0003;
const QUERY_JITTER_PHASE_COUNT: u64 = 0x1_0004;
const QUERY_JITTER_OFFSET: u64 = 0x1_0005;
const DISPATCH_REACTIVE_MASK: u64 = 0x1_0006;
const CONFIGURE_UPSCALE_KEY_VALUE: u64 = 0x1_0007;
const QUERY_MEMORY: u64 = 0x1_0008;
const QUERY_MEMORY_V2: u64 = 0x1_0009;
const QUERY_RESOURCE_REQUIREMENTS: u64 = 0x1_000a;

// Create flags.
const HDR: u32 = 1 << 0;
const DISPLAY_RESOLUTION_MOTION_VECTORS: u32 = 1 << 1;
const MOTION_VECTORS_JITTER_CANCELLATION: u32 = 1 << 2;
const DEPTH_INVERTED: u32 = 1 << 3;
const AUTO_EXPOSURE: u32 = 1 << 5;

/// The version this answers as: FidelityFX's upscaler numbering, so that a
/// title looking for "4." finds it.
const VERSION_ID: u64 = (4 << 22) | (1 << 12) | 2;
const VERSION_NAME: &std::ffi::CStr = c"4.1.2 (NVIDIA DLSS via Streamline)";

#[repr(C)]
#[derive(Clone, Copy)]
struct Header {
    kind: u64,
    next: *mut Header,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CreateUpscale {
    header: Header,
    flags: u32,
    max_render: [u32; 2],
    max_output: [u32; 2],
    message: usize,
}

/// A resource, its description (type, format, sizes, mips, flags, usage)
/// and the state it is in.
#[repr(C)]
#[derive(Clone, Copy)]
struct Resource {
    resource: *mut c_void,
    description: [u32; 8],
    state: u32,
}

/// One upscaling (`ffxDispatchDescUpscale`).
#[repr(C)]
#[derive(Clone, Copy)]
struct DispatchUpscale {
    header: Header,
    list: *mut c_void,
    /// Colour, depth, motion vectors, exposure, reactive, transparency and
    /// composition, output.
    resources: [Resource; 7],
    jitter: [f32; 2],
    motion_scale: [f32; 2],
    render_size: [u32; 2],
    upscale_size: [u32; 2],
    sharpening: u8,
    _pad0: [u8; 3],
    sharpness: f32,
    frame_time_ms: f32,
    pre_exposure: f32,
    reset: u8,
    _pad1: [u8; 3],
    camera_near: f32,
    camera_far: f32,
    fov_vertical: f32,
    meters_per_unit: f32,
    flags: u32,
}

const _: () = assert!(size_of::<CreateUpscale>() == 0x30);
const _: () = assert!(size_of::<Resource>() == 0x30);
const _: () = assert!(size_of::<DispatchUpscale>() == 0x1b0);

#[repr(C)]
struct GetVersions {
    header: Header,
    create_kind: u64,
    device: *mut c_void,
    count: *mut u64,
    ids: *mut u64,
    names: *mut *const c_char,
}

#[repr(C)]
struct ProviderVersion {
    header: Header,
    id: u64,
    name: *const c_char,
}

#[repr(C)]
struct UpscaleRatio {
    header: Header,
    quality: u32,
    out: *mut f32,
}

#[repr(C)]
struct RenderResolution {
    header: Header,
    display: [u32; 2],
    quality: u32,
    out_width: *mut u32,
    out_height: *mut u32,
}

#[repr(C)]
struct JitterPhaseCount {
    header: Header,
    render_width: u32,
    display_width: u32,
    out: *mut i32,
}

#[repr(C)]
struct JitterOffset {
    header: Header,
    index: i32,
    phase_count: i32,
    out_x: *mut f32,
    out_y: *mut f32,
}

#[repr(C)]
struct Memory {
    header: Header,
    usage: *mut [u64; 2],
}

#[repr(C)]
struct MemoryV2 {
    header: Header,
    device: *mut c_void,
    max_render: [u32; 2],
    max_output: [u32; 2],
    flags: u32,
    usage: *mut [u64; 2],
}

#[repr(C)]
struct ResourceRequirements {
    header: Header,
    required: u64,
    optional: u64,
}

macro_rules! once {
    ($level:ident, $($arg:tt)*) => {{
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| tracing::$level!($($arg)*));
    }};
}

// ----------------------------------------------------------------------------
// Whether this serves.

static SERVING: AtomicBool = AtomicBool::new(false);

/// Starts the host GPU and Streamline if DLSS is asked for, and decides
/// whether this module serves the title's FidelityFX. Call once, before
/// the import registry is first used.
pub fn prepare() {
    let Some(mode) = streamline::mode() else { return };
    if external::host_device().is_none() {
        tracing::warn!("DLSS: there is no host GPU; the title's own upscaler runs");
        return;
    }
    if !streamline::active() {
        tracing::warn!("DLSS was asked for and is not available (see the Streamline lines); the title's own upscaler runs");
        return;
    }
    SERVING.store(true, Ordering::Relaxed);
    tracing::info!(?mode, framegen = streamline::framegen(), "DLSS serves the title's FidelityFX upscaler");
}

/// `victory dlss-check`: Streamline, DLSS and frame generation without the
/// title (`victory_gpu::streamline::self_check`).
pub fn self_check(frames: u32, fps: u32) -> Result<Vec<String>, String> {
    streamline::self_check(frames, fps)
}

/// Whether this module serves `amd_fidelityfx_loader_xbox.dll`.
pub fn serving() -> bool {
    SERVING.load(Ordering::Relaxed)
}

// ----------------------------------------------------------------------------
// FidelityFX's formulas (ffx_fsr3upscaler.cpp, MIT).

/// The Halton number of `index` in `base`.
fn halton(index: i32, base: i32) -> f32 {
    let (mut f, mut result) = (1.0f32, 0.0f32);
    let mut i = index;
    while i > 0 {
        f /= base as f32;
        result += f * (i % base) as f32;
        i = (i as f32 / base as f32).floor() as i32;
    }
    result
}

fn jitter_phase_count(render_width: u32, display_width: u32) -> i32 {
    let ratio = display_width as f32 / render_width.max(1) as f32;
    (8.0 * ratio.powf(2.0)) as i32
}

fn jitter_offset(index: i32, phase_count: i32) -> Option<[f32; 2]> {
    (phase_count > 0).then(|| {
        let i = index.rem_euclid(phase_count) + 1;
        [halton(i, 2) - 0.5, halton(i, 3) - 0.5]
    })
}

/// FidelityFX's ratio for a quality mode (0 native, 1 quality, 2 balanced,
/// 3 performance, 4 ultra performance).
fn ffx_ratio(quality: u32) -> Option<f32> {
    Some(match quality {
        0 => 1.0,
        1 => 1.5,
        2 => 1.7,
        3 => 2.0,
        4 => 3.0,
        _ => return None,
    })
}

/// The render size answered for `quality` at `display`: native stays
/// native; any other mode is the DLSS mode asked for (`VICTORY_DLSS`).
fn render_resolution(quality: u32, display: [u32; 2], dlss: Option<Mode>, size: impl Fn(Mode, [u32; 2]) -> [u32; 2]) -> Option<[u32; 2]> {
    let ratio = ffx_ratio(quality)?;
    Some(match dlss {
        Some(mode) if quality != 0 => size(mode, display),
        _ => display.map(|v| (v as f32 / ratio) as u32),
    })
}

// ----------------------------------------------------------------------------
// Contexts.

struct Context {
    flags: u32,
    max_render: [u32; 2],
    max_output: [u32; 2],
    viewport: u32,
}

/// Contexts by the handle the title holds.
static CONTEXTS: Mutex<BTreeMap<usize, Context>> = Mutex::new(BTreeMap::new());

fn contexts() -> std::sync::MutexGuard<'static, BTreeMap<usize, Context>> {
    CONTEXTS.lock().unwrap_or_else(|e| e.into_inner())
}

/// A FidelityFX resource state as the host state it means (as the PC
/// backend reads it); `None` for generic read and indirect arguments.
fn host_state(state: u32) -> Option<u32> {
    Some(match state {
        0x1 | 0x80 => 0,  // common, present
        0x2 => 0x8,       // unordered access
        0x4 => 0x40,      // compute read
        0x8 => 0x80,      // pixel read
        0xc => 0xc0,      // both
        0x10 => 0x800,    // copy source
        0x20 => 0x400,    // copy destination
        0x100 => 0x4,     // render target
        0x200 => 0x10,    // depth write
        _ => return None, // generic read, indirect arguments
    })
}

extern "C" fn ffxCreateContext(context: *mut *mut c_void, desc: *mut Header, _memory: *const c_void) -> u32 {
    if context.is_null() || desc.is_null() {
        return PARAMETER;
    }
    // SAFETY: the title passes a chain of descriptions.
    let kind = unsafe { (*desc).kind };
    if kind != CREATE_UPSCALE {
        once!(warn, kind = format_args!("{kind:#x}"), "FidelityFX (DLSS): only the upscaler is served; another effect was refused");
        return NO_PROVIDER;
    }
    // SAFETY: an upscaler description, by its type.
    let create = unsafe { desc.cast::<CreateUpscale>().read() };
    let viewport = streamline::new_viewport();
    let handle = Box::into_raw(Box::new(viewport)) as usize;
    contexts().insert(
        handle,
        Context {
            flags: create.flags,
            max_render: create.max_render,
            max_output: create.max_output,
            viewport,
        },
    );
    // SAFETY: the title's out slot.
    unsafe { *context = handle as *mut c_void };
    tracing::info!(
        flags = format_args!("{:#x}", create.flags),
        render = ?create.max_render,
        output = ?create.max_output,
        viewport,
        "FidelityFX (DLSS): upscaler context"
    );
    OK
}

extern "C" fn ffxDestroyContext(context: *mut *mut c_void, _memory: *const c_void) -> u32 {
    if context.is_null() {
        return PARAMETER;
    }
    // SAFETY: the title passes its context slot.
    let handle = unsafe { *context } as usize;
    let Some(ctx) = contexts().remove(&handle) else {
        return PARAMETER;
    };
    // Its lists may still run.
    if serving() {
        external::finish_submitted();
    }
    streamline::free_viewport(ctx.viewport);
    // SAFETY: made by `ffxCreateContext`, removed from the table above.
    drop(unsafe { Box::from_raw(handle as *mut u32) });
    // SAFETY: the title's slot.
    unsafe { *context = std::ptr::null_mut() };
    OK
}

/// Settings (debug messages, FSR's tuning keys) mean nothing to DLSS.
extern "C" fn ffxConfigure(_context: *mut *mut c_void, desc: *const Header) -> u32 {
    if desc.is_null() {
        return PARAMETER;
    }
    // SAFETY: the title passes a description.
    let kind = unsafe { (*desc).kind };
    match kind {
        CONFIGURE_GLOBAL_DEBUG | CONFIGURE_UPSCALE_KEY_VALUE => OK,
        _ => {
            once!(info, kind = format_args!("{kind:#x}"), "FidelityFX (DLSS): a configuration was ignored");
            OK
        }
    }
}

extern "C" fn ffxQuery(context: *mut *mut c_void, desc: *mut Header) -> u32 {
    if desc.is_null() {
        return PARAMETER;
    }
    // SAFETY: the title passes a description, of the type it names.
    unsafe { query(context, desc) }
}

/// Writes `value` through `out` if it is not null.
///
/// # Safety
/// `out` is null or writable.
unsafe fn put<T>(out: *mut T, value: T) {
    if !out.is_null() {
        // SAFETY: as the caller says.
        unsafe { out.write(value) };
    }
}

/// # Safety
/// `desc` is a description of the type it names.
unsafe fn query(context: *mut *mut c_void, desc: *mut Header) -> u32 {
    // SAFETY: the caller's.
    let kind = unsafe { (*desc).kind };
    static SEEN: Mutex<Vec<u64>> = Mutex::new(Vec::new());
    {
        let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
        if !seen.contains(&kind) {
            seen.push(kind);
            tracing::info!(kind = format_args!("{kind:#x}"), "FidelityFX (DLSS): first query of this type");
        }
    }
    // SAFETY (every arm): `desc` is of the type `kind` names; the pointers in
    // it are the title's out slots.
    unsafe {
        match kind {
            GET_VERSIONS => {
                let q = &*desc.cast::<GetVersions>();
                if q.count.is_null() {
                    return PARAMETER;
                }
                let room = *q.count;
                *q.count = 1;
                if room >= 1 {
                    put(q.ids, VERSION_ID);
                    put(q.names, VERSION_NAME.as_ptr());
                }
                OK
            }
            GET_PROVIDER_VERSION => {
                let q = &mut *desc.cast::<ProviderVersion>();
                q.id = VERSION_ID;
                q.name = VERSION_NAME.as_ptr();
                OK
            }
            QUERY_UPSCALE_RATIO => {
                let q = &*desc.cast::<UpscaleRatio>();
                let Some(ratio) = ffx_ratio(q.quality) else { return PARAMETER };
                let ratio = match streamline::mode() {
                    Some(mode) if q.quality != 0 => mode.ratio(),
                    _ => ratio,
                };
                put(q.out, ratio);
                OK
            }
            QUERY_RENDER_RESOLUTION => {
                let q = &*desc.cast::<RenderResolution>();
                let Some(size) = render_resolution(q.quality, q.display, streamline::mode(), streamline::render_size) else {
                    put(q.out_width, 0);
                    put(q.out_height, 0);
                    return PARAMETER;
                };
                once!(info, quality = q.quality, display = ?q.display, render = ?size, "FidelityFX (DLSS): the title asked for a render size");
                put(q.out_width, size[0]);
                put(q.out_height, size[1]);
                OK
            }
            QUERY_JITTER_PHASE_COUNT => {
                let q = &*desc.cast::<JitterPhaseCount>();
                put(q.out, jitter_phase_count(q.render_width, q.display_width));
                OK
            }
            QUERY_JITTER_OFFSET => {
                let q = &*desc.cast::<JitterOffset>();
                let Some([x, y]) = jitter_offset(q.index, q.phase_count) else { return PARAMETER };
                put(q.out_x, x);
                put(q.out_y, y);
                OK
            }
            QUERY_MEMORY => {
                put((*desc.cast::<Memory>()).usage, [0, 0]);
                OK
            }
            QUERY_MEMORY_V2 => {
                put((*desc.cast::<MemoryV2>()).usage, [0, 0]);
                OK
            }
            QUERY_RESOURCE_REQUIREMENTS => {
                let q = &mut *desc.cast::<ResourceRequirements>();
                // Colour, depth, motion vectors; exposure and the masks optional.
                q.required = 0x7;
                q.optional = 0x38;
                OK
            }
            _ => {
                let _ = context;
                once!(warn, kind = format_args!("{kind:#x}"), "FidelityFX (DLSS): a query type not served");
                UNKNOWN_TYPE
            }
        }
    }
}

/// What a dispatch hands its list: the description as it was at the call.
struct Pending {
    dispatch: DispatchUpscale,
    frame: u64,
    flags: u32,
    output: [u32; 2],
    viewport: u32,
}

// SAFETY: the title's objects named in it live until its lists have run;
// nothing else in it is a pointer that is read.
unsafe impl Send for Pending {}

extern "C" fn ffxDispatch(context: *mut *mut c_void, desc: *const Header) -> u32 {
    if desc.is_null() || context.is_null() {
        return PARAMETER;
    }
    // SAFETY: the title passes a description.
    let kind = unsafe { (*desc).kind };
    if kind == DISPATCH_REACTIVE_MASK {
        // DLSS takes no FSR reactive mask; the mask is left as it was.
        once!(info, "FidelityFX (DLSS): the reactive-mask generation was skipped");
        return OK;
    }
    if kind != DISPATCH_UPSCALE {
        once!(warn, kind = format_args!("{kind:#x}"), "FidelityFX (DLSS): only upscaling is served; a dispatch was refused");
        return UNKNOWN_TYPE;
    }
    // SAFETY: an upscaling, by its type.
    let dispatch = unsafe { desc.cast::<DispatchUpscale>().read() };
    // SAFETY: the title's context slot.
    let handle = unsafe { *context } as usize;
    let (flags, viewport, output) = {
        let table = contexts();
        let Some(ctx) = table.get(&handle) else {
            once!(warn, "FidelityFX (DLSS): a dispatch named an unknown context");
            return PARAMETER;
        };
        let output = if dispatch.upscale_size == [0, 0] { ctx.max_output } else { dispatch.upscale_size };
        if !fits(dispatch.render_size, ctx.max_render) || !fits(output, ctx.max_output) {
            once!(warn, render = ?dispatch.render_size, ?output, max_render = ?ctx.max_render, max_output = ?ctx.max_output,
                "FidelityFX (DLSS): dispatch sizes outside the context's");
            return PARAMETER;
        }
        (ctx.flags, ctx.viewport, output)
    };
    if let Some(index) = [0, 1, 2, 6].into_iter().find(|&i| dispatch.resources[i].resource.is_null()) {
        once!(warn, index, "FidelityFX (DLSS): a dispatch lacks a required texture");
        return PARAMETER;
    }
    let pending = Pending {
        dispatch,
        // The title records frame N's upscaling before it presents frame N.
        frame: external::title_frames() + 1,
        flags,
        output,
        viewport,
    };
    let list = dispatch.list.cast::<Object>().cast_const();
    if external::on_list(list, Box::new(move |l| upscale(l, pending))) {
        OK
    } else {
        once!(warn, "FidelityFX (DLSS): the title's list is not recording; the upscaling did not run");
        PARAMETER
    }
}

fn fits(extent: [u32; 2], max: [u32; 2]) -> bool {
    extent[0] != 0 && extent[1] != 0 && extent[0] <= max[0] && extent[1] <= max[1]
}

/// Records DLSS for one of the title's upscalings on `list`.
fn upscale(list: ListRef, p: Pending) {
    const COMPUTE_READ: u32 = 0x40;
    const UNORDERED: u32 = 0x8;
    let d = &p.dispatch;
    let render = d.render_size;
    let motion_size = if p.flags & DISPLAY_RESOLUTION_MOTION_VECTORS != 0 { p.output } else { render };
    // The host copy of resource `i` in the state the title says (or the one
    // DLSS reads in), brought up to date if it is an input.
    let texture = |i: usize, fallback: u32| {
        let r = &d.resources[i];
        if r.resource.is_null() {
            return None;
        }
        let resource = r.resource.cast::<Object>().cast_const();
        if i < 6 {
            external::prepare_input(list, resource)?;
        }
        let wanted = host_state(r.state).filter(|&s| s != 0).unwrap_or(fallback);
        external::host_texture(list, resource, wanted)
    };
    let (Some(color), Some(depth), Some(motion), Some(output)) =
        (texture(0, COMPUTE_READ), texture(1, COMPUTE_READ), texture(2, COMPUTE_READ), texture(6, UNORDERED))
    else {
        once!(warn, "FidelityFX (DLSS): a texture has no host copy; the upscaling did not run");
        return;
    };
    let exposure = texture(3, COMPUTE_READ);
    let reactive = if victory_reactive() { texture(4, COMPUTE_READ) } else { None };
    let input = |t: &(windows::Win32::Graphics::Direct3D12::ID3D12Resource, u32), size: [u32; 2]| {
        (t.0.clone(), t.1, Extent::of(size[0], size[1]))
    };
    let parts = [
        input(&color, render),
        input(&depth, render),
        input(&motion, motion_size),
        input(&output, p.output),
    ];
    let exposure = exposure.as_ref().map(|t| input(t, [1, 1]));
    let reactive = reactive.as_ref().map(|t| input(t, render));
    let u = Upscale {
        frame: p.frame,
        viewport: p.viewport,
        color: as_input(&parts[0]),
        depth: as_input(&parts[1]),
        motion: as_input(&parts[2]),
        output: as_input(&parts[3]),
        exposure: exposure.as_ref().map(as_input),
        reactive: reactive.as_ref().map(as_input),
        jitter: d.jitter,
        motion_scale: d.motion_scale,
        render,
        output_size: p.output,
        hdr: p.flags & HDR != 0,
        depth_inverted: p.flags & DEPTH_INVERTED != 0,
        auto_exposure: p.flags & AUTO_EXPOSURE != 0,
        motion_jittered: p.flags & MOTION_VECTORS_JITTER_CANCELLATION != 0,
        pre_exposure: d.pre_exposure,
        reset: d.reset != 0,
        near: d.camera_near,
        far: d.camera_far,
        fov_vertical: d.fov_vertical,
    };
    let code = external::record(list, |cmd| streamline::evaluate(cmd, &u));
    if code == Some(0) {
        external::output_written(d.resources[6].resource.cast::<Object>().cast_const());
        // Frame generation takes this upscaling's depth and motion vectors
        // at the present after the list's submission.
        streamline::note_inputs(
            list,
            d.resources[1].resource.cast::<Object>().cast_const(),
            d.resources[2].resource.cast::<Object>().cast_const(),
            u.camera(),
        );
    }
}

fn as_input(x: &(windows::Win32::Graphics::Direct3D12::ID3D12Resource, u32, Extent)) -> Input<'_> {
    Input {
        texture: &x.0,
        state: x.1,
        extent: x.2,
    }
}

/// `VICTORY_DLSS_REACTIVE=1`: FSR's reactive mask goes to DLSS as its
/// current-colour bias.
fn victory_reactive() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_DLSS_REACTIVE").is_some_and(|v| v == "1"))
}

pub(crate) fn module() -> HleModule {
    HleModule {
        name: "dlss",
        dlls: &["amd_fidelityfx_loader_xbox.dll"],
        exports: vec![
            hle_export!(ffxConfigure),
            hle_export!(ffxCreateContext),
            hle_export!(ffxDestroyContext),
            hle_export!(ffxDispatch),
            hle_export!(ffxQuery),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr::null_mut;

    /// FidelityFX's sequence: phases 8 x ratio^2, Halton (2, 3) minus a half.
    #[test]
    fn jitter_is_fidelityfxs() {
        assert_eq!(jitter_phase_count(1280, 1920), 18);
        assert_eq!(jitter_phase_count(1920, 1920), 8);
        assert_eq!(jitter_phase_count(960, 1920), 32);
        assert_eq!(jitter_offset(0, 18), Some([0.0, 1.0 / 3.0 - 0.5]));
        assert_eq!(jitter_offset(1, 18), Some([0.25 - 0.5, 2.0 / 3.0 - 0.5]));
        assert_eq!(jitter_offset(18, 18), jitter_offset(0, 18));
        assert_eq!(jitter_offset(3, 0), None);
        assert!((halton(5, 2) - 0.625).abs() < 1e-6);
    }

    #[test]
    fn render_sizes_follow_the_dlss_mode() {
        let ratio = |m: Mode, d: [u32; 2]| d.map(|v| (v as f32 / m.ratio()) as u32);
        let display = [1920, 1080];
        assert_eq!(render_resolution(1, display, None, ratio), Some([1280, 720]));
        assert_eq!(render_resolution(3, display, None, ratio), Some([960, 540]));
        assert_eq!(render_resolution(1, display, Some(Mode::Performance), ratio), Some([960, 540]));
        assert_eq!(render_resolution(2, display, Some(Mode::Dlaa), ratio), Some([1920, 1080]));
        assert_eq!(render_resolution(0, display, Some(Mode::Performance), ratio), Some([1920, 1080]));
        assert_eq!(render_resolution(9, display, None, ratio), None);
    }

    #[test]
    fn version_queries_answer() {
        let mut count = 0u64;
        let mut q = GetVersions {
            header: Header { kind: GET_VERSIONS, next: null_mut() },
            create_kind: CREATE_UPSCALE,
            device: null_mut(),
            count: &mut count,
            ids: null_mut(),
            names: null_mut(),
        };
        assert_eq!(ffxQuery(null_mut(), &mut q.header), OK);
        assert_eq!(count, 1);
        let mut name = std::ptr::null();
        let mut id = 0u64;
        q.names = &mut name;
        q.ids = &mut id;
        assert_eq!(ffxQuery(null_mut(), &mut q.header), OK);
        assert_eq!(id, VERSION_ID);
        // SAFETY: our static name.
        assert!(unsafe { std::ffi::CStr::from_ptr(name) }.to_str().unwrap().starts_with("4."));
        let (mut x, mut y) = (9.0f32, 9.0f32);
        let mut j = JitterOffset {
            header: Header { kind: QUERY_JITTER_OFFSET, next: null_mut() },
            index: 1,
            phase_count: 18,
            out_x: &mut x,
            out_y: &mut y,
        };
        assert_eq!(ffxQuery(null_mut(), &mut j.header), OK);
        assert_eq!([x, y], [-0.25, 2.0 / 3.0 - 0.5]);
        let mut other = Header { kind: 0x2_0001, next: null_mut() };
        assert_eq!(ffxQuery(null_mut(), &mut other), UNKNOWN_TYPE);
    }

    #[test]
    fn contexts_are_made_and_let_go() {
        let mut create = CreateUpscale {
            header: Header { kind: CREATE_UPSCALE, next: null_mut() },
            flags: 0x29,
            max_render: [1280, 720],
            max_output: [1920, 1080],
            message: 0,
        };
        let mut handle: *mut c_void = null_mut();
        assert_eq!(ffxCreateContext(&mut handle, &mut create.header, std::ptr::null()), OK);
        assert!(!handle.is_null());
        let mut fg = Header { kind: 0x2_0000, next: null_mut() };
        let mut other: *mut c_void = null_mut();
        assert_eq!(ffxCreateContext(&mut other, &mut fg, std::ptr::null()), NO_PROVIDER);
        // A dispatch without a list does not run (and does not crash).
        // SAFETY: plain data, zero for every field.
        let mut d: DispatchUpscale = unsafe { std::mem::zeroed() };
        d.header.kind = DISPATCH_UPSCALE;
        d.render_size = [1280, 720];
        assert_eq!(ffxDispatch(&mut handle, &d.header), PARAMETER);
        assert_eq!(ffxDestroyContext(&mut handle, std::ptr::null()), OK);
        assert!(handle.is_null());
    }

    #[test]
    fn resource_states_read_as_the_pc_backend_reads_them() {
        assert_eq!(host_state(0xc), Some(0xc0));
        assert_eq!(host_state(0x2), Some(0x8));
        assert_eq!(host_state(0x200), Some(0x10));
        assert_eq!(host_state(0x14), None);
    }

    /// Without DLSS asked for, the title's own DLLs serve its imports.
    #[test]
    fn off_unless_asked() {
        assert!(!serving());
        assert!(!crate::registry().iter().any(|m| m.serves("amd_fidelityfx_loader_xbox.dll")));
    }
}
