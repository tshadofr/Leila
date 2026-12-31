//! What the native engine needs before Leila can start the game with it: made from the player's own copy of the game, once. From Tequila 0.7.1
//! (`apps/larp/src/native.rs`), which has it from Darner (`apps/darner/src/native.rs`) and Hustler, all GPL-3.0-or-later.
//!
//! All of it lies in the folder `native` beside this program; nothing is ever written among the game's files:
//!
//! - `render.pack` is made there once from the game's files ([`making`]);
//! - `render.pipelines`, the list of the engine's pipelines, is no part of the game's files: only the game having run says it. It is made of what
//!   Leila saw the engine create here ([`list`]);
//! - what this card's driver makes of the pipelines goes into the cache folder before the first play ([`prepare`]).

mod bound;
mod card;
mod list;
mod making;
mod parts;
mod prepare;
mod programs;
mod rr;
mod window;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};

use window::{Look, Outcome};

/// The build of the game `native/` is for: the BLAKE3 of its executable (`native/`'s `title::BUILD`).
const BUILD: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
/// So much of a disk is left alone unless the player says otherwise ([`spare`]).
const SPARE: u64 = 4 << 30;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// What is to be started now.
pub enum Start {
    /// The game with the native engine: all it needs is there.
    Native,
    /// The normal engine. (Why was said.)
    Normal,
    /// Nothing: the player closed the window.
    Nothing,
}

static MAKING: Look = Look {
    title: "Preparing the game",
    about: "Made once from your own game files. It all stays on this PC.",
    play: "Normal engine",
    play_about: "Normal engine keeps what is made and starts the usual Leila this time.",
};
/// The same where no list of pipelines is there yet.
static MAKING_FIRST: Look = Look {
    title: "Preparing the game",
    about: "Made once from your own game files. This first session may stutter; later ones less.",
    play: "Normal engine",
    play_about: "Normal engine keeps what is made and starts the usual Leila this time.",
};
/// The same where a file of an earlier build is there, which will do.
static UPDATING: Look = Look {
    title: "Preparing the game",
    about: "The game's shaders here were made by another build. This one makes its own.",
    play: "Play now",
    play_about: "Play now keeps what is made and uses the old shaders; the next start goes on.",
};
static PREPARING: Look = Look {
    title: "Preparing the game",
    about: "Built once, so the game does not stop to make them while you play.",
    play: "Play now",
    play_about: "Play now keeps what is built; the next start goes on.",
};

/// Has everything made that is missing, with a window that says how far it is.
pub(crate) fn start(game: &Path) -> Start {
    choose(game).unwrap_or_else(|why| {
        println!("native         not used: {why:#}");
        Start::Normal
    })
}

/// The title's settings in Leila's data folder, one file for both engines.
fn settings_path(config: &larp_core::Config) -> PathBuf {
    config.data_dir.join("7952987A").join("settings.ini")
}

fn set(variable: &str, value: impl AsRef<std::ffi::OsStr>) {
    // SAFETY: only this thread runs yet that reads or writes the environment.
    unsafe { std::env::set_var(variable, value) };
}

