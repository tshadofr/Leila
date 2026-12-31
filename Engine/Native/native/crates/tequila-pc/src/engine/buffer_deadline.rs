//! How long a buffer for a save or a photo may take to arrive, in time and not in frames.
//!
//! The engine asks for such a buffer (`+0x1420E90`) with a number of frames, and gives the request up (`+0x25967D0`) once its counter of frames is past
//! it: 100 frames are 3.3 s at the console's 30 frames a second, and 0.8 s at 120. Both are written anew with a clock of milliseconds, in which one
//! frame counts for 40 ms at most: a long hitch does not use the time up.
//!
//! From Mandy (e82516455, 8e5c53967d) by OreoFR, by way of VODKA Continued #705 by sanjxz54 (GPL-3.0-or-later).
//! On by default; `LARP_BUFFER_DEADLINE=0` leaves the engine's own.

use std::sync::atomic::{AtomicUsize, Ordering::*};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

const REQUEST: (usize, &[u8]) = (0x142_0E90, &[0x41, 0x57, 0x41, 0x56, 0x56]);
const EXPIRED: (usize, &[u8]) = (0x259_67D0, &[0x56, 0x48, 0x83, 0xEC, 0x20]);
const LET_GO: usize = 0x6B_9940;
const MAKE: usize = 0x23D_5CD0;
const OBJECT: usize = 0x51D_0A60;
const HOLD: usize = 0x4FE_FC40;
const ARRIVED: usize = 0x553_47E0;
const MODULE: usize = 0x764_A92C;
const FRAMES: usize = 0xABB_EF44;

const FRAME_AT_MOST_US: u64 = 40_000;
const CONSOLE_FRAMES: u64 = 30;

static BASE: AtomicUsize = AtomicUsize::new(0);

struct Clock {
    real_us: u64,
    frame: u32,
    total_us: u64,
}

impl Clock {
    fn to(&mut self, real_us: u64, frame: u32) -> u32 {
        let frames = u64::from(frame.wrapping_sub(self.frame));
        if frames != 0 {
            self.total_us += real_us.saturating_sub(self.real_us).min(frames * FRAME_AT_MOST_US);
            (self.real_us, self.frame) = (real_us, frame);
        }
        (self.total_us / 1000) as u32
    }
}

fn now(base: usize) -> u32 {
    static CLOCK: Mutex<Clock> = Mutex::new(Clock { real_us: 0, frame: 0, total_us: 0 });
    static BEGUN: OnceLock<Instant> = OnceLock::new();
    let real = BEGUN.get_or_init(Instant::now).elapsed().as_micros() as u64;
    // SAFETY: the engine's counter of frames.
    let frame = unsafe { ((base + FRAMES) as *const u32).read_volatile() };
    CLOCK.lock().unwrap_or_else(|e| e.into_inner()).to(real, frame)
}

/// When a request of so many frames is late. (Nought: never, as in the engine's.)
fn deadline(now: u32, frames: u32) -> u32 {
    if frames == 0 {
        return 0;
    }
    let most = (u64::from(frames) * 1000 / CONSOLE_FRAMES).min(i32::MAX as u64) as u32;
    now.wrapping_add(most).max(1)
}

fn late(now: u32, deadline: u32) -> bool {
    now.wrapping_sub(deadline) as i32 > 0
}

unsafe extern "system" fn request(handle: *mut u32, bytes: u64, kind: u32, category: u32, frames: u32) {
    let base = BASE.load(Acquire);
    // SAFETY: the engine's own four calls with what it gives them; the handle is its two words.
    unsafe {
        std::mem::transmute::<usize, extern "system" fn(*mut u32)>(base + LET_GO)(handle);
        let (mut buffer, mut object) = (0, 0);
        std::mem::transmute::<usize, extern "system" fn(*mut u32, u64, u32)>(base + MAKE)(&mut buffer, bytes, kind);
        let module = ((base + MODULE) as *const u32).read_volatile();
        std::mem::transmute::<usize, extern "system" fn(*mut u32, u32, u32)>(base + OBJECT)(&mut object, buffer, module);
        std::mem::transmute::<usize, extern "system" fn(*mut u32, u32, u32)>(base + HOLD)(handle, object, category);
        handle.add(1).write(deadline(now(base), frames));
    }
}

unsafe extern "system" fn expired(handle: *mut u32) -> u8 {
    let base = BASE.load(Acquire);
    // SAFETY: as above.
    unsafe {
        let deadline = handle.add(1).read();
        if deadline == 0
            || std::mem::transmute::<usize, extern "system" fn(*mut u32) -> u8>(base + ARRIVED)(handle) != 0
            || !late(now(base), deadline)
        {
            return 0;
        }
        std::mem::transmute::<usize, extern "system" fn(*mut u32)>(base + LET_GO)(handle);
    }
    tracing::warn!("the engine: a buffer for a save or a photo did not arrive in time; its request was given up");
    1
}

/// # Safety
/// See [`super::install`].
pub(super) unsafe fn install(base: usize) {
    if !super::vehfree::on(std::env::var("LARP_BUFFER_DEADLINE").ok().as_deref(), true) {
        tracing::info!("the engine: buffers for saves and photos are late by its frames (LARP_BUFFER_DEADLINE=0)");
        return;
    }
    // Each reads what the other writes, so it is both or none: the bytes are compared before either is changed.
    // SAFETY: by contract.
    let same = |(at, bytes): (usize, &[u8])| unsafe { std::slice::from_raw_parts((base + at) as *const u8, bytes.len()) } == bytes;
    if !same(REQUEST) || !same(EXPIRED) {
        tracing::warn!("the engine: the requests of buffers for saves and photos are other code; left as they are");
        return;
    }
    BASE.store(base, Release);
    for ((at, bytes), ours) in [(REQUEST, request as *const () as usize), (EXPIRED, expired as *const () as usize)] {
        // SAFETY: by contract.
        if let Err(e) = unsafe { larp_loader::replace(base + at, bytes, ours) } {
            tracing::error!("the engine: a buffer's deadline at +{at:#x}: {e}");
            return;
        }
    }
    tracing::info!("the engine: buffers for saves and photos have their time in milliseconds (LARP_BUFFER_DEADLINE)");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_counts_for_its_time_and_a_hitch_for_one_frame() {
        let mut clock = Clock { real_us: 0, frame: 0, total_us: 0 };
        assert_eq!(clock.to(8_000, 1), 8);
        assert_eq!(clock.to(5_000_000, 1), 8, "no frame, no time");
        assert_eq!(clock.to(5_008_000, 2), 48, "a hitch");
        assert_eq!(clock.to(6_008_000, 122), 1048, "a second at 120");
        let mut wraps = Clock { real_us: 0, frame: u32::MAX, total_us: 0 };
        assert_eq!(wraps.to(16_000, 0), 16);
    }

    #[test]
    fn a_hundred_frames_are_what_they_are_on_the_console() {
        assert_eq!(deadline(1000, 0), 0);
        assert_eq!(deadline(1000, 100), 4333);
        assert_eq!(deadline(u32::MAX, 0), 0);
        assert!(deadline(0u32.wrapping_sub(3333), 100) != 0);
        assert!(!late(4333, 4333) && late(4334, 4333) && late(5, u32::MAX - 5) && !late(u32::MAX - 5, 5));
    }
}
