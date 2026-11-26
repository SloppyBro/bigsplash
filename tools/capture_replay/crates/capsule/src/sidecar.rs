//! Sidecar files a capture writes next to `events.jsonl`.
//!
//! * `host_bindings.jsonl`: one line per dispatch with the host root parameters, and when they
//!   apply the indirect argument address (`indirect_at`, `indirect_max`) and the raw
//!   `DispatchX(x, y, z, flags)` arguments (`dispatch_x`, `dispatch_x_flags`, `threads` = flag
//!   0x20: x/y/z count threads, not groups).
//! * `access.jsonl` (written by `wave_interp run --access`): per dispatch the merged guest byte
//!   ranges the interpreter read and wrote.

use crate::{Result, err};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
pub struct HostDispatch {
    pub seq: u64,
    #[serde(default)]
    pub dispatch_x: Option<[u32; 3]>,
    #[serde(default)]
    pub dispatch_x_flags: Option<u32>,
    #[serde(default)]
    pub threads: bool,
    #[serde(default)]
    pub indirect_at: Option<u64>,
    #[serde(default)]
    pub indirect_max: Option<u32>,
}

impl HostDispatch {
    /// Thread counts (x, y, z) when the dispatch counts threads rather than groups.
    pub fn thread_limit(&self) -> Option<[u32; 3]> {
        if self.threads { self.dispatch_x } else { None }
    }
}

