//! Event records of `events.jsonl`.

use serde::{Deserialize, Serialize};

/// One line of `events.jsonl`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Record {
    pub seq: u64,
    #[serde(flatten)]
    pub ev: Event,
}

/// Compute launch description of a pipeline (extension; see REPORT.md). Mirrors the
/// COMPUTE_PGM_RSRC1/2 and COMPUTE_NUM_THREAD_* registers the guest programmed.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Launch {
    /// Threads per group (x, y, z).
    pub threads: [u32; 3],
    /// Number of user SGPRs (s0..s[n-1]) loaded from `user_data`.
    pub user_sgprs: u32,
    /// Which workgroup ids are written to SGPRs after the user SGPRs (TGID_X/Y/Z_EN).
    #[serde(default)]
    pub tgid: [bool; 3],
    /// TG_SIZE_EN: one more SGPR with the thread-group size info.
    #[serde(default)]
    pub tg_size: bool,
    /// TIDIG_COMP_CNT + 1: how many of v0, v1, v2 receive local thread ids.
    #[serde(default = "one")]
    pub tid_dims: u32,
    /// LDS bytes per group.
    #[serde(default)]
    pub lds: u32,
    /// MODE.IEEE (default true).
    #[serde(default = "yes")]
    pub ieee: bool,
    /// MODE.DX10_CLAMP (default true).
    #[serde(default = "yes")]
    pub dx10_clamp: bool,
    /// FP32 denormals preserved (MODE.FP_DENORM[1:0]==3); default false (flushed).
    #[serde(default)]
    pub denorm_f32: bool,
    /// FP64/FP16 denormals preserved (MODE.FP_DENORM[3:2]==3); default true.
    #[serde(default = "yes")]
    pub denorm_f64_f16: bool,
}

fn one() -> u32 {
    1
}
fn yes() -> bool {
    true
}

