//! Panels of ours over the picture (`docs/PC_RENDER.md`, "Panels"): how the game runs (F3, F9: [`overlay`]) and the player's settings (F1, or F10).
//!
//! Tequila's own are in [`tequila`]: F9, F10, F11. The others here come with the imported menu ([`f1`]), and only if that is asked for, but for notices
//! and the achievements' page.
//!
//! A thread of its own has them. The thread hears the keys from the window, reads the pads, does what the
//! player wants, and paints a panel anew when something on it has changed. The renderer asks with every picture what lies over it: a look at one number as long as nothing does.
pub(crate) mod awards;
mod awards_glyphs;
pub(crate) mod building;
pub(crate) mod f1;
pub(crate) use f1::set_by_rows;
mod figures;
pub(crate) mod leave;
mod limits;
mod load;
mod notice;
mod overlay;
mod page;
mod paint;
pub(crate) mod tequila;
pub(crate) mod trophy;
pub(crate) mod waiting;

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering::*};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use tequila_input::{Asked, mnk, pad};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{MAPVK_VSC_TO_VK_EX, MapVirtualKeyW};
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetClientRect, HTCLIENT, IDC_ARROW, LoadCursorW, SetCursor, WM_CHAR, WM_KEYDOWN, WM_KEYUP, WM_KILLFOCUS, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_MOUSEWHEEL, WM_RBUTTONDBLCLK, WM_RBUTTONDOWN, WM_SETCURSOR, WM_SYSCHAR, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

use crate::{modmenu, render, rows, screenshot, settings};
use crate::achievements::page::{self as awards_page, Go};
use figures::Figures;
use load::Load;
use notice::Notices;
pub(crate) use notice::{brief, show as notice};
use page::Page;

/// A panel as it lies over a picture.
pub struct Pane {
    /// Its upper left corner in the picture.
    pub at: [u32; 2],
    pub size: [u32; 2],
    /// Row by row: blue in the lowest byte, green, red, and how much it covers. The colours are multiplied by that.
    pub texels: Vec<u32>,
}

/// A picture's pixel (display values, not multiplied) as [`Pane::texels`] has it.
pub fn texel([r, g, b, a]: [u8; 4]) -> u32 {
    let part = |c: u8| (u32::from(c) * u32::from(a) + 127) / 255;
    u32::from(a) << 24 | part(r) << 16 | part(g) << 8 | part(b)
}

/// The menu is open, or what closed it is still held.
static OPEN: AtomicBool = AtomicBool::new(false);
/// F4's menu was open and what closed it is still held: that press is not the game's.
static F4_HELD: AtomicBool = AtomicBool::new(false);
/// How much there is of the figures: none, Leila's small card, the large one, F3's table ([`overlay::TABLE`]).
static FIGURES: AtomicU8 = AtomicU8::new(0);
/// The key that goes through the sizes of the figures, by Windows' number for it (0: none), and whether F7 changes the camera: `overlay_key` and
/// `first_person_key` in the settings.
static OVERLAY_KEY: AtomicU8 = AtomicU8::new(USUAL_OVERLAY_KEY);
const USUAL_OVERLAY_KEY: u8 = 0x78;
static FIRST_PERSON_KEY: AtomicBool = AtomicBool::new(true);
/// The size of the pictures the panels lie over: width, height.
static PICTURE: AtomicU64 = AtomicU64::new(0);
/// Something lies over them.
static ANY: AtomicBool = AtomicBool::new(false);
static PANES: Mutex<Vec<Arc<Pane>>> = Mutex::new(Vec::new());
static THREAD: OnceLock<Sender<Event>> = OnceLock::new();

/// What the thread hears of.
enum Event {
    /// The menu was opened or closed, there are more or fewer figures, or the picture has another size.
    Changed,
    /// A key went down or up.
    Key { vk: u8, down: bool },
    /// A pad asks for the menu, or to have it closed.
    Menu,
    /// The window is no longer in front: no key is held any more as far as it hears.
    Away,
    /// The achievements' page is to be looked at again.
    Page,
    /// A mouse button went down while Tequila's menu is open.
    Click(tequila::Click),
}

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

fn tell(event: Event) {
    if let Some(thread) = THREAD.get() {
        let _ = thread.send(event);
    }
}

/// Something that a panel shows was turned on or off elsewhere.
pub(crate) fn changed() {
    tell(Event::Changed);
}

/// Begins the thread that has the panels. Without it there are none, and the game runs as well.
pub fn install() {
    let (say, heard) = channel();
    match std::thread::Builder::new().name("pc-panels".into()).spawn(move || Panels::default().run(&heard)) {
        Ok(_) => _ = THREAD.set(say),
        Err(e) => tracing::warn!("panels: there are none: {e}"),
    }
    if tequila::others() {
        FIGURES.store(overlay::leila::at_start(&std::env::var("LARP_PERF_OVERLAY").unwrap_or_default()), Relaxed);
        // (Tequila's own read the same variable, and are not for this menu.)
        tequila::show_figures(0);
    }
    if tequila::others() && (FIGURES.load(Relaxed) != 0 || rows::limits() || rows::fps_line()) {
        tell(Event::Changed);
    }
}

