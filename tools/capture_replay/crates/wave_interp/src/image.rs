//! Image instructions (MIMG) over captured host textures.
//!
//! Our layer writes view records, not console T#s, into the title's descriptor tables, and
//! keeps each texture on the host in D3D12 layout. A capture names every texture a dispatch
//! binds (`texture` events: root slot and dword of its descriptor) with its copyable footprints
//! (`textures.jsonl`) and its D3D12 view (`heap_slot` events). The runner turns each one into an
//! [`Image`] and has the table record at that address read as a synthesized T# (dword 0 = the
//! image's handle, dword 7 = [`IMAGE_TAG`], sizes, levels and type in their GFX10 fields), so
//! the program's own `s_load` gets it and the MIMG instruction finds the image again.
//!
//! Texels are decoded by the view's DXGI format and the view's component mapping is applied:
//! that is what our layer feeds the card, and the console's DST_SEL is folded into it.
//!
//! Semantics: RDNA2 ISA reference guide ("Vector Memory Image Instructions", the MIMG
//! microcode format, image and sampler descriptor tables), LLVM `MIMGInstructions.td`
//! (address operand order: offset, bias, z-compare, derivatives, coordinates, lod/clamp/mip),
//! Mesa `sid.h` (T#/S# field positions), the D3D11.3 functional spec (filtering, address modes,
//! gather order, out-of-bounds loads return 0).
//!
//! Approximations: bilinear weights use 8 fractional bits; the half-border address modes act
//! as full border; anisotropy is ignored (the min/mag filter's linear/point part is used);
//! cube edges do not cross faces; implicit-derivative sampling (plain `image_sample`,
//! `_b`, `_d`) is unsupported in compute.

use crate::decode::Inst;
use crate::exec::{Ctx, Numeric, Result, Wave, atomic_op, convert_channel, pack_channel, unsupported};
use crate::float::{Round, f16_to_f32, f32_to_f16};
use std::cell::RefCell;
use std::rc::Rc;

/// Dword 7 of a synthesized T#.
pub const IMAGE_TAG: u32 = 0x474D_4956;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewDim {
    Tex1D,
    Tex1DArray,
    Tex2D,
    Tex2DArray,
    Tex2DMs,
    Tex2DMsArray,
    Tex3D,
    Cube,
    CubeArray,
}

impl ViewDim {
    /// From a D3D12 SRV (`uav` false) or UAV view dimension.
    pub fn from_d3d12(dim: u32, uav: bool) -> Option<ViewDim> {
        Some(match (dim, uav) {
            (2, _) => ViewDim::Tex1D,
            (3, _) => ViewDim::Tex1DArray,
            (4, _) => ViewDim::Tex2D,
            (5, _) => ViewDim::Tex2DArray,
            (6, false) => ViewDim::Tex2DMs,
            (7, false) => ViewDim::Tex2DMsArray,
            (8, _) => ViewDim::Tex3D,
            (9, false) => ViewDim::Cube,
            (10, false) => ViewDim::CubeArray,
            _ => return None,
        })
    }
    /// GFX10 T# TYPE.
    fn sq_type(self) -> u32 {
        match self {
            ViewDim::Tex1D => 8,
            ViewDim::Tex2D => 9,
            ViewDim::Tex3D => 10,
            ViewDim::Cube | ViewDim::CubeArray => 11,
            ViewDim::Tex1DArray => 12,
            ViewDim::Tex2DArray => 13,
            ViewDim::Tex2DMs => 14,
            ViewDim::Tex2DMsArray => 15,
        }
    }
}

/// One subresource in the host layout (a copyable footprint).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sub {
    pub offset: usize,
    pub format: u32,
    pub width: u32,
    pub height: u32,
    pub depth: u32,
    pub row_pitch: usize,
}

/// A texture as one dispatch sees it through one view.
#[derive(Clone, Debug)]
pub struct Image {
    /// The capture's texture id (bit 62 | root slot << 32 | dword).
    pub id: u64,
    pub dim: ViewDim,
    /// The view's DXGI format.
    pub format: u32,
    /// Resource mip levels and array size (1 for 3D).
    pub mips: u32,
    pub layers: u32,
    /// Footprints in subresource order (mip + layer * mips + plane * mips * layers).
    pub subs: Vec<Sub>,
    /// The resource's bytes in the host layout, shared by every view of the same resource
    /// in a dispatch (a mip chain written through one view per level).
    pub data: Rc<RefCell<Vec<u8>>>,
    pub base_mip: u32,
    pub mip_count: u32,
    pub first_layer: u32,
    pub layer_count: u32,
    /// 3D UAVs: first depth slice of the view.
    pub first_w: u32,
    pub plane: u32,
    /// D3D12 Shader4ComponentMapping (identity for UAVs).
    pub mapping: u32,
    /// False when some captured piece was missing (results are not comparable).
    pub complete: bool,
}

/// D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING.
pub const IDENTITY_MAPPING: u32 = 0x1688;

