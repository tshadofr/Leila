use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::*};

use leila_loader::DetourError;

use crate::title_guards::{Code, as_known};

pub(crate) const GIVE_BACK: Code = (0xB_44B0, &[0xB8, 1, 0, 0, 0, 0x4C, 0x8D, 0x0D, 0x74, 0xF8, 0xE6, 0x08]);
pub(crate) const GIVE_BACK_REST: Code = (
    0xB_44BC,
    &[
        0x0F, 0xB6, 0xC9, 0xC1, 0xE2, 0x08, 0xF0, 0x0F, 0xC1, 0x05, 0xAA, 0xBC, 0xF0, 0x08, 0x09, 0xCA, 0x44, 0x8B, 0x05, 0x9D, 0xBC,
        0xF0, 0x08, 0x4D, 0x69, 0xC0, 0x08, 0x71, 0x02, 0x00, 0x4D, 0x01, 0xC1, 0x41, 0x89, 0x54, 0x81, 0x08, 0xC3,
    ],
);

const LISTS: usize = 0x8F2_3D30;
const TURN: usize = 0x8FC_0170;
const LISTED: usize = 0x8FC_0174;

const MOST: u32 = 40_000;
const FIRST: usize = 8;
const STEP: usize = 0x2_7108;
const ALONG: usize = 64;

struct Late {
    waiting: AtomicUsize,
    entries: Mutex<Vec<u32>>,
}

unsafe fn listed([lists, turn, listed]: [usize; 3], entry: u32) -> bool {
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

    unsafe fn give_back(&self, at: [usize; 3], pool: u8, place: u32) {
        let entry = u32::from(pool) | place << 8;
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
    unsafe { LATE.give_back([base + LISTS, base + TURN, base + LISTED], pool, place) };
}

pub(crate) unsafe fn known(base: usize) -> bool {
    BASE.load(Relaxed) == base || unsafe { as_known("given back", base, &[GIVE_BACK, GIVE_BACK_REST]) }
}

pub(crate) unsafe fn hook(base: usize) -> Result<(), DetourError> {
    if BASE.load(Relaxed) == base {
        return Ok(());
    }
    unsafe { leila_loader::replace(base + GIVE_BACK.0, GIVE_BACK.1, gives_back as *const () as usize) }?;
    BASE.store(base, Relaxed);
    Ok(())
}

pub(super) unsafe fn install(base: usize) -> Result<(), String> {
    let at = GIVE_BACK.0;
    if !unsafe { known(base) } {
        return Err(format!("the engine: what its pools get back at +{at:#x}: other code"));
    }
    unsafe { hook(base) }.map_err(|e| format!("the engine: what its pools get back at +{at:#x}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_finds_no_room_goes_into_the_next_list() {
        const NOBODYS: u32 = 0xDEAD_BEEF;
        let far = |rva: usize, code: &[u8]| (rva + 4).wrapping_add_signed(i32::from_le_bytes(code[..4].try_into().unwrap()) as isize);
        assert_eq!(far(GIVE_BACK.0 + 8, &GIVE_BACK.1[8..]), LISTS);
        assert_eq!(far(GIVE_BACK_REST.0 + 10, &GIVE_BACK_REST.1[10..]), LISTED);
        assert_eq!(far(GIVE_BACK_REST.0 + 19, &GIVE_BACK_REST.1[19..]), TURN);
        let mut lists = vec![NOBODYS; 2 * STEP / 4 + 16];
        let mut says = [0u32; 2];
        let at = [lists.as_mut_ptr() as usize, says.as_mut_ptr() as usize, says.as_mut_ptr() as usize + 4];
        let late = Late::new();
        let gives = |n: std::ops::Range<u32>| n.for_each(|i| unsafe { late.give_back(at, (i % 24) as u8, i) });
        let read = |list: usize, i: usize| unsafe { ((at[0] + list * STEP + FIRST) as *const u32).add(i).read() };
        gives(0..MOST + 100);
        assert_eq!((late.waiting.load(Relaxed), unsafe { (at[2] as *const u32).read() }), (100, MOST));
        assert_eq!((read(0, 0), read(0, 39_999)), (0, 39_999 % 24 | 39_999 << 8));
        assert_eq!((read(0, 40_000), read(1, 0)), (NOBODYS, NOBODYS));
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

    #[test]
    fn a_list_ends_at_its_end_for_many_threads_and_loses_nothing() {
        assert!(STEP >= FIRST + 4 * MOST as usize);
        let mut lists = vec![0u32; 2 * STEP / 4 + 16];
        let mut says = [0u32; 2];
        let at = [lists.as_mut_ptr() as usize, says.as_mut_ptr() as usize, says.as_mut_ptr() as usize + 4];
        let late = Late::new();
        std::thread::scope(|s| {
            for t in 0..4u32 {
                let late = &late;
                s.spawn(move || (0..15_000).for_each(|i| unsafe { late.give_back(at, 9, t * 15_000 + i) }));
            }
        });
        let list = |list: usize, n: usize| unsafe { std::slice::from_raw_parts((at[0] + list * STEP + FIRST) as *const u32, n) };
        assert_eq!((unsafe { (at[2] as *const u32).read() }, late.waiting.load(Relaxed)), (MOST, 20_000));
        let mut all: Vec<u32> = list(0, MOST as usize).to_vec();
        all.extend(late.entries.lock().unwrap().iter());
        all.sort_unstable();
        assert!(all.into_iter().eq((0..60_000).map(|i| i << 8 | 9)));
    }
}