/// What this PC is, in a line for the log.
pub(crate) fn pc() -> String {
    let mut memory = windows_sys::Win32::System::SystemInformation::MEMORYSTATUSEX { dwLength: 64, ..Default::default() };
    // SAFETY: a structure of the size it says.
    unsafe { windows_sys::Win32::System::SystemInformation::GlobalMemoryStatusEx(&mut memory) };
    let gib = |bytes: u64| bytes as f64 / f64::from(1 << 30);
    let windows = f1::base::rig::windows_build().map_or("?".into(), |build| build.to_string());
    let (all, free, kept) = (gib(memory.ullTotalPhys), gib(memory.ullAvailPhys), gib(memory.ullTotalPageFile));
    format!("{}; {all:.1} GiB of memory, {free:.1} free, {kept:.1} with the page file; Windows build {windows}", overlay::pc())
}

/// The menu or the achievements' page is open: pads, keys and the mouse are its own.
pub fn open() -> bool {
    OPEN.load(Relaxed) || awards_page::is_open() || f4_open() || F4_HELD.load(Relaxed) || leave::is_open()
}

/// F4's menu is open.
fn f4_open() -> bool {
    modmenu::OPEN.load(Relaxed)
}

/// F4 opens Leila's menu; else it is the frame rate's key.
fn f4_is_the_menu() -> bool {
    modmenu::wanted() && crate::leila_actions::on()
}

/// How large the figures of F9 are: 0 none, 1 few, 2 all.
pub(crate) fn card() -> u32 {
    if tequila::others() { u32::from(FIGURES.load(Relaxed).min(2)) } else { tequila::figures() }
}

/// F9's figures, so large at once.
pub(crate) fn show_card(size: u32) {
    if tequila::others() {
        FIGURES.store((size % 3) as u8, Relaxed);
    } else {
        tequila::show_figures(size);
    }
    tell(Event::Changed);
}

/// As if the player had opened the menu, or closed it.
#[cfg(test)]
pub(crate) fn pretend(open: bool) {
    OPEN.store(open, Relaxed);
}

/// Whether there is anybody to paint panels and to close them again.
pub(crate) fn there_are_any() -> bool {
    THREAD.get().is_some()
}

/// Opens the menu.
pub(crate) fn open_menu() {
    if there_are_any() {
        // (The thread opens it, as for the pad's combination.)
        if !OPEN.load(Relaxed) {
            tell(Event::Menu);
        }
    }
}

/// The achievements' page was opened, or shows something else.
pub(crate) fn page_changed() {
    tell(Event::Page);
}

/// Whether this key is the performance overlay's.
pub(crate) fn is_overlay_key(vk: usize) -> bool {
    vk != 0 && vk == usize::from(OVERLAY_KEY.load(Relaxed))
}

/// Whether F7 is for the camera, and nobody else's.
pub(crate) fn first_person_key() -> bool {
    FIRST_PERSON_KEY.load(Relaxed)
}

/// Whether the overlay's key is for the overlay now: the imported menu keeps F1 to F4, and an open menu every key but those with an F.
fn for_overlay(vk: usize, menu_open: bool, imported: bool) -> bool {
    is_overlay_key(vk) && !(imported && (0x70..=0x73).contains(&vk)) && (!menu_open || (0x70..=0x7B).contains(&vk))
}

fn more_figures() {
    if tequila::others() {
        FIGURES.store(overlay::next_size(FIGURES.load(Relaxed)), Relaxed);
    } else {
        tequila::more_figures();
    }
    tell(Event::Changed);
}

/// Does what the player asked with a pad.
pub(crate) fn asked(what: Asked) {
    match what {
        // (Without the thread nobody would close it again.)
        Asked::Menu if THREAD.get().is_some() => tell(Event::Menu),
        Asked::Figures => more_figures(),
        Asked::FirstPerson => settings::change_first_person(),
        Asked::FirstPersonSession => settings::first_person_session(),
        Asked::Screenshot => screenshot::take(),
        Asked::Trainer(name) if crate::trainer::action_index(name).is_some() => {
            crate::trainer::action_index(name).into_iter().for_each(|i| notice::brief(&crate::trainer::rows::run(i)));
        }
        Asked::Menu | Asked::Trainer(_) => tracing::warn!("panels: {what:?} was asked for, which is not here"),
    }
}

