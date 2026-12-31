use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use crate::title_guards::{Code, all_or_none, as_known, counted, said};

const RETURN_BYTES: usize = 5;

fn go(stub: &mut Vec<u8>, site: usize, to: usize) {
    let by = to as i64 - (site + RETURN_BYTES) as i64;
    stub.extend([0x48, 0x81, 0x04, 0x24]);
    stub.extend((by as i32).to_le_bytes());
}

fn tell(stub: &mut Vec<u8>, what: extern "system" fn()) {
    stub.extend([0x48, 0xB8]);
    stub.extend((what as *const () as u64).to_le_bytes());
    stub.extend([0xFF, 0xE0]);
}

const HIT_ASKED: Code = (0x2B8_3688, &[0xE8, 0xB3, 0x5F, 0x4C, 0x02]);
const HIT_ANSWER: Code = (0x2B8_368D, &[0x48, 0x89, 0xC3, 0xE9, 0x7F, 0xFB, 0xFF, 0xFF]);
const HIT_ON: Code = (0x2B8_3214, &[0x44, 0x89, 0xF1, 0xE8, 0x74, 0x35, 0x66, 0x02]);
const HIT_USED: Code = (0x2B8_3478, &[0x4C, 0x8B, 0xB3, 0x20, 0x05, 0, 0]);
const HIT_END: Code = (0x2B8_3635, &[0x48, 0x81, 0xC4, 0x50, 0x02, 0, 0, 0x5B, 0x5D, 0x5F, 0x5E, 0x41, 0x5C, 0x41, 0x5E, 0x41, 0x5F, 0xC3]);
const LATER_ASKED: Code = (0x3BB_3563, &[0xE8, 0xD8, 0x60, 0x49, 0x01]);
const LATER_ANSWER: Code = (0x3BB_3568, &[0xE9, 0x6E, 0xFC, 0xFF, 0xFF]);
const LATER_ON: Code = (0x3BB_31DB, &[0x8B, 0x4F, 0x18, 0x8B, 0x50, 0x14]);
const LATER_END: Code = (
    0x3BB_3504,
    &[
        0xC5, 0xF8, 0x28, 0xB4, 0x24, 0, 0x03, 0, 0, 0xC5, 0xF8, 0x28, 0xBC, 0x24, 0x10, 0x03, 0, 0, 0x48, 0x81, 0xC4, 0x28, 0x03, 0, 0,
        0x5B, 0x5D, 0x5F, 0x5E, 0x41, 0x5E, 0x41, 0x5F, 0xC3,
    ],
);
const HIT_PLACES: [Code; 9] = [HIT_ASKED, HIT_ANSWER, HIT_ON, HIT_USED, HIT_END, LATER_ASKED, LATER_ANSWER, LATER_ON, LATER_END];

static HITS_LEFT: AtomicU64 = AtomicU64::new(0);

extern "system" fn hit_left() {
    if let Some(n) = counted(&HITS_LEFT) {
        tracing::warn!(count = n, "an object on its way out has no record of hits; the hit is left out");
    }
}

fn answer_stub(moves: &[u8], site: usize, on: usize, end: usize) -> Vec<u8> {
    let mut stub = moves.to_vec();
    stub.extend([0x48, 0x85, 0xC0, 0x74, 9]);
    go(&mut stub, site, on);
    stub.push(0xC3);
    go(&mut stub, site, end);
    tell(&mut stub, hit_left);
    stub
}

unsafe fn hit_no_record(base: usize) -> bool {
    if !unsafe { as_known("hits without a record", base, &HIT_PLACES) } {
        return false;
    }
    let sites = [HIT_ANSWER, LATER_ANSWER];
    let stubs =
        [answer_stub(&HIT_ANSWER.1[..3], HIT_ANSWER.0, HIT_ON.0, HIT_END.0), answer_stub(&[], LATER_ANSWER.0, LATER_ON.0, LATER_END.0)];
    let done = unsafe { all_or_none(base, sites, |i, at| leila_loader::call_stub(at, sites[i].1, &stubs[i])) };
    said("hits without a record: left out", done)
}

