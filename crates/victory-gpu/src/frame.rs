//! Frame pacing: the title sets a frame interval and waits for each frame
//! to begin. Ours is a clock started by the first interval set, ticking
//! once per interval; the token is the frame number. Each event kind
//! (origin, vblank, flip) happens once per tick, so two waits for the same
//! kind never end on the same tick: the title polls the origin
//! with "token on time-out" (starting its next frame at once) and is paced
//! by a blocking wait for the flip before each present.
//!
//! shortcut: event offsets are ignored (every event is at the tick); tie
//! the clock to presentation if a title paces by them.
//!
//! `VICTORY_FRAME_PACE=console` (the default; `=clock`: the clock alone) adds what the console's
//! WaitFrameEventX): the frame's period, and whether frames reached the
//! display. An origin is signalled only if every frame begun before it has
//! flipped or is still within its deadline (the end of the interval period
//! - 1 intervals after its own origin); otherwise the next frame waits until
//! the late one has flipped. A frame begun early (token on time-out) has its
//! PresentX wait until its origin is signalled. A flip wait ends when a
//! presented frame flips, not on a tick. Without it the origin and flip
//! waits follow the clock alone, so a title whose frames take longer than
//! the interval is never held at its frame boundary and runs ahead until a
//! bound of ours (lists in the air) stops it in the middle of a frame.
//! "Flipped" here: the card has run the copy of the frame into our swap
//! chain's back buffer (the host's flip itself follows at the compositor's
//! pace): approximate by up to a refresh.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::object::{HRESULT, S_FALSE, S_OK, This};

/// What a wait returns when its time is up first.
const TIMEOUT: HRESULT = S_FALSE;
/// The frame-origin event: the one that starts frames and makes tokens.
const ORIGIN: u32 = 0;
/// Make the frame's token even if the wait times out (the title starts the
/// frame early).
const TOKEN_ON_TIMEOUT: u32 = 2;
const SIXTIETH: Duration = Duration::from_micros(16_667);

struct Clock {
    start: Instant,
    interval: Duration,
    /// The tick number at `start` (ticks go on across interval changes).
    first: u64,
}

static CLOCK: Mutex<Option<Clock>> = Mutex::new(None);
static FRAME: AtomicU64 = AtomicU64::new(0);

fn clock() -> std::sync::MutexGuard<'static, Option<Clock>> {
    CLOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// `VICTORY_FRAME_PACE=console` (the default, both consoles): origins and
/// flips as the console has them (see the module's note); `=clock`: the
/// clock alone, as before (play-rt12: xpe1/xpf1 vs xpa1/xpb1, lanes/xmem.md).
pub(crate) fn console() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        // (Unit tests keep the clock unless asked: the clock's own test runs
        // the title's waits with no frames presented.)
        let on = std::env::var("VICTORY_FRAME_PACE").map_or(!cfg!(test), |v| v.trim() == "console");
        tracing::info!(on, "frame pacing by the period and by what reached the display (VICTORY_FRAME_PACE=console)");
        on
    })
}

/// The title's period: intervals from a frame's origin to its display (1-4).
static PERIOD: AtomicU32 = AtomicU32::new(1);

/// [`PERIOD`].
pub(crate) fn period() -> u32 {
    PERIOD.load(Ordering::Relaxed)
}

/// The display event: a presented frame flipped.
const FLIP: u32 = 2;

/// A frame begun (a token handed out) and not yet seen on the display.
struct Begun {
    token: u64,
    /// The tick of its origin; for a frame begun early, the one it waits for.
    tick: u64,
    /// Its origin has been signalled (a frame begun early: not until its
    /// PresentX waits for it).
    signalled: bool,
    /// The number of its present (`queue::present`), once PresentX names it.
    present: Option<u64>,
    /// The value our fence gets when the card has copied it into our back
    /// buffer, once its present is sent.
    fence: Option<u64>,
}

struct Pace {
    /// Oldest first.
    begun: VecDeque<Begun>,
    /// Presented frames seen flipped so far, and as many as the last flip
    /// wait that ended had seen (the flip event resets when a wait ends).
    flips: u64,
    flips_seen: u64,
}

static PACE: Mutex<Pace> = Mutex::new(Pace {
    begun: VecDeque::new(),
    flips: 0,
    flips_seen: 0,
});
/// Notified when a present is sent (a frame got its fence value).
static SENT: Condvar = Condvar::new();

