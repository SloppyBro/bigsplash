# Band-aids and approximations in the play builds

A band-aid removes a symptom without a known mechanism, or works around a limit of ours rather than following console
semantics. Each stays only until its root fix exists.

| Item | Switch / where | What it hides or approximates | Root fix |
|---|---|---|---|
| Remade-copy uploads kept in list order | `VICTORY_PRELUDE_UPLOADS=again` (play-rt11+) | Jason's dark face (7/16 -> 5/5 clean); no mechanism | explain why prelude placement matters for copies remade after a sweep (lead: VIctory-NVIDIA #4736 "make_again race") |
| Walker rebind | `VICTORY_TEX_REBIND` | rainbow colour noise on faces (0/12 with it) | find what the walkers read stale |
| Reserved block below 2^37 | `XMEM_RT_LOW`, 4e80e589 | our page directory reaches only 128 GiB; big heaps placed above it are invisible to the GPU | extend the directory reach (2^40) |
| 2048-page fault cap per frame | page directory | pages a walker reads without a card copy beyond the cap read as nothing | memory present before reads by design (not by raising the cap: that breaks the picture) |
| Fixed arena room | `VICTORY_ARENAS_MB=2048` | room for RT structures is a constant | size from the title's own reservations |
| Compacted size answered as the prebuild size | `BVH_SIZE_ANSWER` (VIctory-NVIDIA #718) | the real compacted size isn't known when the title reads it; we answer the (larger) prebuild size, multiple of 256 | correct ordering of the size read-back; costs memory, not correctness |
| Dynamic descriptor pool of fixed size; refusals wait | 068e8ccb (play-rt12) | the pool can fill (98-99 % on S) and stall the frame | CBV runs (built, `local/xslot2`) |
| List cap floor 256 | play-rt12 | a resource bound, not pacing | acceptable as a bound; the flip throttles |
| 1 s guard on frame-pacing waits | `VICTORY_FRAME_PACE=console` | safety net against a missing flip | keep as a counted guard (never fired) |
| DLSS instead of the console's FSR | `dlss.rs` | different upscaler, different detail/temporal behaviour | inherent to a PC port; DLSS gets all inputs the title gives |
| Native float ops for legacy forms | `VICTORY_HOST_FLOAT` (foxhound, play-rt11) | `0*x` and min/max/med3 forms run as native DXIL ops | verify each form's console semantics; office luma unchanged |

Not band-aids, for clarity: `CARD_WRITES_KEPT` with the full-coverage rule (follows what the card actually wrote),
early depth (follows `DB_SHADER_CONTROL`), console frame pacing, placed readers (queue order as unified memory sees it).

Rejected as band-aids (not taken): VIctory-NVIDIA #3699 (send after 250 ms at the list cap), the three shortcuts in
VIctory-NVIDIA's hardware RT (#3706), zero-filling unbacked pages, a bigger fixed list cap, `GUARD_HOT` thresholds.
