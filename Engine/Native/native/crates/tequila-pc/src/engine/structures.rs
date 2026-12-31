//! The engine has a fifth level of its ray tracing structures above Ultra (`bvh_quality` 4): detailed models are kept to 16, 32 and 64 metres and not to
//! 6, 12 and 24, and smaller things that move are in them. But it gives the memory of Ultra (700 MB) to level 3 alone, and to level 4 less. `je` becomes
//! `jae`, and level 4 has what level 3 has.
//!
//! From Water by Champagne (b7b313b8, `engine/structures.rs`, GPL-3.0-or-later).

/// `cmp ecx, 3; je +0x3e; test ecx, ecx` in the function at `+0x325e740`.
const SITE: usize = 0x325_E744;
const STOCK: [u8; 7] = [0x83, 0xF9, 0x03, 0x74, 0x3E, 0x85, 0xC9];
const OURS: [u8; 7] = [0x83, 0xF9, 0x03, 0x73, 0x3E, 0x85, 0xC9];

/// # Safety
/// As [`super::install`].
pub(super) unsafe fn install(base: usize) -> Result<(), String> {
    // SAFETY: by contract.
    unsafe { super::change(base, SITE, &STOCK, &OURS, "the memory of the ray tracing structures") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_jump_changes() {
        let differ: Vec<_> = (0..STOCK.len()).filter(|&i| STOCK[i] != OURS[i]).collect();
        assert_eq!(differ, [3]);
        assert_eq!((STOCK[3], OURS[3]), (0x74, 0x73));
    }
}
