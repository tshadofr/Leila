//! A thread that puts an entry into one of the engine's queues waits for its turn without holding a processor.
//!
//! The put (`+0x2425D0`, `(queue, entry)`) takes a place with one counter (`queue+0x12`), writes the entry there and opens the places in order with a
//! second counter (`queue+0x14`): until the place before its own is open it tries `lock cmpxchg` again and again without a pause. If the thread ahead
//! loses its processor between the two, all that come after it spin, and the one they wait for may not get to run: such a frame takes a third of a second
//! or more. Here that wait pauses first, then gives way, then sleeps until the thread that opens the place before wakes it. Places, order and entries
//! are the engine's, and a put that does not wait is as fast as before.
//!
//! From Clancy's `queue_put.rs` (github.com/ka1qux/clancy-larp, GPL-3.0), there on by default; without its switch.

use std::sync::atomic::{AtomicU16, AtomicU32, AtomicU64, Ordering};
use std::time::Instant;

use windows_sys::Win32::System::Threading::{WaitOnAddress, WakeByAddressAll};

/// The put's entry (`push r14; push rsi; push rdi; push rbp; push rbx; sub
/// rsp, 20h`), compared to know the function.
const PUT: usize = 0x24_25D0;
const PUT_ENTRY: [u8; 10] = [0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x20];
/// The wait for the place before: `mov eax, edi; lock cmpxchg [rsi+14h],
/// dx; jne` back to its start; the put's epilogue follows.
const WAIT: usize = 0x24_26C3;
const WAIT_BYTES: [u8; 10] = [0x89, 0xF8, 0x66, 0xF0, 0x0F, 0xB1, 0x56, 0x14, 0x75, 0xF6];
const EPILOGUE: [u8; 11] = [0x48, 0x83, 0xC4, 0x20, 0x5B, 0x5D, 0x5F, 0x5E, 0x41, 0x5E, 0xC3];
/// In the put, before the wait: its test of a full queue (`movzx eax, word
/// [rsi+10h]; cmp ax, dx; jne +1; int3`).
const FULL_TEST: usize = 0x24_26B9;
const FULL_TEST_BYTES: [u8; 10] = [0x0F, 0xB7, 0x46, 0x10, 0x66, 0x39, 0xD0, 0x75, 0x01, 0xCC];

/// Turns spun with a pause, then turns yielded, before a turn sleeps.
const SPINS: u32 = 64;
const YIELDS: u32 = 16;

/// The longest a sleeping turn lasts without being woken (ms): only a bound,
/// for a counter moved by code other than the put's.
const BED_MS: u32 = 2;

/// One place threads sleep in until the place they wait for opens.
#[repr(align(64))]
struct Bed {
    /// Changed by each waking; what a sleeper's `WaitOnAddress` compares.
    call: AtomicU32,
    /// Threads in it or about to be.
    in_it: AtomicU32,
}

/// Where the waiting threads sleep, by queue and place: whoever opens a place
/// wakes only the thread whose turn it is (and any that shares its bed, which
/// looks again and goes back).
struct Beds([Bed; 256]);

static BEDS: Beds = Beds([const { Bed { call: AtomicU32::new(0), in_it: AtomicU32::new(0) } }; 256]);

impl Beds {
    fn of(&self, counter: usize, place: u16) -> &Bed {
        // The low bits of the place keep neighbours apart; the queue's address only
        // moves where its places begin.
        let queue = (counter >> 4) ^ (counter >> 12);
        &self.0[queue.wrapping_add(usize::from(place)) % self.0.len()]
    }

    /// Sleeps until the place `mine` of `counter` is woken for, unless it is open already.
    /// `most` (ms) bounds it.
    fn sleep(&self, counter: &AtomicU16, mine: u16, most: u32) {
        let bed = self.of(counter.as_ptr() as usize, mine);
        // In the bed before the counter is read again, both in the one order of `SeqCst`:
        // an opener either sees this thread in it or was seen by the read.
        bed.in_it.fetch_add(1, Ordering::SeqCst);
        let call = bed.call.load(Ordering::SeqCst);
        if counter.load(Ordering::SeqCst) != mine {
            // SAFETY: both addresses are of live 4-byte values; the call only reads them.
            unsafe { WaitOnAddress(bed.call.as_ptr().cast(), (&raw const call).cast(), size_of::<u32>(), most) };
        }
        bed.in_it.fetch_sub(1, Ordering::SeqCst);
    }