impl Image {
    /// From the D3D12 view description words our capture prints (`Shader(res, Some([..]))`
    /// for an SRV: format, dimension, mapping, pad, then the union; `Unordered(res, counter,
    /// Some([..]))` for a UAV: format, dimension, then the union). `None` desc: the whole
    /// resource with its own format.
    #[allow(clippy::too_many_arguments)]
    pub fn from_view(
        id: u64,
        uav: bool,
        desc: Option<&[u32]>,
        res_format: u32,
        res_dimension: u32,
        mips: u32,
        depth_or_array: u32,
        subs: Vec<Sub>,
        data: Vec<u8>,
    ) -> std::result::Result<Image, String> {
        let is3d = res_dimension == 4;
        let layers = if is3d { 1 } else { depth_or_array.max(1) };
        let whole = |dim| Image {
            id,
            dim,
            format: res_format,
            mips,
            layers,
            subs: subs.clone(),
            data: Rc::default(),
            base_mip: 0,
            mip_count: mips,
            first_layer: 0,
            layer_count: layers,
            first_w: 0,
            plane: 0,
            mapping: IDENTITY_MAPPING,
            complete: true,
        };
        let mut img = match desc {
            None => {
                let dim = match (res_dimension, layers > 1) {
                    (2, false) => ViewDim::Tex1D,
                    (2, true) => ViewDim::Tex1DArray,
                    (3, false) => ViewDim::Tex2D,
                    (3, true) => ViewDim::Tex2DArray,
                    (4, _) => ViewDim::Tex3D,
                    _ => return Err(format!("resource dimension {res_dimension}")),
                };
                whole(dim)
            }
            Some(d) => {
                let g = |k: usize| d.get(k).copied().unwrap_or(0);
                let dim = ViewDim::from_d3d12(g(1), uav).ok_or_else(|| format!("view dimension {} ({})", g(1), if uav { "UAV" } else { "SRV" }))?;
                let mut m = whole(dim);
                if g(0) != 0 {
                    m.format = g(0);
                }
                // -1 (all levels / slices) counts from the first one.
                let rest = |n: u32, from: u32, total: u32| if n == u32::MAX || n == 0 { total.saturating_sub(from) } else { n };
                if uav {
                    let u = 2;
                    m.mapping = IDENTITY_MAPPING;
                    m.base_mip = g(u);
                    m.mip_count = 1;
                    match dim {
                        ViewDim::Tex1D => {}
                        ViewDim::Tex1DArray | ViewDim::Tex2DArray => {
                            m.first_layer = g(u + 1);
                            m.layer_count = rest(g(u + 2), m.first_layer, layers);
                            if dim == ViewDim::Tex2DArray {
                                m.plane = g(u + 3);
                            }
                        }
                        ViewDim::Tex2D => m.plane = g(u + 1),
                        ViewDim::Tex3D => m.first_w = g(u + 1),
                        _ => {}
                    }
                } else {
                    let u = 4;
                    m.mapping = g(2);
                    let mip_view = |m: &mut Image, at: usize| {
                        m.base_mip = g(at);
                        m.mip_count = rest(g(at + 1), m.base_mip, mips);
                    };
                    match dim {
                        ViewDim::Tex1D | ViewDim::Tex3D | ViewDim::Cube => mip_view(&mut m, u),
                        ViewDim::Tex2D => {
                            mip_view(&mut m, u);
                            m.plane = g(u + 2);
                        }
                        ViewDim::Tex1DArray => {
                            mip_view(&mut m, u);
                            m.first_layer = g(u + 2);
                            m.layer_count = rest(g(u + 3), m.first_layer, layers);
                        }
                        ViewDim::Tex2DArray => {
                            mip_view(&mut m, u);
                            m.first_layer = g(u + 2);
                            m.layer_count = rest(g(u + 3), m.first_layer, layers);
                            m.plane = g(u + 4);
                        }
                        ViewDim::CubeArray => {
                            mip_view(&mut m, u);
                            m.first_layer = g(u + 2);
                            m.layer_count = rest(g(u + 3), 0, layers / 6) * 6;
                        }
                        ViewDim::Tex2DMs => {
                            m.mip_count = 1;
                        }
                        ViewDim::Tex2DMsArray => {
                            m.mip_count = 1;
                            m.first_layer = g(u);
                            m.layer_count = rest(g(u + 1), m.first_layer, layers);
                        }
                    }
                }
                m
            }
        };
        // Depth/stencil views pick their plane by format.
        match img.format {
            21 | 46 => img.plane = 0,
            22 | 47 => img.plane = 1,
            _ => {}
        }
        img.data = Rc::new(RefCell::new(data));
        Ok(img)
    }

    fn sub(&self, mip: u32, layer: u32) -> Option<&Sub> {
        let m = self.base_mip.checked_add(mip)?;
        let l = self.first_layer.checked_add(layer)?;
        if m >= self.mips || l >= self.layers {
            return None;
        }
        self.subs.get((m + l * self.mips + self.plane * self.mips * self.layers) as usize)
    }

    /// Size of view level `mip`: (width, height, depth).
    pub fn level_size(&self, mip: u32) -> Option<(u32, u32, u32)> {
        if mip >= self.mip_count {
            return None;
        }
        let s = self.sub(mip, 0)?;
        let d = if self.dim == ViewDim::Tex3D { s.depth.saturating_sub(self.first_w) } else { 1 };
        Some((s.width, s.height, d))
    }

    /// A synthesized GFX10 T# (see the module doc).
    pub fn tsharp(&self, handle: u32) -> [u32; 8] {
        let (w, h, d) = self.level_size(0).unwrap_or((1, 1, 1));
        let depth = if self.dim == ViewDim::Tex3D { d } else { self.layer_count.max(1) };
        let (w1, h1) = (w.max(1) - 1, h.max(1) - 1);
        [
            handle,
            (w1 & 3) << 30,
            (w1 >> 2) & 0xFFF | (h1 & 0x3FFF) << 14,
            4 | 5 << 3 | 6 << 6 | 7 << 9 | (self.mip_count.max(1) - 1).min(15) << 16 | self.dim.sq_type() << 28,
            (depth.max(1) - 1) & 0x1FFF,
            0,
            0,
            IMAGE_TAG,
        ]
    }
}

// ------------------------------------------------------------------------------ formats

/// Texel layout of a DXGI format: channel widths from bit 0 up, how they convert, and the
/// order fix-ups (BGRA, alpha-only, the depth/stencil planes' channel).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TexFormat {
    pub bits: &'static [u32],
    pub num: Numeric,
    pub srgb: bool,
    pub bgra: bool,
    /// The single channel is alpha (A8).
    pub alpha: bool,
    /// The single channel is green (stencil views X32_G8X24 / X24_G8).
    pub green: bool,
    pub bytes: usize,
}

