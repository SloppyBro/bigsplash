//! Host work that a host library records into a title's command list in
//! place of a console one (NVIDIA DLSS through Streamline, in place of the
//! title's FidelityFX upscaler): the host device, a title texture's host
//! copy in the state the library is told, and the host list itself.
//!
//! After upstream VIctory 0b35b7f (`external.rs`, for the PC FidelityFX
//! path), with one addition: lists whose calls are only written down
//! (`VICTORY_THIN`, cgbase's default) have no host list while the title
//! records, so the work is put into the list's stream ([`on_list`]) and runs
//! in order on the list of ours that the stream is translated onto.

use windows::Win32::Graphics::Direct3D12::{ID3D12Device, ID3D12GraphicsCommandList, ID3D12Resource};

use crate::object::{Object, This};

/// A title list, or the list of ours its calls are translated onto: what
/// [`on_list`] hands its work. Only valid inside that work.
#[derive(Clone, Copy)]
pub struct ListRef(This);

impl ListRef {
    /// The list.
    pub(crate) fn this(self) -> This {
        self.0
    }
}

/// Work for a list: runs with the list its host commands go to.
pub type Job = Box<dyn FnOnce(ListRef) + Send>;

/// The host D3D12 device, created on first use; `None` without a host GPU.
pub fn host_device() -> Option<ID3D12Device> {
    crate::host::host().map(|h| h.device.clone())
}

/// Runs `job` at this point of the title list `list`'s recording: now, on a
/// list with a host list; later, in order, on the list of ours its calls
/// are translated onto (`VICTORY_THIN`). `false` (and `job` dropped) if the
/// list is not recording.
pub fn on_list(list: *const Object, job: Job) -> bool {
    if list.is_null() {
        return false;
    }
    match crate::list::thin::defer(list, job) {
        Ok(()) => true,
        Err(job) => {
            if crate::list::host_list(list).is_none() {
                return false;
            }
            job(ListRef(list));
            true
        }
    }
}

/// Runs a job written down by [`crate::list::thin::defer`] on `list`.
pub(crate) fn run(job: Job, list: This) {
    job(ListRef(list));
}

/// A title texture's host copy, moved to the host resource `state` in
/// `list`, and the state it is in: `state` without the bits the host copy
/// cannot take (see `host::legal_state`). What the list records next finds
/// it there and must leave it there. The list holds the texture until it is
/// reset. `None` for a buffer, or without a host list.
pub fn host_texture(list: ListRef, resource: *const Object, state: u32) -> Option<(ID3D12Resource, u32)> {
    let host = crate::list::host_list(list.0)?;
    let texture = crate::resource::host_resource(resource)?.clone();
    crate::list::ensure_state(host, resource, state);
    let state = crate::host::legal_state(&texture, state);
    Some((texture, state))
}

/// Brings a title-written input up to date on `list`, by the same alias,
/// upload and depth-twin rules as a shader-resource view of a draw.
pub fn prepare_input(list: ListRef, resource: *const Object) -> Option<()> {
    let host = crate::list::host_list(list.0)?;
    let texture = crate::resource::host_resource(resource)?;
    let aliased = crate::resource::alias_of(resource)
        .is_some_and(|source| crate::texture::alias(host, resource, source.get()));
    if !aliased && crate::texture::title_written(texture) {
        crate::texture::upload_from(host, resource, 0);
    }
    host.twin_use(resource, false, false);
    Some(())
}

/// The library wrote `resource` on the host list: its contents are the host
/// copy's, not title memory's.
pub fn output_written(resource: *const Object) {
    crate::texture::host_written(resource);
}

/// Settles submitted title work before a library releases its own GPU
/// resources.
pub fn finish_submitted() {
    crate::host::settle_for_fence();
}

/// Runs `f` with the host list behind `list` (open for recording); `None`
/// without one. What `f` binds (descriptor heaps, root signatures, pipeline,
/// targets) is set again before the list's next draw or dispatch.
pub fn record<R>(list: ListRef, f: impl FnOnce(&ID3D12GraphicsCommandList) -> R) -> Option<R> {
    let mut out = None;
    crate::list::with_host_state(list.0, |host, state| {
        out = Some(f(&host.list));
        state.replay(host);
    });
    out
}

/// The number of frames the title has presented so far.
pub fn title_frames() -> u64 {
    crate::queue::frames()
}
