use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use crate::title_guards::{Code, all_or_none, as_known, counted, said};

static BASE: AtomicUsize = AtomicUsize::new(0);

const KIND_ASKED: Code = (0x56_EDA6, &[0xE8, 0x75, 0xE4, 0x35, 0x02]);
const KIND_READ: Code = (0x56_EDAB, &[0x8A, 0x40, 0x0E, 0x0F, 0xB6, 0xC0]);
const KIND_SEARCH: Code = (0x28C_D220, &[0x41, 0x89, 0xD0, 0x48, 0xBA, 0xBC, 0x95, 0x99, 0x82, 0xDD, 0x16, 0xAA, 0x4E]);

static NO_KIND: [u8; 16] = [0xFF; 16];
static KINDS_MISSED: AtomicU64 = AtomicU64::new(0);

fn or_no_kind(found: *const u8) -> *const u8 {
    if !found.is_null() {
        return found;
    }
    if let Some(n) = counted(&KINDS_MISSED) {
        tracing::warn!(count = n, "a file is in none of its archive's tables; it has no kind");
    }
    NO_KIND.as_ptr()
}

extern "system" fn kind_search(archive: usize, file: u32) -> *const u8 {
    let title: extern "system" fn(usize, u32) -> *const u8 =
        unsafe { std::mem::transmute(BASE.load(Ordering::Relaxed) + KIND_SEARCH.0) };
    or_no_kind(title(archive, file))
}

unsafe fn file_no_kind(base: usize) -> bool {
    if !unsafe { as_known("file kinds", base, &[KIND_ASKED, KIND_READ, KIND_SEARCH]) } {
        return false;
    }
    BASE.store(base, Ordering::Relaxed);
    let done = unsafe {
        all_or_none(base, [KIND_ASKED], |_, at| {
            leila_loader::call_site(at, KIND_ASKED.1.try_into().expect("a call"), kind_search as *const () as usize)
        })
    };
    said("file kinds: a file in no table has none", done)
}

const EVENT_READ: Code = (0x1EC_8C2F, &[0x48, 0x8B, 0x47, 0x10, 0x49, 0xBC, 0, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF]);
const EVENT_USED: Code = (0x1EC_8C3D, &[0x80, 0x78, 0x28, 0, 0x0F, 0x88, 0x0C, 0x01, 0, 0]);
const REQUEST: Code = (0x1EC_8534, &[0x48, 0x8B, 0x05, 0x7D, 0xA8, 0x74, 0x05, 0x45, 0x89, 0xEE, 0x4A, 0x8B, 0x3C, 0xF0]);
const REQUEST_TESTED: Code = (0x1EC_85B0, &[0x48, 0x83, 0x7F, 0x10, 0, 0x0F, 0x84, 0x19, 0x03, 0, 0]);

static EVENTS_GONE: AtomicU64 = AtomicU64::new(0);

extern "system" fn event_gone() {
    if let Some(n) = counted(&EVENTS_GONE) {
        tracing::warn!(count = n, "a request's event was gone; the request is looked at again");
    }
}

fn event_stub() -> Vec<u8> {
    let mut stub = EVENT_READ.1.to_vec();
    stub.extend([0x48, 0x85, 0xC0, 0x74, 1, 0xC3]);
    let back = REQUEST.0 as i64 - (EVENT_READ.0 + 5) as i64;
    stub.extend([0x48, 0x81, 0x04, 0x24]);
    stub.extend((back as i32).to_le_bytes());
    stub.extend([0x48, 0xB8]);
    stub.extend((event_gone as *const () as u64).to_le_bytes());
    stub.extend([0xFF, 0xE0]);
    stub
}

unsafe fn request_no_event(base: usize) -> bool {
    if !unsafe { as_known("requests without an event", base, &[EVENT_READ, EVENT_USED, REQUEST, REQUEST_TESTED]) } {
        return false;
    }
    let done = unsafe {
        all_or_none(base, [EVENT_READ], |_, at| leila_loader::call_stub(at, EVENT_READ.1, &event_stub()))
    };
    said("requests without an event: looked at again", done)
}

const LOADED_ASKED: Code = (0x266_A214, &[0xE8, 0x47, 0xE3, 0x7F, 0x02]);
const LOADED_TESTED: Code = (0x266_A21D, &[0x84, 0xC0, 0x74, 0x4F]);
const LOADED: Code = (
    0x4E6_8560,
    &[
        0x56, 0x53, 0x48, 0x83, 0xEC, 0x28, 0x89, 0xC8, 0x89, 0xCE, 0x25, 0xFF, 0xFF, 0xFF, 0x0F, 0x3D, 0xFF, 0xFF, 0xFF, 0x0F,
        0x74, 0x4B,
    ],
);
const NO_KEY: u32 = 0x0FFF_FFFF;

