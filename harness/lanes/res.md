# lane res (11-29): resolution switch + Series X profile
Branch local/res (worktree ext/vg6-res) off local/play-rt5 24d30c9b. Module crates/victory-hle/src/resolution.rs, called
from apps/victory/src/run.rs after the console is set. No change in dlss.rs / streamline.rs.

## Switches
- VICTORY_OUTPUT=WxH (1280..7680 x 720..4320, multiples of 8): the title's output (back buffer, DLSS output, swap chain).
  Settings copy +0x1d70b98 -> cave +0x55ff285 writes the S preset's legacy UI flag/size (3840x2160) + WxH at every
  settings store; UI pool (+0x247ad45 S, +0x247ad4a X) = 2 legacy 4K surfaces + 2 WxH targets (64 KiB tiles), 2 MiB up.
- VICTORY_RENDER_SCALE=s (0.25..1): render = output * s. FidelityFX sizing +0x28ef69a -> mov eax,mode; jmp scaled load,
  which reads s from the native load's operand; own TAA scale +0x28f1e7e = s too. S: only with DLSS serving (dgcf res-6:
  the title's own FFX divided by a 0 jitter phase count at 0.5). X without DLSS: own TAA scale only.
- Series X + DLSS serving: picker +0x7e9421 -> mov eax,7 (FidelityFX path, DLSS serves it); scale = VICTORY_RENDER_SCALE
  or the DLSS mode's (quality 2/3). VICTORY_X_UPSCALER=0 keeps the title's own TAA.
- All sites byte-compared first (build b99f876b74d4a77f); one differs -> nothing written. Log: "resolution: title patched"
  + stdout "resolution     RxR -> OxO (...)"; DLSS's "FidelityFX (DLSS): upscaler context ... render=[..] output=[..]".
- VICTORY_RT_HEAP_MB=<MB> (1b2ec2f7, untested in game): heap 2 (render targets) of the current profile's heap table
  (+0x6186268 S 1277 MB, +0x61862b8 X 2199 MB) that size, total grown by as much. Needed for bigger scenes/outputs.
- Pick the DLSS mode matching the scale (quality 2/3, performance 1/2): streamline's fitting() only moves to finer modes.
- Sources: trustno1 native_1440p.rs (prepare, prepare_upscaler; from DexNom), dgcf d52b61ed/e88de91c/51bcf6cd.

## Series X diagnosis (11-29, from the exe + sx11 log)
- No FFX context on X: picker +0x7e93f0 returns 6 (own TAA) unless Series S check && flag&0x40 -> 7. X never loads the
  upscaler, DLSS idle; X stock = 3840x2160 output, own TAA at 2/3 -> 2560x1440 render (sx11 swap chain 3840x2160).
- sx11 ran VICTORY_FRAMEGEN=1 (FG cost + Reflex cap on play-rt3): 162 ms/f is not a clean X number.
- Title heap tables (+0x6186250, total then 9 heaps): S 8572 MB (heap7 4722, heap2 1277), X 13312 MB (heap7 7218, heap2
  2199). console.rs title_memory X (10 GiB, 3.5 GiB) is not what sizes them (the tables are constants).
- Shared memory "in use" is high on S too (rtpfill3: card 14.8 GB + shared 15.0 GB), so it is the layer's upload/WC
  buffers, not an X-only spill.

## Runs
- resA1 (3a895227, S, VICTORY_OUTPUT=3840x2160, DLSS quality, RT on, FG off): patch applied ("resolution 2560x1440 ->
  3840x2160 (FidelityFX path, served by DLSS; 4 places)"), DLSS "upscaler context ... render=[2560, 1440]
  output=[3840, 2160]", swap chain 3840x2160. Then DEAD 2.5 s later: title fatal int3 +0x2219650 from +0x4fac413 =
  the out-of-memory break for heap 2 (trustno1 heap_budget.rs). No frames.
- sxA1 (3a895227, Series X, DLSS quality, RT on, FG off, menu save f3100): "resolution 2560x1440 -> 3840x2160
  (FidelityFX path, served by DLSS; 5 places)", DLSS context render=[2560, 1440] output=[3840, 2160], "DLSS: first
  upscaling recorded frame=1004 ... mode=Quality". ALIVE to f3100: 113.7 ms/f (w90 130.3), gpu 61.2, settle 60.9,
  vram 17478 MB judge (ded 15248, shr 16211). Picture sane (shots/vg6_sxA1/frame-3118.png, cell, RT light).
  sx11's 162 ms/f had FG on; no FG-off X run without the upscaler exists to compare against.

## State / next (paused 11-29 by lead)
- Commits on local/res: 3a895227 (switches), 1b2ec2f7 (VICTORY_RT_HEAP_MB). Unit tests 8/8; every site's stock bytes
  checked against the exe (harness/tools/title_bytes.py: -x <rva> <n> bytes, <rva> <n> disasm, -q qwords, -f float). No T1/T4/gate yet (preflight: "no gate verdict").
- Next: resB = resA + VICTORY_RT_HEAP_MB=5120 (S 1440p scene + 4K out; X uses 2199 for 1440p+4K; trustno1 needed
  8000 for X 4K scene). If it then stops at +0x2473e88 it is the scene pool (S count at +0x1d488ac, `mov eax`;
  trustno1 relocates the per-unit array, heap_budget.rs prepare_scene_pool). Then 1080p->2160p (RENDER_SCALE=0.5 +
  VICTORY_DLSS=performance), then a default-switch-off run to show S unchanged (baseline rtpfill3 41.6 ms/f).
- X: settle 60.9 ms/f = memory pressure (judge vram 17.5 GB > card). Try VICTORY_OUTPUT=2560x1440 on X (1707x960 ->
  1440p, UI pool +legacy surfaces) and compare; then the X RT gaps (notes, violet eyes) on an FG-off upscaled run.
- A heap-2 default derived from the render/output size (no switch needed) once 2-3 sizes are measured.
- FG lane: its UI-plane tag target is 1080p (b4d5be69); at another output it must follow the back buffer size.