const STATES: Code = (0x577_D3C0, &[0x41, 0x56, 0x56, 0x57, 0x55, 0x53]);
const STATES_EFFECT: Code = (0x577_D44D, &[0x48, 0x8B, 0x35, 0x94, 0x8B, 0xE9, 0x02]);
const STATES_FORMAT: Code = (0x577_D574, &[0xE8, 0x17, 0, 0, 0, 0x8A, 0x40, 0x13]);
const STATES_TARGET: Code = (0x577_D590, &[0x48, 0x8B, 0x05, 0x79, 0xA0, 0x41, 0x02, 0xC3]);
const TARGET: usize = 0x7B9_7610;
const EFFECT: usize = 0x861_5FE8;

static STATES_BASE: AtomicUsize = AtomicUsize::new(0);
static STATES_OWN: AtomicUsize = AtomicUsize::new(0);
static STATES_EARLY: AtomicU64 = AtomicU64::new(0);

extern "system" fn states() {
    let base = STATES_BASE.load(Ordering::Relaxed);
    if [TARGET, EFFECT].iter().any(|at| unsafe { ((base + at) as *const usize).read_volatile() } == 0) {
        if let Some(n) = counted(&STATES_EARLY) {
            tracing::warn!(count = n, "a pass was reset before it was set up; its start makes the states");
        }
        return;
    }
    unsafe { std::mem::transmute::<usize, extern "system" fn()>(STATES_OWN.load(Ordering::Acquire))() }
}

unsafe fn pass_not_ready(base: usize) -> bool {
    if !unsafe { as_known("a pass not set up", base, &[STATES, STATES_EFFECT, STATES_FORMAT, STATES_TARGET]) } {
        return false;
    }
    STATES_BASE.store(base, Ordering::Relaxed);
    let done = unsafe { leila_loader::detour(base + STATES.0, STATES.1, &[], states as *const () as usize, &STATES_OWN) };
    said("a pass not set up: left alone at a reset", done)
}

const BONE_NONE: Code = (0x131_A8CE, &[0x31, 0xC9, 0x89, 0x6C, 0x24, 0x74, 0x83, 0xFD, 0xFF, 0x74, 0x29]);
const BONE_ASKED: Code = (0x131_A8FA, &[0xE8, 0x91, 0x67, 0xA8, 0x03]);
const BONE_NAMED: Code = (0x131_A8FF, &[0x8B, 0x48, 0x1C, 0x89, 0x4C, 0x24, 0x78]);
const BONE: Code = (0x4DA_1090, &[0x41, 0xC7, 0, 0, 0, 0, 0, 0x45, 0x31, 0xC9, 0x4C, 0x8B, 0x59, 0x18, 0x41, 0x0F, 0xB7, 0x43, 0x6C]);
const PIECE_COUNT: Code = (0x7_46F0, &[0x4C, 0x63, 0x69, 0x14]);

const PIECES_AT: usize = 0x14;
const FIRST_AT: usize = 0x18;
const BONES_AT: usize = 0x6C;

static BONE_OWN: AtomicUsize = AtomicUsize::new(0);
static BONES_GONE: AtomicU64 = AtomicU64::new(0);
static NO_BONE: [u32; 20] = [0; 20];

unsafe fn has_bone(skeleton: *const u8, number: i32) -> bool {
    let Ok(mut left) = u32::try_from(number) else { return false };
    if skeleton.is_null() {
        return false;
    }
    unsafe {
        let pieces = skeleton.add(PIECES_AT).cast::<i32>().read();
        for i in 0..usize::try_from(pieces).unwrap_or(0) {
            let piece = skeleton.add(FIRST_AT + i * 8).cast::<*const u8>().read();
            if piece.is_null() {
                return false;
            }
            let bones = u32::from(piece.add(BONES_AT).cast::<u16>().read());
            if left < bones {
                return true;
            }
            left -= bones;
        }
    }
    false
}

