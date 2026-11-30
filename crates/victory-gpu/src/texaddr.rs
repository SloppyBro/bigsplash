//! Textures that programs read by title address (`VICTORY_TEX_BY_ADDRESS=1`:
//! the pass; unset or `0`: textures marked, no pass (the play setting);
//! `off`: not even marked).
//!
//! The title's ray walkers read, as raw memory by address
//! ([`crate::memory`]), textures that compute passes write through unordered
//! access: screen-probe lists (2304x576 and 2048x512 R32_UINT), the
//! irradiance cache (1280x2560 R11G11B10), the depth pyramid and others
//! (rtc lane, run rtcw1). On the console those are the same bytes. Here the
//! writes stay in the texture's host copy and title memory never gets them,
//! so the arena page that holds the memory for readers by address has what
//! title memory had: zeros, or bytes of whatever lay there before.
//!
//! A texture the host writes whose memory a page held for readers by address
//! lies in is **marked**. When a list writes a marked texture (unordered
//! access or a target), before its next program that reads by address, and
//! when it closes, a compute pass of ours writes the texture's texels into
//! the arena pages that hold its memory, in the console's layout: per page a
//! table of which texel (x, y, level) each element of the page is, made once
//! from `victory_formats`' layout (its `tile` of texel numbers). Readers later
//! in the list and in later lists see what the writer wrote, in the console's
//! order.
//!
//! The builder's pages are never marked (its stores by address are what
//! those pages hold), and a page the builder names later is unmarked.
//!
//! shortcut: 2D textures of one slice and one plane, without blocks; formats
//! [`format`] knows; the reverse way (stores by address into a texture's
//! memory reaching the texture) is not done.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};

use victory_formats::texture::Layout;
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::ID3DBlob;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::s;

use crate::host::HostList;
use crate::shadow::Shadow;

/// A directory page.
const PAGE: u64 = 1 << 16;
/// Pages marked, at most (256 MiB).
const MOST: usize = 4096;
/// Textures larger than this are not marked (their tables take long to make).
const BIGGEST: u64 = 64 << 20;
/// Slots of our view heap, used in turn.
const SLOTS: u32 = 4096;

/// Whether the pass runs now: `VICTORY_TEX_BY_ADDRESS=1`, a live switch
/// ([`crate::live`]; an in-run A/B starts with `=0` and flips it).
pub(crate) fn on() -> bool {
    armed()
        && crate::live::on(crate::live::Live::TexByAddress)
            .unwrap_or_else(|| std::env::var("VICTORY_TEX_BY_ADDRESS").is_ok_and(|v| v == "1"))
}

/// Whether textures are marked and their writes noted: unless
/// `VICTORY_TEX_BY_ADDRESS=off` (unset and `0` too), so the live switch finds
/// the marks made. Until 11-30 only with the variable set at all (the play
/// launchers set `0`); the marking is not timing-only bookkeeping: it changes
/// how the builder's structures land (switches lane, swmt1: unset 55-67 ms/f,
/// packed 930-1569; `=0` 43.9 ms/f, packed 1749 on the menu save).
pub(crate) fn armed() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let armed = std::env::var("VICTORY_TEX_BY_ADDRESS").map_or(true, |v| v.trim() != "off");
        if armed {
            tracing::info!("textures read by address get their texels there when written (VICTORY_TEX_BY_ADDRESS)");
        }
        armed
    })
}

/// How a title format's element is made from what a view of the host
/// texture loads: bytes, the shader's kind, whether the view is of
/// integers, and the view's format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Format {
    pub(crate) bytes: u32,
    pub(crate) kind: u32,
    pub(crate) uint: bool,
    pub(crate) view: DXGI_FORMAT,
}

/// The formats done (the shader's `pack`).
pub(crate) fn format(title: u32) -> Option<Format> {
    let (bytes, kind, uint) = match title {
        42 => (4, 0, true),   // R32_UINT
        57 => (2, 0, true),   // R16_UINT
        62 => (1, 0, true),   // R8_UINT
        36 => (4, 1, true),   // R16G16_UINT
        35 => (4, 24, false), // R16G16_UNORM (was taken for R16G16_UINT: integer loads of a
                              // UNORM view are undefined; rtcv1's rainbow face run marked an 80x320 pair)
        30 => (4, 2, true),   // R8G8B8A8_UINT
        17 => (8, 3, true),   // R32G32_UINT
        41 => (4, 10, false), // R32_FLOAT
        54 => (2, 11, false), // R16_FLOAT
        26 => (4, 12, false), // R11G11B10_FLOAT
        28 => (4, 13, false), // R8G8B8A8_UNORM
        87 => (4, 14, false), // B8G8R8A8_UNORM
        61 => (1, 15, false), // R8_UNORM
        49 => (2, 16, false), // R8G8_UNORM
        10 => (8, 17, false), // R16G16B16A16_FLOAT
        34 => (4, 18, false), // R16G16_FLOAT
        56 => (2, 19, false), // R16_UNORM
        24 => (4, 20, false), // R10G10B10A2_UNORM
        2 => (16, 21, false), // R32G32B32A32_FLOAT
        16 => (8, 22, false), // R32G32_FLOAT
        11 => (8, 23, false), // R16G16B16A16_UNORM
        _ => return None,
    };
    Some(Format { bytes, kind, uint, view: DXGI_FORMAT(title as i32) })
}

/// The typeless format of a format's family, for those [`format`] does.
fn typeless(format: u32) -> Option<u32> {
    Some(match format {
        41 | 42 => 39,
        54 | 56 | 57 => 53,
        61 | 62 => 60,
        34..=36 => 33,
        28 | 30 => 27,
        87 => 90,
        49 => 48,
        10 | 11 => 9,
        24 => 23,
        2 => 1,
        16 | 17 => 15,
        _ => return None,
    })
}

/// The shader: one thread per dword of a page; `pairs` names, per page of
/// the dispatch (y), its table and its byte offset in the arena.
const SOURCE: &str = r#"
#ifdef CHECK
#define RS "RootConstants(num32BitConstants=4,b0), DescriptorTable(SRV(t0)), SRV(t1), SRV(t2), UAV(u0), UAV(u1)"
#else
#define RS "RootConstants(num32BitConstants=4,b0), DescriptorTable(SRV(t0)), SRV(t1), SRV(t2), UAV(u0)"
#endif
cbuffer C : register(b0) { uint entries; uint bpp; uint kind; uint unused; };
#ifdef UINT
Texture2D<uint4> tex : register(t0);
#else
Texture2D<float4> tex : register(t0);
#endif
ByteAddressBuffer tables : register(t1);
ByteAddressBuffer pairs : register(t2);
RWByteAddressBuffer dst : register(u0);
#ifdef CHECK
RWByteAddressBuffer counts : register(u1);
#endif

uint h(float v) { return f32tof16(v) & 0xFFFF; }
uint un(float v, float most) { return (uint)(saturate(v) * most + 0.5); }

// Dword `w` of the element texel `e` is in the title's format.
uint pack(uint e, uint w) {
    int3 at = int3(e & 0x1FFF, (e >> 13) & 0x3FFF, (e >> 27) & 0xF);
#ifdef UINT
    uint4 v = tex.Load(at);
    switch (kind) {
    case 0: return v.x;
    case 1: return (v.x & 0xFFFF) | (v.y << 16);
    case 2: return (v.x & 0xFF) | ((v.y & 0xFF) << 8) | ((v.z & 0xFF) << 16) | (v.w << 24);
    default: return w == 0 ? v.x : v.y;
    }
#else
    float4 v = tex.Load(at);
    switch (kind) {
    case 10: return asuint(v.x);
    case 11: return h(v.x);
    case 12: return ((h(max(v.x, 0)) >> 4) & 0x7FF) | (((h(max(v.y, 0)) >> 4) & 0x7FF) << 11) | (((h(max(v.z, 0)) >> 5) & 0x3FF) << 22);
    case 13: return un(v.x, 255) | (un(v.y, 255) << 8) | (un(v.z, 255) << 16) | (un(v.w, 255) << 24);
    case 14: return un(v.z, 255) | (un(v.y, 255) << 8) | (un(v.x, 255) << 16) | (un(v.w, 255) << 24);
    case 15: return un(v.x, 255);
    case 16: return un(v.x, 255) | (un(v.y, 255) << 8);
    case 17: return w == 0 ? h(v.x) | (h(v.y) << 16) : h(v.z) | (h(v.w) << 16);
    case 18: return h(v.x) | (h(v.y) << 16);
    case 19: return un(v.x, 65535);
    case 20: return un(v.x, 1023) | (un(v.y, 1023) << 10) | (un(v.z, 1023) << 20) | (un(v.w, 3) << 30);
    case 24: return un(v.x, 65535) | (un(v.y, 65535) << 16);
    case 21: return asuint(w == 0 ? v.x : w == 1 ? v.y : w == 2 ? v.z : v.w);
    case 22: return asuint(w == 0 ? v.x : v.y);
    default: return w == 0 ? un(v.x, 65535) | (un(v.y, 65535) << 16) : un(v.z, 65535) | (un(v.w, 65535) << 16);
    }
#endif
}

[RootSignature(RS)]
[numthreads(64, 1, 1)]
void main(uint3 g : SV_GroupID, uint3 t : SV_GroupThreadID) {
    uint b = (g.x * 64 + t.x) * 4;
    uint2 pr = pairs.Load2(g.y * 8);
    uint table = pr.x * entries * 4;
    if (bpp >= 4) {
        uint e = tables.Load(table + (b / bpp) * 4);
        if (e == 0xFFFFFFFF) return;
#ifdef CHECK
        if (dst.Load(pr.y + b) != pack(e, (b % bpp) / 4)) counts.InterlockedAdd(g.y * 4, 1);
#else
        dst.Store(pr.y + b, pack(e, (b % bpp) / 4));
#endif
        return;
    }
    uint mask = bpp == 1 ? 0xFF : 0xFFFF;
    uint value = 0, keep = 0;
    bool any = false;
    for (uint i = 0; i < 4 / bpp; i++) {
        uint e = tables.Load(table + (b / bpp + i) * 4);
        uint shift = i * bpp * 8;
        if (e == 0xFFFFFFFF) {
            keep |= mask << shift;
        } else {
            value |= (pack(e, 0) & mask) << shift;
            any = true;
        }
    }
    if (!any) return;
#ifdef CHECK
    if ((dst.Load(pr.y + b) & ~keep) != value) counts.InterlockedAdd(g.y * 4, 1);
#else
    if (keep != 0) value |= dst.Load(pr.y + b) & keep;
    dst.Store(pr.y + b, value);
#endif
}
"#;

