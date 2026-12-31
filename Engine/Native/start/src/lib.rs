//! Leila's native engine, for `leila.exe` (`leila run <game> --execute --native`): makes the engine's files from the player's own game.
//!
//! The way they are made is Tequila 0.7.1's (recompdev), from Hustler (CoinTosser), Darner (TrustNo1) and LarpSandwich Native (MochaMishu),
//! all GPL-3.0-or-later.

mod native;

pub use native::Start;

use std::path::Path;

/// What Tequila v1.0.0 draws beyond the console's distances. It costs time and memory, so here it is only for those who ask.
const ONLY_WHEN_ASKED: [&str; 11] = [
    "LARP_TREE_REACH", "LARP_TREE_DISTANCE", "LARP_TREE_FADE", "LARP_TREE_FAR_FADE", "LARP_TREE_CHANGE", "LARP_LOD_GRADIENT", "LARP_FADE_IN",
    "LARP_TEXTURE_DISTANCE", "LARP_TEXTURES_AT_SPEED", "LARP_MODEL_DETAIL", "LARP_PEOPLE_DETAIL",
];

/// The engine reads `LARP_...`; Leila's own names (`LEILA_...`) go before those.
fn take_our_names() {
    let ours: Vec<_> = std::env::vars_os().filter_map(|(name, value)| Some((format!("LARP_{}", name.to_str()?.strip_prefix("LEILA_")?), value))).collect();
    // SAFETY: the process' first thread, before any other.
    ours.into_iter().for_each(|(name, value)| unsafe { std::env::set_var(name, value) });
    // SAFETY: as above.
    ONLY_WHEN_ASKED.into_iter().filter(|name| std::env::var_os(name).is_none()).for_each(|name| unsafe { std::env::set_var(name, "0") });
}

/// What a native start has done in a process of its own (`leila native-...`, not for players): its exit code. `None`: this process is something else.
/// For the first lines of `main`, while there is one thread.
pub fn helper() -> Option<i32> {
    if !std::env::args_os().nth(1)?.to_str()?.starts_with("native-") {
        return None;
    }
    take_our_names();
    native::helper()
}

/// Has everything made that the native engine needs, and says what is to be started. For a process that has one thread yet.
pub fn start(game: &Path) -> Start {
    take_our_names();
    native::start(game)
}
