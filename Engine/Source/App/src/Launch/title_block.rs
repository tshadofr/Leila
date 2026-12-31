use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use leila_loader::DetourError;

use crate::title_guards::{Code, as_known};

pub(crate) const ASK: Code = (0x247_8E22, &[0xE8, 0xD9, 0x70, 0x7E, 0x03, 0x84, 0xC0]);
const ASK_FOR: usize = 0x5C5_FF00;
const LENGTHS: [usize; 2] = [0xA94_3918, 0xA94_3920];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Frames,
    Records,
}

static BASE: AtomicUsize = AtomicUsize::new(0);
static WANTED: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static GREW: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

pub(crate) fn want(part: Part, bytes: u64) {
    WANTED[part as usize].store(bytes, Ordering::Release);
}

pub(crate) fn grew(part: Part) -> u64 {
    GREW[part as usize].load(Ordering::Acquire)
}

fn ask_longer(lengths: [&AtomicU64; 2], wanted: [u64; 2], ask: impl Fn() -> u8) -> (u8, [u64; 2]) {
    let own = lengths.map(|length| length.load(Ordering::Relaxed));
    let frames = if own[0] == 0 { 0 } else { wanted[0] };
    let mut tries = vec![[frames, wanted[1]], [0, wanted[1]], [0, 0]];
    tries.dedup();
    let mut answer = 0;
    for more in tries {
        for i in 0..2 {
            lengths[i].store(own[i] + more[i], Ordering::Relaxed);
        }
        answer = ask();
        if answer != 0 {
            return (answer, more);
        }
    }
    (answer, [0, 0])
}

extern "system" fn ask() -> u8 {
    let base = BASE.load(Ordering::Acquire);
    let mut wanted = [0, 1].map(|i: usize| WANTED[i].load(Ordering::Acquire));
    wanted[Part::Frames as usize] = crate::frame_room::fits(wanted[Part::Frames as usize]);
    let (answer, grew) = unsafe {
        let title = std::mem::transmute::<usize, extern "system" fn() -> u8>(base + ASK_FOR);
        ask_longer(LENGTHS.map(|at| AtomicU64::from_ptr((base + at) as *mut u64)), wanted, || title())
    };
    for (i, what) in ["frame heap", "record pool"].into_iter().enumerate() {
        GREW[i].store(grew[i], Ordering::Release);
        if grew[i] < wanted[i] {
            tracing::warn!("{what}: no longer memory to be had; the title's size stays");
        } else if grew[i] > 0 {
            tracing::info!("{what}: its part of the title's block is {} KiB longer", grew[i] >> 10);
        }
    }
    answer
}

pub(crate) unsafe fn known(base: usize) -> bool {
    BASE.load(Ordering::Acquire) == base || unsafe { as_known("title block", base, &[ASK]) }
}

pub(crate) unsafe fn hook(base: usize) -> Result<(), DetourError> {
    if BASE.load(Ordering::Acquire) == base {
        return Ok(());
    }
    let call = ASK.1[..5].try_into().expect("a call");
    unsafe { leila_loader::call_site(base + ASK.0, call, ask as *const () as usize) }?;
    BASE.store(base, Ordering::Release);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    const OWN: [u64; 2] = [47 << 20, 0x123_0000];
    const MORE: [u64; 2] = [23 << 20, 4 << 20];

    fn asked(own: [u64; 2], wanted: [u64; 2], fits: impl Fn([u64; 2]) -> bool) -> (u8, [u64; 2], [u64; 2], Vec<[u64; 2]>) {
        let lengths = own.map(AtomicU64::new);
        let now = || [0, 1].map(|i: usize| lengths[i].load(Ordering::Relaxed));
        let seen = RefCell::new(Vec::new());
        let (answer, grew) = ask_longer([&lengths[0], &lengths[1]], wanted, || {
            seen.borrow_mut().push(now());
            u8::from(fits(now()))
        });
        (answer, grew, now(), seen.into_inner())
    }

    #[test]
    fn both_parts_grow_in_one_call() {
        let both = [OWN[0] + MORE[0], OWN[1] + MORE[1]];
        assert_eq!(asked(OWN, MORE, |_| true), (1, MORE, both, vec![both]));
    }

    #[test]
    fn one_part_grows_where_only_that_is_asked_for() {
        for wanted in [[MORE[0], 0], [0, MORE[1]]] {
            let now = [OWN[0] + wanted[0], OWN[1] + wanted[1]];
            assert_eq!(asked(OWN, wanted, |_| true), (1, wanted, now, vec![now]));
            assert_eq!(asked(OWN, wanted, |now| now == OWN), (1, [0, 0], OWN, vec![now, OWN]));
        }
        assert_eq!(asked(OWN, [0, 0], |_| true), (1, [0, 0], OWN, vec![OWN]));
    }

    #[test]
    fn the_records_stay_longer_where_the_frames_find_no_memory() {
        let records = [OWN[0], OWN[1] + MORE[1]];
        let (answer, grew, now, seen) = asked(OWN, MORE, |now| now[0] == OWN[0]);
        assert_eq!((answer, grew, now), (1, [0, MORE[1]], records));
        assert_eq!(seen, [[OWN[0] + MORE[0], OWN[1] + MORE[1]], records]);
    }

    #[test]
    fn the_titles_own_lengths_are_back_where_nothing_longer_is_had() {
        assert_eq!(asked(OWN, MORE, |now| now == OWN).1, [0, 0]);
        let (answer, grew, now, seen) = asked(OWN, MORE, |_| false);
        assert_eq!((answer, grew, now, seen.len()), (0, [0, 0], OWN, 3));
        assert_eq!(seen[2], OWN);
    }

    #[test]
    fn a_frame_part_not_set_up_is_left_alone() {
        assert_eq!(asked([0, OWN[1]], MORE, |_| true).2, [0, OWN[1] + MORE[1]]);
    }

    #[test]
    fn the_call_names_the_titles_function() {
        let to = i32::from_le_bytes(ASK.1[1..5].try_into().unwrap()) as isize;
        assert_eq!((ASK.0 + 5).checked_add_signed(to), Some(ASK_FOR));
        assert_eq!((Part::Frames as usize, Part::Records as usize), (0, 1));
    }
}
