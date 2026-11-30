//! The title's output size and render size, on either console profile
//! (`VICTORY_OUTPUT`, `VICTORY_RENDER_SCALE`; the upscaler on Series X when
//! DLSS serves). Places in the title's code (build b99f876b74d4a77f, the
//! 1.0.2.1 exe; image offsets) are changed before its code runs, each
//! compared byte for byte first; if one differs nothing is written.
//!
//! What the title does:
//!
//! - **Output size.** Its video settings (collection +0x450) hold the
//!   legacy UI flag (+0x638, byte), the legacy UI size (+0x63c/+0x640) and
//!   the output size (+0x654/+0x658). Series S's preset sets the flag, a
//!   3840x2160 legacy UI size and a 1920x1080 output; Series X's has the flag
//!   at 0 and a 3840x2160 output. Every store of the settings goes through
//!   one copy (+0x1d70750), whose last store (+0x1d70b98) becomes a jump to
//!   code in padding (+0x55ff285) that stores the block and then writes the
//!   S preset's three fields with the output asked for. The UI then lays out
//!   on 3840x2160 and scales onto output-sized targets on either console.
//!   Those targets and two legacy 3840x2160 surfaces live in one pool
//!   (+0x247ad10: 0x5200000 on Series S at +0x247ad45, 0x4000000 on Series X
//!   at +0x247ad4a), which the title checks is used up to under 2 MB
//!   (+0x247af25, an `int3`): both immediates become the size of two legacy
//!   surfaces and two targets, 64 KiB tiles each, rounded up to 2 MiB.
//! - **Upscaler.** The picker (+0x7e93f0) returns 6, the title's own
//!   temporal pass, except on Series S with a flag: 7, FidelityFX, which
//!   DLSS serves (`modules::dlss`). Series X never makes a FidelityFX
//!   context, so DLSS sat idle there. With DLSS serving on Series X its
//!   `mov eax, 6; cmovne eax, ecx` (+0x7e9421) becomes `mov eax, 7`.
//! - **Render size.** FidelityFX's sizing (+0x28ef680) notes its quality
//!   mode (+0x90 of the upscaler, from the Series S check) and multiplies the
//!   output by 1.0 (Series X) or 2/3 (Series S, a constant other code
//!   shares). With a scale asked (or on Series X with DLSS, the DLSS mode's
//!   scale), the check becomes `mov eax, mode` and a jump to the scaled
//!   load, which reads the scale from the native load's operand (no longer
//!   reached). The title's own pass multiplies by a scale set at +0x28f1e78
//!   (2/3): set to the same, as the stock image pairs them.
//!
//! From trustno1-coder/VIctory-NVIDIA `apps/victory/src/native_1440p.rs`
//! (`prepare`, `prepare_upscaler`, ported there from DexNom/VIctory;
//! GPL-3.0-or-later), made console-agnostic and applied to the mapped image;
//! the pool-size reading and the FidelityFX scale crash note from dgcf
//! (DoubleGhosty/cool_fox d52b61ed, e88de91c, 51bcf6cd).

use crate::console::Console;

/// The build these places are known for (the original file's BLAKE3).
const BUILD: &str = "b99f876b74d4a77f";

/// A place to change: its image offset and the bytes there in that build.
#[derive(Debug)]
pub struct Site {
    pub at: usize,
    pub what: &'static str,
    pub stock: &'static [u8],
}

