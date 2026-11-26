//! The title's clock: the performance counter and the tick counts, through
//! `victory_gpu::title_clock`. That is the system's clock unless a frame
//! capture is open (`VICTORY_RECORD`, `VICTORY_CAPSULE`). While one is open
//! the title sees 1/30 s a present, so the capture's stall does not reach
//! its auto-exposure, animation or physics.
#![allow(non_snake_case)]

use crate::{HleModule, hle_export};

pub extern "system" fn QueryPerformanceCounter(out: *mut i64) -> i32 {
    if out.is_null() {
        return 0;
    }
    // SAFETY: the title's out pointer, checked above.
    unsafe { out.write(victory_gpu::title_clock::now()) };
    1
}

pub extern "system" fn GetTickCount64() -> u64 {
    victory_gpu::title_clock::tick_count64()
}

pub extern "system" fn GetTickCount() -> u32 {
    GetTickCount64() as u32
}

pub(crate) fn module() -> HleModule {
    HleModule {
        name: "clock",
        dlls: &["kernel32.dll", "kernelbase.dll", "api-ms-win-core-profile-*", "api-ms-win-core-sysinfo-*"],
        exports: vec![hle_export!(QueryPerformanceCounter), hle_export!(GetTickCount64), hle_export!(GetTickCount)],
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_title_counter_is_the_systems_without_a_capture() {
        let (mut a, mut b) = (0i64, 0i64);
        assert_eq!(super::QueryPerformanceCounter(&mut a), 1);
        assert_eq!(super::QueryPerformanceCounter(&mut b), 1);
        assert!(a > 0 && b >= a && b - a < victory_gpu::title_clock::frequency(), "{a} vs {b}");
        assert_eq!(super::QueryPerformanceCounter(std::ptr::null_mut()), 0);
        assert!(super::GetTickCount64() > 0);
    }
}