pub fn tex_format(dxgi: u32) -> Option<TexFormat> {
    use Numeric::*;
    let f = |bits: &'static [u32], num| TexFormat { bits, num, srgb: false, bgra: false, alpha: false, green: false, bytes: (bits.iter().sum::<u32>() / 8) as usize };
    Some(match dxgi {
        1..=4 => f(&[32, 32, 32, 32], [Uint, Float, Uint, Sint][(dxgi - 1) as usize]),
        5..=8 => f(&[32, 32, 32], [Uint, Float, Uint, Sint][(dxgi - 5) as usize]),
        9..=14 => f(&[16, 16, 16, 16], [Uint, Float, Unorm, Uint, Snorm, Sint][(dxgi - 9) as usize]),
        15..=18 => f(&[32, 32], [Uint, Float, Uint, Sint][(dxgi - 15) as usize]),
        // D32_FLOAT_S8X24 family: plane 0 is the depth (R32), plane 1 the stencil (R8).
        19..=21 => f(&[32], Float),
        22 => TexFormat { green: true, ..f(&[8], Uint) },
        23..=25 => f(&[10, 10, 10, 2], [Uint, Unorm, Uint][(dxgi - 23) as usize]),
        26 => f(&[11, 11, 10], Float),
        27..=32 => TexFormat { srgb: dxgi == 29, ..f(&[8, 8, 8, 8], [Uint, Unorm, Unorm, Uint, Snorm, Sint][(dxgi - 27) as usize]) },
        33..=38 => f(&[16, 16], [Uint, Float, Unorm, Uint, Snorm, Sint][(dxgi - 33) as usize]),
        39..=43 => f(&[32], [Uint, Float, Float, Uint, Sint][(dxgi - 39) as usize]),
        // D24S8: plane 0 depth (24 bits UNORM in a dword), plane 1 stencil.
        44..=46 => f(&[24, 8], Unorm),
        47 => TexFormat { green: true, ..f(&[8], Uint) },
        48..=52 => f(&[8, 8], [Uint, Unorm, Uint, Snorm, Sint][(dxgi - 48) as usize]),
        53..=59 => f(&[16], [Uint, Float, Unorm, Unorm, Uint, Snorm, Sint][(dxgi - 53) as usize]),
        60..=64 => f(&[8], [Uint, Unorm, Uint, Snorm, Sint][(dxgi - 60) as usize]),
        65 => TexFormat { alpha: true, ..f(&[8], Unorm) },
        87 | 88 | 90..=93 => TexFormat { bgra: true, srgb: dxgi == 91 || dxgi == 93, ..f(&[8, 8, 8, 8], Unorm) },
        _ => return None,
    })
}

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn linear_to_srgb(c: f32) -> f32 {
    let c = if c.is_nan() { 0.0 } else { c.clamp(0.0, 1.0) };
    if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

fn one(num: Numeric) -> u32 {
    if matches!(num, Numeric::Uint | Numeric::Sint) { 1 } else { 1.0f32.to_bits() }
}

/// Texel bytes to the four channels in register form (missing: 0, alpha 1).
pub fn decode_texel(i: &Inst, f: &TexFormat, b: &[u8]) -> Result<[u32; 4]> {
    let mut x = [0u8; 16];
    x[..b.len().min(16)].copy_from_slice(&b[..b.len().min(16)]);
    let all = u128::from_le_bytes(x);
    let mut ch = [0, 0, 0, one(f.num)];
    let mut at = 0;
    for (k, &wd) in f.bits.iter().enumerate() {
        // D24S8's stencil byte is an integer.
        let num = if f.bits == [24, 8] && k == 1 { Numeric::Uint } else { f.num };
        ch[k] = convert_channel(i, (all >> at) as u64, wd, num)?;
        at += wd;
    }
    if f.bits == [24, 8] {
        ch[1] = 0;
    }
    if f.srgb {
        for c in ch.iter_mut().take(3) {
            *c = srgb_to_linear(f32::from_bits(*c)).to_bits();
        }
    }
    if f.bgra {
        ch.swap(0, 2);
    }
    if f.alpha {
        ch = [0, 0, 0, ch[0]];
    }
    if f.green {
        ch = [0, ch[0], 0, one(f.num)];
    }
    Ok(ch)
}

/// The four channels (register form) to texel bytes.
pub fn encode_texel(i: &Inst, f: &TexFormat, ch: [u32; 4]) -> Result<Vec<u8>> {
    let mut ch = ch;
    if f.alpha {
        ch[0] = ch[3];
    }
    if f.green {
        ch[0] = ch[1];
    }
    if f.bgra {
        ch.swap(0, 2);
    }
    if f.srgb {
        for c in ch.iter_mut().take(3) {
            *c = linear_to_srgb(f32::from_bits(*c)).to_bits();
        }
    }
    let mut all = 0u128;
    let mut at = 0;
    for (k, &wd) in f.bits.iter().enumerate() {
        let c = pack_channel(i, ch[k], wd, f.num)? as u128;
        let m = (1u128 << wd) - 1;
        all |= (c & m) << at;
        at += wd;
    }
    Ok(all.to_le_bytes()[..f.bytes].to_vec())
}

/// Apply a D3D12 component mapping to decoded channels.
fn remap(mapping: u32, ch: [u32; 4], num: Numeric) -> [u32; 4] {
    if mapping & 0xFFF == IDENTITY_MAPPING & 0xFFF {
        return ch;
    }
    let mut out = [0; 4];
    for (k, o) in out.iter_mut().enumerate() {
        *o = match (mapping >> (3 * k)) & 7 {
            s @ 0..=3 => ch[s as usize],
            5 => one(num),
            _ => 0,
        };
    }
    out
}

// ------------------------------------------------------------------------------ sampler

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sampler {
    pub clamp: [u32; 3],
    pub compare: u32,
    pub unnorm: bool,
    pub min_lod: f32,
    pub max_lod: f32,
    pub bias: f32,
    pub mag_linear: bool,
    pub min_linear: bool,
    /// 0 none (base level), 1 point, 2 linear.
    pub mip: u32,
    /// 0 transparent black, 1 opaque black, 2 opaque white, 3 register (read as 0).
    pub border: u32,
}

/// Decode a GFX10 S# (Mesa `sid.h` SQ_IMG_SAMP_WORD0..3).
pub fn sampler(s: [u32; 4]) -> Sampler {
    let sext = |v: u32, bits: u32| ((v << (32 - bits)) as i32) >> (32 - bits);
    Sampler {
        clamp: [s[0] & 7, s[0] >> 3 & 7, s[0] >> 6 & 7],
        compare: s[0] >> 12 & 7,
        unnorm: s[0] >> 15 & 1 != 0,
        min_lod: (s[1] & 0xFFF) as f32 / 256.0,
        max_lod: (s[1] >> 12 & 0xFFF) as f32 / 256.0,
        bias: sext(s[2] & 0x3FFF, 14) as f32 / 256.0,
        mag_linear: s[2] >> 20 & 1 != 0,
        min_linear: s[2] >> 22 & 1 != 0,
        mip: s[2] >> 26 & 3,
        border: s[3] >> 30 & 3,
    }
}

/// Texel index along one axis after the address mode; None = border.
pub fn address(i: i64, n: u32, mode: u32) -> Option<u32> {
    let n = n.max(1) as i64;
    let r = match mode {
        0 => i.rem_euclid(n),
        1 => {
            let m = i.rem_euclid(2 * n);
            if m >= n { 2 * n - 1 - m } else { m }
        }
        2 => i.clamp(0, n - 1),
        3 => (if i < 0 { -1 - i } else { i }).min(n - 1),
        4 | 6 => {
            if i < 0 || i >= n {
                return None;
            }
            i
        }
        _ => {
            let m = if i < 0 { -1 - i } else { i };
            if m >= n {
                return None;
            }
            m
        }
    };
    Some(r as u32)
}

fn border_color(s: &Sampler, num: Numeric) -> [u32; 4] {
    let o = one(num);
    match s.border {
        1 => [0, 0, 0, o],
        2 => [o, o, o, o],
        _ => [0; 4],
    }
}

fn compare(func: u32, r: f32, t: f32) -> bool {
    match func {
        0 => false,
        1 => r < t,
        2 => r == t,
        3 => r <= t,
        4 => r > t,
        5 => r != t,
        6 => r >= t,
        _ => true,
    }
}

/// Quantize a bilinear weight to 8 fractional bits.
fn weight(a: f32) -> f32 {
    (a * 256.0).floor() / 256.0
}

/// A texel-space coordinate as the texture unit holds it: fixed point with 8 fractional
/// bits, rounded to nearest (a point sample at k - 1e-7 texels reads texel k).
fn fixed(p: f32) -> f32 {
    (p * 256.0).round_ties_even() / 256.0
}

pub struct Fetcher<'a> {
    pub img: &'a Image,
    pub fmt: TexFormat,
}

