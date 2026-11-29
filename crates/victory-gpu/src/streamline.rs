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
    // `VICTORY_STREAMLINE_LOG=2`: its information lines too, at info.
    static VERBOSE: OnceLock<bool> = OnceLock::new();
    let verbose = *VERBOSE.get_or_init(|| std::env::var("VICTORY_STREAMLINE_LOG").as_deref() == Ok("2"));
    match kind {
        2 => tracing::warn!(target: "streamline", "{text}"),
        1 => tracing::info!(target: "streamline", "warning: {text}"),
        _ if verbose => tracing::info!(target: "streamline", "{text}"),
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
        // `VICTORY_REFLEX_MODE=0|1|2`: off (the default), low latency, low
        // latency with boost. Off: with low latency on, Reflex held the
        // title to ~14 rendered frames a second whatever the work (sleep
        // 69-70 ms a frame, the title's present every 71.4 ms; with the sleep
        // not called, the same wait moved into our Present). Our frame is
        // made by the title's thread, the line of submissions and the card
        // in a pipeline, with the title's own 30 Hz clock; Reflex's model of
        // one thread submitting does not fit it. Off, frame generation still
        // shows 2 frames a rendered one and the frame costs what it does
        // without it (fgor0, RT off: 33.2 ms/f against 32.6-33.5 without
        // frame generation; 71.7 with low latency on). Markers and the sleep
        // call stay (Streamline wants them whatever the mode).
        let mode = std::env::var("VICTORY_REFLEX_MODE").ok().and_then(|v| v.trim().parse::<u32>().ok()).filter(|m| *m <= 2).unwrap_or(0);
        let options = ReflexOptions {
            base: Base::new(REFLEX_OPTIONS, 1),
            mode,
            frame_limit_us: 0,
            use_markers_to_optimize: false,
            virtual_key: 0,
            id_thread: 0,
        };
        let _lock = held();
        // SAFETY: filled-in options.
        let code = unsafe { set(&options) };
        tracing::info!(code = result_name(code), mode, "Streamline: Reflex options set (mode 0 off = the default, 1 low latency, 2 boost; VICTORY_REFLEX_MODE)");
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
    // The proxy lives as long as the process: Streamline's queue proxy keeps
    // a plain pointer to it (D3D12CommandQueue::m_device, no reference), and
    // the swap chain made with that queue reads it. Dropped after the queue
    // was made, it was freed: the first real run read freed memory inside
    // CreateSwapChainForHwnd (sl.interposer, 27 Nov, both with and without
    // frame generation).
    let proxy = upgraded(device)?;
    // `VICTORY_SL_DROP_PROXY=1` (for `victory dlss-check` only): the old
    // behaviour, to show the crash it caused.
    if std::env::var_os("VICTORY_SL_DROP_PROXY").is_some_and(|v| v == "1") {
        tracing::warn!("VICTORY_SL_DROP_PROXY=1: the proxy device is let go after the queue (the 27 Nov crash)");
        return Some(proxy);
    }
    Some(PROXY_DEVICE.get_or_init(|| ProxyHeld(proxy.clone())).0.clone())
}

/// Streamline's proxies, held for the process (see [`device_made`]).
struct ProxyHeld<T>(T);
// SAFETY: D3D12 and DXGI objects are free-threaded.
unsafe impl<T> Send for ProxyHeld<T> {}
// SAFETY: as above.
unsafe impl<T> Sync for ProxyHeld<T> {}
static PROXY_DEVICE: OnceLock<ProxyHeld<ID3D12Device>> = OnceLock::new();
static PROXY_FACTORY: OnceLock<ProxyHeld<IDXGIFactory2>> = OnceLock::new();