extern "system" fn bone(skeleton: *const u8, number: i32, whole: *mut u32) -> *const u8 {
    if unsafe { has_bone(skeleton, number) } {
        let title: extern "system" fn(*const u8, i32, *mut u32) -> *const u8 =
            unsafe { std::mem::transmute(BONE_OWN.load(Ordering::Relaxed)) };
        return title(skeleton, number, whole);
    }
    if let Some(n) = counted(&BONES_GONE) {
        tracing::warn!(count = n, number, "a broken object no longer has a bone; answered as no bone");
    }
    unsafe { whole.write(0) };
    NO_BONE.as_ptr().cast()
}

unsafe fn broken_bone(base: usize) -> bool {
    if !unsafe { as_known("bones of a broken object", base, &[BONE_NONE, BONE_ASKED, BONE_NAMED, BONE, PIECE_COUNT]) } {
        return false;
    }
    BONE_OWN.store(base + BONE.0, Ordering::Relaxed);
    let done = unsafe {
        all_or_none(base, [BONE_ASKED], |_, at| {
            leila_loader::call_site(at, BONE_ASKED.1.try_into().expect("a call"), bone as *const () as usize)
        })
    };
    said("bones of a broken object: one that is gone is none", done)
}

const FIRST_LOCK: Code = (0x507_F859, &[0xF0, 0x44, 0x0F, 0xB1, 0x41, 0x4C]);
const FIRST_WALK: Code = (0x507_F889, &[0x44, 0x8B, 0x41, 0x24, 0x45, 0x85, 0xC0]);
const FIRST_WALK_ON: Code = (0x507_F890, &[0x74, 0x64]);
const FIRST_END: Code =
    (0x507_F8FF, &[0xC5, 0xF8, 0x57, 0xC0, 0xC5, 0xF8, 0x11, 0x02, 0xC7, 0x41, 0x4C, 0, 0, 0, 0, 0x58, 0xC5, 0xF8, 0x77, 0xC3]);
const SECOND_LOCK: Code = (0x540_25C9, &[0xF0, 0x44, 0x0F, 0xB1, 0x41, 0x7C]);
const SECOND_WALK: Code = (0x540_25F9, &[0x44, 0x8B, 0x41, 0x54, 0x45, 0x85, 0xC0]);
const SECOND_WALK_ON: Code = (0x540_2600, &[0x74, 0x68]);
const SECOND_END: Code =
    (0x540_2673, &[0xC5, 0xF8, 0x57, 0xC0, 0xC5, 0xF8, 0x11, 0x02, 0xC7, 0x41, 0x7C, 0, 0, 0, 0, 0x58, 0xC5, 0xF8, 0x77, 0xC3]);
const NAMES_CLEARED: [Code; 2] = [
    (0x87_D695, &[0xC5, 0xF8, 0x57, 0xC0, 0x48, 0x8B, 0x10, 0xC5, 0xF8, 0x11, 0]),
    (0x87_D679, &[0xC5, 0xF8, 0x57, 0xC0, 0x48, 0x8B, 0x10, 0xC5, 0xF8, 0x11, 0]),
];
const LEAVE_PLACES: [Code; 10] = [
    FIRST_LOCK,
    FIRST_WALK,
    FIRST_WALK_ON,
    FIRST_END,
    SECOND_LOCK,
    SECOND_WALK,
    SECOND_WALK_ON,
    SECOND_END,
    NAMES_CLEARED[0],
    NAMES_CLEARED[1],
];

static LEFT_LATE: AtomicU64 = AtomicU64::new(0);

extern "system" fn left_late() {
    if let Some(n) = counted(&LEFT_LATE) {
        tracing::warn!(count = n, "a listener left a list that was just taken down; nothing to take out");
    }
}

