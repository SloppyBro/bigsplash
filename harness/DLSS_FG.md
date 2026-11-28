# DLSS_FG: DLSS Super Resolution and Frame Generation as an optional play mode

Owner: lane "dlss", 2026-11-26. Branch local/dlss (worktree ext/vg6-dlss), base local/cgbase.
Low priority, OFF by default, never used for verification runs. Tags as in RENDER_MODEL.md:
**[K: source]** known, **[I]** inferred, **[U]** unknown.

## 0. Summary

- The title has no TAA upscaler of its own in the cgbase frames: it upscales through **AMD FidelityFX (FSR 4)**,
  called through the FFX API exported by `amd_fidelityfx_loader_xbox.dll` (five functions: ffxCreateContext,
  ffxDestroyContext, ffxConfigure, ffxQuery, ffxDispatch). The FSR 4 passes are console-native programs (FSPX)
  that cgbase translates: 20 dispatches between the scene composite and the 1080p blit on Series S.
- So DLSS SR does not have to find or patch a shader pass. Our layer serves the loader DLL's five exports (as
  DexNom did for FSR 4 on PC) and turns the title's `ffxDispatchDescUpscale` into a DLSS evaluate. That
  description carries every DLSS input: colour, depth, motion vectors, exposure, reactive mask, output, jitter,
  motion-vector scale, render and output sizes, pre-exposure, reset, near/far/FOV and the create flags (HDR,
  inverted depth, auto exposure).
- Frame Generation (DLSS-G 2x) goes through Streamline in manual-hooking mode: our presenter's swap chain is made
  through the Streamline proxy factory; depth and motion vectors are tagged at the FFX dispatch; HUD-less colour
  and UI come from the console's two presented planes (Series S); Reflex markers and sleep sit at the title's
  Present and our host Present.
- Switches: `VICTORY_DLSS=quality|balanced|performance|dlaa`, `VICTORY_FRAMEGEN=1` (turns Reflex on; FG
  requires it). SDK path: `VICTORY_STREAMLINE_DIR` (runtime only; nothing from the SDK is needed to build).
  With neither switch set nothing below runs and the build behaves as cgbase.

## 1. Where the title upscales (evidence)

