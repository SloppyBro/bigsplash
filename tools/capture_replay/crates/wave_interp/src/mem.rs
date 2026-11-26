//! Memory interface of the interpreter and two implementations: `VecMemory` (tests) and
//! `CapsuleMemory` (a `capsule::State`, addresses resolved through the guest directory exactly
//! like the translated shaders do).

use crate::image::Image;
use std::collections::BTreeMap;

pub trait Memory {
    /// Read `len` bytes at a 40-bit guest address.
    fn read(&mut self, addr: u64, len: usize) -> Result<Vec<u8>, String>;
    fn write(&mut self, addr: u64, bytes: &[u8]) -> Result<(), String>;
    /// Descriptor words bound at (`set` = descriptor-table index of the dispatch, `slot`).
    /// The interpreter core never calls this (guest code loads descriptors with `s_load` from
    /// memory); harnesses use it to inspect bindings.
    fn descriptor(&mut self, set: u32, slot: u32) -> Result<Vec<u32>, String>;
    /// The texture behind a synthesized T# (`image::IMAGE_TAG`, handle in dword 0).
    fn image(&mut self, _handle: u32) -> Option<&mut Image> {
        None
    }
}

/// Sparse byte-addressed memory made of regions.
#[derive(Default, Clone, Debug)]
pub struct VecMemory {
    pub regions: BTreeMap<u64, Vec<u8>>,
    pub descriptors: BTreeMap<(u32, u32), Vec<u32>>,
    pub images: Vec<Image>,
}

impl VecMemory {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn map(&mut self, base: u64, bytes: Vec<u8>) {
        self.regions.insert(base, bytes);
    }
    pub fn map_words(&mut self, base: u64, words: &[u32]) {
        self.map(base, words.iter().flat_map(|w| w.to_le_bytes()).collect());
    }
    pub fn word(&self, addr: u64) -> u32 {
        let (b, r) = self.find(addr, 4).expect("unmapped");
        let o = (addr - b) as usize;
        u32::from_le_bytes(r[o..o + 4].try_into().unwrap())
    }
    fn find(&self, addr: u64, len: usize) -> Option<(u64, &Vec<u8>)> {
        let (&b, r) = self.regions.range(..=addr).next_back()?;
        (addr + len as u64 <= b + r.len() as u64).then_some((b, r))
    }
}

impl Memory for VecMemory {
    fn read(&mut self, addr: u64, len: usize) -> Result<Vec<u8>, String> {
        let (b, r) = self.find(addr, len).ok_or_else(|| format!("read of {len} bytes at {addr:#x}: unmapped"))?;
        let o = (addr - b) as usize;
        Ok(r[o..o + len].to_vec())
    }
    fn write(&mut self, addr: u64, bytes: &[u8]) -> Result<(), String> {
        let b = self.find(addr, bytes.len()).map(|(b, _)| b).ok_or_else(|| format!("write of {} bytes at {addr:#x}: unmapped", bytes.len()))?;
        let r = self.regions.get_mut(&b).unwrap();
        let o = (addr - b) as usize;
        r[o..o + bytes.len()].copy_from_slice(bytes);
        Ok(())
    }
    fn descriptor(&mut self, set: u32, slot: u32) -> Result<Vec<u32>, String> {
        self.descriptors.get(&(set, slot)).cloned().ok_or_else(|| format!("no descriptor ({set}, {slot})"))
    }
    fn image(&mut self, handle: u32) -> Option<&mut Image> {
        self.images.get_mut(handle as usize)
    }
}

/// Memory over a capsule `State`: reads and writes the GPU copies through the guest-address
/// directory (`State::gpu_read`/`gpu_write`), the same view the translated program has.
pub struct CapsuleMemory<'a> {
    pub state: &'a mut capsule::state::State,
    /// Console V#s for our view records (`views.jsonl`): (index, generation) -> V#.
    pub views: &'a BTreeMap<(u32, u32), [u32; 4]>,
    /// The dispatch's `tables` ([heap, base] per descriptor table).
    pub tables: Vec<(u32, u32)>,
    /// The dispatch's captured textures; a T#'s handle indexes this.
    pub images: Vec<Image>,
    /// Title address of each texture's descriptor record -> handle: read as its T#.
    pub image_at: BTreeMap<u64, u32>,
}

/// Copy ids of title memory no host copy holds (the descriptor tables user SGPRs point at,
/// root views without a copy): bit 59 and the start. Only their title bytes are captured.
pub const TITLE_RANGE: u64 = 1 << 59;