fn pace() -> std::sync::MutexGuard<'static, Pace> {
    PACE.lock().unwrap_or_else(|e| e.into_inner())
}

/// The most frames a title has begun beyond one it has not presented: an
/// older one is taken as never presented (it can never flip).
const AHEAD_MOST: usize = 4;
/// The longest an origin, a present or a flip wait waits for a flip when the
/// title's own time-out is longer: a guard against our flips never coming
/// (a present we failed to send), counted as given up.
const GUARD: Duration = Duration::from_secs(1);

/// Counters for the pacing line, by [`P`].
static PACE_STATS: [AtomicU64; 14] = [const { AtomicU64::new(0) }; 14];
#[derive(Clone, Copy)]
enum P {
    Origins,
    /// Origin waits held by a late frame's flip, and their microseconds.
    OriginHeld,
    OriginHeldUs,
    /// Presents of a frame begun early that waited for its origin.
    PresentHeld,
    PresentHeldUs,
    FlipWaits,
    FlipWaitUs,
    FlipTimeouts,
    /// Frames seen flipped; frames dropped as never presented.
    Flipped,
    Never,
    /// Waits that gave up at [`GUARD`].
    GaveUp,
    /// Frames begun and not flipped, summed at each origin, and the most.
    DepthSum,
    DepthMost,
    /// Frames begun early (token on time-out).
    Early,
}

fn count(p: P, n: u64) {
    PACE_STATS[p as usize].fetch_add(n, Ordering::Relaxed);
}

/// When tick `tick` is (or was).
fn tick_at(tick: u64) -> Instant {
    let mut clock = clock();
    let c = clock.get_or_insert_with(|| Clock {
        start: Instant::now(),
        interval: SIXTIETH,
        first: 0,
    });
    let n = tick.saturating_sub(c.first);
    let at = c
        .interval
        .saturating_mul(u32::try_from(n).unwrap_or(u32::MAX));
    c.start.checked_add(at).unwrap_or(c.start)
}

/// Whether the card has run what signals our fence to `value`, waiting up
/// to `limit`.
fn card_ran(value: u64, limit: Duration) -> bool {
    #[cfg(windows)]
    return crate::host::card_wait(value, limit);
    #[cfg(not(windows))]
    {
        let _ = (value, limit);
        true
    }
}

/// Takes what has flipped off the front: every frame up to the newest whose
/// present the card has run (a frame presented later flips the ones before
/// it, presented or not), and a front frame never presented once the title
/// is [`AHEAD_MOST`] frames beyond it.
fn observe(p: &mut Pace) {
    if let Some(i) = p
        .begun
        .iter()
        .rposition(|b| b.fence.is_some_and(|v| card_ran(v, Duration::ZERO)))
    {
        let gone: Vec<Begun> = p.begun.drain(..=i).collect();
        let flipped = gone.iter().filter(|b| b.present.is_some()).count() as u64;
        p.flips += flipped;
        count(P::Flipped, flipped);
        count(P::Never, gone.len() as u64 - flipped);
    }
    while p.begun.len() > AHEAD_MOST && p.begun.front().is_some_and(|b| b.present.is_none()) {
        p.begun.pop_front();
        count(P::Never, 1);
    }
}

/// The console's origin condition, for the frames begun before `before`
/// (all if `None`): each has flipped or is still within its deadline (the
/// end of the interval `period - 1` after its origin's). Waits until it
/// holds or `until`: whether it holds.
fn gate(before: Option<u64>, until: Instant) -> bool {
    let period = u64::from(PERIOD.load(Ordering::Relaxed));
    let mut p = pace();
    loop {
        observe(&mut p);
        let now = Instant::now();
        let late = p
            .begun
            .iter()
            .take_while(|b| before.is_none_or(|t| b.token < t))
            .find(|b| tick_at(b.tick + period) <= now)
            .map(|b| b.fence);
        let Some(fence) = late else {
            return true;
        };
        if now >= until {
            return false;
        }
        let left = until - now;
        match fence {
            // Sent: the card is waited for (a little at a time: a newer
            // frame flipping lets it go too).
            Some(value) => {
                drop(p);
                card_ran(value, left.min(Duration::from_millis(20)));
                p = pace();
            }
            // Not sent yet: until a present is.
            None => {
                p = SENT
                    .wait_timeout(p, left.min(Duration::from_millis(5)))
                    .unwrap_or_else(|e| e.into_inner())
                    .0
            }
        }
    }
}

