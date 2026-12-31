//! Five places where the engine's own pools end a run on a PC with many threads.
//!
//! - The two takers of a slot by a mask (`+0x55d43a0`: the events its batches of jobs wait for, 40; `+0xad5db0`: locks, 16) clear the bit they took
//!   with a mask of 32 bits. The one for slot 31 so clears 32 to 39 too, one above is never cleared, and two batches then wait for one event. With no
//!   bit left they give out slot 64, which is past the table: the wait fails, and a worker calls what is not there. Here all 64 bits count, and who
//!   finds none waits for one.
//! - The pool of asynchronous jobs (0x130 bytes each) is made for 448. When all are taken the engine tries 10,000 times and then stops itself
//!   (`int3` at `+0x54a19`). It is made for 2,048.
//! - A look through the interiors (`+0x50e7329`) asks each for its bounds, through a pointer that one still being made does not have yet. That one is
//!   passed over.
//!
//! - The sets of textures that each thing in view asks for lie in one pool of 104,000 nodes (made at `+0x3e42c80`); with none left the engine stops
//!   itself (`+0x3e42d40`), which was seen with the distances of textures and objects at 4 to 8 times the usual. It gets twice as many, 5 MB more:
//!   a node's number has 18 bits. From VODKA Continued fcfc2c5f.
//!
//! Each is left as it is where its code is not the expected one. From VODKA Continued #279 by sanjxz54, after PengVIn (GPL-3.0-or-later).

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

/// A taker of slots: where it is, how it begins, and its mask, table, bytes from slot to slot and slots.
struct Taker {
    rva: usize,
    code: &'static [u8],
    mask: usize,
    table: usize,
    stride: usize,
    slots: u32,
}

/// (The first two instructions say where the mask is; the rest of both functions is compared too.)
const EVENTS: Taker = Taker {
    rva: 0x55D_43A0,
    code: &[
        0x48, 0x8B, 0x05, 0x59, 0x1B, 0xA1, 0x04, 0xF3, 0x48, 0x0F, 0xBC, 0xC8, 0xBA, 0xFE, 0xFF, 0xFF, 0xFF, 0xD3, 0xC2, 0x48, 0x63, 0xD2, 0x48, 0x21,
        0xC2, 0xF0, 0x48, 0x0F, 0xB1, 0x15, 0x3E, 0x1B, 0xA1, 0x04, 0x75, 0xE3, 0x48, 0x8D, 0x05, 0xF5, 0x17, 0xA1, 0x04, 0x48, 0x8D, 0x04, 0xC8, 0xC3,
    ],
    mask: 0x9FE_5F00,
    table: 0x9FE_5BC0,
    stride: 8,
    slots: 40,
};
const LOCKS: Taker = Taker {
    rva: 0xAD_5DB0,
    code: &[
        0x48, 0x8B, 0x05, 0x51, 0x01, 0x51, 0x09, 0xF3, 0x48, 0x0F, 0xBC, 0xC8, 0xBA, 0xFE, 0xFF, 0xFF, 0xFF, 0xD3, 0xC2, 0x48, 0x63, 0xD2, 0x48, 0x21,
        0xC2, 0xF0, 0x48, 0x0F, 0xB1, 0x15, 0x36, 0x01, 0x51, 0x09, 0x75, 0xE3, 0xC1, 0xE1, 0x05, 0x48, 0x8D, 0x05, 0xE2, 0xFD, 0x50, 0x09, 0x48, 0x8D,
        0x84, 0x01, 0x40, 0x01, 0x00, 0x00, 0xC3,
    ],
    mask: 0x9FE_5F08,
    table: 0x9FE_5D00,
    stride: 0x20,
    slots: 16,
};

/// The engine's look-up of how large a pool is to be: `(table, chains, name, otherwise)`.
const POOL_SIZE: usize = 0x50C_EF40;
const POOL_SIZE_CODE: [u8; 7] = [0x85, 0xD2, 0x74, 0x2A, 0x41, 0x89, 0xD2];
const JOBS: u32 = 0xD984_B168;
const JOBS_LEAST: u32 = 2048;