/// The settings copy's last store of the video block and `vzeroupper`.
pub const SETTINGS_COPY: Site = Site {
    at: 0x1d70b98,
    what: "settings copy's last video store",
    stock: &[
        0xc5, 0xfc, 0x11, 0x86, 0x38, 0x06, 0x00, 0x00, 0xc5, 0xf8, 0x77,
    ],
};
/// Padding (`int3`) between two functions.
pub const CAVE: Site = Site {
    at: 0x55ff285,
    what: "padding for the settings code",
    stock: &[0xcc; 59],
};
/// `mov eax, 0x5200000` (Series S) and `mov ecx, 0x4000000` (Series X).
pub const UI_POOL_S: Site = Site {
    at: 0x247ad45,
    what: "UI pool size (Series S)",
    stock: &[0xb8, 0x00, 0x00, 0x20, 0x05],
};
pub const UI_POOL_X: Site = Site {
    at: 0x247ad4a,
    what: "UI pool size (Series X)",
    stock: &[0xb9, 0x00, 0x00, 0x00, 0x04],
};
/// The picker's `mov eax, 6; cmovne eax, ecx`.
pub const PICKER: Site = Site {
    at: 0x7e9421,
    what: "upscaler picker",
    stock: &[0xb8, 0x06, 0x00, 0x00, 0x00, 0x0f, 0x45, 0xc1],
};
/// FidelityFX sizing: `movzx eax, al; mov [r14+0x90], eax; test al, al; jne scaled`.
pub const SIZING: Site = Site {
    at: 0x28ef69a,
    what: "FidelityFX render size branch",
    stock: &[
        0x0f, 0xb6, 0xc0, 0x41, 0x89, 0x86, 0x90, 0x00, 0x00, 0x00, 0x84, 0xc0, 0x75, 0x0a,
    ],
};
/// `vmovss xmm0, [1.0]; jmp` (the native branch).
pub const NATIVE_LOAD: Site = Site {
    at: 0x28ef6a8,
    what: "FidelityFX native scale load",
    stock: &[0xc5, 0xfa, 0x10, 0x05, 0x28, 0x78, 0x6d, 0x03, 0xeb, 0x08],
};
/// `vmovss xmm0, [2/3]` (the scaled branch).
pub const SCALED_LOAD: Site = Site {
    at: 0x28ef6b2,
    what: "FidelityFX scaled load",
    stock: &[0xc5, 0xfa, 0x10, 0x05, 0xa2, 0xe2, 0x86, 0x03],
};
/// The title's own upscaler: `mov dword [rcx+0x90], 2/3`.
pub const OWN_SCALE: Site = Site {
    at: 0x28f1e78,
    what: "own temporal pass scale",
    stock: &[0xc7, 0x81, 0x90, 0x00, 0x00, 0x00, 0xab, 0xaa, 0x2a, 0x3f],
};

const LEGACY_UI: (u32, u32) = (3840, 2160);

/// What is asked, from the switches and the profile.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    /// `VICTORY_OUTPUT`.
    pub output: Option<(u32, u32)>,
    /// The render scale for the FidelityFX path (with DLSS serving).
    pub ffx_scale: Option<f32>,
    /// Series X: the picker returns FidelityFX.
    pub force_ffx: bool,
    /// The title's own pass's scale alone (Series X without DLSS).
    pub own_scale: Option<f32>,
    /// Why something asked is not done.
    pub refused: Vec<String>,
}

/// `WxH`: 1280..=7680 by 720..=4320, multiples of 8.
pub fn parse_output(spec: &str) -> Option<(u32, u32)> {
    let (w, h) = spec.trim().split_once(['x', 'X'])?;
    let (w, h): (u32, u32) = (w.trim().parse().ok()?, h.trim().parse().ok()?);
    ((1280..=7680).contains(&w) && (720..=4320).contains(&h) && w % 8 == 0 && h % 8 == 0)
        .then_some((w, h))
}

/// A scale of each dimension, 0.25..=1.0.
pub fn parse_scale(spec: &str) -> Option<f32> {
    spec.trim()
        .parse::<f32>()
        .ok()
        .filter(|s| (0.25..=1.0).contains(s))
}

/// The plan for `console`. `output`/`scale` are the switches' values
/// (`Err` = set but not valid); `serving` whether DLSS serves FidelityFX;
/// `dlss_scale` the DLSS mode's scale; `x_upscaler` whether Series X may
/// switch to FidelityFX (`VICTORY_X_UPSCALER` not `0`).
pub fn plan(
    console: Console,
    output: Option<Result<(u32, u32), String>>,
    scale: Option<Result<f32, String>>,
    serving: bool,
    dlss_scale: Option<f32>,
    x_upscaler: bool,
) -> Plan {
    let mut p = Plan {
        output: None,
        ffx_scale: None,
        force_ffx: false,
        own_scale: None,
        refused: Vec::new(),
    };
    match output {
        Some(Ok(size)) => p.output = Some(size),
        Some(Err(v)) => p.refused.push(format!(
            "VICTORY_OUTPUT={v}: expected WxH, 1280..7680 by 720..4320, multiples of 8"
        )),
        None => {}
    }
    let scale = match scale {
        Some(Ok(s)) => Some(s),
        Some(Err(v)) => {
            p.refused
                .push(format!("VICTORY_RENDER_SCALE={v}: expected 0.25 to 1.0"));
            None
        }
        None => None,
    };
    match console {
        Console::SeriesX if serving && x_upscaler => {
            p.force_ffx = true;
            p.ffx_scale = Some(scale.or(dlss_scale).unwrap_or(2.0 / 3.0));
        }
        Console::SeriesX => p.own_scale = scale,
        Console::SeriesS if serving => p.ffx_scale = scale,
        Console::SeriesS => {
            if scale.is_some() {
                // dgcf run res-6: at 0.5 the title's own FidelityFX gave a
                // jitter phase count of 0 and the title divided by it.
                p.refused.push("VICTORY_RENDER_SCALE on Series S needs DLSS (VICTORY_DLSS): the title's own FidelityFX crashed at 0.5".into());
            }
        }
    }
    p
}

