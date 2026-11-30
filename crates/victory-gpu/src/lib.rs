//! D3D12.X on host D3D12.
//!
//! D3D12.X records commands from code inlined into the title, which writes
//! packets into the command list while its put pointer is below a limit and
//! calls the list's method otherwise. Our lists keep the limits at zero, so
//! every command arrives here as a call, to be run on host D3D12. The
//! title's GPU addresses are CPU addresses (console memory is unified).
//!
//! [`device`] is the device object titles create, [`dxgi`] its adapter side,
//! [`resource`] heaps and resources, [`fence`] fences, [`queue`] command
//! queues, [`list`] command allocators and lists, [`descriptor`]
//! descriptor heaps, [`root`] root signatures, [`query`] query heaps,
//! [`signature`] command signatures, [`pipeline`] pipeline states,
//! [`frame`] frame pacing, [`object`] what all console graphics objects
//! share, [`console`] which console model the title sees. Planned:
//! `present` (swap chain).

#[cfg(windows)]
mod ambient;
#[cfg(all(windows, feature = "diagnostics"))]
mod capture;
#[cfg(all(windows, feature = "diagnostics"))]
pub use capture::world_started;
/// When the title's first 3D frame was presented: only diagnostics builds
/// count draws per frame, so without them never (keys timed `w<seconds>`
/// then never fire).
#[cfg(not(all(windows, feature = "diagnostics")))]
pub fn world_started() -> Option<std::time::Instant> {
    None
}
#[cfg(windows)]
mod compose;
#[cfg(all(windows, feature = "capsule"))]
mod capsule_cap;
#[cfg(all(windows, not(feature = "capsule")))]
#[path = "capsule_off.rs"]
mod capsule_cap;
pub mod console;
#[cfg(all(windows, feature = "diagnostics"))]
mod copystat;
#[cfg(all(windows, feature = "diagnostics"))]
mod faultbook;
#[cfg(windows)]
mod cores;
pub mod descriptor;
pub mod device;
#[cfg(windows)]
mod draw;
#[cfg(windows)]
mod facetrace;
#[cfg(windows)]
mod fillcheck;
#[cfg(windows)]
pub mod dxr;
pub mod dxgi;
pub mod fence;
pub mod frame;
#[cfg(all(windows, feature = "diagnostics"))]
mod book;
#[cfg(windows)]
mod host;
#[cfg(windows)]
mod indirect;
#[cfg(windows)]
mod inplace;
#[cfg(windows)]
mod land;
pub mod list;
pub mod object;
pub mod pipeline;
#[cfg(windows)]
mod picked;
#[cfg(windows)]
mod pool;
#[cfg(all(windows, feature = "diagnostics"))]
mod popwatch;
#[cfg(windows)]
mod primitive;
pub mod query;
pub mod queue;
#[cfg(all(windows, feature = "diagnostics"))]
pub mod replay;
#[cfg(windows)]
mod residency;
#[cfg(windows)]
mod wstrim;
pub mod resource;
pub mod root;
#[cfg(windows)]
mod hosttrace;
#[cfg(windows)]
mod remapland;
#[cfg(windows)]
mod safecopy;
#[cfg(windows)]
mod census;
#[cfg(windows)]
mod sampler;
#[cfg(windows)]
pub mod shader_cache;
#[cfg(windows)]
mod memory;
/// The title mapped (or, `mapped` false, unmapped) `pages` 64 KiB pages at
/// `at` (title memory by address: `VICTORY_MEMORY_ZERO`, `VICTORY_BUILDER_FAULTS`).
pub fn note_title_mapping(at: u64, pages: usize, mapped: bool) {
    #[cfg(windows)]
    memory::title_mapped(at, pages, mapped);
    #[cfg(not(windows))]
    let _ = (at, pages, mapped);
}
#[cfg(windows)]
mod texaddr;
#[cfg(windows)]
mod shadow;
#[cfg(windows)]
mod tiles;
pub mod signature;
mod switch;
mod live;
#[cfg(all(windows, feature = "diagnostics"))]
mod ab;
#[cfg(windows)]
mod tdr;
#[cfg(windows)]
mod trail;
#[cfg(windows)]
mod texture;
pub mod timeline;
pub mod title_clock;
#[cfg(windows)]
pub mod titlewrite;
#[cfg(windows)]
mod upload;
/// Host libraries recording into title lists (`VICTORY_DLSS`).
#[cfg(all(windows, feature = "nvidia"))]
pub mod external;
/// NVIDIA Streamline: DLSS, frame generation, Reflex (harness/DLSS_FG.md).
#[cfg(all(windows, feature = "nvidia"))]
pub mod streamline;
#[cfg(windows)]
mod watch;
#[cfg(windows)]
mod texback;

#[cfg(windows)]
pub use host::on_failure;

/// Whether `switch` is on now, if it is one of those `VICTORY_AB` turns on and
/// off while the title runs (`ab`).
#[cfg(all(windows, feature = "diagnostics"))]
pub fn switched(switch: &str) -> Option<bool> {
    ab::pick(switch)
}

/// What the frame is at (`copystat::phase`), for the sampling profiler.
#[cfg(all(windows, feature = "diagnostics"))]
pub fn frame_phase() -> u32 {
    copystat::phase()
}

/// Release builds keep no phases: the profiler (`VICTORY_PROFILE`) labels
/// every sample 0.
#[cfg(all(windows, not(feature = "diagnostics")))]
pub fn frame_phase() -> u32 {
    0
}

#[cfg(windows)]
pub use census::title_memory_reserved;
#[cfg(windows)]
pub use inplace::{title_memory_freeing, title_memory_section, title_memory_section_gone, title_memory_view};
#[cfg(windows)]
pub use watch::{
    kernel_writing, title_memory_allocated, title_memory_freed, title_memory_reading, title_memory_remapped,
    title_memory_remapping, title_memory_splitting, title_memory_unmapping, title_memory_written,
    writing as kernel_will_write,
};
