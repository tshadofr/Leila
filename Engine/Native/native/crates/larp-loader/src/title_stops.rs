//! Two stops the title makes for itself (build 1.0.2.1) where it could go on. Both are an `int3`, which ends the
//! game when no debugger is there. Nothing of its code is changed: the vectored handler helps the thread past them.
//!
//! - A frame pool that is asked at the start before the set-up on another thread has written it ([`POOL_BREAK`]). The
//!   function reads the pool's word once; with 0 there it finds no room and stops. Here the thread waits until the
//!   word is written, and goes on behind the read with the word as it is now. A pool that is set up and full is
//!   left to the title.
//! - The watchdog of slow frames ([`STALL_BREAK`]): after three slow frames in a row that no job explains it stops for
//!   a debugger and then returns as if nothing had happened. A card short of memory is slow that way. It is stepped
//!   over, as a debugger would.
//!
//! `LARP_TITLE_STOPS=0` leaves both.
// From VCRR by sh4rron (8a6849f, `vcrr-loader/src/title_stops.rs`), GPL-3.0-or-later.

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{EXCEPTION_BREAKPOINT, GetLastError, SetLastError};
use windows_sys::Win32::System::Diagnostics::Debug::{CONTEXT, EXCEPTION_RECORD};

use crate::crash::diagnostic_bytes;

const TITLE_HASH: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
/// `int3` and the short jump to the watchdog's normal return.
const STALL_BREAK: (usize, [u8; 2]) = (0x227_9daa, [0xcc, 0xeb]);
/// The frame pools' "no room".
const POOL_BREAK: (usize, [u8; 5]) = (0x3_1f50, [0xcc, 0x48, 0x89, 0xe9, 0xe8]);
/// `lea rax, [the pools' words] ; mov r14, [rax + r12 * 8]`: the read, and where the function goes on behind it and a
/// test that was passed on the way to the break.
const POOL_READ: (usize, [u8; 11]) = (0x3_1ee0, [0x48, 0x8d, 0x05, 0x59, 0xc4, 0x77, 0x07, 0x4e, 0x8b, 0x34, 0xe0]);
const POOL_GOES_ON: usize = 0x3_1ef4;
const POOL_WORDS: usize = 0x77a_e340;
const POOLS: u64 = 6;
/// How long the set-up is waited for.
const POOL_WAIT: Duration = Duration::from_secs(10);
/// The lines written for one run.
const LINES: u32 = 8;

static TITLE_BASE: AtomicUsize = AtomicUsize::new(0);

/// Turns both on for a mapped image of the build they are for. Call before the title runs.
pub fn enable_title_stops(hash: &str, base: usize) -> bool {
    let on = hash == TITLE_HASH
        && base != 0
        && base.checked_add(STALL_BREAK.0).and_then(diagnostic_bytes) == Some(STALL_BREAK.1)
        && base.checked_add(POOL_BREAK.0).and_then(diagnostic_bytes) == Some(POOL_BREAK.1)
        && base.checked_add(POOL_READ.0).and_then(diagnostic_bytes) == Some(POOL_READ.1);
    TITLE_BASE.store(if on { base } else { 0 }, Relaxed);
    on
}

pub(crate) fn recover(fault: &EXCEPTION_RECORD, ctx: &mut CONTEXT) -> bool {
    let base = TITLE_BASE.load(Relaxed);
    if base == 0 || fault.ExceptionCode != EXCEPTION_BREAKPOINT {
        return false;
    }
    let at = (fault.ExceptionAddress as usize).wrapping_sub(base);
    if at != STALL_BREAK.0 && at != POOL_BREAK.0 {
        return false;
    }
    // The title goes on as if nothing had happened: its last error too.
    // SAFETY: this thread's last error only.
    let last = unsafe { GetLastError() };
    let began = Instant::now();
    let word = |pool: usize| diagnostic_bytes(base + POOL_WORDS + pool * 8).map(u64::from_le_bytes);
    let on = goes_on(at, ctx, word, POOL_WAIT);
    if let Some(to) = on {
        ctx.Rip = (base + to) as u64;
        static SAID: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
        let pool = at == POOL_BREAK.0;
        if SAID[usize::from(pool)].fetch_add(1, Relaxed) < LINES {
            if pool {
                tracing::warn!("frame pool {} was asked before it was set up: waited {} ms, and the title goes on (LARP_TITLE_STOPS)", ctx.R12, began.elapsed().as_millis());
            } else {
                tracing::warn!("the title's stop for slow frames was stepped over (LARP_TITLE_STOPS)");
            }
        }
    }
    // SAFETY: as above.
    unsafe { SetLastError(last) };
    on.is_some()
}