static MODELS_MISSED: AtomicU64 = AtomicU64::new(0);

extern "system" fn loaded(key: u32) -> u8 {
    if key & NO_KEY == NO_KEY {
        if let Some(n) = counted(&MODELS_MISSED) {
            tracing::warn!(count = n, "an object has no model; it counts as not loaded");
        }
        return 0;
    }
    let title: extern "system" fn(u32) -> u8 = unsafe { std::mem::transmute(BASE.load(Ordering::Relaxed) + LOADED.0) };
    title(key)
}

unsafe fn no_model(base: usize) -> bool {
    if !unsafe { as_known("objects without a model", base, &[LOADED_ASKED, LOADED_TESTED, LOADED]) } {
        return false;
    }
    BASE.store(base, Ordering::Relaxed);
    let done = unsafe {
        all_or_none(base, [LOADED_ASKED], |_, at| {
            leila_loader::call_site(at, LOADED_ASKED.1.try_into().expect("a call"), loaded as *const () as usize)
        })
    };
    said("objects without a model: not loaded", done)
}

const LOOK: Code = (0x3D4_3BD0, &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53]);
const LOOK_STACK: Code = (0x3D4_3BDC, &[0x48, 0x81, 0xEC, 0x68, 0x06, 0, 0]);
const LOOK_ROOM: Code = (0x3D4_3CE7, &[0x48, 0xC7, 0x84, 0x24, 0xB8, 0x01, 0, 0, 0, 0x01, 0, 0]);
const LOOK_COUNT: Code = (0x3D4_3E00, &[0x44, 0x8B, 0xA6, 0xCC, 0x04, 0, 0]);
const LOOK_POINTS: Code = (0x3D4_3E15, &[0x4C, 0x8B, 0xAE, 0xD0, 0x04, 0, 0]);
const LOOK_SIZE: Code = (0x3D4_3E24, &[0x49, 0xC1, 0xE4, 0x05]);
const LOOK_CAMERAS: Code = (0x3D4_4284, &[0x83, 0x3D, 0x19, 0x2D, 0xE1, 0x06, 0]);
const CAMERAS: usize = 0xAB5_6FA4;

const ROOM: u32 = 256;
const COUNT_AT: usize = 0x4CC;
const POINTS_AT: usize = 0x4D0;
const POINT: usize = 32;

static LOOK_OWN: AtomicUsize = AtomicUsize::new(0);
static POINTS_DROPPED: AtomicU64 = AtomicU64::new(0);

fn most_points(cameras: u32) -> u32 {
    (ROOM / cameras.saturating_add(2)).saturating_sub(1)
}

unsafe fn drop_oldest(object: *mut u8, most: u32) -> u32 {
    unsafe {
        let count = object.add(COUNT_AT).cast::<u32>();
        let points = object.add(POINTS_AT).cast::<*mut u8>().read();
        let over = count.read().saturating_sub(most);
        if over == 0 || points.is_null() {
            return 0;
        }
        std::ptr::copy(points.add(over as usize * POINT), points, most as usize * POINT);
        count.write(most);
        over
    }
}

extern "system" fn look(object: *mut u8) -> u64 {
    let dropped = unsafe {
        let cameras = ((BASE.load(Ordering::Relaxed) + CAMERAS) as *const u32).read_volatile();
        drop_oldest(object, most_points(cameras))
    };
    if dropped > 0
        && let Some(n) = counted(&POINTS_DROPPED)
    {
        tracing::warn!(count = n, dropped, "an object had more points than the title has room for; the oldest are dropped");
    }
    unsafe { std::mem::transmute::<usize, extern "system" fn(*mut u8) -> u64>(LOOK_OWN.load(Ordering::Acquire))(object) }
}

unsafe fn points_room(base: usize) -> bool {
    let places = [LOOK, LOOK_STACK, LOOK_ROOM, LOOK_COUNT, LOOK_POINTS, LOOK_SIZE, LOOK_CAMERAS];
    if !unsafe { as_known("points of an object", base, &places) } {
        return false;
    }
    BASE.store(base, Ordering::Relaxed);
    let done = unsafe { leila_loader::detour(base + LOOK.0, LOOK.1, &[], look as *const () as usize, &LOOK_OWN) };
    said("points of an object: kept inside the title's room", done)
}

