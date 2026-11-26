//! NVIDIA Streamline (DLSS Super Resolution, DLSS Frame Generation, Reflex)
//! on the host GPU, OFF unless asked for: `VICTORY_DLSS=<quality|balanced|
//! performance|ultraperformance|dlaa>` and/or `VICTORY_FRAMEGEN=1`, with the
//! SDK's binaries in `VICTORY_STREAMLINE_DIR`. Design: harness/DLSS_FG.md.
//!
//! The SDK is not needed to build: `sl.interposer.dll` is loaded at run
//! time (after its Authenticode signature checks out) and the few
//! structures used are declared here, as Streamline 2.14.16's headers lay
//! them out (the size tests below hold them to it).
//!
//! Integration is Streamline's "manual hooking": `slInit` before our host
//! device exists ([`early`]), `slSetD3DDevice` and the host queue made
//! through the proxy device ([`device_made`]), the swap chain made through
//! the proxy factory ([`proxy_factory`]) so that its Present runs
//! Streamline's (frame generation lives there). Every Streamline call but
//! Reflex's sleep is made under one lock: most are not thread safe, and
//! frame tokens are a ring of six that a call may move on.

use std::ffi::{CStr, c_char, c_void};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::{ID3D12Device, ID3D12GraphicsCommandList, ID3D12Resource};
use windows::Win32::Graphics::Dxgi::IDXGIFactory2;
use windows::core::Interface;

/// The Streamline version whose structures are declared here.
const SDK_VERSION: u64 = (2 << 48) | (14 << 32) | (16 << 16) | 0xfedc;

// Features.
const DLSS: u32 = 0;
const REFLEX: u32 = 3;
const PCL: u32 = 4;
const DLSS_G: u32 = 1000;

// Buffer types.
const DEPTH: u32 = 0;
const MOTION_VECTORS: u32 = 1;
const HUDLESS: u32 = 2;
const SCALING_INPUT: u32 = 3;
const SCALING_OUTPUT: u32 = 4;
const EXPOSURE: u32 = 13;
const UI_COLOR_AND_ALPHA: u32 = 23;
const BIAS_CURRENT_COLOR: u32 = 29;

// PCL markers.
const SIMULATION_START: u32 = 0;
const SIMULATION_END: u32 = 1;
const RENDER_SUBMIT_START: u32 = 2;
const RENDER_SUBMIT_END: u32 = 3;
const PRESENT_START: u32 = 4;
const PRESENT_END: u32 = 5;

/// `sl::Boolean`.
const FALSE: u8 = 0;
const TRUE: u8 = 1;
const INVALID: u8 = 2;
const INVALID_FLOAT: f32 = f32::MAX;

// ----------------------------------------------------------------------------
// Streamline's structures (sl_struct.h, sl_core_types.h, sl_consts.h,
// sl_dlss.h, sl_dlss_g.h, sl_reflex.h), version 2.14.16.

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct StructType(u32, u16, u16, [u8; 8]);

#[repr(C)]
#[derive(Clone, Copy)]
struct Base {
    next: *mut Base,
    kind: StructType,
    version: usize,
}

impl Base {
    const fn new(kind: StructType, version: usize) -> Self {
        Base {
            next: std::ptr::null_mut(),
            kind,
            version,
        }
    }
}

#[repr(C)]
struct Preferences {
    base: Base,
    show_console: bool,
    log_level: u32,
    paths_to_plugins: *const *const u16,
    num_paths_to_plugins: u32,
    path_to_logs_and_data: *const u16,
    allocate_callback: usize,
    release_callback: usize,
    log_message_callback: Option<extern "C" fn(u32, *const c_char)>,
    flags: u64,
    features_to_load: *const u32,
    num_features_to_load: u32,
    application_id: u32,
    engine: u32,
    engine_version: *const c_char,
    project_id: *const c_char,
    render_api: u32,
}
const PREFERENCES: StructType =
    StructType(0x1ca10965, 0xbf8e, 0x432b, [0x8d, 0xa1, 0x67, 0x16, 0xd8, 0x79, 0xfb, 0x14]);

// Preference flags.
const DISABLE_CL_STATE_TRACKING: u64 = 1 << 0;
const DISABLE_DEBUG_TEXT: u64 = 1 << 1;
const USE_MANUAL_HOOKING: u64 = 1 << 2;
const USE_FRAME_BASED_RESOURCE_TAGGING: u64 = 1 << 7;

#[repr(C)]
#[derive(Clone, Copy)]
struct Resource {
    base: Base,
    kind: u8,
    native: *mut c_void,
    memory: *mut c_void,
    view: *mut c_void,
    state: u32,
    width: u32,
    height: u32,
    native_format: u32,
    mip_levels: u32,
    array_layers: u32,
    gpu_virtual_address: u64,
    flags: u32,
    usage: u32,
    internal_flags: u16,
    reserved: u16,
}
const RESOURCE: StructType =
    StructType(0x3a9d70cf, 0x2418, 0x4b72, [0x83, 0x91, 0x13, 0xf8, 0x72, 0x1c, 0x72, 0x61]);

