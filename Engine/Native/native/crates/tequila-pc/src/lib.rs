//! The game on a PC.
//!
//! The game's program was built for a console: its engine speaks to that one's graphics chip, memory, files, sound and system. Here is what stands in
//! the place of all these parts, inside the program: PC code that does what the engine asks for with Windows, Direct3D 12 and nothing else. Nothing is
//! translated on the way, and nothing here knows what the console would have done with an answer.
//!
//! * [`start`]: from Windows' first call into our library to the engine's own entry point.
//! * [`render`]: everything that is drawn (`docs/PC_RENDER.md`).
//! * [`system`]: memory, files, saves, the user, the window, threads, the network (`docs/PC_SYSTEM.md`). Input and sound are crates of their own
//!   (`tequila-input`, `tequila-sound`).
//! * [`engine`]: what is changed in the engine itself: mistakes of its own, sizes, and what the settings ask of it. [`settings`]: the player's file.
//!   [`scale`]: the size it draws in.
//! * [`inside`]: the renderer alone, in a program that brings the rest itself (`leila.exe`).
//! * [`panels`]: figures and the settings' menu over the picture.
//!   `achievements`: the game's, kept on this PC. `screenshot`: the key for one.
//! * [`trainer`]: options that change the play, by the title's own script functions ([`scripthook`]).
//! * [`scene`]: scripted scenes for tests. [`mods`]: libraries of others beside the program.
//!
//!
//! [`title`] names the build all addresses are of; [`d3d`] is what every caller of Direct3D shares.
mod achievements;
mod advice;
// Leila's own menu of F4 and what does its work, from the normal engine's files: one source for both.
extern crate larp_pe as leila_pe;
#[path = "../../../../../Source/Loader/src/Gameplay/leila_actions/leila_actions.rs"]
#[allow(dead_code, unsafe_op_in_unsafe_fn, clippy::all)]
mod leila_actions;
#[path = "../../../../../Source/App/src/Commands/mod_menu.rs"]
mod leila_menu;
mod leila_menu_parts {
    pub(super) use crate::{leila_actions, modmenu};
}
#[path = "../../../../../Source/Graphics/src/Interface/modmenu/mod.rs"]
#[allow(dead_code, unsafe_op_in_unsafe_fn, clippy::all)]
mod modmenu;
mod overlay;
pub mod d3d;
pub mod engine;
mod impulse;
pub mod inside;
pub mod mods;
pub mod panels;
pub mod player;
pub mod reno4;
pub mod render;
pub mod rows;
pub mod scale;
pub mod scene;
mod screenshot;
mod scripthook;
mod session;
pub mod settings;
pub mod start;
pub mod system;
pub mod title;
// (Its rows are for the menu to call.)
#[allow(dead_code)]
pub(crate) mod trainer;
