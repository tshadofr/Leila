//! The renderer alone, in a program that loads the game itself and has the rest of it: files, saves, sound, pads, menus (`leila.exe`).
//!
//! The game's program is mapped there by that one's loader, at the addresses all of ours count from. What is put into it here is what draws, the memory
//! and the reading of what is streamed that it draws from, the window its pictures go to, and what of the engine all this counts on. Nothing of
//! [`crate::start`]'s runs.
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use larp_pe::ImageInfo;

use crate::panels::Pane;
use crate::{achievements, advice, engine, panels, player, render, rows, scale, settings, system, title};

/// What the program around us says and does.
pub struct Host {
    /// The game's folder, and one for what it needs only for a while.
    pub game: PathBuf,
    pub temporary: PathBuf,
    /// The player's settings.
    pub settings: PathBuf,
    /// Options with another name in that file and in [`set`]: ours, and that one.
    pub renamed: &'static [(&'static str, &'static str)],
    pub places: render::Places,
    /// Where textures are kept as they are once unpacked, and how many bytes of them.
    pub unpacked: Option<(PathBuf, u64)>,
    /// How many bytes of the world the game should aim to have in memory; nothing: as many as it wants to.
    pub stream_budget: Option<u64>,
    /// The place of the program's thread-local data in a thread's array.
    pub tls: Option<u32>,
    /// The libraries that came with the game and are mapped: where, and what they are.
    pub libraries: Vec<(usize, ImageInfo)>,
    /// The game's window is there. (On its thread.)
    pub window_made: fn(*mut c_void),
    /// The player wants the game to end; what is to stop when the card is lost.
    pub end: fn(&'static str),
    pub stop: fn(),
    /// What lies over a picture of this size. (With every picture, on the thread that shows it.)
    pub over: fn([u32; 2]) -> Vec<Arc<Pane>>,
    /// How large the figures of how the game runs are to be: 0 none, 1 few, 2 all.
    pub figures: fn() -> u32,
}

static HOST: OnceLock<Host> = OnceLock::new();

/// The program around us, if this is not the game's own.
pub(crate) fn host() -> Option<&'static Host> {
    HOST.get()
}

/// What of the game a library of it is, for [`Host::libraries`].
pub fn described(file: &[u8]) -> Result<ImageInfo, String> {
    ImageInfo::parse(file).map_err(|e| e.to_string())
}

/// Where the renderer's files are: the pack in the folder `native` beside this program (or where `LARP_PC_RENDER_PACK` says), what the driver made of it
/// in the folder for what can be made again.
pub fn places(cache: &Path) -> Result<render::Places, String> {
    let named = std::env::var_os("LARP_PC_RENDER_PACK").filter(|name| !name.is_empty()).map(PathBuf::from);
    let beside = || Some(std::env::current_exe().ok()?.parent()?.join("native").join("render.pack"));
    let programs = named.or_else(beside).ok_or("the program does not know where it is")?;
    let pipelines = cache.join("pipelines");
    std::fs::create_dir_all(&pipelines).map_err(|e| format!("{}: {e}", pipelines.display()))?;
    Ok(render::Places { programs, pipelines })
}

/// Only the guards of the engine's pools, for a game this renderer does not draw.
///
/// # Safety
/// As [`install`].
pub unsafe fn pools(base: usize) {
    // SAFETY: by contract.
    unsafe { engine::pools(base) };
}

/// Whether this process is only to have pipelines compiled, and how that went.
pub fn compiles(cache: &Path) -> Option<Result<(), String>> {
    let threads = render::only_compiles()?;
    larp_core::logging::init();
    let went = places(cache).and_then(|places| render::card().and_then(|()| render::compile_everything(&places, threads)));
    if let Err(why) = &went {
        tracing::error!("the pipelines were not made: {why}");
    }
    larp_core::logging::written();
    Some(went)
}

/// A setting gets another value, as the file would name it, until the game ends.
pub fn set(key: &str, value: &str) -> Result<(), String> {
    settings::try_out(our_name(host().map_or(&[], |host| host.renamed), key), value)
}

/// What the option is called here whose name around us is `key`.
pub(crate) fn our_name<'a>(renamed: &[(&'a str, &str)], key: &'a str) -> &'a str {
    renamed.iter().find(|(_, theirs)| *theirs == key).map_or(key, |(ours, _)| ours)
}

/// Whether `value` is one that the option called `key` here can have.
pub fn takes(key: &str, value: &str) -> bool {
    settings::named(key, value).is_ok()
}

/// What is held on pads and keys, in the bits of the menus, and by which pad if by one (whether that is a PlayStation's). True: it is for the page of
/// the achievements, not for the game.
pub fn page_input(held: u32, pad: Option<bool>) -> bool {
    panels::page_input(held, pad)
}

/// The same of a strength of DLSS 5: `intensity`, `structure`, `tone`, `skin`, `model` or `automask`.
pub fn neural(what: &str, value: &str) -> Result<(), String> {
    render::neural::change(what, value)
}

/// Puts the renderer in the place of the console's. An error says what is in the way: then the program must not be begun.
///
/// # Safety
/// `base` is where the program is mapped whose file is `program`, with its slots filled; none of it runs yet, and nobody else changes it now. The file's
/// BLAKE3 is [`title::BUILD`].
pub unsafe fn install(base: usize, program: &[u8], host: Host) -> Result<(), String> {
    let info = described(program)?;
    if let Some(index) = host.tls {
        larp_loader::title_tls_is(index);
    }
    let host = HOST.get_or_init(|| host);
    larp_loader::answer_watched_places();
    settings::load(host.settings.clone());
    rows::begins(base, info.size_of_image as usize, &host.settings.with_file_name("menu_style.ini"));
    larp_core::i18n::initialize(None);
    tequila_overlay::overlay::set_translator(larp_core::i18n::lookup);
    panels::load(host.settings.clone());
    render::begins_again(&host.places);
    // (Before all else: later changes go by the arrays it moves.)
    engine::threads::recording_threads(base);
    render::card()?;
    let hooks = engine::places()?;
    // SAFETY: by contract; the order is that of `start`.
    unsafe {
        tequila_input::only_reads(base);
        scale::install(base)?;
        render::upscaler::install(base, hooks, settings::upscaler_kept())?;
        render::reflex::install(base, hooks);
        engine::install(base)?;
        engine::install_weather(base)?;
        render::watch_scene_bars(base);
        settings::install(base)?;
        render::install(base, &host.places)?;
        panels::install();
        advice::begins();
        achievements::install(base, &host.settings.with_file_name("storage"));
        achievements::pause::install(base, info.size_of_image as usize);
        player::photos::install(base);
        system::install_inside(base, &info, host)?;
        engine::finish_inside(base, &info);
    }
    let on = larp_loader::answer_gone_objects(base);
    tracing::info!("the native renderer is in place for build {}; a script's call on an object that is gone is {}", &title::BUILD[..8], if on { "answered" } else { "left to crash" });
    Ok(())
}
