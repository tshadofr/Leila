//! A vehicle's points of detail, of which its reader has room for 35.
//!
//! Every frame the engine puts points into a vehicle's list and never looks how many there are, or whether the same one is there already. Another
//! function copies the vehicle's distances to them, up to seven for each point, into 256 floats of its stack, and empties the list. In the pause menu
//! that one stands still and the other goes on: after some seconds at a high frame rate the list is too long, and when the game goes on its reader
//! writes over its own way back.
//!
//! Before a point is put into a list that has as many as there is room for, the list is brought down to the latest different ones, with room for one more.
//!
//! (From VODKA Continued #704 by sanjxz54, after r38_mandy `a0be2d6d87` by OreoFR; GPL-3.0-or-later.)
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// `mov eax, [rbp+4CCh]`, `cmp eax, [rbp+4C8h]`: how many there are, and for how many the list has memory.
const AT: usize = 0x314_BC94;
const LOOKS: [u8; 12] = [0x8B, 0x85, 0xCC, 0x04, 0x00, 0x00, 0x3B, 0x85, 0xC8, 0x04, 0x00, 0x00];

/// In the vehicle's object: for how many there is memory, how many there are, and where.
const ROOM: usize = 0x4C8;
const COUNT: usize = 0x4CC;
const POINTS: usize = 0x4D0;

/// The reader's floats, and the most it writes for one point. (The vehicle's own place is one more.)
const FLOATS: usize = 256;
const A_POINT: usize = 7;
const MOST: usize = FLOATS / A_POINT - 1;

/// A point as it lies in the list. Only its first [`SAID`] bytes are ever written.
type Point = [u8; 32];
const SAID: usize = 21;

/// Leaves the latest `most` different points, in their order. How many that are.
fn shortened(points: &mut [Point], most: usize) -> usize {
    let mut kept = [[0u8; 32]; MOST];
    let mut n = 0;
    for point in points.iter().rev() {
        if n == most.min(MOST) {
            break;
        }
        if !kept[..n].iter().any(|k| k[..SAID] == point[..SAID]) {
            kept[n] = *point;
            n += 1;
        }
    }
    kept[..n].reverse();
    points[..n].copy_from_slice(&kept[..n]);
    n
}

unsafe extern "system" fn make_room(owner: *mut u8) {
    static TIMES: AtomicU64 = AtomicU64::new(0);
    // SAFETY: the vehicle's object, into whose list this thread puts a point now.
    unsafe {
        let count = owner.add(COUNT).cast::<u32>();
        let points = owner.add(POINTS).cast::<*mut Point>().read();
        if !points.is_null() {
            let points = std::slice::from_raw_parts_mut(points, count.read() as usize);
            count.write(shortened(points, MOST - 1) as u32);
        }
    }
    let times = TIMES.fetch_add(1, Relaxed) + 1;
    if times.is_power_of_two() {
        tracing::info!("the engine: a vehicle had more points of detail than their reader has room for: brought down ({times} times)");
    }
}

/// What stands at [`AT`], and the look before it. (The engine still needs rdx; with it on the stack a call finds the stack aligned.)
#[unsafe(naked)]
unsafe extern "system" fn looks() {
    core::arch::naked_asm!(
        "mov eax, dword ptr [rbp + {count}]",
        "cmp eax, {most}",
        "jb 2f",
        "push rdx",
        "sub rsp, 0x20",
        "mov rcx, rbp",
        "call {make_room}",
        "add rsp, 0x20",
        "pop rdx",
        "mov eax, dword ptr [rbp + {count}]",
        "2:",
        "cmp eax, dword ptr [rbp + {room}]",
        "ret",
        count = const COUNT,
        room = const ROOM,
        most = const MOST,
        make_room = sym make_room,
    )
}

/// # Safety
/// The program of this build is mapped at `base` and nothing of it runs yet.
pub(super) unsafe fn install(base: usize) -> Result<(), String> {
    // jmp [rip+0]
    let mut stub = [0xFF, 0x25, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    stub[6..].copy_from_slice(&(looks as *const () as usize).to_le_bytes());
    // SAFETY: by contract; the bytes are compared, and no branch goes to the second instruction.
    unsafe { larp_loader::call_stub(base + AT, &LOOKS, &stub) }.map_err(|e| format!("the engine: a vehicle's points of detail at +{AT:#x}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(n: usize) -> Point {
        let mut p = [0xEE; 32];
        p[..8].copy_from_slice(&n.to_le_bytes());
        p
    }

    #[repr(C, align(16))]
    struct Owner([u8; POINTS + 8]);

    /// Runs [`looks`] as the engine does: the count, whether the list's memory is full, and rdx.
    fn look(owner: &mut Owner) -> (u32, bool, u64) {
        let (count, full, rdx): (u32, u8, u64);
        // SAFETY: rbp and the stack are as at the engine's place, and are put back.
        unsafe {
            std::arch::asm!(
                "push rbp", "push rbx", "mov rbp, {owner}", "mov rbx, rsp", "and rsp, -16", "call {code}", "mov rsp, rbx", "pop rbx", "pop rbp", "sete r8b",
                owner = in(reg) owner.0.as_mut_ptr(),
                code = in(reg) looks as *const () as usize,
                out("eax") count,
                inout("rdx") 0x1234_5678_9ABC_u64 => rdx,
                out("r8b") full,
                out("rcx") _, out("r9") _, out("r10") _, out("r11") _,
                out("xmm0") _, out("xmm1") _, out("xmm2") _, out("xmm3") _, out("xmm4") _, out("xmm5") _,
            );
        }
        (count, full != 0, rdx)
    }

    #[test]
    fn a_list_nobody_reads_stays_as_long_as_its_reader_has_room_for() {
        assert_eq!(MOST, 35);
        let mut points = vec![point(0); 64];
        let mut owner = Owner([0; POINTS + 8]);
        owner.0[ROOM..][..4].copy_from_slice(&64u32.to_le_bytes());
        owner.0[POINTS..][..8].copy_from_slice(&(points.as_mut_ptr() as usize).to_le_bytes());
        for n in 0..3000 {
            let (count, full, rdx) = look(&mut owner);
            assert!((count as usize) < MOST && !full && rdx == 0x1234_5678_9ABC);
            // SAFETY: there is room for 64.
            unsafe { points.as_mut_ptr().add(count as usize).write(point(n)) };
            owner.0[COUNT..][..4].copy_from_slice(&(count + 1).to_le_bytes());
        }
        // A list with memory for no more says so as before.
        owner.0[ROOM..][..4].copy_from_slice(&3u32.to_le_bytes());
        owner.0[COUNT..][..4].copy_from_slice(&3u32.to_le_bytes());
        assert_eq!(look(&mut owner), (3, true, 0x1234_5678_9ABC));
    }

    #[test]
    fn the_latest_different_points_stay_in_their_order() {
        let mut points = [1, 2, 3, 2, 4, 4].map(point);
        points[5][SAID] = 0;
        assert_eq!(shortened(&mut points, 3), 3);
        assert_eq!([0, 1, 2].map(|i| points[i][0]), [3, 2, 4]);
        assert_eq!(shortened(&mut points[..2], 34), 2);
        assert_eq!(shortened(&mut [], 34), 0);
    }
}
