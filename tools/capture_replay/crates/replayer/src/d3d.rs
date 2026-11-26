//! D3D12 device plumbing: device/queue/list creation, buffers, uploads, readbacks, barriers,
//! descriptors, root signatures, pipelines and timestamps.

use crate::plan::{RootParam, ViewKind};
use capsule::{Result, err};
use std::ffi::c_void;
use std::mem::ManuallyDrop;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R32_TYPELESS, DXGI_FORMAT_UNKNOWN, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::Threading::{CreateEventW, INFINITE, WaitForSingleObject};
use windows::core::Interface;

pub use windows::Win32::Graphics::Direct3D12::{
    D3D12_RESOURCE_STATE_COMMON as STATE_COMMON, D3D12_RESOURCE_STATE_COPY_DEST as STATE_COPY_DEST,
    D3D12_RESOURCE_STATE_COPY_SOURCE as STATE_COPY_SOURCE,
    D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE as STATE_SRV,
    D3D12_RESOURCE_STATE_UNORDERED_ACCESS as STATE_UAV, D3D12_RESOURCE_STATES as ResState,
    ID3D12PipelineState, ID3D12Resource, ID3D12RootSignature,
};

trait Ctx<T> {
    fn ctx(self, what: &str) -> Result<T>;
}

impl<T> Ctx<T> for windows::core::Result<T> {
    fn ctx(self, what: &str) -> Result<T> {
        self.map_err(|e| err!("{what}: {e}"))
    }
}

#[derive(Clone, Debug, Default)]
pub struct DeviceOptions {
    pub warp: bool,
    pub adapter: Option<u32>,
    pub debug_layer: bool,
}

pub struct Gpu {
    pub device: ID3D12Device,
    pub adapter_name: String,
    queue: ID3D12CommandQueue,
    alloc: ID3D12CommandAllocator,
    pub list: ID3D12GraphicsCommandList,
    fence: ID3D12Fence,
    fence_value: u64,
    event: HANDLE,
    info: Option<ID3D12InfoQueue>,
    /// Upload buffers referenced by the open command list.
    keep: Vec<ID3D12Resource>,
    pub timestamp_freq: u64,
}

impl Drop for Gpu {
    fn drop(&mut self) {
        let _ = self.wait_idle();
        unsafe {
            let _ = CloseHandle(self.event);
        }
    }
}

fn wide_name(w: &[u16]) -> String {
    let n = w.iter().position(|&c| c == 0).unwrap_or(w.len());
    String::from_utf16_lossy(&w[..n])
}

fn pick_adapter(factory: &IDXGIFactory4, o: &DeviceOptions) -> Result<(IDXGIAdapter1, String)> {
    unsafe {
        if o.warp {
            let a: IDXGIAdapter1 = factory.EnumWarpAdapter().ctx("EnumWarpAdapter")?;
            let d = a.GetDesc1().ctx("GetDesc1")?;
            return Ok((a, wide_name(&d.Description)));
        }
        let mut i = 0u32;
        let mut seen = Vec::new();
        loop {
            let a = match factory.EnumAdapters1(i) {
                Ok(a) => a,
                Err(_) => break,
            };
            let d = a.GetDesc1().ctx("GetDesc1")?;
            let name = wide_name(&d.Description);
            let software = d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0;
            match o.adapter {
                Some(want) if want == i => return Ok((a, name)),
                None if !software => return Ok((a, name)),
                _ => {}
            }
            seen.push(format!("{i}: {name}{}", if software { " (software)" } else { "" }));
            i += 1;
        }
        Err(match o.adapter {
            Some(want) => err!("no adapter with index {want} (adapters: {})", seen.join(", ")),
            None => err!("no hardware adapter found (adapters: {}); use --warp", seen.join(", ")),
        })
    }
}

