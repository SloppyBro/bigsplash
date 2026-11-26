//! The recorder-to-capsule bridge (TECH_PLAN 5.3): `victory replay <capture> --capsule <dir>`.
//!
//! A frame recorded with `VICTORY_RECORD` and `VICTORY_CAPSULE` on (console inputs, no read-backs
//! needed) carries, before each captured dispatch, a `WriteBufferImmediate` of the dispatch's
//! capsule seq into our buffer "capsule tag" (`capsule_cap::tag`). Here the frame is run unit by
//! unit; at each tagged dispatch the title buffers holding what the capsule declares it writes
//! are read just before and just after it, and written into the capsule as `before` / `after`
//! events (pieces of 64 KiB; "-" for the pieces not read). `capsule_check.sh` and wave_interp
//! then work on the recorded frame with the card's replay as the truth.

use super::diverge::Unit;
use super::*;

/// A title range a recorded resource holds: resource id, title start, length (from the names
/// the layer gives its title buffers: `title buffer 0x..+0x..`, `title memory 0x..+0x.. by
/// address`, `... on the card`, `... in place`).
fn title_buffers(frame: &wire::Frame) -> Vec<(u32, u64, u64, bool)> {
    let mut out = Vec::new();
    for r in &frame.resources {
        let n = &r.name;
        if !n.starts_with("title ") || n.contains("the CPU's side") {
            continue;
        }
        let Some(at) = n.find("0x") else { continue };
        let rest = &n[at + 2..];
        let Some((va, rest)) = rest.split_once("+0x") else { continue };
        let len: String = rest.chars().take_while(char::is_ascii_hexdigit).collect();
        if let (Ok(va), Ok(len)) = (u64::from_str_radix(va, 16), u64::from_str_radix(&len, 16)) {
            out.push((r.id, va, len, n.contains("on the card")));
        }
    }
    out
}