/// The proxy of `factory` our swap chain must be made with, if Streamline
/// is on: its Present, GetBuffer, ResizeBuffers and the like are
/// Streamline's then.
pub(crate) fn proxy_factory(factory: &IDXGIFactory2) -> Option<IDXGIFactory2> {
    if !active() {
        return None;
    }
    if let Some(held) = PROXY_FACTORY.get() {
        return Some(held.0.clone());
    }
    let proxy = upgraded(factory)?;
    Some(PROXY_FACTORY.get_or_init(|| ProxyHeld(proxy)).0.clone())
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
/// `VICTORY_FG_BUFFERS=<n>` (a test, 2..8): that many instead.
pub(crate) fn buffers(ours: u32) -> u32 {
    if !framegen() {
        return ours;
    }
    static ASKED: OnceLock<Option<u32>> = OnceLock::new();
    let asked = *ASKED.get_or_init(|| std::env::var("VICTORY_FG_BUFFERS").ok().and_then(|v| v.trim().parse::<u32>().ok()).filter(|n| (2..=8).contains(n)));
    asked.unwrap_or(ours.max(3))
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

/// Where the frame's latency markers are set and whether Reflex sleeps
/// (`VICTORY_FG_PACE`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Pace {
    /// `title` (the default): simulation and render-submit markers on the
    /// title's thread, Reflex's sleep when the title's present returns, the
    /// present markers at our present (1-2 frames later, on the line thread).
    Title,
    /// `present`: every marker of a frame at our present, on the presenting
    /// thread (simulation start at the previous present's end, simulation end,
    /// render submit start and end, present start, present end), and no Reflex
    /// sleep, as trustno1-coder/VIctory-NVIDIA 829188e9 and ICONIC-GDK-NVIDIA do.
    /// Our submissions reach the card from the line thread after the title's
    /// present, so a sleep of the title's thread drained no queue: it put the
    /// title behind the card (prt41: 76 ms/f with frame generation, 50 without).
    Present,
}

fn parse_pace(value: Option<&str>) -> Pace {
    match value.map(str::trim) {
        Some("present") => Pace::Present,
        _ => Pace::Title,
    }
}

fn pace() -> Pace {
    static PACE: OnceLock<Pace> = OnceLock::new();
    *PACE.get_or_init(|| {
        let raw = std::env::var("VICTORY_FG_PACE").ok();
        let pace = parse_pace(raw.as_deref());
        tracing::info!(?pace, asked = raw.as_deref().unwrap_or(""), "Streamline: where latency markers are set (VICTORY_FG_PACE=title|present)");
        pace
    })
}

/// The last frame whose submissions began.
static SUBMITTING: AtomicU64 = AtomicU64::new(0);

/// The title submits work of `frame` (the frame it will present next).
pub(crate) fn title_submits(frame: u64) {
    if !active() || pace() == Pace::Present {
        return;
    }
    if SUBMITTING.swap(frame, Ordering::Relaxed) != frame {
        marker(frame, SIMULATION_END);
        marker(frame, RENDER_SUBMIT_START);
    }
}

/// The title presents `frame`.
pub(crate) fn title_present_begins(frame: u64) {
    if !active() {
        return;
    }
    pacing::title_presents(frame);
    if pace() == Pace::Title {
        marker(frame, RENDER_SUBMIT_END);
    }
}

/// The title's present of `frame` returns: the next frame begins. With
/// Reflex on, the title's thread sleeps here as long as Reflex says.
pub(crate) fn title_present_ends(frame: u64) {
    if !active() || pace() == Pace::Present {
        return;
    }
    let next = frame + 1;
    // `VICTORY_REFLEX_SLEEP=0`: the markers only (to measure what the sleep costs).
    static SLEEPS: OnceLock<bool> = OnceLock::new();
    let sleeps = *SLEEPS.get_or_init(|| std::env::var_os("VICTORY_REFLEX_SLEEP").is_none_or(|v| v != "0"));
    if sleeps && let (Some(sl), Some(sleep)) = (sl(), FEATURES.get().and_then(|f| f.reflex_sleep)) {
        let token = {
            let _lock = held();
            token(sl, next)
        };
        if let Some(token) = token {
            let began = std::time::Instant::now();
            // SAFETY: a token of the next frame (its index is read at the call).
            unsafe { sleep(token) };
            let slept = began.elapsed().as_micros() as u64;
            SLEPT_US.fetch_add(slept, Ordering::Relaxed);
            pacing::slept(slept);
        }
    }
    marker(next, SIMULATION_START);
}

/// Frame pacing as frame generation sees it, per window of the frames-shown
/// line: the title's present interval, our present interval (and how many
/// were over Streamline's 100 ms "reseting frame timer"), how late our
/// present of a frame comes after the title's, frames between them, and
/// Reflex's sleep. `VICTORY_FG_TRACE=1`: one line per present while frame
/// generation is on.
mod pacing {
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

    const SLOTS: usize = 16;
    static TITLE_AT: [AtomicU64; SLOTS] = [const { AtomicU64::new(0) }; SLOTS];
    static TITLE_FRAME: [AtomicU64; SLOTS] = [const { AtomicU64::new(0) }; SLOTS];
    static TITLE_LAST: AtomicU64 = AtomicU64::new(0);
    static TITLE_LAST_AT: AtomicU64 = AtomicU64::new(0);
    static HOST_LAST_AT: AtomicU64 = AtomicU64::new(0);

    // Window sums and maxima (microseconds), reset by `line`.
    static TITLE_GAP: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3]; // sum, max, count
    static HOST_GAP: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4]; // sum, max, count, over 100 ms
    static LAG: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3]; // sum, max, count
    static AHEAD: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2]; // sum, max (frames)
    static SLEEP_MAX: AtomicU64 = AtomicU64::new(0);

    fn now_us() -> u64 {
        static EPOCH: OnceLock<std::time::Instant> = OnceLock::new();
        EPOCH.get_or_init(std::time::Instant::now).elapsed().as_micros() as u64 + 1
    }

    fn add(v: &[AtomicU64], x: u64) {
        v[0].fetch_add(x, Relaxed);
        v[1].fetch_max(x, Relaxed);
        if let Some(n) = v.get(2) {
            n.fetch_add(1, Relaxed);
        }
    }

    fn trace() -> bool {
        static ON: OnceLock<bool> = OnceLock::new();
        *ON.get_or_init(|| std::env::var_os("VICTORY_FG_TRACE").is_some_and(|v| v == "1"))
    }

    /// The title's present of `frame` begins.
    pub(super) fn title_presents(frame: u64) {
        let now = now_us();
        let slot = frame as usize % SLOTS;
        TITLE_AT[slot].store(now, Relaxed);
        TITLE_FRAME[slot].store(frame, Relaxed);
        TITLE_LAST.store(frame, Relaxed);
        let last = TITLE_LAST_AT.swap(now, Relaxed);
        if last != 0 {
            add(&TITLE_GAP, now - last);
        }
    }

    /// Reflex slept `us` on the title's thread.
    pub(super) fn slept(us: u64) {
        SLEEP_MAX.fetch_max(us, Relaxed);
    }

    /// Our present of `frame` begins (its copy list is being closed).
    pub(super) fn host_presents(frame: u64) {
        let now = now_us();
        let last = HOST_LAST_AT.swap(now, Relaxed);
        let gap = if last != 0 { now - last } else { 0 };
        if last != 0 {
            add(&HOST_GAP, gap);
            if gap > 100_000 {
                HOST_GAP[3].fetch_add(1, Relaxed);
            }
        }
        let slot = frame as usize % SLOTS;
        let lag = if TITLE_FRAME[slot].load(Relaxed) == frame {
            let lag = now.saturating_sub(TITLE_AT[slot].load(Relaxed));
            add(&LAG, lag);
            lag
        } else {
            0
        };
        let ahead = TITLE_LAST.load(Relaxed).saturating_sub(frame);
        AHEAD[0].fetch_add(ahead, Relaxed);
        AHEAD[1].fetch_max(ahead, Relaxed);
        if trace() && super::FG_TOLD.load(Relaxed) != 0 {
            tracing::info!(
                frame,
                gap_ms = format_args!("{:.1}", gap as f64 / 1000.0),
                lag_ms = format_args!("{:.1}", lag as f64 / 1000.0),
                ahead,
                "fg trace: our present"
            );
        }
    }

    /// The window's line (after the frames-shown line), then a new window.
    pub(super) fn line(frame: u64) {
        let take = |a: &AtomicU64| a.swap(0, Relaxed);
        let mean = |sum: u64, n: u64| if n == 0 { 0.0 } else { sum as f64 / n as f64 / 1000.0 };
        let ms = |us: u64| us as f64 / 1000.0;
        let (tg_sum, tg_max, tg_n) = (take(&TITLE_GAP[0]), take(&TITLE_GAP[1]), take(&TITLE_GAP[2]));
        let (hg_sum, hg_max, hg_n, hg_over) = (take(&HOST_GAP[0]), take(&HOST_GAP[1]), take(&HOST_GAP[2]), take(&HOST_GAP[3]));
        let (lag_sum, lag_max, lag_n) = (take(&LAG[0]), take(&LAG[1]), take(&LAG[2]));
        let (ahead_sum, ahead_max) = (take(&AHEAD[0]), take(&AHEAD[1]));
        tracing::info!(
            frame,
            pace = ?super::pace(),
            title_gap_ms = format_args!("{:.1}", mean(tg_sum, tg_n)),
            title_gap_max_ms = format_args!("{:.1}", ms(tg_max)),
            present_gap_ms = format_args!("{:.1}", mean(hg_sum, hg_n)),
            present_gap_max_ms = format_args!("{:.1}", ms(hg_max)),
            gaps_over_100ms = hg_over,
            lag_ms = format_args!("{:.1}", mean(lag_sum, lag_n)),
            lag_max_ms = format_args!("{:.1}", ms(lag_max)),
            ahead = format_args!("{:.2}", if hg_n == 0 { 0.0 } else { ahead_sum as f64 / hg_n as f64 }),
            ahead_max,
            sleep_max_ms = format_args!("{:.1}", ms(take(&SLEEP_MAX))),
            "frame generation pacing (title and our presents; lag = our present after the title's, ahead = title frames past ours)"
        );
    }
}

// ----------------------------------------------------------------------------
// Upscaling.

static VIEWPORTS: AtomicU64 = AtomicU64::new(1);

/// A new viewport id (one per upscaler context).
pub fn new_viewport() -> u32 {
    VIEWPORTS.fetch_add(1, Ordering::Relaxed) as u32
}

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

/// What Streamline is told of the camera (common constants), from the
/// title's FidelityFX description.
#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub render: [u32; 2],
    pub motion_size: [u32; 2],
    /// Pixels.
    pub jitter: [f32; 2],
    /// FidelityFX's: pixel motion = stored motion * scale.
    pub motion_scale: [f32; 2],
    pub near: f32,
    pub far: f32,
    pub fov_vertical: f32,
    pub depth_inverted: bool,
    pub motion_jittered: bool,
    pub reset: bool,
}

impl Upscale<'_> {
    pub fn camera(&self) -> Camera {
        Camera {
            render: self.render,
            motion_size: [self.motion.extent.width, self.motion.extent.height],
            jitter: self.jitter,
            motion_scale: self.motion_scale,
            near: self.near,
            far: self.far,
            fov_vertical: self.fov_vertical,
            depth_inverted: self.depth_inverted,
            motion_jittered: self.motion_jittered,
            reset: self.reset,
        }
    }
}

fn constants(u: &Camera) -> Constants {
    let render = u.render.map(|v| v.max(1) as f32);
    // The nearer plane is the near one, whichever way the title names them
    // (trustno1's planes_in_order): inverted depth swaps them in places.
    let (near, far) = (u.near.min(u.far), u.near.max(u.far));
    let (to_clip, from_clip) = projection(near, far, u.fov_vertical, render[0] / render[1], u.depth_inverted);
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
        camera_near: near,
        camera_far: far,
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
    let consts = constants(&u.camera());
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
        once!(info, frame = u.frame, render = ?u.render, output = ?u.output_size, mode = ?run,
            jitter = ?consts.jitter_offset, mvec_scale = ?consts.mvec_scale, hdr = u.hdr,
            depth_inverted = u.depth_inverted, "DLSS: first upscaling recorded");
    } else {
        once!(warn, code = result_name(code), "DLSS: Streamline refused the upscaling (logged once)");
    }
    code
}