fn leave_stub(walk: Code, end: Code) -> Vec<u8> {
    let mut stub = vec![0x48, 0x39, 0x4A, 0x08, 0x75, walk.1.len() as u8 + 1];
    stub.extend(walk.1);
    stub.push(0xC3);
    stub.extend([0x51, 0x52, 0x48, 0x83, 0xEC, 0x28, 0x48, 0xB8]);
    stub.extend((left_late as *const () as u64).to_le_bytes());
    stub.extend([0xFF, 0xD0, 0x48, 0x83, 0xC4, 0x28, 0x5A, 0x59]);
    go(&mut stub, walk.0, end.0);
    stub.push(0xC3);
    stub
}

unsafe fn late_leave(base: usize) -> bool {
    if !unsafe { as_known("listeners that leave late", base, &LEAVE_PLACES) } {
        return false;
    }
    let sites = [FIRST_WALK, SECOND_WALK];
    let stubs = [leave_stub(FIRST_WALK, FIRST_END), leave_stub(SECOND_WALK, SECOND_END)];
    let done = unsafe { all_or_none(base, sites, |i, at| leila_loader::call_stub(at, sites[i].1, &stubs[i])) };
    said("listeners that leave late: walk nothing", done)
}

const QUEUE_NEXT: Code = (
    0x53F_EB34,
    &[
        0x89, 0xC0, 0x8A, 0x0D, 0xFC, 0xBD, 0x23, 0x02, 0x49, 0x8D, 0x04, 0xC7, 0x48, 0x39, 0xC3, 0x49, 0x0F, 0x44, 0xDF, 0x84, 0xC9, 0x74,
        0x3A,
    ],
);
const QUEUE_LESS: Code = (0x53F_EB66, &[0xFE, 0x0D, 0xCC, 0xBD, 0x23, 0x02]);
const QUEUE_MOVED: Code =
    (0x53F_EB6C, &[0x8B, 0x46, 0x04, 0x4D, 0x8D, 0x04, 0xC7, 0x49, 0x29, 0xD0, 0xE8, 0xF5, 0x19, 0xB4, 0, 0x8B, 0x46, 0x04, 0xFF, 0xC8]);
const QUEUE_ROUND: Code = (0x53F_EB80, &[0x89, 0x46, 0x04, 0xEB, 0xAF]);
const QUEUE_END: Code = (0x53F_EB85, &[0x48, 0x83, 0xC4, 0x30, 0x5B, 0x5D, 0x5F, 0x5E, 0x41, 0x5C, 0x41, 0x5E, 0x41, 0x5F, 0xC3]);
const QUEUE_LESS_ELSEWHERE: Code = (0x52_715D, &[0xF0, 0xFE, 0x0D, 0xD4, 0x37, 0x11, 0x07]);
const QUEUE_PLACES: [Code; 6] = [QUEUE_NEXT, QUEUE_LESS, QUEUE_MOVED, QUEUE_ROUND, QUEUE_END, QUEUE_LESS_ELSEWHERE];
const QUEUES: usize = 0x763_A938;

static QUEUES_ENDED: AtomicU64 = AtomicU64::new(0);

extern "system" fn queue_ended() {
    if let Some(n) = counted(&QUEUES_ENDED) {
        tracing::warn!(count = n, "a list of tests was empty while others were not; it ends here");
    }
}

fn from_return(site: usize) -> [u8; 4] {
    ((QUEUES - (site + RETURN_BYTES)) as i32).to_le_bytes()
}

fn less_stub() -> Vec<u8> {
    let mut stub = vec![0x48, 0x8B, 0x04, 0x24, 0xF0, 0xFE, 0x88];
    stub.extend(from_return(QUEUE_LESS.0));
    stub.push(0xC3);
    stub
}

fn round_stub() -> Vec<u8> {
    let mut stub = vec![0x89, 0x46, 0x04, 0x85, 0xC0, 0x74, 9];
    go(&mut stub, QUEUE_ROUND.0, QUEUE_NEXT.0);
    stub.push(0xC3);
    stub.extend([0x48, 0x8B, 0x04, 0x24, 0x80, 0xB8]);
    stub.extend(from_return(QUEUE_ROUND.0));
    stub.extend([0, 0x74, 12]);
    tell(&mut stub, queue_ended);
    stub.push(0xC3);
    stub
}