impl CapsuleMemory<'_> {
    /// A copy holding all of [addr, addr+len) when the directory has none there (the
    /// directory names one copy per 64 KiB page; a view's own small copy, which a table V#
    /// points into, is often not that one): the smallest, then the newest. (copy, offset).
    fn holder(&self, addr: u64, len: u64) -> Option<(u64, u64)> {
        self.state
            .copies
            .values()
            .filter(|c| c.id != capsule::DIR_COPY && c.id < u64::MAX - 8 && c.va <= addr && addr + len <= c.va + c.len)
            .min_by_key(|c| (c.len, std::cmp::Reverse(c.created_seq)))
            .map(|c| (c.id, addr - c.va))
    }

    /// Whether a title-range copy holds all of [addr, addr+len).
    fn in_title_range(&self, addr: u64, len: u64) -> bool {
        self.state.copies.values().any(|c| c.id & TITLE_RANGE != 0 && c.va <= addr && addr + len <= c.va + c.len)
    }
}

impl CapsuleMemory<'_> {
    /// Texture descriptor records inside [addr, addr+len) read as their synthesized T#s.
    fn patch_images(&self, addr: u64, b: &mut [u8]) {
        let end = addr + b.len() as u64;
        for (&at, &h) in self.image_at.range(addr.saturating_sub(31)..end) {
            let Some(img) = self.images.get(h as usize) else { continue };
            let t: Vec<u8> = img.tsharp(h).iter().flat_map(|w| w.to_le_bytes()).collect();
            for (k, &x) in t.iter().enumerate() {
                let a = at + k as u64;
                if a >= addr && a < end {
                    b[(a - addr) as usize] = x;
                }
            }
        }
    }

    fn read_raw(&mut self, addr: u64, len: usize) -> Result<Vec<u8>, String> {
        // Title ranges: the bytes the title had there (its descriptor tables), not a GPU copy.
        if self.in_title_range(addr, len as u64) {
            if self.views.is_empty() {
                return self.state.guest_read(addr, len as u64).map_err(|e| e.0);
            }
            // Our view records ([VIEW_TAG, index, generation], 32 bytes) stand where the
            // console has descriptors: each becomes the V# of its view.
            let from = addr & !31;
            let to = (addr + len as u64).next_multiple_of(32);
            let mut b = self.state.guest_read(from, to - from).map_err(|e| e.0)?;
            for rec in b.chunks_exact_mut(32) {
                let w = |k: usize| u32::from_le_bytes([rec[4 * k], rec[4 * k + 1], rec[4 * k + 2], rec[4 * k + 3]]);
                if w(0) == capsule::sidecar::VIEW_TAG
                    && let Some(v) = self.views.get(&(w(1), w(2)))
                {
                    for (k, x) in v.iter().enumerate() {
                        rec[4 * k..4 * k + 4].copy_from_slice(&x.to_le_bytes());
                    }
                    rec[16..].fill(0);
                }
            }
            let at = (addr - from) as usize;
            return Ok(b[at..at + len].to_vec());
        }
        match self.state.gpu_read(addr, len as u64) {
            Ok(b) => Ok(b),
            Err(e) => match self.holder(addr, len as u64) {
                Some((id, off)) => self.state.copy_read(id, off, len as u64).map_err(|e| e.0),
                None => Err(e.0),
            },
        }
    }
}

impl Memory for CapsuleMemory<'_> {
    fn read(&mut self, addr: u64, len: usize) -> Result<Vec<u8>, String> {
        let mut b = self.read_raw(addr, len)?;
        if !self.image_at.is_empty() {
            self.patch_images(addr, &mut b);
        }
        Ok(b)
    }
    fn image(&mut self, handle: u32) -> Option<&mut Image> {
        self.images.get_mut(handle as usize)
    }
    fn write(&mut self, addr: u64, bytes: &[u8]) -> Result<(), String> {
        match self.state.gpu_write(addr, bytes) {
            Ok(()) => Ok(()),
            Err(e) => match self.holder(addr, bytes.len() as u64) {
                Some((id, off)) => self.state.copy_write(id, off, bytes).map_err(|e| e.0),
                None => Err(e.0),
            },
        }
    }
    fn descriptor(&mut self, set: u32, slot: u32) -> Result<Vec<u32>, String> {
        self.state.descriptor(&self.tables, set, slot).ok_or_else(|| format!("no descriptor (set {set}, slot {slot})"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vec_memory() {
        let mut m = VecMemory::new();
        m.map(0x1000, vec![0; 16]);
        m.write(0x1004, &[1, 2, 3, 4]).unwrap();
        assert_eq!(m.read(0x1004, 4).unwrap(), vec![1, 2, 3, 4]);
        assert_eq!(m.word(0x1004), 0x04030201);
        assert!(m.read(0x100e, 4).is_err());
        assert!(m.read(0xfff, 1).is_err());
    }
}