/// What lies over a picture of this size.
pub(crate) fn over(size: [u32; 2]) -> Vec<Arc<Pane>> {
    let host = crate::inside::host();
    if host.is_none() {
        modmenu::presented();
    }
    let picture = u64::from(size[0]) << 32 | u64::from(size[1]);
    if PICTURE.load(Relaxed) != picture {
        PICTURE.store(picture, Relaxed);
        tell(Event::Changed);
    }
    let mut panes = if ANY.load(Acquire) { lock(&PANES).clone() } else { Vec::new() };
    if let Some(host) = host {
        let figures = (host.figures)();
        if figures != card() {
            show_card(figures);
        }
        panes.extend((host.over)(size));
    }
    panes
}

/// The menu reads what the player chose in it. (`settings`: the file they are in, which has been read.)
pub fn load(settings: std::path::PathBuf) {
    f1::load(settings);
}

/// A message for the game's window. True: it was for a panel, and Windows has nothing more to do with it.
pub(crate) fn message(message: u32, wparam: usize, lparam: isize) -> bool {
    const F1: usize = 0x70;
    const F2: usize = 0x71;
    const F3: usize = 0x72;
    const F4: usize = 0x73;
    const F7: usize = 0x76;
    const F9: usize = 0x78;
    const F10: usize = 0x79;
    const F11: usize = 0x7A;
    const STILL_DOWN: isize = 1 << 30;
    if THREAD.get().is_none() {
        return false;
    }
    let again = lparam & STILL_DOWN != 0;
    let key = |down| tell(Event::Key { vk: which(wparam, lparam), down });
    // (Another program has its own menus, and the key of the figures: [`over`].)
    if crate::inside::host().is_some() {
        return match message {
            WM_KEYDOWN | WM_SYSKEYDOWN if screenshot::is_key(wparam) => {
                if !again {
                    screenshot::take();
                }
                true
            }
            WM_KEYDOWN => wparam == F11 && !again && tequila::dismiss(),
            _ => false,
        };
    }
    // (While the menu waits for a key, any may be it.)
    let ours = !mnk::capturing_rebind();
    // Let both key edges reach the mod, including system key messages.
    if matches!(message, WM_KEYDOWN | WM_KEYUP | WM_SYSKEYDOWN | WM_SYSKEYUP)
        && ours && !open()
        && ((matches!(wparam, 0x77 | F9) && tequila_input::fastermp_keys())
            || tequila_input::mod_key(wparam)
            || (wparam == F4 && crate::mods::kerosene_menu()))
    {
        return false;
    }
    // (F1 to F4 are only the imported menu's.)
    let theirs = ours && tequila::others();
    // (With path tracing F2 and F3 are its own; the figures are on F9 too.)
    let figures = theirs && !render::recorder::pt::enabled();
    let overlays = for_overlay(wparam, open(), tequila::others());
    match message {
        WM_KEYDOWN | WM_SYSKEYDOWN if figures && wparam == F2 => {
            if !again {
                rows::turn_limits();
            }
            true
        }
        // (That menu looks at its keys itself. With Alt F4 closes the window, which is Windows' affair.)
        WM_KEYDOWN | WM_KEYUP if wparam == F4 && f4_is_the_menu() => true,
        WM_KEYDOWN if theirs && wparam == F4 => {
            if !again {
                rows::turn_fps_line();
            }
            true
        }
        WM_KEYDOWN | WM_SYSKEYDOWN if ours && overlays => {
            if !again {
                more_figures();
            }
            true
        }
        WM_KEYDOWN | WM_SYSKEYDOWN if figures && wparam == F3 => {
            if !again {
                FIGURES.store(overlay::shown_or_not(FIGURES.load(Relaxed)), Relaxed);
                tell(Event::Changed);
            }
            true
        }
        WM_KEYDOWN | WM_SYSKEYDOWN if ours && screenshot::is_key(wparam) => {
            if !again {
                screenshot::take();
            }
            true
        }
        // (With nothing to dismiss the key is the game's.)
        WM_KEYDOWN if ours && wparam == F11 && !again && tequila::dismiss() => true,
        // (Also with the menu open.)
        WM_KEYDOWN if ours && wparam == F7 && first_person_key() && open() && !tequila::others() => {
            if !again {
                settings::change_first_person();
            }
            true
        }
        WM_KEYDOWN | WM_SYSKEYDOWN if open() || wparam == F10 || (wparam == F1 && tequila::others()) => {
            if !again {
                key(true);
            }
            true
        }
        WM_KEYUP if wparam == F4 && tequila::others() => {
            key(false);
            true
        }
        WM_KEYUP | WM_SYSKEYUP if open() || overlays || wparam == F10 || (matches!(wparam, F1 | F2 | F3) && tequila::others()) => {
            key(false);
            true
        }
        WM_CHAR | WM_SYSCHAR => open(),
        // (The game has its cursor hidden. The low half says what part of the window the mouse is over.)
        WM_SETCURSOR if open() && lparam as u16 == HTCLIENT as u16 => {
            // SAFETY: Windows' own arrow, on the window's thread.
            unsafe { SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_ARROW)) };
            true
        }
        WM_KILLFOCUS => {
            tell(Event::Away);
            false
        }
        _ => false,
    }
}