/// The pass's root signature, its two programs (float and integer views),
/// and a view heap of ours.
pub(crate) struct Pipes {
    root: ID3D12RootSignature,
    floats: ID3D12PipelineState,
    ints: ID3D12PipelineState,
    heap: ID3D12DescriptorHeap,
    step: u32,
    next: AtomicU32,
}

// SAFETY: D3D12 objects are free-threaded.
unsafe impl Send for Pipes {}
// SAFETY: as above.
unsafe impl Sync for Pipes {}

fn compile(device: &ID3D12Device, uint: bool) -> windows::core::Result<(ID3D12RootSignature, ID3D12PipelineState)> {
    compile_source(device, &format!("{}{SOURCE}", if uint { "#define UINT 1\n" } else { "" }))
}

fn compile_source(device: &ID3D12Device, source: &str) -> windows::core::Result<(ID3D12RootSignature, ID3D12PipelineState)> {
    let mut code: Option<ID3DBlob> = None;
    let mut errors: Option<ID3DBlob> = None;
    // SAFETY: the source and names live through the call; out pointers ours.
    let compiled = unsafe {
        D3DCompile(source.as_ptr().cast(), source.len(), s!("texaddr"), None, None, s!("main"), s!("cs_5_1"), 0, 0, &mut code, Some(&mut errors))
    };
    if let Err(e) = compiled {
        if let Some(errors) = errors {
            // SAFETY: the blob's own bytes.
            let text = unsafe { std::slice::from_raw_parts(errors.GetBufferPointer().cast::<u8>(), errors.GetBufferSize()) };
            tracing::warn!("texels by address: {}", String::from_utf8_lossy(text));
        }
        return Err(e);
    }
    let code = code.ok_or_else(windows::core::Error::empty)?;
    // SAFETY: the blob's own bytes; the root signature is inside the shader.
    unsafe {
        let bytes = std::slice::from_raw_parts(code.GetBufferPointer().cast::<u8>(), code.GetBufferSize());
        let root: ID3D12RootSignature = device.CreateRootSignature(0, bytes)?;
        let pso = device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::transmute_copy(&root),
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: bytes.as_ptr().cast(), BytecodeLength: bytes.len() },
            ..Default::default()
        })?;
        Ok((root, pso))
    }
}

impl Pipes {
    pub(crate) fn new(device: &ID3D12Device) -> windows::core::Result<Pipes> {
        let (root, floats) = compile(device, false)?;
        let (_, ints) = compile(device, true)?;
        // SAFETY: plain creation.
        let heap: ID3D12DescriptorHeap = unsafe {
            device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                NumDescriptors: SLOTS,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            })?
        };
        // SAFETY: plain query.
        let step = unsafe { device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) };
        Ok(Pipes { root, floats, ints, heap, step, next: AtomicU32::new(0) })
    }

    /// Records into `list` the pass that writes `texture`'s texels (title
    /// format `f`, `levels` levels) into `dst` at the pages `pairs` names:
    /// `(table, byte offset in dst)` each, the tables at `tables`
    /// (`PAGE / f.bytes` entries a page). A UAV barrier follows. Replaces the
    /// list's view heap, compute root signature and pipeline.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn record(
        &self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        texture: &ID3D12Resource,
        levels: u16,
        f: Format,
        tables: u64,
        pairs: u64,
        count: u32,
        dst: u64,
    ) {
        let slot = self.next.fetch_add(1, Ordering::Relaxed) % SLOTS;
        // SAFETY: our heap and a live texture; an open list.
        unsafe {
            let mut cpu = self.heap.GetCPUDescriptorHandleForHeapStart();
            cpu.ptr += (slot * self.step) as usize;
            let mut gpu = self.heap.GetGPUDescriptorHandleForHeapStart();
            gpu.ptr += u64::from(slot * self.step);
            let view = D3D12_SHADER_RESOURCE_VIEW_DESC {
                Format: f.view,
                ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
                Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                    Texture2D: D3D12_TEX2D_SRV { MostDetailedMip: 0, MipLevels: u32::from(levels.max(1)), ..Default::default() },
                },
            };
            device.CreateShaderResourceView(texture, Some(&view), cpu);
            list.SetDescriptorHeaps(&[Some(self.heap.clone())]);
            list.SetComputeRootSignature(&self.root);
            list.SetPipelineState(if f.uint { &self.ints } else { &self.floats });
            let constants = [(PAGE / u64::from(f.bytes)) as u32, f.bytes, f.kind, 0];
            list.SetComputeRoot32BitConstants(0, 4, constants.as_ptr().cast(), 0);
            list.SetComputeRootDescriptorTable(1, gpu);
            list.SetComputeRootShaderResourceView(2, tables);
            list.SetComputeRootShaderResourceView(3, pairs);
            list.SetComputeRootUnorderedAccessView(4, dst);
            list.Dispatch((PAGE / 4 / 64) as u32, count, 1);
            let barrier = D3D12_RESOURCE_BARRIER {
                Type: D3D12_RESOURCE_BARRIER_TYPE_UAV,
                Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
                Anonymous: D3D12_RESOURCE_BARRIER_0 { UAV: std::mem::ManuallyDrop::new(D3D12_RESOURCE_UAV_BARRIER { pResource: std::mem::ManuallyDrop::new(None) }) },
            };
            list.ResourceBarrier(&[barrier]);
        }
    }
}

/// Of every element of `layout` (one slice, one plane, no blocks): which
/// texel it is, `x | y << 13 | level << 27` (`u32::MAX`: none). `None` for
/// a layout not done.
pub(crate) fn elements(layout: &Layout) -> Option<Vec<u32>> {
    let bpp = layout.desc.element_bytes as usize;
    if layout.desc.block != 1 || layout.slices != 1 || layout.desc.depth != 1 || layout.desc.samples != 1 || layout.mips.len() > 16 || !layout.addressable() {
        #[cfg(test)]
        eprintln!("layout not done: block {} slices {} depth {} samples {} mips {} addressable {}", layout.desc.block, layout.slices, layout.desc.depth, layout.desc.samples, layout.mips.len(), layout.addressable());
        return None;
    }
    if layout.mips.iter().any(|m| m.width > 8191 || m.height > 16383 || m.depth != 1) {
        return None;
    }
    let size = usize::try_from(layout.size).ok()?;
    let tile_all = |fill: u8, value: &dyn Fn(u32) -> [u8; 16]| -> Option<Vec<u8>> {
        let mut tiled = vec![fill; size];
        for (mip, m) in layout.mips.iter().enumerate() {
            let (w, h) = (m.width as usize, m.height as usize);
            let mut linear = vec![0u8; w * h * bpp];
            for y in 0..h {
                for x in 0..w {
                    let i = (y * w + x) * bpp;
                    let v = value(x as u32 | (y as u32) << 13 | (mip as u32) << 27);
                    linear[i..i + bpp].copy_from_slice(&v[..bpp]);
                }
            }
            if let Err(e) = layout.tile(&mut tiled, mip as u32, 0, &linear, w * bpp, w * h * bpp) {
                tracing::debug!(?e, mip, "texels by address: a layout's texels could not be tiled");
                #[cfg(test)]
                eprintln!("tile failed: {e:?} mip {mip} swizzle {:?} size {}", layout.desc.swizzle, layout.size);
                return None;
            }
        }
        Some(tiled)
    };
    let mut out = vec![u32::MAX; size / bpp];
    if bpp >= 4 {
        // (Bit 31 of a texel's number is 0: the 0xFF fill tells elements no texel is.)
        let tiled = tile_all(0xFF, &|e| {
            let mut v = [0u8; 16];
            v[..4].copy_from_slice(&e.to_le_bytes());
            v
        })?;
        for (j, o) in out.iter_mut().enumerate() {
            *o = u32::from_le_bytes(tiled[j * bpp..j * bpp + 4].try_into().ok()?);
        }
        return Some(out);
    }
    // Narrow elements: which ones a texel is, then its number a few bytes at a time.
    let covered = tile_all(0xFF, &|_| [0u8; 16])?;
    let mut numbers = vec![0u32; size / bpp];
    for pass in 0..4 / bpp {
        let tiled = tile_all(0, &|e| {
            let mut v = [0u8; 16];
            v[..bpp].copy_from_slice(&e.to_le_bytes()[pass * bpp..pass * bpp + bpp]);
            v
        })?;
        for (j, n) in numbers.iter_mut().enumerate() {
            let mut part = [0u8; 4];
            part[..bpp].copy_from_slice(&tiled[j * bpp..j * bpp + bpp]);
            *n |= u32::from_le_bytes(part) << (8 * pass * bpp);
        }
    }
    for (j, o) in out.iter_mut().enumerate() {
        if covered[j * bpp] == 0 {
            *o = numbers[j];
        }
    }
    Some(out)
}

/// The tables of `pages` (title page numbers) of a texture whose memory
/// starts at `start`, from [`elements`]: `PAGE / bpp` entries each.
pub(crate) fn tables(elements: &[u32], bpp: u32, start: u64, pages: &[u64]) -> Vec<u32> {
    let entries = (PAGE / u64::from(bpp)) as usize;
    let mut out = Vec::with_capacity(entries * pages.len());
    for &page in pages {
        let first = page as i64 * PAGE as i64 - start as i64;
        for j in 0..entries {
            let at = first + (j as i64) * i64::from(bpp);
            let e = if at >= 0 { elements.get(at as usize / bpp as usize).copied() } else { None };
            out.push(e.unwrap_or(u32::MAX));
        }
    }
    out
}