impl Gpu {
    pub fn new(o: &DeviceOptions) -> Result<Gpu> {
        unsafe {
            let mut warn_debug = None;
            if o.debug_layer {
                let mut dbg: Option<ID3D12Debug> = None;
                match D3D12GetDebugInterface(&mut dbg) {
                    Ok(()) => {
                        if let Some(d) = dbg {
                            d.EnableDebugLayer();
                        }
                    }
                    Err(e) => warn_debug = Some(format!("debug layer unavailable ({e}); is 'Graphics Tools' installed?")),
                }
            }
            if let Some(w) = warn_debug {
                eprintln!("warning: {w}");
            }
            let flags = if o.debug_layer { DXGI_CREATE_FACTORY_DEBUG } else { DXGI_CREATE_FACTORY_FLAGS(0) };
            let factory: IDXGIFactory4 = match CreateDXGIFactory2(flags) {
                Ok(f) => f,
                Err(_) => CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).ctx("CreateDXGIFactory2")?,
            };
            let (adapter, adapter_name) = pick_adapter(&factory, o)?;
            let mut device: Option<ID3D12Device> = None;
            D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_11_0, &mut device)
                .ctx(&format!("D3D12CreateDevice on '{adapter_name}'"))?;
            let device = device.ok_or_else(|| err!("D3D12CreateDevice returned no device"))?;
            let info = if o.debug_layer { device.cast::<ID3D12InfoQueue>().ok() } else { None };
            let queue: ID3D12CommandQueue = device
                .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() })
                .ctx("CreateCommandQueue")?;
            let alloc: ID3D12CommandAllocator =
                device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).ctx("CreateCommandAllocator")?;
            let list: ID3D12GraphicsCommandList = device
                .CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &alloc, None)
                .ctx("CreateCommandList")?;
            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).ctx("CreateFence")?;
            let event = CreateEventW(None, false, false, None).ctx("CreateEventW")?;
            let timestamp_freq = queue.GetTimestampFrequency().unwrap_or(0);
            Ok(Gpu { device, adapter_name, queue, alloc, list, fence, fence_value: 0, event, info, keep: Vec::new(), timestamp_freq })
        }
    }

    /// Debug layer messages stored since the last call.
    pub fn take_messages(&self) -> Vec<String> {
        let Some(q) = &self.info else { return Vec::new() };
        let mut out = Vec::new();
        unsafe {
            let n = q.GetNumStoredMessages();
            for i in 0..n {
                let mut len = 0usize;
                if q.GetMessage(i, None, &mut len).is_err() || len == 0 {
                    continue;
                }
                let mut buf = vec![0u64; len.div_ceil(8)];
                let m = buf.as_mut_ptr() as *mut D3D12_MESSAGE;
                if q.GetMessage(i, Some(m), &mut len).is_ok() {
                    let m = &*m;
                    let text = std::slice::from_raw_parts(m.pDescription, m.DescriptionByteLength.saturating_sub(1));
                    let sev = match m.Severity.0 {
                        0 => "corruption",
                        1 => "error",
                        2 => "warning",
                        3 => "info",
                        _ => "message",
                    };
                    out.push(format!("d3d12 {sev}: {}", String::from_utf8_lossy(text)));
                }
            }
            q.ClearStoredMessages();
        }
        out
    }

    pub fn buffer(&self, size: u64, heap: D3D12_HEAP_TYPE, uav: bool, state: ResState) -> Result<ID3D12Resource> {
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Alignment: 0,
            Width: size.max(4),
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_UNKNOWN,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            Flags: if uav { D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS } else { D3D12_RESOURCE_FLAG_NONE },
        };
        let props = D3D12_HEAP_PROPERTIES { Type: heap, ..Default::default() };
        let mut r: Option<ID3D12Resource> = None;
        unsafe {
            self.device
                .CreateCommittedResource(&props, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut r)
                .ctx(&format!("CreateCommittedResource({size} bytes, {heap:?})"))?;
        }
        r.ok_or_else(|| err!("CreateCommittedResource returned nothing"))
    }

    /// Default-heap buffer with unordered access (zero initialized).
    pub fn default_buffer(&self, size: u64) -> Result<ID3D12Resource> {
        self.buffer(size, D3D12_HEAP_TYPE_DEFAULT, true, STATE_COMMON)
    }

    pub fn readback_buffer(&self, size: u64) -> Result<ID3D12Resource> {
        self.buffer(size, D3D12_HEAP_TYPE_READBACK, false, STATE_COPY_DEST)
    }

    /// Record a copy of `data` into `dst` at `dst_off` through a fresh upload buffer that lives
    /// until the next [`Gpu::flush`]. `dst` must be in COPY_DEST state.
    pub fn upload(&mut self, dst: &ID3D12Resource, dst_off: u64, data: &[u8]) -> Result<()> {
        if data.is_empty() {
            return Ok(());
        }
        let up = self.buffer(data.len() as u64, D3D12_HEAP_TYPE_UPLOAD, false, D3D12_RESOURCE_STATE_GENERIC_READ)?;
        unsafe {
            let mut p: *mut c_void = std::ptr::null_mut();
            up.Map(0, None, Some(&mut p)).ctx("Map(upload)")?;
            std::ptr::copy_nonoverlapping(data.as_ptr(), p as *mut u8, data.len());
            up.Unmap(0, None);
            self.list.CopyBufferRegion(dst, dst_off, &up, 0, data.len() as u64);
        }
        self.keep.push(up);
        Ok(())
    }

    pub fn copy_buffer(&self, dst: &ID3D12Resource, src: &ID3D12Resource, len: u64) {
        unsafe { self.list.CopyBufferRegion(dst, 0, src, 0, len) }
    }

    /// Contents of a readback buffer (call after the copy into it has executed).
    pub fn read(&self, rb: &ID3D12Resource, len: usize) -> Result<Vec<u8>> {
        let mut out = vec![0u8; len];
        if len == 0 {
            return Ok(out);
        }
        unsafe {
            let mut p: *mut c_void = std::ptr::null_mut();
            rb.Map(0, Some(&D3D12_RANGE { Begin: 0, End: len }), Some(&mut p)).ctx("Map(readback)")?;
            std::ptr::copy_nonoverlapping(p as *const u8, out.as_mut_ptr(), len);
            rb.Unmap(0, Some(&D3D12_RANGE { Begin: 0, End: 0 }));
        }
        Ok(out)
    }

    pub fn barriers(&self, b: &[D3D12_RESOURCE_BARRIER]) {
        if !b.is_empty() {
            unsafe { self.list.ResourceBarrier(b) }
        }
    }

    pub fn uav_barrier(&self) {
        self.barriers(&[D3D12_RESOURCE_BARRIER {
            Type: D3D12_RESOURCE_BARRIER_TYPE_UAV,
            Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
            Anonymous: D3D12_RESOURCE_BARRIER_0 {
                UAV: ManuallyDrop::new(D3D12_RESOURCE_UAV_BARRIER { pResource: ManuallyDrop::new(None) }),
            },
        }]);
    }

    /// Close, execute and wait for the command list, then reopen it. Buffers decay to COMMON.
    pub fn flush(&mut self) -> Result<()> {
        unsafe {
            self.list.Close().map_err(|e| self.fail("Close", e))?;
            let l: ID3D12CommandList = self.list.cast().ctx("cast ID3D12CommandList")?;
            self.queue.ExecuteCommandLists(&[Some(l)]);
        }
        self.wait_idle()?;
        self.keep.clear();
        unsafe {
            self.alloc.Reset().ctx("CommandAllocator::Reset")?;
            self.list.Reset(&self.alloc, None).ctx("CommandList::Reset")?;
        }
        for m in self.take_messages() {
            eprintln!("{m}");
        }
        Ok(())
    }

    fn wait_idle(&mut self) -> Result<()> {
        self.fence_value += 1;
        unsafe {
            self.queue.Signal(&self.fence, self.fence_value).ctx("Signal")?;
            if self.fence.GetCompletedValue() < self.fence_value {
                self.fence.SetEventOnCompletion(self.fence_value, self.event).ctx("SetEventOnCompletion")?;
                WaitForSingleObject(self.event, INFINITE);
            }
            if let Err(e) = self.device.GetDeviceRemovedReason() {
                return Err(self.fail("device removed", e));
            }
        }
        Ok(())
    }

    fn fail(&self, what: &str, e: windows::core::Error) -> capsule::Error {
        let mut s = format!("{what}: {e}");
        for m in self.take_messages() {
            s.push_str("\n  ");
            s.push_str(&m);
        }
        capsule::Error(s)
    }

    // ------------------------------------------------------------------ pipelines

    /// Root signature object and its parameter list.
    pub fn root_signature(&self, blob: &[u8]) -> Result<(ID3D12RootSignature, Vec<RootParam>)> {
        if blob.is_empty() {
            return Err(err!("empty root signature blob"));
        }
        let params = root_params(blob)?;
        let rs: ID3D12RootSignature = unsafe { self.device.CreateRootSignature(0, blob) }.map_err(|e| self.fail("CreateRootSignature", e))?;
        Ok((rs, params))
    }

    pub fn pipeline(&self, rs: &ID3D12RootSignature, dxil: &[u8]) -> Result<ID3D12PipelineState> {
        let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
            // Borrowed without AddRef; ManuallyDrop keeps it from being released.
            pRootSignature: unsafe { std::mem::transmute_copy(rs) },
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: dxil.as_ptr() as *const c_void, BytecodeLength: dxil.len() },
            NodeMask: 0,
            CachedPSO: D3D12_CACHED_PIPELINE_STATE::default(),
            Flags: D3D12_PIPELINE_STATE_FLAG_NONE,
        };
        unsafe { self.device.CreateComputePipelineState(&desc) }.map_err(|e| self.fail("CreateComputePipelineState", e))
    }

    // ------------------------------------------------------------------ descriptors

    pub fn descriptor_heap(&self, n: u32) -> Result<(ID3D12DescriptorHeap, u32)> {
        let h: ID3D12DescriptorHeap = unsafe {
            self.device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                NumDescriptors: n.max(1),
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            })
        }
        .ctx(&format!("CreateDescriptorHeap({n})"))?;
        let inc = unsafe { self.device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) };
        Ok((h, inc))
    }

    /// Raw (R32_TYPELESS) buffer UAV; `res == None` writes a null descriptor.
    pub fn raw_uav(&self, res: Option<&ID3D12Resource>, first: u64, num: u32, at: D3D12_CPU_DESCRIPTOR_HANDLE) {
        let desc = D3D12_UNORDERED_ACCESS_VIEW_DESC {
            Format: DXGI_FORMAT_R32_TYPELESS,
            ViewDimension: D3D12_UAV_DIMENSION_BUFFER,
            Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                Buffer: D3D12_BUFFER_UAV {
                    FirstElement: first,
                    NumElements: num.max(1),
                    StructureByteStride: 0,
                    CounterOffsetInBytes: 0,
                    Flags: D3D12_BUFFER_UAV_FLAG_RAW,
                },
            },
        };
        unsafe { self.device.CreateUnorderedAccessView(res, None, Some(&desc), at) }
    }

    pub fn raw_srv(&self, res: &ID3D12Resource, first: u64, num: u32, at: D3D12_CPU_DESCRIPTOR_HANDLE) {
        let desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: DXGI_FORMAT_R32_TYPELESS,
            ViewDimension: D3D12_SRV_DIMENSION_BUFFER,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                Buffer: D3D12_BUFFER_SRV { FirstElement: first, NumElements: num.max(1), StructureByteStride: 0, Flags: D3D12_BUFFER_SRV_FLAG_RAW },
            },
        };
        unsafe { self.device.CreateShaderResourceView(res, Some(&desc), at) }
    }

    // ------------------------------------------------------------------ timestamps

    pub fn timestamp_heap(&self, n: u32) -> Option<ID3D12QueryHeap> {
        if self.timestamp_freq == 0 {
            return None;
        }
        let mut h: Option<ID3D12QueryHeap> = None;
        let desc = D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: n.max(2), NodeMask: 0 };
        unsafe { self.device.CreateQueryHeap(&desc, &mut h) }.ok()?;
        h
    }

    pub fn timestamp(&self, heap: &ID3D12QueryHeap, i: u32) {
        unsafe { self.list.EndQuery(heap, D3D12_QUERY_TYPE_TIMESTAMP, i) }
    }

    pub fn resolve_timestamps(&self, heap: &ID3D12QueryHeap, first: u32, n: u32, dst: &ID3D12Resource) {
        unsafe { self.list.ResolveQueryData(heap, D3D12_QUERY_TYPE_TIMESTAMP, first, n, dst, first as u64 * 8) }
    }
}