| Fact | Value | Tag |
|---|---|---|
| Upscaler | FSR 4 via the FFX API; title DLLs `amd_fidelityfx_loader_xbox.dll` (imported) and `amd_fidelityfx_upscaler_xbox.dll` (loaded by the title) | [K: vg6_gs_window1.log "title dll", "FFX FSR4 ACO ... FFX_FSR4_PASS_3..26, SPD_AUTOEXPOSURE, RCAS"] |
| Its passes in the frame | 20 one-dispatch passes with no table output, programs unnamed (FSPX natives), #9252-#9290 of gs_window, after `PS_CompositeIndirectDrawBlend` (#9250, writes the 1280x720 HDR scene r41075) and before `PS_BlitColourAndDepth` (#9305, writes 1920x1080 r41413) | [K: CGA gs_window ledger.tsv] [I: that they are FSR 4] |
| No title TAA in these frames | `CS_TAA2_Resolve`, `CS_TAA2_PrepareFrameStats`, `PS_TAA2_SpatialUpscale*` absent in gs_window/intro/cell (they exist in the title and ran on the old base at 2560x1440) | [K: CGA ledger.txt "absent"] [K: RENDER_MODEL 10] |
| Series S sizes | render 1280x720 -> FFX output 1920x1080 (HDR, f10) -> bloom, exposure, tonemap `PS_CompositeNMB` at 1920x1080 -> `PS_BlitDiffuse` to the 3840x2160 plane | [K: CGA gs_window] |
| Series X sizes | render 2560x1440 -> 3840x2160 | [K: DexNom README] [I: FFX output is 2160p] |
| Create flags | 0x29 = HDR + inverted depth + auto exposure; max render 1280x720, max output 1920x1080 (Series S) | [I: DexNom unit test "the title's chain"] |
| Motion vectors | FFX convention: pixel MV = mv * motionVectorScale, pointing to the previous frame; dense (camera + objects); render resolution unless flag 0x2 | [K: ffx_upscale.h] |
| Motion-vector sources in the frame | skinning velocity passes, `CS_CombineVelocityTextures` (#8962), `PS_AlphaVelocityDepthResolve` (#9096) | [K: CGA gs_window] |

Prior art: DexNom (ext/dexnom, commit ab34a8b) serves the same five exports with the PC FSR 4 DLL; the GPU side
is upstream VIctory 0b35b7f `victory-gpu/src/external.rs` (host device, a title texture's host copy in a given
state, recording into the host list behind a title list). Both read [K: code].

## 2. DLSS Super Resolution

**Interception.** Module `fidelityfx_dlss` in victory-hle serves `amd_fidelityfx_loader_xbox.dll` only when
`VICTORY_DLSS` is set AND Streamline loaded AND `slIsFeatureSupported(DLSS)` passed; otherwise it is not in the
registry and the title's own FSR 4 runs exactly as on cgbase. Because the module replaces the whole DLL, it
answers everything the title asks:
- `ffxQuery`: jitter phase count and jitter offset (FFX's own formulas: phases = 8 * (display/render)^2,
  offset = Halton(2,3) of (index mod phases)+1, minus 0.5), upscale ratio and render size from a quality mode
  (DLSS ratios when `VICTORY_DLSS` says so, else FFX's), versions/provider ("DLSS via Streamline"), memory
  usage (0). Unknown query types are logged once and refused.
- `ffxConfigure`: key-values accepted and ignored (FSR tuning knobs).
- `ffxCreateContext`: keeps the create description (flags, max sizes) and a viewport id; other effects
  (frame generation 0x2xxxx) are refused, as on DexNom.
- `ffxDispatch` (0x10001): maps fields to DLSS (table below) and records `slEvaluateFeature(kFeatureDLSS)` into
  the host list behind the title's command list.

| FFX field | DLSS / Streamline | Note |
|---|---|---|
| color, depth, motionVectors, output | tags ScalingInputColor, Depth, MotionVectors, ScalingOutputColor (eOnlyValidNow, the title list) | host copies via `external::host_texture` in SRV/UAV states; output marked card-written afterwards |
| exposure (optional) / flag AUTO_EXPOSURE | tag Exposure, or `DLSSOptions.useAutoExposure` | title sets auto exposure [I] |
| reactive / transparencyAndComposition | not used by default (`VICTORY_DLSS_REACTIVE=1` tags reactive as BiasCurrentColorHint) | semantics close, not equal |
| jitterOffset (pixels) | `Constants.jitterOffset` | sign convention [U]: `VICTORY_DLSS_JITTER=flipx,flipy` for the first run |
| motionVectorScale | `Constants.mvecScale = scale / renderSize` | SL wants MVs normalised to [-1,1] of the render size |
| flags DEPTH_INVERTED, HDR, JITTER_CANCELLATION, DISPLAY_RES_MV | depthInverted, colorBuffersHDR, motionVectorsJittered, extent of the MV tag | |
| renderSize / upscaleSize | tag extents; `DLSSOptions.outputWidth/Height` | output = the title's upscale size |
| preExposure, reset | `DLSSOptions.preExposure`, `Constants.reset` | |
| cameraNear/Far/FovAngleVertical | Constants near/far/FOV, aspect = render w/h; cameraViewToClip built from them; clipToPrevClip = identity; cameraMotionIncluded = true | FFX gives no matrices; DLSS SR does not need them [I] |
| sharpening | ignored | DLSS sharpening is deprecated |

**Output resolution.** DLSS writes the title's own output texture, so the size is the title's: 1920x1080 on
Series S, 3840x2160 on Series X [I]. The rest of the post chain (bloom, exposure, tonemap at 1080p, UI and the
2160p plane) is unchanged. The ratio is the title's (1.5x on both profiles, which equals DLSS Quality). The
`VICTORY_DLSS` mode picks the DLSS model/preset and, IF the title asks FFX for a render size from a quality mode,
the size we answer: performance 2.0x, balanced 1.72x, quality 1.5x, dlaa 1.0x. Whether the title asks or uses
fixed sizes is [U] (the module logs every query once).

**Thin lists (cgbase default).** The title calls ffxDispatch while recording; with VICTORY_THIN the host list
does not exist yet. `external::record` therefore puts an EXTERNAL op into the list's word stream (a boxed
closure, run in order by the translating thread on the back list). The FFX description is copied at the call.

**Cost.** DLSS SR at 1080p output costs well under 1 ms on the 4080 SUPER [I: NVIDIA tables]; the FSR 4 passes
it replaces are 20 translated ML dispatches whose card time on cgbase is [U] (per-command card times exist only
for recp). DLSS SR helps where the GPU is the limit; on the Series S profile the frame is CPU/submission-bound
(RENDER_MODEL), so expect image quality first and speed second.

## 3. Frame Generation (DLSS-G) and Reflex

Hardware: the RTX 4080 SUPER (Ada) supports DLSS Frame Generation at **2x** only (`numFramesToGenerate = 1`).
Multi frame generation (3x/4x) and dynamic MFG need RTX 50-series (Blackwell); we read
`DLSSGState.numFramesToGenerateMax` and log it. Requires Windows hardware-accelerated GPU scheduling (HAGS); we
only report if it is off (no system changes).

**Initialisation (only with VICTORY_FRAMEGEN=1).**
1. `slInit` with `eUseManualHooking`, features DLSS, DLSS_G, Reflex (PCL is implicit), plugins from
   `VICTORY_STREAMLINE_DIR`, logs to the run's log folder; BEFORE our host device and queue exist
   (`host::host()` calls `streamline::early()` first).
2. After `D3D12CreateDevice`: `slSetD3DDevice(native)`; with FG, `slUpgradeInterface(&device)` and the host
   queue is made through the proxy device (`eID3D12Device_CreateCommandQueue` is a mandatory hook). Everything
   else keeps the native device.
3. Presenter: `slUpgradeInterface(&factory)` before `CreateSwapChainForHwnd`; the proxy swap chain is used for
   GetCurrentBackBufferIndex, GetBuffer, ResizeBuffers and Present (all hooked). Buffer count 3 with FG.
   Present(0, 0) (FG must own pacing; vsync is DWM's in a window).

**Per frame N** (N = the title's present count, the same index for every call of the frame):
| Point | Call | Where in our layer |
|---|---|---|
| title Present(N-1) returns | `slGetNewFrameToken(N)`, `slReflexSleep(N)`, marker SimulationStart(N) | queue.rs `present`, end |
| first title submission after it | SimulationEnd(N), RenderSubmitStart(N) | queue.rs execute |
| title Present(N) entered | RenderSubmitEnd(N) | queue.rs `present`, start |
| ffxDispatch of frame N | `slSetConstants(N)`, DLSS evaluate; tags Depth + MotionVectors (eOnlyValidNow, title list) for FG too | fidelityfx module (frame index taken at the call: presented + 1) |
| host present of frame N | tags HUDLessColor = base plane, UIColorAndAlpha = overlay plane (eOnlyValidNow, our copy list); `slDLSSGSetOptions`; PresentStart(N), proxy Present, PresentEnd(N) | host.rs `present_planes` (behind line thread) |

**UI handling.** Series S presents two planes and our composer already blends `ui.rgb + scene.rgb * (1 -
ui.a)`, which is exactly DLSS-G's UI formula (premultiplied). So HUD-less = the scene plane, UI = the interface
plane, both at back-buffer size (the composer's target). DLSS-G interpolates the scene and re-composes the UI
without warping it. Series X presents one plane [I]: no HUD-less input, so the HUD is interpolated with the scene
(text can wobble) unless a HUD-less copy is taken before the UI passes (later work).

**When FG must be off.** Frames without an FFX dispatch (menus, loading, Bink videos, pause) get mode eOff and
null tags; FG turns back on after 3 consecutive frames that had one. Resizes go through the proxy with FG off for
that frame. HDR: DLSS-G does not take FP16 back buffers; the two-plane path presents R8G8B8A8 [K: host.rs], a
single FP16 plane would leave FG off (logged).

**Latency at a ~20 fps base (honest numbers).** Base frame 50 ms. FG shows ~40 fps but input is sampled at 20.
It holds each real frame back to place the generated one in between: about +0.5 to +1 base frame (25-50 ms) plus
its cost (about 1.4 ms at 1080p, 2.8 ms at 4K on a 4090 class card; the 4080 SUPER is somewhat slower). Reflex
recovers queue latency; our layer queues up to two frames late, so Reflex may win back a good part of the added
delay [I]. NVIDIA advises a base of 40-60 fps for FG; at 20 fps the motion looks smoother but the game feels
like ~15-18 fps, and fast motion shows interpolation artefacts. Worth it once the base reaches ~25-30 fps.

## 4. Switches

| Env | Values | Effect |
|---|---|---|
| VICTORY_DLSS | quality, balanced, performance, dlaa (unset = off) | DLSS SR replaces the title's FSR 4 |
| VICTORY_FRAMEGEN | 1 | DLSS-G 2x + Reflex low latency. Implies DLSS SR (quality if VICTORY_DLSS is unset): FG takes depth and motion vectors from the FFX dispatch, which is then ours |
| VICTORY_STREAMLINE_DIR | folder with sl.interposer.dll and plugins (ext/sdk/streamline-v2.14.16/bin/x64) | required for either switch; checked for NVIDIA's signature before load |
| VICTORY_DLSS_JITTER | flipx, flipy, flipxy | jitter sign for the first run |
| VICTORY_DLSS_REACTIVE | 1 | tag FFX reactive as BiasCurrentColorHint |
| VICTORY_STREAMLINE_LOG | 0/1/2 | Streamline log level (default 1, to file) |

## 5. Verification plan

Offline (done in this lane): diag build, crate tests (struct sizes/offsets against the SL and FFX headers,
FFX jitter/ratio maths, the FFX->SL field mapping, switch parsing, module absent when off), laptop gate
(0 translations changed). One confirming game run, when the lead decides: Series S intro, `VICTORY_DLSS=quality`
first (log: FFX queries seen, first evaluate, DLSS result codes; picture: no shimmer on static edges, else flip
jitter), then `VICTORY_FRAMEGEN=1` (log: DLSSGState status, numFramesActuallyPresented, Reflex state).

## 6. Implementation (local/dlss)

Cargo feature `nvidia` (victory-gpu, victory-hle; default ON in apps/victory, inert without the switches).
- `victory-gpu/src/streamline.rs`: runtime loader of `sl.interposer.dll` (Authenticode check, own folder only,
  no OTA downloads), Rust mirrors of the 2.14.16 structures (size/offset tests), `slInit` manual hooking,
  device/queue/factory proxies, frame tokens, PCL markers, Reflex sleep, DLSS evaluate, DLSS-G tags and on/off,
  DLSS-G state line in the log every power-of-two frame >= 256.
- `victory-gpu/src/external.rs`: upstream 0b35b7f's helpers (host device, host texture in a state, input upload,
  record into the host list, output marked card-written) + `on_list`, which defers into the thin stream.
- `list/thin.rs`: op EXTERNAL (a boxed job run in order on the back list; dropped if the recording is abandoned).
- `host.rs`: `streamline::early()` before the device, queue via the proxy device, swap chain via the proxy
  factory (3 buffers with FG), tags + markers around Present, FG off before ResizeBuffers.
- `queue.rs`: RenderSubmitStart/End and SimulationStart/End markers, Reflex sleep at the end of the title's Present.
- `victory-hle/src/modules/dlss.rs`: the five FFX exports; in the registry only when `prepare()` (called from
  run.rs before anything asks the registry) found DLSS working.
- Known gaps [U]: jitter sign; whether the title queries render sizes; whether DLSS takes the host copies'
  formats (depth is R32G8X24 typeless on Series S); a recording the title abandons leaks its boxed job;
  FG never seen running. All of it needs the one confirming run.

Offline verification of 9cbb3188 (2026-11-26): diag build OK (feature on, the default); `--no-default-features`
check OK; clippy clean on the new files; 14 new tests pass (structure layouts against the 2.14.16 headers, FFX
jitter/ratios, query answers, contexts, mode fitting, FG on/off streak, projection inverse, constant mapping).
Crate tests on WARP: 408 pass, 4 fail; 3 fail identically with the feature off (base cgbase on WARP), 1
(`keep_targets`) is a parallel-run flake that passes alone. Laptop gate PASS with exactly c4efd546's own verdict
(0 translations changed vs cgbase; the "1 changed / 3 gained" line is vs the older baseline 01e44d3 and identical).

Play (after a confirming run): `VICTORY_STREAMLINE_DIR=%USERPROFILE%\gta\ext\sdk\streamline-v2.14.16\bin\x64`
plus `VICTORY_DLSS=quality` (and `VICTORY_FRAMEGEN=1`).

## 7. After trustno1 (local/dlss fd777644, 2026-11-27)

Ported from trustno1-coder/VIctory-NVIDIA (ext/trustno1 origin/main), commit message has the SHAs:
- FG tags move to the present: depth/MV of the latest upscaling submitted since the last present, eValidUntilPresent,
  constants of that frame, own viewport; null tags on frames without an upscaling.
- Live amount: `VICTORY_FRAMEGEN_X=2..6` (default 2; clamped to the card's max, 2x on the 4080 SUPER), Ctrl+Alt+G
  cycles off/2/3/4, `VICTORY_FRAMEGEN_CYCLE=<presents>` for unattended checks; resources retained when off.
- Series X HUD-less: copy of the presented texture in front of the interface composite (`VICTORY_FRAMEGEN_HUDLESS=0` off).
- Memory: while FG is ready and has not run, Host::video_memory reports the budget less Streamline's estimate
  (a fifth until known); after the first run its memory is in the reported use.
Gate PASS (identical to cgbase's verdict). Not run.

## 8. Crash fix, checks and measurements (27 Nov)

- Startup crash (first real run): Streamline's queue proxy keeps a raw pointer to the proxy device; we let the device go.
  Fixed in ffb5ee97 (proxies held for the process). `victory dlss-check [--frames N --fps F]` repeats the play path
  without the title; harness/dlss_check.sh runs it as an exclusive job (`crash` mode: old behaviour crashes, fix PASS;
  `ratio` mode: FG frames shown per rendered, PASS >= 1.8).
- FG works: 2.00 shown per rendered in gameplay (per-present count, 093b8448). The earlier presented=1 was sampling.
- Cost, same-length Series S smokes: DLSS off (title FSR 4) 44.8 ms/f; DLSS SR 39.8 (also 53.1 and 39.7 in other runs:
  run-to-run noise); SR+FG 64.7-71. Picture SR vs FSR 4 (look): no worse, sharpness 0.99x, colour within 1/255,
  static-edge shimmer not measured.
- FG cost hunt: own present queue (9facb16c) removed the queue block (settle 14.3 -> 1.9 ms) but frames stayed ~30 ms
  slower; not VRAM (both runs ~97-99 % of budget, no evictions); our work queue's card time rises ~29 -> ~52 ms/frame
  with FG at a 1080p back buffer (DLSS-G itself ~1.5 ms). Suspects: Reflex, queue contention. 0f1f6f0a times Reflex's
  sleep and our Present; run dlssfgt + a VICTORY_REFLEX_SLEEP=0 twin is parked.
- Reflex-sleep split (run dlssfgt1, play-fg-fix 980bae92, 28 Nov, 69.8 ms/f), per 128-frame window after FG on:
  f1295-1551: Reflex sleep 1-3 ms/frame, our Present 0.1-0.9 ms, 2.00 shown/rendered;
  f1679: sleep 11.6 ms, 1.85; f1807-2063: sleep 62.6-69.0 ms/frame (nearly the whole frame), 1.00-1.12 shown/rendered.
  Our Present (Streamline's pacer) is not the cost (<1 ms). Reflex's sleep on the title's present thread grows to
  about the frame time, and FG then stops inserting frames. Prime suspect: Reflex pacing (low-latency mode)
  throttles the title. Not yet run: the VICTORY_REFLEX_SLEEP=0 twin (switch is in 0f1f6f0a), and Reflex mode off
  with markers only. Lane stopped here (28 Nov); the user played DLSS + FG + RT and found the look good.