/// `mov rcx, [rbx+r13+0x188]; call +0x50e7610`, and what is called: `lea rax, [rcx+0x70]; ret`.
const BOUNDS: usize = 0x50E_7321;
const BOUNDS_CODE: [u8; 13] = [0x4A, 0x8B, 0x8C, 0x2B, 0x88, 0x01, 0, 0, 0xE8, 0xE2, 0x02, 0, 0];
const BOUNDS_OF: usize = 0x50E_7610;
const BOUNDS_OF_CODE: [u8; 5] = [0x48, 0x8D, 0x41, 0x70, 0xC3];

/// The call that asks how large the pool of texture sets is to be.
const SETS: usize = 0x1D4_B890;
const SETS_CODE: [u8; 5] = [0xE8, 0xAB, 0x36, 0x38, 0x03];
const SETS_MOST: u32 = 0x3_FFFF;

static BASE: AtomicUsize = AtomicUsize::new(0);

/// Takes the lowest slot of `slots` that is free in `mask`, and waits while there is none.
fn take(mask: &AtomicU64, slots: u32) -> usize {
    let all = (1u64 << slots) - 1;
    let mut tries = 0u32;
    let mut free = mask.load(Ordering::Acquire);
    loop {
        if free & all == 0 {
            tries += 1;
            if tries < 64 { std::hint::spin_loop() } else { std::thread::yield_now() }
            free = mask.load(Ordering::Acquire);
            continue;
        }
        let slot = (free & all).trailing_zeros();
        match mask.compare_exchange_weak(free, free & !(1 << slot), Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => return slot as usize,
            Err(now) => free = now,
        }
    }
}

fn taken(t: &Taker) -> usize {
    let base = BASE.load(Ordering::Relaxed);
    // SAFETY: the engine's own variable, which it changes in one step as well.
    base + t.table + take(unsafe { &*((base + t.mask) as *const AtomicU64) }, t.slots) * t.stride
}

extern "system" fn event() -> usize {
    taken(&EVENTS)
}

extern "system" fn lock() -> usize {
    taken(&LOCKS)
}

#[repr(C)]
struct PoolSize {
    name: u32,
    size: i32,
    next: *const PoolSize,
}

extern "system" fn pool_size(table: *const *const PoolSize, chains: u32, name: u32, otherwise: u32) -> u32 {
    let mut size = otherwise;
    if chains != 0 {
        // SAFETY: the engine's table of so many chains, gone through as it does itself.
        let mut entry = unsafe { table.add((name % chains) as usize).read() };
        // SAFETY: as above.
        while let Some(e) = unsafe { entry.as_ref() } {
            if e.name == name {
                if e.size != -1 {
                    size = e.size as u32;
                }
                break;
            }
            entry = e.next;
        }
    }
    if name == JOBS { size.max(JOBS_LEAST) } else { size }
}

extern "system" fn texture_sets(table: *const *const PoolSize, chains: u32, name: u32, otherwise: u32) -> u32 {
    let own = pool_size(table, chains, name, otherwise);
    let nodes = own.saturating_mul(2).min(SETS_MOST).max(own);
    tracing::info!("the engine: {nodes} nodes for texture sets instead of {own}");
    nodes
}

#[repr(C, align(16))]
struct Bounds([f32; 8]);

/// Bounds with nothing in them: their least is above their most.
static NOWHERE: Bounds = Bounds([1.0, 1.0, 1.0, 0.0, -1.0, -1.0, -1.0, 0.0]);

extern "system" fn bounds(of: usize) -> usize {
    if of == 0 { (&raw const NOWHERE) as usize } else { of + 0x70 }
}