impl Resource {
    /// A 2D texture in host resource state `state`.
    fn texture(native: &ID3D12Resource, state: u32) -> Self {
        Resource {
            base: Base::new(RESOURCE, 1),
            kind: 0,
            native: native.as_raw(),
            memory: std::ptr::null_mut(),
            view: std::ptr::null_mut(),
            state,
            width: 0,
            height: 0,
            native_format: 0,
            mip_levels: 0,
            array_layers: 0,
            gpu_virtual_address: 0,
            flags: 0,
            usage: 0,
            internal_flags: 0,
            reserved: 0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Extent {
    pub top: u32,
    pub left: u32,
    pub width: u32,
    pub height: u32,
}

impl Extent {
    pub fn of(width: u32, height: u32) -> Self {
        Extent {
            top: 0,
            left: 0,
            width,
            height,
        }
    }
}

// Lifecycles.
const ONLY_VALID_NOW: u32 = 0;

#[repr(C)]
#[derive(Clone, Copy)]
struct ResourceTag {
    base: Base,
    resource: *mut Resource,
    kind: u32,
    lifecycle: u32,
    extent: Extent,
}
const RESOURCE_TAG: StructType =
    StructType(0x4c6a5aad, 0xb445, 0x496c, [0x87, 0xff, 0x1a, 0xf3, 0x84, 0x5b, 0xe6, 0x53]);

#[repr(C)]
#[derive(Clone, Copy)]
struct Viewport {
    base: Base,
    value: u32,
}
const VIEWPORT: StructType =
    StructType(0x171b6435, 0x9b3c, 0x4fc8, [0x99, 0x94, 0xfb, 0xe5, 0x25, 0x69, 0xaa, 0xa4]);

impl Viewport {
    const fn new(value: u32) -> Self {
        Viewport {
            base: Base::new(VIEWPORT, 1),
            value,
        }
    }
}

#[repr(C)]
struct AdapterInfo {
    base: Base,
    luid: *const u8,
    luid_size: u32,
    vk_physical_device: *mut c_void,
}
const ADAPTER_INFO: StructType =
    StructType(0x0677315f, 0xa746, 0x4492, [0x9f, 0x42, 0xcb, 0x61, 0x42, 0xc9, 0xc3, 0xd4]);

#[repr(C)]
#[derive(Clone, Copy)]
struct Float4x4([[f32; 4]; 4]);

const IDENTITY: Float4x4 = Float4x4([
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [0.0, 0.0, 0.0, 1.0],
]);

#[repr(C)]
#[derive(Clone, Copy)]
struct Constants {
    base: Base,
    camera_view_to_clip: Float4x4,
    clip_to_camera_view: Float4x4,
    clip_to_lens_clip: Float4x4,
    clip_to_prev_clip: Float4x4,
    prev_clip_to_clip: Float4x4,
    jitter_offset: [f32; 2],
    mvec_scale: [f32; 2],
    camera_pinhole_offset: [f32; 2],
    camera_pos: [f32; 3],
    camera_up: [f32; 3],
    camera_right: [f32; 3],
    camera_fwd: [f32; 3],
    camera_near: f32,
    camera_far: f32,
    camera_fov: f32,
    camera_aspect_ratio: f32,
    motion_vectors_invalid_value: f32,
    depth_inverted: u8,
    camera_motion_included: u8,
    motion_vectors_3d: u8,
    reset: u8,
    orthographic_projection: u8,
    motion_vectors_dilated: u8,
    motion_vectors_jittered: u8,
    min_relative_linear_depth_object_separation: f32,
}
const CONSTANTS: StructType =
    StructType(0xdcd35ad7, 0x4e4a, 0x4bad, [0xa9, 0x0c, 0xe0, 0xc4, 0x9e, 0xb2, 0x3a, 0xfe]);

#[repr(C)]
#[derive(Clone, Copy)]
struct DlssOptions {
    base: Base,
    mode: u32,
    output_width: u32,
    output_height: u32,
    sharpness: f32,
    pre_exposure: f32,
    exposure_scale: f32,
    color_buffers_hdr: u8,
    indicator_invert_axis_x: u8,
    indicator_invert_axis_y: u8,
    presets: [u32; 6],
    use_auto_exposure: u8,
    alpha_upscaling_enabled: u8,
}
const DLSS_OPTIONS: StructType =
    StructType(0x6ac826e4, 0x4c61, 0x4101, [0xa9, 0x2d, 0x63, 0x8d, 0x42, 0x10, 0x57, 0xb8]);

#[repr(C)]
#[derive(Clone, Copy)]
struct DlssOptimalSettings {
    base: Base,
    optimal_render_width: u32,
    optimal_render_height: u32,
    optimal_sharpness: f32,
    render_width_min: u32,
    render_height_min: u32,
    render_width_max: u32,
    render_height_max: u32,
}
const DLSS_OPTIMAL_SETTINGS: StructType =
    StructType(0xef1d0957, 0xfd58, 0x4df7, [0xb5, 0x04, 0x8b, 0x69, 0xd8, 0xaa, 0x6b, 0x76]);

#[repr(C)]
#[derive(Clone, Copy)]
struct DlssgOptions {
    base: Base,
    mode: u32,
    num_frames_to_generate: u32,
    flags: u32,
    dynamic_res_width: u32,
    dynamic_res_height: u32,
    num_back_buffers: u32,
    mvec_depth_width: u32,
    mvec_depth_height: u32,
    color_width: u32,
    color_height: u32,
    color_buffer_format: u32,
    mvec_buffer_format: u32,
    depth_buffer_format: u32,
    hud_less_buffer_format: u32,
    ui_buffer_format: u32,
    on_error_callback: usize,
    b_reserved15: u8,
    queue_parallelism_mode: u32,
    enable_user_interface_recomposition: u8,
    dynamic_target_frame_rate: f32,
}
const DLSSG_OPTIONS: StructType =
    StructType(0xfac5f1cb, 0x2dfd, 0x4f36, [0xa1, 0xe6, 0x3a, 0x9e, 0x86, 0x52, 0x56, 0xc5]);

#[repr(C)]
#[derive(Clone, Copy)]
struct DlssgState {
    base: Base,
    estimated_vram_usage_in_bytes: u64,
    status: u32,
    min_width_or_height: u32,
    num_frames_actually_presented: u32,
    num_frames_to_generate_max: u32,
    b_reserved4: u8,
    b_is_vsync_support_available: u8,
    inputs_processing_completion_fence: *mut c_void,
    last_present_inputs_processing_completion_fence_value: u64,
    b_is_dynamic_mfg_supported: u8,
}
const DLSSG_STATE: StructType =
    StructType(0xcc8ac8e1, 0xa179, 0x44f5, [0x97, 0xfa, 0xe7, 0x41, 0x12, 0xf9, 0xbc, 0x61]);

#[repr(C)]
#[derive(Clone, Copy)]
struct ReflexOptions {
    base: Base,
    mode: u32,
    frame_limit_us: u32,
    use_markers_to_optimize: bool,
    virtual_key: u16,
    id_thread: u32,
}
const REFLEX_OPTIONS: StructType =
    StructType(0xf03af81a, 0x6d0b, 0x4902, [0xa6, 0x51, 0xc4, 0x96, 0x5e, 0x21, 0x54, 0x34]);

// ----------------------------------------------------------------------------
// The library.

type Token = *const c_void;
type FnInit = unsafe extern "C" fn(*const Preferences, u64) -> i32;
type FnSupported = unsafe extern "C" fn(u32, *const AdapterInfo) -> i32;
type FnLoaded = unsafe extern "C" fn(u32, *mut bool) -> i32;
type FnSetDevice = unsafe extern "C" fn(*mut c_void) -> i32;
type FnUpgrade = unsafe extern "C" fn(*mut *mut c_void) -> i32;
type FnNewToken = unsafe extern "C" fn(*mut Token, *const u32) -> i32;
type FnSetTags = unsafe extern "C" fn(Token, *const Viewport, *const ResourceTag, u32, *mut c_void) -> i32;
type FnSetConstants = unsafe extern "C" fn(*const Constants, Token, *const Viewport) -> i32;
type FnEvaluate = unsafe extern "C" fn(u32, Token, *const *const Base, u32, *mut c_void) -> i32;
type FnFree = unsafe extern "C" fn(u32, *const Viewport) -> i32;
type FnFeatureFunction = unsafe extern "C" fn(u32, *const c_char, *mut *mut c_void) -> i32;
type FnDlssOptions = unsafe extern "C" fn(*const Viewport, *const DlssOptions) -> i32;
type FnDlssOptimal = unsafe extern "C" fn(*const DlssOptions, *mut DlssOptimalSettings) -> i32;
type FnDlssgOptions = unsafe extern "C" fn(*const Viewport, *const DlssgOptions) -> i32;
type FnDlssgState = unsafe extern "C" fn(*const Viewport, *mut DlssgState, *const DlssgOptions) -> i32;
type FnReflexOptions = unsafe extern "C" fn(*const ReflexOptions) -> i32;
type FnReflexSleep = unsafe extern "C" fn(Token) -> i32;
type FnMarker = unsafe extern "C" fn(u32, Token) -> i32;

struct Sl {
    _module: windows_sys::Win32::Foundation::HMODULE,
    supported: FnSupported,
    loaded: FnLoaded,
    set_device: FnSetDevice,
    upgrade: FnUpgrade,
    new_token: FnNewToken,
    set_tags: FnSetTags,
    set_constants: FnSetConstants,
    evaluate: FnEvaluate,
    free: FnFree,
    feature_function: FnFeatureFunction,
}

// SAFETY: a loaded module's functions; calls are serialized by `LOCK`.
unsafe impl Send for Sl {}
// SAFETY: as above.
unsafe impl Sync for Sl {}

/// Functions of the features, found once the device is set.
#[derive(Default)]
struct Features {
    dlss_options: Option<FnDlssOptions>,
    dlss_optimal: Option<FnDlssOptimal>,
    dlssg_options: Option<FnDlssgOptions>,
    dlssg_state: Option<FnDlssgState>,
    reflex_options: Option<FnReflexOptions>,
    reflex_sleep: Option<FnReflexSleep>,
    marker: Option<FnMarker>,
}

static SL: OnceLock<Option<Sl>> = OnceLock::new();
static FEATURES: OnceLock<Features> = OnceLock::new();
/// What works on this machine, once the device is set.
static READY: OnceLock<Ready> = OnceLock::new();
/// Every Streamline call but the sleep.
static LOCK: Mutex<()> = Mutex::new(());

#[derive(Clone, Copy, Default, Debug)]
struct Ready {
    dlss: bool,
    framegen: bool,
    reflex: bool,
    pcl: bool,
}

fn held() -> std::sync::MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

macro_rules! once {
    ($level:ident, $($arg:tt)*) => {{
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| tracing::$level!($($arg)*));
    }};
}

// ----------------------------------------------------------------------------
// Switches.

/// A DLSS mode (`VICTORY_DLSS`), as `sl::DLSSMode`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Performance = 1,
    Balanced = 2,
    Quality = 3,
    UltraPerformance = 4,
    Dlaa = 6,
}

impl Mode {
    /// The value of `VICTORY_DLSS`: `None` for unset, empty, `0` or `off`.
    pub fn parse(value: &str) -> Option<Result<Mode, String>> {
        Some(Ok(match value.trim().to_ascii_lowercase().as_str() {
            "" | "0" | "off" => return None,
            "1" | "on" | "quality" => Mode::Quality,
            "balanced" => Mode::Balanced,
            "performance" => Mode::Performance,
            "ultraperformance" | "ultra_performance" | "ultra-performance" => Mode::UltraPerformance,
            "dlaa" | "native" => Mode::Dlaa,
            other => return Some(Err(other.to_owned())),
        }))
    }