/// `<dir>/host_bindings.jsonl` by dispatch seq; empty when the file is absent.
pub fn host_dispatches(dir: &Path) -> Result<BTreeMap<u64, HostDispatch>> {
    let p = dir.join("host_bindings.jsonl");
    let Ok(text) = std::fs::read_to_string(&p) else { return Ok(BTreeMap::new()) };
    let mut m = BTreeMap::new();
    for (n, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let d: HostDispatch = serde_json::from_str(line).map_err(|e| err!("{}:{}: {e}", p.display(), n + 1))?;
        m.insert(d.seq, d);
    }
    Ok(m)
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Access {
    pub dispatch: u64,
    pub pipeline: String,
    /// Merged [va, va+len) as (va, len).
    pub reads: Vec<(u64, u64)>,
    pub writes: Vec<(u64, u64)>,
}

pub fn read_access(path: &Path) -> Result<Vec<Access>> {
    let text = std::fs::read_to_string(path).map_err(|e| err!("{}: {e}", path.display()))?;
    let mut v = Vec::new();
    for (n, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        v.push(serde_json::from_str(line).map_err(|e| err!("{}:{}: {e}", path.display(), n + 1))?);
    }
    Ok(v)
}

/// One line of `views.jsonl`: a view whose record ([VIEW_TAG, index, generation]) a table
/// read by a captured dispatch holds. `dxgi_format` is the host (PC) format.
#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
pub struct ViewInfo {
    #[serde(default)]
    pub frame: u64,
    #[serde(default)]
    pub table: u64,
    #[serde(default)]
    pub entry: u64,
    pub index: u32,
    pub generation: u32,
    pub kind: String,
    #[serde(default)]
    pub buffer_va: u64,
    #[serde(default)]
    pub bytes: u64,
    #[serde(default)]
    pub stride: u32,
    #[serde(default)]
    pub elements: u64,
    #[serde(default)]
    pub dxgi_format: u32,
    #[serde(default)]
    pub raw: bool,
}

/// The record tag our layer writes where the console writes a descriptor ("vVIE").
pub const VIEW_TAG: u32 = 0x4549_5676;

/// `<dir>/views.jsonl` by (index, generation); empty when absent.
pub fn views(dir: &Path) -> Result<BTreeMap<(u32, u32), ViewInfo>> {
    let p = dir.join("views.jsonl");
    let Ok(text) = std::fs::read_to_string(&p) else { return Ok(BTreeMap::new()) };
    let mut m = BTreeMap::new();
    for (n, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let v: ViewInfo = serde_json::from_str(line).map_err(|e| err!("{}:{}: {e}", p.display(), n + 1))?;
        m.insert((v.index, v.generation), v);
    }
    Ok(m)
}

/// One line of `textures.jsonl`: a texture a dispatch binds (`copy` = its texture id, bit 62 |
/// root slot << 32 | dword of the descriptor), the host resource and its copyable footprints
/// ([offset, DXGI format, width, height, depth, row pitch] per subresource) that lay out the
/// bytes of its `texture` events.
#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
pub struct TextureInfo {
    pub seq: u64,
    pub copy: u64,
    #[serde(default)]
    pub resource: u64,
    #[serde(default)]
    pub read: bool,
    #[serde(default)]
    pub uav: bool,
    pub dimension: u32,
    pub format: u32,
    pub width: u64,
    pub height: u32,
    pub depth_or_array: u32,
    pub mips: u32,
    pub bytes: u64,
    pub footprints: Vec<[u64; 6]>,
}

/// `<dir>/textures.jsonl` by (dispatch seq, texture id); empty when absent.
pub fn textures(dir: &Path) -> Result<BTreeMap<(u64, u64), TextureInfo>> {
    let p = dir.join("textures.jsonl");
    let Ok(text) = std::fs::read_to_string(&p) else { return Ok(BTreeMap::new()) };
    let mut m = BTreeMap::new();
    for (n, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let t: TextureInfo = serde_json::from_str(line).map_err(|e| err!("{}:{}: {e}", p.display(), n + 1))?;
        m.insert((t.seq, t.copy), t);
    }
    Ok(m)
}

/// A captured view description (`heap_slot` kind): (UAV, D3D12 view desc words). `Srv
/// Some(Shader(res, Some([..])))`, `Uav Some(Unordered(res, counter, Some([..])))`; desc None
/// when the view has none (the whole resource). None for other kinds.
pub fn texture_view(kind: &str) -> Option<(bool, Option<Vec<u32>>)> {
    let uav = if kind.starts_with("Srv Some(Shader(") {
        false
    } else if kind.starts_with("Uav Some(Unordered(") {
        true
    } else {
        return None;
    };
    let desc = kind.find("Some([").and_then(|a| {
        let rest = &kind[a + 6..];
        let end = rest.find(']')?;
        rest[..end].split(',').map(|x| x.trim().parse::<u32>().ok()).collect::<Option<Vec<u32>>>()
    });
    Some((uav, desc))
}

/// GFX10 buffer format (V# word 3 bits 18:12) of a DXGI buffer format, None if not one.
pub fn gfx10_buffer_format(dxgi: u32) -> Option<u32> {
    Some(match dxgi {
        2 => 77,
        3 => 75,
        4 => 76,
        6 => 74,
        7 => 72,
        8 => 73,
        10 => 71,
        11 => 65,
        12 => 69,
        13 => 66,
        14 => 70,
        16 => 64,
        17 => 62,
        18 => 63,
        24 => 50,
        25 => 54,
        26 => 36,
        28 | 29 => 56,
        30 => 60,
        31 => 57,
        32 => 61,
        34 => 29,
        35 => 23,
        36 => 27,
        37 => 24,
        38 => 28,
        41 => 22,
        42 => 20,
        43 => 21,
        49 => 14,
        50 => 18,
        51 => 15,
        52 => 19,
        54 => 13,
        56 => 7,
        57 => 11,
        58 => 8,
        59 => 12,
        61 => 1,
        62 => 5,
        63 => 2,
        64 => 6,
        _ => return None,
    })
}

impl ViewInfo {
    /// The console buffer descriptor (V#) for this view, as the console driver would have
    /// written it: base, stride (typed: element bytes, structured: stride, raw/CBV: 0),
    /// num_records (elements, or bytes for raw/CBV), DST_SEL xyzw, the format, OOB_SELECT
    /// (raw/CBV 3, typed/structured 0), type buffer. None for textures, samplers and nulls.
    pub fn vsharp(&self) -> Option<[u32; 4]> {
        if !matches!(self.kind.as_str(), "cbv" | "srv" | "uav") {
            return None;
        }
        let fmt = if self.raw || self.kind == "cbv" { None } else { gfx10_buffer_format(self.dxgi_format) };
        let (stride, records, format, oob) = match (fmt, self.stride) {
            (Some(f), _) => {
                let elem = (self.bytes / self.elements.max(1)) as u32;
                (elem, self.elements as u32, f, 0)
            }
            (None, s) if s != 0 && !self.raw && self.kind != "cbv" => (s, self.elements as u32, 20, 0),
            _ => (0, self.bytes as u32, 20, 3),
        };
        let base = self.buffer_va;
        let dst_sel = 4 | 5 << 3 | 6 << 6 | 7 << 9;
        Some([base as u32, (base >> 32) as u32 & 0xFFFF | (stride & 0x3FFF) << 16, records, dst_sel | format << 12 | oob << 28])
    }
}

/// Sort and coalesce half-open (start, end) intervals in place.
pub fn coalesce(v: &mut Vec<(u64, u64)>) {
    v.sort_unstable();
    let mut out: Vec<(u64, u64)> = Vec::with_capacity(v.len());
    for &(a, b) in v.iter() {
        match out.last_mut() {
            Some(l) if a <= l.1 => l.1 = l.1.max(b),
            _ => out.push((a, b)),
        }
    }
    *v = out;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_line() {
        let l = r#"{"dispatch_x":[1,1,1],"dispatch_x_flags":32800,"threads":true,"indirect_at":5,"seq":116,"params":[{"param":0,"kind":"constants","words":[0]}]}"#;
        let d: HostDispatch = serde_json::from_str(l).unwrap();
        assert_eq!(d.thread_limit(), Some([1, 1, 1]));
        assert_eq!(d.indirect_at, Some(5));
        let d: HostDispatch = serde_json::from_str(r#"{"seq":3,"params":[]}"#).unwrap();
        assert_eq!(d.thread_limit(), None);
    }

    #[test]
    fn view_vsharps() {
        let typed: ViewInfo = serde_json::from_str(r#"{"index":481,"generation":1,"kind":"uav","buffer_va":58306592768,"bytes":32768,"stride":0,"elements":32768,"dxgi_format":62,"raw":false}"#).unwrap();
        let v = typed.vsharp().unwrap();
        assert_eq!(v[0], 58306592768u64 as u32);
        assert_eq!(v[1] & 0xFFFF, (58306592768u64 >> 32) as u32);
        assert_eq!(v[1] >> 16, 1, "R8_UINT: 1-byte elements");
        assert_eq!(v[2], 32768);
        assert_eq!((v[3] >> 12) & 0x7F, 5, "BUF_FMT 8_UINT");
        assert_eq!(v[3] >> 28 & 3, 0);
        let raw: ViewInfo = serde_json::from_str(r#"{"index":1,"generation":1,"kind":"cbv","buffer_va":4096,"bytes":560}"#).unwrap();
        let v = raw.vsharp().unwrap();
        assert_eq!((v[0], v[1], v[2], v[3] >> 28 & 3), (4096, 0, 560, 3));
        assert!(ViewInfo { kind: "texture".into(), ..Default::default() }.vsharp().is_none());
        assert_eq!(texture_view("Uav Some(Unordered(2915328820480, 0, Some([10, 4, 1, 0])))"), Some((true, Some(vec![10, 4, 1, 0]))));
        assert_eq!(texture_view("Srv Some(Shader(1, None))"), Some((false, None)));
        assert_eq!(texture_view("Cbv Some(Constant(41111973248, 3424))"), None);
    }

    #[test]
    fn coalesce_ranges() {
        let mut v = vec![(10, 12), (0, 4), (4, 6), (11, 20), (30, 31)];
        coalesce(&mut v);
        assert_eq!(v, vec![(0, 6), (10, 20), (30, 31)]);
    }
}