pub fn transition(res: &ID3D12Resource, before: ResState, after: ResState) -> D3D12_RESOURCE_BARRIER {
    D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                // Borrowed without AddRef; ManuallyDrop keeps it from being released.
                pResource: unsafe { std::mem::transmute_copy(res) },
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: before,
                StateAfter: after,
            }),
        },
    }
}

/// Root parameters of a serialized root signature (any version, read back as 1.1).
pub fn root_params(blob: &[u8]) -> Result<Vec<RootParam>> {
    unsafe {
        let mut raw: *mut c_void = std::ptr::null_mut();
        D3D12CreateVersionedRootSignatureDeserializer(
            blob.as_ptr() as *const c_void,
            blob.len(),
            &ID3D12VersionedRootSignatureDeserializer::IID,
            &mut raw,
        )
        .ctx("D3D12CreateVersionedRootSignatureDeserializer")?;
        if raw.is_null() {
            return Err(err!("D3D12CreateVersionedRootSignatureDeserializer returned nothing"));
        }
        let d = ID3D12VersionedRootSignatureDeserializer::from_raw(raw);
        let v = d.GetRootSignatureDescAtVersion(D3D_ROOT_SIGNATURE_VERSION_1_1).ctx("GetRootSignatureDescAtVersion")?;
        let desc = &(*v).Anonymous.Desc_1_1;
        let ps = if desc.NumParameters == 0 {
            &[][..]
        } else {
            std::slice::from_raw_parts(desc.pParameters, desc.NumParameters as usize)
        };
        let mut out = Vec::with_capacity(ps.len());
        for p in ps {
            out.push(match p.ParameterType {
                D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS => RootParam::Constants { num: p.Anonymous.Constants.Num32BitValues },
                D3D12_ROOT_PARAMETER_TYPE_CBV => RootParam::View(ViewKind::Cbv),
                D3D12_ROOT_PARAMETER_TYPE_SRV => RootParam::View(ViewKind::Srv),
                D3D12_ROOT_PARAMETER_TYPE_UAV => RootParam::View(ViewKind::Uav),
                D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE => RootParam::Table,
                t => return Err(err!("unknown root parameter type {t:?}")),
            });
        }
        Ok(out)
    }
}