// ----------------------------------------------------------------------------
// Frame generation, at our present. After trustno1-coder/VIctory-NVIDIA
// (22c6be2 live 2x-6x switching, 175d62f / 1d0fa87 tagging at the present
// and the Series X colour without the interface, play.rs' memory held back
// for it), on our line of submissions.

/// The viewport frame generation's tags and constants go to (DLSS's own
/// are per upscaler context).
const VIEWPORT_FG: u32 = 0x7f00_0000;

// DLSS-G option flags.
const DLSSG_REQUEST_VRAM_ESTIMATE: u32 = 1 << 2;
const DLSSG_RETAIN_RESOURCES_WHEN_OFF: u32 = 1 << 3;
const VALID_UNTIL_PRESENT: u32 = 1;
const COPY_DEST: u32 = 0x400;

/// What an upscaling hands frame generation: its depth and motion vectors
/// (host copies, read at the present in the state the lists submitted
/// before it left them) and its camera.
struct Noted {
    id: u64,
    depth: Source,
    motion: Source,
    camera: Camera,
}

/// A texture frame generation reads at the present: a title texture's host
/// copy (in the state the lists submitted so far left it in), or one of the
/// self-check's in a fixed state (as trustno1's `Source`).
enum Source {
    Host(std::sync::Arc<crate::resource::HostTexture>),
    Fixed(ID3D12Resource, u32),
}

impl Source {
    fn now(&self) -> ResourceAt {
        match self {
            Source::Host(t) => ResourceAt { texture: t.texture.clone(), state: t.state.load(Ordering::Relaxed) },
            Source::Fixed(t, state) => ResourceAt { texture: t.clone(), state: *state },
        }
    }
}

// SAFETY: D3D12 resources are free-threaded.
unsafe impl Send for Noted {}

/// Upscalings recorded and not submitted yet; the latest submitted; the
/// one the last present took.
static PENDING: Mutex<Vec<Noted>> = Mutex::new(Vec::new());
static SUBMITTED: Mutex<Option<Noted>> = Mutex::new(None);
static PRESENTED_ID: AtomicU64 = AtomicU64::new(0);
static NEXT_ID: AtomicU64 = AtomicU64::new(0);

fn locked<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// After an upscaling recorded on `list`: its depth and motion vectors
/// (title resources) and camera are frame generation's, once the list is
/// submitted.
pub fn note_inputs(
    list: crate::external::ListRef,
    depth: *const crate::object::Object,
    motion: *const crate::object::Object,
    camera: Camera,
) {
    if !framegen() {
        return;
    }
    let (Some(host), Some(depth), Some(motion)) =
        (crate::list::host_list(list.this()), crate::resource::host_copy(depth), crate::resource::host_copy(motion))
    else {
        return;
    };
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed) + 1;
    {
        let mut pending = locked(&PENDING);
        pending.retain(|n| id.saturating_sub(n.id) < 16);
        pending.push(Noted { id, depth: Source::Host(depth), motion: Source::Host(motion), camera });
    }
    host.defer_host(move || submitted(id));
}

/// The list that recorded upscaling `id` is submitted (in submission
/// order, before the present that follows it).
fn submitted(id: u64) {
    let noted = {
        let mut pending = locked(&PENDING);
        pending.iter().position(|n| n.id == id).map(|i| pending.swap_remove(i))
    };
    if let Some(noted) = noted {
        let mut latest = locked(&SUBMITTED);
        if latest.as_ref().is_none_or(|l| l.id < noted.id) {
            *latest = Some(noted);
        }
    }
}

/// The latest upscaling submitted since the last present that took one.
fn fresh() -> Option<(ResourceAt, ResourceAt, Camera)> {
    let latest = locked(&SUBMITTED);
    let n = latest.as_ref().filter(|n| n.id > PRESENTED_ID.load(Ordering::Relaxed))?;
    PRESENTED_ID.store(n.id, Ordering::Relaxed);
    Some((n.depth.now(), n.motion.now(), n.camera))
}

/// A host texture and the host state it is in.
struct ResourceAt {
    texture: ID3D12Resource,
    state: u32,
}

// ---- Live switching: frames shown for each one rendered.

/// Frames shown for each rendered: 0 or 1 off, 2 to 6 (clamped to what the
/// card generates: 2 on an RTX 40, up to 6 on an RTX 50).
static TIMES_WANTED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(u32::MAX);

/// `VICTORY_FRAMEGEN_X` (2 unless set), then whatever [`set_framegen`] or
/// the hotkey asked.
pub fn framegen_times() -> u32 {
    let now = TIMES_WANTED.load(Ordering::Relaxed);
    if now != u32::MAX {
        return now;
    }
    let first = parse_times(&std::env::var("VICTORY_FRAMEGEN_X").unwrap_or_default());
    let _ = TIMES_WANTED.compare_exchange(u32::MAX, first, Ordering::Relaxed, Ordering::Relaxed);
    TIMES_WANTED.load(Ordering::Relaxed)
}

fn parse_times(value: &str) -> u32 {
    match value.trim().parse::<u32>() {
        Ok(0 | 1) => 0,
        Ok(n) => n.min(6),
        Err(_) => 2,
    }
}

/// Asks for `times` frames shown per rendered (0: off) from the next present.
pub fn set_framegen(times: u32) {
    TIMES_WANTED.store(parse_times(&times.to_string()), Ordering::Relaxed);
}

/// The next amount after `now` in the hotkey's turn: off, 2, 3, 4, then off
/// (amounts over what the card generates are clamped at the present).
fn next_times(now: u32) -> u32 {
    match now {
        0 | 1 => 2,
        2 => 3,
        3 => 4,
        _ => 0,
    }
}

/// Ctrl+Alt+G (on the window that has the keyboard): the next amount.
/// `VICTORY_FRAMEGEN_CYCLE=<presents>` (a check with nobody at the keys):
/// every that many presents the amount goes on in turn 2, 4, off, 3.
fn live_controls() {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL, VK_MENU};
    static HELD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    // SAFETY: plain key queries.
    let down = |key: u16| unsafe { GetAsyncKeyState(i32::from(key)) } as u16 & 0x8000 != 0;
    let combo = down(VK_CONTROL) && down(VK_MENU) && down(u16::from(b'G'));
    if combo && !HELD.swap(true, Ordering::Relaxed) {
        let next = next_times(framegen_times());
        set_framegen(next);
        tracing::info!(times = next, "frame generation asked from the keyboard (Ctrl+Alt+G)");
    } else if !combo {
        HELD.store(false, Ordering::Relaxed);
    }
    static CYCLE: OnceLock<u64> = OnceLock::new();
    let every = *CYCLE.get_or_init(|| {
        std::env::var("VICTORY_FRAMEGEN_CYCLE").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(0)
    });
    if every > 0 {
        static PRESENTS: AtomicU64 = AtomicU64::new(0);
        let n = PRESENTS.fetch_add(1, Ordering::Relaxed);
        if n.is_multiple_of(every) {
            set_framegen([2, 4, 0, 3][(n / every % 4) as usize]);
        }
    }
}

// ---- Memory held back for frame generation.