/// A marked texture.
struct Marked {
    start: u64,
    format: Format,
    layout: Layout,
    /// Title page: the arena copy that holds it and the page's byte offset there.
    pages: BTreeMap<u64, (Arc<Shadow>, u64)>,
    /// The tables of the pages as they are now, once made.
    built: Option<Arc<Built>>,
    /// [`elements`] of the layout, once made (pages come one by one).
    elements: Option<Arc<Vec<u32>>>,
}

struct Built {
    buffer: ID3D12Resource,
    /// Per arena copy: its buffer, its address on the card, the pairs' address, how many.
    groups: Vec<(ID3D12Resource, u64, u64, u32)>,
    tables: u64,
}

// SAFETY: D3D12 objects are free-threaded; the rest is plain data under the mutex.
unsafe impl Send for Marked {}

static MARKED: Mutex<Option<HashMap<usize, Marked>>> = Mutex::new(None);
/// The marked textures, for the check made at every view a draw writes.
static MARKED_SET: RwLock<Option<HashSet<usize>>> = RwLock::new(None);
/// Marked pages: the texture.
static OWNERS: Mutex<Option<HashMap<u64, usize>>> = Mutex::new(None);
static PAGES: AtomicUsize = AtomicUsize::new(0);
/// Textures marked since a pass last ran: their texels go to their pages
/// with the next list's pass, whether a write is noted or not (rtcq1: two
/// textures written before they were marked, or by nothing noted, held title
/// memory's bytes at their pages all run).
static FRESH: Mutex<Vec<usize>> = Mutex::new(Vec::new());

/// Whether shaders read `resource`'s memory by address.
pub(crate) fn marked(resource: usize) -> bool {
    armed() && MARKED_SET.read().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|s| s.contains(&resource))
}

/// Whether pages may still be marked.
pub(crate) fn pages_left() -> bool {
    PAGES.load(Ordering::Relaxed) < MOST
}

/// Title page `page` was given the page at byte `offset` of arena copy
/// `copy`: marked if it lies in a texture the host writes.
///
/// With `mark` (a page a program that only reads found empty) the texture is
/// marked if it is not, and so are its twins (textures of the same kind: the
/// title's ping-pong pairs, read by address in turns); the title ranges of
/// the textures marked now are returned, so that the caller gives their
/// pages held already ([`page_in_marked`]) too. Without `mark`, a page of a
/// texture marked already joins it. All held pages of a marked texture get
/// its texels: rtcm1 (only the pages found empty) blinked light/dark every
/// other frame where one texture of a pair had a page with texels and the
/// other the same page held earlier without.
pub(crate) fn held(page: u64, copy: &Arc<Shadow>, offset: u64, mark: bool) -> Vec<(u64, u64)> {
    let mut spans = Vec::new();
    let none_marked = || MARKED_SET.read().unwrap_or_else(|e| e.into_inner()).as_ref().is_none_or(HashSet::is_empty);
    if !pages_left() || (!mark && none_marked()) {
        return spans;
    }
    let Some((resource, start, title_format, layout)) = crate::resource::card_texture_at(page * PAGE) else {
        return spans;
    };
    let mut g = MARKED.lock().unwrap_or_else(|e| e.into_inner());
    let map = g.get_or_insert_with(HashMap::new);
    if !map.contains_key(&resource) {
        if !mark {
            return spans;
        }
        let Some(format) = format(crate::resource::pc_format(title_format)).filter(|f| f.bytes == layout.desc.element_bytes) else {
            static ONCE: std::sync::Once = std::sync::Once::new();
            ONCE.call_once(|| tracing::info!(title_format, "texels by address: a texture of a format not done is read by address (first one; left out)"));
            return spans;
        };
        // (Too big to make tables for at once, or a layout with no addressing here.)
        if layout.size > BIGGEST || !layout.addressable() || layout.desc.block != 1 || layout.slices != 1 {
            return spans;
        }
        let twins = crate::resource::card_textures_like(resource);
        for (r, at, l) in std::iter::once((resource, start, layout.clone())).chain(twins) {
            if map.contains_key(&r) {
                continue;
            }
            spans.push((at, l.size));
            let (size, mips, swizzle) = (l.size, l.desc.mips, l.desc.swizzle.0);
            diag::marked(r, at, r != resource);
            map.insert(r, Marked { start: at, format, layout: l, pages: BTreeMap::new(), built: None, elements: None });
            FRESH.lock().unwrap_or_else(|e| e.into_inner()).push(r);
            MARKED_SET.write().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashSet::new).insert(r);
            static SAID: AtomicU32 = AtomicU32::new(0);
            // (Every mark up to 1024: rtcv1/rtclu1, the runs with the rainbow face, marked kinds
            // the first 64 lines of the clean runs did not show; a full list tells them apart.)
            if SAID.fetch_add(1, Ordering::Relaxed) < 1024 {
                tracing::info!(
                    texture = format_args!("{r:#x}"),
                    kind = ?crate::resource::texture_kind(r as crate::object::This),
                    at = format_args!("{at:#x}"),
                    size,
                    mips,
                    swizzle,
                    frame = crate::frame::current(),
                    twin = r != resource,
                    "texels by address: shaders read a texture the host writes by address; its texels go there when written"
                );
            }
        }
    }
    let m = map.get_mut(&resource).expect("just made");
    match m.pages.insert(page, (copy.clone(), offset)) {
        None => {
            m.built = None;
            // (A page held after the texture's last write gets its texels now: rtcl1
            // 267fb0000 written once at f1116, 4 of its 6 pages held later.)
            FRESH.lock().unwrap_or_else(|e| e.into_inner()).push(resource);
            PAGES.fetch_add(1, Ordering::Relaxed);
            OWNERS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(page, resource);
        }
        // Held again at another place: the pass writes there from now on, not
        // over the old place (which other title memory may hold by then).
        Some((old, at)) if !Arc::ptr_eq(&old, copy) || at != offset => {
            m.built = None;
            FRESH.lock().unwrap_or_else(|e| e.into_inner()).push(resource);
            static SAID: AtomicU32 = AtomicU32::new(0);
            let n = SAID.fetch_add(1, Ordering::Relaxed) + 1;
            if n <= 8 || n.is_power_of_two() {
                tracing::info!(n, page = format_args!("{:#x}", page * PAGE), frame = crate::frame::current(), "texels by address: a marked page held at another place");
            }
        }
        Some(_) => {}
    }
    spans
}

/// Pages `[first, end)` are the structure builder's: none of them is
/// given texels any more.
pub(crate) fn unmark(first: u64, end: u64) {
    let gone: Vec<(u64, usize)> = {
        let mut owners = OWNERS.lock().unwrap_or_else(|e| e.into_inner());
        let Some(owners) = owners.as_mut() else { return };
        (first..end).filter_map(|p| owners.remove(&p).map(|r| (p, r))).collect()
    };
    if gone.is_empty() {
        return;
    }
    let mut g = MARKED.lock().unwrap_or_else(|e| e.into_inner());
    for (page, resource) in gone {
        if let Some(m) = g.as_mut().and_then(|map| map.get_mut(&resource))
            && m.pages.remove(&page).is_some()
        {
            m.built = None;
            PAGES.fetch_sub(1, Ordering::Relaxed);
        }
    }
    static SAID: AtomicU32 = AtomicU32::new(0);
    let n = SAID.fetch_add(1, Ordering::Relaxed) + 1;
    if n <= 8 || n.is_power_of_two() {
        tracing::info!(n, first = format_args!("{:#x}", first * PAGE), frame = crate::frame::current(), "texels by address: pages the builder names are left to it");
    }
}

/// The title released `resource`.
pub(crate) fn released(resource: usize) {
    if !armed() {
        return;
    }
    let Some(m) = MARKED.lock().unwrap_or_else(|e| e.into_inner()).as_mut().and_then(|map| map.remove(&resource)) else {
        return;
    };
    if let Some(s) = MARKED_SET.write().unwrap_or_else(|e| e.into_inner()).as_mut() {
        s.remove(&resource);
    }
    let mut owners = OWNERS.lock().unwrap_or_else(|e| e.into_inner());
    for page in m.pages.keys() {
        if let Some(o) = owners.as_mut() {
            o.remove(page);
        }
    }
    PAGES.fetch_sub(m.pages.len(), Ordering::Relaxed);
}

/// The tables and pairs of `m`'s pages, made now if not yet.
fn build(m: &mut Marked) -> Option<Arc<Built>> {
    if let Some(b) = &m.built {
        return Some(b.clone());
    }
    let host = crate::host::host()?;
    let started = std::time::Instant::now();
    if m.elements.is_none() {
        m.elements = Some(Arc::new(elements(&m.layout)?));
    }
    let elements = m.elements.clone()?;
    let pages: Vec<u64> = m.pages.keys().copied().collect();
    let tables = tables(&elements, m.format.bytes, m.start, &pages);
    // Pairs, grouped by arena copy.
    let mut groups: Vec<(Arc<Shadow>, Vec<[u32; 2]>)> = Vec::new();
    for (i, (_, (copy, offset))) in m.pages.iter().enumerate() {
        let pair = [i as u32, u32::try_from(*offset).ok()?];
        match groups.iter_mut().find(|g| Arc::ptr_eq(&g.0, copy)) {
            Some(g) => g.1.push(pair),
            None => groups.push((copy.clone(), vec![pair])),
        }
    }
    let pairs: usize = groups.iter().map(|g| g.1.len()).sum();
    let bytes = (tables.len() + pairs * 2) * 4;
    let (buffer, data) = host.mapped_card_buffer(bytes as u64, false).or_else(|| host.shared_buffer(bytes as u64))?;
    // SAFETY: a fresh mapping of `bytes` bytes.
    let out = unsafe { std::slice::from_raw_parts_mut(data.cast::<u32>(), bytes / 4) };
    out[..tables.len()].copy_from_slice(&tables);
    // SAFETY: a live buffer.
    let base = unsafe { buffer.GetGPUVirtualAddress() };
    let mut at = tables.len();
    let mut made = Vec::new();
    for (copy, list) in &groups {
        let va = base + at as u64 * 4;
        for p in list {
            out[at..at + 2].copy_from_slice(p);
            at += 2;
        }
        made.push((copy.buffer.clone(), copy.gpu(copy.span().0), va, list.len() as u32));
    }
    tracing::info!(
        pages = pages.len(),
        arenas = groups.len(),
        ms = started.elapsed().as_secs_f64() * 1e3,
        "texels by address: tables made for a texture"
    );
    let built = Arc::new(Built { buffer, groups: made, tables: base });
    m.built = Some(built.clone());
    Some(built)
}

