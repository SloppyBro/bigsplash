# Effort: face texture corruption

Symptoms (29-30 Nov): magenta/teal/yellow/rainbow faces (counselor, waitress, Lucia), waxy plastic skin, Jason's
face dark/green in the late boat shot, a camouflage pattern on Jason's shirt.

## History

| Step | Finding / change | Result |
|---|---|---|
| bisect play-rt9 | foxhound 39e33eb (small UAV host copies) caused magenta/teal/yellow faces 4/6 | dropped from play-rt9 |
| root cause | title-memory uploads landed over card-written bake textures (THIN list translation order) | |
| `VICTORY_CARD_WRITES_KEPT` (784d2d5a) | uploads moved to the list prelude, skipped if another list copies the texture | hazardous uploads 303-321 -> 0-1 per run; faces clean |
| shirt regression | the skip dropped uploads the card copy only partly covered -> zeros (black BC blocks) | |
| full-coverage rule v1 (56db1bec) | sizes compared in source texels: never skipped -> faces broke again | |
| v2 (9a94ffc3, play-rt10) | compare in destination texels (bakes copy one UINT per 4x4 BC block) | faces and shirt clean |
| Jason late boat shot | dark/green 7/16 runs with the prelude placement, 0/22 without | |
| `VICTORY_PRELUDE_UPLOADS=again` (200690d2, play-rt11) | uploads into copies remade after a texture sweep stay in their list | 5/5 clean; **no mechanism (band-aid)** |
| proof attempts | fill check (`VICTORY_FILL_CHECK`), aliasing counter | fills complete with the right bytes; pool pieces never overlap; aliasing ruled out |
| waxy skin in play-rt8 golden recordings | the same bake defect frozen into recordings | recordings unusable; golden re-record cancelled |

## Open

- Why upload placement matters for remade copies. Upstream VIctory-NVIDIA #4736 fixes a "make_again race" (remade
  copies): the best lead.
- A later shot (Jason at the wheel by the plane) shows a grey/dark face intermittently on every build including
  play-rt11x: same class, unexplained.

Notes: `harness/lanes/faces.md`, `harness/lanes/play.md`.