/// Its estimate from Streamline (0: not asked yet).
static ESTIMATE: AtomicU64 = AtomicU64::new(0);
/// It ran once: its memory is in use (kept when off) and counted as such.
static FG_EVER_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// What of the card's `budget` the layer leaves for frame generation while
/// it is ready and has not run yet: Streamline's estimate once it is known
/// (asked at the first tagged frame), nothing before. Once it has run, its
/// memory is in the use the system reports: nothing more.
///
/// `VICTORY_FG_VRAM_RESERVE`: `estimate` (the default), `0` (nothing ever),
/// `fifth` (the old rule from trustno1's play.rs: a fifth of the budget until
/// the estimate is known). The fifth was in force through the whole load
/// (the estimate comes with the first 3D frame): FG runs kept ~1 GB less of
/// our memory on the card and compared ~210 MB a frame of shader-written
/// memory back (0 without frame generation), settle/back/fetch 34/14/10 ms
/// against 2-7/4/2 with it off (fgvr0 against prt41/fgpmA/fgpmB, 29 Nov).
/// Streamline's estimate at 1080p was 353 MB.
pub(crate) fn vram_reserve(budget: u64) -> u64 {
    static RULE: OnceLock<Reserve> = OnceLock::new();
    let rule = *RULE.get_or_init(|| {
        let raw = std::env::var("VICTORY_FG_VRAM_RESERVE").ok();
        let rule = parse_reserve(raw.as_deref());
        if framegen() {
            tracing::info!(?rule, "frame generation: video memory held back for it before it first runs (VICTORY_FG_VRAM_RESERVE=estimate|0|fifth)");
        }
        rule
    });
    if !framegen() || FG_EVER_ON.load(Ordering::Relaxed) {
        return 0;
    }
    reserve_for(rule, budget, ESTIMATE.load(Ordering::Relaxed))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Reserve {
    None,
    Estimate,
    Fifth,
}

fn parse_reserve(value: Option<&str>) -> Reserve {
    match value.map(str::trim) {
        Some("0") => Reserve::None,
        Some("fifth") => Reserve::Fifth,
        _ => Reserve::Estimate,
    }
}

fn reserve_for(rule: Reserve, budget: u64, estimate: u64) -> u64 {
    match rule {
        Reserve::None => 0,
        _ if estimate != 0 => estimate.min(budget / 2),
        Reserve::Fifth => budget / 5,
        Reserve::Estimate => 0,
    }
}

fn format_of(t: &ID3D12Resource) -> u32 {
    // SAFETY: a live texture.
    unsafe { t.GetDesc() }.Format.0 as u32
}

fn size_of_texture(t: &ID3D12Resource) -> [u32; 2] {
    // SAFETY: a live texture.
    let d = unsafe { t.GetDesc() };
    [d.Width as u32, d.Height]
}

/// Asks Streamline once for frame generation's memory at these sizes and
/// formats. Under `LOCK`.
fn ask_estimate(get: FnDlssgState, back: [u32; 2], format: i32, buffers: u32, depth: &ResourceAt, motion: &ResourceAt, camera: &Camera) {
    static ASKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if ASKED.swap(true, Ordering::Relaxed) {
        return;
    }
    let mut options = dlssg_options(true, 1, DLSSG_REQUEST_VRAM_ESTIMATE, buffers);
    options.mvec_depth_width = camera.render[0];
    options.mvec_depth_height = camera.render[1];
    options.color_width = back[0];
    options.color_height = back[1];
    options.color_buffer_format = format as u32;
    options.mvec_buffer_format = format_of(&motion.texture);
    options.depth_buffer_format = format_of(&depth.texture);
    options.hud_less_buffer_format = format as u32;
    options.ui_buffer_format = format as u32;
    // SAFETY: plain data, zero is valid for every field.
    let mut state: DlssgState = unsafe { std::mem::zeroed() };
    state.base = Base::new(DLSSG_STATE, 4);
    let vp = Viewport::new(VIEWPORT_FG);
    // SAFETY: filled-in options and an out structure.
    let code = unsafe { get(&vp, &mut state, &options) };
    if code == 0 && state.estimated_vram_usage_in_bytes != 0 {
        ESTIMATE.store(state.estimated_vram_usage_in_bytes, Ordering::Relaxed);
    }
    tracing::info!(
        code = result_name(code),
        estimate_mb = state.estimated_vram_usage_in_bytes >> 20,
        max_generated = state.num_frames_to_generate_max,
        "frame generation: Streamline's memory estimate (held back from the textures until it first runs)"
    );
}

fn dlssg_options(on: bool, generated: u32, flags: u32, buffers: u32) -> DlssgOptions {
    DlssgOptions {
        base: Base::new(DLSSG_OPTIONS, 5),
        mode: u32::from(on),
        num_frames_to_generate: generated.max(1),
        flags,
        dynamic_res_width: 0,
        dynamic_res_height: 0,
        num_back_buffers: buffers,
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
    }
}

// ---- The colour without the interface on Series X (one presented plane):
// a copy of the presented texture taken in front of the title's interface
// composite (trustno1 1d0fa87).

/// The composite's shaders (vertex, pixel `default_ps_tex`).
const INTERFACE_COMPOSITE: [&str; 2] = ["0602c2384acbb3b2", "a78d088fa55aa495"];

static HUDLESS_WANTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether our composite draws the interface plane alone for frame
/// generation (two planes, frame generation ready, `VICTORY_FRAMEGEN_UI` not
/// 0). Without it the interface plane (3840x2160 on Series S) is not the swap
/// chain's size and is not tagged: frame generation then warps the interface
/// with the scene (it is in the presented image), which ghosts text.
pub(crate) fn ui_plane_wanted() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    framegen() && *ON.get_or_init(|| std::env::var_os("VICTORY_FRAMEGEN_UI").is_none_or(|v| v != "0"))
}

/// Whether draws are looked at for the colour without the interface:
/// frame generation is ready, the title presents one plane and
/// `VICTORY_FRAMEGEN_HUDLESS` is not 0.
#[inline]
pub(crate) fn hudless_wanted() -> bool {
    HUDLESS_WANTED.load(Ordering::Relaxed)
}

/// The host textures the title presented last (their addresses).
static SHOWN: [std::sync::atomic::AtomicUsize; 4] = [const { std::sync::atomic::AtomicUsize::new(0) }; 4];
static SHOWN_NEXT: AtomicU64 = AtomicU64::new(0);

/// A copy of a presented texture (`target`, its address).
struct Copied {
    id: u64,
    target: usize,
    texture: ID3D12Resource,
}

// SAFETY: D3D12 resources are free-threaded.
unsafe impl Send for Copied {}

static HUD_PENDING: Mutex<Vec<Copied>> = Mutex::new(Vec::new());
static HUD_SUBMITTED: Mutex<Vec<Copied>> = Mutex::new(Vec::new());
static HUD_NEXT_ID: AtomicU64 = AtomicU64::new(0);

/// The two textures the copies go to in turn, their size and format.
static HUD_TEXTURES: Mutex<Option<([u32; 2], i32, [ID3D12Resource; 2])>> = Mutex::new(None);

/// Before a draw of `pipeline` into `target` alone: if `target` is a
/// texture the title presents and the draw is the interface composite (one
/// triangle), the target as it is now is copied into a texture of ours, in
/// front of the draw; the present after the list's submission tags it. One
/// copy a list.
pub(crate) fn before_target_draw(
    list: &crate::host::HostList,
    target: crate::object::This,
    pipeline: &crate::pipeline::host::HostPipeline,
    triangle: bool,
) {
    let Some(texture) = crate::resource::host_resource(target) else { return };
    let shown = texture.as_raw() as usize;
    if !SHOWN.iter().any(|s| s.load(Ordering::Relaxed) == shown) {
        return;
    }
    let composite =
        triangle && INTERFACE_COMPOSITE.iter().all(|hash| pipeline.stages.iter().any(|s| s.shader.hash == *hash));
    if !composite || list.hudless() != 0 {
        return;
    }
    let id = HUD_NEXT_ID.fetch_add(1, Ordering::Relaxed) + 1;
    let Some(copy) = hudless_texture(texture, id) else { return };
    const COPY_SOURCE: u32 = 0x800;
    crate::list::ensure_state(list, target, COPY_SOURCE);
    // SAFETY: an open list; the source is a copy source in it, ours stays a
    // copy destination; same size, one level, one format family.
    unsafe { list.list.CopyResource(&copy, texture) };
    list.keep(&copy);
    list.keep(texture);
    {
        let mut pending = locked(&HUD_PENDING);
        pending.retain(|c| id.saturating_sub(c.id) < 16);
        pending.push(Copied { id, target: shown, texture: copy });
    }
    list.mark_hudless(id);
    list.defer_host(move || hudless_submitted(id));
    once!(info, pipeline = %pipeline.name, "frame generation: the colour without the interface is copied in front of the interface composite (first time)");
}