/// Where the thread goes on that stopped at `at`, with its registers set for that; `None`: the stop stands.
fn goes_on(at: usize, ctx: &mut CONTEXT, word: impl Fn(usize) -> Option<u64>, most: Duration) -> Option<usize> {
    if at == STALL_BREAK.0 {
        return Some(at + 1);
    }
    // (A word that was read as written is a pool without room: the title's own matter.)
    if at != POOL_BREAK.0 || ctx.R14 != 0 || ctx.R12 >= POOLS {
        return None;
    }
    let began = Instant::now();
    loop {
        match word(ctx.R12 as usize)? {
            0 if began.elapsed() < most => std::thread::sleep(Duration::from_millis(1)),
            0 => return None,
            now => {
                ctx.R14 = now;
                return Some(POOL_GOES_ON);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn asked(pool: u64, read: u64) -> CONTEXT {
        // SAFETY: plain numbers.
        let mut ctx: CONTEXT = unsafe { std::mem::zeroed() };
        (ctx.R12, ctx.R14) = (pool, read);
        ctx
    }

    #[test]
    fn the_checked_code_leads_to_these_places() {
        let words = i32::from_le_bytes(POOL_READ.1[3..7].try_into().unwrap()) as usize;
        assert_eq!(POOL_READ.0 + 7 + words, POOL_WORDS);
        // Behind the read: the test of the flag and its jump, 9 bytes.
        assert_eq!(POOL_READ.0 + POOL_READ.1.len() + 9, POOL_GOES_ON);
    }

    #[test]
    fn a_pool_is_waited_for_only_while_it_was_never_set_up() {
        let long = Duration::from_secs(20);
        let asks = Cell::new(0);
        let later = |pool: usize| {
            assert_eq!(pool, 4);
            asks.set(asks.get() + 1);
            Some(if asks.get() < 3 { 0 } else { 0x40 })
        };
        let mut ctx = asked(4, 0);
        assert_eq!(goes_on(POOL_BREAK.0, &mut ctx, later, long), Some(POOL_GOES_ON));
        assert_eq!((ctx.R14, asks.get()), (0x40, 3));
        // Never written, or not to be read: the stop stands.
        assert_eq!(goes_on(POOL_BREAK.0, &mut asked(4, 0), |_| Some(0), Duration::from_millis(3)), None);
        assert_eq!(goes_on(POOL_BREAK.0, &mut asked(4, 0), |_| None, long), None);
        // Full, or no pool at all.
        let unasked = |_: usize| -> Option<u64> { panic!("not asked") };
        assert_eq!(goes_on(POOL_BREAK.0, &mut asked(4, 0x40), unasked, long), None);
        assert_eq!(goes_on(POOL_BREAK.0, &mut asked(6, 0), unasked, long), None);
    }

    #[test]
    fn the_stop_for_slow_frames_is_stepped_over_and_no_other() {
        let unasked = |_: usize| -> Option<u64> { panic!("not asked") };
        assert_eq!(goes_on(STALL_BREAK.0, &mut asked(0, 0), unasked, POOL_WAIT), Some(STALL_BREAK.0 + 1));
        assert_eq!(goes_on(STALL_BREAK.0 + 1, &mut asked(0, 0), unasked, POOL_WAIT), None);
        assert!(!enable_title_stops("another build", 0x1000) && !enable_title_stops(TITLE_HASH, 0));
    }
}