/// `resource`'s host texture and its levels, made readable in `list`, if it
/// is a plain 2D texture shaders may read (not depth, not multisampled, no
/// array), viewed in the title's format: its own, or of its typeless family.
fn host_texture(list: &HostList, resource: usize, m: &Marked) -> Option<(ID3D12Resource, u16)> {
    let texture = crate::resource::host_resource(resource as crate::object::This)?;
    // SAFETY: a live texture.
    let desc = unsafe { texture.GetDesc() };
    const DEPTH_STENCIL: i32 = D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL.0;
    const NO_READS: i32 = D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE.0;
    if desc.Dimension != D3D12_RESOURCE_DIMENSION_TEXTURE2D
        || desc.DepthOrArraySize != 1
        || desc.SampleDesc.Count != 1
        || desc.Flags.0 & (DEPTH_STENCIL | NO_READS) != 0
    {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| tracing::info!(flags = desc.Flags.0, "texels by address: a host texture that is not a plain 2D shader-readable one is left out (first one)"));
        return None;
    }
    if desc.Format != m.format.view && Some(desc.Format.0 as u32) != typeless(m.format.view.0 as u32) {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| tracing::info!(host = desc.Format.0, title = m.format.view.0, "texels by address: a host texture in another format is left out (first one)"));
        return None;
    }
    const NON_PIXEL_SHADER_RESOURCE: u32 = 0x40;
    crate::list::ensure_state(list, resource as crate::object::This, NON_PIXEL_SHADER_RESOURCE);
    Some((texture.clone(), desc.MipLevels))
}

/// Whether a walker's bind sets all its bindings again (`VICTORY_TEX_REBIND`,
/// default on; `crate::draw::State::bind`). Since 11-30 whether
/// `VICTORY_TEX_BY_ADDRESS` is set or not (before: only while it was set, so
/// the play launchers set it to `0`).
pub(crate) fn rebind_walkers() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("VICTORY_TEX_REBIND").map_or(true, |v| v != "0"))
}

/// The pass's programs, made once.
fn pipes(device: &ID3D12Device) -> Option<&'static Pipes> {
    static PIPES: OnceLock<Option<Pipes>> = OnceLock::new();
    PIPES
        .get_or_init(|| Pipes::new(device).inspect_err(|e| tracing::warn!(error = %e, "texels by address: the pass did not compile")).ok())
        .as_ref()
}

/// Before `list`'s next program that reads by address, and when it closes:
/// the marked textures it wrote get their texels into their pages. Whether
/// anything was recorded: the pass replaces the list's heaps, compute root
/// signature, pipeline and compute root arguments; the title's heaps are set
/// again right after it and its next draw or dispatch sets the rest
/// ([`HostList::bindings_replaced`]).
pub(crate) fn flush(list: &HostList) -> bool {
    if !armed() {
        return false;
    }
    let mut textures = list.take_tile_outs();
    if !on() {
        return false;
    }
    for r in std::mem::take(&mut *FRESH.lock().unwrap_or_else(|e| e.into_inner())) {
        if !textures.contains(&r) {
            textures.push(r);
        }
    }
    if textures.is_empty() {
        return false;
    }
    let Some(host) = crate::host::host() else { return false };
    let Some(pipes) = pipes(&host.device) else {
        return false;
    };
    let mut recorded = false;
    let mut g = MARKED.lock().unwrap_or_else(|e| e.into_inner());
    let Some(map) = g.as_mut() else { return false };
    for resource in textures {
        let Some(m) = map.get_mut(&resource) else { continue };
        if m.pages.is_empty() {
            continue;
        }
        let Some(built) = build(m) else { continue };
        let Some((texture, levels)) = host_texture(list, resource, m) else { continue };
        for (arena, dst, pairs, count) in &built.groups {
            pipes.record(&host.device, &list.list, &texture, levels, m.format, built.tables, *pairs, *count, *dst);
            list.keep(arena);
        }
        list.keep(&built.buffer);
        recorded = true;
        diag::flushed(list, resource, m.start, m.pages.len());
        static DONE: AtomicU32 = AtomicU32::new(0);
        let n = DONE.fetch_add(1, Ordering::Relaxed);
        if n < 8 || n.is_power_of_two() {
            tracing::info!(n, pages = m.pages.len(), "texels by address: a written texture's texels went to its pages");
        }
    }
    if recorded {
        list.keep(&pipes.heap);
        list.bindings_replaced();
    }
    recorded
}

/// Diagnostics of the pass (rtc lane, 11-29; off unless asked, with
/// `VICTORY_TEX_BY_ADDRESS` set):
///
/// - `VICTORY_RTC_ORDER=1`: per list that did anything with marked textures
///   or walkers, at its close, what in order (`rtc_order`): `W:<program>><texture>`
///   a draw or dispatch wrote it, `C><texture>` a copy or resolve did,
///   `F:<texture>/<pages>` its texels went to its pages, `R:<program>` a walker
///   was bound, `P` the probe below; and per submission its lists' numbers
///   (`rtc_submit`).
/// - `VICTORY_RTC_PROBE=1`: right before the first walker of each frame, one
///   page of the first two marked textures of a kind (`VICTORY_RTC_PROBE_KIND`,
///   default 1280x2560x26: the irradiance cache pair), at the same place in
///   both, is copied as the card holds it, with the pass's bytes of both
///   textures as they are then; 8 frames later each page is classed
///   (`rtc_probe`): `this` (its texture's texels now), `last` (its texels at
///   the probe before), `twin` (the other texture's now), `zero`, `cpu` (what
///   the arena's CPU side held), `other`.
/// - `VICTORY_RTC_FRAMES=<from>-<to>`: frames logged (default all).
pub(crate) mod diag {
    use super::*;
    use std::cell::Cell;
    use std::sync::atomic::{AtomicBool, AtomicU64};

    fn flag(name: &str) -> bool {
        std::env::var(name).is_ok_and(|v| v == "1")
    }

    fn order() -> bool {
        static ON: OnceLock<bool> = OnceLock::new();
        *ON.get_or_init(|| armed() && flag("VICTORY_RTC_ORDER"))
    }

    fn probing() -> bool {
        static ON: OnceLock<bool> = OnceLock::new();
        *ON.get_or_init(|| armed() && flag("VICTORY_RTC_PROBE"))
    }

    fn window() -> bool {
        static W: OnceLock<(u64, u64)> = OnceLock::new();
        let w = *W.get_or_init(|| {
            std::env::var("VICTORY_RTC_FRAMES")
                .ok()
                .and_then(|v| {
                    let (a, b) = v.split_once('-')?;
                    Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
                })
                .unwrap_or((0, u64::MAX))
        });
        let f = crate::frame::current();
        f >= w.0 && f <= w.1
    }

    thread_local! {
        /// The program of the draw or dispatch being bound (first 8 digits of its last shader's hash).
        static PROGRAM: Cell<u32> = const { Cell::new(0) };
    }

    /// A draw or dispatch of host pipeline `name` is being bound.
    pub(crate) fn program(name: &str) {
        if order() {
            let hash = name
                .split(|c: char| !c.is_ascii_hexdigit())
                .filter(|w| w.len() == 16)
                .last()
                .and_then(|w| u32::from_str_radix(&w[..8], 16).ok())
                .unwrap_or(0);
            PROGRAM.set(hash);
        }
    }

    /// Marked textures: where their memory starts.
    static STARTS: Mutex<Option<HashMap<usize, u64>>> = Mutex::new(None);

    pub(super) fn marked(resource: usize, start: u64, _twin: bool) {
        if order() || probing() {
            STARTS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(resource, start);
        }
    }