/// Bytes of one RGBA8 surface in 64 KiB tiles (128x128 pixels each).
fn surface_bytes((w, h): (u32, u32)) -> u64 {
    u64::from(w.div_ceil(128)) * u64::from(h.div_ceil(128)) * (64 << 10)
}

/// The title's UI targets for `output`: the biggest 16:9 picture inside it
/// (trustno1-coder/VIctory-NVIDIA 33e9fed2, 0ba02ea2: 2560x1440 at a 3440x1440
/// output; 1920x1200 and 2560x1600 outputs made smaller ones than a pool
/// sized from the output and stopped at the check, +0x247af2d).
pub fn ui_targets((w, h): (u32, u32)) -> (u32, u32) {
    if u64::from(w) * 9 >= u64::from(h) * 16 {
        ((u64::from(h) * 16 / 9) as u32, h)
    } else {
        (w, (u64::from(w) * 9 / 16) as u32)
    }
}

/// The UI pool for `output`: two legacy surfaces and two targets, rounded
/// up to 2 MiB (the title's check: under 2 MB left over; VIctory-NVIDIA
/// #3774: 1920x1080 needs 82 MiB).
pub fn ui_pool_bytes(output: (u32, u32)) -> u32 {
    ((surface_bytes(LEGACY_UI) + surface_bytes(ui_targets(output))) * 2).next_multiple_of(2 << 20)
        as u32
}

/// `rel32` from the end of an instruction at `next` to `to`.
fn rel(to: usize, next: usize) -> [u8; 4] {
    ((to as i64 - next as i64) as i32).to_le_bytes()
}

/// The code in the cave: the copy's store, the three fields as Series S's
/// preset has them with `output`, `vzeroupper`, the jump back.
pub fn cave_code(output: (u32, u32)) -> Vec<u8> {
    let pair = |(w, h): (u32, u32)| (u64::from(h) << 32 | u64::from(w)).to_le_bytes();
    let mut c = Vec::with_capacity(CAVE.stock.len());
    c.extend([0xc5, 0xfe, 0x7f, 0x86, 0x38, 0x06, 0, 0]); // vmovdqu [rsi+0x638], ymm0
    c.extend([0xc6, 0x86, 0x38, 0x06, 0, 0, 0x01]); // mov byte [rsi+0x638], 1
    c.extend([0x48, 0xb8]); // mov rax, legacy size
    c.extend(pair(LEGACY_UI));
    c.extend([0x48, 0x89, 0x86, 0x3c, 0x06, 0, 0]); // mov [rsi+0x63c], rax
    c.extend([0x48, 0xb8]); // mov rax, output size
    c.extend(pair(output));
    c.extend([0x48, 0x89, 0x86, 0x54, 0x06, 0, 0]); // mov [rsi+0x654], rax
    c.extend([0xc5, 0xf8, 0x77]); // vzeroupper
    c.push(0xe9); // jmp back
    c.extend(rel(
        SETTINGS_COPY.at + SETTINGS_COPY.stock.len(),
        CAVE.at + c.len() + 4,
    ));
    c
}

/// `jmp cave` and `nop`s over the copy's last store.
pub fn settings_copy_code() -> Vec<u8> {
    let mut c = vec![0x90; SETTINGS_COPY.stock.len()];
    c[0] = 0xe9;
    c[1..5].copy_from_slice(&rel(CAVE.at, SETTINGS_COPY.at + 5));
    c
}

/// FidelityFX's quality mode nearest to `scale` (0 native, 1 quality 1.5,
/// 2 balanced 1.7, 3 performance 2.0, 4 ultra performance 3.0).
pub fn ffx_mode(scale: f32) -> u8 {
    let ratio = 1.0 / scale;
    [(0u8, 1.0f32), (1, 1.5), (2, 1.7), (3, 2.0), (4, 3.0)]
        .into_iter()
        .min_by(|a, b| (a.1 - ratio).abs().total_cmp(&(b.1 - ratio).abs()))
        .map_or(1, |m| m.0)
}

