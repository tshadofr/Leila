use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};

use crate::title_guards::{Code, all_or_none, as_known, said};

const PASS_BEGINS: Code = (0x335_5677, &[0xE8, 0x24, 0x01, 0xCC, 0xFE]);
const DRAWN_CLEARED: Code = (0x201_57DD, &[0x48, 0xC7, 0x05, 0xF4, 0x33, 0x17, 0x07, 0, 0, 0, 0]);
const SET_COUNTED: Code = (0x44_5AA0, &[0xFF, 0x05, 0x26, 0x31, 0xD4, 0x08]);
const FRAME_KEPT: Code = (0xCF_0355, &[0x89, 0x35, 0x7D, 0x88, 0x49, 0x08]);
const DRAWN_FIRST: Code = (0x4F8_0411, &[0x44, 0x8B, 0x35, 0xC4, 0x87, 0x20, 0x04]);
const DRAWN_SECOND: Code = (0x4F8_0520, &[0x44, 0x8B, 0x35, 0xB9, 0x86, 0x20, 0x04]);
const PLACES: [Code; 6] = [PASS_BEGINS, DRAWN_CLEARED, SET_COUNTED, FRAME_KEPT, DRAWN_FIRST, DRAWN_SECOND];

const BEGIN: usize = 0x201_57A0;
const SET: usize = 0x918_8BCC;
const FRAME: usize = 0x918_8BD8;
const DRAWN: [usize; 2] = [0x918_8BDC, 0x918_8BE0];
const EACH: u64 = 4096;

static BASE: AtomicUsize = AtomicUsize::new(0);
static PASSES: Passes = Passes::new();

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Sums {
    passes: u64,
    frames: u64,
    empty: u64,
    filled_later: u64,
}

struct Passes {
    begun: AtomicU64,
    frames: AtomicU64,
    empty: AtomicU64,
    filled_later: AtomicU64,
    set: AtomicU32,
    frame: AtomicU32,
}

impl Passes {
    const fn new() -> Self {
        Self {
            begun: AtomicU64::new(0),
            frames: AtomicU64::new(0),
            empty: AtomicU64::new(0),
            filled_later: AtomicU64::new(0),
            set: AtomicU32::new(0),
            frame: AtomicU32::new(u32::MAX),
        }
    }

    fn begins(&self, set: u32, drawn: bool, frame: u32) -> Option<Sums> {
        let before = self.begun.fetch_add(1, Ordering::Relaxed);
        let set_then = self.set.swap(set, Ordering::Relaxed);
        if before == 0 {
            return None;
        }
        let new_frame = self.frame.swap(frame, Ordering::Relaxed) != frame;
        let add = |to: &AtomicU64, yes: bool| to.fetch_add(u64::from(yes), Ordering::Relaxed) + u64::from(yes);
        let sums = Sums {
            passes: before,
            frames: add(&self.frames, new_frame),
            empty: add(&self.empty, set_then == 0 && !drawn),
            filled_later: add(&self.filled_later, set_then == 0 && drawn),
        };
        before.is_multiple_of(EACH).then_some(sums)
    }
}

extern "system" fn begins() {
    let base = BASE.load(Ordering::Relaxed);
    let word = |rva: usize| unsafe { ((base + rva) as *const u32).read_volatile() };
    if let Some(s) = PASSES.begins(word(SET), DRAWN.iter().any(|&at| word(at) != 0), word(FRAME)) {
        tracing::info!(
            passes = s.passes,
            frames = s.frames,
            empty = s.empty,
            filled_later = s.filled_later,
            "wide clear: passes that drew nothing"
        );
    }
    unsafe { std::mem::transmute::<usize, extern "system" fn()>(base + BEGIN)() }
}

unsafe fn count(base: usize) -> bool {
    if !unsafe { as_known("wide clear", base, &PLACES) } {
        return false;
    }
    BASE.store(base, Ordering::Relaxed);
    let done = unsafe {
        all_or_none(base, [PASS_BEGINS], |_, at| {
            leila_loader::call_site(at, PASS_BEGINS.1.try_into().expect("a call"), begins as *const () as usize)
        })
    };
    said("wide clear: counted, nothing left out", done)
}

pub(crate) fn install(hash: &str, base: usize) {
    if hash == crate::hooks::RETAIL_BUILD && leila_core::switch::on("LEILA_COUNT_WIDE_CLEAR") {
        unsafe { count(base) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::title_guards::copied;

    fn reaches((rva, code): Code, operand: usize, len: usize) -> usize {
        let to = i32::from_le_bytes(code[operand..operand + 4].try_into().unwrap());
        (rva + len).wrapping_add_signed(to as isize)
    }

    #[test]
    fn every_place_is_compared_first() {
        copied::refuses_any_other_byte(&PLACES, count);
    }

    #[test]
    fn the_places_name_what_they_should() {
        assert_eq!(reaches(PASS_BEGINS, 1, 5), BEGIN);
        assert_eq!(reaches(DRAWN_CLEARED, 3, 11), DRAWN[0]);
        assert_eq!(reaches(SET_COUNTED, 2, 6), SET);
        assert_eq!(reaches(FRAME_KEPT, 2, 6), FRAME);
        assert_eq!([reaches(DRAWN_FIRST, 3, 7), reaches(DRAWN_SECOND, 3, 7)], DRAWN);
    }

    #[test]
    fn a_pass_is_judged_when_the_next_one_begins() {
        let passes = Passes::new();
        let rounds = [(0, true, 9), (0, false, 1), (4, true, 2), (0, true, 2), (2, false, 3)];
        for (set, drawn, frame) in rounds {
            assert_eq!(passes.begins(set, drawn, frame), None);
        }
        let sum = |of: &AtomicU64| of.load(Ordering::Relaxed);
        assert_eq!([sum(&passes.begun), sum(&passes.frames), sum(&passes.empty), sum(&passes.filled_later)], [5, 3, 2, 1]);
    }

    #[test]
    fn it_speaks_once_in_many_passes() {
        let passes = Passes::new();
        let said: Vec<Sums> = (0..=2 * EACH).filter_map(|i| passes.begins(0, false, i as u32)).collect();
        assert_eq!(
            said.iter().map(|s| (s.passes, s.empty, s.frames)).collect::<Vec<_>>(),
            [(EACH, EACH, EACH), (2 * EACH, 2 * EACH, 2 * EACH)]
        );
    }
}