unsafe fn queue_end(base: usize) -> bool {
    if !unsafe { as_known("lists of tests", base, &QUEUE_PLACES) } {
        return false;
    }
    let sites = [QUEUE_LESS, QUEUE_ROUND];
    let stubs = [less_stub(), round_stub()];
    let done = unsafe { all_or_none(base, sites, |i, at| leila_loader::call_stub(at, sites[i].1, &stubs[i])) };
    said("lists of tests: an empty one ends", done)
}

const LAST_COLLECT: Code = (0x29D_FB69, &[0xE8, 0xB2, 0x70, 0x66, 0x01]);
const COLLECT_AGAIN: Code = (0x29D_FF17, &[0xE8, 0x04, 0x6D, 0x66, 0x01, 0x84, 0xC0, 0x75, 0xF7]);
const COLLECT: Code = (0x404_6C20, &[0x48, 0x83, 0xEC, 0x28, 0xB9, 0x01, 0, 0, 0, 0x31, 0xD2]);
const MOST_COLLECTS: u32 = 64;

static COLLECT_OWN: AtomicUsize = AtomicUsize::new(0);
static COLLECTED_AGAIN: AtomicU64 = AtomicU64::new(0);

fn until_none(mut collect: impl FnMut() -> bool) -> u32 {
    let mut ran = 1;
    while collect() && ran < MOST_COLLECTS {
        ran += 1;
    }
    ran
}

extern "system" fn last_collect() -> u8 {
    let title: extern "system" fn() -> u8 = unsafe { std::mem::transmute(COLLECT_OWN.load(Ordering::Relaxed)) };
    let ran = until_none(|| title() != 0);
    if ran > 1
        && let Some(n) = counted(&COLLECTED_AGAIN)
    {
        tracing::info!(count = n, ran, "objects of the scripts were left at the end of a session; collected again");
    }
    0
}

unsafe fn scripts_last(base: usize) -> bool {
    if !unsafe { as_known("last objects of the scripts", base, &[LAST_COLLECT, COLLECT_AGAIN, COLLECT]) } {
        return false;
    }
    COLLECT_OWN.store(base + COLLECT.0, Ordering::Relaxed);
    let done = unsafe {
        all_or_none(base, [LAST_COLLECT], |_, at| {
            leila_loader::call_site(at, LAST_COLLECT.1.try_into().expect("a call"), last_collect as *const () as usize)
        })
    };
    said("last objects of the scripts: collected until none is left", done)
}