/// `mov eax, mode; mov [r14+0x90], eax; jmp scaled`.
pub fn sizing_code(scale: f32) -> Vec<u8> {
    let c = vec![
        0xb8,
        ffx_mode(scale),
        0,
        0,
        0,
        0x41,
        0x89,
        0x86,
        0x90,
        0,
        0,
        0,
        0xeb,
        0x0a,
    ];
    debug_assert_eq!(SIZING.at + c.len() + 0x0a, SCALED_LOAD.at);
    c
}

/// The native load with `scale` in its operand (the literal the scaled load
/// reads; the native branch is no longer reached).
pub fn native_load_code(scale: f32) -> Vec<u8> {
    let mut c = NATIVE_LOAD.stock.to_vec();
    c[4..8].copy_from_slice(&scale.to_le_bytes());
    c
}

/// The scaled load reading [`native_load_code`]'s literal.
pub fn scaled_load_code() -> Vec<u8> {
    let mut c = SCALED_LOAD.stock.to_vec();
    c[4..8].copy_from_slice(&rel(NATIVE_LOAD.at + 4, SCALED_LOAD.at + 8));
    c
}

pub fn own_scale_code(scale: f32) -> Vec<u8> {
    let mut c = OWN_SCALE.stock[..6].to_vec();
    c.extend(scale.to_le_bytes());
    c
}