fn hudless_texture(target: &ID3D12Resource, id: u64) -> Option<ID3D12Resource> {
    use windows::Win32::Graphics::Direct3D12::*;
    use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
    // SAFETY: a live texture.
    let desc = unsafe { target.GetDesc() };
    let plain = desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE2D
        && desc.DepthOrArraySize == 1
        && desc.MipLevels == 1
        && desc.SampleDesc.Count == 1;
    let Some(format) = crate::host::swap_format(desc.Format).filter(|_| plain) else {
        once!(warn, format = desc.Format.0, "frame generation: the presented texture cannot be copied; no colour without the interface");
        return None;
    };
    let size = [desc.Width as u32, desc.Height];
    let mut textures = locked(&HUD_TEXTURES);
    if textures.as_ref().is_none_or(|t| t.0 != size || t.1 != format.0) {
        let device = &crate::host::host()?.device;
        let make = || -> windows::core::Result<ID3D12Resource> {
            let mut made: Option<ID3D12Resource> = None;
            // SAFETY: a plain committed texture.
            unsafe {
                device.CreateCommittedResource(
                    &D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
                    D3D12_HEAP_FLAG_NONE,
                    &D3D12_RESOURCE_DESC {
                        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                        Width: u64::from(size[0]),
                        Height: size[1],
                        DepthOrArraySize: 1,
                        MipLevels: 1,
                        Format: format,
                        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                        ..Default::default()
                    },
                    D3D12_RESOURCE_STATE_COPY_DEST,
                    None,
                    &mut made,
                )?;
            }
            made.ok_or_else(windows::core::Error::empty)
        };
        match (make(), make()) {
            (Ok(a), Ok(b)) => *textures = Some((size, format.0, [a, b])),
            (Err(e), _) | (_, Err(e)) => {
                once!(warn, error = %e, "frame generation: no texture for the colour without the interface");
                return None;
            }
        }
    }
    textures.as_ref().map(|t| t.2[(id % 2) as usize].clone())
}

fn hudless_submitted(id: u64) {
    let copied = {
        let mut pending = locked(&HUD_PENDING);
        pending.iter().position(|c| c.id == id).map(|i| pending.swap_remove(i))
    };
    if let Some(copied) = copied {
        let mut submitted = locked(&HUD_SUBMITTED);
        if submitted.len() >= 8 {
            submitted.remove(0);
        }
        submitted.push(copied);
    }
}

/// At a present of host texture `shown`: the first copy of it submitted
/// since its last present, if any (and `shown` is noted as presented).
fn hudless_for(shown: &ID3D12Resource) -> Option<ID3D12Resource> {
    let shown = shown.as_raw() as usize;
    if !SHOWN.iter().any(|s| s.load(Ordering::Relaxed) == shown) {
        SHOWN[SHOWN_NEXT.fetch_add(1, Ordering::Relaxed) as usize % SHOWN.len()].store(shown, Ordering::Relaxed);
    }
    let mut submitted = locked(&HUD_SUBMITTED);
    let first = submitted.iter().position(|c| c.target == shown).map(|i| submitted.remove(i));
    submitted.retain(|c| c.target != shown);
    first.map(|c| c.texture)
}

// ---- The present.

/// Frames in a row that had an upscaling, for frame generation's on/off.
static STREAK: AtomicU64 = AtomicU64::new(0);
/// What frame generation was last told: frames shown per rendered (0 off).
static FG_TOLD: AtomicU64 = AtomicU64::new(0);

/// Frames with an upscaling needed in a row before frame generation runs.
const STREAK_TO_START: u64 = 3;

/// Whether frame generation should run for a frame: the title upscaled it
/// (a 3D frame, not a menu, video or loading screen) and the frames before.
fn fg_decision(upscaled: bool, streak: u64) -> (bool, u64) {
    let streak = if upscaled { streak + 1 } else { 0 };
    (streak >= STREAK_TO_START, streak)
}