/// `now + limit` (the title's time-out), no later than [`GUARD`] from now;
/// whether the guard is the nearer.
fn deadline(limit: Duration) -> (Instant, bool) {
    let now = Instant::now();
    if limit > GUARD {
        (now + GUARD, true)
    } else {
        (now + limit, false)
    }
}

/// PresentX of the frame `token`, the title's present number `number`: a
/// frame begun early waits for its origin (console pacing).
pub(crate) fn presenting(token: u64, number: u64) {
    let early = {
        let mut p = pace();
        let Some(b) = p.begun.iter_mut().find(|b| b.token == token) else {
            return;
        };
        b.present = Some(number);
        (console() && !b.signalled).then_some(b.tick)
    };
    let Some(tick) = early else {
        return;
    };
    let began = Instant::now();
    let _held = crate::timeline::span("a present waits for its frame's origin");
    if let Some(wait) = tick_at(tick).checked_duration_since(began) {
        std::thread::sleep(wait);
    }
    let (until, _) = deadline(Duration::MAX);
    if !gate(Some(token), until) {
        count(P::GaveUp, 1);
    }
    if let Some(b) = pace().begun.iter_mut().find(|b| b.token == token) {
        b.signalled = true;
    }
    count(P::PresentHeld, 1);
    count(P::PresentHeldUs, began.elapsed().as_micros() as u64);
}

/// The present numbered `number` was sent: the card has copied it to our
/// back buffer once our fence reaches `fence`.
pub(crate) fn sent(number: u64, fence: u64) {
    let mut p = pace();
    if let Some(b) = p.begun.iter_mut().rev().find(|b| b.present == Some(number)) {
        b.fence = Some(fence);
    }
    drop(p);
    SENT.notify_all();
}

/// The present numbered `number` is done with: one that sent nothing to
/// the card (no swap chain, nothing to show) counts as flipped, so that no
/// frame waits for it.
pub(crate) fn present_done(number: u64) {
    let mut p = pace();
    let Some(b) = p.begun.iter_mut().rev().find(|b| b.present == Some(number)) else {
        return;
    };
    if b.fence.is_none() {
        b.fence = Some(0);
        drop(p);
        SENT.notify_all();
    }
}

/// A flip wait (console pacing): ends when a presented frame has flipped
/// since the last one ended, or at the time-out.
fn flip_wait(limit: Duration) -> HRESULT {
    let began = Instant::now();
    let (until, guarded) = deadline(limit);
    let mut p = pace();
    let hr = loop {
        observe(&mut p);
        if p.flips > p.flips_seen {
            p.flips_seen = p.flips;
            break S_OK;
        }
        let now = Instant::now();
        if now >= until {
            // At the guard (the title waits longer): as if it had flipped.
            if guarded {
                count(P::GaveUp, 1);
                p.flips_seen = p.flips;
                break S_OK;
            }
            count(P::FlipTimeouts, 1);
            break TIMEOUT;
        }
        let left = until - now;
        match p.begun.iter().find_map(|b| b.fence) {
            Some(value) => {
                drop(p);
                card_ran(value, left.min(Duration::from_millis(20)));
                p = pace();
            }
            None => {
                p = SENT
                    .wait_timeout(p, left.min(Duration::from_millis(5)))
                    .unwrap_or_else(|e| e.into_inner())
                    .0
            }
        }
    };
    count(P::FlipWaits, 1);
    count(P::FlipWaitUs, began.elapsed().as_micros() as u64);
    hr
}

/// The pacing line, every 5 s (from the origin waits).
fn pace_line() {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    {
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        match *last {
            Some(t) if now.duration_since(t) < Duration::from_secs(5) => return,
            None => {
                *last = Some(now);
                return;
            }
            _ => *last = Some(now),
        }
    }
    let s: Vec<u64> = PACE_STATS
        .iter()
        .map(|c| c.swap(0, Ordering::Relaxed))
        .collect();
    let frames = s[P::Origins as usize].max(1) as f64;
    let ms = |p: P| s[p as usize] as f64 / 1000.0 / frames;
    let per = |p: P| s[p as usize] as f64 / frames;
    tracing::info!(
        "frame pacing per frame (VICTORY_FRAME_PACE=console: {}, period {}): {:.0} origins; origins held for a late frame's \
         flip {:.2} ({:.1} ms); frames begun early {:.2}, their presents held for the origin {:.2} ({:.1} ms); flip waits {:.2} \
         ({:.1} ms, timed out {:.2}); flipped {:.2}, never presented {:.2}; frames begun and not flipped {:.2} (most {}); \
         waits given up at the guard {}",
        console(),
        PERIOD.load(Ordering::Relaxed),
        frames,
        per(P::OriginHeld),
        ms(P::OriginHeldUs),
        per(P::Early),
        per(P::PresentHeld),
        ms(P::PresentHeldUs),
        per(P::FlipWaits),
        ms(P::FlipWaitUs),
        per(P::FlipTimeouts),
        per(P::Flipped),
        per(P::Never),
        per(P::DepthSum),
        s[P::DepthMost as usize],
        s[P::GaveUp as usize],
    );
}