/// Every write `plan` needs: the site and its new bytes.
pub fn writes(plan: &Plan) -> Vec<(&'static Site, Vec<u8>)> {
    let mut w: Vec<(&'static Site, Vec<u8>)> = Vec::new();
    if let Some(output) = plan.output {
        let pool = ui_pool_bytes(output).to_le_bytes();
        w.push((&CAVE, cave_code(output)));
        w.push((&SETTINGS_COPY, settings_copy_code()));
        w.push((&UI_POOL_S, [&[0xb8][..], &pool].concat()));
        w.push((&UI_POOL_X, [&[0xb9][..], &pool].concat()));
    }
    if plan.force_ffx {
        w.push((&PICKER, vec![0xb8, 7, 0, 0, 0, 0x90, 0x90, 0x90]));
    }
    if let Some(s) = plan.ffx_scale {
        w.push((&SIZING, sizing_code(s)));
        w.push((&NATIVE_LOAD, native_load_code(s)));
        w.push((&SCALED_LOAD, scaled_load_code()));
        w.push((&OWN_SCALE, own_scale_code(s)));
    }
    if let Some(s) = plan.own_scale {
        w.push((&OWN_SCALE, own_scale_code(s)));
    }
    w
}

/// The heap tables (+0x6186250, 0x50 bytes each: a total, then nine heap
/// sizes; Series S's first, then Series X's). Heap 2 holds the scene's
/// render targets (trustno1 heap_budget.rs): a bigger scene or output than
/// the profile's stops the title at its out-of-memory break (+0x2219650,
/// from +0x4fac413; run resA1, Series S at 3840x2160).
pub const HEAP_TOTAL_S: Site = Site {
    at: 0x6186250,
    what: "heap table total (Series S)",
    stock: &[0, 0, 0xc0, 0x17, 0x02, 0, 0, 0],
};
pub const HEAP2_S: Site = Site {
    at: 0x6186268,
    what: "render-target heap (Series S)",
    stock: &[0, 0, 0xd0, 0x4f, 0, 0, 0, 0],
};
pub const HEAP_TOTAL_X: Site = Site {
    at: 0x61862a0,
    what: "heap table total (Series X)",
    stock: &[0, 0, 0, 0x40, 0x03, 0, 0, 0],
};
pub const HEAP2_X: Site = Site {
    at: 0x61862b8,
    what: "render-target heap (Series X)",
    stock: &[0, 0, 0x70, 0x89, 0, 0, 0, 0],
};

/// `VICTORY_RT_HEAP_MB=<MB>`: heap 2 of `console`'s table that size (more
/// than stock, at most 24 GB), its total grown by as much.
pub fn heap_writes(console: Console, mb: u64) -> Vec<(&'static Site, Vec<u8>)> {
    let (total, heap) = match console {
        Console::SeriesS => (&HEAP_TOTAL_S, &HEAP2_S),
        Console::SeriesX => (&HEAP_TOTAL_X, &HEAP2_X),
    };
    let q = |s: &Site| u64::from_le_bytes(s.stock.try_into().unwrap_or([0; 8]));
    let bytes = mb << 20;
    if bytes <= q(heap) || mb > 24 * 1024 {
        return Vec::new();
    }
    vec![
        (heap, bytes.to_le_bytes().to_vec()),
        (total, (q(total) + bytes - q(heap)).to_le_bytes().to_vec()),
    ]
}

/// The scene pool's unit counts (64 KiB units): `mov eax, <Series S>; mov
/// esi, <Series X>` (+0x1d488ac; the reservation at +0x5eb2780, its check's
/// `int3` at +0x2473e88). The per-unit array in the title's data is sized
/// for the Series X count, so Series S may grow up to it without moving the
/// array (trustno1 heap_budget.rs moves it for more than that on Series X).
pub const SCENE_POOL: Site = Site {
    at: 0x1d488ac,
    what: "scene pool unit counts",
    stock: &[0xb8, 0x90, 0x12, 0x00, 0x00, 0xbe, 0x60, 0x2c, 0x00, 0x00],
};
const POOL_UNITS_S: u32 = 0x1290;
const POOL_UNITS_X: u32 = 0x2c60;

/// `VICTORY_SCENE_POOL_MB=<MB>` on Series S: its pool that size (more than
/// the stock 297 MB, at most the Series X's 710 MB). Nothing on Series X.
pub fn scene_pool_writes(console: Console, mb: u32) -> Vec<(&'static Site, Vec<u8>)> {
    let units = mb.saturating_mul(16);
    if console != Console::SeriesS || units <= POOL_UNITS_S || units > POOL_UNITS_X {
        return Vec::new();
    }
    let mut c = SCENE_POOL.stock.to_vec();
    c[1..5].copy_from_slice(&units.to_le_bytes());
    vec![(&SCENE_POOL, c)]
}

/// The budgets a size bigger than the profile's own needs, if the switches
/// do not name them: (render-target heap MB, scene pool MB). Series S asked
/// for more than its 1280x720 scene or 1920x1080 output gets the Series X's
/// (2199 MB, 710 MB), whose stock 2560x1440 scene and 3840x2160 output fit
/// them; beyond that the switches must say (`false`: beyond).
pub fn auto_budget(
    console: Console,
    out: (u32, u32),
    render: (u32, u32),
) -> Option<(u64, u32, bool)> {
    let px = |(w, h): (u32, u32)| u64::from(w) * u64::from(h);
    if console != Console::SeriesS || (px(out) <= px((1920, 1080)) && px(render) <= px((1280, 720)))
    {
        return None;
    }
    let within = px(out) <= px((3840, 2160)) && px(render) <= px((2560, 1440));
    Some((
        u64::from_le_bytes(HEAP2_X.stock.try_into().unwrap_or([0; 8])) >> 20,
        POOL_UNITS_X / 16,
        within,
    ))
}

/// The output and render sizes `plan` gives on `console` (the stock output
/// if none is asked: 1920x1080 on Series S, 3840x2160 on Series X).
pub fn sizes(console: Console, plan: &Plan) -> ((u32, u32), (u32, u32)) {
    let out = plan.output.unwrap_or(match console {
        Console::SeriesS => (1920, 1080),
        Console::SeriesX => (3840, 2160),
    });
    let scale = plan.ffx_scale.or(plan.own_scale).unwrap_or(2.0 / 3.0);
    (
        out,
        ((out.0 as f32 * scale) as u32, (out.1 as f32 * scale) as u32),
    )
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.trim().is_empty())
}