fn choose(game: &Path) -> Result<Start> {
    let program = std::env::current_exe()?;
    let beside = program.parent().context("the folder of leila.exe")?;
    let folder = beside.join("native");
    let config = larp_core::Config::load()?;
    let settings = settings_path(&config);
    let menu = settings.with_file_name("menu_style.ini");
    let asked = |variable: &str, file: &Path, key: &str| std::env::var(variable).ok().filter(|v| !v.trim().is_empty()).or_else(|| kept(file, key));
    let threads = threads(asked("LARP_PRELOAD_JOBS", &menu, "preload_workers").as_deref());
    let cvv = is_on(asked("LARP_CVV", &settings, "nvapi_cvv").as_deref());
    // The programs are made for the card that will draw, so whoever asks one has to ask the player's.
    if let Some(card) = asked("LARP_ADAPTER", &menu, "adapter") {
        set("LARP_ADAPTER", card);
    }
    around(game.parent().context("the game's folder")?, beside, &config);
    let build = blake3::hash(&std::fs::read(game).with_context(|| format!("reading {}", game.display()))?).to_hex();
    if build.as_str() != BUILD {
        bail!("this is another version of the game than the native engine is for (its BLAKE3 is {build})");
    }
    let card = card::ask(cvv)?;
    println!("native         {card}");
    // (Its programs are made for one kind of card, and again when another is put in.)
    let made_for = format!("{build} {}", card::kind(&card));
    let by = made_by(card::kind(&card));
    let source = making::Source { build: &made_for, by: &by };
    let logs = settings.with_file_name("logs");
    std::fs::create_dir_all(&logs).with_context(|| format!("making {}", logs.display()))?;
    let job = prepare::Job { program: program.clone(), threads, log: Some(logs.join("leila-pipelines.log")), card, cache: config.cache_dir.clone() };
    std::fs::create_dir_all(&folder).with_context(|| format!("making {}", folder.display()))?;
    make_list(&folder, game, &list::lists_in(&config.cache_dir.join("pipelines")));
    let steps = match make(game, &folder, &source, &job)? {
        Next::On(made) => made,
        Next::Skip => {
            window::clear_embed();
            println!("native         the player wants the normal engine");
            return Ok(Start::Normal);
        }
        Next::Quit => {
            window::clear_embed();
            return Ok(Start::Nothing);
        }
    };
    if job.is_done() {
        return Ok(Start::Native);
    }
    // (Before a first session only what needs no list is made.)
    if !job.has_list() {
        println!("native         no list of the game's pipelines yet: those of compute are made before play, the rest at the next start; this first session may stutter");
    }
    if let Some(why) = job.no_room() {
        println!("native         pipelines are not made before play: {why}");
    } else {
        match window::show(job.command("native-prepare")?, &PREPARING, (steps, 0)) {
            Outcome::Finished(Ok(ended)) if ended.success() => {}
            Outcome::Finished(ended) => println!("native         not every pipeline was made before play: {}", failed(ended)),
            Outcome::PlayNow => {}
            Outcome::Quit => {
                window::clear_embed();
                return Ok(Start::Nothing);
            }
        }
    }
    if std::env::var_os("LARP_PC_RENDER_PREPARE").is_none() {
        // (The renderer would open the same window once more.)
        set("LARP_PC_RENDER_PREPARE", "0");
    }
    Ok(Start::Native)
}

/// Where everything is, for the renderer and whatever this process starts: the folders Leila found, by whichever way.
fn around(title: &Path, beside: &Path, config: &larp_core::Config) {
    set("LARP_GAME_DIR", title);
    set("LARP_DATA_DIR", &config.data_dir);
    set("LARP_CACHE_DIR", &config.cache_dir);
    // (What the launcher names anyway; for a start without it.)
    let unset = |variable: &str| std::env::var_os(variable).is_none_or(|value| value.is_empty());
    for (variable, name) in [("LARP_DLSS_PATH", "dlss"), ("LARP_FSR_PATH", "fsr"), ("LARP_XESS_PATH", "xess"), ("LARP_STREAMLINE_DIR", "streamline")] {
        let models = beside.join(name);
        if unset(variable) && models.is_dir() {
            set(variable, models);
        }
    }
    if let Some(preset) = std::env::var("LARP_RR_PRESET").ok().filter(|_| unset("LARP_DLSS_RR_PRESET")) {
        set("LARP_DLSS_RR_PRESET", rr::model(&preset).to_string());
    }
}

/// What a file of `key = value` lines says of a key. The last line counts, as for whoever else reads these files.
fn kept(file: &Path, key: &str) -> Option<String> {
    let text = std::fs::read(file).ok()?;
    let text = String::from_utf8_lossy(&text);
    let lines = text.trim_start_matches('\u{feff}').lines().filter_map(|line| line.split_once('='));
    lines.filter(|(k, _)| k.trim() == key).last().map(|(_, value)| value.trim().to_owned()).filter(|value| !value.is_empty())
}

/// The workers as the program that compiles takes them, for which 1 is all of the processor's threads but two.
fn threads(asked: Option<&str>) -> usize {
    match asked.and_then(|n| n.trim().parse::<usize>().ok()) {
        None | Some(0) => 1,
        Some(n) => n.max(2),
    }
}

fn is_on(said: Option<&str>) -> bool {
    said.is_some_and(|said| matches!(said.trim().to_ascii_lowercase().as_str(), "on" | "1" | "true" | "yes"))
}

