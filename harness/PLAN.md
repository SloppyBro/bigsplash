# PLAN (lead). 2026-11-30 09:10, after a pause to take stock. Replaces the streams list in PRIORITIES.md.

Goal (standing): complete correctness, consistency with the console build, a reasonably fast run. Symptoms are
indicators (SCORECARD.md); a change that introduces a symptom does not ship until explained.
Way of working: at most 3 workers; one item each; changes land in BUNDLED play builds (one gate set + smokes per
bundle, not per fix); proven fixes become defaults; every bundle gets a short "what you'll see" note for the user.

## Where we are
Play build: play-rt8 (a0c60baa). RT correct in structure; runs 45 ms rendered on the menu save with FG on (~44 shown),
48-61 ms on the user save with FG off. Rainbow face rare (rebind), boat gap ~1 s, no RT-less overbright runs.

## Areas (status -> next)

## Next play build: play-rt9 = one bundle
play-rt8 + H5 picks (QoL/correctness) + switch defaults/cleanup + whichever of these pass by then: builder fix (A),
MAP_ASYNC fix (C). One gate set (T1/T3/T4) + smokes (menu FG on/off, user save to the boat) + matched-shot brightness,
rainbow and gap checks. Anything not ready waits for play-rt10; no per-fix builds for the user.

## Order of work (workers)
Now (3): A builder data (xlate lane) | C MAP_ASYNC (xmem lane) | E H5 (h5 lane).
Then: G switch cleanup (cheap) -> play-rt9 bundle (one worker) -> F resolution/Series X -> D translator VFX -> B re-measure.
LATER (user 11-30, not before F): (1) memory model study: kelvaroq's memory core (stellarr-studio/kelvaroq, 662 stars;
local ext/kelvaroq; one authoritative location per region, fetch-on-touch via copy queue, BAR window for CPU writes into
VRAM, GPU-written bytes stay on the card) vs our UMA_PLAN.md; (2) Vulkan feasibility: ProjectLeonida/mandy (3,619 stars,
"continuation of Leonida", local ext/ProjectLeonida_mandy, mentions Vulkan ~1.2k times beside D3D12) as reference for
real pointers / larger LDS; (3) hardware DXR (dakisback2/VIctory-Nvidia-Linux VICTORY_HW_RT), postponed.
