//! Replays the dispatch events of a capsule on a D3D12 device (hardware or WARP).
//!
//! * [`args`] – command line parsing.
//! * [`plan`] – pure logic: descriptor heap layout, guest-address directory, root parameter
//!   binding, piece diffing for `writes.idx`.
//! * [`d3d`] – D3D12 device plumbing.
//! * [`replay`] – the engine tying them together ([`run`]).
//!
//! Binding conventions (shared with the translation layer and `capsule::synth`):
//! * `root_views` slot == root parameter index; a root SRV/UAV/CBV gets the GPU VA of the copy
//!   buffer + offset, or of the directory buffer for [`capsule::DIR_COPY`].
//! * `user_data` feeds the first ROOT_CONSTANTS parameter (zero padded / truncated).
//! * `tables[i]` binds the i-th DESCRIPTOR_TABLE parameter to descriptor `base` of guest heap
//!   `heap`; [`capsule::COPY_HEAP`] names the per-copy raw UAV region (slot i = i-th copy in
//!   ascending copy id order).
//! * The directory buffer has 2^24 `uint2` entries, one per 64 KiB guest page:
//!   {copy view index + 1 (0 = unmapped), offset of the page start inside that copy (mod 2^32)}.
//! * Indirect dispatches read the captured 12-byte argument blob and issue a direct Dispatch.

pub mod args;
pub mod d3d;
pub mod plan;
pub mod replay;

pub use args::{Options, USAGE, parse_args};
pub use replay::{Summary, run};