    /// Wakes who waits for `place` of `counter`, just opened.
    fn wake(&self, counter: &AtomicU16, place: u16) {
        let bed = self.of(counter.as_ptr() as usize, place);
        if bed.in_it.load(Ordering::SeqCst) != 0 {
            bed.call.fetch_add(1, Ordering::SeqCst);
            // SAFETY: the address of a static.
            unsafe { WakeByAddressAll(bed.call.as_ptr().cast()) };
        }
    }
}

/// Waits that slept, and the longest wait of those (us).
static SLEPT: AtomicU64 = AtomicU64::new(0);
static LONGEST_US: AtomicU64 = AtomicU64::new(0);

/// What a waiting turn does.
#[derive(Debug, PartialEq, Eq)]
enum Pause {
    Spin,
    Yield,
    Sleep,
}

fn pause_for(turn: u32) -> Pause {
    if turn < SPINS {
        Pause::Spin
    } else if turn < SPINS + YIELDS {
        Pause::Yield
    } else {
        Pause::Sleep
    }
}

/// Opens the place after `mine` (`next`) once `mine` is open: `open` tries
/// the exchange, `pause` waits a turn. The turns taken.
fn in_turn(mut open: impl FnMut() -> bool, mut pause: impl FnMut(Pause)) -> u32 {
    let mut turn = 0;
    while !open() {
        pause(pause_for(turn));
        turn = turn.saturating_add(1);
    }
    turn
}

/// In place of the put's wait: `counter` is the queue's second counter,
/// `mine` the place before this thread's and `next` its own.
extern "system" fn open_in_turn(counter: usize, mine: u32, next: u32) {
    // SAFETY: the queue's 16-bit counter the title's `lock cmpxchg` changes (aligned: the
    // title's own `cmpxchg word` there is atomic only so).
    let counter = unsafe { &*(counter as *const AtomicU16) };
    let (mine, next) = (mine as u16, next as u16);
    let began = Instant::now();
    let turns = in_turn(
        || counter.compare_exchange(mine, next, Ordering::SeqCst, Ordering::SeqCst).is_ok(),
        |p| match p {
            Pause::Spin => std::hint::spin_loop(),
            Pause::Yield => std::thread::yield_now(),
            Pause::Sleep => BEDS.sleep(counter, mine, BED_MS),
        },
    );
    BEDS.wake(counter, next);
    if turns > SPINS + YIELDS {
        let us = began.elapsed().as_micros().min(u128::from(u64::MAX)) as u64;
        let n = SLEPT.fetch_add(1, Ordering::Relaxed) + 1;
        let longest = LONGEST_US.fetch_max(us, Ordering::Relaxed).max(us);
        if n.is_power_of_two() {
            tracing::info!(
                "the engine: a thread waited {:.2} ms for its turn in a queue and slept meanwhile ({n} such waits so far, the longest {:.2} ms; said at the \
                 1st, 2nd, 4th... time)",
                us as f64 / 1000.0,
                longest as f64 / 1000.0
            );
        }
    }
}

/// The code called in place of the wait: [`open_in_turn`] with the counter,
/// `di` and `dx`, then `eax` as the title's wait leaves it (`edi`). The put
/// returns right after, so no other register it may change is needed.
fn stub() -> Vec<u8> {
    let mut s = vec![
        0x44, 0x0F, 0xB7, 0xC2, // movzx r8d, dx
        0x0F, 0xB7, 0xD7, // movzx edx, di
        0x48, 0x8D, 0x4E, 0x14, // lea rcx, [rsi+14h]
        0x48, 0x83, 0xEC, 0x28, // sub rsp, 28h
        0x48, 0xB8, // mov rax, open_in_turn
    ];
    s.extend_from_slice(&(open_in_turn as *const () as u64).to_le_bytes());
    s.extend_from_slice(&[
        0xFF, 0xD0, // call rax
        0x48, 0x83, 0xC4, 0x28, // add rsp, 28h
        0x89, 0xF8, // mov eax, edi
        0xC3, // ret
    ]);
    s
}