impl Fetcher<'_> {
    /// Decoded, remapped channels of one texel; None when outside the subresource.
    fn texel(&self, i: &Inst, mip: u32, layer: u32, x: u32, y: u32, z: u32) -> Result<Option<[u32; 4]>> {
        let Some(s) = self.img.sub(mip, layer) else { return Ok(None) };
        let z = z + if self.img.dim == ViewDim::Tex3D { self.img.first_w } else { 0 };
        if x >= s.width || y >= s.height || z >= s.depth.max(1) {
            return Ok(None);
        }
        let at = s.offset + (z as usize * s.height as usize + y as usize) * s.row_pitch + x as usize * self.fmt.bytes;
        let d = self.img.data.borrow();
        let b = d.get(at..at + self.fmt.bytes).ok_or_else(|| unsupported(i, format!("texel at byte {at} outside the captured texture ({} bytes)", d.len())))?;
        let ch = decode_texel(i, &self.fmt, b)?;
        Ok(Some(remap(self.img.mapping, ch, self.fmt.num)))
    }

    #[allow(clippy::too_many_arguments)]
    fn write(&self, i: &Inst, data: &mut [u8], mip: u32, layer: u32, x: u32, y: u32, z: u32, ch: [u32; 4]) -> Result<bool> {
        let Some(s) = self.img.sub(mip, layer) else { return Ok(false) };
        let z = z + if self.img.dim == ViewDim::Tex3D { self.img.first_w } else { 0 };
        if x >= s.width || y >= s.height || z >= s.depth.max(1) {
            return Ok(false);
        }
        let at = s.offset + (z as usize * s.height as usize + y as usize) * s.row_pitch + x as usize * self.fmt.bytes;
        let b = encode_texel(i, &self.fmt, ch)?;
        let len = data.len();
        data.get_mut(at..at + b.len()).ok_or_else(|| unsupported(i, format!("texel at byte {at} outside the captured texture ({len} bytes)")))?.copy_from_slice(&b);
        Ok(true)
    }
}

/// What one sample/gather computes at one level.
#[derive(Clone, Copy)]
struct Lookup {
    level: u32,
    layer: u32,
    /// Coordinates in texels of this level (not yet shifted by -0.5).
    p: [f32; 3],
    offset: [i32; 3],
    linear: bool,
    is3d: bool,
    zref: Option<f32>,
}

impl Fetcher<'_> {
    fn tap(&self, i: &Inst, s: &Sampler, l: &Lookup, x: i64, y: i64, z: i64) -> Result<[u32; 4]> {
        let (w, h, d) = self.img.level_size(l.level).ok_or_else(|| unsupported(i, format!("view level {} not present", l.level)))?;
        let ax = address(x, w, s.clamp[0]);
        let ay = address(y, h, s.clamp[1]);
        let az = if l.is3d { address(z, d, s.clamp[2]) } else { Some(0) };
        let t = match (ax, ay, az) {
            (Some(x), Some(y), Some(z)) => self.texel(i, l.level, l.layer, x, y, z)?.unwrap_or_else(|| border_color(s, self.fmt.num)),
            _ => border_color(s, self.fmt.num),
        };
        Ok(match l.zref {
            Some(r) => {
                let v = if compare(s.compare, r, f32::from_bits(t[0])) { 1.0f32 } else { 0.0 };
                [v.to_bits(), v.to_bits(), v.to_bits(), v.to_bits()]
            }
            None => t,
        })
    }

    /// Filtered value at one level.
    fn filter(&self, i: &Inst, s: &Sampler, l: &Lookup) -> Result<[f32; 4]> {
        let int = matches!(self.fmt.num, Numeric::Uint | Numeric::Sint) && l.zref.is_none();
        let f = |t: [u32; 4]| t.map(f32::from_bits);
        if !l.linear || int {
            let c = |k: usize| fixed(l.p[k]).floor() as i64 + l.offset[k] as i64;
            let t = self.tap(i, s, l, c(0), c(1), c(2))?;
            return Ok(f(t));
        }
        let mut base = [0i64; 3];
        let mut frac = [0f32; 3];
        for k in 0..3 {
            let q = fixed(l.p[k]) - 0.5;
            base[k] = q.floor() as i64 + l.offset[k] as i64;
            frac[k] = weight(q - q.floor());
        }
        let zs = if l.is3d { 2 } else { 1 };
        let mut acc = [0f32; 4];
        for dz in 0..zs {
            for dy in 0..2 {
                for dx in 0..2 {
                    let wgt = (if dx == 1 { frac[0] } else { 1.0 - frac[0] })
                        * (if dy == 1 { frac[1] } else { 1.0 - frac[1] })
                        * if l.is3d { if dz == 1 { frac[2] } else { 1.0 - frac[2] } } else { 1.0 };
                    if wgt == 0.0 {
                        continue;
                    }
                    let t = f(self.tap(i, s, l, base[0] + dx, base[1] + dy, base[2] + dz)?);
                    for c in 0..4 {
                        acc[c] += wgt * t[c];
                    }
                }
            }
        }
        Ok(acc)
    }

    /// Gather: the 2x2 footprint's channel `c` in D3D order (-,+), (+,+), (+,-), (-,-).
    fn gather(&self, i: &Inst, s: &Sampler, l: &Lookup, c: usize) -> Result<[u32; 4]> {
        let q = [fixed(l.p[0]) - 0.5, fixed(l.p[1]) - 0.5];
        let x0 = q[0].floor() as i64 + l.offset[0] as i64;
        let y0 = q[1].floor() as i64 + l.offset[1] as i64;
        let t = |x, y| self.tap(i, s, l, x, y, 0).map(|t| t[c]);
        Ok([t(x0, y0 + 1)?, t(x0 + 1, y0 + 1)?, t(x0 + 1, y0)?, t(x0, y0)?])
    }
}