/// Device method: a frame every `length` microseconds. The period is how
/// many intervals a frame may take to reach the display (pipeline depth),
/// not part of the rate.
pub(crate) extern "system" fn set_interval(
    _: This,
    _output: This,
    length: u32,
    period: u32,
    flags: u32,
) -> HRESULT {
    let interval = match length {
        0 => SIXTIETH,
        us => Duration::from_micros(u64::from(us)),
    };
    tracing::info!(
        ?interval,
        period,
        flags,
        "frame interval (period: intervals from a frame's origin to its display, the pipeline depth)"
    );
    // The console takes 1 to 4.
    PERIOD.store(period.clamp(1, 4), Ordering::Relaxed);
    // A new interval starts from now, after the last tick handed out.
    let first = LAST
        .iter()
        .map(|t| t.load(Ordering::Relaxed))
        .max()
        .unwrap_or(0);
    *clock() = Some(Clock {
        start: Instant::now(),
        interval,
        first,
    });
    S_OK
}

/// Device method: events are scheduled at every tick.
pub(crate) extern "system" fn schedule(
    _: This,
    _kind: u32,
    _offset: u32,
    _list: *const u8,
    _flags: u32,
) -> HRESULT {
    S_OK
}

/// Frames begun so far (frame waits that ended).
pub(crate) fn current() -> u64 {
    FRAME.load(Ordering::Relaxed)
}

/// [`current`], for the app's hang watch: a title that stops beginning frames is stuck
/// somewhere (skornuta/victory-memory-stack 0008).
pub fn begun() -> u64 {
    current()
}

/// For tests of what is done once a frame.
#[cfg(test)]
pub(crate) fn test_advance() {
    FRAME.fetch_add(1, Ordering::Relaxed);
}

/// Per event kind (origin, vblank, flip and later kinds): the last tick a
/// wait for it ended on.
static LAST: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

fn last(kind: u32) -> &'static AtomicU64 {
    &LAST[(kind as usize).min(LAST.len() - 1)]
}

/// The next tick after now and after the last one a wait for `kind` ended
/// on (an event happens once per tick: a wait woken a little early must not
/// let the next one end on the same tick), and how long until it.
fn next_tick(kind: u32) -> (u64, Duration) {
    let mut clock = clock();
    let c = clock.get_or_insert_with(|| Clock {
        start: Instant::now(),
        interval: SIXTIETH,
        first: 0,
    });
    let elapsed = c.start.elapsed().as_nanos();
    let interval = c.interval.as_nanos().max(1);
    let tick =
        (c.first + (elapsed / interval + 1) as u64).max(last(kind).load(Ordering::Relaxed) + 1);
    let at = u128::from(tick - c.first) * interval;
    (
        tick,
        Duration::from_nanos(at.saturating_sub(elapsed) as u64),
    )
}