/// Puts the call in place of the wait. Where the code is not what was read, it stays the engine's.
///
/// # Safety
/// The program of this build is mapped at `base`, and nothing of it runs yet.
pub(super) unsafe fn install(base: usize) {
    for (at, bytes) in [(PUT, &PUT_ENTRY[..]), (FULL_TEST, &FULL_TEST_BYTES[..]), (WAIT + WAIT_BYTES.len(), &EPILOGUE[..])] {
        // SAFETY: by contract; read only.
        let found = unsafe { std::slice::from_raw_parts((base + at) as *const u8, bytes.len()) };
        if found != bytes {
            tracing::warn!("the engine: at +{at:#x} is {found:02x?}; its queues' turns stay as they are");
            return;
        }
    }
    // SAFETY: by contract. Ten bytes, whole instructions that are entered only at the first; they are compared.
    match unsafe { larp_loader::call_stub(base + WAIT, &WAIT_BYTES, &stub()) } {
        Ok(()) => tracing::info!("the engine: who waits for a turn in one of its queues gives way"),
        Err(why) => tracing::warn!("the engine: its queues' turns stay as they are: {why}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wait_spins_then_yields_then_sleeps() {
        assert_eq!(pause_for(0), Pause::Spin);
        assert_eq!(pause_for(SPINS - 1), Pause::Spin);
        assert_eq!(pause_for(SPINS), Pause::Yield);
        assert_eq!(pause_for(SPINS + YIELDS - 1), Pause::Yield);
        assert_eq!(pause_for(SPINS + YIELDS), Pause::Sleep);
        let mut tries = 0;
        let mut pauses = Vec::new();
        assert_eq!(in_turn(|| { tries += 1; tries == 3 }, |p| pauses.push(p)), 2);
        assert_eq!(pauses, [Pause::Spin, Pause::Spin]);
        assert_eq!(in_turn(|| true, |_| panic!("no wait")), 0);
    }

    #[test]
    fn the_places_open_in_order_whatever_threads_put() {
        // Eight threads, each taking places with one counter and opening them
        // with the other through the replacement, as the title's put does.
        let taken = AtomicU16::new(0);
        let open = AtomicU16::new(0);
        std::thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(|| {
                    for _ in 0..500 {
                        let mine = taken.fetch_add(1, Ordering::SeqCst);
                        open_in_turn(&open as *const AtomicU16 as usize, u32::from(mine), u32::from(mine.wrapping_add(1)));
                    }
                });
            }
        });
        assert_eq!(open.load(Ordering::SeqCst), 4000);
    }

    #[test]
    fn a_sleeper_is_woken_by_the_opening_and_not_by_the_clock() {
        // Eight threads in a chain, each asleep until the one before opens its place,
        // with a bound of a minute: only the waking can end it sooner.
        const MOST_MS: u32 = 60_000;
        let beds = Beds([const { Bed { call: AtomicU32::new(0), in_it: AtomicU32::new(0) } }; 256]);
        let counter = AtomicU16::new(u16::MAX);
        let began = Instant::now();
        std::thread::scope(|s| {
            for mine in 0..8u16 {
                let (beds, counter) = (&beds, &counter);
                s.spawn(move || {
                    while counter.compare_exchange(mine, mine + 1, Ordering::SeqCst, Ordering::SeqCst).is_err() {
                        beds.sleep(counter, mine, MOST_MS);
                    }
                    beds.wake(counter, mine + 1);
                });
            }
            while beds.0.iter().map(|b| b.in_it.load(Ordering::SeqCst)).sum::<u32>() < 8 {
                std::thread::yield_now();
            }
            counter.store(0, Ordering::SeqCst);
            beds.wake(&counter, 0);
        });
        assert_eq!(counter.load(Ordering::SeqCst), 8);
        assert!(began.elapsed().as_millis() < u128::from(MOST_MS) / 2, "{:?}", began.elapsed());
        assert!(beds.0.iter().all(|b| b.in_it.load(Ordering::SeqCst) == 0));
    }

    #[test]
    fn the_stub_passes_the_counter_and_both_places() {
        let s = stub();
        assert!(s.len() <= 48, "{}", s.len());
        assert_eq!(u64::from_le_bytes(s[17..25].try_into().unwrap()), open_in_turn as *const () as u64);
        assert_eq!(&s[s.len() - 3..], &[0x89, 0xF8, 0xC3]);
        // The loop's jne goes back to the wait's first byte.
        assert_eq!((WAIT + WAIT_BYTES.len()).wrapping_add_signed(isize::from(WAIT_BYTES[9] as i8)), WAIT);
        // The full test jumps over its int3 to the wait.
        assert_eq!(FULL_TEST + FULL_TEST_BYTES.len(), WAIT);
    }
}