/// Applies what the switches ask for to the title image of `size` bytes at
/// `base` (`hash`: the original file's BLAKE3, hex); one line to the log
/// and standard output. Call after the console is set and DLSS prepared,
/// before the title's code runs.
pub fn apply(base: usize, size: usize, hash: &str) {
    let output = env("VICTORY_OUTPUT").map(|v| parse_output(&v).ok_or(v));
    let scale = env("VICTORY_RENDER_SCALE").map(|v| parse_scale(&v).ok_or(v));
    #[cfg(all(windows, feature = "nvidia"))]
    let (serving, dlss_scale) = (
        crate::modules::dlss::serving(),
        victory_gpu::streamline::mode().map(|m| 1.0 / m.ratio()),
    );
    #[cfg(not(all(windows, feature = "nvidia")))]
    let (serving, dlss_scale) = (false, None);
    let x_upscaler = env("VICTORY_X_UPSCALER").is_none_or(|v| v.trim() != "0");
    let console = crate::console::current();
    let plan = plan(console, output, scale, serving, dlss_scale, x_upscaler);
    for why in &plan.refused {
        tracing::warn!("resolution: {why}");
        println!("resolution     refused: {why}");
    }
    let mut writes = writes(&plan);
    let (out, render) = sizes(console, &plan);
    let auto = (!writes.is_empty())
        .then(|| auto_budget(console, out, render))
        .flatten();
    if let Some((heap_mb, pool_mb, within)) = auto {
        if !within {
            tracing::warn!(
                "resolution: bigger than the Series X's 2560x1440 scene / 3840x2160 output; its budgets may not fit (VICTORY_RT_HEAP_MB, VICTORY_SCENE_POOL_MB)"
            );
        }
        tracing::info!(
            heap_mb,
            pool_mb,
            "resolution: Series S budgets for the bigger size (unless the switches name them)"
        );
    }
    let mut budget = String::new();
    match env("VICTORY_RT_HEAP_MB") {
        Some(v) => {
            let heap = v
                .trim()
                .parse::<u64>()
                .map(|mb| heap_writes(console, mb))
                .unwrap_or_default();
            if heap.is_empty() {
                tracing::warn!(
                    value = v,
                    "resolution: VICTORY_RT_HEAP_MB wants MB above the profile's stock heap 2 (S 1277, X 2199), at most 24576"
                );
            } else {
                budget += &format!("; render-target heap {} MB", v.trim());
            }
            writes.extend(heap);
        }
        None => {
            if let Some((mb, _, _)) = auto {
                writes.extend(heap_writes(console, mb));
                budget += &format!("; render-target heap {mb} MB");
            }
        }
    }
    match env("VICTORY_SCENE_POOL_MB") {
        Some(v) => {
            let pool = v
                .trim()
                .parse::<u32>()
                .map(|mb| scene_pool_writes(console, mb))
                .unwrap_or_default();
            if pool.is_empty() {
                tracing::warn!(
                    value = v,
                    "resolution: VICTORY_SCENE_POOL_MB is for Series S, above its stock 297 MB, at most 710"
                );
            } else {
                budget += &format!("; scene pool {} MB", v.trim());
            }
            writes.extend(pool);
        }
        None => {
            if let Some((_, mb, _)) = auto {
                writes.extend(scene_pool_writes(console, mb));
                budget += &format!("; scene pool {mb} MB");
            }
        }
    }
    if writes.is_empty() {
        return;
    }
    if !hash.starts_with(BUILD) {
        tracing::warn!(
            hash,
            "resolution: not the build whose places are known; nothing changed"
        );
        println!("resolution     not changed: unknown build");
        return;
    }
    // All compared before any is written.
    for (site, code) in &writes {
        let ok = site
            .at
            .checked_add(site.stock.len())
            .is_some_and(|end| end <= size)
            && code.len() <= site.stock.len();
        // SAFETY: inside the mapped image (checked first).
        let there = ok.then(|| unsafe {
            std::slice::from_raw_parts((base + site.at) as *const u8, site.stock.len())
        });
        if there != Some(site.stock) {
            tracing::warn!(
                at = format_args!("{:#x}", site.at),
                what = site.what,
                "resolution: the title's bytes there are not the expected ones; nothing changed"
            );
            println!(
                "resolution     not changed: {} at +{:#x} differs",
                site.what, site.at
            );
            return;
        }
    }
    for (site, code) in &writes {
        if crate::runtime::write_image(base + site.at, code).is_none() {
            tracing::warn!(
                at = format_args!("{:#x}", site.at),
                what = site.what,
                "resolution: the page could not be made writable"
            );
        }
    }
    let upscaler = if plan.force_ffx || (console == Console::SeriesS && serving) {
        "FidelityFX path, served by DLSS"
    } else if console == Console::SeriesS {
        "FidelityFX path (the title's own)"
    } else {
        "the title's own temporal pass"
    };
    tracing::info!(
        console = console.name(),
        output = format_args!("{}x{}", out.0, out.1),
        render = format_args!("{}x{}", render.0, render.1),
        asked_output = ?plan.output,
        ffx_scale = ?plan.ffx_scale,
        own_scale = ?plan.own_scale,
        upscaler,
        places = writes.len(),
        budget = budget.trim_start_matches("; "),
        "resolution: title patched"
    );
    println!(
        "resolution     {}x{} -> {}x{} ({upscaler}; {} places{budget})",
        render.0,
        render.1,
        out.0,
        out.1,
        writes.len()
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switches_parse() {
        assert_eq!(parse_output("3840x2160"), Some((3840, 2160)));
        assert_eq!(parse_output(" 2560X1440 "), Some((2560, 1440)));
        assert_eq!(parse_output("1600x900"), None);
        assert_eq!(parse_output("1600x904"), Some((1600, 904)));
        assert_eq!(parse_output("1080p"), None);
        assert_eq!(parse_output("640x480"), None);
        assert_eq!(parse_scale("0.5"), Some(0.5));
        assert_eq!(parse_scale("1"), Some(1.0));
        assert_eq!(parse_scale("0.2"), None);
        assert_eq!(parse_scale("1.5"), None);
    }

    /// The stock pools are the formula's: Series S (1080p targets and the
    /// legacy surfaces) 0x5200000, a 1440p output 0x5e00000 (as trustno1's
    /// test), Series X's two 4K targets alone 64 MiB.
    #[test]
    fn ui_pool_sizes() {
        assert_eq!(ui_pool_bytes((1920, 1080)), 0x520_0000);
        assert_eq!(ui_pool_bytes((2560, 1440)), 0x5e0_0000);
        assert_eq!(ui_pool_bytes((3840, 2160)), 0x800_0000);
        // VIctory-NVIDIA #3774: 1920x1080 82 MiB; other shapes: 16:9 targets.
        assert_eq!(ui_pool_bytes((1920, 1080)), 82 << 20);
        assert_eq!(ui_targets((3440, 1440)), (2560, 1440));
        assert_eq!(ui_targets((1920, 1200)), (1920, 1080));
        assert_eq!(ui_targets((2560, 1600)), (2560, 1440));
        assert_eq!(ui_pool_bytes((3440, 1440)), 0x5e0_0000);
        assert_eq!(
            (surface_bytes((3840, 2160)) * 2).next_multiple_of(2 << 20),
            0x400_0000
        );
    }

    #[test]
    fn the_cave_returns_after_the_copy() {
        let c = cave_code((3840, 2160));
        assert!(c.len() <= CAVE.stock.len());
        let back = i32::from_le_bytes(c[c.len() - 4..].try_into().unwrap());
        assert_eq!(
            (CAVE.at + c.len()) as i64 + i64::from(back),
            (SETTINGS_COPY.at + SETTINGS_COPY.stock.len()) as i64
        );
        assert_eq!(
            c[17..25],
            (2160u64 << 32 | 3840).to_le_bytes(),
            "legacy UI size"
        );
        assert_eq!(
            c[34..42],
            (2160u64 << 32 | 3840).to_le_bytes(),
            "output size"
        );
        let j = settings_copy_code();
        assert_eq!(j.len(), SETTINGS_COPY.stock.len());
        let to = i32::from_le_bytes(j[1..5].try_into().unwrap());
        assert_eq!(
            (SETTINGS_COPY.at + 5) as i64 + i64::from(to),
            CAVE.at as i64
        );
    }

    #[test]
    fn the_scaled_load_reads_the_literal() {
        let s = sizing_code(0.5);
        assert_eq!(s.len(), SIZING.stock.len());
        assert_eq!(s[1], 3);
        assert_eq!(SIZING.at + 12 + 2 + s[13] as usize, SCALED_LOAD.at);
        let l = scaled_load_code();
        let disp = i32::from_le_bytes(l[4..8].try_into().unwrap());
        assert_eq!(
            (SCALED_LOAD.at + 8) as i64 + i64::from(disp),
            (NATIVE_LOAD.at + 4) as i64
        );
        assert_eq!(native_load_code(0.5)[4..8], 0.5f32.to_le_bytes());
        assert_eq!(OWN_SCALE.stock[6..], (2.0f32 / 3.0).to_le_bytes());
        assert_eq!(own_scale_code(1.0)[6..], 1.0f32.to_le_bytes());
    }

    #[test]
    fn ffx_modes() {
        assert_eq!(ffx_mode(1.0), 0);
        assert_eq!(ffx_mode(2.0 / 3.0), 1);
        assert_eq!(ffx_mode(0.58), 2);
        assert_eq!(ffx_mode(0.5), 3);
        assert_eq!(ffx_mode(1.0 / 3.0), 4);
    }

    #[test]
    fn plans() {
        use Console::*;
        // Series S, DLSS: output alone keeps 2/3.
        let p = plan(
            SeriesS,
            Some(Ok((3840, 2160))),
            None,
            true,
            Some(2.0 / 3.0),
            true,
        );
        assert_eq!(
            (p.output, p.ffx_scale, p.force_ffx),
            (Some((3840, 2160)), None, false)
        );
        assert_eq!(sizes(SeriesS, &p), ((3840, 2160), (2560, 1440)));
        assert_eq!(writes(&p).len(), 4);
        // Series S, DLSS, a scale.
        let p = plan(
            SeriesS,
            Some(Ok((3840, 2160))),
            Some(Ok(0.5)),
            true,
            Some(0.5),
            true,
        );
        assert_eq!(sizes(SeriesS, &p), ((3840, 2160), (1920, 1080)));
        assert_eq!(writes(&p).len(), 8);
        // Series S without DLSS: the scale is refused.
        let p = plan(SeriesS, None, Some(Ok(0.5)), false, None, true);
        assert_eq!((p.ffx_scale, p.refused.len()), (None, 1));
        assert!(writes(&p).is_empty());
        // Series X with DLSS: FidelityFX at the DLSS mode's scale.
        let p = plan(SeriesX, None, None, true, Some(0.5), true);
        assert!(p.force_ffx);
        assert_eq!(sizes(SeriesX, &p), ((3840, 2160), (1920, 1080)));
        assert_eq!(writes(&p).len(), 5);
        // ... not with VICTORY_X_UPSCALER=0; without DLSS the own pass's scale.
        assert!(!plan(SeriesX, None, None, true, Some(0.5), false).force_ffx);
        let p = plan(
            SeriesX,
            Some(Ok((2560, 1440))),
            Some(Ok(0.75)),
            false,
            None,
            true,
        );
        assert_eq!((p.own_scale, p.ffx_scale), (Some(0.75), None));
        assert_eq!(sizes(SeriesX, &p), ((2560, 1440), (1920, 1080)));
        // Bad values are said.
        let p = plan(
            SeriesS,
            Some(Err("1080p".into())),
            Some(Err("2".into())),
            true,
            None,
            true,
        );
        assert_eq!(p.refused.len(), 2);
        assert!(writes(&p).is_empty());
    }

    #[test]
    fn heap_tables() {
        let q = |s: &Site| u64::from_le_bytes(s.stock.try_into().unwrap());
        assert_eq!((q(&HEAP_TOTAL_S) >> 20, q(&HEAP2_S) >> 20), (8572, 1277));
        assert_eq!((q(&HEAP_TOTAL_X) >> 20, q(&HEAP2_X) >> 20), (13312, 2199));
        let w = heap_writes(Console::SeriesS, 6144);
        assert_eq!(
            u64::from_le_bytes(w[0].1[..].try_into().unwrap()) >> 20,
            6144
        );
        assert_eq!(
            u64::from_le_bytes(w[1].1[..].try_into().unwrap()) >> 20,
            8572 + 6144 - 1277
        );
        assert!(heap_writes(Console::SeriesX, 2000).is_empty());
    }

    #[test]
    fn series_s_budgets() {
        use Console::*;
        // Stock sizes: nothing; 4K output or a bigger scene: the Series X's.
        assert_eq!(auto_budget(SeriesS, (1920, 1080), (1280, 720)), None);
        assert_eq!(
            auto_budget(SeriesS, (3840, 2160), (2560, 1440)),
            Some((2199, 710, true))
        );
        assert_eq!(
            auto_budget(SeriesS, (3840, 2160), (1280, 720)),
            Some((2199, 710, true))
        );
        assert_eq!(
            auto_budget(SeriesS, (3840, 2160), (3840, 2160)),
            Some((2199, 710, false))
        );
        assert_eq!(auto_budget(SeriesX, (3840, 2160), (2560, 1440)), None);
        // The pool: Series S only, up to the Series X's count.
        let w = scene_pool_writes(SeriesS, 710);
        assert_eq!(w[0].1, [0xb8, 0x60, 0x2c, 0, 0, 0xbe, 0x60, 0x2c, 0, 0]);
        assert!(scene_pool_writes(SeriesS, 711).is_empty());
        assert!(scene_pool_writes(SeriesS, 297).is_empty());
        assert!(scene_pool_writes(SeriesX, 710).is_empty());
    }

    /// Two writes never overlap (the scaled load reads inside the native
    /// load's bytes, which stay at their length).
    #[test]
    fn writes_fit_their_sites() {
        let p = plan(
            Console::SeriesX,
            Some(Ok((3840, 2160))),
            Some(Ok(0.5)),
            true,
            None,
            true,
        );
        for (site, code) in writes(&p) {
            assert!(code.len() <= site.stock.len(), "{}", site.what);
        }
    }
}