/// Whether to go on with the native start.
enum Next {
    /// So many files were made for it now.
    On(usize),
    Skip,
    Quit,
}

/// Has the list of pipelines made from the one this program carries and those of earlier runs. (That it cannot be is no reason for anything: the program
/// does without.)
fn make_list(folder: &Path, game: &Path, from: &[PathBuf]) {
    match making::list(folder, game, from, parts::GIVEN.as_ref()) {
        Ok(None) => {}
        Ok(Some(what)) => println!("native         made {}: {what}", making::LIST),
        Err(why) => println!("native         no list of pipelines: {why:#}"),
    }
}

/// Has the files made that are missing or of another version, in a process of its own, with the window. Those of an earlier build are used where the
/// new ones cannot be made, or the player does not want to wait for them.
fn make(game: &Path, folder: &Path, source: &making::Source, job: &prepare::Job) -> Result<Next> {
    let missing = making::missing(folder, source, &making::STEPS);
    if missing.is_empty() {
        return Ok(Next::On(0));
    }
    let will_do = making::will_do(folder, source, &making::STEPS);
    let names = missing.iter().map(|step| step.file).collect::<Vec<_>>().join(", ");
    if let Err(why) = making::can(folder, source, &missing) {
        if !will_do {
            return Err(why);
        }
        println!("native         {names}: that of an earlier build stays in use: {why:#}");
        return Ok(Next::On(0));
    }
    println!("native         made from the game's files now{}: {names}", if will_do { ", for it is of an earlier build" } else { "" });
    let mut other = Command::new(std::env::current_exe()?);
    other.arg("native-make").args([game, folder]).args([source.build, source.by]);
    let look = if will_do {
        &UPDATING
    } else if job.has_list() {
        &MAKING
    } else {
        &MAKING_FIRST
    };
    // (The pipelines come behind it: they are of the new files.)
    Ok(match window::show(other, look, (0, usize::from(job.no_room().is_none()))) {
        Outcome::Finished(Ok(ended)) if ended.success() => Next::On(missing.len()),
        Outcome::Finished(ended) if will_do => {
            println!("native         {names}: that of an earlier build stays in use: {}", failed(ended));
            Next::On(0)
        }
        Outcome::Finished(ended) => bail!("the files were not made: {}", failed(ended)),
        Outcome::PlayNow if will_do => Next::On(0),
        Outcome::PlayNow => Next::Skip,
        Outcome::Quit => Next::Quit,
    })
}

/// The maker of the game's files that this program carries, for [`making::Source`], in a process of its own ([`programs::by`]). Empty where it does not
/// say: then no file is made again for its sake.
fn made_by(card: &str) -> String {
    use std::os::windows::process::CommandExt;
    let said = std::env::current_exe().and_then(|own| {
        Command::new(own).args(["native-by", card]).env_remove("LARP_LOG_FILE").stdin(Stdio::null()).creation_flags(CREATE_NO_WINDOW).output()
    });
    said.ok().and_then(|said| read_by(&String::from_utf8_lossy(&said.stdout))).unwrap_or_default()
}

const MADE_BY: &str = "made by: ";

fn read_by(said: &str) -> Option<String> {
    let by = said.lines().find_map(|line| line.strip_prefix(MADE_BY))?.trim();
    (by.len() == 16 && by.bytes().all(|b| b.is_ascii_hexdigit())).then(|| by.to_owned())
}

/// Why the work the window showed last is not done.
fn failed(ended: std::io::Result<std::process::ExitStatus>) -> String {
    window::why().unwrap_or_else(|| ended.map_or_else(|e| e.to_string(), |ended| ended.to_string()))
}

/// What a start has done in a process of its own (`leila native-...`, not for players): its exit code. `None`: this process is something else.
pub(crate) fn helper() -> Option<i32> {
    let mut given = std::env::args_os().skip(1);
    let what = given.next()?;
    let what = what.to_str().filter(|what| what.starts_with("native-"))?.to_owned();
    let given: Vec<PathBuf> = given.map(PathBuf::from).collect();
    larp_core::logging::init();
    let came = match (&*what, &given[..]) {
        ("native-card", []) => {
            println!("{}", card::look());
            Ok(0)
        }
        ("native-by", [card]) => programs::by(&card.to_string_lossy()).map(|by| {
            println!("{MADE_BY}{by}");
            0
        }),
        ("native-make", [game, folder, build, by]) => {
            let source = making::Source { build: &build.to_string_lossy(), by: &by.to_string_lossy() };
            making::all(game, folder, &source, &making::STEPS).map(|()| 0)
        }
        ("native-prepare", job) => prepare::Job::read(job).and_then(|job| job.before_play()),
        _ => return None,
    };
    let code = came.unwrap_or_else(|why| {
        println!("{}{why:#}", window::FAILED);
        1
    });
    larp_core::logging::written();
    Some(code)
}