const EVENT_FOUND: Code = (0x55D_43A0, &[0x48, 0x8B, 0x05, 0x59, 0x1B, 0xA1, 0x04, 0xF3, 0x48, 0x0F, 0xBC, 0xC8]);
const EVENT_TAKEN: Code = (0x55D_43AC, &[0xBA, 0xFE, 0xFF, 0xFF, 0xFF, 0xD3, 0xC2, 0x48, 0x63, 0xD2]);
const EVENT_TAKEN_WHOLE: [u8; 10] = [0x48, 0xC7, 0xC2, 0xFE, 0xFF, 0xFF, 0xFF, 0x48, 0xD3, 0xC2];
const EVENT_GIVEN: Code = (
    0x55D_43B6,
    &[
        0x48, 0x21, 0xC2, 0xF0, 0x48, 0x0F, 0xB1, 0x15, 0x3E, 0x1B, 0xA1, 0x04, 0x75, 0xE3, 0x48, 0x8D, 0x05, 0xF5, 0x17, 0xA1, 0x04,
        0x48, 0x8D, 0x04, 0xC8, 0xC3,
    ],
);
const EVENTS_MADE: Code = (0x1CD_7B3F, &[0x48, 0x83, 0xFF, 0x28, 0x75, 0xDF]);

unsafe fn events_all(base: usize) -> bool {
    if !unsafe { as_known("pool of events", base, &[EVENT_FOUND, EVENT_TAKEN, EVENT_GIVEN, EVENTS_MADE]) } {
        return false;
    }
    let done = unsafe { leila_loader::patch(base + EVENT_TAKEN.0, EVENT_TAKEN.1, &EVENT_TAKEN_WHOLE) };
    said("pool of events: all 40 are marked as taken", done)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Placed {
    pub(crate) file_kind: bool,
    pub(crate) points: bool,
}

pub(crate) fn install(hash: &str, base: usize) -> Placed {
    if hash != crate::hooks::RETAIL_BUILD {
        return Placed::default();
    }
    type Guard = (&'static str, unsafe fn(usize) -> bool);
    let guards: [Guard; 5] = [
        ("LEILA_FILE_NO_KIND", file_no_kind),
        ("LEILA_REQUEST_NO_EVENT", request_no_event),
        ("LEILA_NO_MODEL", no_model),
        ("LEILA_POINTS_ROOM", points_room),
        ("LEILA_EVENTS_ALL", events_all),
    ];
    let [file_kind, _, _, points, _] = guards.map(|(name, guard)| leila_core::switch::on(name) && unsafe { guard(base) });
    Placed { file_kind, points }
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
        copied::refuses_any_other_byte(&[KIND_ASKED, KIND_READ, KIND_SEARCH], file_no_kind);
        copied::refuses_any_other_byte(&[EVENT_READ, EVENT_USED, REQUEST, REQUEST_TESTED], request_no_event);
        copied::refuses_any_other_byte(&[LOADED_ASKED, LOADED_TESTED, LOADED], no_model);
        let places = [LOOK, LOOK_STACK, LOOK_ROOM, LOOK_COUNT, LOOK_POINTS, LOOK_SIZE, LOOK_CAMERAS];
        copied::refuses_any_other_byte(&places, points_room);
        copied::refuses_any_other_byte(&[EVENT_FOUND, EVENT_TAKEN, EVENT_GIVEN, EVENTS_MADE], events_all);
    }

    #[test]
    fn the_places_name_what_they_should() {
        assert_eq!(reaches(KIND_ASKED, 1, 5), KIND_SEARCH.0);
        assert_eq!(reaches(LOADED_ASKED, 1, 5), LOADED.0);
        assert_eq!(reaches(LOOK_CAMERAS, 2, 7), CAMERAS);
        assert_eq!(EVENT_READ.0 + EVENT_READ.1.len(), EVENT_USED.0);
        assert_eq!(EVENT_TAKEN.0 + EVENT_TAKEN.1.len(), EVENT_GIVEN.0);
        assert_eq!(EVENT_TAKEN.1.len(), EVENT_TAKEN_WHOLE.len());
    }

    #[test]
    fn a_file_in_no_table_has_kind_255() {
        let record = [7u8; 16];
        assert_eq!(or_no_kind(record.as_ptr()), record.as_ptr());
        assert_eq!(unsafe { *or_no_kind(std::ptr::null()).add(0xE) }, 255);
    }

    #[test]
    fn no_model_is_not_loaded_and_never_asked_for() {
        for key in [0x0FFF_FFFF, 0xFFFF_FFFF, 0x3FFF_FFFF] {
            assert_eq!(loaded(key), 0);
        }
    }

    #[test]
    fn a_request_without_an_event_goes_back_to_the_start() {
        const START: usize = 0x10;
        const SITE: usize = START + EVENT_READ.0 - REQUEST.0;
        let jump = |from: usize, to: usize| {
            let mut code = vec![0xE9];
            code.extend((to as i32 - (from as i32 + 5)).to_le_bytes());
            code
        };
        let mut code = vec![0x57, 0x41, 0x54, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x89, 0xCF];
        code.extend(jump(code.len(), SITE));
        code.resize(START, 0xCC);
        code.extend([0x4C, 0x89, 0x67, 0x08, 0xB8, 2, 0, 0, 0]);
        let on = SITE + EVENT_READ.1.len();
        let behind = [0x4C, 0x89, 0x67, 0x08, 0x48, 0x89, 0x47, 0x18, 0xB8, 1, 0, 0, 0];
        code.extend(jump(code.len(), on + behind.len()));
        code.resize(SITE, 0xCC);
        code.extend(EVENT_READ.1);
        code.extend(behind);
        code.extend([0x48, 0x83, 0xC4, 0x28, 0x41, 0x5C, 0x5F, 0xC3]);
        let base = copied::image(&[(0, code.leak())]);
        unsafe { leila_loader::call_stub(base + SITE, EVENT_READ.1, &event_stub()) }.unwrap();
        let run: extern "system" fn(*mut u64) -> u32 = unsafe { std::mem::transmute(base) };
        for (event, way) in [(0x1234, 1), (0, 2), (0x5678, 1)] {
            let mut request = [0, 0, event, 0];
            let gone = EVENTS_GONE.load(Ordering::Relaxed);
            assert_eq!(run(request.as_mut_ptr()), way);
            assert_eq!(request, [0, 0xFFFF_FFFF_0000_0000, event, event]);
            assert_eq!(EVENTS_GONE.load(Ordering::Relaxed) - gone, u64::from(way == 2));
        }
    }

    #[test]
    fn the_points_fit_the_room_with_any_number_of_cameras() {
        for cameras in 0..=6 {
            let most = most_points(cameras);
            assert!((most + 1) * (cameras + 2) <= ROOM && (most + 2) * (cameras + 2) > ROOM);
        }
        assert_eq!((most_points(0), most_points(6)), (127, 31));
        assert_eq!((most_points(300), most_points(u32::MAX)), (0, 0));
    }

    #[test]
    fn the_newest_points_stay() {
        let mut points: Vec<[u32; 8]> = (0..40).map(|i| [i; 8]).collect();
        let mut object = vec![0u64; 0x4D8 / 8];
        let at = object.as_mut_ptr().cast::<u8>();
        unsafe {
            at.add(COUNT_AT).cast::<u32>().write(40);
            at.add(POINTS_AT).cast::<*mut u8>().write(points.as_mut_ptr().cast());
            assert_eq!(drop_oldest(at, 40), 0);
            assert_eq!(drop_oldest(at, 31), 9);
            assert_eq!(at.add(COUNT_AT).cast::<u32>().read(), 31);
            assert_eq!(drop_oldest(at, 31), 0);
        }
        assert!((0..31).all(|i| points[i] == [i as u32 + 9; 8]));
    }

    #[test]
    fn every_event_is_given_out_once() {
        const FREE: usize = 0x9FE_5F00;
        const EVENTS: usize = 0x9FE_5BC0;
        assert_eq!(reaches(EVENT_FOUND, 3, 7), FREE);
        for whole in [false, true] {
            let base = copied::image(&[EVENT_FOUND, EVENT_TAKEN, EVENT_GIVEN, EVENTS_MADE, (FREE, &[0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 0])]);
            if whole {
                assert!(unsafe { events_all(base) });
            }
            let give: extern "system" fn() -> usize = unsafe { std::mem::transmute(base + EVENT_FOUND.0) };
            let given: Vec<usize> = (0..40).map(|_| (give() - base - EVENTS) / 8).collect();
            let once: Vec<usize> = (0..40).collect();
            assert_eq!(given == once, whole, "{given:?}");
            assert_eq!(given[..32], once[..32]);
            if !whole {
                assert!(given[32..].iter().all(|&event| event == 64));
            }
        }
    }
}