/// How the image's bytes in [off, off + theirs.len()) differ from `theirs` (the card's), by
/// texel: count, largest channel difference (as floats for float/normalized formats), the
/// first one.
pub fn diff_note(img: &Image, off: usize, theirs: &[u8]) -> String {
    let data = img.data.borrow();
    let Some(f) = tex_format(img.format) else { return format!("DXGI {}: not decoded", img.format) };
    let i = crate::decode::decode(&[0xBF81_0000], 0).expect("s_nop decodes");
    let float = !matches!(f.num, Numeric::Uint | Numeric::Sint);
    let end = off + theirs.len();
    let (mut n, mut total, mut max) = (0usize, 0usize, 0f64);
    let mut first = String::new();
    for (k, s) in img.subs.iter().enumerate() {
        for z in 0..s.depth.max(1) as usize {
            for y in 0..s.height as usize {
                for x in 0..s.width as usize {
                    let at = s.offset + (z * s.height as usize + y) * s.row_pitch + x * f.bytes;
                    if at < off || at + f.bytes > end || at + f.bytes > data.len() {
                        continue;
                    }
                    total += 1;
                    let a = &data[at..at + f.bytes];
                    let b = &theirs[at - off..at - off + f.bytes];
                    if a == b {
                        continue;
                    }
                    n += 1;
                    let (ca, cb) = (decode_texel(&i, &f, a).unwrap_or_default(), decode_texel(&i, &f, b).unwrap_or_default());
                    for c in 0..4 {
                        let d = if float { (f32::from_bits(ca[c]) as f64 - f32::from_bits(cb[c]) as f64).abs() } else { (ca[c] as f64 - cb[c] as f64).abs() };
                        if d.is_nan() || d > max {
                            max = if d.is_nan() { f64::INFINITY } else { d };
                        }
                    }
                    if first.is_empty() {
                        let show = |c: [u32; 4]| if float { format!("{:?}", c.map(f32::from_bits)) } else { format!("{c:?}") };
                        first = format!("sub {k} ({x},{y},{z}): ours {} card {}", show(ca), show(cb));
                    }
                }
            }
        }
    }
    format!("{n}/{total} texels differ, max |d| {max:.3e}; first {first}")
}

// ------------------------------------------------------------------------------ instructions

fn bits(w: u32, at: u32, n: u32) -> u32 {
    (w >> at) & ((1 << n) - 1)
}

/// MIMG fields (RDNA2 ISA, MIMG microcode format).
struct Fields {
    dim: u32,
    dmask: u32,
    unorm: bool,
    glc: bool,
    r128: bool,
    tfe: bool,
    srsrc: u16,
    ssamp: u16,
    a16: bool,
    d16: bool,
    vdata: u16,
    addrs: Vec<u16>,
}

fn fields(i: &Inst) -> Fields {
    let (w0, w1) = (i.words[0], i.words[1]);
    let nsa = bits(w0, 1, 2) as usize;
    let vaddr0 = bits(w1, 0, 8) as u16;
    let addrs = if nsa == 0 {
        (0..16).map(|k| vaddr0 + k).collect()
    } else {
        let mut v = vec![vaddr0];
        for k in 0..nsa {
            let x = i.words.get(2 + k).copied().unwrap_or(0);
            v.extend((0..4).map(|b| ((x >> (8 * b)) & 0xFF) as u16));
        }
        v
    };
    Fields {
        dim: bits(w0, 3, 3),
        dmask: bits(w0, 8, 4),
        unorm: bits(w0, 12, 1) != 0,
        glc: bits(w0, 13, 1) != 0,
        r128: bits(w0, 15, 1) != 0,
        tfe: bits(w0, 16, 1) != 0,
        srsrc: (bits(w1, 16, 5) * 4) as u16,
        ssamp: (bits(w1, 21, 5) * 4) as u16,
        a16: bits(w1, 30, 1) != 0,
        d16: bits(w1, 31, 1) != 0,
        vdata: bits(w1, 8, 8) as u16,
        addrs,
    }
}

/// Coordinates per instruction DIM: 1D, 2D, 3D, CUBE, 1D_ARRAY, 2D_ARRAY, 2D_MSAA, 2D_MSAA_ARRAY.
const COORDS: [usize; 8] = [1, 2, 3, 3, 2, 3, 3, 4];

/// Reads the address operands of one lane in order: 32-bit ones, then (A16) packed halves.
struct Addr<'a> {
    w: &'a Wave,
    regs: &'a [u16],
    lane: usize,
    next: usize,
    half: bool,
}

impl Addr<'_> {
    fn dword(&mut self) -> u32 {
        if self.half {
            self.half = false;
            self.next += 1;
        }
        let r = self.regs.get(self.next).copied().unwrap_or(0);
        self.next += 1;
        self.w.v[r as usize][self.lane]
    }
    /// A 16-bit operand (A16): low half, then high half of the same register.
    fn half16(&mut self) -> u16 {
        let r = self.regs.get(self.next).copied().unwrap_or(0);
        let v = self.w.v[r as usize][self.lane];
        if self.half {
            self.half = false;
            self.next += 1;
            (v >> 16) as u16
        } else {
            self.half = true;
            v as u16
        }
    }
    fn float(&mut self, a16: bool) -> f32 {
        if a16 { f32::from_bits(f16_to_f32(self.half16())) } else { f32::from_bits(self.dword()) }
    }
    fn uint(&mut self, a16: bool) -> u32 {
        if a16 { self.half16() as u32 } else { self.dword() }
    }
}