/// Whole or not at all: under another name first, then in the place of what is there.
fn put(to: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut part = to.as_os_str().to_owned();
    part.push(format!(".{}.part", std::process::id()));
    std::fs::write(&part, bytes).and_then(|()| std::fs::rename(&part, to)).inspect_err(|_| {
        let _ = std::fs::remove_file(&part);
    })
}

/// The bytes free for this user on the disk of a folder that is there.
fn free(folder: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    let wide: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
    let mut bytes = 0;
    // SAFETY: a path with its end, and a number to write to; the other two are not asked for.
    let known = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(wide.as_ptr(), &mut bytes, std::ptr::null_mut(), std::ptr::null_mut())
    };
    (known != 0).then_some(bytes)
}

/// What is left alone of a disk: it is the saves', and the native program leaves as much (`stays` in its `system/saves.rs`). `asked`:
/// `LARP_KEEP_MIN_FREE_MB`, which counts from 2048 on.
fn spare(asked: Option<&str>) -> u64 {
    let asked = asked.and_then(|v| v.trim().parse::<u64>().ok()).and_then(|mb| mb.checked_mul(1 << 20));
    asked.filter(|&bytes| bytes >= 2 << 30).unwrap_or(SPARE)
}

/// Whether so many bytes can be written there, with [`spare`] left. (Where Windows does not say, the writing will.)
fn room_for(folder: &Path, bytes: u64, what: &str) -> Result<()> {
    let needs = bytes.saturating_add(spare(std::env::var("LARP_KEEP_MIN_FREE_MB").ok().as_deref()));
    match free(folder) {
        Some(free) if free < needs => {
            bail!("making {what} needs {} free on the disk of {}, and {} are", gigabytes(needs), folder.display(), gigabytes(free))
        }
        _ => Ok(()),
    }
}

fn gigabytes(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / 1e9)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of a test's own, gone with it.
    pub(super) struct Scratch(pub(super) PathBuf);

    impl Scratch {
        pub(super) fn new(name: &str) -> Scratch {
            let at = std::env::temp_dir().join(format!("leila-native-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&at);
            std::fs::create_dir_all(&at).unwrap();
            Scratch(at)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_key_is_read_as_the_menu_writes_it() {
        let at = Scratch::new("kept");
        let file = at.0.join("menu_style.ini");
        assert_eq!(kept(&file, "engine"), None);
        std::fs::write(&file, "\u{feff}engine = classic\r\nengines = x\r\nempty =\r\nengine=native\r\n").unwrap();
        assert_eq!((kept(&file, "engine").as_deref(), kept(&file, "empty"), kept(&file, "none")), (Some("native"), None, None));
    }

    #[test]
    fn one_worker_is_not_taken_for_all_of_them() {
        assert_eq!([None, Some(""), Some("0"), Some("1"), Some("8")].map(threads), [1, 1, 1, 2, 8]);
        assert_eq!([None, Some("default"), Some("off"), Some("On"), Some("1")].map(is_on), [false, false, false, true, true]);
    }

    #[test]
    fn the_maker_is_one_word_or_nothing() {
        assert_eq!(read_by("INFO something\r\nmade by: 0123456789abcdef\r\n").as_deref(), Some("0123456789abcdef"));
        assert_eq!([read_by(""), read_by("made by: \n"), read_by("made by: 0123 56789abcdef")], [None, None, None]);
        {
            let [one, other] = ["nvidia-32", "amd-64"].map(|card| programs::by(card).unwrap());
            assert_eq!(read_by(&format!("{MADE_BY}{one}")).as_ref(), Some(&one));
            assert!(one != other && one == programs::by("nvidia-32").unwrap() && programs::by("").is_err());
        }
    }
}
