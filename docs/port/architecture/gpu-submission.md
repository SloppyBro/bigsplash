# GPU submission: lists, flights, descriptors, frame pacing

## Command lists and flights

The game records console command buffers; our submitting thread turns each into one or more D3D12 command lists
("host lists"). Each list has a **prelude**: uploads of the game memory it reads, run at its start. Lists sent to the
GPU and not yet finished are **in flight**. A Series X frame needs more than 128 host lists.

Things that make the submitting thread wait:

| Wait | Cause | Status |
|---|---|---|
| Settle (drain) | the CPU needs results of GPU work: either the game reads GPU-written memory, or our own code forces a full drain | the harness's screenshot drain and the texture sweep's drain are gone in play-rt12; drains for real game reads remain |
| List cap | at most N lists in flight; when full, recording stops mid-frame | was a fixed 256 everywhere upstream; under console pacing now (period + 1) x lists per frame, at least 256 |
| Descriptor pool full | see below | refusals now wait for GPU work to land instead of dropping the draw |
| Flight wait for a fill | a fill reads data a copy in an earlier, still-running list writes | fixed on `local/xread` (not shipped): such fills run on the GPU behind the copy |

## Descriptors

D3D12 shaders find their resources through descriptor tables. The game's own tables (737,855 slots) and our dynamic
tables share one GPU-visible heap with a hard limit, which leaves a fixed pool of **262,144 slots** for us. At the
boat-load peak a Series S frame used up to 259,800 of them (99 %).

- Where they went: 95 % of slots were tables made fresh for every draw only because they hold a constant-buffer
  view (about 13,700 tables per frame, 7.7 slots each, only 2.2 of which are constant buffers).
- Fix (`VICTORY_CBV_RUN`, on `local/xslot2`, not shipped): constant-buffer views get their own small dynamic run
  (through a second user-data word in the translated shader); the rest is read from the game's slots. Result:
  60 % fewer slots per frame, peak 145,600 instead of 259,800, worst frame on Series X 0.8 s instead of 5.1 s.
  Open: two small texture differences in the replay check must be explained before it ships.
- Earlier behaviour: when the pool was full, the draw was silently dropped (seen as ~110 dropped draws per frame for
  5 s in one run). play-rt12 waits instead.

## Frame pacing

The game asks for 33.3 ms frames with a pipeline depth ("period") of 3, polls its frame origin, and waits for the
flip before each present. On console the origin wait is the main throttle: a frame starts only when earlier frames
have reached the display.

- Before play-rt12 our flips followed a wall clock, so the game was never throttled at its frame boundary; it ran
  ahead until the list cap stopped it mid-frame. That cost 5-30 ms/f of mid-frame stalls and uneven frames.
- play-rt12 (`VICTORY_FRAME_PACE=console`, the default): a flip happens when the GPU has run the copy of that frame
  into our back buffer; an early present waits for its origin. In steady GPU-bound stretches: 44-46 ms/f against 51,
  same evenness, zero mid-frame cap stalls. No upstream project paces by the console's rules.
- Open question: one Series S menu run with frame generation was 5-8 ms slower in steady stretches with pacing on
  (display off, frame generation not engaged; not settled).

## Prior art

All upstream trees (VIctory, VIctory-NVIDIA, foxhound, miranda, mandy, CGBJ) share the 256-list cap; VIctory-NVIDIA
#3699 sends anyway after 250 ms at the cap (a band-aid by our rules). Descriptor sharing ideas from VIctory-NVIDIA
(shared/parked tables) and VIctory #562 address cross-list repeats, which are only about 4 % here. Details:
`harness/lanes/xmem.md`, `harness/lanes/play.md`.