    /// The per-dimension ratio NVIDIA documents for the mode.
    pub fn ratio(self) -> f32 {
        match self {
            Mode::Dlaa => 1.0,
            Mode::Quality => 1.5,
            Mode::Balanced => 1.72,
            Mode::Performance => 2.0,
            Mode::UltraPerformance => 3.0,
        }
    }

    /// The next mode with a higher render resolution, if any.
    fn finer(self) -> Option<Mode> {
        match self {
            Mode::UltraPerformance => Some(Mode::Performance),
            Mode::Performance => Some(Mode::Balanced),
            Mode::Balanced => Some(Mode::Quality),
            Mode::Quality => Some(Mode::Dlaa),
            Mode::Dlaa => None,
        }
    }
}

/// `VICTORY_FRAMEGEN=1`.
pub fn framegen_wanted() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_FRAMEGEN"))
}

/// The DLSS mode asked for: `VICTORY_DLSS`, or quality when only frame
/// generation is (it takes its depth and motion vectors from the upscaling,
/// which is then ours).
pub fn mode() -> Option<Mode> {
    static MODE: OnceLock<Option<Mode>> = OnceLock::new();
    *MODE.get_or_init(|| {
        let asked = std::env::var("VICTORY_DLSS").ok().and_then(|v| match Mode::parse(&v) {
            Some(Ok(mode)) => Some(mode),
            Some(Err(other)) => {
                tracing::warn!(value = other, "VICTORY_DLSS: unknown mode (quality, balanced, performance, ultraperformance, dlaa); DLSS stays off");
                None
            }
            None => None,
        });
        asked.or_else(|| framegen_wanted().then_some(Mode::Quality))
    })
}

/// Whether anything here was asked for.
pub fn wanted() -> bool {
    mode().is_some()
}

/// `VICTORY_DLSS_JITTER`: signs applied to the title's jitter.
pub fn jitter_signs() -> [f32; 2] {
    static SIGNS: OnceLock<[f32; 2]> = OnceLock::new();
    *SIGNS.get_or_init(|| parse_jitter(&std::env::var("VICTORY_DLSS_JITTER").unwrap_or_default()))
}

fn parse_jitter(value: &str) -> [f32; 2] {
    match value.trim().to_ascii_lowercase().as_str() {
        "flipx" => [-1.0, 1.0],
        "flipy" => [1.0, -1.0],
        "flipxy" | "flip" => [-1.0, -1.0],
        _ => [1.0, 1.0],
    }
}

// ----------------------------------------------------------------------------
// Start.

/// Loads Streamline and calls `slInit`, if DLSS or frame generation is
/// asked for. Before the host device is made.
pub(crate) fn early() {
    if !wanted() {
        return;
    }
    let _ = SL.get_or_init(|| match load() {
        Ok(sl) => Some(sl),
        Err(why) => {
            tracing::warn!("Streamline: {why}; DLSS and frame generation stay off");
            None
        }
    });
}

fn sl() -> Option<&'static Sl> {
    SL.get().and_then(Option::as_ref)
}

/// The folder with `sl.interposer.dll` and the plugins.
fn folder() -> Result<std::path::PathBuf, String> {
    let dir = std::env::var_os("VICTORY_STREAMLINE_DIR")
        .ok_or("VICTORY_STREAMLINE_DIR is not set (the SDK's bin\\x64 folder)")?;
    std::path::absolute(dir).map_err(|e| e.to_string())
}

fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    s.encode_wide().chain([0]).collect()
}

/// Whether the file has a valid Authenticode signature (as Streamline's
/// `verifyEmbeddedSignature`, without the signer check).
fn signed(path: &std::path::Path) -> bool {
    use windows_sys::Win32::Security::WinTrust::*;
    let file = wide(path.as_os_str());
    let mut info = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: file.as_ptr(),
        ..Default::default()
    };
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        dwStateAction: WTD_STATEACTION_VERIFY,
        ..Default::default()
    };
    data.Anonymous.pFile = &mut info;
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    // SAFETY: a filled-in request for a local file; closed below.
    let status = unsafe { WinVerifyTrust(std::ptr::null_mut(), &mut action, (&raw mut data).cast()) };
    data.dwStateAction = WTD_STATEACTION_CLOSE;
    // SAFETY: closes the state the verification opened.
    unsafe { WinVerifyTrust(std::ptr::null_mut(), &mut action, (&raw mut data).cast()) };
    status == 0
}

extern "C" fn log_message(kind: u32, message: *const c_char) {
    if message.is_null() {
        return;
    }
    // SAFETY: a NUL-terminated message from Streamline.
    let text = unsafe { CStr::from_ptr(message) }.to_string_lossy();
    let text = text.trim_end();
    match kind {
        2 => tracing::warn!(target: "streamline", "{text}"),
        1 => tracing::info!(target: "streamline", "warning: {text}"),
        _ => tracing::debug!(target: "streamline", "{text}"),
    }
}