/// The mouse over the game's window: its clicks and its wheel are the menu's while that is open.
pub(crate) fn pointer(window: HWND, message: u32, wparam: usize, lparam: isize) {
    if !open() {
        return;
    }
    use f1::base::mouse;
    if f4_open() {
        // (It looks at the buttons itself.)
        if message == WM_MOUSEWHEEL {
            modmenu::wheel((wparam >> 16) as u16 as i16);
        }
        return;
    }
    if !tequila::others() && !awards_page::is_open() {
        if matches!(message, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN | WM_RBUTTONDBLCLK)
            && !mnk::capturing_rebind()
            && let Some(click) = tequila::click(window, lparam, matches!(message, WM_RBUTTONDOWN | WM_RBUTTONDBLCLK))
        {
            tell(Event::Click(click));
        }
        return;
    }
    match message {
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let at = (i32::from(lparam as u16 as i16), i32::from((lparam >> 16) as u16 as i16));
            let mut inside = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            // SAFETY: a plain question about the window whose message this is.
            if unsafe { GetClientRect(window, &mut inside) } != 0 {
                mouse::clicked((at, (inside.right, inside.bottom)));
            }
        }
        WM_MOUSEWHEEL => mouse::wheel(i32::from((wparam >> 16) as u16 as i16)),
        _ => {}
    }
}

/// The key that went down: of those there are two of, which one.
fn which(wparam: usize, lparam: isize) -> u8 {
    const EXTENDED: isize = 1 << 24;
    const SHIFT: usize = 0x10;
    const CONTROL: usize = 0x11;
    const ALT: usize = 0x12;
    let right = lparam & EXTENDED != 0;
    match wparam {
        // SAFETY: a plain question.
        SHIFT => match unsafe { MapVirtualKeyW((lparam >> 16 & 0xff) as u32, MAPVK_VSC_TO_VK_EX) } {
            0xa1 => 0xa1,
            _ => 0xa0,
        },
        CONTROL => 0xa2 + u8::from(right),
        ALT => 0xa4 + u8::from(right),
        other => other as u8,
    }
}

/// What the menu is asked by the keys that are held, as Darner has them.
fn wanted(keys: &[u8]) -> u32 {
    let of = |&vk: &u8| match vk {
        0x70 | 0x79 => f1::TOGGLE,
        0x26 => f1::UP,
        0x28 => f1::DOWN,
        0x25 => f1::LEFT,
        0x27 => f1::RIGHT,
        0x0d => f1::CONFIRM,
        0x1b => f1::BACK,
        0x21 | b'Q' => f1::PREV_PAGE,
        0x22 | 0x09 | b'E' => f1::NEXT_PAGE,
        b' ' => f1::RESET,
        b'F' => f1::RESET_ALL,
        _ => 0,
    };
    keys.iter().map(of).fold(0, |all, one| all | one)
}

/// ... and by a pad.
fn wanted_of_pad(now: &pad::PadState) -> u32 {
    let held = now.buttons;
    let far = |v: f32, less: u32, more: u32| match v {
        ..=-0.5 => less,
        0.5.. => more,
        _ => 0,
    };
    let of = [
        (pad::UP, f1::UP),
        (pad::DOWN, f1::DOWN),
        (pad::LEFT, f1::LEFT),
        (pad::RIGHT, f1::RIGHT),
        (pad::A, f1::CONFIRM),
        (pad::B, f1::BACK),
        (pad::X, f1::RESET),
        (pad::Y, f1::RESET_ALL),
        (pad::LEFT_SHOULDER, f1::PREV_PAGE),
        (pad::RIGHT_SHOULDER, f1::NEXT_PAGE),
    ];
    let buttons = of.iter().filter(|(button, _)| held & button != 0).fold(0, |all, (_, what)| all | what);
    buttons | far(now.left_y, f1::DOWN, f1::UP) | far(now.left_x, f1::LEFT, f1::RIGHT)
}

/// What a wish for the menu means on the achievements' page.
fn there(what: u32) -> Option<Go> {
    let of = [
        (f1::UP, Go::Up),
        (f1::DOWN, Go::Down),
        (f1::LEFT, Go::PageBefore),
        (f1::RIGHT, Go::PageAfter),
        (f1::CONFIRM, Go::Pin),
        (f1::BACK, Go::Back),
        (f1::PREV_PAGE, Go::TabBefore),
        (f1::NEXT_PAGE, Go::TabAfter),
    ];
    of.into_iter().find(|&(bit, _)| what & bit != 0).map(|(_, go)| go)
}

