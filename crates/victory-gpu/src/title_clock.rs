//! The title's clock while a frame is captured.
//!
//! A frame recording (`VICTORY_RECORD`) or a capsule (`VICTORY_CAPSULE`)
//! stalls the title for seconds to minutes. Through its clock the title then
//! sees one very long frame. Its auto-exposure adapted to it, and the
//! recorded frame came out blown (gs_intro: a 77 s frame, the picture 100%
//! white).
//!
//! While such a window is open, the title's clock (`QueryPerformanceCounter`
//! and the tick counts, through victory-hle) advances one 30th of a second
//! per present. Inside a frame it follows real time, up to that much. When
//! the last window closes, an offset takes up the difference. Readings never
//! go backwards. Outside windows, and in a run that never opens one, the
//! clock is the system's.
//!
//! The capture code opens and closes windows ([`begin`], [`end`]); the
//! title's present calls [`presented`]. Readings by the title's own `rdtsc`
//! are not covered.
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

/// Whether a window was ever opened: until then every reading is the system's.
static USED: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
struct Clock {
    /// Ticks taken out of the system's clock (stalls hidden so far).
    hidden: i64,
    /// Windows open (a capsule and its recorder may overlap).
    open: u32,
    /// The title's clock when the window opened.
    base: i64,
    /// Presents since then, and the system's clock at the last one.
    presents: i64,
    at_present: i64,
    /// Ticks a present stands for (one 30th of a second).
    step: i64,
    /// The title's clock at the last present, for the delta log.
    last_present: i64,
    /// Presents logged after the last window closed.
    after: u32,
}

impl Clock {
    /// The title's clock when the system's reads `real`.
    fn at(&self, real: i64) -> i64 {
        if self.open > 0 {
            // Within a frame: real time up to a 30th of a second, then a 64th of real time. A title
            // thread that waits for more than a 30th of a second of its clock within one frame (a
            // timed wait in a loop on QueryPerformanceCounter) saw its clock stand and never ended
            // the frame: cgrt4 and cgrt6 hung with every title thread on this lock (hang watch).
            let inside = (real - self.at_present).max(0);
            let shown = inside.min(self.step - 1) + (inside - (self.step - 1)).max(0) / 64;
            self.base + self.presents * self.step + shown
        } else {
            real - self.hidden
        }
    }

    fn begin(&mut self, real: i64, freq: i64) {
        if self.open == 0 {
            self.base = real - self.hidden;
            self.presents = 0;
            self.at_present = real;
            self.step = (freq / 30).max(1);
        }
        self.open += 1;
    }

    fn end(&mut self, real: i64) -> Option<i64> {
        if self.open == 0 {
            return None;
        }
        if self.open == 1 {
            let title = self.at(real);
            self.open = 0;
            let more = real - title - self.hidden;
            self.hidden = real - title;
            self.after = 0;
            return Some(more);
        }
        self.open -= 1;
        None
    }

    /// A present: the delta the title's clock moved since the last one.
    fn presented(&mut self, real: i64) -> i64 {
        if self.open > 0 {
            // (What the frame showed past its 30th stays: readings never go backwards.)
            let inside = (real - self.at_present).max(0);
            self.base += (inside - (self.step - 1)).max(0) / 64;
            self.presents += 1;
            self.at_present = real;
        }
        let now = self.at(real);
        let delta = now - self.last_present;
        self.last_present = now;
        delta
    }
}

static CLOCK: Mutex<Clock> = Mutex::new(Clock {
    hidden: 0,
    open: 0,
    base: 0,
    presents: 0,
    at_present: 0,
    step: 1,
    last_present: 0,
    after: 0,
});

fn lock() -> std::sync::MutexGuard<'static, Clock> {
    CLOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// The system's performance counter and its frequency.
#[cfg(windows)]
fn real() -> i64 {
    let mut v = 0i64;
    // SAFETY: a valid out pointer.
    unsafe { windows_sys::Win32::System::Performance::QueryPerformanceCounter(&mut v) };
    v
}
#[cfg(windows)]
fn freq() -> i64 {
    static F: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
    *F.get_or_init(|| {
        let mut v = 0i64;
        // SAFETY: a valid out pointer.
        unsafe { windows_sys::Win32::System::Performance::QueryPerformanceFrequency(&mut v) };
        v.max(1)
    })
}
#[cfg(not(windows))]
fn real() -> i64 {
    0
}
#[cfg(not(windows))]
fn freq() -> i64 {
    1
}