fn load() -> Result<Sl, String> {
    use windows_sys::Win32::System::LibraryLoader::{
        GetProcAddress, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
    };
    let dir = folder()?;
    let path = dir.join("sl.interposer.dll");
    if !path.is_file() {
        return Err(format!("no sl.interposer.dll in {}", dir.display()));
    }
    if !signed(&path) {
        return Err(format!("{} has no valid signature", path.display()));
    }
    let file = wide(path.as_os_str());
    // Its own folder and System32 only, never the current folder.
    // SAFETY: a NUL-terminated path to a signed library.
    let module =
        unsafe { LoadLibraryExW(file.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32) };
    if module.is_null() {
        return Err(format!("sl.interposer.dll did not load ({})", std::io::Error::last_os_error()));
    }
    let find = |name: &CStr| -> Result<*const c_void, String> {
        // SAFETY: a loaded module and a NUL-terminated name.
        unsafe { GetProcAddress(module, name.as_ptr().cast()) }
            .map(|f| f as *const c_void)
            .ok_or_else(|| format!("sl.interposer.dll has no {}", name.to_string_lossy()))
    };
    // SAFETY: Streamline's exports, with the signatures of sl_core_api.h.
    let sl = unsafe {
        Sl {
            _module: module,
            supported: std::mem::transmute::<*const c_void, FnSupported>(find(c"slIsFeatureSupported")?),
            loaded: std::mem::transmute::<*const c_void, FnLoaded>(find(c"slIsFeatureLoaded")?),
            set_device: std::mem::transmute::<*const c_void, FnSetDevice>(find(c"slSetD3DDevice")?),
            upgrade: std::mem::transmute::<*const c_void, FnUpgrade>(find(c"slUpgradeInterface")?),
            new_token: std::mem::transmute::<*const c_void, FnNewToken>(find(c"slGetNewFrameToken")?),
            set_tags: std::mem::transmute::<*const c_void, FnSetTags>(find(c"slSetTagForFrame")?),
            set_constants: std::mem::transmute::<*const c_void, FnSetConstants>(find(c"slSetConstants")?),
            evaluate: std::mem::transmute::<*const c_void, FnEvaluate>(find(c"slEvaluateFeature")?),
            free: std::mem::transmute::<*const c_void, FnFree>(find(c"slFreeResources")?),
            feature_function: std::mem::transmute::<*const c_void, FnFeatureFunction>(find(c"slGetFeatureFunction")?),
        }
    };
    let init = find(c"slInit")?;
    // SAFETY: as above.
    let init = unsafe { std::mem::transmute::<*const c_void, FnInit>(init) };
    let plugins = wide(dir.as_os_str());
    let paths = [plugins.as_ptr()];
    let features: Vec<u32> = if framegen_wanted() {
        vec![DLSS, DLSS_G, REFLEX, PCL]
    } else {
        vec![DLSS, PCL]
    };
    let level = match std::env::var("VICTORY_STREAMLINE_LOG").as_deref() {
        Ok("0") => 0,
        Ok("2") => 2,
        _ => 1,
    };
    let prefs = Preferences {
        base: Base::new(PREFERENCES, 1),
        show_console: false,
        log_level: level,
        paths_to_plugins: paths.as_ptr(),
        num_paths_to_plugins: 1,
        path_to_logs_and_data: std::ptr::null(),
        allocate_callback: 0,
        release_callback: 0,
        log_message_callback: Some(log_message),
        // No downloads (no OTA updates): only the files in the folder run.
        flags: DISABLE_CL_STATE_TRACKING | DISABLE_DEBUG_TEXT | USE_MANUAL_HOOKING | USE_FRAME_BASED_RESOURCE_TAGGING,
        features_to_load: features.as_ptr(),
        num_features_to_load: features.len() as u32,
        application_id: 0,
        engine: 0,
        engine_version: c"1.0".as_ptr(),
        // A fixed id for this layer (NGX wants one without an application
        // id); it names nothing.
        project_id: c"5b2f8e0a-7c41-4d9e-a3b6-1e0d9c4f72a8".as_ptr(),
        render_api: 1,
    };
    // SAFETY: filled-in preferences; the strings live through the call.
    let code = unsafe { init(&prefs, SDK_VERSION) };
    if code != 0 {
        return Err(format!("slInit failed ({})", result_name(code)));
    }
    tracing::info!(folder = %dir.display(), framegen = framegen_wanted(), "Streamline initialised (manual hooking)");
    Ok(sl)
}

/// `sl::Result` by name, for the log.
fn result_name(code: i32) -> &'static str {
    const NAMES: [&str; 40] = [
        "eOk", "eErrorIO", "eErrorDriverOutOfDate", "eErrorOSOutOfDate", "eErrorOSDisabledHWS",
        "eErrorDeviceNotCreated", "eErrorNoSupportedAdapterFound", "eErrorAdapterNotSupported", "eErrorNoPlugins",
        "eErrorVulkanAPI", "eErrorDXGIAPI", "eErrorD3DAPI", "eErrorNRDAPI", "eErrorNVAPI", "eErrorReflexAPI",
        "eErrorNGXFailed", "eErrorJSONParsing", "eErrorMissingProxy", "eErrorMissingResourceState",
        "eErrorInvalidIntegration", "eErrorMissingInputParameter", "eErrorNotInitialized", "eErrorComputeFailed",
        "eErrorInitNotCalled", "eErrorExceptionHandler", "eErrorInvalidParameter", "eErrorMissingConstants",
        "eErrorDuplicatedConstants", "eErrorMissingOrInvalidAPI", "eErrorCommonConstantsMissing",
        "eErrorUnsupportedInterface", "eErrorFeatureMissing", "eErrorFeatureNotSupported", "eErrorFeatureMissingHooks",
        "eErrorFeatureFailedToLoad", "eErrorFeatureWrongPriority", "eErrorFeatureMissingDependency",
        "eErrorFeatureManagerInvalidState", "eErrorInvalidState", "eWarnOutOfVRAM",
    ];
    usize::try_from(code).ok().and_then(|i| NAMES.get(i)).copied().unwrap_or("unknown")
}

/// Streamline wraps `object` (an AddRef'd COM pointer) in its proxy; the
/// proxy, or `None` if it would not.
fn upgraded<T: Interface>(object: &T) -> Option<T> {
    let sl = sl()?;
    let mut raw = object.clone().into_raw();
    let _lock = held();
    // SAFETY: a live COM object; Streamline puts its proxy in its place.
    let code = unsafe { (sl.upgrade)(&mut raw) };
    if code != 0 || raw.is_null() {
        // SAFETY: the reference given to the call, if it is still ours.
        if !raw.is_null() {
            drop(unsafe { T::from_raw(raw) });
        }
        tracing::warn!(code = result_name(code), "Streamline: slUpgradeInterface failed");
        return None;
    }
    // SAFETY: the proxy, one reference of it ours.
    Some(unsafe { T::from_raw(raw) })
}