    fn start_of(resource: usize) -> u64 {
        STARTS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|s| s.get(&resource).copied()).unwrap_or(0)
    }

    /// A draw or dispatch being prepared writes marked texture `resource`.
    pub(crate) fn wrote(list: &HostList, resource: usize) {
        if order() && window() {
            list.rtc_note(b'W', PROGRAM.get(), start_of(resource));
        }
        if probing() {
            WRITES.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(resource, crate::frame::current());
        }
    }

    static WRITES: Mutex<Option<HashMap<usize, u64>>> = Mutex::new(None);

    fn last_write(resource: usize) -> u64 {
        WRITES.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|g| g.get(&resource).copied()).unwrap_or(0)
    }

    /// The pass's CHECK variant of `texture` against the pages `pairs` names:
    /// per page, the dwords that differ are counted at `counts` on.
    #[allow(clippy::too_many_arguments)]
    fn record_check(
        device: &ID3D12Device,
        list: &HostList,
        pipes: &Pipes,
        check: &(ID3D12RootSignature, ID3D12PipelineState, ID3D12PipelineState),
        texture: &ID3D12Resource,
        levels: u16,
        f: Format,
        tables: u64,
        pairs: u64,
        count: u32,
        dst: u64,
        counts: u64,
    ) {
        let slot = pipes.next.fetch_add(1, Ordering::Relaxed) % SLOTS;
        // SAFETY: our heap and a live texture; an open list.
        unsafe {
            let mut cpu = pipes.heap.GetCPUDescriptorHandleForHeapStart();
            cpu.ptr += (slot * pipes.step) as usize;
            let mut gpu = pipes.heap.GetGPUDescriptorHandleForHeapStart();
            gpu.ptr += u64::from(slot * pipes.step);
            let view = D3D12_SHADER_RESOURCE_VIEW_DESC {
                Format: f.view,
                ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
                Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                    Texture2D: D3D12_TEX2D_SRV { MostDetailedMip: 0, MipLevels: u32::from(levels.max(1)), ..Default::default() },
                },
            };
            device.CreateShaderResourceView(texture, Some(&view), cpu);
            let l = &list.list;
            l.SetDescriptorHeaps(&[Some(pipes.heap.clone())]);
            l.SetComputeRootSignature(&check.0);
            l.SetPipelineState(if f.uint { &check.2 } else { &check.1 });
            let constants = [(PAGE / u64::from(f.bytes)) as u32, f.bytes, f.kind, 0];
            l.SetComputeRoot32BitConstants(0, 4, constants.as_ptr().cast(), 0);
            l.SetComputeRootDescriptorTable(1, gpu);
            l.SetComputeRootShaderResourceView(2, tables);
            l.SetComputeRootShaderResourceView(3, pairs);
            l.SetComputeRootUnorderedAccessView(4, dst);
            l.SetComputeRootUnorderedAccessView(5, counts);
            l.Dispatch((PAGE / 4 / 64) as u32, count, 1);
            let barrier = D3D12_RESOURCE_BARRIER {
                Type: D3D12_RESOURCE_BARRIER_TYPE_UAV,
                Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
                Anonymous: D3D12_RESOURCE_BARRIER_0 { UAV: std::mem::ManuallyDrop::new(D3D12_RESOURCE_UAV_BARRIER { pResource: std::mem::ManuallyDrop::new(None) }) },
            };
            l.ResourceBarrier(&[barrier]);
        }
    }

    /// A clear of title texture `resource` as a target.
    pub(crate) fn cleared(list: &HostList, resource: usize) {
        if order() && window() && super::marked(resource) {
            list.rtc_note(b'K', 0, start_of(resource));
        }
    }

    /// A copy or resolve into title texture `resource`.
    pub(crate) fn copied(list: &HostList, resource: usize) {
        if order() && window() && super::marked(resource) {
            list.rtc_note(b'C', 0, start_of(resource));
        }
    }

    /// Per texture, its last pass: the frame and how many in that frame.
    static FLUSHES: Mutex<Option<HashMap<usize, (u64, u32)>>> = Mutex::new(None);

    pub(super) fn flushed(list: &HostList, resource: usize, start: u64, pages: usize) {
        if order() && window() {
            list.rtc_note(b'F', pages as u32, start);
        }
        if probing() {
            let f = crate::frame::current();
            let mut g = FLUSHES.lock().unwrap_or_else(|e| e.into_inner());
            let e = g.get_or_insert_with(HashMap::new).entry(resource).or_insert((f, 0));
            if e.0 != f {
                *e = (f, 0);
            }
            e.1 += 1;
        }
    }

    fn last_flush(resource: usize) -> (u64, u32) {
        FLUSHES.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|g| g.get(&resource).copied()).unwrap_or((0, 0))
    }

    static SEQ: AtomicU64 = AtomicU64::new(0);

    /// `list` closes.
    pub(crate) fn closed(list: &HostList) {
        if !order() {
            return;
        }
        let seq = SEQ.fetch_add(1, Ordering::Relaxed) + 1;
        let events = list.rtc_close(seq);
        if events.is_empty() {
            list.rtc_seq();
            return;
        }
        let mut text = String::new();
        for (kind, program, texture, n) in events {
            use std::fmt::Write;
            let _ = match kind {
                b'W' => write!(text, " W:{program:08x}>{texture:x}"),
                b'C' => write!(text, " C>{texture:x}"),
                b'K' => write!(text, " K>{texture:x}"),
                b'F' => write!(text, " F:{texture:x}/{program}"),
                b'R' => write!(text, " R:{program:08x}"),
                b'P' => write!(text, " P>{texture:x}"),
                _ => write!(text, " ?"),
            };
            if n > 1 {
                let _ = write!(text, "*{n}");
            }
        }
        tracing::info!("rtc_order f={} seq={} list={:#x}{}", crate::frame::current(), seq, std::ptr::from_ref(list) as usize, text);
    }

    /// `runs` are submitted, in order.
    pub(crate) fn submitted(runs: &[&HostList], late: bool) {
        if !order() {
            return;
        }
        let seqs: Vec<String> = runs.iter().enumerate().filter_map(|(i, l)| Some((i, l.rtc_seq())).filter(|s| s.1 != 0)).map(|(i, s)| format!("{i}:{s}")).collect();
        if seqs.is_empty() {
            return;
        }
        tracing::info!("rtc_submit f={} late={} lists={} seqs={}", crate::frame::current(), late, runs.len(), seqs.join(","));
    }

    /// A walker is being bound in `list`: noted, and the probe recorded
    /// before the frame's first. Whether the probe replaced the list's
    /// bindings (then [`HostList::bindings_replaced`]).
    pub(crate) fn walker(list: &HostList) -> bool {
        if order() && window() {
            list.rtc_note(b'R', PROGRAM.get(), 0);
        }
        let replaced = probing() && window() && probe(list);
        if replaced {
            list.bindings_replaced();
        }
        replaced
    }

    const RING: usize = 16;
    /// A probe is read so many frames after it was recorded.
    const AGE: u64 = 8;
    const P: usize = PAGE as usize;

    const COPY: &str = r#"
