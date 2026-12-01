# Effort: descriptor slot pool (built, not shipped)

## Problem

Dynamic descriptor pool: 262,144 slots (D3D12 heap limit minus the title's 737,855). Series S peak held 257,313-259,800
(98-99 %, r12u1/xtr1). When full: one run (xpf1, 860-list cap) dropped ~110 indirect draws per frame for 5 s;
play-rt11 at the 256 cap refused once (3 tables).

## Census (`VICTORY_SLOT_CENSUS=1`, xsc1, boat peak w+120)

110k slots/f, 254k held. 95 % = tables made afresh because they contain a constant-buffer view: 13.7k tables/f,
105k slots, ~7.7 slots per table, only ~2.2 CBVs per table. Cross-list repeats ~4 % (so VIctory-NVIDIA shared/parked
tables and VIctory #562 don't help); in-list dedupe already saves 549k slots/f; slots below the lowest named 10 %.

## Changes (`local/xslot2`)

| Commit | Change | Result |
|---|---|---|
| 068e8ccb | refusals wait for landings, never drop the draw | in play-rt12; 0 refused / 0 dropped in 6 smokes |
| 0e5a5f91 `VICTORY_TABLE_TRIM` | leave out leading unnamed slots (upstream #2475) | 1-6 % only |
| 2b6c1cc1 `VICTORY_CBV_RUN` | a table's CBVs get their own dynamic run via a 2nd user-data word; other entries read from the title's slots | S: 32.9k vs 81.9k slots/f (-60 %), peak 145.6k vs 259.8k; X: peak 142k vs 256k, worst frame 0.8 vs 5.1 s, refusals 0 |

Gates: T1 PASS, T4 PASS. T3: the replay tool (`local/rgtool`) now supplies the new word; two textures differ from the
parent in both candidate runs and in neither parent A/A (gs2_cell #34570 NaN count, gs2_water #43251 zero-pixel
share 64.9 -> 63.7 %). Must be explained before shipping. Translator-changing builds need a warm-up run.