/// Tells Streamline the host device and finds what this machine supports.
/// The proxy device to make the host queue with (its CreateCommandQueue is a
/// hook Streamline needs), if Streamline is on.
pub(crate) fn device_made(device: &ID3D12Device) -> Option<ID3D12Device> {
    let sl = sl()?;
    {
        let _lock = held();
        // SAFETY: our native device.
        let code = unsafe { (sl.set_device)(device.as_raw()) };
        if code != 0 {
            tracing::warn!(code = result_name(code), "Streamline: slSetD3DDevice failed; DLSS stays off");
            let _ = READY.set(Ready::default());
            return None;
        }
    }
    // SAFETY: a plain query.
    let luid = unsafe { device.GetAdapterLuid() };
    let info = AdapterInfo {
        base: Base::new(ADAPTER_INFO, 1),
        luid: (&raw const luid).cast(),
        luid_size: size_of_val(&luid) as u32,
        vk_physical_device: std::ptr::null_mut(),
    };
    let check = |feature: u32, name: &str| {
        let _lock = held();
        // SAFETY: a filled-in adapter description.
        let code = unsafe { (sl.supported)(feature, &info) };
        let mut loaded = false;
        // SAFETY: an out flag.
        unsafe { (sl.loaded)(feature, &mut loaded) };
        if code != 0 || !loaded {
            tracing::warn!(feature = name, supported = result_name(code), loaded, "Streamline: feature not available");
        }
        code == 0 && loaded
    };
    let ready = Ready {
        dlss: check(DLSS, "DLSS"),
        framegen: framegen_wanted() && check(DLSS_G, "DLSS-G"),
        reflex: framegen_wanted() && check(REFLEX, "Reflex"),
        pcl: check(PCL, "PCL"),
    };
    let find = |feature: u32, name: &CStr| -> Option<*mut c_void> {
        let mut f = std::ptr::null_mut();
        let _lock = held();
        // SAFETY: a NUL-terminated name and an out pointer.
        let code = unsafe { (sl.feature_function)(feature, name.as_ptr(), &mut f) };
        (code == 0 && !f.is_null()).then_some(f)
    };
    // SAFETY: the feature functions, with the signatures of their headers.
    let features = unsafe {
        Features {
            dlss_options: find(DLSS, c"slDLSSSetOptions").map(|f| std::mem::transmute::<*mut c_void, FnDlssOptions>(f)),
            dlss_optimal: find(DLSS, c"slDLSSGetOptimalSettings")
                .map(|f| std::mem::transmute::<*mut c_void, FnDlssOptimal>(f)),
            dlssg_options: ready
                .framegen
                .then(|| find(DLSS_G, c"slDLSSGSetOptions"))
                .flatten()
                .map(|f| std::mem::transmute::<*mut c_void, FnDlssgOptions>(f)),
            dlssg_state: ready
                .framegen
                .then(|| find(DLSS_G, c"slDLSSGGetState"))
                .flatten()
                .map(|f| std::mem::transmute::<*mut c_void, FnDlssgState>(f)),
            reflex_options: ready
                .reflex
                .then(|| find(REFLEX, c"slReflexSetOptions"))
                .flatten()
                .map(|f| std::mem::transmute::<*mut c_void, FnReflexOptions>(f)),
            reflex_sleep: ready
                .reflex
                .then(|| find(REFLEX, c"slReflexSleep"))
                .flatten()
                .map(|f| std::mem::transmute::<*mut c_void, FnReflexSleep>(f)),
            marker: ready
                .pcl
                .then(|| find(PCL, c"slPCLSetMarker"))
                .flatten()
                .map(|f| std::mem::transmute::<*mut c_void, FnMarker>(f)),
        }
    };
    let ready = Ready {
        dlss: ready.dlss && features.dlss_options.is_some(),
        framegen: ready.framegen && features.dlssg_options.is_some() && features.reflex_sleep.is_some(),
        ..ready
    };
    if let Some(set) = features.reflex_options
        && ready.framegen
    {
        let options = ReflexOptions {
            base: Base::new(REFLEX_OPTIONS, 1),
            mode: 1, // low latency
            frame_limit_us: 0,
            use_markers_to_optimize: false,
            virtual_key: 0,
            id_thread: 0,
        };
        let _lock = held();
        // SAFETY: filled-in options.
        let code = unsafe { set(&options) };
        tracing::info!(code = result_name(code), "Streamline: Reflex low latency");
    }
    let _ = FEATURES.set(features);
    let _ = READY.set(ready);
    tracing::info!(?ready, "Streamline: device set");
    if framegen_wanted() && !ready.framegen {
        tracing::warn!("frame generation was asked for and is not available (see the lines above; it needs Windows' hardware-accelerated GPU scheduling and an RTX 40/50 card)");
    }
    // Without DLSS nothing of Streamline's is used (the title's own upscaler runs).
    if !ready.dlss {
        return None;
    }
    upgraded(device)
}

/// The proxy of `factory` our swap chain must be made with, if Streamline
/// is on: its Present, GetBuffer, ResizeBuffers and the like are
/// Streamline's then.
pub(crate) fn proxy_factory(factory: &IDXGIFactory2) -> Option<IDXGIFactory2> {
    active().then(|| upgraded(factory)).flatten()
}

fn ready() -> Ready {
    READY.get().copied().unwrap_or_default()
}

/// Whether DLSS serves the title's upscaling.
pub fn active() -> bool {
    ready().dlss
}

/// Whether frame generation runs.
pub fn framegen() -> bool {
    ready().framegen
}

/// Swap chain buffers wanted: 3 with frame generation.
pub(crate) fn buffers(ours: u32) -> u32 {
    if framegen() { ours.max(3) } else { ours }
}

fn token(sl: &Sl, frame: u64) -> Option<Token> {
    let index = frame as u32;
    let mut token: Token = std::ptr::null();
    // SAFETY: an out pointer and an index; called under `LOCK`.
    let code = unsafe { (sl.new_token)(&mut token, &index) };
    (code == 0 && !token.is_null()).then_some(token)
}

fn marker(frame: u64, which: u32) {
    let (Some(sl), Some(set)) = (sl(), FEATURES.get().and_then(|f| f.marker)) else {
        return;
    };
    let _lock = held();
    if let Some(token) = token(sl, frame) {
        // SAFETY: a token of this frame.
        unsafe { set(which, token) };
    }
}

// ----------------------------------------------------------------------------
// The title's frame: latency markers and Reflex's sleep. Frame N is the
// title's Nth present.

/// The last frame whose submissions began.
static SUBMITTING: AtomicU64 = AtomicU64::new(0);

/// The title submits work of `frame` (the frame it will present next).
pub(crate) fn title_submits(frame: u64) {
    if !active() {
        return;
    }
    if SUBMITTING.swap(frame, Ordering::Relaxed) != frame {
        marker(frame, SIMULATION_END);
        marker(frame, RENDER_SUBMIT_START);
    }
}

/// The title presents `frame`.
pub(crate) fn title_present_begins(frame: u64) {
    if active() {
        marker(frame, RENDER_SUBMIT_END);
    }
}

/// The title's present of `frame` returns: the next frame begins. With
/// Reflex on, the title's thread sleeps here as long as Reflex says.
pub(crate) fn title_present_ends(frame: u64) {
    if !active() {
        return;
    }
    let next = frame + 1;
    if let (Some(sl), Some(sleep)) = (sl(), FEATURES.get().and_then(|f| f.reflex_sleep)) {
        let token = {
            let _lock = held();
            token(sl, next)
        };
        if let Some(token) = token {
            // SAFETY: a token of the next frame (its index is read at the call).
            unsafe { sleep(token) };
        }
    }
    marker(next, SIMULATION_START);
}

// ----------------------------------------------------------------------------
// Upscaling.

static VIEWPORTS: AtomicU64 = AtomicU64::new(1);

/// A new viewport id (one per upscaler context).
pub fn new_viewport() -> u32 {
    VIEWPORTS.fetch_add(1, Ordering::Relaxed) as u32
}

/// The viewport whose depth and motion vectors frame generation takes (the
/// last one upscaled).
static FG_VIEWPORT: AtomicU64 = AtomicU64::new(0);

/// Frees what DLSS holds for `viewport`.
pub fn free_viewport(viewport: u32) {
    let Some(sl) = sl() else { return };
    let vp = Viewport::new(viewport);
    let _lock = held();
    // SAFETY: a viewport of ours.
    unsafe { (sl.free)(DLSS, &vp) };
}

fn optimal(mode: Mode, output: [u32; 2]) -> Option<DlssOptimalSettings> {
    let f = FEATURES.get()?.dlss_optimal?;
    let options = dlss_options(mode, output, true, 1.0, false);
    let mut settings = DlssOptimalSettings {
        base: Base::new(DLSS_OPTIMAL_SETTINGS, 1),
        optimal_render_width: 0,
        optimal_render_height: 0,
        optimal_sharpness: 0.0,
        render_width_min: 0,
        render_height_min: 0,
        render_width_max: 0,
        render_height_max: 0,
    };
    let _lock = held();
    // SAFETY: filled-in options and an out structure.
    let code = unsafe { f(&options, &mut settings) };
    (code == 0 && settings.optimal_render_width != 0).then_some(settings)
}

/// The render size DLSS wants for `mode` at `output`: NVIDIA's own if
/// Streamline answers, else the documented ratio.
pub fn render_size(mode: Mode, output: [u32; 2]) -> [u32; 2] {
    optimal(mode, output)
        .map(|s| [s.optimal_render_width, s.optimal_render_height])
        .unwrap_or_else(|| ratio_size(mode, output))
}