/// What was held on the achievements' page, where the pads and keys are another program's.
struct Held {
    before: u32,
    /// When a direction that is held counts again.
    again: Option<Instant>,
    /// The press that opened or closed the page is not the game's until it is let go.
    keep: bool,
}

impl Held {
    /// What `held` asks the open page for.
    fn asks(&mut self, held: u32, now: Instant) -> Option<Go> {
        const AROUND: u32 = f1::UP | f1::DOWN | f1::LEFT | f1::RIGHT;
        let mut what = held & !std::mem::replace(&mut self.before, held);
        if what & AROUND != 0 {
            self.again = Some(now + Duration::from_millis(350));
        } else if held & AROUND == 0 {
            self.again = None;
        } else if self.again.is_some_and(|at| now >= at) {
            self.again = Some(now + Duration::from_millis(90));
            what |= held & AROUND;
        }
        self.keep = true;
        there(what)
    }

    /// The page is not open: whether what is held is still not the game's.
    fn keeps(&mut self, held: u32) -> bool {
        self.before = held;
        self.keep &= held & (f1::CONFIRM | f1::BACK) != 0;
        self.keep
    }
}

/// The program around us says what is held (the menu's bits), and by which pad if by one (whether that is a PlayStation's). True: it is the page's.
pub(crate) fn page_input(held: u32, pad: Option<bool>) -> bool {
    static HELD: Mutex<Held> = Mutex::new(Held { before: 0, again: None, keep: false });
    let mut state = lock(&HELD);
    if awards_page::is_open() {
        if let Some(what) = state.asks(held, Instant::now()) {
            awards_page::by(pad);
            awards_page::go(what, pad.is_some());
            page_changed();
        }
        return true;
    }
    if state.keeps(held) {
        return true;
    }
    let ours = crate::achievements::pause::first_look(held & f1::CONFIRM != 0, held != 0) == tequila_input::Look::Ours;
    if ours {
        awards_page::by(pad);
        state.keep = true;
    }
    ours
}

/// What the thread has.
#[derive(Default)]
struct Panels {
    /// The keys that are held, and the pad's buttons as they were.
    keys: Vec<u8>,
    pad: u32,
    /// What the menu was when it was painted last ([`f1::overlay::changed`]).
    menu: u64,
    /// The achievements' page as it was painted last.
    awards: Option<awards::HubView>,
    /// F4's menu as it was painted last ([`crate::overlay::dock_changed`]).
    dock: u64,
    /// What the pad held there.
    held: u32,
    /// When a direction that is held on a pad counts again on that page.
    again: Option<Instant>,
    /// The figures: how much of them is painted, and when they are painted anew.
    figures: u8,
    load: Option<Load>,
    overlay: overlay::Overlay,
    next: Option<Instant>,
    notices: Notices,
    trophies: trophy::Trophies,
    /// What limits the frames is painted.
    limits: bool,
    /// The frame rate is, while there are no figures.
    rate: Option<overlay::line::Line>,
    tequila: tequila::Tequila,
    /// The panels as they were painted last: the menu, the figures, a notice, what limits the frames, the achievements' page or the frame rate, F4's menu.
    painted: [Option<Arc<Pane>>; 7],
    /// The question before the game ends, as it was painted last.
    leaving: leave::Shown,
    /// Tequila's, over them; and whether the renderer has not got them all yet.
    ours: Vec<Arc<Pane>>,
    stale: bool,
    /// The size of the picture they were painted for.
    picture: [u32; 2],
    failed: bool,
}

impl Panels {
    /// How often the menu looks at pads and the mouse while it is open, and at pads that might open it.
    const OPEN: Duration = Duration::from_millis(10);
    const CLOSED: Duration = Duration::from_millis(50);
    /// How often there are new figures.
    const FIGURES: Duration = overlay::EVERY;

