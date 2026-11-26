//! Command line parsing (hand rolled).

use capsule::{Result, err, parse_u64};
use std::path::PathBuf;

pub const USAGE: &str = "usage: replayer <capsule dir> [--warp] [--adapter <index>] [--strict] [--from <seq>] [--to <seq>]
                [--override <pipeline hash>=<file.dxil>]... [--twice] [--out <dir>] [--debug-layer]

  --warp           use the WARP software rasterizer (IDXGIFactory4::EnumWarpAdapter)
  --adapter <i>    use EnumAdapters1 index i (default: first hardware adapter)
  --strict         execute and read back after every dispatch; write <out>/writes.idx
  --from/--to      replay only events with from <= seq <= to (start state = capsule state
                   just before `from`, earlier dispatch results taken from `after` events)
  --override h=f   use the DXIL in file f for pipeline hash h (repeatable)
  --twice          run the range twice from the same start state and report differences
                   (possible races); implies --strict
  --out <dir>      where writes.idx and its blobs go (default: the capsule dir)
  --debug-layer    enable the D3D12 debug layer and print its messages

exit codes: 0 ok, 1 mismatches or races found, 2 errors";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Options {
    pub capsule: PathBuf,
    pub warp: bool,
    pub adapter: Option<u32>,
    pub strict: bool,
    pub from: Option<u64>,
    pub to: Option<u64>,
    pub overrides: Vec<(String, PathBuf)>,
    pub twice: bool,
    pub out: Option<PathBuf>,
    pub debug_layer: bool,
}

impl Options {
    pub fn new(capsule: impl Into<PathBuf>) -> Options {
        Options { capsule: capsule.into(), ..Options::default() }
    }

    /// Per-dispatch readback (and writes.idx) requested.
    pub fn strict_readback(&self) -> bool {
        self.strict || self.twice
    }

    pub fn out_dir(&self) -> PathBuf {
        self.out.clone().unwrap_or_else(|| self.capsule.clone())
    }
}

/// Parse arguments (without the program name). `Ok(None)` means help was requested.
pub fn parse_args(args: &[String]) -> Result<Option<Options>> {
    let mut o = Options::default();
    let mut cap: Option<PathBuf> = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = |name: &str| it.next().cloned().ok_or_else(|| err!("{name} needs a value"));
        match a.as_str() {
            "-h" | "--help" => return Ok(None),
            "--warp" => o.warp = true,
            "--strict" => o.strict = true,
            "--twice" => o.twice = true,
            "--debug-layer" => o.debug_layer = true,
            "--adapter" => {
                let v = parse_u64(&value(a)?)?;
                o.adapter = Some(u32::try_from(v).map_err(|_| err!("--adapter {v} too large"))?);
            }
            "--from" => o.from = Some(parse_u64(&value(a)?)?),
            "--to" => o.to = Some(parse_u64(&value(a)?)?),
            "--out" => o.out = Some(PathBuf::from(value(a)?)),
            "--override" => {
                let v = value(a)?;
                let (h, f) = v.split_once('=').ok_or_else(|| err!("--override expects <hash>=<file.dxil>, got '{v}'"))?;
                if h.is_empty() || f.is_empty() {
                    return Err(err!("--override expects <hash>=<file.dxil>, got '{v}'"));
                }
                o.overrides.push((h.to_string(), PathBuf::from(f)));
            }
            s if s.starts_with("--") => return Err(err!("unknown option {s}")),
            s => {
                if cap.is_some() {
                    return Err(err!("unexpected argument '{s}'"));
                }
                cap = Some(PathBuf::from(s));
            }
        }
    }
    o.capsule = cap.ok_or_else(|| err!("missing <capsule dir>"))?;
    if let (Some(f), Some(t)) = (o.from, o.to) {
        if f > t {
            return Err(err!("--from {f} is after --to {t}"));
        }
    }
    if o.warp && o.adapter.is_some() {
        return Err(err!("--warp and --adapter are exclusive"));
    }
    Ok(Some(o))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> Result<Option<Options>> {
        parse_args(&s.split_whitespace().map(String::from).collect::<Vec<_>>())
    }

    #[test]
    fn parse() {
        let o = p("cap --warp --strict --from 0x10 --to 20 --override ab=x.dxil --override cd=y=z --out o --debug-layer")
            .unwrap()
            .unwrap();
        assert_eq!(o.capsule, PathBuf::from("cap"));
        assert!(o.warp && o.strict && o.debug_layer && !o.twice);
        assert_eq!((o.from, o.to), (Some(16), Some(20)));
        assert_eq!(o.overrides, vec![("ab".into(), "x.dxil".into()), ("cd".into(), "y=z".into())]);
        assert_eq!(o.out_dir(), PathBuf::from("o"));
        let o = p("cap --twice --adapter 1").unwrap().unwrap();
        assert!(o.strict_readback() && !o.strict);
        assert_eq!(o.adapter, Some(1));
        assert_eq!(o.out_dir(), PathBuf::from("cap"));
        assert!(p("--help").unwrap().is_none());
        for bad in ["", "cap --from", "cap --bogus", "a b", "cap --override x", "cap --from 5 --to 4", "cap --warp --adapter 0", "cap --to x"] {
            assert!(p(bad).is_err(), "{bad}");
        }
    }
}