impl Default for Launch {
    fn default() -> Self {
        Launch {
            threads: [64, 1, 1],
            user_sgprs: 0,
            tgid: [true, false, false],
            tg_size: false,
            tid_dims: 1,
            lds: 0,
            ieee: true,
            dx10_clamp: true,
            denorm_f32: false,
            denorm_f64_f16: true,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    /// Guest VA range [va, va+len) is backed by physical `section` at `offset`.
    PageMap { va: u64, len: u64, section: u32, offset: u64, kind: String },
    /// A host GPU copy of guest range [va, va+len). `phys` has one (section, offset) per 64 KiB
    /// chunk (may be empty: use page_map). `title` = guest bytes, `gpu` = GPU copy bytes at
    /// capture start (chunk lists).
    Copy { id: u64, va: u64, len: u64, phys: Vec<(u32, u64)>, title: Vec<String>, gpu: Vec<String> },
    Pipeline {
        hash: String,
        stage: String,
        /// Guest machine code blob.
        console: String,
        dxil: String,
        rootsig: String,
        wave: u32,
        switches: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        launch: Option<Launch>,
    },
    HeapSlot { heap: u32, slot: u32, kind: String, desc: Vec<u32>, res: u64, title_va: u64 },
    Resource {
        id: u64,
        dims: Vec<u32>,
        format: String,
        bytes: Vec<String>,
        #[serde(default)]
        len: u64,
    },
    List { id: u64, queue: u32 },
    Dispatch {
        list: u64,
        pipeline: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        groups: Option<[u32; 3]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        indirect: Option<String>,
        user_data: Vec<u32>,
        root_views: Vec<(u32, u64, u64)>,
        tables: Vec<(u32, u32)>,
        declared_writes: Vec<(u64, u64, u64)>,
    },
    /// The host uploaded guest bytes [off, off+len) of copy `copy` (guest memory has them too).
    CpuWrite { copy: u64, off: u64, len: u64, chunks: Vec<String> },
    /// GPU-written range merged back into guest memory.
    Merge { va: u64, len: u64, chunks: Vec<String> },
    Submit { list: u64, fence: u64 },
    Fence { value: u64 },
    Label { text: String },
    /// Captured contents of `copy` after dispatch `dispatch` (its seq), one ref per 64 KiB piece.
    After { dispatch: u64, copy: u64, piece_hashes: Vec<String> },
    /// Contents of `copy` on the card just BEFORE dispatch `dispatch` (what earlier work of
    /// its list left there), one ref per 64 KiB piece.
    Before { dispatch: u64, copy: u64, piece_hashes: Vec<String> },
    /// A texture a dispatch reads or writes, before (`before`) or after it: every subresource
    /// laid out by the host's copyable footprints (`textures.jsonl` beside the capsule holds the
    /// layout by `texture`), one ref per 64 KiB of that. `texture` = bit 62 | root slot << 32 |
    /// dword of its descriptor in the table: names a descriptor of this dispatch, not a copy.
    Texture { dispatch: u64, texture: u64, before: bool, piece_hashes: Vec<String> },
}

impl Event {
    /// victory-gpu capsules before the `before` / `texture` kinds wrote both as `after` events
    /// with tagged copy ids (bit 60: a copy's before-state, bit 62: a texture, bit 61 with it:
    /// its before-state). Read as the kinds they are, so every reader sees real copy ids.
    pub fn normalized(self) -> Event {
        match self {
            // (Ids from u64::MAX - 8 up are the capture's own copies: indirect arguments, ...)
            Event::After { dispatch, copy, piece_hashes } if copy < u64::MAX - 8 && copy & (1 << 62) != 0 => Event::Texture {
                dispatch,
                texture: copy & !(1 << 61),
                before: copy & (1 << 61) != 0,
                piece_hashes,
            },
            Event::After { dispatch, copy, piece_hashes } if copy < u64::MAX - 8 && copy & (1 << 60) != 0 => {
                Event::Before { dispatch, copy: copy & !(1 << 60), piece_hashes }
            }
            e => e,
        }
    }
}

impl Event {
    pub fn kind(&self) -> &'static str {
        match self {
            Event::PageMap { .. } => "page_map",
            Event::Copy { .. } => "copy",
            Event::Pipeline { .. } => "pipeline",
            Event::HeapSlot { .. } => "heap_slot",
            Event::Resource { .. } => "resource",
            Event::List { .. } => "list",
            Event::Dispatch { .. } => "dispatch",
            Event::CpuWrite { .. } => "cpu_write",
            Event::Merge { .. } => "merge",
            Event::Submit { .. } => "submit",
            Event::Fence { .. } => "fence",
            Event::Label { .. } => "label",
            Event::After { .. } => "after",
            Event::Before { .. } => "before",
            Event::Texture { .. } => "texture",
        }
    }

    /// All blob/chunk references held by this event (excluding "0"/"-"/"").
    pub fn blob_refs(&self) -> Vec<&str> {
        let mut v: Vec<&str> = Vec::new();
        match self {
            Event::Copy { title, gpu, .. } => v.extend(title.iter().chain(gpu).map(|s| s.as_str())),
            Event::Pipeline { console, dxil, rootsig, .. } => v.extend([console.as_str(), dxil, rootsig]),
            Event::Resource { bytes, .. } => v.extend(bytes.iter().map(|s| s.as_str())),
            Event::Dispatch { indirect: Some(b), .. } => v.push(b),
            Event::CpuWrite { chunks, .. } | Event::Merge { chunks, .. } => v.extend(chunks.iter().map(|s| s.as_str())),
            Event::After { piece_hashes, .. } | Event::Before { piece_hashes, .. } | Event::Texture { piece_hashes, .. } => {
                v.extend(piece_hashes.iter().map(|s| s.as_str()))
            }
            _ => {}
        }
        v.retain(|s| !s.is_empty() && *s != crate::ZERO && *s != crate::DROPPED);
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_shape() {
        let r = Record {
            seq: 3,
            ev: Event::Dispatch {
                list: 1,
                pipeline: "ab".into(),
                groups: Some([1, 2, 3]),
                indirect: None,
                user_data: vec![7],
                root_views: vec![(1, 2, 0)],
                tables: vec![],
                declared_writes: vec![(2, 0, 16)],
            },
        };
        let s = serde_json::to_string(&r).unwrap();
        assert_eq!(
            s,
            r#"{"seq":3,"type":"dispatch","list":1,"pipeline":"ab","groups":[1,2,3],"user_data":[7],"root_views":[[1,2,0]],"tables":[],"declared_writes":[[2,0,16]]}"#
        );
        let back: Record = serde_json::from_str(&s).unwrap();
        assert_eq!(back, r);
        let l: Record = serde_json::from_str(r#"{"seq":1,"type":"label","text":"hi"}"#).unwrap();
        assert_eq!(l.ev, Event::Label { text: "hi".into() });
        let p: Record = serde_json::from_str(r#"{"seq":2,"type":"page_map","va":0,"len":65536,"section":1,"offset":0,"kind":"rw"}"#).unwrap();
        assert!(matches!(p.ev, Event::PageMap { ref kind, .. } if kind == "rw"));    }
}