/// Our present of the title's `frame`, before its copy list is closed:
/// frame generation's constants and tags (depth and motion vectors of the
/// latest upscaling submitted, valid until this present; the colour without
/// the interface: the scene plane under the interface plane on Series S, or
/// the copy taken before the interface composite on Series X), the amount
/// asked, and the present-start marker. `base` is the presented texture,
/// `overlay` the interface plane, `back` the swap chain's size, `format` and
/// `buffers` its format and buffers.
#[allow(clippy::too_many_arguments)]
pub(crate) fn before_present(
    list: &ID3D12GraphicsCommandList,
    frame: u64,
    base: (&ID3D12Resource, u32),
    overlay: Option<(&ID3D12Resource, u32)>,
    back: [u32; 2],
    format: i32,
    buffers: u32,
) {
    if !active() {
        return;
    }
    pacing::host_presents(frame);
    if pace() == Pace::Present {
        // The frame's markers in order, on this thread (simulation start was
        // set at the previous present's end, unless frames were skipped).
        if SIMULATING.swap(0, Ordering::Relaxed) != frame {
            marker(frame, SIMULATION_START);
        }
        marker(frame, SIMULATION_END);
        marker(frame, RENDER_SUBMIT_START);
        marker(frame, RENDER_SUBMIT_END);
    }
    if framegen()
        && let (Some(sl), Some(features)) = (sl(), FEATURES.get())
        && let Some(set) = features.dlssg_options
    {
        live_controls();
        static HUDLESS_SWITCH: OnceLock<bool> = OnceLock::new();
        let hudless_on = *HUDLESS_SWITCH.get_or_init(|| std::env::var_os("VICTORY_FRAMEGEN_HUDLESS").is_none_or(|v| v != "0"));
        HUDLESS_WANTED.store(hudless_on && overlay.is_none(), Ordering::Relaxed);
        let copy = if overlay.is_none() && hudless_on { hudless_for(base.0) } else { None };
        let inputs = fresh();
        let (run, streak) = fg_decision(inputs.is_some(), STREAK.load(Ordering::Relaxed));
        STREAK.store(streak, Ordering::Relaxed);
        // DLSS-G takes no FP16 back buffer (R16G16B16A16_FLOAT = 10).
        if format == 10 {
            once!(warn, "frame generation: the swap chain is FP16, which DLSS-G does not take; it stays off");
        }
        let vp = Viewport::new(VIEWPORT_FG);
        let _lock = held();
        let Some(token) = token(sl, frame) else { return };
        let mut tagged = false;
        if let Some((depth, motion, camera)) = &inputs {
            if let Some(get) = features.dlssg_state {
                ask_estimate(get, back, format, buffers, depth, motion, camera);
            }
            let consts = constants(camera);
            // How many frames frame generation was told were a camera cut (the title's FidelityFX reset, passed
            // on): a blended in-between frame at a cutscene's cut means none was (user 11-28: "blurry in the
            // cutscene"). Logged every 256 frames with the frames since the last line.
            {
                static CUTS: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
                let seen = CUTS[0].fetch_add(1, Ordering::Relaxed) + 1;
                if camera.reset {
                    let n = CUTS[1].fetch_add(1, Ordering::Relaxed) + 1;
                    if n <= 8 {
                        tracing::info!(frame, cuts = n, "frame generation: a camera cut (reset) passed on");
                    }
                }
                if seen % 256 == 0 {
                    tracing::info!(frame, frames = seen, cuts = CUTS[1].load(Ordering::Relaxed), "frame generation: camera cuts (reset) passed on so far");
                }
            }
            // SAFETY: constants of this frame for our viewport.
            let code = unsafe { (sl.set_constants)(&consts, token, &vp) };
            if code != 0 {
                once!(warn, code = result_name(code), "frame generation: slSetConstants failed");
            }
            let mut resources = vec![
                (Resource::texture(&depth.texture, depth.state), DEPTH, camera.render),
                (Resource::texture(&motion.texture, motion.state), MOTION_VECTORS, camera.motion_size),
            ];
            match (overlay, &copy) {
                (Some((over, over_state)), _) => {
                    resources.push((Resource::texture(base.0, base.1), HUDLESS, back));
                    if size_of_texture(over) == back {
                        resources.push((Resource::texture(over, over_state), UI_COLOR_AND_ALPHA, back));
                    } else {
                        once!(info, ui = ?size_of_texture(over), ?back, "frame generation: the interface plane is not the swap chain's size; not tagged");
                    }
                }
                (None, Some(copy)) => resources.push((Resource::texture(copy, COPY_DEST), HUDLESS, back)),
                (None, None) => {}
            }
            let tags: Vec<ResourceTag> = resources
                .iter_mut()
                .map(|(r, kind, size)| ResourceTag {
                    base: Base::new(RESOURCE_TAG, 1),
                    resource: r,
                    kind: *kind,
                    lifecycle: tag_lifecycle(),
                    extent: Extent::of(size[0], size[1]),
                })
                .collect();
            // SAFETY: tags of live textures in the states they are in at this
            // present (the line of submissions sends it after their lists);
            // copied on our copy list when they are only valid now.
            let code = unsafe { (sl.set_tags)(token, &vp, tags.as_ptr(), tags.len() as u32, list.as_raw()) };
            tagged = code == 0;
            if code != 0 {
                once!(warn, code = result_name(code), "frame generation: tagging failed");
            }
            once!(info, frame, render = ?camera.render, ?back, interface_plane = overlay.is_some(),
                interface_free_copy = copy.is_some(), depth_state = format_args!("{:#x}", depth.state),
                motion_state = format_args!("{:#x}", motion.state), "frame generation: first frame tagged");
        } else if FG_TOLD.load(Ordering::Relaxed) != 0 {
            // No upscaling this frame (a menu, a load): what was tagged may
            // no longer hold what it did.
            let tags = [DEPTH, MOTION_VECTORS, HUDLESS, UI_COLOR_AND_ALPHA].map(|kind| ResourceTag {
                base: Base::new(RESOURCE_TAG, 1),
                resource: std::ptr::null_mut(),
                kind,
                lifecycle: VALID_UNTIL_PRESENT,
                extent: Extent::default(),
            });
            // SAFETY: null tags.
            unsafe { (sl.set_tags)(token, &vp, tags.as_ptr(), tags.len() as u32, std::ptr::null_mut()) };
        }
        let wanted = framegen_times();
        let on = run && tagged && format != 10 && wanted >= 2;
        let times = if on { u64::from(wanted) } else { 0 };
        if FG_TOLD.load(Ordering::Relaxed) != times {
            let mut generated = wanted.max(2) - 1;
            if on
                && generated > 1
                && let Some(get) = features.dlssg_state
            {
                // SAFETY: plain data, zero is valid for every field.
                let mut state: DlssgState = unsafe { std::mem::zeroed() };
                state.base = Base::new(DLSSG_STATE, 4);
                // SAFETY: an out structure, no options.
                let code = unsafe { get(&vp, &mut state, std::ptr::null()) };
                let most = if code == 0 { state.num_frames_to_generate_max.max(1) } else { 1 };
                if generated > most {
                    tracing::warn!(asked = generated + 1, given = most + 1, "frame generation: more frames asked than this card generates");
                    generated = most;
                }
            }
            let options = dlssg_options(on, generated, DLSSG_RETAIN_RESOURCES_WHEN_OFF, buffers);
            // SAFETY: filled-in options.
            let code = unsafe { set(&vp, &options) };
            if on {
                FG_EVER_ON.store(true, Ordering::Relaxed);
            }
            FG_TOLD.store(times, Ordering::Relaxed);
            tracing::info!(frame, on, shown_per_rendered = if on { generated + 1 } else { 0 }, code = result_name(code), "frame generation switched");
        }
    }
    marker(frame, PRESENT_START);
}

/// With a present queue of its own ([`present_queue`]) our work queue is no
/// longer blocked while frame generation reads its inputs, and the next
/// frame's lists could write them first: Streamline copies them on our copy
/// list (eOnlyValidNow). Without one, they are read in place.
fn tag_lifecycle() -> u32 {
    if PRESENT_QUEUE_MADE.load(Ordering::Relaxed) { ONLY_VALID_NOW } else { VALID_UNTIL_PRESENT }
}

static PRESENT_QUEUE_MADE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// With frame generation (and `VICTORY_PRESENT_QUEUE` not 0): a direct queue
/// of its own for our swap chain, made through Streamline's proxy device.
/// DLSS-G blocks the presenting queue until its work is done; on our work
/// queue that cost 25 ms a rendered frame (smoke 27 Nov: 64.7 ms/f with frame
/// generation, 39.8 without).
pub(crate) fn present_queue() -> Option<windows::Win32::Graphics::Direct3D12::ID3D12CommandQueue> {
    use windows::Win32::Graphics::Direct3D12::*;
    if !framegen() || std::env::var_os("VICTORY_PRESENT_QUEUE").is_some_and(|v| v == "0") {
        return None;
    }
    let device = &PROXY_DEVICE.get()?.0;
    // SAFETY: a plain queue description.
    let made: windows::core::Result<ID3D12CommandQueue> = unsafe {
        device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() })
    };
    match made {
        Ok(queue) => {
            PRESENT_QUEUE_MADE.store(true, Ordering::Relaxed);
            tracing::info!("frame generation: our swap chain presents on a queue of its own");
            Some(queue)
        }
        Err(e) => {
            tracing::warn!(error = %e, "frame generation: no present queue; presenting on the work queue");
            None
        }
    }
}

/// Frame generation must not run across a swap chain resize.
pub(crate) fn before_resize() {
    if !framegen() || FG_TOLD.swap(0, Ordering::Relaxed) == 0 {
        return;
    }
    let (Some(_), Some(set)) = (sl(), FEATURES.get().and_then(|f| f.dlssg_options)) else {
        return;
    };
    let vp = Viewport::new(VIEWPORT_FG);
    let options = dlssg_options(false, 1, DLSSG_RETAIN_RESOURCES_WHEN_OFF, 0);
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
    if pace() == Pace::Present {
        marker(frame + 1, SIMULATION_START);
        SIMULATING.store(frame + 1, Ordering::Relaxed);
    }
    if framegen() && FG_TOLD.load(Ordering::Relaxed) != 0 {
        count_shown(frame);
    }
    if framegen() && frame.is_power_of_two() && frame >= 256 {
        state_line(frame);
    }
}

/// With `VICTORY_FG_PACE=present`: the frame whose simulation-start marker
/// was set at the previous present's end (0: none).
static SIMULATING: AtomicU64 = AtomicU64::new(0);

/// Microseconds the title's thread slept in Reflex and our line thread spent
/// in the swap chain's Present, since the last line about frames shown.
static SLEPT_US: AtomicU64 = AtomicU64::new(0);
static PRESENT_US: AtomicU64 = AtomicU64::new(0);

/// Our Present of a frame took `us` microseconds (Streamline's pacer runs in it).
pub(crate) fn presented_in(us: u64) {
    PRESENT_US.fetch_add(us, Ordering::Relaxed);
}

/// With the present on a thread of its own: microseconds the line thread
/// waited for the previous present to return before presenting again.
static PRESENT_WAIT_US: AtomicU64 = AtomicU64::new(0);

pub(crate) fn present_waited(us: u64) {
    PRESENT_WAIT_US.fetch_add(us, Ordering::Relaxed);
}

/// Frames shown and rendered while frame generation is on, since the last
/// line about them (`numFramesActuallyPresented` is per rendered frame:
/// asked after every present, as NVIDIA's guide does for the real rate).
static SHOWN_SUM: AtomicU64 = AtomicU64::new(0);
static RENDERED: AtomicU64 = AtomicU64::new(0);
/// The same over the whole run, for `dlss-check`.
static SHOWN_ALL: AtomicU64 = AtomicU64::new(0);
static RENDERED_ALL: AtomicU64 = AtomicU64::new(0);