impl Player {
    /// The bridge: before/after states of the capsule's tagged dispatches, from this replay.
    pub fn capsule_bridge(&mut self, o: &Options, capsule: &Path, say: &mut dyn FnMut(String)) -> Result<()> {
        let cap = capsule::Capsule::open(capsule).map_err(|e| anyhow!("{e}"))?;
        let events = cap.read_events().map_err(|e| anyhow!("{e}"))?;
        // Copies (title start, length) and each dispatch's declared writes (copy, offset, bytes).
        let mut copies: HashMap<u64, (u64, u64)> = HashMap::new();
        let mut declared: HashMap<u64, Vec<(u64, u64, u64)>> = HashMap::new();
        for r in &events {
            match &r.ev {
                capsule::Event::Copy { id, va, len, .. } => {
                    copies.insert(*id, (*va, *len));
                }
                capsule::Event::Dispatch { declared_writes, .. } => {
                    declared.insert(r.seq, declared_writes.clone());
                }
                _ => {}
            }
        }
        let buffers = title_buffers(&self.frame);
        let tag = self.frame.resources.iter().find(|r| r.name == "capsule tag").map(|r| r.id);
        let Some(tag) = tag else {
            bail!("the capture has no \"capsule tag\" buffer: record with VICTORY_CAPSULE on as well");
        };
        // The recorded resource holding title range [va, va + len): the card's copy first.
        let holder = |va: u64, len: u64| -> Option<(u32, u64)> {
            buffers
                .iter()
                .filter(|b| b.1 <= va && va + len <= b.1 + b.2)
                .max_by_key(|b| b.3)
                .map(|b| (b.0, va - b.1))
        };
        let mut report = Report::default();
        let submits = self.edited(o, &mut report, &[]);
        self.restore(true)?;
        self.fresh = false;
        let writer = capsule::Writer::append(capsule).map_err(|e| anyhow!("{e}"))?;
        let _ = writer.emit(capsule::Event::Label { text: format!("bridge: before/after from a replay of {}", self.folder.display()) });
        let (mut tagged, mut written, mut missing) = (0u32, 0u32, 0u32);
        let mut global = 0u32;
        for (i, lists) in submits.iter().enumerate() {
            for (j, cmds) in lists.iter().enumerate() {
                let here = global;
                global += 1;
                // (tag position, dispatch position, seq)
                let mut marks: Vec<(usize, usize, u64)> = Vec::new();
                for (c, cmd) in cmds.iter().enumerate() {
                    if let Cmd::WriteImmediate { all } = cmd
                        && let Some((wire::Va::At { res, .. }, value, _)) = all.first()
                        && *res == tag
                        && let Some(d) = (c + 1..cmds.len()).find(|&d| cmds[d].runs_shaders())
                    {
                        marks.push((c, d, u64::from(*value)));
                    }
                }
                // Units: up to each dispatch, the dispatch, then the rest.
                let mut from = 0;
                for &(_, d, seq) in &marks {
                    tagged += 1;
                    let unit = Unit { submit: i, cmds, from, to: d, delta: j == 0 && from == 0 };
                    if d > from {
                        self.go(&unit, false)?;
                    }
                    let ranges = declared.get(&seq).cloned().unwrap_or_default();
                    let mut reads: Vec<(u64, Vec<usize>, u64, u32, u64)> = Vec::new();
                    for (copy, off, len) in ranges {
                        let Some(&(va, whole)) = copies.get(&copy) else { continue };
                        let first = (off >> 16) as usize;
                        let last = ((off + len).min(whole).saturating_sub(1) >> 16) as usize;
                        let pieces: Vec<usize> = (first..=last).collect();
                        let lo = (first as u64) << 16;
                        let hi = (((last + 1) as u64) << 16).min(whole);
                        match holder(va + lo, hi - lo) {
                            Some((res, at)) => reads.push((copy, pieces, whole, res, at)),
                            None => missing += 1,
                        }
                    }
                    let before: Vec<Vec<u8>> = reads
                        .iter()
                        .map(|(_, p, whole, res, at)| self.slice(*res, *at, piece_bytes(p, *whole)))
                        .collect::<Result<_>>()?;
                    let unit = Unit { submit: i, cmds, from: d, to: d + 1, delta: d == 0 && from == 0 && j == 0 };
                    self.go(&unit, false)?;
                    let after: Vec<Vec<u8>> = reads
                        .iter()
                        .map(|(_, p, whole, res, at)| self.slice(*res, *at, piece_bytes(p, *whole)))
                        .collect::<Result<_>>()?;
                    for ((copy, pieces, whole, ..), (b, a)) in reads.iter().zip(before.iter().zip(&after)) {
                        let total = whole.div_ceil(0x10000) as usize;
                        let spread = |bytes: &[u8]| -> Vec<String> {
                            let hashes = writer.put_chunks(bytes).unwrap_or_default();
                            let mut all = vec!["-".to_owned(); total];
                            for (p, h) in pieces.iter().zip(hashes) {
                                all[*p] = h;
                            }
                            all
                        };
                        let _ = writer.emit(capsule::Event::Before { dispatch: seq, copy: *copy, piece_hashes: spread(b) });
                        let _ = writer.emit(capsule::Event::After { dispatch: seq, copy: *copy, piece_hashes: spread(a) });
                        written += 1;
                    }
                    say(format!("list {here} command {d}: capsule seq {seq}, {} copies", reads.len()));
                    from = d + 1;
                }
                if from < cmds.len() {
                    let unit = Unit { submit: i, cmds, from, to: cmds.len(), delta: j == 0 && from == 0 };
                    self.go(&unit, false)?;
                }
            }
        }
        writer.close().map_err(|e| anyhow!("{e}"))?;
        say(format!(
            "bridge: {tagged} tagged dispatches, {written} before/after pairs written, {missing} declared ranges in no recorded title buffer"
        ));
        Ok(())
    }
}

/// Bytes of a run of whole pieces (the last piece of a copy may be short).
fn piece_bytes(pieces: &[usize], whole: u64) -> u64 {
    let lo = (*pieces.first().unwrap_or(&0) as u64) << 16;
    let hi = (((*pieces.last().unwrap_or(&0) + 1) as u64) << 16).min(whole);
    hi.saturating_sub(lo)
}