fn ratio_size(mode: Mode, output: [u32; 2]) -> [u32; 2] {
    output.map(|v| ((v as f32 / mode.ratio()) as u32).max(1))
}

/// The mode to run: `asked`, or the first finer one whose render size
/// covers `render` (DLSS's context is made for the mode's size; a larger
/// input does not fit it).
fn fitting(asked: Mode, render: [u32; 2], output: [u32; 2], size: impl Fn(Mode, [u32; 2]) -> [u32; 2]) -> Mode {
    let mut mode = asked;
    loop {
        let s = size(mode, output);
        if s[0] >= render[0] && s[1] >= render[1] {
            return mode;
        }
        match mode.finer() {
            Some(m) => mode = m,
            None => return mode,
        }
    }
}

fn dlss_options(mode: Mode, output: [u32; 2], hdr: bool, pre_exposure: f32, auto_exposure: bool) -> DlssOptions {
    DlssOptions {
        base: Base::new(DLSS_OPTIONS, 3),
        mode: mode as u32,
        output_width: output[0],
        output_height: output[1],
        sharpness: 0.0,
        pre_exposure: if pre_exposure > 0.0 { pre_exposure } else { 1.0 },
        exposure_scale: 1.0,
        color_buffers_hdr: if hdr { TRUE } else { FALSE },
        indicator_invert_axis_x: FALSE,
        indicator_invert_axis_y: FALSE,
        presets: [0; 6],
        use_auto_exposure: if auto_exposure { TRUE } else { FALSE },
        alpha_upscaling_enabled: FALSE,
    }
}

/// A texture for an upscaling: the host copy and the host state it is in.
pub struct Input<'a> {
    pub texture: &'a ID3D12Resource,
    pub state: u32,
    pub extent: Extent,
}

/// One upscaling, from the title's FidelityFX description.
pub struct Upscale<'a> {
    /// The title frame it belongs to (the present it comes before).
    pub frame: u64,
    pub viewport: u32,
    pub color: Input<'a>,
    pub depth: Input<'a>,
    pub motion: Input<'a>,
    pub output: Input<'a>,
    pub exposure: Option<Input<'a>>,
    pub reactive: Option<Input<'a>>,
    /// Pixels.
    pub jitter: [f32; 2],
    /// FidelityFX's: pixel motion = stored motion * scale.
    pub motion_scale: [f32; 2],
    pub render: [u32; 2],
    pub output_size: [u32; 2],
    pub hdr: bool,
    pub depth_inverted: bool,
    pub auto_exposure: bool,
    pub motion_jittered: bool,
    pub pre_exposure: f32,
    pub reset: bool,
    pub near: f32,
    pub far: f32,
    pub fov_vertical: f32,
}

/// A perspective projection (row major, row vectors as Streamline's
/// matrices) and its inverse, for the camera Streamline is told about.
fn projection(near: f32, far: f32, fov: f32, aspect: f32, inverted: bool) -> (Float4x4, Float4x4) {
    let fov = if fov > 0.0 && fov < 3.1 { fov } else { 1.0 };
    let aspect = if aspect > 0.0 { aspect } else { 16.0 / 9.0 };
    let (near, far) = if near > 0.0 && far > near { (near, far) } else { (0.1, 1000.0) };
    let (n, f) = if inverted { (far, near) } else { (near, far) };
    let y = 1.0 / (fov / 2.0).tan();
    let x = y / aspect;
    // z_clip = z*a + b, w = z (left handed, depth 0..1 from n to f).
    let a = f / (f - n);
    let b = -n * f / (f - n);
    let m = Float4x4([[x, 0.0, 0.0, 0.0], [0.0, y, 0.0, 0.0], [0.0, 0.0, a, 1.0], [0.0, 0.0, b, 0.0]]);
    // Inverse of the above.
    let inv = Float4x4([
        [1.0 / x, 0.0, 0.0, 0.0],
        [0.0, 1.0 / y, 0.0, 0.0],
        [0.0, 0.0, 0.0, 1.0 / b],
        [0.0, 0.0, 1.0, -a / b],
    ]);
    (m, inv)
}

fn constants(u: &Upscale) -> Constants {
    let render = u.render.map(|v| v.max(1) as f32);
    let (to_clip, from_clip) =
        projection(u.near, u.far, u.fov_vertical, render[0] / render[1], u.depth_inverted);
    let signs = jitter_signs();
    let flag = |b: bool| if b { TRUE } else { FALSE };
    Constants {
        base: Base::new(CONSTANTS, 2),
        camera_view_to_clip: to_clip,
        clip_to_camera_view: from_clip,
        clip_to_lens_clip: IDENTITY,
        // FidelityFX gives no camera motion; the motion vectors hold it.
        clip_to_prev_clip: IDENTITY,
        prev_clip_to_clip: IDENTITY,
        jitter_offset: [u.jitter[0] * signs[0], u.jitter[1] * signs[1]],
        mvec_scale: [u.motion_scale[0] / render[0], u.motion_scale[1] / render[1]],
        camera_pinhole_offset: [0.0, 0.0],
        camera_pos: [0.0, 0.0, 0.0],
        camera_up: [0.0, 1.0, 0.0],
        camera_right: [1.0, 0.0, 0.0],
        camera_fwd: [0.0, 0.0, 1.0],
        camera_near: u.near,
        camera_far: u.far,
        camera_fov: u.fov_vertical,
        camera_aspect_ratio: render[0] / render[1],
        motion_vectors_invalid_value: INVALID_FLOAT,
        depth_inverted: flag(u.depth_inverted),
        camera_motion_included: TRUE,
        motion_vectors_3d: FALSE,
        reset: flag(u.reset),
        orthographic_projection: FALSE,
        motion_vectors_dilated: FALSE,
        motion_vectors_jittered: flag(u.motion_jittered),
        min_relative_linear_depth_object_separation: 40.0,
    }
}

fn tag(resource: *mut Resource, kind: u32, extent: Extent) -> ResourceTag {
    ResourceTag {
        base: Base::new(RESOURCE_TAG, 1),
        resource,
        kind,
        lifecycle: ONLY_VALID_NOW,
        extent,
    }
}

/// The last frame upscaled, for frame generation's on/off.
static UPSCALED: AtomicU64 = AtomicU64::new(0);