/// Write `vals` (register form, `float` = float channels) to the data VGPRs, packing
/// halves with D16.
fn put_data(w: &mut Wave, f: &Fields, lane: usize, vals: &[u32], float: bool) {
    if f.d16 {
        for (k, pair) in vals.chunks(2).enumerate() {
            let h = |v: u32| if float { f32_to_f16(v, Round::Nearest) as u32 } else { v & 0xFFFF };
            let lo = h(pair[0]);
            let hi = pair.get(1).map(|&v| h(v)).unwrap_or(0);
            w.vset(f.vdata + k as u16, lane, lo | hi << 16);
        }
        if f.tfe {
            w.vset(f.vdata + vals.len().div_ceil(2) as u16, lane, 0);
        }
    } else {
        for (k, &v) in vals.iter().enumerate() {
            w.vset(f.vdata + k as u16, lane, v);
        }
        if f.tfe {
            w.vset(f.vdata + vals.len() as u16, lane, 0);
        }
    }
}

fn get_data(w: &Wave, f: &Fields, lane: usize, n: usize, float: bool) -> Vec<u32> {
    if f.d16 {
        (0..n)
            .map(|k| {
                let v = w.v[(f.vdata + (k / 2) as u16) as usize][lane];
                let h = if k % 2 == 0 { v & 0xFFFF } else { v >> 16 };
                if float { f16_to_f32(h as u16) } else { h }
            })
            .collect()
    } else {
        (0..n).map(|k| w.v[(f.vdata + k as u16) as usize][lane]).collect()
    }
}

fn masked(dmask: u32, ch: [u32; 4]) -> Vec<u32> {
    (0..4).filter(|k| dmask >> k & 1 != 0).map(|k| ch[k]).collect()
}

/// Sample-family variant flags from the mnemonic.
#[derive(Default, Debug)]
struct Variant {
    gather: bool,
    c: bool,
    o: bool,
    lz: bool,
    l: bool,
    other: Vec<String>,
}

fn variant(name: &str) -> Option<Variant> {
    let (gather, rest) = if let Some(r) = name.strip_prefix("image_gather4") {
        (true, r)
    } else {
        (false, name.strip_prefix("image_sample")?)
    };
    let mut v = Variant { gather, ..Default::default() };
    for t in rest.split('_').filter(|t| !t.is_empty()) {
        match t {
            "c" => v.c = true,
            "o" => v.o = true,
            "lz" => v.lz = true,
            "l" => v.l = true,
            t => v.other.push(t.to_string()),
        }
    }
    Some(v)
}

pub(crate) fn mimg(w: &mut Wave, i: &Inst, cx: &mut Ctx) -> Result<()> {
    let r = mimg_inner(w, i, cx);
    if std::env::var_os("WAVE_INTERP_DEBUG_IMAGES").is_some() && w.id == 0 {
        let f = fields(i);
        if let Some(lane) = (0..w.lanes()).find(|l| w.exec() >> l & 1 != 0) {
            let a: Vec<String> = f.addrs.iter().take(4).map(|&r| format!("{:#x}", w.v[r as usize][lane])).collect();
            let d: Vec<String> = (0..4).map(|k| format!("{:#x}", w.v[(f.vdata + k) as usize][lane])).collect();
            eprintln!("  pc {:#x} {} lane {lane}: addr [{}] data [{}] {:?}", i.pc, i.name, a.join(", "), d.join(", "), r.as_ref().err());
        }
    }
    r
}