// ---- Whether a generated frame can reach the screen at all.
//
// DLSS-G's pacer drops every generated frame while the console display is
// off (the idle timeout of unattended runs) or our window is not the one in
// front: shown per rendered is then 1.00 although frame generation is on and
// reports eOk (same exe 89627396: 1.00 in every window of the night runs,
// display off; 2.00 in every window of the morning runs, display on).

/// The console display as Windows last told: 0 off, 1 on, 2 dimmed, -1 not known.
static DISPLAY: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);
/// Presents counted while the display was on and our window in front, since the last line.
static VISIBLE: AtomicU64 = AtomicU64::new(0);

/// GUID_CONSOLE_DISPLAY_STATE.
const CONSOLE_DISPLAY_STATE: windows_sys::core::GUID = windows_sys::core::GUID::from_u128(0x6fe69556_704a_47a0_8f24_c28d936fda47);

#[repr(C)]
struct NotifyParameters {
    callback: extern "system" fn(*mut c_void, u32, *mut c_void) -> u32,
    context: *mut c_void,
}

#[link(name = "powrprof", kind = "raw-dylib")]
unsafe extern "system" {
    fn PowerSettingRegisterNotification(
        setting: *const windows_sys::core::GUID,
        flags: u32,
        recipient: *mut c_void,
        handle: *mut *mut c_void,
    ) -> u32;
}

/// A power-setting change: the display state (POWERBROADCAST_SETTING: the
/// setting's GUID, the data length, then the data, a DWORD).
extern "system" fn display_changed(_: *mut c_void, kind: u32, setting: *mut c_void) -> u32 {
    const PBT_POWERSETTINGCHANGE: u32 = 0x8013;
    if kind == PBT_POWERSETTINGCHANGE && !setting.is_null() {
        // SAFETY: Windows hands a POWERBROADCAST_SETTING with a DWORD of data at offset 20.
        let state = unsafe { setting.cast::<u8>().add(20).cast::<i32>().read_unaligned() };
        let before = DISPLAY.swap(state, Ordering::Relaxed);
        if before != state {
            tracing::info!(
                display = display_name(state),
                "frame generation: the console display changed (no generated frame reaches the screen while it is off)"
            );
        }
    }
    0
}

fn display_name(state: i32) -> &'static str {
    match state {
        0 => "off",
        1 => "on",
        2 => "dimmed",
        _ => "unknown",
    }
}

/// Asks Windows once for display-state changes (it answers with the
/// current state at once). Read only: nothing about the display is changed.
fn watch_display() {
    static ONCE: OnceLock<()> = OnceLock::new();
    ONCE.get_or_init(|| {
        const DEVICE_NOTIFY_CALLBACK: u32 = 2;
        // Lives for the process: Windows keeps the pointer.
        let params = Box::leak(Box::new(NotifyParameters { callback: display_changed, context: std::ptr::null_mut() }));
        let mut handle = std::ptr::null_mut();
        // SAFETY: a static GUID, a leaked parameter block, an out handle.
        let code = unsafe {
            PowerSettingRegisterNotification(&CONSOLE_DISPLAY_STATE, DEVICE_NOTIFY_CALLBACK, (params as *mut NotifyParameters).cast(), &mut handle)
        };
        if code != 0 {
            tracing::warn!(code, "frame generation: the display state is not known (registration refused)");
        }
    });
}

/// Whether the window in front belongs to this process.
fn ours_in_front() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    // SAFETY: plain queries; a null window gives process 0.
    unsafe {
        let window = GetForegroundWindow();
        let mut process = 0u32;
        GetWindowThreadProcessId(window, &mut process);
        process == std::process::id()
    }
}

fn count_shown(frame: u64) {
    let (Some(_), Some(get)) = (sl(), FEATURES.get().and_then(|f| f.dlssg_state)) else {
        return;
    };
    watch_display();
    let front = ours_in_front();
    if DISPLAY.load(Ordering::Relaxed) == 1 && front {
        VISIBLE.fetch_add(1, Ordering::Relaxed);
    }
    let vp = Viewport::new(VIEWPORT_FG);
    // SAFETY: plain data, zero is valid for every field.
    let mut state: DlssgState = unsafe { std::mem::zeroed() };
    state.base = Base::new(DLSSG_STATE, 4);
    let code = {
        let _lock = held();
        // SAFETY: an out structure, no options.
        unsafe { get(&vp, &mut state, std::ptr::null()) }
    };
    if code != 0 {
        return;
    }
    let shown = u64::from(state.num_frames_actually_presented);
    SHOWN_ALL.fetch_add(shown, Ordering::Relaxed);
    RENDERED_ALL.fetch_add(1, Ordering::Relaxed);
    let sum = SHOWN_SUM.fetch_add(shown, Ordering::Relaxed) + shown;
    let n = RENDERED.fetch_add(1, Ordering::Relaxed) + 1;
    if n >= 128 {
        SHOWN_SUM.store(0, Ordering::Relaxed);
        RENDERED.store(0, Ordering::Relaxed);
        let per_frame = |us: &AtomicU64| us.swap(0, Ordering::Relaxed) as f64 / 1000.0 / n as f64;
        tracing::info!(
            frame,
            shown_per_rendered = format_args!("{:.2}", sum as f64 / n as f64),
            rendered = n,
            status = format_args!("{:#x}", state.status),
            reflex_sleep_ms = format_args!("{:.1}", per_frame(&SLEPT_US)),
            present_ms = format_args!("{:.1}", per_frame(&PRESENT_US)),
            present_wait_ms = format_args!("{:.1}", per_frame(&PRESENT_WAIT_US)),
            display = display_name(DISPLAY.load(Ordering::Relaxed)),
            in_front = front,
            visible = VISIBLE.swap(0, Ordering::Relaxed),
            "frame generation: frames shown per rendered frame (2.00 = every generated frame reached the screen; visible = presents with the display on and our window in front)"
        );
        pacing::line(frame);
    }
}

/// Frames shown per rendered with frame generation on, over the run (0: none counted).
fn shown_per_rendered() -> f64 {
    let n = RENDERED_ALL.load(Ordering::Relaxed);
    if n == 0 { 0.0 } else { SHOWN_ALL.load(Ordering::Relaxed) as f64 / n as f64 }
}

/// Frame generation's state, in the log.
fn state_line(frame: u64) {
    let (Some(_), Some(get)) = (sl(), FEATURES.get().and_then(|f| f.dlssg_state)) else {
        return;
    };
    let vp = Viewport::new(VIEWPORT_FG);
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
        held_back_mb = ESTIMATE.load(Ordering::Relaxed) >> 20,
        "frame generation state"
    );
}

// ----------------------------------------------------------------------------
// Without the title (`victory dlss-check`): the host device and queue made
// through Streamline, our swap chain made through its proxy factory, DLSS
// evaluated on textures of ours, frame generation tagged and switched at our
// presents, Reflex's markers and sleep, as a play run does them, in a window
// of ours for `frames` frames. The startup crash of 27 Nov happens in this
// path (the swap chain).

fn check_texture(
    device: &ID3D12Device,
    size: [u32; 2],
    format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT,
    flags: windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_FLAGS,
    state: u32,
) -> Result<ID3D12Resource, String> {
    use windows::Win32::Graphics::Direct3D12::*;
    use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
    let mut made: Option<ID3D12Resource> = None;
    // SAFETY: a plain committed texture.
    unsafe {
        device.CreateCommittedResource(
            &D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
            D3D12_HEAP_FLAG_NONE,
            &D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                Width: u64::from(size[0]),
                Height: size[1],
                DepthOrArraySize: 1,
                MipLevels: 1,
                Format: format,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Flags: flags,
                ..Default::default()
            },
            D3D12_RESOURCE_STATES(state as i32),
            None,
            &mut made,
        )
    }
    .map_err(|e| format!("texture: {e}"))?;
    made.ok_or_else(|| "texture: none".to_owned())
}

