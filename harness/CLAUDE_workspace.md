# CLAUDE.md: the GTA VI Xbox Series port workspace

Goal: a faithful, Xbox-like, playable PC port of the title's Xbox Series build, via our private fork of the
VIctory compatibility layer (CGBJ base) in `ext/victory-gta6`. Correctness first, then speed; the user decides
trade-offs ("correctness over fps").

## Read first
- `docs/README.md`: curated project docs (state, architecture, frame budget, road to 30 fps, efforts, band-aids,
  blockers, decisions, upstream, tooling). Start here.
- `harness/STATUS.md`: current state and the rules every session and worker follows.
- `harness/PRIORITIES.md`: the plan (goal, how we work, streams in order, builds, settled decisions).
- `harness/SCORECARD.md` (what the user sees), `harness/LEAD_BACKLOG.md`, `harness/HARVEST.md` (upstream picks),
  `harness/README.md` (map of every doc and script), `harness/lanes/<lane>.md` (active workers' notes).

## Hard rules (summary; STATUS.md has the full list)
- Commits local only. The ONLY push target is the user's private backup `SloppyBro/big-splash` (lead only;
  secrets/email scan first). No PRs, no comments on public repos.
- Never commit or push game data, keys, SDK files or anything derived from them. Never touch gameos.xvd.
  No decryption or protection workarounds. Saves: copies only, under `harness/ref`.
- The game runs only through the harness queue (`harness/vg6_try.sh`), with the firewalled build exe. Never online.
- Never kill a game you did not start (the user plays via `PLAY_GTA6_RT.cmd`; `.slots/PLAYING` guards it).
- No OS or system settings changes without the user's OK. No ambient/gamma hacks.
- Evidence before claims; one run is not a fix; check a metric's failure modes before a verdict.
- At most 3 workers; one main focus; short verdict-only reports.