fn mimg_inner(w: &mut Wave, i: &Inst, cx: &mut Ctx) -> Result<()> {
    let f = fields(i);
    if f.r128 {
        return Err(unsupported(i, "128-bit T# (R128) not modelled"));
    }
    let t: Vec<u32> = (0..8).map(|k| w.sget(f.srsrc + k)).collect();
    if t[7] != IMAGE_TAG {
        return Err(unsupported(i, format!("T# is not a captured texture ({:08x?})", t)));
    }
    let handle = t[0];
    let name = i.name;
    let exec = w.exec();
    let lanes = w.lanes();
    let img = cx.mem.image(handle).ok_or_else(|| unsupported(i, format!("no captured texture for T# handle {handle}")))?;
    let fmt = tex_format(img.format).ok_or_else(|| unsupported(i, format!("texture format DXGI {} not modelled", img.format)))?;
    let float = !matches!(fmt.num, Numeric::Uint | Numeric::Sint);
    let ncoord = COORDS[f.dim as usize];
    let arrayed = matches!(f.dim, 4 | 5 | 7);
    let cube = f.dim == 3;

    if name == "image_get_resinfo" {
        for lane in (0..lanes).filter(|l| exec >> l & 1 != 0) {
            let mip = Addr { w, regs: &f.addrs, lane, next: 0, half: false }.uint(f.a16);
            let ch = match img.level_size(mip) {
                Some((x, y, z)) => {
                    let layers = img.layer_count;
                    match img.dim {
                        ViewDim::Tex1DArray => [x, layers, 0, img.mip_count],
                        ViewDim::Tex3D => [x, y, z, img.mip_count],
                        ViewDim::Tex2DArray | ViewDim::Tex2DMsArray => [x, y, layers, img.mip_count],
                        ViewDim::CubeArray => [x, y, layers / 6, img.mip_count],
                        _ => [x, y, 0, img.mip_count],
                    }
                }
                None => [0, 0, 0, img.mip_count],
            };
            put_data(w, &f, lane, &masked(f.dmask, ch), false);
        }
        return Ok(());
    }

    if let Some(op) = name.strip_prefix("image_atomic_") {
        if fmt.bytes != 4 || !matches!(fmt.num, Numeric::Uint | Numeric::Sint) {
            return Err(unsupported(i, format!("image atomic on DXGI {}", img.format)));
        }
        let shared = img.data.clone();
        let mut data = shared.borrow_mut();
        let mut r = Ok(());
        for lane in (0..lanes).filter(|l| exec >> l & 1 != 0) {
            let mut a = Addr { w, regs: &f.addrs, lane, next: 0, half: false };
            let c: Vec<u32> = (0..ncoord).map(|_| a.uint(f.a16)).collect();
            let (x, y, z, layer) = split_int(&c, f.dim);
            let fe = Fetcher { img: &*img, fmt };
            let src = w.v[f.vdata as usize][lane];
            let cmp = if op == "cmpswap" { w.v[f.vdata as usize + 1][lane] } else { 0 };
            let Some(s) = fe.img.sub(0, layer) else { continue };
            if x >= s.width || y >= s.height || z >= s.depth.max(1) {
                continue;
            }
            let at = s.offset + (z as usize * s.height as usize + y as usize) * s.row_pitch + x as usize * 4;
            let Some(b) = data.get_mut(at..at + 4) else {
                r = Err(unsupported(i, format!("texel at byte {at} outside the captured texture")));
                break;
            };
            let old = u32::from_le_bytes(b.try_into().unwrap());
            let new = match atomic_op(i, op, old as u64, src as u64, cmp as u64, 32) {
                Ok(v) => v as u32,
                Err(e) => {
                    r = Err(e);
                    break;
                }
            };
            b.copy_from_slice(&new.to_le_bytes());
            if f.glc {
                w.vset(f.vdata, lane, old);
            }
        }
        return r;
    }

    if let Some(rest) = name.strip_prefix("image_load") {
        let mip_var = match rest {
            "" => false,
            "_mip" => true,
            _ => return Err(unsupported(i, "packed image loads (_pck) not modelled")),
        };
        let fe = Fetcher { img: &*img, fmt };
        for lane in (0..lanes).filter(|l| exec >> l & 1 != 0) {
            let mut a = Addr { w, regs: &f.addrs, lane, next: 0, half: false };
            let c: Vec<u32> = (0..ncoord).map(|_| a.uint(f.a16)).collect();
            let mip = if mip_var { a.uint(f.a16) } else { 0 };
            let (x, y, z, layer) = split_int(&c, f.dim);
            let ch = if mip < fe.img.mip_count && layer < fe.img.layer_count.max(1) { fe.texel(i, mip, layer, x, y, z)? } else { None };
            put_data(w, &f, lane, &masked(f.dmask, ch.unwrap_or([0; 4])), float);
        }
        return Ok(());
    }

    if let Some(rest) = name.strip_prefix("image_store") {
        let mip_var = match rest {
            "" => false,
            "_mip" => true,
            _ => return Err(unsupported(i, "packed image stores (_pck) not modelled")),
        };
        let shared = img.data.clone();
        let mut data = shared.borrow_mut();
        let fe = Fetcher { img: &*img, fmt };
        let n = f.dmask.count_ones() as usize;
        let mut r = Ok(());
        for lane in (0..lanes).filter(|l| exec >> l & 1 != 0) {
            let mut a = Addr { w, regs: &f.addrs, lane, next: 0, half: false };
            let c: Vec<u32> = (0..ncoord).map(|_| a.uint(f.a16)).collect();
            let mip = if mip_var { a.uint(f.a16) } else { 0 };
            let (x, y, z, layer) = split_int(&c, f.dim);
            if mip >= fe.img.mip_count || layer >= fe.img.layer_count.max(1) {
                continue;
            }
            let vals = get_data(w, &f, lane, n, float);
            let mut ch = [0u32; 4];
            let mut k = 0;
            for (c, slot) in ch.iter_mut().enumerate() {
                if f.dmask >> c & 1 != 0 {
                    *slot = vals[k];
                    k += 1;
                }
            }
            if let Err(e) = fe.write(i, &mut data[..], mip, layer, x, y, z, ch) {
                r = Err(e);
                break;
            }
        }
        return r;
    }

    let v = variant(name).ok_or_else(|| unsupported(i, "image instruction not modelled"))?;
    if !v.other.is_empty() || !(v.lz || v.l) {
        return Err(unsupported(i, format!("{name}: only explicit-level (_l/_lz) sampling and gathers are modelled (compute has no implicit derivatives here)")));
    }
    let sd: [u32; 4] = std::array::from_fn(|k| w.sget(f.ssamp + k as u16));
    if sd[0] == capsule::sidecar::VIEW_TAG {
        return Err(unsupported(i, "S# is a view record, not a sampler"));
    }
    let s = sampler(sd);
    let fe = Fetcher { img: &*img, fmt };
    let is3d = fe.img.dim == ViewDim::Tex3D && f.dim == 2;
    for lane in (0..lanes).filter(|l| exec >> l & 1 != 0) {
        let mut a = Addr { w, regs: &f.addrs, lane, next: 0, half: false };
        let off = if v.o { a.dword() } else { 0 };
        let zref = if v.c { Some(f32::from_bits(a.dword())) } else { None };
        let mut c = [0f32; 4];
        for k in c.iter_mut().take(ncoord) {
            *k = a.float(f.a16);
        }
        let lod_in = if v.l { a.float(f.a16) } else { 0.0 };
        // Array slice / cube face from the last coordinate; cube coords come in as [1, 2].
        let (mut layer, nspatial) = if arrayed || cube {
            let n = ncoord - 1;
            let sl = c[n].round_ties_even().max(0.0) as u32;
            (sl.min(fe.img.layer_count.max(1) - 1), n)
        } else {
            (0, ncoord)
        };
        if cube {
            c[0] -= 1.0;
            c[1] -= 1.0;
            layer = layer.min(5);
        }
        let levels = fe.img.mip_count.max(1);
        let mut lod = if v.lz { 0.0 } else { lod_in + s.bias };
        lod = lod.max(s.min_lod).min(s.max_lod).clamp(0.0, (levels - 1) as f32);
        let linear = if lod <= 0.0 { s.mag_linear } else { s.min_linear };
        let (l0, l1, frac) = match s.mip {
            0 => (0, 0, 0.0),
            1 => ((lod + 0.5).floor() as u32, 0, 0.0),
            _ => {
                let b = lod.floor();
                (b as u32, (b as u32 + 1).min(levels - 1), lod - b)
            }
        };
        let offset = [sext6(off), sext6(off >> 8), sext6(off >> 16)];
        let at = |level: u32| -> Result<Lookup> {
            let (w_, h_, d_) = fe.img.level_size(level).ok_or_else(|| unsupported(i, format!("view level {level} not present")))?;
            let unn = f.unorm || s.unnorm;
            let sc = |k: usize, n: u32| if unn { c[k] } else { c[k] * n as f32 };
            let p = [sc(0, w_), if nspatial > 1 { sc(1, h_) } else { 0.5 }, if is3d { sc(2, d_) } else { 0.5 }];
            Ok(Lookup { level, layer, p, offset, linear, is3d, zref })
        };
        let vals: Vec<u32> = if v.gather {
            let ch = f.dmask.trailing_zeros().min(3) as usize;
            let g = fe.gather(i, &s, &at(l0)?, ch)?;
            g.to_vec()
        } else {
            let mut r = fe.filter(i, &s, &at(l0)?)?;
            if frac > 0.0 && l1 != l0 {
                let r1 = fe.filter(i, &s, &at(l1)?)?;
                let fq = weight(frac);
                for k in 0..4 {
                    r[k] = r[k] * (1.0 - fq) + r1[k] * fq;
                }
            }
            masked(f.dmask, r.map(f32::to_bits))
        };
        put_data(w, &f, lane, &vals, float || v.c);
    }
    Ok(())
}