/// Device method: blocks until the next tick (or the time-out); an origin
/// wait then hands out the new frame's token. Other events keep the token
/// the title passes. Ticks are absolute (start plus whole intervals), so
/// lateness never accumulates.
pub(crate) extern "system" fn wait(
    _: This,
    kind: u32,
    timeout_ms: u32,
    _list: *const u8,
    flags: u32,
    token: *mut u64,
) -> HRESULT {
    let origin = kind == ORIGIN;
    // How the title waits, per kind (the first few of each, and every
    // change of time-out or flags): whether it blocks or polls decides how
    // a throttle at the origin (the period's) reaches it.
    {
        static SEEN: Mutex<Vec<(u32, u32, u32)>> = Mutex::new(Vec::new());
        let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
        let n = seen.iter().filter(|s| s.0 == kind).count();
        if n < 4 || !seen.contains(&(kind, timeout_ms, flags)) {
            seen.push((kind, timeout_ms, flags));
            if seen.len() < 64 {
                tracing::info!(
                    kind,
                    timeout_ms,
                    flags,
                    frame = current(),
                    "the title's frame wait (kind 0 = origin)"
                );
            }
        }
    }
    let console = console();
    let limit = Duration::from_millis(u64::from(timeout_ms));
    if console && kind == FLIP {
        let _called = crate::timeline::span("the title's flip wait");
        return flip_wait(limit);
    }
    let called = Instant::now();
    let (mut tick, mut wait) = next_tick(kind);
    // A blocking wait for an event that has happened since the last wait
    // for it ended (a frame took longer than a tick) ends at once, on the
    // tick that passed: sleeping on to the next one cost 17 ms of every
    // 730 ms frame (run 58: "2.0 frame waits sleeping 16.8 ms"). Polls (a
    // time-out shorter than a tick) answer as before; with console pacing a
    // poll of the origin finds it signalled too (an origin nobody took stays
    // signalled).
    // `VICTORY_LATE_WAITS=1` sleeps to the next tick, as before.
    static SLEEP: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !*SLEEP.get_or_init(|| std::env::var_os("VICTORY_LATE_WAITS").is_some_and(|v| v == "1"))
        && (limit >= wait || (console && origin))
        && tick > last(kind).load(Ordering::Relaxed) + 1
    {
        tick -= 1;
        wait = Duration::ZERO;
    }
    let _called = crate::timeline::span("the title's frame wait");
    let hr = if wait > limit {
        std::thread::sleep(limit);
        TIMEOUT
    } else {
        std::thread::sleep(wait);
        // Console pacing: the origin also waits for frames past their
        // deadline to flip, within the title's time-out.
        let gated = !(console && origin) || {
            let held = Instant::now();
            let (until, guarded) = deadline(limit.saturating_sub(called.elapsed()));
            let mut open = gate(None, until);
            let us = held.elapsed().as_micros() as u64;
            if us >= 50 {
                count(P::OriginHeld, 1);
                count(P::OriginHeldUs, us);
            }
            // At the guard (the title waits longer): as if it had flipped.
            if !open && guarded {
                count(P::GaveUp, 1);
                open = true;
            }
            open
        };
        if gated {
            last(kind).fetch_max(tick, Ordering::Relaxed);
            S_OK
        } else {
            TIMEOUT
        }
    };
    #[cfg(all(windows, feature = "diagnostics"))]
    {
        use crate::copystat::{C, add};
        add(C::PaceWaits, 1);
        add(C::PaceUs, called.elapsed().as_micros() as u64);
    }
    // A frame begun on a time-out takes no tick: its flip still does. With
    // console pacing it takes the origin it would have waited for, and its
    // PresentX waits for that ([`presenting`]).
    if origin && (hr == S_OK || flags & TOKEN_ON_TIMEOUT != 0) {
        // Tokens count frames (consecutive), not ticks.
        let frame = FRAME.fetch_add(1, Ordering::Relaxed) + 1;
        if hr != S_OK {
            count(P::Early, 1);
            if console {
                last(kind).fetch_max(tick, Ordering::Relaxed);
            }
        }
        {
            let mut p = pace();
            observe(&mut p);
            p.begun.push_back(Begun {
                token: frame,
                tick,
                signalled: hr == S_OK,
                present: None,
                fence: None,
            });
            let depth = p.begun.len() as u64;
            count(P::DepthSum, depth);
            PACE_STATS[P::DepthMost as usize].fetch_max(depth, Ordering::Relaxed);
        }
        #[cfg(windows)]
        crate::capsule_cap::frame_tick();
        #[cfg(windows)]
        if frame.is_multiple_of(600) {
            crate::facetrace::line();
            crate::texture::card_writes_line();
        }
        if !token.is_null() {
            // SAFETY: checked non-null; the title passes its token.
            unsafe { token.write(frame) };
        }
    }
    if origin {
        count(P::Origins, 1);
        pace_line();
    }
    #[cfg(feature = "diagnostics")]
    tracing::debug!(
        kind,
        timeout_ms,
        flags,
        hr,
        tick,
        wait_us = wait.as_micros() as u64,
        frame = current(),
        "frame wait"
    );
    hr
}