/// Puts all of them in place.
///
/// # Safety
/// The program of this build is mapped at `base` and nothing of it runs yet.
pub(super) unsafe fn install(base: usize) {
    BASE.store(base, Ordering::Relaxed);
    let holds = |rva: usize, code: &[u8]| super::image::matches(base, rva, code);
    let put = |what: &str, known: bool, put: &dyn Fn() -> Result<(), larp_loader::DetourError>| match known.then(put) {
        Some(Ok(())) => {}
        Some(Err(e)) => tracing::warn!("the engine: {what}: {e}"),
        None => tracing::warn!("the engine: {what}: not the code of this build"),
    };
    for (what, t, ours) in [("the events' slots", &EVENTS, event as *const () as usize), ("the locks' slots", &LOCKS, lock as *const () as usize)] {
        // SAFETY: the whole function was compared, and ours has its signature and result.
        put(what, holds(t.rva, t.code), &|| unsafe { larp_loader::replace(base + t.rva, &t.code[..12], ours) });
    }
    let holds_lookup = holds(POOL_SIZE, &POOL_SIZE_CODE);
    // SAFETY: as above.
    put("the size of its pools", holds_lookup, &|| unsafe {
        larp_loader::replace(base + POOL_SIZE, &POOL_SIZE_CODE, pool_size as *const () as usize)
    });
    // SAFETY: a call of the look-up above; ours takes the same and gives the same kind of number.
    put("the size of its pool of texture sets", holds(SETS, &SETS_CODE) && holds_lookup, &|| unsafe {
        larp_loader::call_site(base + SETS, &SETS_CODE, texture_sets as *const () as usize)
    });
    // SAFETY: a call, compared with what is before it and what it calls; ours does the same but for nought.
    put("the bounds of an interior", holds(BOUNDS, &BOUNDS_CODE) && holds(BOUNDS_OF, &BOUNDS_OF_CODE), &|| unsafe {
        larp_loader::call_site(base + BOUNDS + 8, &[0xE8, 0xE2, 0x02, 0, 0], bounds as *const () as usize)
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_slot_is_given_out_once() {
        let mask = AtomicU64::new((1 << 40) - 1);
        let slots: Vec<usize> = (0..40).map(|_| take(&mask, 40)).collect();
        assert_eq!(slots, (0..40).collect::<Vec<_>>());
        assert_eq!(mask.load(Ordering::Relaxed), 0);
        // One that is given back while another waits is what that one gets.
        std::thread::scope(|s| {
            let waits = s.spawn(|| take(&mask, 40));
            mask.fetch_or(1 << 35, Ordering::AcqRel);
            assert_eq!(waits.join().unwrap(), 35);
        });
    }

    #[test]
    fn the_masks_are_where_the_code_says() {
        for t in [&EVENTS, &LOCKS] {
            let far = u32::from_le_bytes(t.code[3..7].try_into().unwrap());
            assert_eq!(t.rva + 7 + far as usize, t.mask);
        }
    }

    #[test]
    fn only_the_pool_of_jobs_is_made_larger() {
        let jobs = PoolSize { name: JOBS, size: 448, next: std::ptr::null() };
        let other = PoolSize { name: 7, size: 3, next: &jobs };
        let table = [&raw const other];
        assert_eq!(pool_size(table.as_ptr(), 1, JOBS, 1), JOBS_LEAST);
        assert_eq!(pool_size(table.as_ptr(), 1, 7, 1), 3);
        assert_eq!(pool_size(table.as_ptr(), 1, 8, 9), 9);
        assert_eq!(texture_sets(table.as_ptr(), 1, 7, 1), 6);
        assert_eq!(texture_sets(table.as_ptr(), 1, 8, 200_000), SETS_MOST);
        assert_eq!(texture_sets(table.as_ptr(), 1, 8, 300_000), 300_000);
        assert_eq!((SETS + 5).wrapping_add_signed(i32::from_le_bytes(SETS_CODE[1..].try_into().unwrap()) as isize), POOL_SIZE);
        assert_eq!(bounds(0x1000), 0x1070);
        assert_eq!(bounds(0) % 16, 0);
    }
}