/// Records DLSS for `u` into `list`; Streamline's result code (0: done).
/// The textures are in the states given and are left in them. What the
/// list had bound is not restored here (`crate::external::record`).
pub fn evaluate(list: &ID3D12GraphicsCommandList, u: &Upscale) -> i32 {
    const NOT_READY: i32 = 21; // eErrorNotInitialized
    let (Some(sl), Some(features)) = (sl(), FEATURES.get()) else {
        return NOT_READY;
    };
    let Some(mode) = mode() else { return NOT_READY };
    let set_options = match features.dlss_options {
        Some(f) if active() => f,
        _ => return NOT_READY,
    };
    let run = fitting(mode, u.render, u.output_size, render_size);
    if run != mode {
        once!(info, asked = ?mode, running = ?run, render = ?u.render, output = ?u.output_size,
            "DLSS: the title's render size does not fit the mode asked for; a finer mode runs");
    }
    let consts = constants(u);
    let options = dlss_options(run, u.output_size, u.hdr, u.pre_exposure, u.auto_exposure || u.exposure.is_none());
    let vp = Viewport::new(u.viewport);
    let mut resources = vec![
        (Resource::texture(u.color.texture, u.color.state), SCALING_INPUT, u.color.extent),
        (Resource::texture(u.output.texture, u.output.state), SCALING_OUTPUT, u.output.extent),
        (Resource::texture(u.depth.texture, u.depth.state), DEPTH, u.depth.extent),
        (Resource::texture(u.motion.texture, u.motion.state), MOTION_VECTORS, u.motion.extent),
    ];
    if let Some(e) = &u.exposure
        && !u.auto_exposure
    {
        resources.push((Resource::texture(e.texture, e.state), EXPOSURE, Extent::of(1, 1)));
    }
    if let Some(r) = &u.reactive {
        resources.push((Resource::texture(r.texture, r.state), BIAS_CURRENT_COLOR, r.extent));
    }
    let tags: Vec<ResourceTag> = resources.iter_mut().map(|(r, kind, extent)| tag(r, *kind, *extent)).collect();
    let inputs: [*const Base; 1] = [(&raw const vp).cast()];
    let raw_list = list.as_raw();
    let _lock = held();
    let Some(token) = token(sl, u.frame) else { return NOT_READY };
    // SAFETY: filled-in structures that live through the calls; an open
    // host list; textures in the states named.
    let code = unsafe {
        let code = (sl.set_constants)(&consts, token, &vp);
        if code != 0 {
            code
        } else {
            let code = set_options(&vp, &options);
            if code != 0 {
                code
            } else {
                let code = (sl.set_tags)(token, &vp, tags.as_ptr(), tags.len() as u32, raw_list);
                if code != 0 { code } else { (sl.evaluate)(DLSS, token, inputs.as_ptr(), 1, raw_list) }
            }
        }
    };
    if code == 0 {
        UPSCALED.store(u.frame, Ordering::Relaxed);
        FG_VIEWPORT.store(u64::from(u.viewport), Ordering::Relaxed);
        once!(info, frame = u.frame, render = ?u.render, output = ?u.output_size, mode = ?run,
            jitter = ?consts.jitter_offset, mvec_scale = ?consts.mvec_scale, hdr = u.hdr,
            depth_inverted = u.depth_inverted, "DLSS: first upscaling recorded");
    } else {
        once!(warn, code = result_name(code), "DLSS: Streamline refused the upscaling (logged once)");
    }
    code
}

// ----------------------------------------------------------------------------
// Frame generation, at our present.

/// Frames in a row that had an upscaling, for frame generation's on/off.
static STREAK: AtomicU64 = AtomicU64::new(0);
/// Whether frame generation was last told to run.
static FG_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Frames with an upscaling needed in a row before frame generation runs.
const STREAK_TO_START: u64 = 3;

/// Whether frame generation should run for `frame`: the title upscaled it
/// (a 3D frame, not a menu, video or loading screen) and the frames before.
fn fg_decision(upscaled: bool, streak: u64) -> (bool, u64) {
    let streak = if upscaled { streak + 1 } else { 0 };
    (streak >= STREAK_TO_START, streak)
}

/// Our present of the title's `frame`, before its copy list is closed:
/// frame generation's HUD-less colour (the scene plane) and UI (the
/// interface plane over it) are tagged on `list`, and it is turned on or off.
/// `back` is the swap chain's size and `format` its format.
pub(crate) fn before_present(
    list: &ID3D12GraphicsCommandList,
    frame: u64,
    scene: Option<(&ID3D12Resource, u32)>,
    ui: Option<(&ID3D12Resource, u32)>,
    back: [u32; 2],
    format: i32,
) {
    if !active() {
        return;
    }
    if framegen()
        && let (Some(sl), Some(set)) = (sl(), FEATURES.get().and_then(|f| f.dlssg_options))
    {
        let upscaled = UPSCALED.load(Ordering::Relaxed) == frame;
        let (run, streak) = fg_decision(upscaled, STREAK.load(Ordering::Relaxed));
        STREAK.store(streak, Ordering::Relaxed);
        // DLSS-G takes no FP16 back buffer (R16G16B16A16_FLOAT = 10).
        let run = run && format != 10;
        if format == 10 {
            once!(warn, "frame generation: the swap chain is FP16, which DLSS-G does not take; it stays off");
        }
        let vp = Viewport::new(FG_VIEWPORT.load(Ordering::Relaxed) as u32);
        let size = |t: &ID3D12Resource| {
            // SAFETY: a live texture.
            let d = unsafe { t.GetDesc() };
            [d.Width as u32, d.Height]
        };
        let _lock = held();
        if run && let Some(token) = token(sl, frame) {
            let mut resources = Vec::new();
            if let Some((t, state)) = scene
                && size(t) == back
            {
                resources.push((Resource::texture(t, state), HUDLESS));
            }
            if let Some((t, state)) = ui {
                if size(t) == back {
                    resources.push((Resource::texture(t, state), UI_COLOR_AND_ALPHA));
                } else {
                    once!(info, ui = ?size(t), ?back, "frame generation: the interface plane is not the swap chain's size; not tagged");
                }
            }
            let tags: Vec<ResourceTag> =
                resources.iter_mut().map(|(r, kind)| tag(r, *kind, Extent::of(back[0], back[1]))).collect();
            if !tags.is_empty() {
                // SAFETY: filled-in tags of live textures in the states named; an open list.
                let code = unsafe { (sl.set_tags)(token, &vp, tags.as_ptr(), tags.len() as u32, list.as_raw()) };
                if code != 0 {
                    once!(warn, code = result_name(code), "frame generation: tagging the planes failed");
                }
            }
        }
        if FG_ON.swap(run, Ordering::Relaxed) != run {
            let options = DlssgOptions {
                base: Base::new(DLSSG_OPTIONS, 5),
                mode: u32::from(run),
                num_frames_to_generate: 1,
                flags: 0,
                dynamic_res_width: 0,
                dynamic_res_height: 0,
                num_back_buffers: 0,
                mvec_depth_width: 0,
                mvec_depth_height: 0,
                color_width: 0,
                color_height: 0,
                color_buffer_format: 0,
                mvec_buffer_format: 0,
                depth_buffer_format: 0,
                hud_less_buffer_format: 0,
                ui_buffer_format: 0,
                on_error_callback: 0,
                b_reserved15: INVALID,
                queue_parallelism_mode: 0,
                enable_user_interface_recomposition: FALSE,
                dynamic_target_frame_rate: 0.0,
            };
            // SAFETY: filled-in options.
            let code = unsafe { set(&vp, &options) };
            tracing::info!(frame, on = run, code = result_name(code), "frame generation switched");
        }
    }
    marker(frame, PRESENT_START);
}

/// Frame generation must not run across a swap chain resize.
pub(crate) fn before_resize() {
    if !framegen() || !FG_ON.swap(false, Ordering::Relaxed) {
        return;
    }
    let (Some(_), Some(set)) = (sl(), FEATURES.get().and_then(|f| f.dlssg_options)) else {
        return;
    };
    let vp = Viewport::new(FG_VIEWPORT.load(Ordering::Relaxed) as u32);
    // SAFETY: plain data, zero is valid for every field (mode off).
    let mut options: DlssgOptions = unsafe { std::mem::zeroed() };
    options.base = Base::new(DLSSG_OPTIONS, 5);
    options.num_frames_to_generate = 1;
    options.b_reserved15 = INVALID;
    let _lock = held();
    // SAFETY: filled-in options (mode off).
    unsafe { set(&vp, &options) };
    STREAK.store(0, Ordering::Relaxed);
}

/// Our present of `frame` returned.
pub(crate) fn after_present(frame: u64) {
    if !active() {
        return;
    }
    marker(frame, PRESENT_END);
    if framegen() && frame.is_power_of_two() && frame >= 256 {
        state_line(frame);
    }
}

