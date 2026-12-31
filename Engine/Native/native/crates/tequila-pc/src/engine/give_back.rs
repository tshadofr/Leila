//! The list of what the engine's pools get back, which has room for 40,000 in a frame.
//!
//! What is given back to one of the engine's 24 pools is written into a list, one for every other frame, and nobody looks whether that is full: one
//! more than 40,000 in a frame and the engine writes over what lies behind it.
//!
//! What finds no room waits here, and goes into the next list that has some.
//!
//! (From VODKA Continued #708 by sanjxz54, after e09_buttercream `452ecd61` by edwardteach247 and `crowd.rs` of 128-claudetheftauto-hustler by
//! Mercinarie88; GPL-3.0-or-later.)
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::*};

/// The function that writes them down: `(pool: u8, place: u32)`, and its first two instructions.
const AT: usize = 0xB_44B0;
const ENTRY: [u8; 12] = [0xB8, 0x01, 0x00, 0x00, 0x00, 0x4C, 0x8D, 0x0D, 0x74, 0xF8, 0xE6, 0x08];

/// The two lists, which of them has its turn, and how many are in that one.
const LISTS: usize = 0x8F2_3D30;
const TURN: usize = 0x8FC_0170;
const LISTED: usize = 0x8FC_0174;

const MOST: u32 = 40_000;
/// Bytes before a list's first entry, and from one list to the other.
const FIRST: usize = 8;
const STEP: usize = 0x2_7108;
/// How many of those that wait go along with one that is given back.
const ALONG: usize = 64;

struct Late {
    waiting: AtomicUsize,
    entries: Mutex<Vec<u32>>,
}

/// Writes one down. `false`: the list is full.
///
/// # Safety
/// `at`: the lists, the number of the one that has its turn, and how many are in it.
unsafe fn listed([lists, turn, listed]: [usize; 3], entry: u32) -> bool {
    // SAFETY: by contract; a place below `MOST` is the caller's alone.
    unsafe {
        let Ok(place) = AtomicU32::from_ptr(listed as *mut u32).fetch_update(AcqRel, Relaxed, |n| (n < MOST).then_some(n + 1)) else { return false };
        let list = lists + (AtomicU32::from_ptr(turn as *mut u32).load(Acquire) & 1) as usize * STEP;
        AtomicU32::from_ptr((list + FIRST + 4 * place as usize) as *mut u32).store(entry, Release);
    }
    true
}

impl Late {
    const fn new() -> Late {
        Late { waiting: AtomicUsize::new(0), entries: Mutex::new(Vec::new()) }
    }

    /// # Safety
    /// As [`listed`].
    unsafe fn give_back(&self, at: [usize; 3], pool: u8, place: u32) {
        let entry = u32::from(pool) | place << 8;
        // SAFETY: by contract.
        if !unsafe { listed(at, entry) } {
            let mut late = self.entries.lock().unwrap_or_else(|e| e.into_inner());
            late.push(entry);
            self.waiting.store(late.len(), Release);
            if late.len().is_power_of_two() {
                tracing::warn!("the engine: its pools get back more than {MOST} in a frame: {} wait for the next one", late.len());
            }
            return;
        }
        if self.waiting.load(Acquire) == 0 {
            return;
        }
        let Ok(mut late) = self.entries.try_lock() else { return };
        for _ in 0..ALONG {
            let Some(&entry) = late.last() else { break };
            // SAFETY: by contract.
            if !unsafe { listed(at, entry) } {
                break;
            }
            late.pop();
        }
        self.waiting.store(late.len(), Release);
    }
}

static LATE: Late = Late::new();
static BASE: AtomicUsize = AtomicUsize::new(0);

unsafe extern "system" fn gives_back(pool: u8, place: u32) {
    let base = BASE.load(Relaxed);
    // SAFETY: the engine's own variables.
    unsafe { LATE.give_back([base + LISTS, base + TURN, base + LISTED], pool, place) };
}

/// # Safety
/// The program of this build is mapped at `base` and nothing of it runs yet.
pub(super) unsafe fn install(base: usize) -> Result<(), String> {
    BASE.store(base, Relaxed);
    // SAFETY: by contract; the bytes are compared.
    unsafe { larp_loader::replace(base + AT, &ENTRY, gives_back as *const () as usize) }.map_err(|e| format!("the engine: what its pools get back at +{AT:#x}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_finds_no_room_goes_into_the_next_list() {
        const NOBODYS: u32 = 0xDEAD_BEEF;
        // (The function's own `lea r9` names them eight bytes before the first entry.)
        assert_eq!(AT + ENTRY.len() + i32::from_le_bytes(ENTRY[8..].try_into().unwrap()) as usize, LISTS);
        let mut lists = vec![NOBODYS; 2 * STEP / 4 + 16];
        let mut says = [0u32; 2];
        let at = [lists.as_mut_ptr() as usize, says.as_mut_ptr() as usize, says.as_mut_ptr() as usize + 4];
        let late = Late::new();
        let gives = |n: std::ops::Range<u32>| n.for_each(|i| unsafe { late.give_back(at, (i % 24) as u8, i) });
        // SAFETY: the test's own memory, on one thread.
        let read = |list: usize, i: usize| unsafe { ((at[0] + list * STEP + FIRST) as *const u32).add(i).read() };
        gives(0..MOST + 100);
        assert_eq!((late.waiting.load(Relaxed), unsafe { (at[2] as *const u32).read() }), (100, MOST));
        assert_eq!((read(0, 0), read(0, 39_999)), (0, 39_999 % 24 | 39_999 << 8));
        // (Behind the first list lies the second one's beginning.)
        assert_eq!((read(0, 40_000), read(1, 0)), (NOBODYS, NOBODYS));
        // The engine's turn: the other list, with nothing in it.
        unsafe {
            (at[1] as *mut u32).write(1);
            (at[2] as *mut u32).write(0);
        }
        gives(50_000..50_003);
        assert_eq!((late.waiting.load(Relaxed), unsafe { (at[2] as *const u32).read() }), (0, 103));
        let mut there: Vec<u32> = (0..103).map(|i| read(1, i) >> 8).collect();
        there.sort_unstable();
        assert!(there.into_iter().eq((MOST..MOST + 100).chain(50_000..50_003)));
        assert_eq!(read(1, 103), NOBODYS);
    }
}
