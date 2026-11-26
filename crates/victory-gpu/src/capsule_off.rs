//! `VICTORY_CAPSULE` without the `capsule` feature (play builds): the
//! capture's entry points as no-ops, so call sites cost nothing and the
//! capsule crate is not linked. See `capsule_cap.rs`.
#![allow(clippy::unused_self, clippy::needless_pass_by_value, dead_code)]

use std::sync::Arc;

use crate::shadow::Shadow;

#[allow(dead_code)]
pub(crate) enum Binding {
    Constants(Vec<u32>),
    Directory,
    Faults,
    SlotTable,
    View { class: &'static str, title: u64 },
    Uav { gpu: u64 },
    Table { gpu: u64 },
}

pub(crate) type Afters = Option<(u64, Vec<Arc<Shadow>>, Vec<(u64, crate::object::This, bool)>)>;
#[inline(always)]
pub(crate) fn texture_of(_: &crate::descriptor::View) -> Option<(crate::object::This, bool)> {
    None
}
#[inline(always)]
pub(crate) const fn texture_id(_: u8, _: u32) -> u64 {
    0
}
#[inline(always)]
pub(crate) fn record_befores(_: &crate::host::HostList, _: &Afters) {}

#[inline(always)]
pub(crate) const fn wanted() -> bool {
    false
}
#[inline(always)]
pub(crate) const fn by_address() -> bool {
    false
}
#[inline(always)]
pub(crate) const fn active() -> bool {
    false
}
#[inline(always)]
pub(crate) const fn open_now() -> bool {
    false
}
#[inline(always)]
pub(crate) fn copies(_: &[Arc<Shadow>]) -> bool {
    false
}
#[inline(always)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn dispatch(_: &str, _: &[u8], _: &[u8], _: u32, _: usize, _: [u32; 3], _: Vec<Vec<u32>>, _: Vec<(u32, u64)>) -> Option<u64> {
    None
}
#[inline(always)]
pub(crate) fn cpu_write(_: u64, _: usize, _: &[u8]) {}
#[inline(always)]
pub(crate) fn table_views(_: u64, _: u64) {}
#[inline(always)]
pub(crate) fn title_range(_: u64, _: u64) {}
#[inline(always)]
pub(crate) fn title_copy(_: &str, _: usize, _: u64, _: u64, _: u64) {}
#[inline(always)]
pub(crate) fn title_copy_ran(_: usize, _: usize, _: usize) {}
#[inline(always)]
pub(crate) fn merge(_: usize, _: &[u8]) {}
#[inline(always)]
pub(crate) fn frame_tick() {}
#[inline(always)]
pub(crate) fn declared_write(_: usize, _: &Arc<Shadow>, _: u64, _: u64) {}
#[inline(always)]
pub(crate) fn list_declared_copies(_: usize) -> Vec<Arc<Shadow>> {
    Vec::new()
}
#[inline(always)]
pub(crate) fn set_list(_: usize) {}
#[inline(always)]
pub(crate) fn bind_root(_: usize) {}
#[inline(always)]
pub(crate) fn bind(_: u32, _: Binding) {}
#[inline(always)]
pub(crate) fn root_blob(_: usize, _: &[u8]) {}
#[inline(always)]
pub(crate) fn window_step(_: usize, _: &str) -> bool {
    false
}
#[inline(always)]
pub(crate) fn also(_: &str) -> bool {
    false
}
#[inline(always)]
pub(crate) fn heap_slots(_: &[(u8, u32, String, Option<(u64, u64)>)]) {}
#[inline(always)]
pub(crate) fn directory(_: &[u32]) {}
#[inline(always)]
pub(crate) fn set_dispatch_x(_: u32, _: u32, _: u32, _: u32) {}
#[inline(always)]
pub(crate) fn set_dispatch_x_clear() {}
#[inline(always)]
pub(crate) fn indirect_at() -> Option<u64> {
    None
}
#[inline(always)]
pub(crate) fn set_indirect(_: u64, _: [u8; 12], _: u32) {}
#[inline(always)]
pub(crate) fn record_afters(_: &crate::host::HostList, _: Afters) {}
#[inline(always)]
pub(crate) fn after(_: u64, _: u64, _: &[u8]) {}
#[inline(always)]
pub(crate) fn slot_table(_: &[u8]) {}
