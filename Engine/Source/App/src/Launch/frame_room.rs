use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use crate::title_block::{self, Part};

const LAYOUT: usize = 0xCC_8170;
const LAYOUT_ENTRY: [u8; 6] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55];
const SHARE_AT: usize = 0x14;

const TITLES_KIB: u32 = 12_416;
const MIB: u32 = 24;
const MOST_MIB: u32 = 64;
const ALIGN_KIB: u32 = 64;
const SMALL_WINDOW_MIB: u32 = 14;

static LAYOUT_BEFORE: AtomicUsize = AtomicUsize::new(0);
static BY_HAND: AtomicBool = AtomicBool::new(false);

fn grown(mib: u32) -> u64 {
    match (mib.min(MOST_MIB) * 1024).saturating_sub(TITLES_KIB) {
        0 => 0,
        more => u64::from(more) * 2048 + u64::from(ALIGN_KIB) * 1024,
    }
}

fn fitting(wanted: u64, by_hand: bool, small_window: impl FnOnce() -> bool) -> u64 {
    let most = grown(SMALL_WINDOW_MIB);
    if wanted > most && !by_hand && small_window() { most } else { wanted }
}

pub(crate) fn fits(wanted: u64) -> u64 {
    let now = fitting(wanted, BY_HAND.load(Ordering::Acquire), leila_gpu::small_card_window);
    if now != wanted {
        tracing::info!("frame heap: {SMALL_WINDOW_MIB} MiB for a turn, so that the graphics heap fits the card's window (no Resizable BAR)");
    }
    now
}

pub(crate) fn grew() -> usize {
    title_block::grew(Part::Frames) as usize
}

fn asked(value: Option<&str>) -> u64 {
    let mib = match value.map(str::trim).filter(|v| !v.is_empty()) {
        None => MIB,
        Some("off" | "false" | "no") => 0,
        Some(text) => text.parse().unwrap_or_else(|_| {
            tracing::warn!("frame heap: LEILA_FRAMEHEAP_MIB={text} is not a number; using {MIB}");
            MIB
        }),
    };
    grown(mib)
}

fn share(was: u32, grew: u64) -> u32 {
    let most = MOST_MIB * 1024;
    let more = (grew.saturating_sub(u64::from(ALIGN_KIB) * 1024) / 2048).min(u64::from(most)) as u32;
    if was == 0 || was >= most || more == 0 {
        return was;
    }
    let now = (was + more).min(most);
    (now - now % ALIGN_KIB).max(was)
}

extern "system" fn layout(sizes: usize, a: usize, b: i32) -> u64 {
    let title: extern "system" fn(usize, usize, i32) -> u64 = unsafe { std::mem::transmute(LAYOUT_BEFORE.load(Ordering::Acquire)) };
    if sizes != 0 {
        let at = (sizes + SHARE_AT) as *mut u32;
        let was = unsafe { at.read() };
        let now = share(was, title_block::grew(Part::Frames));
        if now != was {
            unsafe { at.write(now) };
            tracing::info!("frame heap: {now} KiB for a turn, the title's {was}");
        }
    }
    title(sizes, a, b)
}

pub fn install(hash: &str, base: usize) {
    let set = std::env::var("LEILA_FRAMEHEAP_MIB").ok();
    BY_HAND.store(set.as_deref().is_some_and(|v| !v.trim().is_empty()), Ordering::Release);
    let more = asked(set.as_deref());
    if more == 0 || leila_game::hooks::hooks(hash).is_none_or(|h| h.record_room.is_none()) {
        return;
    }
    if !unsafe { title_block::known(base) } {
        return;
    }
    let placed = unsafe {
        leila_loader::detour(base + LAYOUT, &LAYOUT_ENTRY, &[], layout as *const () as usize, &LAYOUT_BEFORE).and_then(|()| title_block::hook(base))
    };
    match placed {
        Ok(()) => title_block::want(Part::Frames, more),
        Err(e) => tracing::warn!("frame heap: the title's size kept ({e})"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_window_gets_what_fits_and_a_size_by_hand_stays() {
        let (all, small) = (asked(None), asked(Some("14")));
        assert_eq!([fitting(all, false, || true), fitting(all, false, || false), fitting(all, true, || true)], [small, all, all]);
        assert_eq!([fitting(0, false, || true), fitting(small, false, || unreachable!())], [0, small]);
        assert!(small > 0 && share(TITLES_KIB, small) == 14 * 1024);
    }

    #[test]
    fn a_turn_grows_by_what_the_block_did() {
        assert_eq!(asked(None), u64::from(24 * 1024 - TITLES_KIB) * 2048 + 65_536);
        assert_eq!([asked(Some("0")), asked(Some("off")), asked(Some("12"))], [0; 3]);
        assert_eq!((asked(Some("x")), asked(Some("900"))), (asked(None), asked(Some("64"))));
        assert_eq!(share(TITLES_KIB, asked(None)), 24 * 1024);
        assert_eq!([share(TITLES_KIB, 0), share(0, asked(None)), share(70_000, asked(None))], [TITLES_KIB, 0, 70_000]);
        assert_eq!(share(60_000, asked(None)), 64 * 1024);
    }
}