/// Frame generation's state, in the log.
fn state_line(frame: u64) {
    let (Some(_), Some(get)) = (sl(), FEATURES.get().and_then(|f| f.dlssg_state)) else {
        return;
    };
    let vp = Viewport::new(FG_VIEWPORT.load(Ordering::Relaxed) as u32);
    // SAFETY: plain data, zero is valid for every field.
    let mut state: DlssgState = unsafe { std::mem::zeroed() };
    state.base = Base::new(DLSSG_STATE, 4);
    let _lock = held();
    // SAFETY: an out structure.
    let code = unsafe { get(&vp, &mut state, std::ptr::null()) };
    tracing::info!(
        frame,
        code = result_name(code),
        status = format_args!("{:#x}", state.status),
        presented = state.num_frames_actually_presented,
        max_generated = state.num_frames_to_generate_max,
        vram_mb = state.estimated_vram_usage_in_bytes >> 20,
        "frame generation state"
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::offset_of;

    /// The layouts of Streamline 2.14.16's headers.
    #[test]
    fn structures_are_laid_out_as_the_headers() {
        assert_eq!(size_of::<Base>(), 32);
        assert_eq!(size_of::<Preferences>(), 144);
        assert_eq!(offset_of!(Preferences, log_level), 36);
        assert_eq!(offset_of!(Preferences, flags), 88);
        assert_eq!(offset_of!(Preferences, render_api), 136);
        assert_eq!(size_of::<Resource>(), 112);
        assert_eq!(offset_of!(Resource, native), 40);
        assert_eq!(offset_of!(Resource, state), 64);
        assert_eq!(offset_of!(Resource, gpu_virtual_address), 88);
        assert_eq!(size_of::<ResourceTag>(), 64);
        assert_eq!(offset_of!(ResourceTag, extent), 48);
        assert_eq!(size_of::<Viewport>(), 40);
        assert_eq!(size_of::<AdapterInfo>(), 56);
        assert_eq!(size_of::<Constants>(), 456);
        assert_eq!(offset_of!(Constants, jitter_offset), 352);
        assert_eq!(offset_of!(Constants, camera_near), 424);
        assert_eq!(offset_of!(Constants, depth_inverted), 444);
        assert_eq!(offset_of!(Constants, motion_vectors_jittered), 450);
        assert_eq!(offset_of!(Constants, min_relative_linear_depth_object_separation), 452);
        assert_eq!(size_of::<DlssOptions>(), 88);
        assert_eq!(offset_of!(DlssOptions, color_buffers_hdr), 56);
        assert_eq!(offset_of!(DlssOptions, presets), 60);
        assert_eq!(offset_of!(DlssOptions, use_auto_exposure), 84);
        assert_eq!(size_of::<DlssOptimalSettings>(), 64);
        assert_eq!(size_of::<DlssgOptions>(), 120);
        assert_eq!(offset_of!(DlssgOptions, on_error_callback), 96);
        assert_eq!(offset_of!(DlssgOptions, queue_parallelism_mode), 108);
        assert_eq!(offset_of!(DlssgOptions, dynamic_target_frame_rate), 116);
        assert_eq!(size_of::<DlssgState>(), 88);
        assert_eq!(offset_of!(DlssgState, inputs_processing_completion_fence), 64);
        assert_eq!(size_of::<ReflexOptions>(), 48);
        assert_eq!(offset_of!(ReflexOptions, virtual_key), 42);
        assert_eq!(SDK_VERSION, 0x0002_000e_0010_fedc);
    }

    #[test]
    fn modes_parse() {
        assert_eq!(Mode::parse("Quality"), Some(Ok(Mode::Quality)));
        assert_eq!(Mode::parse("dlaa"), Some(Ok(Mode::Dlaa)));
        assert_eq!(Mode::parse("performance"), Some(Ok(Mode::Performance)));
        assert_eq!(Mode::parse("balanced"), Some(Ok(Mode::Balanced)));
        assert_eq!(Mode::parse("ultraperformance"), Some(Ok(Mode::UltraPerformance)));
        assert_eq!(Mode::parse("0"), None);
        assert_eq!(Mode::parse(""), None);
        assert!(matches!(Mode::parse("fast"), Some(Err(_))));
        assert_eq!(parse_jitter("flipy"), [1.0, -1.0]);
        assert_eq!(parse_jitter(""), [1.0, 1.0]);
    }

    /// A 1280x720 input to 1920x1080 fits quality; performance asked for
    /// runs as the first finer mode that covers it.
    #[test]
    fn a_mode_that_covers_the_input_runs() {
        let out = [1920, 1080];
        assert_eq!(ratio_size(Mode::Quality, out), [1280, 720]);
        assert_eq!(fitting(Mode::Quality, [1280, 720], out, ratio_size), Mode::Quality);
        assert_eq!(fitting(Mode::Performance, [1280, 720], out, ratio_size), Mode::Quality);
        assert_eq!(fitting(Mode::Dlaa, [1280, 720], out, ratio_size), Mode::Dlaa);
        assert_eq!(fitting(Mode::Performance, [960, 540], out, ratio_size), Mode::Performance);
        assert_eq!(fitting(Mode::Quality, [1920, 1080], out, ratio_size), Mode::Dlaa);
    }

    #[test]
    fn frame_generation_waits_for_three_3d_frames() {
        assert_eq!(fg_decision(true, 0), (false, 1));
        assert_eq!(fg_decision(true, 1), (false, 2));
        assert_eq!(fg_decision(true, 2), (true, 3));
        assert_eq!(fg_decision(false, 9), (false, 0));
    }

    /// The projection and its inverse undo each other.
    #[test]
    fn projection_inverts() {
        for inverted in [false, true] {
            let (m, inv) = projection(0.1, 5000.0, 0.9, 16.0 / 9.0, inverted);
            for r in 0..4 {
                for c in 0..4 {
                    let v: f32 = (0..4).map(|k| m.0[r][k] * inv.0[k][c]).sum();
                    let want = if r == c { 1.0 } else { 0.0 };
                    assert!((v - want).abs() < 1e-3, "{inverted} {r} {c} {v}");
                }
            }
        }
    }

    /// The motion-vector scale is FidelityFX's over the render size
    /// (Streamline's [-1,1] of the render size; it multiplies by the size again for DLSS).
    #[test]
    fn constants_take_the_titles_values() {
        // SAFETY: never dereferenced by `constants`, never released.
        let t: std::mem::ManuallyDrop<ID3D12Resource> =
            std::mem::ManuallyDrop::new(unsafe { std::mem::transmute(std::ptr::NonNull::<c_void>::dangling()) });
        let input = || Input { texture: &t, state: 0, extent: Extent::of(1280, 720) };
        let u = Upscale {
            frame: 7,
            viewport: 1,
            color: input(),
            depth: input(),
            motion: input(),
            output: input(),
            exposure: None,
            reactive: None,
            jitter: [0.25, -0.125],
            motion_scale: [1280.0, 720.0],
            render: [1280, 720],
            output_size: [1920, 1080],
            hdr: true,
            depth_inverted: true,
            auto_exposure: true,
            motion_jittered: false,
            pre_exposure: 1.0,
            reset: false,
            near: 0.1,
            far: 10000.0,
            fov_vertical: 0.8,
        };
        let c = constants(&u);
        assert_eq!(c.mvec_scale, [1.0, 1.0]);
        assert_eq!(c.jitter_offset, [0.25, -0.125]);
        assert_eq!(c.depth_inverted, TRUE);
        assert_eq!(c.camera_motion_included, TRUE);
        assert_eq!(c.reset, FALSE);
    }
}