#define RS "RootConstants(num32BitConstants=4,b0), UAV(u0), UAV(u1)"
cbuffer C : register(b0) { uint to; uint cookie; uint at; uint mode; };
RWByteAddressBuffer src : register(u0);
RWByteAddressBuffer dst : register(u1);
[RootSignature(RS)]
[numthreads(64, 1, 1)]
void main(uint3 g : SV_GroupID, uint3 t : SV_GroupThreadID) {
    uint b = (g.x * 64 + t.x) * 4;
    if (mode == 1) {
        if (b == 0) { dst.Store2(at, uint2(cookie, 0xC0FFEE)); }
        return;
    }
    dst.Store(to + b, src.Load(b));
}
"#;

    struct Slot {
        /// Pages: A as the card held it, B so, A's pass, B's pass; then the cookie.
        buffer: ID3D12Resource,
        data: *mut u8,
        pairs: ID3D12Resource,
        pairs_data: *mut u8,
        frame: u64,
        pending: bool,
        k: u64,
        starts: [u64; 2],
        /// Whether B's page was copied, and B's pass made.
        b_page: bool,
        b_pass: bool,
        cpu: [Vec<u8>; 2],
        flushes: [(u64, u32); 2],
        /// Per marked page checked: dwords that differ from its texture's texels.
        counts: ID3D12Resource,
        counts_data: *mut u8,
        /// The textures checked, in order: start, pages, last pass and last write (frames).
        checked: Vec<(u64, u32, u64, u64)>,
    }

    struct Probe {
        slots: Vec<Slot>,
        next: usize,
        k: Option<u64>,
        /// The last probe read: its frame, A's pass, B's pass.
        prev: Option<(u64, Vec<u8>, Vec<u8>)>,
        copy: (ID3D12RootSignature, ID3D12PipelineState),
        /// The pass's CHECK variant: root signature, float and integer programs.
        check: (ID3D12RootSignature, ID3D12PipelineState, ID3D12PipelineState),
    }

    // SAFETY: D3D12 objects are free-threaded; the mappings are ours, under the mutex.
    unsafe impl Send for Probe {}

    static PROBE: Mutex<Option<Probe>> = Mutex::new(None);
    static FAILED: AtomicBool = AtomicBool::new(false);
    static LAST: AtomicU64 = AtomicU64::new(u64::MAX);

    fn kind() -> (u64, u32, u32) {
        static K: OnceLock<(u64, u32, u32)> = OnceLock::new();
        *K.get_or_init(|| {
            std::env::var("VICTORY_RTC_PROBE_KIND")
                .ok()
                .and_then(|v| {
                    let mut it = v.split('x').map(|p| p.trim().parse::<u64>().ok());
                    Some((it.next()??, it.next()?? as u32, it.next()?? as u32))
                })
                .unwrap_or((1280, 2560, 26))
        })
    }

    fn make(host: &crate::host::Host) -> Option<Probe> {
        let copy = compile_source(&host.device, COPY).inspect_err(|e| tracing::warn!(error = %e, "rtc_probe: the copy did not compile")).ok()?;
        let (root, floats) = compile_source(&host.device, &format!("#define CHECK 1\n{SOURCE}"))
            .inspect_err(|e| tracing::warn!(error = %e, "rtc_probe: the check did not compile"))
            .ok()?;
        let (_, ints) = compile_source(&host.device, &format!("#define CHECK 1\n#define UINT 1\n{SOURCE}")).ok()?;
        let mut slots = Vec::new();
        for _ in 0..RING {
            let (buffer, data) = host.shared_buffer(4 * PAGE + 256)?;
            let (pairs, pairs_data) = host.shared_buffer(256)?;
            let (counts, counts_data) = host.shared_buffer(MOST as u64 * 4)?;
            slots.push(Slot {
                buffer,
                data,
                pairs,
                pairs_data,
                frame: 0,
                pending: false,
                k: 0,
                starts: [0; 2],
                b_page: false,
                b_pass: false,
                cpu: [Vec::new(), Vec::new()],
                flushes: [(0, 0); 2],
                counts,
                counts_data,
                checked: Vec::new(),
            });
        }
        Some(Probe { slots, next: 0, k: None, prev: None, copy, check: (root, floats, ints) })
    }

    fn dispatch_copy(list: &HostList, copy: &(ID3D12RootSignature, ID3D12PipelineState), src: u64, dst: u64, constants: [u32; 4], groups: u32) {
        // SAFETY: an open list; live buffers.
        unsafe {
            list.list.SetComputeRootSignature(&copy.0);
            list.list.SetPipelineState(&copy.1);
            list.list.SetComputeRoot32BitConstants(0, 4, constants.as_ptr().cast(), 0);
            list.list.SetComputeRootUnorderedAccessView(1, src);
            list.list.SetComputeRootUnorderedAccessView(2, dst);
            list.list.Dispatch(groups, 1, 1);
            let barrier = D3D12_RESOURCE_BARRIER {
                Type: D3D12_RESOURCE_BARRIER_TYPE_UAV,
                Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
                Anonymous: D3D12_RESOURCE_BARRIER_0 { UAV: std::mem::ManuallyDrop::new(D3D12_RESOURCE_UAV_BARRIER { pResource: std::mem::ManuallyDrop::new(None) }) },
            };
            list.list.ResourceBarrier(&[barrier]);
        }
    }

    fn same(a: &[u8], b: &[u8]) -> u32 {
        if a.len() != b.len() || a.is_empty() {
            return 0;
        }
        let eq = a.chunks_exact(4).zip(b.chunks_exact(4)).filter(|(x, y)| x == y).count();
        (eq * 1000 / (a.len() / 4)) as u32
    }

    fn zeros(a: &[u8]) -> u32 {
        let z = a.chunks_exact(4).filter(|x| *x == [0u8; 4]).count();
        (z * 1000 / (a.len() / 4).max(1)) as u32
    }

    fn classify(page: &[u8], now: &[u8], prev: Option<&[u8]>, twin: Option<&[u8]>, cpu: &[u8]) -> String {
        let n = same(page, now);
        let pv = prev.map_or(0, |p| same(page, p));
        let tw = twin.map_or(0, |t| same(page, t));
        let z = zeros(page);
        let c = same(page, cpu);
        let class = if n == 1000 {
            "this"
        } else if pv == 1000 {
            "last"
        } else if tw == 1000 {
            "twin"
        } else if z == 1000 {
            "zero"
        } else if c == 1000 {
            "cpu"
        } else {
            "other"
        };
        format!("{class}[now {n} prev {pv} twin {tw} zero {z} cpu {c}]")
    }

    /// Probes old enough are read and classed, oldest first.
    fn harvest(p: &mut Probe, now: u64) {
        let Probe { slots, prev, .. } = p;
        let mut ready: Vec<usize> = (0..slots.len()).filter(|&i| slots[i].pending && slots[i].frame + AGE <= now).collect();
        ready.sort_by_key(|&i| slots[i].frame);
        for i in ready {
            let s = &mut slots[i];
            s.pending = false;
            // SAFETY: our mapping of 4 pages and more; the card is done with it (cookie).
            let bytes = unsafe { std::slice::from_raw_parts(s.data.cast_const(), 4 * P + 16) };
            let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap_or([0; 4]));
            if word(4 * P) != s.frame as u32 || word(4 * P + 4) != 0xC0FFEE {
                tracing::info!("rtc_probe f={} notdone", s.frame);
                continue;
            }
            {
                // SAFETY: our mapping of MOST dwords; the card is done with it.
                let counts = unsafe { std::slice::from_raw_parts(s.counts_data.cast::<u32>().cast_const(), MOST) };
                let (mut at, mut pages, mut bad_pages) = (0usize, 0u32, 0u32);
                let mut bad = Vec::new();
                for &(start, n, flushed, written) in &s.checked {
                    let c = &counts[at..at + n as usize];
                    at += n as usize;
                    pages += n;
                    let b = c.iter().filter(|&&x| x != 0).count() as u32;
                    if b > 0 {
                        bad_pages += b;
                        let most = c.iter().max().copied().unwrap_or(0);
                        let age = |f: u64| if f == 0 { "-".to_string() } else { (s.frame as i64 - f as i64).to_string() };
                        bad.push(format!("{start:x}:{b}/{n}:{most}:F{}:W{}", age(flushed), age(written)));
                    }
                }
                tracing::info!(
                    "rtc_check f={} textures={} pages={} bad_textures={} bad_pages={} {}",
                    s.frame,
                    s.checked.len(),
                    pages,
                    bad.len(),
                    bad_pages,
                    bad.join(" ")
                );
            }
            let (pa, pb, an, bn) = (&bytes[..P], &bytes[P..2 * P], &bytes[2 * P..3 * P], &bytes[3 * P..4 * P]);
            let before = prev.as_ref();
            let a = classify(pa, an, before.map(|b| &b.1[..]), s.b_pass.then_some(bn), &s.cpu[0]);
            let b = if s.b_page && s.b_pass {
                classify(pb, bn, before.map(|b| &b.2[..]), Some(an), &s.cpu[1])
            } else {
                format!("none(page {} pass {})", s.b_page, s.b_pass)
            };
            let moved = |now: &[u8], was: Option<&Vec<u8>>| was.map_or(-1, |w| 1000 - same(now, w) as i64);
            tracing::info!(
                "rtc_probe f={} k={} A={:#x} B={:#x} a={} b={} a_moved={} b_moved={} prev_f={} flushA={}/{} flushB={}/{}",
                s.frame,
                s.k,
                s.starts[0],
                s.starts[1],
                a,
                b,
                moved(an, before.map(|b| &b.1)),
                moved(bn, before.map(|b| &b.2)),
                before.map_or(0, |b| b.0),
                s.flushes[0].0,
                s.flushes[0].1,
                s.flushes[1].0,
                s.flushes[1].1
            );
            *prev = Some((s.frame, an.to_vec(), bn.to_vec()));
        }
    }

    /// `VICTORY_RTC_PROBE_PARTS`: which part of the probe runs (rtc lane bisect, 11-29:
    /// rainbow face in 0 of 7 user-save runs with the probe, 4 of 7 without):
    /// `all` (default), `reset` (only the list's bindings set again after the first
    /// walker's bind, nothing recorded), `states` (only every marked texture made a
    /// shader resource in that list, nothing else), `nocheck` (the probed pair's copies,
    /// passes and read-back, without the check of every marked texture), `locks` (none of
    /// it: only the bookkeeping the probe switch turns on, global mutexes on hot paths).
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    enum Parts {
        All,
        Reset,
        States,
        NoCheck,
        /// Only the bookkeeping `probing()` turns on (global mutexes in
        /// `wrote`, `flushed`, `marked`): no rebind, no reads.
        Locks,
    }

    fn parts() -> Parts {
        static P: OnceLock<Parts> = OnceLock::new();
        *P.get_or_init(|| {
            let p = match std::env::var("VICTORY_RTC_PROBE_PARTS").as_deref() {
                Ok("reset") => Parts::Reset,
                Ok("states") => Parts::States,
                Ok("nocheck") => Parts::NoCheck,
                Ok("locks") => Parts::Locks,
                _ => Parts::All,
            };
            tracing::info!(parts = ?p, "rtc_probe: parts (VICTORY_RTC_PROBE_PARTS)");
            p
        })
    }

    fn probe(list: &HostList) -> bool {
        let frame = crate::frame::current();
        if LAST.swap(frame, Ordering::Relaxed) == frame || FAILED.load(Ordering::Relaxed) {
            return false;
        }
        match parts() {
            Parts::Locks => return false,
            Parts::Reset => return true,
            Parts::States => {
                let mg = MARKED.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(map) = mg.as_ref() {
                    for (r, m) in map.iter().filter(|(_, m)| !m.pages.is_empty()) {
                        let _ = host_texture(list, *r, m);
                    }
                }
                return false;
            }
            Parts::All | Parts::NoCheck => {}
        }
        let Some(host) = crate::host::host() else { return false };
        let Some(pipes) = pipes(&host.device) else { return false };
        let mut g = PROBE.lock().unwrap_or_else(|e| e.into_inner());
        if g.is_none() {
            match make(host) {
                Some(p) => *g = Some(p),
                None => {
                    FAILED.store(true, Ordering::Relaxed);
                    tracing::warn!("rtc_probe: no buffers");
                    return false;
                }
            }
        }
        let Some(p) = g.as_mut() else { return false };
        harvest(p, frame);
        let at = p.next % RING;
        if p.slots[at].pending {
            return false;
        }
        let kind = kind();
        let mut mg = MARKED.lock().unwrap_or_else(|e| e.into_inner());
        let Some(map) = mg.as_mut() else { return false };
        let mut pair: Vec<(u64, usize)> = map
            .iter()
            .filter(|(r, m)| !m.pages.is_empty() && crate::resource::texture_kind(**r as crate::object::This) == Some(kind))
            .map(|(r, m)| (m.start, *r))
            .collect();
        pair.sort_unstable();
        let Some(&(a_start, ra)) = pair.first() else { return false };
        let b = pair.get(1).copied();
        let first = |start: u64| start / PAGE;
        let holds = |m: &Marked, k: u64| m.pages.contains_key(&(first(m.start) + k));
        let k = {
            let ma = &map[&ra];
            match p.k {
                Some(k) if holds(ma, k) => k,
                _ => {
                    let common = ma.pages.keys().map(|pg| pg - first(a_start)).find(|&k| b.is_some_and(|(_, rb)| holds(&map[&rb], k)));
                    let Some(k) = common.or_else(|| ma.pages.keys().next().map(|pg| pg - first(a_start))) else { return false };
                    tracing::info!(k, a = format_args!("{a_start:#x}"), b = ?b.map(|b| format!("{:#x}", b.0)), common = common.is_some(), "rtc_probe: the page probed");
                    p.k = Some(k);
                    k
                }
            }
        };
        let pa = first(a_start) + k;
        let Some(built) = map.get_mut(&ra).and_then(build) else { return false };
        let ma = &map[&ra];
        let Some(i) = ma.pages.keys().position(|&pg| pg == pa) else { return false };
        let entries = PAGE / u64::from(ma.format.bytes);
        let table = built.tables + i as u64 * entries * 4;
        let (a_copy, a_off) = ma.pages[&pa].clone();
        let alike = |mb: &Marked| mb.start % PAGE == ma.start % PAGE && mb.layout.size == ma.layout.size && mb.format == ma.format;
        let b_side = b.filter(|(_, rb)| alike(&map[rb])).map(|(bs, rb)| (rb, bs, map[&rb].pages.get(&(first(bs) + k)).cloned()));
        let Some((tex_a, levels_a)) = host_texture(list, ra, ma) else { return false };
        let tex_b = b_side.as_ref().and_then(|(rb, ..)| host_texture(list, *rb, &map[rb]));
        let format = ma.format;
        drop(mg);
        let s = &mut p.slots[at];
        let cpu_of = |copy: &Arc<Shadow>, off: u64| -> Vec<u8> {
            // SAFETY: a page of an arena of ours (its title side is memory of ours).
            unsafe { std::slice::from_raw_parts((copy.span().0 + off) as *const u8, P).to_vec() }
        };
        s.cpu[0] = cpu_of(&a_copy, a_off);
        let b_page = b_side.as_ref().and_then(|b| b.2.clone());
        s.cpu[1] = b_page.as_ref().map_or_else(Vec::new, |(c, o)| cpu_of(c, *o));
        // SAFETY: our mappings; the card is done with this slot (read back already).
        unsafe {
            let w = s.pairs_data.cast::<u32>();
            for (j, v) in [0u32, 2 * PAGE as u32, 0, 3 * PAGE as u32].into_iter().enumerate() {
                w.add(j).write(v);
            }
            std::ptr::write_bytes(s.data.add(4 * P), 0, 16);
            std::ptr::write_bytes(s.counts_data, 0, MOST * 4);
        }
        // SAFETY: live buffers.
        let (dst, pairs) = unsafe { (s.buffer.GetGPUVirtualAddress(), s.pairs.GetGPUVirtualAddress()) };
        dispatch_copy(list, &p.copy, a_copy.gpu(a_copy.span().0) + a_off, dst, [0, 0, 0, 0], (PAGE / 4 / 64) as u32);
        list.keep(&a_copy.buffer);
        if let Some((c, o)) = &b_page {
            dispatch_copy(list, &p.copy, c.gpu(c.span().0) + o, dst, [PAGE as u32, 0, 0, 0], (PAGE / 4 / 64) as u32);
            list.keep(&c.buffer);
        }
        pipes.record(&host.device, &list.list, &tex_a, levels_a, format, table, pairs, 1, dst);
        if let Some((tb, lb)) = &tex_b {
            pipes.record(&host.device, &list.list, tb, *lb, format, table, pairs + 8, 1, dst);
        }
        // Every marked page against its texture's texels now.
        s.checked.clear();
        // SAFETY: a live buffer.
        let counts = unsafe { s.counts.GetGPUVirtualAddress() };
        let mut idx = 0u64;
        {
            let mut mg = MARKED.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(map) = mg.as_mut().filter(|_| parts() == Parts::All) {
                let mut all: Vec<usize> = map.iter().filter(|(_, m)| !m.pages.is_empty()).map(|(r, _)| *r).collect();
                all.sort_by_key(|r| map[r].start);
                for r in all {
                    let Some(built) = map.get_mut(&r).and_then(build) else { continue };
                    let m = &map[&r];
                    let n = m.pages.len() as u64;
                    if idx + n > MOST as u64 {
                        break;
                    }
                    let Some((texture, levels)) = host_texture(list, r, m) else { continue };
                    let mut at = idx;
                    for (arena, adst, apairs, count) in &built.groups {
                        record_check(&host.device, list, pipes, &p.check, &texture, levels, m.format, built.tables, *apairs, *count, *adst, counts + at * 4);
                        list.keep(arena);
                        at += u64::from(*count);
                    }
                    list.keep(&built.buffer);
                    s.checked.push((m.start, n as u32, last_flush(r).0, last_write(r)));
                    idx += n;
                }
            }
        }
        list.keep(&s.counts);
        list.keep(&p.check.0);
        list.keep(&p.check.1);
        list.keep(&p.check.2);
        dispatch_copy(list, &p.copy, dst, dst, [0, frame as u32, 4 * PAGE as u32, 1], 1);
        list.keep(&s.buffer);
        list.keep(&s.pairs);
        list.keep(&pipes.heap);
        list.keep(&built.buffer);
        list.keep(&p.copy.0);
        list.keep(&p.copy.1);
        s.frame = frame;
        s.pending = true;
        s.k = k;
        s.starts = [a_start, b_side.as_ref().map_or(0, |b| b.1)];
        s.b_page = b_page.is_some();
        s.b_pass = tex_b.is_some();
        s.flushes = [last_flush(ra), b_side.as_ref().map_or((0, 0), |b| last_flush(b.0))];
        p.next += 1;
        if order() {
            list.rtc_note(b'P', 0, a_start);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    //! The pass against `victory_formats`' own tiling, byte for byte, on the
    //! software adapter: per format and layout the title's walkers read, a
    //! texture of known texels goes through the pass into a buffer prefilled
    //! with a mark, and the buffer must equal the mark with the texels tiled
    //! in by `Layout::tile`.
    use super::*;
    use victory_formats::texture::{Dimension, Swizzle, Texture, TextureDesc};
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Graphics::Dxgi::*;
    use windows::Win32::System::Threading::{CreateEventW, INFINITE, WaitForSingleObject};
    use windows::core::Interface;

    struct Rig {
        device: ID3D12Device,
        queue: ID3D12CommandQueue,
        allocator: ID3D12CommandAllocator,
        list: ID3D12GraphicsCommandList,
        fence: ID3D12Fence,
        event: HANDLE,
        done: u64,
    }

    impl Rig {
        fn new() -> Option<Rig> {
            // SAFETY: plain DXGI and D3D12 setup on the software adapter.
            unsafe {
                let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).ok()?;
                let adapter: IDXGIAdapter = factory.EnumWarpAdapter().ok()?;
                let mut device: Option<ID3D12Device> = None;
                D3D12CreateDevice(&adapter, windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0, &mut device).ok()?;
                let device = device?;
                let queue: ID3D12CommandQueue =
                    device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() }).ok()?;
                let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).ok()?;
                let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).ok()?;
                let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).ok()?;
                let event = CreateEventW(None, false, false, None).ok()?;
                Some(Rig { device, queue, allocator, list, fence, event, done: 0 })
            }
        }

        fn buffer(&self, size: u64, kind: D3D12_HEAP_TYPE, uav: bool, state: D3D12_RESOURCE_STATES) -> ID3D12Resource {
            let heap = D3D12_HEAP_PROPERTIES { Type: kind, ..Default::default() };
            let desc = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                Width: size,
                Height: 1,
                DepthOrArraySize: 1,
                MipLevels: 1,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                Flags: if uav { D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS } else { D3D12_RESOURCE_FLAG_NONE },
                ..Default::default()
            };
            let mut b: Option<ID3D12Resource> = None;
            // SAFETY: plain creation.
            unsafe { self.device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut b).unwrap() };
            b.unwrap()
        }

        fn run(&mut self) {
            self.done += 1;
            // SAFETY: our list, queue and fence.
            unsafe {
                self.list.Close().unwrap();
                self.queue.ExecuteCommandLists(&[Some(self.list.cast().unwrap())]);
                self.queue.Signal(&self.fence, self.done).unwrap();
                self.fence.SetEventOnCompletion(self.done, self.event).unwrap();
                WaitForSingleObject(self.event, INFINITE);
                self.allocator.Reset().unwrap();
                self.list.Reset(&self.allocator, None).unwrap();
            }
        }
    }

    fn transition(list: &ID3D12GraphicsCommandList, r: &ID3D12Resource, before: D3D12_RESOURCE_STATES, after: D3D12_RESOURCE_STATES) {
        let b = D3D12_RESOURCE_BARRIER {
            Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
            Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
            Anonymous: D3D12_RESOURCE_BARRIER_0 {
                Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                    // SAFETY: the same pointer, not counted; used while `r` lives.
                    pResource: unsafe { std::mem::transmute_copy(r) },
                    Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                    StateBefore: before,
                    StateAfter: after,
                }),
            },
        };
        // SAFETY: an open list.
        unsafe { list.ResourceBarrier(&[b]) };
    }

    /// Element bytes that load and pack back exactly in `dxgi`.
    fn texel(dxgi: u32, bpp: usize, n: u64) -> Vec<u8> {
        let mut x = n.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (n >> 7);
        let mut next = || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        };
        // A normal half: exponent 1..=30, positive when `positive`.
        let half = |r: u64, positive: bool| -> u16 {
            let e = 1 + (r % 30) as u16;
            let s = if positive { 0 } else { ((r >> 8) & 1) as u16 };
            (s << 15) | (e << 10) | ((r >> 16) & 0x3FF) as u16
        };
        match dxgi {
            54 => half(next(), false).to_le_bytes().to_vec(),
            34 => [half(next(), false).to_le_bytes(), half(next(), false).to_le_bytes()].concat(),
            10 => (0..4).flat_map(|_| half(next(), false).to_le_bytes()).collect(),
            41 => {
                let r = next();
                let e = 1 + (r % 254) as u32;
                ((((r >> 8) & 1) as u32) << 31 | e << 23 | ((r >> 16) as u32 & 0x7F_FFFF)).to_le_bytes().to_vec()
            }
            26 => {
                // R11G11B10: positive, exponent 1..=30.
                let ch = |r: u64, m: u32| -> u32 { (1 + (r % 30) as u32) << m | ((r >> 8) as u32 & ((1 << m) - 1)) };
                (ch(next(), 6) | ch(next(), 6) << 11 | ch(next(), 5) << 22).to_le_bytes().to_vec()
            }
            _ => (0..bpp).map(|_| next() as u8).collect(),
        }
    }

    /// One case: a texture of `dxgi`, the layout of `swizzle`, through the pass.
    fn case(rig: &mut Rig, pipes: &Pipes, dxgi: u32, w: u32, h: u32, mips: u32, swizzle: Swizzle) {
        let f = format(dxgi).unwrap();
        let t = Texture::new(&TextureDesc {
            dimension: Dimension::Tex2d,
            width: w,
            height: h,
            depth_or_array: 1,
            mips,
            format: dxgi,
            samples: 1,
            swizzle,
        })
        .unwrap();
        let layout = &t.planes[0].layout;
        let bpp = f.bytes as usize;
        assert_eq!(layout.desc.element_bytes as usize, bpp);
        // The texels, per level.
        let mut linear = Vec::new();
        for (mip, m) in layout.mips.iter().enumerate() {
            let n = (m.width * m.height) as usize;
            linear.push((0..n).flat_map(|i| texel(dxgi, bpp, (mip as u64) << 40 | i as u64)).collect::<Vec<u8>>());
        }
        // The texture, filled through an upload buffer.
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: u64::from(w),
            Height: h,
            DepthOrArraySize: 1,
            MipLevels: mips as u16,
            Format: DXGI_FORMAT(dxgi as i32),
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        };
        let mut texture: Option<ID3D12Resource> = None;
        // SAFETY: plain creation.
        unsafe { rig.device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut texture).unwrap() };
        let texture = texture.unwrap();
        let mut feet = vec![D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default(); mips as usize];
        let mut total = 0u64;
        // SAFETY: plain query into our vector.
        unsafe { rig.device.GetCopyableFootprints(&desc, 0, mips, 0, Some(feet.as_mut_ptr()), None, None, Some(&mut total)) };
        let upload = rig.buffer(total, D3D12_HEAP_TYPE_UPLOAD, false, D3D12_RESOURCE_STATE_GENERIC_READ);
        let mut data = std::ptr::null_mut();
        // SAFETY: mapping our upload buffer; rows written inside it.
        unsafe {
            upload.Map(0, None, Some(&mut data)).unwrap();
            for (mip, foot) in feet.iter().enumerate() {
                let m = &layout.mips[mip];
                let row = m.width as usize * bpp;
                for y in 0..m.height as usize {
                    let to = data.cast::<u8>().add(foot.Offset as usize + y * foot.Footprint.RowPitch as usize);
                    std::ptr::copy_nonoverlapping(linear[mip][y * row..].as_ptr(), to, row);
                }
                rig.list.CopyTextureRegion(
                    &D3D12_TEXTURE_COPY_LOCATION {
                        pResource: std::mem::transmute_copy(&texture),
                        Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: mip as u32 },
                    },
                    0,
                    0,
                    0,
                    &D3D12_TEXTURE_COPY_LOCATION {
                        pResource: std::mem::transmute_copy(&upload),
                        Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: *foot },
                    },
                    None,
                );
            }
        }
        transition(&rig.list, &texture, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE);
        // Every page of the layout, the texture's memory starting at page 16.
        let pages: Vec<u64> = (16..16 + layout.size.div_ceil(PAGE)).collect();
        let span = pages.len() as u64 * PAGE;
        let tables = tables(&elements(layout).unwrap(), f.bytes, 16 * PAGE, &pages);
        let bytes = (tables.len() + pages.len() * 2) * 4;
        let side = rig.buffer(bytes as u64, D3D12_HEAP_TYPE_UPLOAD, false, D3D12_RESOURCE_STATE_GENERIC_READ);
        // SAFETY: mapping our upload buffer of `bytes` bytes.
        unsafe {
            side.Map(0, None, Some(&mut data)).unwrap();
            let out = std::slice::from_raw_parts_mut(data.cast::<u32>(), bytes / 4);
            out[..tables.len()].copy_from_slice(&tables);
            for i in 0..pages.len() {
                out[tables.len() + 2 * i] = i as u32;
                out[tables.len() + 2 * i + 1] = (i as u64 * PAGE) as u32;
            }
        }
        // The arena, marked, and its read-back.
        const MARK: u8 = 0xAB;
        let mark = rig.buffer(span, D3D12_HEAP_TYPE_UPLOAD, false, D3D12_RESOURCE_STATE_GENERIC_READ);
        // SAFETY: mapping our upload buffer.
        unsafe {
            mark.Map(0, None, Some(&mut data)).unwrap();
            std::ptr::write_bytes(data.cast::<u8>(), MARK, span as usize);
        }
        let arena = rig.buffer(span, D3D12_HEAP_TYPE_DEFAULT, true, D3D12_RESOURCE_STATE_COPY_DEST);
        let back = rig.buffer(span, D3D12_HEAP_TYPE_READBACK, false, D3D12_RESOURCE_STATE_COPY_DEST);
        // SAFETY: an open list and live buffers.
        unsafe {
            rig.list.CopyBufferRegion(&arena, 0, &mark, 0, span);
            transition(&rig.list, &arena, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
            let tables_va = side.GetGPUVirtualAddress();
            pipes.record(
                &rig.device,
                &rig.list,
                &texture,
                mips as u16,
                f,
                tables_va,
                tables_va + tables.len() as u64 * 4,
                pages.len() as u32,
                arena.GetGPUVirtualAddress(),
            );
            transition(&rig.list, &arena, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
            rig.list.CopyBufferRegion(&back, 0, &arena, 0, span);
        }
        rig.run();
        // The console's bytes: the mark with every level tiled in.
        let mut want = vec![MARK; span as usize];
        for (mip, m) in layout.mips.iter().enumerate() {
            let row = m.width as usize * bpp;
            layout.tile(&mut want[..layout.size as usize], mip as u32, 0, &linear[mip], row, row * m.height as usize).unwrap();
        }
        // SAFETY: mapping our read-back buffer after the list ran.
        let got = unsafe {
            back.Map(0, None, Some(&mut data)).unwrap();
            std::slice::from_raw_parts(data.cast::<u8>(), span as usize).to_vec()
        };
        let wrong = got.iter().zip(&want).position(|(a, b)| a != b);
        if let Some(i) = wrong {
            let n = got.iter().zip(&want).filter(|(a, b)| a != b).count();
            eprintln!("DUMP {dxgi}: wrong bytes {n} of {}; got {:02x?} want {:02x?}", want.len(), &got[i & !15..(i & !15) + 32], &want[i & !15..(i & !15) + 32]);
        }
        assert!(
            wrong.is_none(),
            "format {dxgi} {w}x{h} mips {mips} {swizzle:?}: first wrong byte {:#x}: {:#x} vs {:#x}",
            wrong.unwrap(),
            got[wrong.unwrap()],
            want[wrong.unwrap()]
        );
    }

    #[test]
    fn texels_by_address_match_the_console_layout() {
        let Some(mut rig) = Rig::new() else {
            eprintln!("no software adapter: skipped");
            return;
        };
        let pipes = Pipes::new(&rig.device).expect("the pass compiles");
        let mut failed = Vec::new();
        // The kinds the walkers read (rtcw1), and their layouts (256-byte D, as the
        // title's unordered access textures), plus other non-XOR modes.
        for (dxgi, w, h, mips, swizzle) in [
            (42, 2304, 576, 1, Swizzle(2)),
            (42, 2048, 512, 1, Swizzle(2)),
            (54, 2304, 576, 1, Swizzle(2)),
            (26, 1280, 2560, 1, Swizzle(2)),
            (26, 640, 360, 1, Swizzle(2)),
            (41, 512, 256, 9, Swizzle(2)),
            (42, 1280, 720, 1, Swizzle(2)),
            (57, 1280, 720, 1, Swizzle(2)),
            (87, 1280, 720, 1, Swizzle(2)),
            (28, 512, 512, 1, Swizzle(10)),
            (61, 1024, 1024, 4, Swizzle(9)),
            (10, 256, 256, 1, Swizzle(2)),
            (34, 300, 200, 1, Swizzle(5)),
            // Every other format `format` does (rtcv1, a run with the counselor's rainbow face,
            // marked an 80x320 pair of DXGI 35 = R16G16_UNORM, which the pass had loaded as integers).
            (35, 80, 320, 1, Swizzle(2)),
            (36, 80, 320, 1, Swizzle(2)),
            (56, 640, 2560, 1, Swizzle(2)),
            (16, 64, 64, 1, Swizzle(2)),
            (2, 512, 512, 1, Swizzle(2)),
            (62, 1280, 720, 1, Swizzle(2)),
            (30, 256, 256, 1, Swizzle(2)),
            (17, 256, 256, 1, Swizzle(2)),
            (49, 1280, 720, 1, Swizzle(2)),
            (24, 480, 272, 1, Swizzle(2)),
            (11, 256, 256, 1, Swizzle(2)),
            (41, 256, 256, 1, Swizzle(0)),
            (16, 256, 256, 1, Swizzle(0)),
            (57, 4096, 64, 1, Swizzle(0)),
            (62, 2048, 128, 1, Swizzle(0)),
            (61, 256, 256, 1, Swizzle(0)),
            (61, 32, 32, 1, Swizzle(0)),
            (2, 1, 1, 1, Swizzle(0)),
            (34, 256, 256, 1, Swizzle(2)),
            (41, 480, 272, 1, Swizzle(2)),
            (24, 1280, 720, 1, Swizzle(2)),
        ] {
            // (All cases run; the failures are listed at the end.)
            if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| case(&mut rig, &pipes, dxgi, w, h, mips, swizzle))).is_err() {
                failed.push(format!("{dxgi} {w}x{h} mips {mips} {swizzle:?}"));
                eprintln!("FAILED {dxgi} {w}x{h} mips {mips} {swizzle:?}");
            }
        }
        assert!(failed.is_empty(), "wrong bytes for: {failed:?}");
        // The pipe and bank XOR modes (`_X`, the title's render targets) have no
        // addressing here: such a texture is left out, not given wrong bytes.
        let t = Texture::new(&TextureDesc {
            dimension: Dimension::Tex2d,
            width: 1280,
            height: 720,
            depth_or_array: 1,
            mips: 1,
            format: 42,
            samples: 1,
            swizzle: Swizzle(27),
        })
        .unwrap();
        assert!(elements(&t.planes[0].layout).is_none());
    }
}