/// Runs the check; a line per finding, or what failed.
pub fn self_check(frames: u32, fps: u32) -> Result<Vec<String>, String> {
    use windows::Win32::Graphics::Direct3D12::*;
    use windows::Win32::Graphics::Dxgi::Common::*;
    const READ: u32 = 0x40; // non-pixel shader resource
    const UNORDERED: u32 = 0x8;
    const COPY_SOURCE: u32 = 0x800;
    if !wanted() {
        return Err("set VICTORY_DLSS (and VICTORY_FRAMEGEN=1 for frame generation) and VICTORY_STREAMLINE_DIR".into());
    }
    let host = crate::host::host().ok_or("no host device")?;
    let ready = ready();
    let mut out = vec![format!("streamline ready: {ready:?}")];
    if !ready.dlss {
        return Err(format!("DLSS not available ({ready:?}); see the log"));
    }
    let device = &host.device;
    let (render, output) = ([1280, 720], [1920, 1080]);
    let none = D3D12_RESOURCE_FLAG_NONE;
    let color = check_texture(device, render, DXGI_FORMAT_R16G16B16A16_FLOAT, none, READ)?;
    let depth = check_texture(device, render, DXGI_FORMAT_R32_FLOAT, none, READ)?;
    let motion = check_texture(device, render, DXGI_FORMAT_R16G16_FLOAT, none, READ)?;
    let upscaled =
        check_texture(device, output, DXGI_FORMAT_R16G16B16A16_FLOAT, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, UNORDERED)?;
    let shown = check_texture(device, output, DXGI_FORMAT_R8G8B8A8_UNORM, none, COPY_SOURCE)?;
    let list = host.new_list().map_err(|e| format!("list: {e}"))?;
    // Made open; each frame resets it.
    list.close();
    let viewport = new_viewport();
    let (mut evaluated, mut refused) = (0, 0);
    let pace = (fps > 0).then(|| std::time::Duration::from_secs_f64(1.0 / f64::from(fps)));
    let mut next = std::time::Instant::now();
    for frame in 1..=u64::from(frames.max(1)) {
        // As the title's frame rate: frame generation drops what comes too fast.
        if let Some(pace) = pace {
            next += pace;
            if let Some(wait) = next.checked_duration_since(std::time::Instant::now()) {
                std::thread::sleep(wait);
            }
        }
        title_submits(frame);
        list.reset();
        fn input(t: &ID3D12Resource, size: [u32; 2], state: u32) -> Input<'_> {
            Input { texture: t, state, extent: Extent::of(size[0], size[1]) }
        }
        let jitter_index = (frame % 18) as i32 + 1;
        let halton = |mut i: i32, b: i32| {
            let (mut f, mut r) = (1.0f32, 0.0f32);
            while i > 0 {
                f /= b as f32;
                r += f * (i % b) as f32;
                i /= b;
            }
            r
        };
        let u = Upscale {
            frame,
            viewport,
            color: input(&color, render, READ),
            depth: input(&depth, render, READ),
            motion: input(&motion, render, READ),
            output: input(&upscaled, output, UNORDERED),
            exposure: None,
            reactive: None,
            jitter: [halton(jitter_index, 2) - 0.5, halton(jitter_index, 3) - 0.5],
            motion_scale: [1.0, 1.0],
            render,
            output_size: output,
            hdr: true,
            depth_inverted: true,
            auto_exposure: true,
            motion_jittered: false,
            pre_exposure: 1.0,
            reset: frame == 1,
            near: 0.1,
            far: 10_000.0,
            fov_vertical: 0.9,
        };
        let code = evaluate(&list.list, &u);
        if code == 0 {
            evaluated += 1;
        } else {
            refused += 1;
            if refused == 1 {
                out.push(format!("frame {frame}: DLSS evaluate refused: {}", result_name(code)));
            }
        }
        list.close();
        host.execute(&[&list]);
        if code == 0 && framegen() {
            // As the submission of an upscaling's list hands it on.
            let id = NEXT_ID.fetch_add(1, Ordering::Relaxed) + 1;
            *locked(&SUBMITTED) = Some(Noted {
                id,
                depth: Source::Fixed(depth.clone(), READ),
                motion: Source::Fixed(motion.clone(), READ),
                camera: u.camera(),
            });
        }
        title_present_begins(frame);
        if host.present(&shown, COPY_SOURCE, frame).is_none() {
            return Err(format!("frame {frame}: our present did not show (see the log)"));
        }
        title_present_ends(frame);
    }
    out.push(format!("{frames} frames: DLSS evaluated {evaluated}, refused {refused}"));
    out.push(format!(
        "frame generation: {} (shown per rendered {}; memory estimate {} MB, card budget as the layer sees it {} MB)",
        if framegen() { "ready" } else { "not ready" },
        FG_TOLD.load(Ordering::Relaxed),
        ESTIMATE.load(Ordering::Relaxed) >> 20,
        host.video_memory().map_or(0, |m| m[0] >> 20),
    ));
    if framegen() {
        state_line(u64::from(frames));
        let ratio = shown_per_rendered();
        out.push(format!(
            "frame generation: {ratio:.2} frames shown per rendered over {} frames with it on (2.00: every generated frame shown)",
            RENDERED_ALL.load(Ordering::Relaxed)
        ));
        if ratio < 1.8 {
            out.push("frame generation: generated frames do not reach the screen".into());
            return Err(out.join("\n"));
        }
    }
    if refused > 0 {
        return Err(out.join("\n"));
    }
    Ok(out)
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
        assert_eq!(parse_pace(None), Pace::Title);
        assert_eq!(parse_pace(Some("title")), Pace::Title);
        assert_eq!(parse_pace(Some(" present ")), Pace::Present);
        assert_eq!(parse_pace(Some("other")), Pace::Title);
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
    fn frame_generation_amounts() {
        assert_eq!(parse_times(""), 2);
        assert_eq!(parse_times("4"), 4);
        assert_eq!(parse_times("9"), 6);
        assert_eq!(parse_times("1"), 0);
        assert_eq!(parse_times("0"), 0);
        assert_eq!([0, 2, 3, 4, 6].map(next_times), [2, 3, 4, 0, 0]);
    }

    /// A fifth of the budget until Streamline's estimate is in, then the
    /// estimate (at most half the budget).
    #[test]
    fn memory_held_back_for_frame_generation() {
        let gib = 1u64 << 30;
        assert_eq!(reserve_for(Reserve::Fifth, 15 * gib, 0), 3 * gib);
        assert_eq!(reserve_for(Reserve::Fifth, 15 * gib, 700 << 20), 700 << 20);
        assert_eq!(reserve_for(Reserve::Fifth, gib, 900 << 20), gib / 2);
        assert_eq!(reserve_for(Reserve::Estimate, 15 * gib, 0), 0);
        assert_eq!(reserve_for(Reserve::Estimate, 15 * gib, 700 << 20), 700 << 20);
        assert_eq!(reserve_for(Reserve::None, 15 * gib, 700 << 20), 0);
        assert_eq!(parse_reserve(None), Reserve::Estimate);
        assert_eq!(parse_reserve(Some("0")), Reserve::None);
        assert_eq!(parse_reserve(Some("fifth")), Reserve::Fifth);
        // Off, nothing is held back.
        assert_eq!(vram_reserve(15 * gib), 0);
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
            std::mem::ManuallyDrop::new(unsafe { std::mem::transmute::<std::ptr::NonNull<c_void>, ID3D12Resource>(std::ptr::NonNull::<c_void>::dangling()) });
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
        let c = constants(&u.camera());
        assert_eq!(c.mvec_scale, [1.0, 1.0]);
        assert_eq!(c.jitter_offset, [0.25, -0.125]);
        assert_eq!(c.depth_inverted, TRUE);
        assert_eq!(c.camera_motion_included, TRUE);
        assert_eq!(c.reset, FALSE);
    }
}
