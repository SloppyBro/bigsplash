# Visual issues vs the console

Reference: the user's console capture `GTAVI-Prologue.mp4` (stills in `ext/shots/refvid/save1129/`, never in git).
User screenshots: `%USERPROFILE%\Pictures\Screenshots\`. Comparison sheets: session scratchpad (`p11/`).

## Open

| Issue | Where | Frequency | Status / cause |
|---|---|---|---|
| Indoor light ramps and resets ("flicker"), green/teal bleed, warm wall | office, other interiors | ~40 % of user-save runs | energy from the probe walker `f22a76fc`; [efforts/office-flicker.md](efforts/office-flicker.md) |
| Dark/grey face on Jason | boat, later shot at the plane | intermittent, every build | face class, unexplained; [efforts/faces.md](efforts/faces.md) |
| Near-black wall | cafe (waitress, baby, older woman) | 1 run (ssfg1); Screenshot 2026-11-30 234903 | not the Series X RT mechanism; open |
| Textures late at cuts (low-LOD people, smeared frames, white frames) | quick cuts 17:42-18:12 of the reference; whale/house in cutscenes | most runs | title maps pages late; our upload path adds 1-2 frames only |
| Hitches | boat load, walker blow-ups | see [performance/frame-budget.md](performance/frame-budget.md) | |
| Dark blocky wall patch | left cell wall | ~1/3 menu-save runs | zero-data class, not re-checked since the RT fixes |
| Jason's beard missing | boat (reference 19:54) | flaky | |
| More saturated / contrasty than the console; grainy hair | boat, close-ups | always | not investigated (final stage) |

## Fixed (29 Nov - 1 Dec)

Face colour garbage and waxy skin (play-rt10), Jason's shirt (play-rt10 v2 rule), the radio close-up dark face
(play-rt11), the smear rectangle (early depth, play-rt11), Series X 2x brightness and purple eyes (play-rt11x),
overbright runs without RT (play-rt8), violet miss shading, black rooms, cell window glow, clear-sky squares, cutscene
depth-of-field smudge, rainbow noise (mitigated by rebind).