pub(crate) fn install(hash: &str, base: usize) {
    if hash != crate::hooks::RETAIL_BUILD {
        return;
    }
    type Guard = (&'static str, unsafe fn(usize) -> bool);
    let guards: [Guard; 6] = [
        ("LEILA_HIT_NO_RECORD", hit_no_record),
        ("LEILA_PASS_NOT_READY", pass_not_ready),
        ("LEILA_BROKEN_BONE", broken_bone),
        ("LEILA_LATE_LEAVE", late_leave),
        ("LEILA_QUEUE_END", queue_end),
        ("LEILA_SCRIPTS_LAST", scripts_last),
    ];
    for (name, guard) in guards {
        if leila_core::switch::on(name) {
            unsafe { guard(base) };
        }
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

    unsafe fn put(base: usize, rva: usize, code: &[u8]) {
        unsafe { std::ptr::copy_nonoverlapping(code.as_ptr(), (base + rva) as *mut u8, code.len()) }
    }

    unsafe fn enter(base: usize, rva: usize, code: &[u8], to: usize) {
        let mut code = code.to_vec();
        code.push(0xE9);
        code.extend((to as i32 - (rva + code.len() + 4) as i32).to_le_bytes());
        unsafe { put(base, rva, &code) }
    }

    #[test]
    fn every_place_is_compared_first() {
        copied::refuses_any_other_byte(&HIT_PLACES, hit_no_record);
        copied::refuses_any_other_byte(&[STATES, STATES_EFFECT, STATES_FORMAT, STATES_TARGET], pass_not_ready);
        copied::refuses_any_other_byte(&[BONE_NONE, BONE_ASKED, BONE_NAMED, BONE, PIECE_COUNT], broken_bone);
        copied::refuses_any_other_byte(&LEAVE_PLACES, late_leave);
        copied::refuses_any_other_byte(&QUEUE_PLACES, queue_end);
        copied::refuses_any_other_byte(&[LAST_COLLECT, COLLECT_AGAIN, COLLECT], scripts_last);
    }

    #[test]
    fn the_places_name_what_they_should() {
        assert_eq!(reaches(HIT_ASKED, 1, 5), reaches(LATER_ASKED, 1, 5));
        assert_eq!(HIT_ASKED.0 + 5, HIT_ANSWER.0);
        assert_eq!(LATER_ASKED.0 + 5, LATER_ANSWER.0);
        assert_eq!(reaches(HIT_ANSWER, 4, 8), HIT_ON.0);
        assert_eq!(reaches(LATER_ANSWER, 1, 5), LATER_ON.0);
        assert_eq!(reaches(STATES_EFFECT, 3, 7), EFFECT);
        assert_eq!(reaches(STATES_TARGET, 3, 7), TARGET);
        assert_eq!(reaches(STATES_FORMAT, 1, 5), STATES_TARGET.0);
        assert_eq!(reaches(BONE_ASKED, 1, 5), BONE.0);
        assert_eq!(BONE_ASKED.0 + 5, BONE_NAMED.0);
        assert_eq!(FIRST_WALK.0 + 7, FIRST_WALK_ON.0);
        assert_eq!(SECOND_WALK.0 + 7, SECOND_WALK_ON.0);
        assert_eq!(reaches(QUEUE_LESS, 2, 6), QUEUES);
        assert_eq!(reaches(QUEUE_NEXT, 4, 8), QUEUES);
        assert_eq!(reaches(QUEUE_LESS_ELSEWHERE, 3, 7), QUEUES);
        assert_eq!(QUEUE_LESS.0 + 6, QUEUE_MOVED.0);
        assert_eq!(QUEUE_MOVED.0 + QUEUE_MOVED.1.len(), QUEUE_ROUND.0);
        assert_eq!(QUEUE_ROUND.0 + 5, QUEUE_END.0);
        assert_eq!(reaches(LAST_COLLECT, 1, 5), COLLECT.0);
        assert_eq!(reaches(COLLECT_AGAIN, 1, 5), COLLECT.0);
    }

    #[test]
    fn the_stubs_fit_their_room() {
        let hit = answer_stub(&HIT_ANSWER.1[..3], HIT_ANSWER.0, HIT_ON.0, HIT_END.0);
        for stub in [hit, leave_stub(FIRST_WALK, FIRST_END), leave_stub(SECOND_WALK, SECOND_END), less_stub(), round_stub()] {
            assert!(stub.len() <= 48, "{}", stub.len());
        }
    }

    #[test]
    fn a_hit_goes_on_only_with_a_record() {
        const HIT_IN: usize = 0x2B8_3000;
        const LATER_IN: usize = 0x3BB_3000;
        let base = copied::image(&HIT_PLACES);
        assert!(unsafe { hit_no_record(base) });
        unsafe {
            enter(base, HIT_IN, &[0x53, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x89, 0xC8], HIT_ANSWER.0);
            put(base, HIT_ON.0, &[0x48, 0x89, 0xD8, 0x48, 0x83, 0xC4, 0x20, 0x5B, 0xC3]);
            put(base, HIT_END.0, &[0x31, 0xC0, 0x48, 0x83, 0xC4, 0x20, 0x5B, 0xC3]);
            enter(base, LATER_IN, &[0x48, 0x83, 0xEC, 0x28, 0x48, 0x89, 0xC8], LATER_ANSWER.0);
            put(base, LATER_ON.0, &[0x48, 0x83, 0xC4, 0x28, 0xC3]);
            put(base, LATER_END.0, &[0x31, 0xC0, 0x48, 0x83, 0xC4, 0x28, 0xC3]);
        }
        for at in [HIT_IN, LATER_IN] {
            let run: extern "system" fn(usize) -> usize = unsafe { std::mem::transmute(base + at) };
            for record in [0x1234_5678_9ABC, 0, 0x10] {
                let left = HITS_LEFT.load(Ordering::Relaxed);
                assert_eq!(run(record), record);
                assert_eq!(HITS_LEFT.load(Ordering::Relaxed) - left, u64::from(record == 0));
            }
        }
    }

    static MADE: AtomicU64 = AtomicU64::new(0);

    #[test]
    fn a_pass_is_reset_only_when_it_is_set_up() {
        let base = copied::image(&[STATES, STATES_EFFECT, STATES_FORMAT, STATES_TARGET, (TARGET, &[0; 8]), (EFFECT, &[0; 8])]);
        assert!(unsafe { pass_not_ready(base) });
        let mut own = vec![0x48, 0xB8];
        own.extend((&raw const MADE as u64).to_le_bytes());
        own.extend([0x48, 0xFF, 0x00, 0x5B, 0x5D, 0x5F, 0x5E, 0x41, 0x5E, 0xC3]);
        unsafe { put(base, STATES.0 + STATES.1.len(), &own) };
        let run: extern "system" fn() = unsafe { std::mem::transmute(base + STATES.0) };
        for (target, effect) in [(0usize, 0usize), (1, 0), (0, 1), (1, 1)] {
            unsafe {
                ((base + TARGET) as *mut usize).write(target);
                ((base + EFFECT) as *mut usize).write(effect);
            }
            let before = (MADE.load(Ordering::Relaxed), STATES_EARLY.load(Ordering::Relaxed));
            run();
            let ready = u64::from(target != 0 && effect != 0);
            assert_eq!(MADE.load(Ordering::Relaxed) - before.0, ready);
            assert_eq!(STATES_EARLY.load(Ordering::Relaxed) - before.1, 1 - ready);
        }
    }

    static A_BONE: [u32; 20] = [7; 20];

    extern "system" fn a_bone(_: *const u8, _: i32, whole: *mut u32) -> *const u8 {
        unsafe { whole.write(9) };
        A_BONE.as_ptr().cast()
    }

    #[test]
    fn a_bone_past_the_last_piece_is_none() {
        let pieces: Vec<[u16; 0x40]> = [3u16, 0, 2]
            .iter()
            .map(|&bones| {
                let mut piece = [0u16; 0x40];
                piece[BONES_AT / 2] = bones;
                piece
            })
            .collect();
        let mut skeleton = [0u64; 8];
        skeleton[PIECES_AT / 8] = 3 << 32;
        for (i, piece) in pieces.iter().enumerate() {
            skeleton[FIRST_AT / 8 + i] = piece.as_ptr() as u64;
        }
        skeleton[FIRST_AT / 8 + 3] = 0x10;
        let at = skeleton.as_ptr().cast::<u8>();
        BONE_OWN.store(a_bone as *const () as usize, Ordering::Relaxed);
        for (skeleton, number, there) in
            [(at, 0, true), (at, 4, true), (at, 5, false), (at, i32::MAX, false), (at, -1, false), (std::ptr::null(), 0, false)]
        {
            let mut whole = 5;
            let gone = BONES_GONE.load(Ordering::Relaxed);
            let name = unsafe { bone(skeleton, number, &mut whole).add(0x1C).cast::<u32>().read() };
            assert_eq!((name, whole), if there { (7, 9) } else { (0, 0) }, "{number}");
            assert_eq!(BONES_GONE.load(Ordering::Relaxed) - gone, u64::from(!there));
        }
    }

    #[test]
    fn a_listener_of_a_list_taken_down_walks_nothing() {
        let base = copied::image(&LEAVE_PLACES);
        assert!(unsafe { late_leave(base) });
        for (walk, end, start) in [(FIRST_WALK, FIRST_END, 0x507_F000), (SECOND_WALK, SECOND_END, 0x540_2000)] {
            unsafe {
                enter(base, start, &[0x48, 0x83, 0xEC, 0x28], walk.0);
                let on = [0x75, 0x03, 0x41, 0xFF, 0xC8, 0x44, 0x89, 0xC0, 0x48, 0x83, 0xC4, 0x28, 0xC3];
                put(base, walk.0 + walk.1.len(), &on);
                put(base, end.0, &[0x48, 0x8D, 0x04, 0x11, 0x48, 0x83, 0xC4, 0x28, 0xC3]);
            }
            let run: extern "system" fn(*const u32, *const u64) -> u64 = unsafe { std::mem::transmute(base + start) };
            let mut registry = [0u32; 0x40];
            for count in [5u32, 0] {
                registry[usize::from(walk.1[3]) / 4] = count;
                let late = LEFT_LATE.load(Ordering::Relaxed);
                let named = [0, registry.as_ptr() as u64, 0];
                let walked = if count == 0 { u32::MAX } else { count };
                assert_eq!(run(registry.as_ptr(), named.as_ptr()), u64::from(walked));
                assert_eq!(LEFT_LATE.load(Ordering::Relaxed), late);
                let cleared = [0u64; 3];
                assert_eq!(run(registry.as_ptr(), cleared.as_ptr()), registry.as_ptr() as u64 + cleared.as_ptr() as u64);
                assert_eq!(LEFT_LATE.load(Ordering::Relaxed), late + 1);
            }
        }
    }

    #[test]
    fn an_empty_list_of_tests_ends() {
        const ROUND_IN: usize = 0x53F_E000;
        const LESS_IN: usize = 0x53F_E040;
        let mut places = QUEUE_PLACES.to_vec();
        places.push((QUEUES, &[3]));
        let base = copied::image(&places);
        assert!(unsafe { queue_end(base) });
        unsafe {
            enter(base, ROUND_IN, &[0x56, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x89, 0xCE, 0x89, 0xD0], QUEUE_ROUND.0);
            put(base, QUEUE_NEXT.0, &[0xB8, 1, 0, 0, 0, 0x48, 0x83, 0xC4, 0x20, 0x5E, 0xC3]);
            put(base, QUEUE_END.0, &[0x31, 0xC0, 0x48, 0x83, 0xC4, 0x20, 0x5E, 0xC3]);
            enter(base, LESS_IN, &[0x48, 0x83, 0xEC, 0x28], QUEUE_LESS.0);
            put(base, QUEUE_MOVED.0, &[0x48, 0x83, 0xC4, 0x28, 0xC3]);
        }
        let less: extern "system" fn() = unsafe { std::mem::transmute(base + LESS_IN) };
        less();
        let queues = (base + QUEUES) as *mut u8;
        assert_eq!(unsafe { queues.read_volatile() }, 2);
        let round: extern "system" fn(*mut u32, u32) -> u32 = unsafe { std::mem::transmute(base + ROUND_IN) };
        for (left, others, on, told) in [(2, 1, 1, 0), (0, 1, 0, 1), (0, 0, 0, 0), (1, 0, 1, 0)] {
            unsafe { queues.write_volatile(others) };
            let (mut list, ended) = ([0u32, 99], QUEUES_ENDED.load(Ordering::Relaxed));
            assert_eq!(round(list.as_mut_ptr(), left), on);
            assert_eq!(list, [0, left]);
            assert_eq!(QUEUES_ENDED.load(Ordering::Relaxed) - ended, told);
        }
    }

    #[test]
    fn the_scripts_are_collected_until_none_is_left() {
        for (had_work, ran) in [(0, 1), (3, 4), (1000, MOST_COLLECTS)] {
            let mut left = had_work;
            let again = || {
                let more = left > 0;
                left -= i32::from(more);
                more
            };
            assert_eq!(until_none(again), ran);
        }
    }
}