    fn run(mut self, heard: &Receiver<Event>) {
        loop {
            let look = if open() { Self::OPEN } else { Self::CLOSED };
            let next = self.next.into_iter().chain(self.notices.until()).min();
            let wait = next.map_or(look, |next| next.saturating_duration_since(Instant::now()).min(look));
            let wait = self.trophies.soon().map_or(wait, |soon| soon.min(wait));
            let event = heard.recv_timeout(wait);
            let event = match event {
                Ok(event) => Some(event),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            self.turn(event, Instant::now());
            // (Of keys in quick succession each is done, and what comes of them painted once.)
            while let Ok(event) = heard.try_recv() {
                self.turn(Some(event), Instant::now());
            }
            self.stale |= self.trophies.turn(self.picture, open(), Instant::now());
            self.lay();
        }
    }

    fn turn(&mut self, event: Option<Event>, now: Instant) {
        let packed = PICTURE.load(Relaxed);
        let picture = [(packed >> 32) as u32, packed as u32];
        let another = std::mem::replace(&mut self.picture, picture) != picture;
        let figures = FIGURES.load(Relaxed);
        let asked = matches!(event, Some(Event::Menu));
        let of_page = matches!(event, Some(Event::Page));
        let event_key = match event {
            Some(Event::Key { vk, down: true }) => Some((vk, self.keys.contains(&vk))),
            _ => None,
        };
        match event {
            Some(Event::Key { vk, down }) => {
                self.keys.retain(|&held| held != vk);
                if down {
                    self.keys.push(vk);
                }
            }
            Some(Event::Away) => self.keys.clear(),
            _ => {}
        }
        let others = tequila::others();
        let asks_to_leave = leave::is_open();
        if let Some(Event::Click(click)) = &event
            && !asks_to_leave
        {
            self.tequila.clicked(*click);
        }
        self.tequila.turn(picture, now);
        let limits = others && rows::limits();
        let rate = others && figures == 0 && rows::fps_line();
        let another_kind = figures != self.figures || limits != self.limits || rate != self.rate.is_some();
        let figures_due = (figures > 0 || limits || rate) && (another || another_kind || self.next.is_none_or(|next| now >= next));
        let click = match event {
            Some(Event::Click(click)) => Some(click),
            _ => None,
        };
        if crate::inside::host().is_none() {
            if asks_to_leave {
                let pads = tequila_input::pads_now();
                self.pad = pads.buttons;
                let held = wanted_of_pad(&pads);
                self.leaving.ask(event_key.and_then(|(vk, again)| (!again).then_some(vk)), held, click, picture);
            } else if awards_page::is_open() && !OPEN.load(Relaxed) {
                self.ask_awards(event_key, now);
            } else {
                self.ask_menu(asked);
            }
            self.hold_f4();
        }
        let dock = crate::overlay::dock_changed();
        let dock_changed = std::mem::replace(&mut self.dock, dock) != dock || another && f4_open();
        // (Its pictures come later than the page.)
        let awards = awards_page::shown();
        let awards_changed = awards != self.awards || (awards.is_some() && (another || of_page));
        self.awards = awards;
        let leave_changed = self.leaving.repaint(picture, another);
        self.stale |= leave_changed;
        let menu = if others { f1::overlay::changed() } else { 0 };
        let menu_changed = std::mem::replace(&mut self.menu, menu) != menu || others && another && open();
        // (Without a picture nobody would see it: it waits.)
        let notice_changed = picture[0] != 0 && (self.notices.turn(now) || another);
        if !leave_changed && !menu_changed && !awards_changed && !dock_changed && !figures_due && !notice_changed && !another_kind {
            return;
        }
        (self.figures, self.limits) = (figures, limits);
        if rate != self.rate.is_some() {
            (self.rate, self.painted[5]) = (rate.then(Default::default), None);
        }
        if picture[0] == 0 {
            return;
        }
        if menu_changed {
            let began = Instant::now();
            self.painted[0] = f1::overlay::painted((picture[0], picture[1])).map(Arc::new);
            tracing::debug!("panels: the menu is painted in {:.1} ms", began.elapsed().as_secs_f32() * 1000.0);
        }
        if dock_changed {
            self.painted[6] = crate::overlay::dock(picture).map(Arc::new);
        }
        if awards_changed {
            self.painted[4] = self.awards.as_ref().and_then(|view| awards::paint(view, picture)).map(Arc::new);
        }
        if notice_changed {
            self.painted[2] = self.notices.page().and_then(|page| self.paint(&page, 1.0, Place::Below));
        }
        if figures == 0 {
            (self.painted[1], self.overlay) = (None, Default::default());
        }
        if !limits {
            self.painted[3] = None;
        }
        if figures == 0 && !limits {
            self.load = None;
        }
        if figures == 0 && !limits && !rate {
            self.next = None;
        } else if figures_due {
            self.next = Some(now + Self::FIGURES);
            let mut numbers = Figures::of_frames(&render::frames::last_minute());
            numbers.shown = render::frames::with_generated();
            if figures > 0 || limits {
                self.load.get_or_insert_with(Load::default).fill(&mut numbers, now);
            }
            if let Some(line) = &mut self.rate {
                self.painted[5] = line.pane(numbers.frame, numbers.shown, picture);
            }
            let [place, other] = if settings::panel_left() { [Place::Left, Place::Right] } else { [Place::Right, Place::Left] };
            if figures > 0 {
                let table = figures == overlay::TABLE;
                let own = if table { self.overlay.pane(&numbers, true, picture, now) } else { overlay::leila::pane(&numbers, figures == 2, picture) };
                // (The plain panel stands in where the other cannot be painted.)
                self.painted[1] = own.or_else(|| self.paint(&numbers.page(figures != 1), settings::panel_scale(), place));
            }
            if limits {
                self.painted[3] = self.paint(&limits::page(&numbers, &limits::Also::now()), settings::panel_scale(), other);
            }
        }
        self.stale = true;
    }

    /// The renderer gets what there is now, if it is anything else.
    fn lay(&mut self) {
        if let Some(laid) = self.tequila.painted() {
            // (The pixels are the painter's; a pane has its own, for as long as the renderer may want them.)
            self.ours = laid.iter().map(|l| Arc::new(Pane { at: l.at, size: l.image.size, texels: l.image.texels.clone() })).collect();
            self.stale = true;
        }
        if !std::mem::take(&mut self.stale) {
            return;
        }
        let mut panes: Vec<_> = self.painted.iter().rev().flatten().chain(&self.ours).chain(self.leaving.pane()).cloned().collect();
        panes.extend(self.trophies.pane(&panes, self.picture));
        let any = !panes.is_empty();
        *lock(&PANES) = panes;
        ANY.store(any, Release);
    }

    /// The menu gets what is held, and does what comes of it.
    fn ask_menu(&mut self, by_pad: bool) {
        let pads = tequila_input::pads_now();
        // (The combination of buttons for it never comes here: `tequila_input` hears it, and keeps it from everyone else.)
        let held = wanted(&self.keys) | wanted_of_pad(&pads) | if by_pad { f1::TOGGLE } else { 0 };
        let new = pads.buttons & !self.pad;
        self.pad = pads.buttons;
        if f4_open() {
            // (Bit by bit as that menu has them.)
            const ORDER: [u32; 8] = [f1::UP, f1::DOWN, f1::LEFT, f1::RIGHT, f1::CONFIRM, f1::BACK, f1::PREV_PAGE, f1::NEXT_PAGE];
            let of_pad = wanted_of_pad(&pads);
            modmenu::pad(ORDER.iter().enumerate().fold(0, |all, (i, bit)| all | u8::from(of_pad & bit != 0) << i));
        }
        // (While F4's menu is open the other one hears only what opens it.)
        let held = if f4_open() { held & f1::TOGGLE } else { held };
        if !tequila::others() {
            return OPEN.store(self.tequila.input(held, &self.keys), Relaxed);
        }
        if !self.keys.is_empty() || new != 0 || by_pad {
            f1::from_pad(self.keys.is_empty());
        }
        // (F4 came while this one was open.)
        if f4_open() && f1::menu_open() && !modmenu::SETTINGS_OPEN.load(Relaxed) {
            f1::close();
        }
        let (buttons, keys) = if f4_open() { (0, &[][..]) } else { (pads.buttons, &self.keys[..]) };
        OPEN.store(f1::input_with_state(held, buttons, keys), Relaxed);
        modmenu::SETTINGS_OPEN.store(f1::menu_open(), Relaxed);
    }

    /// The press that closed F4's menu is kept from the game until it is over.
    fn hold_f4(&self) {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_BACK, VK_ESCAPE};
        // SAFETY: a plain question about a key.
        let down = |vk: u16| unsafe { GetAsyncKeyState(i32::from(vk)) } < 0;
        let leaving = || self.pad & pad::B != 0 || down(VK_ESCAPE) || down(VK_BACK);
        F4_HELD.store(f4_open() || F4_HELD.load(Relaxed) && leaving(), Relaxed);
    }