/// Device method: no statistics are kept, so none are returned.
pub(crate) extern "system" fn statistics(
    _: This,
    _token: u64,
    _kinds: u32,
    count: *mut u32,
    _out: *mut u8,
) -> HRESULT {
    if !count.is_null() {
        // SAFETY: checked non-null.
        unsafe { count.write(0) };
    }
    S_OK
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_end_on_ticks_and_count_frames() {
        let null = std::ptr::null();
        assert_eq!(set_interval(null, null, 2_000, 1, 0), S_OK);
        let mut first = 0;
        assert_eq!(wait(null, 0, 1_000, std::ptr::null(), 0, &mut first), S_OK);
        let before = Instant::now();
        let mut second = 0;
        assert_eq!(wait(null, 0, 1_000, std::ptr::null(), 0, &mut second), S_OK);
        assert!(second > first);
        // At the tick, not at the time-out (a busy PC may wake it late).
        assert!(before.elapsed() <= Duration::from_millis(500));
        assert_eq!(wait(null, 0, 0, std::ptr::null(), 0, &mut second), TIMEOUT);
        // Tokens count frames, a frame started early on a time-out too.
        let mut early = 0;
        let flags = TOKEN_ON_TIMEOUT;
        assert_eq!(
            wait(null, 0, 0, std::ptr::null(), flags, &mut early),
            TIMEOUT
        );
        let mut next = 0;
        assert_eq!(wait(null, 0, 1_000, std::ptr::null(), 0, &mut next), S_OK);
        assert!(early == second + 1 && next == early + 1);
        assert!(LAST[0].load(Ordering::Relaxed) >= 2);

        // The title's loop (the clock is global, so in the same test): an
        // origin poll that times out (and starts the frame), then a
        // blocking flip wait. Each flip takes its own tick.
        const FLIP: u32 = 2;
        // (The ticks are far apart, and it may take a few tries: a busy PC
        // wakes a wait tens of milliseconds late at times.)
        assert_eq!(set_interval(null, null, 60_000, 3, 0), S_OK);
        let mut token = 0;
        let mut four = || -> Vec<u64> {
            (0..4)
                .map(|_| {
                    let _ = wait(null, 0, 0, std::ptr::null(), TOKEN_ON_TIMEOUT, &mut token);
                    assert_eq!(
                        wait(null, FLIP, u32::MAX, std::ptr::null(), 0, &mut token),
                        S_OK
                    );
                    LAST[2].load(Ordering::Relaxed)
                })
                .collect()
        };
        let mut flips = four();
        for _ in 0..10 {
            if flips.windows(2).all(|w| w[1] == w[0] + 1) {
                break;
            }
            flips = four();
        }
        assert!(flips.windows(2).all(|w| w[1] == w[0] + 1), "{flips:?}");
        // Even when a flip wait begins on the tick another just ended on.
        let (tick, _) = next_tick(FLIP);
        assert!(tick > flips[3]);

        // Console pacing's parts (in the same test: the clock and the frames
        // are global). A frame past its deadline and not flipped holds the
        // origin; once its present is sent and the card has run it (no
        // host here: at once), it is taken off and the origin goes.
        assert_eq!(set_interval(null, null, 5_000, 1, 0), S_OK);
        pace().begun.clear();
        let (now, _) = next_tick(ORIGIN);
        pace().begun.push_back(Begun {
            token: 1_000,
            tick: now.saturating_sub(4),
            signalled: true,
            present: None,
            fence: None,
        });
        // Within its deadline: not held.
        pace().begun.push_back(Begun {
            token: 1_001,
            tick: now + 400,
            signalled: true,
            present: None,
            fence: None,
        });
        let before = Instant::now();
        assert!(!gate(None, before + Duration::from_millis(30)));
        assert!(before.elapsed() >= Duration::from_millis(30));
        // Frames before the one asked about count, not it or later ones.
        assert!(gate(Some(1_000), Instant::now()));
        presenting(1_000, 77);
        sent(77, 1);
        assert!(gate(None, Instant::now()));
        let mut p = pace();
        assert_eq!(p.begun.len(), 1);
        assert_eq!(p.begun[0].token, 1_001);
        // The flip it made ends one flip wait, not two.
        assert!(p.flips > p.flips_seen);
        drop(p);
        assert_eq!(flip_wait(Duration::from_millis(1)), S_OK);
        assert_eq!(flip_wait(Duration::from_millis(1)), TIMEOUT);
        // A front frame never presented is let go once the title is far
        // beyond it.
        for t in 0..AHEAD_MOST as u64 {
            pace().begun.push_back(Begun {
                token: 1_002 + t,
                tick: now + 400,
                signalled: true,
                present: None,
                fence: None,
            });
        }
        observe(&mut pace());
        assert!(pace().begun.len() <= AHEAD_MOST);
        pace().begun.clear();
    }
}