fn sext6(v: u32) -> i32 {
    ((v & 0x3F) << 26) as i32 >> 26
}

/// Integer coordinates by instruction DIM: (x, y, z, layer).
fn split_int(c: &[u32], dim: u32) -> (u32, u32, u32, u32) {
    let g = |k: usize| c.get(k).copied().unwrap_or(0);
    match dim {
        0 => (g(0), 0, 0, 0),
        1 | 6 => (g(0), g(1), 0, 0),
        2 => (g(0), g(1), g(2), 0),
        3 | 5 | 7 => (g(0), g(1), 0, g(2)),
        4 => (g(0), 0, 0, g(1)),
        _ => (0, 0, 0, 0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inst() -> Inst {
        crate::decode::decode(&[0xBF81_0000], 0).unwrap()
    }

    fn img(format: u32, w: u32, h: u32, texels: &[u8], bpe: usize) -> Image {
        let subs = vec![Sub { offset: 0, format, width: w, height: h, depth: 1, row_pitch: w as usize * bpe }];
        Image::from_view(1 << 62, false, None, format, 3, 1, 1, subs, texels.to_vec()).unwrap()
    }

    #[test]
    fn formats_round_trip() {
        let i = inst();
        let f = tex_format(28).unwrap();
        let ch = decode_texel(&i, &f, &[255, 0, 128, 64]).unwrap();
        assert_eq!(f32::from_bits(ch[0]), 1.0);
        assert_eq!(encode_texel(&i, &f, ch).unwrap(), vec![255, 0, 128, 64]);
        let f = tex_format(87).unwrap();
        let ch = decode_texel(&i, &f, &[255, 0, 0, 255]).unwrap();
        assert_eq!(f32::from_bits(ch[2]), 1.0, "BGRA: byte 0 is blue");
        let f = tex_format(61).unwrap();
        let ch = decode_texel(&i, &f, &[255]).unwrap();
        assert_eq!(ch[1], 0);
        assert_eq!(f32::from_bits(ch[3]), 1.0);
        let f = tex_format(26).unwrap();
        assert_eq!(f.bytes, 4);
        // R11G11B10: 1.0 in R = exponent 15, mantissa 0 -> 15 << 6
        let ch = decode_texel(&i, &f, &(15u32 << 6).to_le_bytes()).unwrap();
        assert_eq!(f32::from_bits(ch[0]), 1.0);
    }

    #[test]
    fn address_modes() {
        assert_eq!(address(-1, 4, 0), Some(3));
        assert_eq!(address(4, 4, 1), Some(3));
        assert_eq!(address(-1, 4, 1), Some(0));
        assert_eq!(address(9, 4, 2), Some(3));
        assert_eq!(address(-2, 4, 3), Some(1));
        assert_eq!(address(4, 4, 6), None);
    }

    #[test]
    fn bilinear_and_gather() {
        let i = inst();
        // 2x1 R8_UNORM: 0, 255
        let m = img(61, 2, 1, &[0, 255], 1);
        let fe = Fetcher { img: &m, fmt: tex_format(61).unwrap() };
        let s = Sampler { clamp: [2, 2, 2], compare: 0, unnorm: false, min_lod: 0.0, max_lod: 15.0, bias: 0.0, mag_linear: true, min_linear: true, mip: 0, border: 0 };
        // u = 0.5 is between the texel centres 0.25 and 0.75
        let l = Lookup { level: 0, layer: 0, p: [1.0, 0.5, 0.5], offset: [0; 3], linear: true, is3d: false, zref: None };
        let r = fe.filter(&i, &s, &l).unwrap();
        assert!((r[0] - 0.5).abs() < 1e-6, "{r:?}");
        let g = fe.gather(&i, &s, &l, 0).unwrap();
        assert_eq!(g.map(f32::from_bits), [0.0, 1.0, 1.0, 0.0]);
        let pt = Lookup { linear: false, ..l };
        assert_eq!(fe.filter(&i, &s, &pt).unwrap()[0], 1.0);
    }

    #[test]
    fn view_desc_picks_mip() {
        let subs: Vec<Sub> = (0..3).map(|m| Sub { offset: m * 100, format: 10, width: 8 >> m, height: 8 >> m, depth: 1, row_pitch: 64 }).collect();
        // UAV Texture2D MipSlice 2
        let u = Image::from_view(1 << 62, true, Some(&[10, 4, 2, 0]), 10, 3, 3, 1, subs.clone(), vec![]).unwrap();
        assert_eq!(u.level_size(0), Some((2, 2, 1)));
        // SRV Texture2D MostDetailedMip 1, MipLevels -1
        let s = Image::from_view(1 << 62, false, Some(&[10, 4, 0x1688, 0, 1, u32::MAX, 0, 0]), 10, 3, 3, 1, subs, vec![]).unwrap();
        assert_eq!((s.base_mip, s.mip_count), (1, 2));
        let t = s.tsharp(7);
        assert_eq!((t[0], t[7]), (7, IMAGE_TAG));
        assert_eq!(t[3] >> 28, 9);
    }
}
