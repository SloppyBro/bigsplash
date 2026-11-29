# PRIORITIES (lead). Rewritten 2026-11-29 19:00 after a step back. History: archive/PRIORITIES_until_11-29.md.

## Goal (user, standing)
Full correctness, then speed, then everything working well. Symptoms are a scorecard (SCORECARD.md), not targets.
Correctness beats fps ("if we get the correctness instead of garbage and it costs fps, let's do it").
Speed target: RT build with frame generation >= 20 fps RENDERED (<= 50 ms/f) on the menu save and the user save.

## How we work (from 11-29 19:00)
- At most 3 workers. One main focus (RT correctness). A worker gets one item and hands over at ~250k tokens.
- Before a lane starts: one sentence of hypothesis, the runs it needs, and the stop rule.
- A/B inside one run (live toggles) as soon as that tool lands; until then >= 2 runs a side for RT.
- Judge FG only with the display on and the game in front; judge warmth with the console-match score + a look,
  never R/B alone.

## Streams, in order
1. RT CORRECTNESS (main; lane rtc, lanes/rtc.md). Rays read zeros/garbage: the fault cap and the render-target
   memory the title reuses for RT data (unknown by-address writer). Step 1 find the writer, step 2 design (to lead),
   step 3 fix behind a switch, A/B. Done when: no-copy pages ~0, faces/walls/shed stable, no green blotch.
2. SHIP play-rt6 (lane fgpace, lanes/dlss.md): play-rt5 + FG fix (reserve estimate-only, Reflex off) + cg-rtnotes.
   T1 + T4 + 2 smokes FG on + HUD ghosting sheet. Then PLAY_GTA6_RT.cmd -> play-rt6, FG back on.
3. TOOLING THAT SPEEDS EVERYTHING (lane live, lanes/live.md): live toggles (VG6_LIVE_AT + live file + judge split).
   Next: shader cache carried across builds (klbf idea), T-exelock.
4. AFTER 1-3, one at a time: resolution switch + Series X upscaler (lane res, paused, lanes/res.md);
   CPU overhead #1062 verdict (lane cpu, finishing); VRAM texture-loader cap (VIctory-NVIDIA #2022/#2038);
   RT walker efficiency (direct 4 GiB windows instead of per-load directory lookups); upstream batch H5.

## Builds
| Ref | Commit | What |
|---|---|---|
| local/cgbase | b086a69f | base: CGBJ + H1-H4 + B2 |
| local/play-rt5 | 24d30c9b | PLAY_GTA6_RT.cmd now (FG OFF until play-rt6): cgbase + dlss + alias_of + cg-rt + cg-arenas + #328 + cg-rtfill; env PLACED_ORDER=1 PLACED_FILLS=1 |
| local/cg-fgpace5 | 04e6e82a | FG fix on play-rt5 (+4-7 ms instead of +30-40) |
| local/cg-rtnotes | 66e9e99f | one fault note per page per wave (-2..3 ms on 3 walkers; user save clean) |
| local/cg-rtsafenotes | 45b2a49f | parked: correct data past the cap; +15-25 ms, green blotch |
| local/res | 3a895227 | resolution switch + Series X upscaler (in test) |

## Decided (don't reopen without new evidence)
- No rebase onto VIctory-NVIDIA v2026.11.29.01 (not faster, not more correct); port pieces (#328 done, #1062 testing).
- Raising the fault cap for every page breaks the picture (stale CPU copies of card-written memory). Not that way.
- FG "1.00 shown/rendered" at night = display off, not a bug.
- The user-save spikes are not shader waits (0.0 ms pipeline waits); ICONIC's 80 ms cap won't help us.
- Older decisions: archive/PRIORITIES_until_11-29.md ("Decided").