/// The title's performance counter now.
pub fn now() -> i64 {
    let r = real();
    if !USED.load(Ordering::Relaxed) {
        return r;
    }
    lock().at(r)
}

/// How far the title's clock is behind the system's, in ticks (for the tick
/// counts, which keep the system's base).
pub fn behind() -> i64 {
    if !USED.load(Ordering::Relaxed) {
        return 0;
    }
    let r = real();
    r - lock().at(r)
}

/// The tick count (milliseconds since start-up) the title sees: the
/// system's, less what the title's clock is behind.
pub fn tick_count64() -> u64 {
    #[cfg(windows)]
    // SAFETY: no preconditions.
    let system = unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() };
    #[cfg(not(windows))]
    let system = 0u64;
    let behind = (i128::from(behind().max(0)) * 1000 / i128::from(freq())) as u64;
    system.saturating_sub(behind)
}

/// The performance counter's frequency.
pub fn frequency() -> i64 {
    freq()
}

/// A capture window opens (`why` for the log).
pub fn begin(why: &str) {
    USED.store(true, Ordering::Relaxed);
    let mut c = lock();
    c.begin(real(), freq());
    tracing::info!(why, open = c.open, "title clock: the title sees 1/30 s a present while the capture runs");
}

/// A capture window closes.
pub fn end(why: &str) {
    let mut c = lock();
    if let Some(more) = c.end(real()) {
        tracing::info!(
            why,
            hidden_now_s = format_args!("{:.1}", more as f64 / freq() as f64),
            hidden_total_s = format_args!("{:.1}", c.hidden as f64 / freq() as f64),
            "title clock: the capture's time is hidden from the title"
        );
    }
}

/// The title presented a frame: logs the delta its clock moved, every
/// present while a window is open and for 10 after.
pub fn presented() {
    if !USED.load(Ordering::Relaxed) {
        return;
    }
    let mut c = lock();
    let delta = c.presented(real());
    let ms = delta as f64 * 1e3 / freq() as f64;
    if c.open > 0 {
        tracing::info!(ms = format_args!("{ms:.1}"), presents = c.presents, "title clock: frame delta inside the window");
    } else if c.after < 10 {
        c.after += 1;
        tracing::info!(ms = format_args!("{ms:.1}"), "title clock: frame delta after the window");
    }
}

#[cfg(test)]
mod tests {
    use super::Clock;

    #[test]
    fn the_title_clock_never_goes_back_and_hides_the_window() {
        let freq = 3000;
        let step = freq / 30; // 100 ticks a present
        let mut c = Clock { step: 1, ..Default::default() };
        let mut last = i64::MIN;
        let mut read = |c: &Clock, real: i64| {
            let t = c.at(real);
            assert!(t >= last, "went back: {t} < {last} at real {real}");
            last = t;
            t
        };
        // Outside: the system's clock.
        assert_eq!(read(&c, 1000), 1000);
        c.begin(1000, freq);
        // Inside: a frame follows real time up to one step, then a 64th of real time (a title
        // thread waiting longer than a step within one frame still sees its clock move).
        let extra = |inside: i64| (inside - (step - 1)).max(0) / 64;
        assert_eq!(read(&c, 1050), 1050);
        assert_eq!(read(&c, 9000), 1000 + step - 1 + extra(8000));
        // A present after a long stall moves one step past what the frame showed.
        let d = c.presented(50_000);
        let base = 1000 + extra(49_000);
        assert_eq!(read(&c, 50_000), base + step);
        assert_eq!(read(&c, 50_030), base + step + 30);
        // Overlapping windows: the inner end changes nothing.
        c.begin(50_040, freq);
        assert_eq!(c.end(50_041), None);
        c.presented(200_000);
        // The last end: what the title saw continues from there, monotonically.
        let at_end = read(&c, 200_010);
        let more = c.end(200_010).unwrap();
        assert!(more > 190_000);
        assert_eq!(read(&c, 200_010), at_end);
        assert_eq!(read(&c, 200_510), at_end + 500);
        // The deltas the title sees at presents are one step each inside.
        let _ = d;
        let mut c2 = Clock { step: 1, ..Default::default() };
        c2.begin(0, freq);
        c2.presented(10); // first: from 0
        let mut at = 10;
        for (i, real) in [5_000, 90_000, 91_000].into_iter().enumerate() {
            assert_eq!(c2.presented(real), step + extra(real - at), "present {i}");
            at = real;
        }
    }
}
