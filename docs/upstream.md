# Upstream and related projects

Local clones are in `ext/`; `harness/upstream_watch.sh` fetches them and logs new commits to `harness/UPSTREAM.md`.
Per-item verdicts: `harness/HARVEST.md`. Code from them is read, never run; every ported commit carries a provenance
line.

| Project | What it is | What we took | Notes |
|---|---|---|---|
| VIctory (Marvisak/VIctory) | the original compatibility layer | the architecture; picks in H1-H6 batches | |
| CGBJ (codec-d/cool_fox) | fast fork of VIctory | **our base** (2.7x faster than plain VIctory at the time) | upstream repo deleted; `ext/cgbj` is the only copy |
| VIctory-NVIDIA (trustno1-coder) | the most active fork, NVIDIA focus | #718 BVH_SIZE_ANSWER, #328, #1062 memory-owned, #3844 loops, #3894 dword bits, #3896/#3871 light atlas, #3840 pinned flips, #2475 trim idea, 49269a79 (tested), profiler #4202 ideas | rejected: rebase, #3699 cap timeout, #3838 class copy-back (reverted upstream), #3706 hardware RT as merged |
| foxhound (readmet3xt-lab) | Series X fork, no RT; runs X on 12-16 GB | water fix, ocean height read-back (#71), `HOST_FLOAT` | dropped 39e33eb (caused face colours); CPU picks (SUBMIT_SPLIT etc.) measured too small |
| miranda (oberon-gg) | VIctory-NVIDIA + foxhound base, X 1440p, no RT | per-list timestamp profiler idea | KEEP_CARD_WRITES would skip uploads our coverage rule keeps |
| mandy (ProjectLeonida) | Vulkan-based layer | studied: texture queue, heap spans | documents applying page remaps at the call as a known gap (same as ours) |
| VKtory (vktory6) | VIctory on Vulkan with unified memory | studied for the memory model | later item |
| Kelvaroq (stellarr-studio) | different memory model | later study | |
| Whiplash (local copy, partial) | VIctory-NVIDIA-based fork | ideas only: priority read-back, residency tiers, GPU-resident buffers, NaN meter | reported to crash ~2 min in with memory issues |
| dakisback2 VIctory-Nvidia-Linux | origin of the hardware RT design | read | |
| ICONIC-GDK-NVIDIA, XCL, Mangrove | others | XCL reads console memory directly (the mirror-buffer end state); Mangrove's copy-back measurement (59 % private WC) | |

## Unported items worth a look (1 Dec)

VIctory-NVIDIA: #4736 (make_again race: lead for the face band-aid), #3703 (log what each > 100 ms frame waited for),
#3702 (save pipeline library early), #3918 (FG grey flicker on 16 GB), #3690 (FG minimap grain), #4718 (keep the shown
texture until the new one uploads), #4320 (LDS wave32 read coalescing, merged), #4201 (47 folded programs in exact
form), #3943/#4393/#4143 (lock work; a calm-speed lead, not the boat cause), #4294/#4340 (refresh skips).

## Checked 1 Dec (afternoon)

| Project | Verdict |
|---|---|
| lobomfz/VIctory-xmem (386 stars) | Linux + AMD only: a patched Mesa RADV maps the title's memory straight into the GPU (no per-frame copies); ~44 fps at 1080p, Series X, RT off on an RX 9070 XT. Not runnable here; its idea is our main speed lever (see performance/road-to-30.md). Clone: `ext/lobomfz_VIctory-xmem`. Forks: jforman96/VIctory-xmem-nvidia (0 stars, unproven). |
| vktory6/VKtory | Linux/Wine only (direct Vulkan backend in the Wine unix side). Not runnable on Windows. |
| ProjectLeonida/mandy | D3D12 runtime runs on Windows via its own `scripts/play-d3d12.ps1` (builds itself); its recompiled path needs a ~400 GB asset export. In `RUN_GTA6.cmd` with a Setup button (not run). Needs a firewall rule for its own exe before Play. |
| DismalWraps/VIctory-Launcher (53 stars) | full launcher for VIctory forks (download, build, per-fork switches). Not used: downloads/installs and runs forks outside our firewalled path. |
| Whiplash-NVIDIA (local copy) | our copy lacks three `victory-formats` source files (`fast`, `tables`, `wide`); needs the original download to build. |