    /// The keys and pads on the achievements' page. `key`: one that went down, and whether it was down already.
    fn ask_awards(&mut self, key: Option<(u8, bool)>, now: Instant) {
        const AROUND: u32 = f1::UP | f1::DOWN | f1::LEFT | f1::RIGHT;
        if let Some((vk, again)) = key
            && let Some(what) = there(if vk == 0x08 { f1::BACK } else { wanted(&[vk]) })
            && (!again || wanted(&[vk]) & AROUND != 0)
        {
            awards_page::go(what, false);
        }
        let pads = tequila_input::pads_now();
        let held = wanted_of_pad(&pads);
        // (What was held while the page opened was meant for the game.)
        let before = if self.awards.is_none() { held } else { self.held };
        self.held = held;
        self.pad = pads.buttons;
        let mut what = held & !before;
        if what & AROUND != 0 {
            self.again = Some(now + Duration::from_millis(350));
        } else if held & AROUND == 0 {
            self.again = None;
        } else if self.again.is_some_and(|at| now >= at) {
            self.again = Some(now + Duration::from_millis(90));
            what |= held & AROUND;
        }
        if let Some(what) = there(what) {
            awards_page::go(what, true);
        }
    }

    /// A panel for the picture as it is; `scale`: of the usual size of its text.
    fn paint(&mut self, page: &Page, scale: f32, place: Place) -> Option<Arc<Pane>> {
        let [width, height] = self.picture.map(|n| n as f32);
        // Text is a little over a sixtieth of the picture high, and smaller where the panel would not fit.
        let em = (height / 64.0 * scale).min(0.94 * width / page.size[0]).min(0.94 * height / page.size[1]).max(6.0);
        match paint::paint(page, em) {
            Ok((size, texels)) => {
                let free = [0, 1].map(|i| self.picture[i].saturating_sub(size[i]));
                let margin = em.round() as u32;
                let at = match place {
                    Place::Below => [free[0] / 2, free[1].saturating_sub(4 * margin)],
                    Place::Left => free.map(|n| margin.min(n)),
                    Place::Right => [free[0].saturating_sub(margin), margin.min(free[1])],
                };
                Some(Arc::new(Pane { at, size, texels }))
            }
            Err(why) => {
                if !std::mem::replace(&mut self.failed, true) {
                    tracing::warn!("panels: {why}");
                }
                None
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Place {
    /// In the middle, near the lower edge.
    Below,
    Left,
    Right,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_and_pads_ask_the_menu() {
        assert_eq!((wanted(&[0x70]), wanted(&[0x26, 0x0d]), wanted(b"W")), (f1::TOGGLE, f1::UP | f1::CONFIRM, 0));
        const RIGHT: isize = 1 << 24;
        assert_eq!([which(0x11, 0), which(0x11, RIGHT), which(0x12, RIGHT), which(b'Q'.into(), RIGHT)], [0xa2, 0xa3, 0xa5, b'Q']);
        // (The left and the right one have places of their own on every keyboard.)
        assert_eq!([which(0x10, 0x2a << 16), which(0x10, 0x36 << 16)], [0xa0, 0xa1]);
        // Without the thread nobody would close it again.
        assert!([0x70, 0x79].iter().all(|&key| !message(WM_KEYDOWN, key, 0)) && !open());
        asked(Asked::Menu);
        assert!(!open());
    }

    #[test]
    fn what_opens_or_closes_the_page_is_not_the_games_until_it_is_let_go() {
        let (t, mut held) = (Instant::now(), Held { before: 0, again: None, keep: false });
        let at = |ms| t + Duration::from_millis(ms);
        assert!(!held.keeps(f1::CONFIRM), "without the page a press is the game's");
        assert_eq!(held.asks(f1::CONFIRM, t), None, "the press that opened the page pins nothing");
        assert_eq!([held.asks(0, t), held.asks(f1::DOWN, t), held.asks(f1::DOWN, at(300))], [None, Some(Go::Down), None]);
        assert_eq!([held.asks(f1::DOWN, at(350)), held.asks(f1::DOWN, at(400)), held.asks(f1::DOWN, at(440))], [Some(Go::Down), None, Some(Go::Down)]);
        assert_eq!(held.asks(f1::BACK, at(500)), Some(Go::Back));
        assert!(held.keeps(f1::BACK) && !held.keeps(0) && !held.keeps(f1::BACK));
    }

    #[test]
    fn the_overlays_key_is_the_one_chosen_and_f7_can_be_freed() {
        use larp_game::settings::Target;
        const F7: usize = 0x76;
        const F9: usize = 0x78;
        const PAGE_UP: usize = 0x21;
        let _one = settings::alone();
        let key = |vk: Option<f64>| tequila::settings_are(Target::OverlayKey, vk);
        assert!(is_overlay_key(F9) && !is_overlay_key(F7) && first_person_key());
        key(Some(F7 as f64));
        assert!(is_overlay_key(F7) && !is_overlay_key(F9), "F9 is free");
        assert!(for_overlay(F7, true, false) && for_overlay(F7, false, true));
        // The menu turns its pages with these.
        key(Some(PAGE_UP as f64));
        assert!(for_overlay(PAGE_UP, false, false) && !for_overlay(PAGE_UP, true, false));
        // The imported menu has its own F1 to F4.
        key(Some(f64::from(0x70)));
        assert!(for_overlay(0x70, false, false) && !for_overlay(0x70, false, true));
        key(Some(0.0));
        assert!((0..=0xff).all(|vk| !is_overlay_key(vk)), "no key at all");
        key(None);
        assert!(is_overlay_key(F9));
        tequila::settings_are(Target::FirstPersonKey, Some(0.0));
        assert!(!first_person_key());
        tequila::settings_are(Target::FirstPersonKey, None);
        assert!(first_person_key());
    }

    #[test]
    fn a_pad_goes_through_the_menu() {
        let of = |buttons, left_x, left_y| wanted_of_pad(&pad::PadState { buttons, left_x, left_y, ..Default::default() });
        assert_eq!([of(pad::A, 0.0, 0.9), of(0, -0.7, 0.3)], [f1::CONFIRM | f1::UP, f1::LEFT]);
    }
}
