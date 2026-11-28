# lane dlss (11-26, LOW PRIORITY): DLSS SR + Frame Generation as an optional play mode. Design: harness/DLSS_FG.md
- Finding: the title upscales with AMD FSR 4 via the FFX API (amd_fidelityfx_loader_xbox.dll, 5 exports); no title TAA in cgbase frames.
- Branch local/dlss fd777644 (worktree ext/vg6-dlss) = cgbase c4efd546 + 2 commits (DLSS/FG; trustno1 ports: tags at present, live 2x-6x, Series X HUD-less, VRAM held back). Inert unless VICTORY_DLSS / VICTORY_FRAMEGEN.
- SDK: ext/sdk/streamline-v2.14.16 (NVIDIA-RTX release, sha256 + signatures in ext/sdk/SOURCES.txt), loaded at run time; nothing in git.
- Offline: diag build OK; feature-off check OK; clippy clean on new code; 14 new tests pass; crate tests 408/4 fail on WARP,
  3 of them fail identically with the feature off (base), 1 is a parallel flake (passes alone).
- Gate PASS for 9cbb3188 and fd777644: same verdict as c4efd546 -> 0 translations changed vs cgbase.
- FG works (2.00 shown/rendered) but costs ~30 ms/f, cause open (DLSS_FG.md 8); SR-only is the play default (play-next). dlssfgt + REFLEX_SLEEP=0 twin parked until resume.
- Stopped 28 Nov (lanes cut to 3). Last finding: Reflex sleep grows to ~65 ms/frame with FG (DLSS_FG.md 8); REFLEX_SLEEP=0 twin not run.
