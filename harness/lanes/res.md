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
