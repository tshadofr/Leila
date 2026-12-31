//! Path traced light in place of the title's probes, reflections, lamps and
//! shadow masks (`LARP_PT=1`). It changes the picture on purpose, and is off by default.
//!
//! Ported from VIPT 0.3.4 by noasden (GPL-3.0, github.com/noasden/VIPT); its shaders lie in
//! `shaders/pt`. The rays walk the title's own top level and read its own material records, textures,
//! lights, sun and sky; DLSS Ray Reconstruction makes the picture of what they find.
//!
//! The title's passes are found by the hash of their programs and used by their own views: the
//! probe trace names the material records of the frame, the irradiance cache's shading holds the
//! lights, the sun and the sky, and the final gather holds the view. Unlike VIPT's, the passes that
//! read those views have a root signature of their own (`bind.hlsli`) and take the words the
//! title's lists hold for them as root constants ([`takes_before`], [`takes_after`]): no pipeline
//! of the title changes, so the pipeline cache stands.
//!
//! In the renderer for programs a view may show what another place has: the shaders look the words of
//! places up in the tables' buffer (`viewOf` in `trace.hlsl`). What hangs on the recorder is at the end.
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{
    AtomicPtr, AtomicU32,
};

use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;

use super::*;
use crate::render::rays::{self, own_buffer};
use crate::render::{card, crash, dlss, sheet, upscaler};
use kinds::KINDS;

#[path = "pt/kinds.rs"]
mod kinds;
#[path = "pt/builds.rs"]
pub(in crate::render) mod builds;
#[path = "pt/atwork.rs"]
pub(in crate::render) mod atwork;
#[path = "pt/sway.rs"]
pub(in crate::render) mod sway;
#[path = "pt/wind.rs"]
pub(in crate::render) mod wind;

/// How many pixels the picture may have before upscaling (`shared.hlsli` has the same number):
/// 2560 x 1080 and DLSS Quality at 3440 x 1440 fit, DLAA there does not. Each takes some 193 bytes
/// of video memory, used or not.
pub(crate) const PIXELS: u64 = 11 << 18;
/// The cells of the light cache, and how many of them get new light at most.
const CELLS: u64 = 1 << 19;
const CELLS_LIT: u64 = 1 << 17;
/// The areas of `shared.hlsli`, one after another.
const SMALL: u64 = 4096 + 256 * 256 * 8 + 256 * 256 * 8 + 256 * 256 + (64 + 64 * 36 * 24 * 16) + (48 * 48 * 12 * 128 + 1088);
/// The rays of a frame, 8 bytes each, and as much for what they find.
const RAYS: u64 = PIXELS * 2;
/// Places that are known by where their light comes from.
const HINTS: u64 = 1 << 14;
/// What is kept of water in front of the picture (`OFF_WATER`), at the very end.
const WATERS_SIZE: u64 = 256 + PIXELS * 16;
/// What each small square of the picture remembers: its lamps, and the light that
/// bounces on it; then the lamps, close together, and where water lies.
const KNOWN: u64 = 256 + PIXELS / 4 * 16 + 16384 * 16 + PIXELS / 4 * 3 + 49152 + 17664 + 133120;
/// Where the light of each tile comes from (`OFF_RISE`).
const RISES_SIZE: u64 = 16 + PIXELS / 4 + 16384;
const WORLD: u64 = 65536 + PIXELS * 40 + PIXELS / 16 + SMALL + PIXELS * 56 + 256 + CELLS * 56 + CELLS_LIT * 4 + 64 + RAYS * 16 + PIXELS * 4 + HINTS * (16 + 512 + 512 + 32) + KNOWN + PIXELS * 4 + 256 + PIXELS * 36 + PIXELS / 8 + 8192 + 4096 + RISES_SIZE + WATERS_SIZE;
const DUMP: usize = 8192;
/// The shaders name these places of the view heap themselves.
const _: () = assert!(TITLE == 606_782 && NULL == 606_782 && ARENA == 606_783 && SYSTEM == 606_784);
/// Groups of 8 x 8 that cover the picture, whichever of its sizes fits in [`PIXELS`].
const FULL: (u32, u32) = (400, 192);
const PROBE_TRACE: u64 = 0xf22a_76fc_b967_ee59;
const LIGHTS: u64 = 0xa53a_7977_fe76_2268;
const SUN_RECORDS: u64 = 0xa1b2_0bc4_7e3c_9597;
/// `standard:CS_RaytracingResolve`: binds what the materials are made of.
const MATERIALS: u64 = 0x3273_8648_a576_fea0;
/// standard_inst:CS_RaytracingResolve: what is said of each thing of a series.
const SERIES: u64 = 0x008f_3e09_ac72_b1e0;
/// hair_bvh_resolve:CS_RaytracingResolve, both: where hair keeps its strands and their colours.
const HAIR: [u64; 2] = [0xbff3_7585_17ad_9142, 0x9f1e_01df_5796_c330];
/// `CS_ShadowRenderTiledCascades*`, in the title's order; the first has the
/// bindings the sun pass reads.
const SUN_FIRST: u64 = 0x191e_caed_66ee_a3b1;
const SUN_LAST: u64 = 0xf133_e35e_fed2_a48a;
const GATHER_A: u64 = 0x2dc3_64df_5d32_78b8;
const GATHER_B: u64 = 0x940c_2635_dc13_12f4;
/// The title's filter of the gathered light: reads the motion vectors.
const MOTION: u64 = 0x34fb_51b8_a031_2e82;


/// Whether the light is to be ours (`LARP_PT=1`): at the start alone, for all passes hang on it.
pub(crate) fn enabled() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| crate::render::screen::on("LARP_PT"))
}
/// Whether only the tables of what the title's materials are made of are written down, for the reflections of the other path tracer
/// (`pt_tequila`, `shaders/pt/pt_materials.hlsli`): the light is not ours then.
pub(crate) fn only_tables() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let on = crate::render::screen::on;
        !enabled() && on("LARP_PT_LITE") && (on("LARP_PT_REFLECTIONS") || on("LARP_PT_REAL_BOUNCE"))
    })
}
/// The last of its passes over the lamps that shine in the haze.
const HAZE: u64 = 0x9c15_f00b_c280_65f6;
/// The first pass that reads what each surface is of: it knows which way threads
/// run.
const MATTER: u64 = 0xf0c9_1b4d_2578_f5bf;
/// Whether this frame has light of ours for the haze.
static FOG: AtomicBool = AtomicBool::new(false);
/// Where the title puts its light probes, and its lists of tiles that mirror.
const PROBES: u64 = 0xb538_852f_58c9_9307;
const TILES: u64 = 0x2cc4_c197_ee29_e291;
/// What of the title's own light is left out while ours stands in its place:
/// 1 its probes, 2 its mirrors, 4 its filter of the light, 8 its cones, 16 its
/// gather of the probes.
static CUT: AtomicU32 = AtomicU32::new(0);
fn cut(c: &Control, whole: u32) -> u32 {
    if whole == 0 || c.strength != 1.0 || c.split > 0.0 {
        return 0;
    }
    if whole & 4 == 0 { c.cut & !(2 | 8) } else { c.cut }
}
/// Whether this dispatch of the title's is left out.
fn skips(hash: u64) -> bool {
    let cut = CUT.load(Relaxed);
    let bit = match hash {
        PROBE_TRACE | 0x39f0_e9ae_b156_a61c | 0xcb6a_dcc6_da26_13ff | 0x66d8_f8f6_a74f_eddb | 0xffdb_4344_5541_c981 | 0xb48d_48f8_304e_5bd3
        | 0x6bb4_93a3_9685_ddcc | 0x8cb2_7ccf_2d50_c606 | 0x51b2_cf55_e244_b3f5 | 0x17e7_3620_4a05_a105 => 1,
        0x7168_dd78_1ca7_efb9 => 2,
        MOTION => 4,
        CONES | 0x3811_b073_4e38_9cd6 => 8,
        GATHER_A | GATHER_B => 16,
        _ => 0,
    };
    cut & bit != 0
}
/// The title's lists of the lamps of each tile of the picture, the last pass
/// over its reflections and the blur that may follow it.
const LAMP_TILES: u64 = 0x307e_048e_4cdd_99d4;
const GLEAM_FILTER: u64 = 0x7188_3e40_620a_567a;
const GLEAM_BLUR: u64 = 0xdce0_85c0_7b94_14b6;
/// How open each pixel is, that the title darkens its mirrors by.
const CONES: u64 = 0x1171_43a2_78e9_a631;
/// Of the glass in front of the picture: its tiles, and the last pass over what
/// it mirrors.
const PANE_TILES: u64 = 0xa14c_1da4_be7b_9837;
const PANES: u64 = 0x3499_2f2b_65a7_89a5;
/// The last pass over what its water mirrors (`CS_TemporalResolve2_Water`).
const WATERS: u64 = 0x9a33_a94e_2820_9a2f;
/// What this frame's light is made of: 1 paths on every pixel, 2 the lamps
/// too, 4 mirrors too, 8 with what glows. 0 none: the picture is the title's.
static WHOLE: AtomicU32 = AtomicU32::new(0);
/// The setting `glass`, as the last frame's gather read it.
static GLASS: AtomicU32 = AtomicU32::new(0);
/// The settings `water`, `wet`, `glints` and `drown`, likewise, as "samples" of glass.hlsl holds them.
static WATER: AtomicU32 = AtomicU32::new(0);
/// The model of Ray Reconstruction asked for while the game runs.
pub(crate) fn rr_model() -> Option<u32> {
    let model = CONTROL.lock().unwrap_or_else(|e| e.into_inner()).rr;
    (enabled() && model != 0).then_some(model)
}
/// Whether the sun's shadows are to be put into the water.
pub(crate) fn drowns() -> bool {
    WATER.load(Relaxed) >> 24 != 0
}
/// What Ray Reconstruction is told of our mirrors: 1 the water, 2 how what they show moves.
pub(crate) fn guides() -> u32 {
    CONTROL.lock().unwrap_or_else(|e| e.into_inner()).guides
}
/// How much of the surfaces' relief the denoiser is told of, 0 to 1 (raise.hlsli).
pub(crate) fn relief() -> f32 {
    CONTROL.lock().unwrap_or_else(|e| e.into_inner()).relief
}
/// How quickly the denoiser follows the light, 0 to 1; none: as it does by itself.
pub(crate) fn quick() -> Option<f32> {
    let quick = CONTROL.lock().unwrap_or_else(|e| e.into_inner()).quick;
    (enabled() && quick > 0.0).then_some(quick)
}
/// Whether the denoiser is told of the title's depth of field in this frame: 0 no, 1 where it is, 2 and to follow the light
/// no quicker there than it does by itself.
pub(crate) fn blurs() -> u32 {
    if enabled() && WHOLE.load(Relaxed) != 0 { CONTROL.lock().unwrap_or_else(|e| e.into_inner()).dof } else { 0 }
}
/// The card's address of the private buffer, whatever it holds.
pub(crate) fn buffer() -> Option<u64> {
    // SAFETY: a live buffer.
    world().filter(|_| enabled()).map(|w| unsafe { w.GetGPUVirtualAddress() })
}
/// The same, while the frame's mirrored light is ours.
pub(crate) fn mirrored() -> Option<u64> {
    buffer().filter(|_| WHOLE.load(Relaxed) & 4 != 0)
}
/// Why the light cannot be ours in this frame, though it is asked for: our
/// paths are only a picture once Ray Reconstruction cleaned them, and there is
/// room for so many pixels.
fn hindered() -> Option<&'static str> {
    if upscaler::who() != upscaler::Who::Dlss {
        Some("Needs DLSS: set the upscaler to DLSS")
    } else if DRAWN.load(Relaxed) > PIXELS {
        Some("the picture has more pixels than there is room for: a lower render scale")
    } else if REFUSED.load(Relaxed) {
        Some("The graphics card refused a step: update its driver")
    } else if OWN.load(Relaxed).is_null() {
        Some("Getting its shaders ready: longer the first time")
    } else if !rr::on() {
        Some("Ray Reconstruction is not running")
    } else {
        None
    }
}
/// How many pixels the picture had that DLSS was given last.
static DRAWN: AtomicU64 = AtomicU64::new(0);
pub(crate) fn drawn([width, height]: [u32; 2]) {
    DRAWN.store(u64::from(width) * u64::from(height), Relaxed);
}
fn whole(c: &Control) -> u32 {
    if c.on && c.strength > 0.0 && hindered().is_none() {
        1 | u32::from(c.lamps) << 1 | u32::from(c.mirrors) << 2 | u32::from(c.glow) << 3
    } else {
        0
    }
}
pub(crate) fn folder() -> Option<&'static PathBuf> {
    static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    DIR.get_or_init(|| std::env::var_os("LARP_PT_OUT").map(PathBuf::from).filter(|p| p.is_absolute() && p.is_dir()))
        .as_ref()
}
fn world() -> Option<&'static ID3D12Resource> {
    static BUFFER: OnceLock<Option<ID3D12Resource>> = OnceLock::new();
    BUFFER.get_or_init(|| own_buffer(&card::get()?.device, WORLD).inspect_err(|why| tracing::warn!("PT: {why}")).ok()).as_ref()
}

/// What the user can change while the game runs (`control.txt`, F3, F2).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Control {
    on: bool,
    strength: f32,
    split: f32,
    bounces: u32,
    samples: u32,
    far: f32,
    clamp: f32,
    reach: f32,
    sun_reach: f32,
    sun: f32,
    lamps: bool,
    mirrors: bool,
    glow: bool,
    picks: u32,
    cut: u32,
    merge: f32,
    /// Every other pixel sends no new path while it still knows a way.
    half: bool,
    /// How far, by its distance, a pixel looks for plants in the picture.
    plants: f32,
    /// How much of the title's own measure of narrow places dims the light:
    /// everywhere, and among plants, which the rays' scene has not.
    deep: f32,
    green: f32,
    /// The same for what dull surfaces mirror.
    veil: f32,
    /// How near a lamp its housing does not shade it, and how near a plant its own do not.
    gap: f32,
    hedge: f32,
    /// Whose shade of trees: 0 the rays', 1 the title's for far lumps, 2 for all leaves, 3 as 1 but softened as wide as it is coarse.
    /// The rays' alone has the soft edge of the sun's disc.
    trees: u32,
    /// The title's shadow counts where it lets less than one part of this through.
    fine: f32,
    /// How strong the light is that surfaces send into the haze.
    fog: f32,
    /// Whether light that bounces takes what the picture already has.
    reuse: bool,
    /// Whether it asks only the lamps near where it lands.
    grid: bool,
    /// For how many frames a pixel keeps to a way it found light along, 2 to
    /// this; 0 none.
    restir: u32,
    /// How many pixels around may lend a pixel their ways.
    share: u32,
    /// Whether light that bounces ends in the light cache, and how many of its
    /// cells get new light each frame, in thousands.
    cache: bool,
    cells: u32,
    /// The least radius of a lamp, for the edge of its shadows.
    least: f32,
    /// The reference: long paths, nothing kept or shared, summed up for as long
    /// as the camera rests.
    still: bool,
    /// The model of Ray Reconstruction (1 A to 6 F), 0 the usual one.
    rr: u32,
    /// How quickly it follows the light: 0 as it does by itself, to 1.
    quick: f32,
    /// How much of the surfaces' relief it is told of: all is right for a picture it
    /// makes larger; one that has every pixel already looks grainy with it.
    relief: f32,
    /// Whether rays go by what others found from the same place before.
    hints: bool,
    /// How much of the light that bounces outdoors counts, 1 as it is.
    outdoor: f32,
    /// How much light the shade outdoors gets, 1 as it is.
    shade: f32,
    /// How much narrower than they are mirrors spread, 0 as they are.
    sharp: f32,
    /// What glass in front of the picture mirrors: 0 the title's, 1 ours, 2 ours
    /// and the title's own left out.
    glass: u32,
    /// What water in front of the picture mirrors: 0 the title's, 1 ours, 2 ours
    /// with a ray for every other pixel, in turn.
    water: u32,
    /// How much more of it than the title has it, 1 as much (glass.hlsl, `watery`).
    wet: f32,
    /// The sun's glints on its waves, 1 as strong as they are, 0 none of ours.
    glints: f32,
    /// How dark the sun's shadows in it are, 1 as dark as they would be, 0 none.
    drown: f32,
    /// How much of what lies under the water is seen through it, by a ray of ours (0 to 1).
    see: f32,
    /// What Ray Reconstruction is told of our mirrors: 1 the water's own surface, 2 how what they
    /// show moves, 3 both.
    guides: u32,
    /// What it is told of the title's depth of field ([`blurs`]).
    dof: u32,
    /// Which lamps a tile of 8 x 8 pixels leaves to the title because it shows their bulbs (stages.hlsl, `bulb`): 0 none, 1 those
    /// that shine through something or are right behind a surface, 2 only those that shine through something,
    /// 3 the same, and what is right behind a surface shines through it pixel by pixel.
    bulbs: u32,
    /// Whether mirrors see what the title's own mirrors see (hair), not what its probes do: 0 no, 1 yes, 2 with strands in place of its ribbons.
    hair: u32,
    /// Whether a ray that starts inside of a wall finds nothing.
    tight: bool,
    /// How near, in centimetres, people do not shade themselves from lamps: their model is coarse for the rays. 0: they do.
    folds: u32,
    /// What eyes mirror, at most so many times their own light; 0 no bound.
    eyes: u32,
    /// The bound on what glossy things mirror, as `clamp`; 0 four times that.
    gloss: f32,
    /// Whether people, and what the last frame did not show, get their rays before all else.
    first: bool,
    /// Whether people keep the light around them for some frames.
    calm: bool,
    /// Whether metal things in mirrors are metal, as their pictures say.
    metals: bool,
    /// Whether the light that bounces on from where our rays end is what the title has stored there.
    bounced: bool,
    /// Which sheets of the rays' scene that lie before a wall as it is drawn are left out: 0 none, 1 those broad one way by chance, 2 those broad both ways.
    sheets: u32,
}
impl Control {
    const START: Control = Control {
        on: true,
        strength: 1.0,
        split: 0.0,
        bounces: 6,
        samples: 1,
        far: 20000.0,
        clamp: 100.0,
        reach: 2000.0,
        sun_reach: 2000.0,
        sun: 1.0,
        lamps: true,
        mirrors: true,
        glow: true,
        picks: 1,
        cut: 3,
        merge: 0.5,
        half: false,
        plants: 1.0,
        deep: 0.55,
        green: 1.0,
        veil: 1.0,
        gap: 0.35,
        hedge: 0.5,
        trees: 1,
        fine: 1.0,
        fog: 1.0,
        reuse: false,
        grid: true,
        restir: 1,
        share: 2,
        cache: true,
        cells: 48,
        least: 0.004,
        still: false,
        rr: 0,
        quick: 0.5,
        relief: 1.0,
        hints: true,
        outdoor: 1.0,
        shade: 0.75,
        sharp: 1.0,
        glass: 1,
        water: 1,
        wet: 1.1,
        glints: 0.0,
        drown: 0.5,
        see: 0.22,
        guides: 3,
        dof: 2,
        bulbs: 1,
        hair: 0,
        tight: false,
        folds: 0,
        eyes: 0,
        gloss: 0.0,
        first: false,
        calm: false,
        metals: false,
        bounced: false,
        sheets: 2,
    };
    fn read(&mut self, text: &str) {
        for (key, value) in text.split_whitespace().filter_map(|w| w.split_once('=')) {
            let Ok(v) = value.parse::<f32>() else { continue };
            match key {
                "on" => self.on = v != 0.0,
                "strength" => self.strength = v.clamp(0.0, 4.0),
                "split" => self.split = v.clamp(0.0, 1.0),
                "bounces" => self.bounces = (v as u32).clamp(1, 8),
                "samples" => self.samples = (v as u32).clamp(1, 16),
                "far" => self.far = v.clamp(10.0, 20000.0),
                "clamp" => self.clamp = v.max(0.1),
                "reach" => self.reach = v.clamp(1.0, 5000.0),
                "sun" => self.sun = v.clamp(0.0, 1.0),
                "lamps" => self.lamps = v != 0.0,
                "mirrors" => self.mirrors = v != 0.0,
                "glow" => self.glow = v != 0.0,
                "picks" => self.picks = (v as u32).clamp(1, 8),
                "cut" => self.cut = v as u32 & 31,
                "merge" => self.merge = v.clamp(0.0, 2.0),
                "half" => self.half = v != 0.0,
                "plants" => self.plants = v.clamp(0.0, 4.0),
                "deep" => self.deep = v.clamp(0.0, 4.0),
                "green" => self.green = v.clamp(0.0, 4.0),
                "veil" => self.veil = v.clamp(0.0, 4.0),
                "gap" => self.gap = v.clamp(0.0, 2.0),
                "hedge" => self.hedge = v.clamp(0.0, 4.0),
                "trees" => self.trees = (v as u32).min(3),
                "fine" => self.fine = v.clamp(1.0, 100.0),
                "fog" => self.fog = v.clamp(0.0, 8.0),
                "reuse" => self.reuse = v != 0.0,
                "grid" => self.grid = v != 0.0,
                "restir" => self.restir = (v as u32).min(5),
                "share" => self.share = (v as u32).min(4),
                "cache" => self.cache = v != 0.0,
                "cells" => self.cells = (v as u32).clamp(1, 128),
                "least" => self.least = v.clamp(0.0, 0.5),
                "still" => self.still = v != 0.0,
                "rr" => self.rr = (v as u32).min(15),
                "quick" => self.quick = v.clamp(0.0, 1.0),
                "relief" => self.relief = v.clamp(0.0, 1.0),
                "hints" => self.hints = v != 0.0,
                "outdoor" => self.outdoor = v.clamp(0.0, 2.5),
                "shade" => self.shade = v.clamp(0.0, 2.5),
                "sharp" => self.sharp = v.clamp(0.0, 1.0),
                "glass" => self.glass = (v as u32).min(2),
                "water" => self.water = (v as u32).min(2),
                "wet" => self.wet = v.clamp(0.0, 15.0),
                "glints" => self.glints = v.clamp(0.0, 15.0),
                "drown" => self.drown = v.clamp(0.0, 15.0),
                "see" => self.see = v.clamp(0.0, 1.0),
                "guides" => self.guides = (v as u32).min(3),
                "dof" => self.dof = (v as u32).min(2),
                "bulbs" => self.bulbs = (v as u32).min(3),
                "hair" => self.hair = (v as u32).min(2),
                "tight" => self.tight = v != 0.0,
                "folds" => self.folds = (v as u32).min(31),
                "eyes" => self.eyes = (v as u32).min(255),
                "gloss" => self.gloss = v.clamp(0.0, 102.0),
                "first" => self.first = v != 0.0,
                "calm" => self.calm = v != 0.0,
                "metals" => self.metals = v != 0.0,
                "bounced" => self.bounced = v != 0.0,
                "sheets" => self.sheets = v as u32 & 3,
                "sunreach" => self.sun_reach = v.clamp(1.0, 5000.0),
                _ => (),
            }
        }
    }
}
static CONTROL: Mutex<Control> = Mutex::new(Control::START);
/// F3 turns ours on and off, F2 shows both halves; Shift and F2 is F3, which some keyboards keep for themselves.
const KEYS: [i32; 2] = [0x72, 0x71];
const SHIFT: i32 = 0x10;

/// The game's window is in front: a key pressed elsewhere is not for it.
fn in_front() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    let mut process = 0;
    // SAFETY: plain queries; no window at all gives process 0.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut process)) };
    process == std::process::id()
}
fn control(frame: u64) -> Control {
    static TEXT: Mutex<String> = Mutex::new(String::new());
    static DOWN: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];
    let mut c = CONTROL.lock().unwrap_or_else(|e| e.into_inner());
    if frame % 8 == 0
        && let Some(text) = folder().and_then(|d| std::fs::read_to_string(d.join("control.txt")).ok())
    {
        let mut last = TEXT.lock().unwrap_or_else(|e| e.into_inner());
        if *last != text {
            c.read(&text);
            tracing::info!(control = ?*c, "PT: settings");
            *last = text;
        }
    }
    for (key, down) in KEYS.into_iter().zip(&DOWN) {
        // SAFETY: reads the state of one key.
        let now = unsafe { GetAsyncKeyState(key) } as u16 & 0x8000 != 0;
        if !now {
            down.store(false, Relaxed);
        } else if !down.swap(true, Relaxed) && in_front() {
            // SAFETY: as above.
            if key == KEYS[0] || unsafe { GetAsyncKeyState(SHIFT) } as u16 & 0x8000 != 0 {
                c.on = !c.on;
            } else {
                c.split = if c.split > 0.0 { 0.0 } else { 0.5 };
            }
            tracing::info!(on = c.on, split = c.split, "PT: key");
        }
    }
    *c
}

/// The title's near top level as the probe trace bound it: its address in the
/// title's memory, never the host's, which is looked up again for each list.
static SCENE: AtomicU64 = AtomicU64::new(0);
/// The second near top level: vehicles, plants, people, street furniture.
static SCENE1: AtomicU64 = AtomicU64::new(0);
static SCENES: AtomicU64 = AtomicU64::new(0);
const LAMP_SHADOWS: u64 = 0x559d_9f01_84e1_5fe3;
/// The structure a pass of the title's traces, as the entry of its table has it: the probe
/// trace's are noted, and the title's own rays to the lamps get the one with every near object,
/// not its reduced one.
fn scene(hash: u64, entry: u32, title: u64, nothing: u64) -> u64 {
    match (hash, entry) {
        (PROBE_TRACE, 1) if title != nothing => {
            SCENE.store(title, Relaxed);
            SCENES.fetch_add(1, Relaxed);
        }
        (PROBE_TRACE, 3) => SCENE1.store(if title == nothing { 0 } else { title }, Relaxed),
        (LAMP_SHADOWS, _) => {
            let near = SCENE1.load(Relaxed);
            let c = *CONTROL.lock().unwrap_or_else(|e| e.into_inner());
            // Where the paths have the lamps, the few the title keeps (those of
            // vehicles) are shaded as it means them to be.
            if c.on && c.lamps && near != 0 && WHOLE.load(Relaxed) & 2 == 0 {
                return near;
            }
        }
        _ => (),
    }
    title
}
macro_rules! code {
    ($name:literal) => {
        include_bytes!(concat!("../../shaders/pt/", $name, ".dxil")).as_slice()
    };
}
macro_rules! codes {
    ($($name:literal)*) => { [$(($name, code!($name))),*] };
}
/// The passes that read the title's own views, on the root signature of `bind.hlsli`.
const BOUND: [(&str, &[u8]); 35] = codes!(
    "records" "lampsBegin" "lampsMask" "lampsCopy" "sky" "clouds" "skyFine" "sunRecords" "materials" "series" "hair" "nightInputs"
    "glassInputs" "waterBegin" "waterInputs" "sunInputs" "gbufferFull" "lampsSame" "begin" "paint" "fogLight" "putLight" "putWaves"
    "matter" "putGleam" "putGleamB" "wideCone" "noProbes" "noTiles" "noPanes" "glassPut" "waterPut" "lampsNone" "lampsKnown" "lampsTaken"
);

fn compute(device: &ID3D12Device, root: &ID3D12RootSignature, code: &[u8]) -> Result<ID3D12PipelineState, String> {
    // SAFETY: the description borrows the live root and code for the call.
    unsafe {
        device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::transmute_copy(root),
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
            ..Default::default()
        }).map_err(err("a program of ours"))
    }
}
/// The small programs of `stages.hlsl`: they follow each other, and the card
/// itself says how many groups the next ones need.
struct Steps {
    tally: ID3D12PipelineState,
    tally_more: ID3D12PipelineState,
    tally_none: ID3D12PipelineState,
    hints: ID3D12PipelineState,
    cells_aim: ID3D12PipelineState,
    cells_settle: ID3D12PipelineState,
    aim: ID3D12PipelineState,
    shoot: ID3D12PipelineState,
    shade: ID3D12PipelineState,
    shade_heavy: ID3D12PipelineState,
    leaf_sun: ID3D12PipelineState,
    go_on: ID3D12PipelineState,
    settle: ID3D12PipelineState,
    choose: ID3D12PipelineState,
    look: ID3D12PipelineState,
    mix: ID3D12PipelineState,
    even_find: ID3D12PipelineState,
    even: ID3D12PipelineState,
    /// Five counts of groups, 16 bytes apart.
    orders: ID3D12Resource,
    indirect: ID3D12CommandSignature,
}
impl Steps {
    fn new(device: &ID3D12Device, root: &ID3D12RootSignature) -> Result<Steps, String> {
        let argument = D3D12_INDIRECT_ARGUMENT_DESC { Type: D3D12_INDIRECT_ARGUMENT_TYPE_DISPATCH, ..Default::default() };
        let desc = D3D12_COMMAND_SIGNATURE_DESC { ByteStride: 12, NumArgumentDescs: 1, pArgumentDescs: &argument, NodeMask: 0 };
        let mut indirect: Option<ID3D12CommandSignature> = None;
        // SAFETY: a description of one argument, no root arguments.
        unsafe { device.CreateCommandSignature(&desc, None::<&ID3D12RootSignature>, &mut indirect) }.map_err(err("the form of our counts"))?;
        Ok(Steps {
            tally: compute(device, root, code!("tally"))?,
            tally_more: compute(device, root, code!("tallyMore"))?,
            tally_none: compute(device, root, code!("tallyNone"))?,
            hints: compute(device, root, code!("hints"))?,
            cells_aim: compute(device, root, code!("cellsAim"))?,
            cells_settle: compute(device, root, code!("cellsSettle"))?,
            aim: compute(device, root, code!("aim"))?,
            shoot: compute(device, root, code!("shoot"))?,
            shade: compute(device, root, code!("shade"))?,
            shade_heavy: compute(device, root, code!("shadeHeavy"))?,
            leaf_sun: compute(device, root, code!("leafSun"))?,
            go_on: compute(device, root, code!("goOn"))?,
            settle: compute(device, root, code!("settle"))?,
            choose: compute(device, root, code!("choose"))?,
            look: compute(device, root, code!("look"))?,
            mix: compute(device, root, code!("mix"))?,
            even_find: compute(device, root, code!("evenFind"))?,
            even: compute(device, root, code!("even"))?,
            orders: own_buffer(device, 256)?,
            indirect: indirect.ok_or("no form of our counts")?,
        })
    }
    /// What lies in the row of rays goes its way: what each meets, its colour,
    /// the sun behind leaves, and on from where nothing is known yet.
    /// # Safety
    /// `list` is open with our root signature and its arguments set.
    unsafe fn rays(&self, l: &ID3D12GraphicsCommandList7, mark: &dyn Fn(&'static str), names: [&'static str; 4]) {
        // SAFETY: the caller's; the buffer of counts is ours alone, written by
        // the tallies and read by the card's own front end after them.
        unsafe {
            let count = |state: &ID3D12PipelineState| {
                l.SetPipelineState(state);
                l.Dispatch(1, 1, 1);
                everything(l);
            };
            let counted = |state: &ID3D12PipelineState, at: u64| {
                l.SetPipelineState(state);
                l.ExecuteIndirect(&self.indirect, 1, &self.orders, at, None, 0);
                everything(l);
            };
            l.SetComputeRootUnorderedAccessView(4, self.orders.GetGPUVirtualAddress());
            mark(names[0]);
            count(&self.tally);
            counted(&self.shoot, 0);
            mark(names[1]);
            counted(&self.shade, 48);
            count(&self.tally_more);
            counted(&self.shade_heavy, 64);
            mark(names[2]);
            count(&self.tally_more);
            counted(&self.leaf_sun, 16);
            mark(names[3]);
            counted(&self.go_on, 32);
        }
    }
}
/// The root signature of `bind.hlsli`, and passes on it by name.
struct Bound {
    root: ID3D12RootSignature,
    passes: HashMap<&'static str, ID3D12PipelineState>,
}
impl Bound {
    fn new(device: &ID3D12Device, wanted: impl Fn(&str) -> bool) -> Result<Bound, String> {
        // SAFETY: the container holds the root signature it was compiled with.
        let root: ID3D12RootSignature = unsafe { device.CreateRootSignature(0, BOUND[0].1) }.map_err(err("a root signature of ours"))?;
        let mut passes = HashMap::with_capacity(BOUND.len());
        for (name, code) in BOUND.into_iter().filter(|&(name, _)| wanted(name)) {
            passes.insert(name, compute(device, &root, code).map_err(|e| format!("{name}: {e}"))?);
        }
        Ok(Bound { root, passes })
    }
    /// Runs these passes, one after another.
    fn run(&self, l: &ID3D12GraphicsCommandList7, world: &ID3D12Resource, words: &Words, shifts: u64, jobs: &[Job]) {
        // SAFETY: an open list with the title's view heap bound; the passes read and write what
        // the title's own dispatch does, and a buffer that lives as long as the process.
        unsafe {
            l.SetComputeRootSignature(&self.root);
            l.SetComputeRoot32BitConstants(0, 24, words.as_ptr().cast(), 0);
            l.SetComputeRootUnorderedAccessView(1, world.GetGPUVirtualAddress());
            l.SetComputeRootShaderResourceView(2, shifts);
            for &(name, [x, y, z]) in jobs {
                everything(l);
                crash::step(l, name);
                l.SetPipelineState(&self.passes[name]);
                l.Dispatch(x, y, z);
            }
            everything(l);
        }
    }
}
/// What there is of all this for [`only_tables`]: two passes, the first 64 KB of the private buffer, and what is written down for [`Mirror`].
struct Tables {
    bound: Bound,
    buffer: ID3D12Resource,
    /// The frame they were written down in last (0: never).
    told: AtomicU64,
}
const TABLES_SIZE: u64 = 65536 + Mirror::SIZE;
static TABLES: AtomicPtr<Tables> = AtomicPtr::new(std::ptr::null_mut());
/// The pass that goes before the program `hash` when only the tables are wanted. (Hair is not read by who wants them.)
fn table_pass(hash: u64) -> Option<&'static str> {
    match hash {
        MATERIALS => Some("materials"),
        SERIES => Some("series"),
        _ => None,
    }
}
/// Whether `mirror.on` lay in the folder of the path tracer when the game began.
pub(crate) fn written_down() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| folder().is_some_and(|f| f.join("mirror.on").is_file()))
}
/// What the mirrors met (`pt_reflect.hlsl`, `Met`) and the rays to the sun (`MetSun`), written to a file for whoever looks for a wrong colour: only while `mirror.on` lay in the
/// folder of the path tracer when the game began. Every frame (what flickers does so for one); the last [`Mirror::MOST`] of them stay (1 MB each).
/// Ctrl + 0 besides has one whole frame written down ([`super::super::sheet`]) and a picture of the window taken, into `frames` there.
struct Mirror {
    back: [ID3D12Resource; Mirror::PLACES],
    /// The frame whose words each place holds (0: none), and when that was (ms since 1970).
    of: [u64; Mirror::PLACES],
    when: [u64; Mirror::PLACES],
    file: std::fs::File,
    written: u32,
}
// SAFETY: buffers may be used from every thread; the lock below gives them to one at a time.
unsafe impl Send for Mirror {}
impl Mirror {
    const AT: u64 = 65536;
    const SIZE: u64 = 64 * 32 * 512;
    const PLACES: usize = 40;
    const EACH: u64 = 1;
    const MOST: u32 = 40000;
    fn new() -> Option<Mirror> {
        let folder = folder().filter(|_| written_down())?;
        let device = &card::get()?.device;
        let back: Vec<_> = (0..Self::PLACES).filter_map(|_| sheet::buffer(device, Self::SIZE, D3D12_HEAP_TYPE_READBACK).ok()).collect();
        let file = std::fs::File::create(folder.join("mirror.bin")).ok()?;
        tracing::info!("PT: what the mirrors meet is written down (mirror.bin)");
        Some(Mirror { back: back.try_into().ok()?, of: [0; Self::PLACES], when: [0; Self::PLACES], file, written: 0 })
    }
    /// The place for the words of the frame `now`, and the place whose words are old enough to be read. (One round takes 40 frames.)
    fn place(now: u64) -> Option<usize> {
        now.is_multiple_of(Self::EACH).then_some((now / Self::EACH) as usize % Self::PLACES)
    }
    fn whole_frame(now: u64) {
        const CTRL_0: [i32; 2] = [0x11, 0x30]; // (the smallest keyboards have them, too)
        static DOWN: AtomicBool = AtomicBool::new(false);
        // SAFETY: reads the state of one key.
        let down = CTRL_0.into_iter().all(|key| unsafe { GetAsyncKeyState(key) } as u16 & 0x8000 != 0);
        if DOWN.swap(down, Relaxed) || !down || !in_front() {
            return;
        }
        let Some(frames) = folder().map(|f| f.join("frames")) else { return };
        if let Err(why) = std::fs::create_dir_all(&frames) {
            tracing::warn!("PT: {} cannot be made: {why}", frames.display());
            return;
        }
        let path = frames.join(format!("frame-{now}"));
        tracing::info!("PT: Ctrl + 0: the frame {now} is written down whole");
        crate::render::pictures::want(&path.with_extension("png"));
        sheet::ask(&path);
    }
    /// Behind a pass that wrote the tables, in its list.
    fn note(l: &ID3D12GraphicsCommandList7, tables: &ID3D12Resource, now: u64) {
        static MIRROR: OnceLock<Option<Mutex<Mirror>>> = OnceLock::new();
        let Some(place) = Self::place(now) else { return };
        let Some(m) = MIRROR.get_or_init(|| Self::new().map(Mutex::new)) else { return };
        let mut m = m.lock().unwrap_or_else(|e| e.into_inner());
        if m.of[place] == now {
            return;
        }
        Self::whole_frame(now);
        let old = std::mem::replace(&mut m.of[place], now);
        let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
        let when = std::mem::replace(&mut m.when[place], ms);
        if old != 0 && now >= old + LATER {
            let mut at = std::ptr::null_mut();
            // SAFETY: a buffer of that many bytes, which the card wrote at least [`LATER`] frames ago.
            let bytes = unsafe { m.back[place].Map(0, None, Some(&mut at)) }.ok().map(|()| unsafe { std::slice::from_raw_parts(at as *const u8, Self::SIZE as usize) }.to_vec());
            if let Some(bytes) = bytes {
                // SAFETY: mapped above.
                unsafe { m.back[place].Unmap(0, Some(&D3D12_RANGE::default())) };
                use std::io::{Seek, SeekFrom, Write};
                let next = u64::from(m.written % Self::MOST) * (16 + Self::SIZE);
                let _ = m.file.seek(SeekFrom::Start(next)).and_then(|_| m.file.write_all(&[old.to_le_bytes(), when.to_le_bytes()].concat())).and_then(|()| m.file.write_all(&bytes));
                m.written += 1;
            }
        }
        let turn = |from: (D3D12_BARRIER_SYNC, D3D12_BARRIER_ACCESS), to: (D3D12_BARRIER_SYNC, D3D12_BARRIER_ACCESS)| {
            let all = D3D12_GLOBAL_BARRIER { SyncBefore: from.0, SyncAfter: to.0, AccessBefore: from.1, AccessAfter: to.1 };
            let group = D3D12_BARRIER_GROUP { Type: D3D12_BARRIER_TYPE_GLOBAL, NumBarriers: 1, Anonymous: D3D12_BARRIER_GROUP_0 { pGlobalBarriers: &all } };
            // SAFETY: an open list; the barrier lives for the call.
            unsafe { l.Barrier(&[group]) };
        };
        let (ours, copy) = ((D3D12_BARRIER_SYNC_COMPUTE_SHADING, D3D12_BARRIER_ACCESS_UNORDERED_ACCESS), (D3D12_BARRIER_SYNC_COPY, D3D12_BARRIER_ACCESS_COPY_SOURCE));
        turn(ours, copy);
        // SAFETY: both buffers live as long as the process, and hold that many bytes.
        unsafe { l.CopyBufferRegion(&m.back[place], 0, tables, Self::AT, Self::SIZE) };
        turn(copy, ours);
    }
}
/// Whether tables of the frame `told` still count in the frame `now`: the views they name are the title's of that time.
fn fresh(told: u64, now: u64) -> bool {
    told != 0 && now.abs_diff(told) <= 2
}
/// The card's address of the tables, while the title has its rays look at materials.
pub(crate) fn tables(now: u64) -> Option<u64> {
    // SAFETY: made whole by `prepare`, and never freed.
    let there = unsafe { TABLES.load(Acquire).as_ref() }?;
    // SAFETY: a live buffer.
    fresh(there.told.load(Relaxed), now).then(|| unsafe { there.buffer.GetGPUVirtualAddress() })
}
struct Own {
    root: ID3D12RootSignature,
    bound: Bound,
    settings: ID3D12PipelineState,
    ready: ID3D12PipelineState,
    grid: ID3D12PipelineState,
    cells_find: ID3D12PipelineState,
    paths: ID3D12PipelineState,
    steps: Steps,
    skin: ID3D12PipelineState,
    fog: ID3D12PipelineState,
    notes: ID3D12PipelineState,
    sun_trace: ID3D12PipelineState,
    sun_compose: ID3D12PipelineState,
    glass: Panes,
    water: Panes,
}
/// The passes of `glass.hlsl`, with a count of groups of their own: the title may
/// run them beside others.
struct Panes {
    find: ID3D12PipelineState,
    tally: ID3D12PipelineState,
    trace: ID3D12PipelineState,
    mix: ID3D12PipelineState,
    orders: ID3D12Resource,
}
/// What `prepare` made.
static OWN: AtomicPtr<Own> = AtomicPtr::new(std::ptr::null_mut());
static REFUSED: AtomicBool = AtomicBool::new(false);
/// Our passes; none while they are being made: the title's own light stays until
/// they are all there.
fn own() -> Option<&'static Own> {
    // SAFETY: made whole by `prepare`, and never freed.
    unsafe { OWN.load(Acquire).as_ref() }
}
/// Makes our passes beside the game, from its start on. The first time a driver
/// sees them it needs half a minute and more for them, and the title closes
/// itself when one frame lasts that long.
pub(crate) fn prepare(device: &ID3D12Device) {
    if only_tables() {
        // (Small programs: a few milliseconds.)
        let made = Bound::new(device, |name| [MATERIALS, SERIES].iter().any(|&hash| table_pass(hash) == Some(name)))
            .and_then(|bound| Ok(Tables { bound, buffer: own_buffer(device, TABLES_SIZE)?, told: AtomicU64::new(0) }));
        match made {
            Ok(made) => {
                TABLES.store(Box::into_raw(Box::new(made)), Release);
                tracing::info!("PT: what the title's materials are made of is told to the traced reflections");
            }
            Err(why) => tracing::warn!("PT: traced reflections go without the rules of the title's materials: {why}"),
        }
    }
    if !enabled() {
        return;
    }
    let device = device.clone();
    let make = move || {
        let start = Instant::now();
        match make_own(&device) {
            Ok(made) => {
                OWN.store(Box::into_raw(Box::new(made)), Release);
                tracing::info!(ms = start.elapsed().as_millis() as u64, "PT: passes ready");
            }
            Err(why) => {
                REFUSED.store(true, Relaxed);
                tracing::warn!("PT: own pipelines refused: {why}");
            }
        }
    };
    if let Err(e) = std::thread::Builder::new().name("pt-prepare".into()).spawn(make) {
        REFUSED.store(true, Relaxed);
        tracing::warn!(%e, "PT: own pipelines refused");
    }
}
fn make_own(device: &ID3D12Device) -> Result<Own, String> {
    let paths = code!("paths");
    // SAFETY: the container holds the root signature it was compiled with.
    let root: ID3D12RootSignature = unsafe { device.CreateRootSignature(0, paths) }.map_err(err("a root signature of ours"))?;
    Ok(Own {
        bound: Bound::new(device, |_| true)?,
        settings: compute(device, &root, code!("settings"))?,
        ready: compute(device, &root, code!("ready"))?,
        grid: compute(device, &root, code!("grid"))?,
        cells_find: compute(device, &root, code!("cellsFind"))?,
        paths: compute(device, &root, paths)?,
        steps: Steps::new(device, &root)?,
        skin: compute(device, &root, code!("skin"))?,
        fog: compute(device, &root, code!("fog"))?,
        notes: compute(device, &root, code!("notes"))?,
        sun_trace: compute(device, &root, code!("sunTrace"))?,
        sun_compose: compute(device, &root, code!("sunCompose"))?,
        glass: Panes {
            find: compute(device, &root, code!("glassFind"))?,
            tally: compute(device, &root, code!("glassTally"))?,
            trace: compute(device, &root, code!("glassTrace"))?,
            mix: compute(device, &root, code!("glassMix"))?,
            orders: own_buffer(device, 256)?,
        },
        water: Panes {
            find: compute(device, &root, code!("waterFind"))?,
            tally: compute(device, &root, code!("waterTally"))?,
            trace: compute(device, &root, code!("waterTrace"))?,
            mix: compute(device, &root, code!("waterMix"))?,
            orders: own_buffer(device, 256)?,
        },
        root,
    })
}

/// What dispatches wrote is there for those that follow, and for the card's front end that reads counts.
fn everything(l: &ID3D12GraphicsCommandList7) {
    let sync = D3D12_BARRIER_SYNC_COMPUTE_SHADING | D3D12_BARRIER_SYNC_EXECUTE_INDIRECT;
    let all = D3D12_GLOBAL_BARRIER {
        SyncBefore: sync,
        SyncAfter: sync,
        AccessBefore: D3D12_BARRIER_ACCESS_UNORDERED_ACCESS | D3D12_BARRIER_ACCESS_INDIRECT_ARGUMENT,
        AccessAfter: D3D12_BARRIER_ACCESS_UNORDERED_ACCESS | D3D12_BARRIER_ACCESS_SHADER_RESOURCE | D3D12_BARRIER_ACCESS_INDIRECT_ARGUMENT,
    };
    let group = D3D12_BARRIER_GROUP { Type: D3D12_BARRIER_TYPE_GLOBAL, NumBarriers: 1, Anonymous: D3D12_BARRIER_GROUP_0 { pGlobalBarriers: &all } };
    // SAFETY: an open list; the barrier lives for the call.
    unsafe { l.Barrier(&[group]) };
}

/// The list passes of ours go into, which has the renderer's view heap bound.
struct Host<'a> {
    list: &'a ID3D12GraphicsCommandList7,
    /// The engine's context that records, and with the frame: ours are cut into several where the engine's is one.
    number: u64,
    once: u64,
    rays: &'a Rays,
}

/// What a pass needs that reads the title's views: the words its lists hold, in `bind.hlsli`'s order.
pub(crate) type Words = [u32; 24];
/// (table's root parameter, entry) of each word.
type Takes = &'static [(u8, u32)];

const GATHER: Takes = &[(1, 18), (1, 17), (1, 3), (0, 23), (0, 86), (0, 94), (1, 5), (0, 100), (0, 58), (1, 8), (1, 10)];
/// What the program of each material says of it ([`KINDS`]), by its number as its dispatches name it. 0: not met yet.
static TOLD: [AtomicU32; 512] = [const { AtomicU32::new(0) }; 512];
/// The next four of [`TOLD`] for "materials", which writes them down for good: each its number, the highest bit set, and what
/// is said of it. Again and again in turn, for what they are written in is made anew at times.
fn told() -> [u32; 8] {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let from = NEXT.load(Relaxed);
    let mut words = [0; 8];
    let mut pairs = words.chunks_exact_mut(2);
    for number in (from..from + 512).map(|n| n % 512) {
        let kind = TOLD[number as usize].load(Relaxed);
        if kind == 0 {
            continue;
        }
        let Some(pair) = pairs.next() else { break };
        pair.copy_from_slice(&[number | 0x8000_0000, kind]);
        NEXT.store(number + 1, Relaxed);
    }
    words
}
/// What program resolves the material of each number, as far as the log was told.
static RESOLVES: [AtomicU64; 512] = [const { AtomicU64::new(0) }; 512];
/// Of a dispatch with the numbers of its groups at `address`, for the material `number` as the title has it if it is a resolve
/// program at all. Their numbers of groups stand 32 bytes apart, in the order of the materials.
fn learn(hash: u64, number: u32, address: u64) {
    static PLAIN: AtomicU64 = AtomicU64::new(0);
    if number >= 512 {
        return;
    }
    if let Ok(at) = KINDS.binary_search_by_key(&hash, |&(program, _)| program) {
        TOLD[number as usize].store(KINDS[at].1, Relaxed);
    }
    if hash == MATERIALS {
        PLAIN.store(address.wrapping_sub(32 * u64::from(number)), Relaxed);
    }
    if address.wrapping_sub(PLAIN.load(Relaxed)) == 32 * u64::from(number) && RESOLVES[number as usize].swap(hash, Relaxed) != hash {
        tracing::info!(number, program = %format_args!("{hash:016x}"), "PT: a material's program");
    }
}
/// What of the views of the program `hash` is asked for before its dispatch.
fn takes_before(hash: u64) -> Option<Takes> {
    Some(match hash {
        PROBE_TRACE => &[(0, 19)],
        LIGHTS => &[
            (1, 15), (0, 94), (1, 14), (0, 17), (1, 1), (0, 26), (0, 25), (0, 20), (0, 27), (0, 31), (0, 68), (0, 67), (0, 83), (0, 90),
            // Its stored light of the last frame: the list of probes, their light, how far they see.
            (0, 2), (0, 32), (0, 62),
        ],
        SUN_RECORDS => &[(0, 8), (0, 1), (0, 21)],
        MATERIALS => &[
            (0, 81), (0, 2), (0, 83), (0, 68), (0, 52), (0, 44), (0, 80), (0, 38), (0, 22), (0, 14), (0, 26), (0, 43), (0, 45), (0, 31),
            (0, 93), (0, 47),
        ],
        SERIES => &[(1, 7)],
        _ if HAIR.contains(&hash) => &[(0, 21), (0, 74), (0, 53), (0, 168)],
        LAMP_SHADOWS => &[(1, 4), (0, 110), (0, 146)],
        PANES => &[(0, 129), (1, 20), (0, 22), (1, 1), (0, 117)],
        WATERS => &[(0, 129), (1, 19), (0, 22), (1, 1), (1, 12), (1, 4)],
        SUN_FIRST => &[(1, 4), (1, 0), (1, 8), (0, 42), (0, 52), (0, 63), (0, 62)],
        GATHER_A | GATHER_B => GATHER,
        _ => return None,
    })
}
/// The same, behind it.
fn takes_after(hash: u64) -> Option<Takes> {
    Some(match hash {
        HAZE => &[(0, 101), (0, 8), (1, 3), (1, 4), (1, 7), (1, 10), (1, 12)],
        MOTION => &[(1, 28), (0, 123), (0, 120), (1, 8), (0, 58), (1, 20), (1, 21), (1, 22), (1, 23), (1, 26), (1, 0), (0, 65)],
        MATTER => &[(0, 73), (0, 146), (0, 158), (0, 94), (0, 125)],
        GLEAM_FILTER | WATERS => &[(0, 129), (1, 16), (1, 18)],
        GLEAM_BLUR => &[(0, 129), (1, 5), (1, 6)],
        CONES => &[(1, 7)],
        PROBES => &[(1, 8), (1, 5)],
        TILES => &[(1, 4), (1, 10)],
        PANE_TILES => &[(1, 4)],
        PANES => &[(0, 129), (1, 17), (1, 19)],
        LAMP_TILES => &[(0, 27), (1, 1)],
        SUN_LAST => &[],
        _ => return None,
    })
}
/// A dispatch of the title's that passes of ours go with.
struct Beside<'a> {
    list: &'a Host<'a>,
    own: &'static Own,
    world: &'static ID3D12Resource,
    words: Words,
    shifts: u64,
}
type Job = (&'static str, [u32; 3]);
const EVERY: [u32; 3] = [FULL.0, FULL.1, 1];
impl Beside<'_> {
    /// Runs these passes, one after another.
    fn run(&self, jobs: &[Job]) {
        self.own.bound.run(self.list.list, self.world, &self.words, self.shifts, jobs);
    }
}

/// Before a dispatch of the title's that is bound. True if the list's compute state is another afterwards.
fn before(at: Beside, hash: u64) -> bool {
    match hash {
        PROBE_TRACE => at.run(&[("records", [1, 1, 1])]),
        LIGHTS => {
            static LAST: AtomicU64 = AtomicU64::new(0);
            if LAST.swap(at.list.once, Relaxed) == at.list.once {
                return false;
            }
            at.run(&[
                ("lampsBegin", [1, 1, 1]),
                ("lampsMask", [64, 1, 1]),
                ("lampsCopy", [4, 1, 1]),
                ("sky", [4, 4, 1]),
                ("clouds", [32, 32, 1]),
                ("skyFine", [32, 32, 1]),
            ]);
        }
        SUN_RECORDS => at.run(&[("sunRecords", [1, 1, 1])]),
        // Each time: the tables may move from frame to frame.
        MATERIALS => at.run(&[("materials", [1, 1, 1])]),
        SERIES => at.run(&[("series", [1, 1, 1])]),
        _ if HAIR.contains(&hash) => at.run(&[("hair", [1, 1, 1])]),
        LAMP_SHADOWS => at.run(&[("nightInputs", [1, 1, 1])]),
        PANES => {
            PANES_DONE.store(0, Relaxed);
            if WHOLE.load(Relaxed) & 4 == 0 || GLASS.load(Relaxed) == 0 {
                return false;
            }
            at.run(&[("glassInputs", EVERY)]);
            panes(&at, 0);
        }
        WATERS => {
            WATERS_DONE.store(0, Relaxed);
            let how = WATER.load(Relaxed);
            if WHOLE.load(Relaxed) & 4 == 0 || how == 0 {
                return false;
            }
            at.run(&[("waterBegin", [1, 1, 1]), ("waterInputs", EVERY)]);
            panes(&at, how);
        }
        SUN_FIRST => return sun(&at),
        _ => return gather(&at, hash),
    }
    true
}

/// What every pass of ours on its own root signature binds.
fn own_root(list: &Host, own: &Own, w: &ID3D12Resource, at: [u64; 5], shifts: u64, words: &[u32; 16]) {
    let [scene, instances, scene1, instances1, pool] = at;
    let l = list.list;
    crash::step(l, "PT");
    // SAFETY: the title's view heap is bound; our root signature indexes it as
    // the title's own ray tracing passes do. All buffers outlive the list.
    unsafe {
        l.SetComputeRootSignature(&own.root);
        l.SetComputeRootUnorderedAccessView(1, w.GetGPUVirtualAddress());
        l.SetComputeRootUnorderedAccessView(2, instances);
        l.SetComputeRootUnorderedAccessView(3, pool);
        l.SetComputeRootUnorderedAccessView(4, w.GetGPUVirtualAddress());
        l.SetComputeRootShaderResourceView(5, scene);
        l.SetComputeRootShaderResourceView(6, shifts);
        l.SetComputeRootShaderResourceView(7, scene1);
        l.SetComputeRootUnorderedAccessView(8, instances1);
        l.SetComputeRoot32BitConstants(0, 16, words.as_ptr().cast(), 0);
    }
}
/// The near top levels as this list may read them.
fn scenes(list: &Host) -> Option<([u64; 5], bool)> {
    let rays = list.rays;
    let there = |at: u64| rays.at(at).filter(|(_, built)| built.is_some()).and_then(|_| Some((at, rays.pool() + rays.beside(at)?)));
    let (scene, instances) = there(SCENE.load(Relaxed))?;
    let near = there(SCENE1.load(Relaxed));
    let (scene1, instances1) = near.unwrap_or((scene, instances));
    Some(([scene, instances, scene1, instances1, rays.pool()], near.is_some()))
}
fn sun_words(c: &Control, second: bool) -> [u32; 16] {
    let mut words = [0u32; 16];
    words[0] = c.fine.to_bits();
    words[1] = if c.trees == 3 { 1 } else { c.trees };
    words[4] = if c.on { c.sun } else { 0.0 }.to_bits();
    words[5] = c.split.to_bits();
    words[7] = u32::from(second) | u32::from(c.first) << 26 | u32::from(c.trees == 3) << 29;
    words[13] = c.sun_reach.to_bits();
    words
}
/// The last list whose title shadow passes ours is laid over.
static SUN_LIST: AtomicU64 = AtomicU64::new(0);
/// Before the first of the title's shadow mask passes: what they read.
fn sun(at: &Beside) -> bool {
    SUN_LIST.store(0, Relaxed);
    let c = *CONTROL.lock().unwrap_or_else(|e| e.into_inner());
    if WHOLE.load(Relaxed) == 0 || !c.on || c.sun <= 0.0 {
        return false;
    }
    at.run(&[("sunInputs", [1, 1, 1])]);
    SUN_LIST.store(at.list.number, Relaxed);
    true
}
/// After the last of them: a ray to the sun where they found it lit, one to
/// what is near for each pixel, and ours over the title's.
fn sun_over(list: &Host, shifts: u64) -> bool {
    if SUN_LIST.swap(0, Relaxed) != list.number {
        return false;
    }
    let c = *CONTROL.lock().unwrap_or_else(|e| e.into_inner());
    if c.sun <= 0.0 {
        return false;
    }
    let (Some(own), Some(w), Some((at, second))) = (own(), world(), scenes(list)) else { return false };
    everything(list.list);
    own_root(list, own, w, at, shifts, &sun_words(&c, second));
    let l = list.list;
    // SAFETY: as in `own_root`; the depth, the normals and the mask are what
    // the title's dispatches before this used, in this list.
    unsafe {
        l.SetPipelineState(&own.sun_trace);
        l.Dispatch(FULL.0, FULL.1, 1);
        everything(l);
        l.SetPipelineState(&own.sun_compose);
        l.Dispatch(FULL.0, FULL.1, 1);
        everything(l);
    }
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| tracing::info!(second, "PT: first sun pass"));
    everything(list.list);
    true
}

/// The lists ours of the glass and of the water were last recorded in.
static PANES_DONE: AtomicU64 = AtomicU64::new(0);
static WATERS_DONE: AtomicU64 = AtomicU64::new(0);
/// What windows and windscreens mirror (`glass.hlsl`); `glassPut` brings it into
/// the title's picture of it after the title's own pass.
/// `water`: 0 for the glass, else as [`WATER`] has it.
fn panes(beside: &Beside, water: u32) {
    let &Beside { list, own, world: w, shifts, .. } = beside;
    let c = *CONTROL.lock().unwrap_or_else(|e| e.into_inner());
    let Some((at, near)) = scenes(list) else { return };
    let mut words = words(&c, WHOLE.load(Relaxed), CUT.load(Relaxed), near);
    words[14] |= EARLY;
    if water != 0 {
        words[1] = water;
    }
    own_root(list, own, w, at, shifts, &words);
    // SAFETY: as in `own_root`.
    unsafe { pane_passes(list.list, own, if water != 0 { &own.water } else { &own.glass }, water != 0, &words) };
    static ONCE: std::sync::Once = std::sync::Once::new();
    static WET: std::sync::Once = std::sync::Once::new();
    if water != 0 {
        WET.call_once(|| tracing::info!(near, water = water & 3, "PT: first water"));
        WATERS_DONE.store(list.number, Relaxed);
    } else {
        ONCE.call_once(|| tracing::info!(near, "PT: first glass"));
        PANES_DONE.store(list.number, Relaxed);
    }
}
/// # Safety
/// `l` is open with our root signature and its arguments set (`own_root`), and
/// `glassInputs` has run.
unsafe fn pane_passes(l: &ID3D12GraphicsCommandList7, own: &Own, g: &Panes, wet: bool, words: &[u32; 16]) {
    // SAFETY: the caller's; the counts are written by the tally alone and read
    // by the card's front end after it.
    unsafe {
        let go = |state: &ID3D12PipelineState, x: u32, y: u32| {
            l.SetPipelineState(state);
            l.Dispatch(x, y, 1);
            everything(l);
        };
        l.SetComputeRootUnorderedAccessView(4, g.orders.GetGPUVirtualAddress());
        go(&own.ready, 1, 1);
        if words[14] & GRID != 0 {
            go(&own.grid, 48 / 8, 48 * 12 / 8);
        }
        go(&g.find, FULL.0, FULL.1);
        go(&g.tally, 1, 1);
        // (water: not every pixel has a ray, but each is mixed)
        for (state, at) in [(&g.trace, 0), (&g.mix, if wet { 16 } else { 0 })] {
            l.SetPipelineState(state);
            l.ExecuteIndirect(&own.steps.indirect, 1, &g.orders, at, None, 0);
            everything(l);
        }
    }
}

/// All of a frame's light, before the title's first gather of it.
fn gather(beside: &Beside, hash: u64) -> bool {
    let &Beside { list, own, world: w, shifts, .. } = beside;
    // Once per frame, before its first gather: both are in one list. (Lists
    // are recorded side by side: no count of frames holds here.)
    static DONE: AtomicU64 = AtomicU64::new(0);
    static FRAMES: AtomicU64 = AtomicU64::new(0);
    if SCENES.load(Relaxed) == 0 || DONE.swap(list.once, Relaxed) == list.once {
        return false;
    }
    let frame = FRAMES.fetch_add(1, Relaxed);
    let c = control(frame);
    let Some((at, near)) = scenes(list) else { return false };
    let whole = whole(&c);
    if WHOLE.swap(whole, Relaxed) != whole {
        tracing::info!(whole, why = hindered(), "PT: way");
    }
    let cut = cut(&c, whole);
    if CUT.swap(cut, Relaxed) != cut {
        tracing::info!(cut, "PT: left out");
    }
    // Beside the title's own picture its own rays are needed.
    GLASS.store(if c.glass == 2 && (c.split > 0.0 || c.strength != 1.0) { 1 } else { c.glass }, Relaxed);
    let sixteenths = |v: f32| ((v * 16.0).round() as u32).min(255);
    WATER.store(if c.water == 0 { 0 } else { c.water | ((c.see * 63.0).round() as u32).min(63) << 2 | sixteenths(c.wet) << 8 | sixteenths(c.glints) << 16 | sixteenths(c.drown) << 24 }, Relaxed);
    if whole == 0 {
        FOG.store(false, Relaxed);
        return false;
    }
    beside.run(&[("gbufferFull", EVERY)]);
    if whole & 2 != 0 {
        beside.run(&[("lampsSame", [4, 1, 1])]);
    }
    beside.run(&[("begin", [1, 1, 1])]);
    if whole & 4 != 0 {
        beside.run(&[("paint", EVERY)]);
    }
    let haze = c.fog > 0.0 && c.split == 0.0;
    FOG.store(haze, Relaxed);
    if frame == 0 {
        tracing::info!("PT: first frame, before {hash:016x}");
    }
    let shot = notes(frame);
    let words = words(&c, whole, cut, near);
    let l = list.list;
    own_root(list, own, w, at, shifts, &words);
    // SAFETY: as in `own_root`.
    unsafe {
        passes(l, own, &words, haze.then_some(c.fog), &|name| crash::step(l, name));
        if let Some(shot) = shot {
            l.SetComputeRootUnorderedAccessView(4, shot);
            l.SetPipelineState(&own.notes);
            l.Dispatch(1, 1, 1);
            everything(l);
        }
    }
    true
}

/// All the light of a frame, from what the picture shows to what lies in the
/// private buffer for the title's own passes to take.
/// # Safety
/// `l` is open with our root signature and its arguments set (`own_root`).
unsafe fn passes(l: &ID3D12GraphicsCommandList7, own: &Own, words: &[u32; 16], haze: Option<f32>, mark: &dyn Fn(&'static str)) {
    // SAFETY: the caller's.
    unsafe {
        let go = |state: &ID3D12PipelineState, x: u32, y: u32, z: u32| {
            l.SetPipelineState(state);
            l.Dispatch(x, y, z);
            everything(l);
        };
        go(&own.settings, 1, 1, 1);
        go(&own.ready, 1, 1, 1);
        if words[14] & HINTED != 0 {
            mark("PT hints");
            go(&own.steps.hints, 256, (HINTS / 256) as u32, 1);
        }
        if words[14] & GRID != 0 {
            mark("PT lamp grid");
            go(&own.grid, 48 / 8, 48 * 12 / 8, 1);
        }
        let s = &own.steps;
        if words[14] & CACHE != 0 {
            mark("PT cells find");
            go(&own.cells_find, (CELLS / 64) as u32, 1, 1);
            mark("PT cells aim");
            go(&s.cells_aim, 64, (CELLS_LIT / 64 / 64) as u32, 1);
            s.rays(l, mark, ["PT cells shoot", "PT cells shade", "PT cells leaf sun", "PT cells go on"]);
            mark("PT cells settle");
            go(&s.cells_settle, 64, (CELLS_LIT / 64 / 64) as u32, 1);
            go(&s.tally_none, 1, 1, 1);
        }
        if words[14] & REFERENCE != 0 {
            mark("PT paths");
            go(&own.paths, FULL.0, FULL.1, 1);
        } else {
            mark("PT aim");
            go(&s.aim, FULL.0, FULL.1, 1);
            for part in 0..(RAYS / PIXELS) as u32 {
                l.SetComputeRoot32BitConstants(0, 1, [words[6] | part << 24].as_ptr().cast(), 6);
                s.rays(l, mark, ["PT shoot", "PT shade", "PT leaf sun", "PT go on"]);
            }
            l.SetComputeRoot32BitConstants(0, 1, [words[6]].as_ptr().cast(), 6);
            mark("PT settle");
            go(&s.settle, FULL.0, FULL.1, 1);
        }
        mark("PT choose");
        go(&s.choose, FULL.0, FULL.1, 1);
        mark("PT look");
        go(&s.look, FULL.0, FULL.1, 1);
        // The haze has nothing to do with the picture: it runs beside "mix".
        if let Some(haze) = haze {
            mark("PT haze and mix");
            l.SetComputeRoot32BitConstants(0, 1, [words[0].min(2)].as_ptr().cast(), 0);
            l.SetComputeRoot32BitConstants(0, 1, [haze.to_bits()].as_ptr().cast(), 11);
            l.SetPipelineState(&own.fog);
            l.Dispatch(16, 9, 6);
            l.SetComputeRoot32BitConstants(0, 1, [words[0]].as_ptr().cast(), 0);
            l.SetComputeRoot32BitConstants(0, 1, [words[11]].as_ptr().cast(), 11);
        } else {
            mark("PT mix");
        }
        go(&s.mix, FULL.0, FULL.1, 1);
        if words[14] & REFERENCE == 0 {
            mark("PT even");
            go(&s.even_find, FULL.0, FULL.1, 1);
            go(&s.even, FULL.0, FULL.1, 1);
        }
        mark("PT skin");
        go(&own.skin, FULL.0, FULL.1, 1);
    }
}

/// Switches of `tune` (`trace.hlsl`).
const CACHE: u32 = 0x200;
const REFERENCE: u32 = 0x400;
const PICTURE: u32 = 0x800;
const HALF: u32 = 0x1000;
const GRID: u32 = 0x2000;
const HINTED: u32 = 0x4000;
const EARLY: u32 = 0x8000;
/// The settings as the passes of ours read them.
fn words(c: &Control, whole: u32, cut: u32, near: bool) -> [u32; 16] {
    let part = |v: f32, bit: u32| ((v * 100.0).round() as u32).min(1023) << bit;
    let grid = if c.grid && c.lamps { GRID } else { 0 };
    let tune = if c.still {
        REFERENCE | c.sheets.min(2) << 3 | grid
    } else {
        c.restir.min(5) | c.sheets.min(2) << 3 | c.share.min(4) << 6 | grid
            | if c.cache { CACHE } else { 0 }
            | if c.reuse { PICTURE } else { 0 }
            | if c.half { HALF } else { 0 }
            | if c.hints { HINTED } else { 0 }
    };
    [
        if c.still { 8 } else { c.bounces },
        c.samples,
        c.plants.to_bits(),
        part(c.deep, 0) | part(c.green, 10) | part(c.veil, 20),
        c.strength.to_bits(),
        c.split.to_bits(),
        whole | ((c.merge * 100.0) as u32) << 8 | cut << 16 | ((c.sharp * 50.0).round() as u32) << 26,
        u32::from(near) | u32::from(c.hair > 0) << 1 | u32::from(c.tight) << 2 | c.folds << 3 | c.eyes << 8 | ((c.gloss * 10.0).round() as u32).min(1023) << 16 | u32::from(c.first) << 26
            | u32::from(c.calm) << 27
            | u32::from(c.hair > 1) << 28
            | u32::from(c.metals) << 30
            | u32::from(c.bounced && !c.still) << 31,
        c.far.to_bits(),
        c.clamp.to_bits(),
        c.gap.to_bits(),
        c.hedge.to_bits(),
        c.reach.to_bits(),
        c.sun_reach.to_bits(),
        tune | ((c.least * 500.0).round() as u32).min(255) << 16 | ((c.outdoor * 100.0).round() as u32).min(255) << 24,
        c.picks | c.cells * 16 << 8 | ((c.shade * 100.0).round() as u32).min(255) << 20 | c.bulbs << 28,
    ]
}

/// The passes that go behind a dispatch of the title's, as the frame stands.
fn jobs_after(hash: u64, number: u64) -> &'static [Job] {
    let whole = WHOLE.load(Relaxed);
    let glass = if hash == PANE_TILES { GLASS.load(Relaxed) } else { 0 };
    match hash {
        HAZE if whole != 0 && FOG.load(Relaxed) => &[("fogLight", EVERY)],
        MOTION if whole != 0 => &[
            ("putLight", EVERY),
            ("putWaves", [FULL.0 / 2, FULL.1 / 2, 1]),
        ],
        MATTER if whole != 0 => &[("matter", EVERY)],
        GLEAM_FILTER if whole & 4 != 0 => &[("putGleam", EVERY)],
        GLEAM_BLUR if whole & 4 != 0 => &[("putGleamB", EVERY)],
        CONES if whole & 4 != 0 => &[("wideCone", EVERY)],
        PROBES if CUT.load(Relaxed) & 1 != 0 => &[("noProbes", [64, 32, 1])],
        TILES if CUT.load(Relaxed) & 2 != 0 => &[("noTiles", [1, 1, 1])],
        PANE_TILES if whole & 4 != 0 && glass == 2 => &[("noPanes", [1, 1, 1])],
        PANES if PANES_DONE.swap(0, Relaxed) == number => &[("glassPut", EVERY)],
        WATERS if WATERS_DONE.swap(0, Relaxed) == number => &[("waterPut", EVERY)],
        LAMP_TILES if whole & 2 != 0 => &[
            ("lampsNone", [1, 1, 1]),
            ("lampsKnown", [16, 1, 1]),
            ("lampsTaken", [60, 34, 1]),
        ],
        _ => &[],
    }
}

// -------------------------------------------------------------- the recorder
impl Recorder {
    /// The words of `takes` as the title's program is given them. None, and said once, if one is not there.
    ///
    /// # Safety
    /// Behind [`Recorder::arguments`] for the dispatch.
    unsafe fn pt_words(&mut self, pipe: Pipe, hash: u64, takes: Takes) -> Option<Words> {
        // SAFETY: the caller's, all the way down.
        unsafe {
            let roots = pipe.roots(self.ctx)?;
            let mut words = [0; 24];
            for (w, &(param, entry)) in words.iter_mut().zip(takes) {
                let i = roots.table_at(param);
                let cell = i.map_or(EMPTY, |i| self.cell(1, i, entry));
                let (Some(i), true) = (i, cell.record != 0) else {
                    self.r.why_of("PT: a view of the title's is not in its tables, a pass is left out", || format!("{hash:016x}: entry {entry} of table {param}"));
                    return None;
                };
                let slot = self.slot_of(1, i, entry);
                self.bring(slot);
                let r = self.shared();
                if let Some(touch) = self.touch() {
                    match r.views.texture_in(slot) {
                        0 => {
                            let (va, len, unordered) = r.views.bytes_in(slot);
                            touch.bytes(va, len, unordered);
                        }
                        // (Of the title's tables the second has what it writes.)
                        texture if param == 1 => touch.writes.push(texture),
                        texture => touch.reads(texture, By::Ours),
                    }
                }
                *w = if cell.short != 0 { cell.short } else { self.r.views.word(slot, false) };
            }
            Some(words)
        }
    }

    /// Learns which material the dispatch that comes is for ([`learn`]): the title's resolve programs find it in the seventh of their words.
    ///
    /// # Safety
    /// As [`Recorder::dispatch`], in front of it.
    pub(super) unsafe fn pt_learns(&self, pipe: Pipe, plan: &Plan, address: u64) {
        let Some(hash) = self.hashes()[0] else { return };
        let from = plan.stages.iter().find_map(|s| s.words.as_ref()?.from.iter().find(|&&(i, _)| i == 6));
        if let Some(&(_, Source::Constant { dword, .. })) = from {
            learn(hash, ctx!(self, pipe.values().1 + 4 * dword as usize, u32), address);
        }
    }

    /// Passes of ours in front of a dispatch of the title's, which is bound. True if it must be bound again.
    ///
    /// # Safety
    /// As [`Recorder::dispatch`], behind [`Recorder::arguments`].
    pub(super) unsafe fn pt_before(&mut self, list: &ID3D12GraphicsCommandList7, pipe: Pipe) -> bool {
        let Some(hash) = self.hashes()[0] else { return false };
        if only_tables() {
            // SAFETY: the caller's.
            return unsafe { self.pt_tables(list, pipe, hash) };
        }
        let Some((takes, own, world)) = takes_before(hash).and_then(|takes| Some((takes, own()?, world()?))) else { return false };
        // SAFETY: the caller's.
        let Some(mut words) = (unsafe { self.pt_words(pipe, hash, takes) }) else { return false };
        if hash == MATERIALS {
            words[16..24].copy_from_slice(&told());
        }
        // SAFETY: the caller's.
        unsafe { self.traces() };
        self.tracker.emit(list);
        let r = self.shared();
        let host = self.pt_host(list, r);
        before(Beside { list: &host, own, world, words, shifts: r.views.shifts_va() }, hash)
            && self.pt_ran(matches!(hash, GATHER_A | GATHER_B | PANES | WATERS))
    }

    /// [`Self::pt_before`] for [`only_tables`].
    ///
    /// # Safety
    /// As there.
    unsafe fn pt_tables(&mut self, list: &ID3D12GraphicsCommandList7, pipe: Pipe, hash: u64) -> bool {
        // SAFETY: made whole by `prepare`, and never freed.
        let Some((name, there)) = table_pass(hash).zip(unsafe { TABLES.load(Acquire).as_ref() }) else { return false };
        let Some(takes) = takes_before(hash) else { return false };
        // SAFETY: the caller's.
        let Some(mut words) = (unsafe { self.pt_words(pipe, hash, takes) }) else { return false };
        if hash == MATERIALS {
            words[16..24].copy_from_slice(&told());
        }
        self.tracker.emit(list);
        let r = self.shared();
        there.bound.run(list, &there.buffer, &words, r.views.shifts_va(), &[(name, [1, 1, 1])]);
        if hash == MATERIALS {
            Mirror::note(list, &there.buffer, r.space.frames().max(1));
        }
        if hash == MATERIALS && there.told.swap(r.space.frames().max(1), Relaxed) == 0 {
            tracing::info!("PT: first tables of the title's materials");
        }
        // SAFETY: a live buffer.
        self.pt_wrote(false, unsafe { there.buffer.GetGPUVirtualAddress() }, TABLES_SIZE)
    }

    /// The same behind it, whose tables still stand; what is bound next is bound whole.
    ///
    /// # Safety
    /// As [`Recorder::dispatch`], behind the title's own.
    pub(super) unsafe fn pt_after(&mut self, list: &ID3D12GraphicsCommandList7, pipe: Pipe) {
        let Some(hash) = self.hashes()[0] else { return };
        let r = self.shared();
        let shifts = r.views.shifts_va();
        let host = self.pt_host(list, r);
        if hash == SUN_LAST {
            // SAFETY: the caller's.
            unsafe { self.traces() };
            self.tracker.emit(list);
            if sun_over(&host, shifts) {
                self.pt_ran(true);
            }
            return;
        }
        // SAFETY: the caller's.
        unsafe { self.keep_water(Pipe::Compute, hash) };
        let jobs = jobs_after(hash, self.ctx() as u64);
        if jobs.is_empty() {
            return;
        }
        let (Some(takes), Some(own), Some(world)) = (takes_after(hash), own(), world()) else { return };
        // SAFETY: the caller's.
        let Some(words) = (unsafe { self.pt_words(pipe, hash, takes) }) else { return };
        Beside { list: &host, own, world, words, shifts }.run(jobs);
        self.pt_ran(false);
    }

    fn pt_host<'a>(&self, list: &'a ID3D12GraphicsCommandList7, r: &'a Renderer) -> Host<'a> {
        let number = self.ctx() as u64;
        Host { list, number, once: number ^ r.space.frames() << 48, rays: &r.rays }
    }

    /// The list has our root signature and pipeline now, and wrote what the title's barriers do not speak of. `finds`: it reads views whose numbers lists
    /// before it left in our buffer, so nobody knows here what it is at, and it waits for the end of the frame before.
    fn pt_ran(&mut self, finds: bool) -> bool {
        buffer().is_none_or(|world| self.pt_wrote(finds, world, WORLD))
    }

    fn pt_wrote(&mut self, finds: bool, world: u64, size: u64) -> bool {
        if let Some(open) = &mut self.open {
            open.paths = true;
            crash::steps_of(open);
        }
        if let Some(touch) = self.touch() {
            touch.ours |= finds;
            touch.bytes(world, size, true);
        }
        self.state = 0;
        self.sets[1].anew(0);
        self.tracker.memory();
        self.worked = true;
        true
    }

    /// Whether the dispatch that is bound is left out: ours stands in its place.
    pub(super) fn pt_skips(&self) -> bool {
        self.hashes()[0].is_some_and(skips)
    }

    /// The structure that dispatch traces at an entry of its table.
    pub(super) fn pt_scene(&self, entry: u32, title: u64) -> u64 {
        self.hashes()[0].map_or(title, |hash| scene(hash, entry, title, self.r.rays.nothing))
    }
}

// ------------------------------------------------------------------- the log
/// Where the card writes its counts for us to read, mapped for good, and the frame that asked for them last (0: none).
struct Shot {
    _buffer: ID3D12Resource,
    va: u64,
    at: usize,
    frame: u64,
}
static SHOT: Mutex<Option<Shot>> = Mutex::new(None);
/// So many frames later the card is through with the list.
const LATER: u64 = 30;
/// Now and then, or when `request.txt` asks: what the passes counted. The address for it.
fn notes(frame: u64) -> Option<u64> {
    let mut shot = SHOT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(shot) = shot.as_mut().filter(|s| s.frame != 0) {
        if frame >= shot.frame + LATER {
            // SAFETY: mapped bytes of that many; nobody writes them any more.
            let bytes = unsafe { std::slice::from_raw_parts(shot.at as *const u8, DUMP) }.to_vec();
            let of = std::mem::take(&mut shot.frame);
            let _ = std::thread::Builder::new().name("pt-log".into()).spawn(move || tell(&bytes, of));
        }
        return None;
    }
    let asked = frame % 4 == 0 && folder().is_some_and(|d| std::fs::remove_file(d.join("request.txt")).is_ok());
    if !asked && frame % 600 != 60 {
        return None;
    }
    if shot.is_none() {
        *shot = Some(readable(&card::get()?.device).inspect_err(|why| tracing::warn!("PT: {why}")).ok()?);
    }
    let shot = shot.as_mut()?;
    shot.frame = frame;
    Some(shot.va)
}
/// A buffer in ordinary memory that programs write.
fn readable(device: &ID3D12Device) -> Result<Shot, String> {
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_CUSTOM, CPUPageProperty: D3D12_CPU_PAGE_PROPERTY_WRITE_BACK, MemoryPoolPreference: D3D12_MEMORY_POOL_L0, ..Default::default() };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: DUMP as u64,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        ..Default::default()
    };
    let mut made: Option<ID3D12Resource> = None;
    let mut at = std::ptr::null_mut();
    // SAFETY: a plain creation; mapped for as long as it lives.
    unsafe {
        device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COMMON, None, &mut made).map_err(err("a buffer for our counts"))?;
        let buffer = made.ok_or("no buffer for our counts")?;
        buffer.Map(0, None, Some(&mut at)).map_err(err("our counts"))?;
        Ok(Shot { va: buffer.GetGPUVirtualAddress(), _buffer: buffer, at: at as usize, frame: 0 })
    }
}
fn tell(bytes: &[u8], frame: u64) {
    let word = |i: usize| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap());
    let real = |i: usize| f32::from_bits(word(i));
    tracing::info!(
        frame, tick = word(0), full = ?[word(16), word(20)], still = word(24), exposure = real(28), level = real(124),
        clouds = ?[real(380), real(368), real(372)], theirs = ?[real(1008), real(1012), real(1016), real(1020)], memory = real(996),
        records = ?[word(32), word(36), word(40), word(44)], sun = ?[real(48), real(52), real(56)], sun_on = word(60),
        sun_rgb = ?[real(64), real(68), real(72)], lamps = word(76), lamp_tick = word(92), sky_tick = word(96),
        camera = ?[real(80), real(84), real(88)], rays = word(384), sky = word(388), looks = word(392),
        cells_lit = word(2176), cells = word(2180), "PT: statistics"
    );
    let base = 1024;
    let marks = word(base + 128);
    let order: Vec<u32> = (0..marks.min(64)).map(|i| word(base + 132 + 4 * ((marks - marks.min(64) + i) as usize & 63))).map(|v| v & 255).collect();
    let n = word(base + 472).max(1) as f32 * 4096.0;
    let mean = |at: usize| word(base + at) as f32 / n;
    // The numbers of the materials no rule is known for, as far as rays met them.
    let unknown: Vec<usize> = (0..512).filter(|n| word(base + 1088 + n / 32 * 4) >> (n % 32) & 1 != 0).collect();
    tracing::info!(?unknown, "PT: materials without a rule");
    // Panes that rays went through, vehicles, and materials without a rule.
    for at in (0..8).map(|i| 4096 + i * 256).filter(|&at| word(at) != 0) {
        let record: Vec<String> = (0..28).map(|i| format!("{:x}", word(at + 8 + i * 4))).collect();
        let constants: Vec<String> = (0..32).map(|i| at + 120 + i * 4).map(|i| if (1e-4..1e4).contains(&real(i).abs()) { format!("{:.3}", real(i)) } else { format!("{:x}", word(i)) }).collect();
        tracing::info!(number = word(at + 8) >> 22, record = record.join(" "), constants = constants.join(" "), pictures = ?[format!("{:08x}", word(at + 248)), format!("{:08x}", word(at + 252))], "PT: a pane");
    }
    for at in (0..12).map(|i| 6144 + i * 96).filter(|&at| word(at) != 0) {
        let car = |i: usize| word(at + 4 + i * 4);
        tracing::info!(
            number = (word(at) - 1) & 1023, instance = car(0), part = car(1), record = car(2) / 116, head = format!("{:x}", car(19)), paints = car(14), first = car(8), paint = car(9),
            rgb = format!("{:06x}", car(3)), row = format!("{:x}", car(4)), over = f32::from_bits(car(5)), finish = format!("{:x}", car(6)), own = format!("{:06x}", car(7)), said = format!("{:x}", car(18)),
            coat = format!("{:x} {:x}", car(10), car(20)), marks = ?[car(15), car(16)], shift = car(17), vertex = format!("{:x}", car(21)),
            colour = ?[f32::from_bits(car(11)), f32::from_bits(car(12)), f32::from_bits(car(13))], "PT: a vehicle"
        );
    }
    for at in (0..8).map(|i| 7296 + i * 32).filter(|&at| word(at) != 0) {
        tracing::info!(number = word(at) - 1, words = ?(1..8).map(|i| format!("{:x}", word(at + i * 4))).collect::<Vec<_>>(), "PT: a strange material");
    }
    // What lies where in the picture, for the rays: number (! if it can glow), how far, how bright it glows.
    let there: Vec<String> = (0..32).map(|i| 2560 + i * 16).map(|at| match word(at) {
        0 => "-".to_owned(),
        n => format!("{}{} {:.1} {:.3}", n & 0xffff, if n & 0x1_0000 != 0 { "!" } else { "" }, real(at + 4), real(at + 8)),
    }).collect();
    let middle = |from: usize, n: usize| (0..n).map(|i| format!("{:x}", word(3072 + from + i * 4))).collect::<Vec<_>>().join(" ");
    let three = |from: usize| [real(3072 + from), real(3076 + from), real(3080 + from)];
    let program = RESOLVES.get((word(3072) & 0xffff) as usize).map_or(0, |p| p.load(Relaxed));
    tracing::info!(
        ?there, number = word(3072) & 0xffff, program = %format_args!("{program:016x}"), glows = word(3072) & 0x1_0000 != 0, away = real(3076), instance = word(3084),
        light = ?three(16), colour = ?three(32), state = ?three(48), record = middle(64, 28), constants = middle(176, 72), told = TOLD.iter().filter(|kind| kind.load(Relaxed) != 0).count(), "PT: the picture"
    );
    let look = base + 640;
    let kinds: Vec<u32> = (0..16).map(|i| word(look + 4 * i)).collect();
    let half = |v: u32| { let (e, m) = ((v >> 10) & 31, v & 1023); if e == 0 { m as f32 / 16_777_216.0 } else { (1.0 + m as f32 / 1024.0) * (e as f32 - 15.0).exp2() } };
    let some: Vec<String> = (0..12).map(|i| look + 64 + 32 * i).map(|a| format!(
        "type {} flags {:04x} size {:.3} {:.3} power {:.4} soft {:.4} bounce {:.3} mono {:.3} away {:.1}",
        word(a) & 3, word(a) >> 16, real(a + 4), real(a + 8), real(a + 12), real(a + 16), real(a + 20), half(word(a + 24) << 5), real(a + 28))).collect();
    tracing::info!(?kinds, ?some, "PT: lamps");
    // Of one cell of 64: how many the title has light for, and how bright ours and its own are there.
    let [found, cells, ours, title] = [2192, 2196, 2200, 2204].map(word);
    tracing::info!(cells, found, ratio = ours as f32 / title.max(1) as f32, "PT: bounced light, ours by the title's");
    let taken: u32 = (0..32).map(|i| word(base + 4 * i).count_ones()).sum();
    tracing::info!(
        whole = word(base + 392), matched = word(base + 388), taken, lamps_title = word(base + 508), placed = word(base + 504), lamp_away = real(base + 436), light_tick = word(base + 400), light_size = ?[word(base + 404), word(base + 408)],
        gleam = ?[word(base + 412), word(base + 416), word(base + 420)], blur = ?[word(base + 424), word(base + 428), word(base + 432)],
        light_title = mean(464), light_ours = mean(468), gleam_title = mean(476), gleam_ours = mean(480),
        paint = word(base + 512), haze_title = word(base + 528) as f32 / (4096.0 * word(base + 536).max(1) as f32), haze_ours = word(base + 532) as f32 / (4096.0 * word(base + 536).max(1) as f32),
        glow = ?[word(base + 484), word(base + 488), word(base + 496)], woven = word(base + 548), velvet = word(base + 552), lamps_beside = word(base + 556), bulbs = word(base + 636), middle = ?(real(7552), real(7556), real(7560), word(7564)), water = ?[word(base + 460), word(base + 500) & 0x7fff, word(base + 500) >> 16 & 0x7fff, word(base + 500) >> 15 & 1, word(base + 500) >> 31], see_through = word(base + 564), glass = ?[word(base + 600), word(base + 604) & 0xffff, word(base + 604) >> 16, word(base + 608) & 0xffff, word(base + 608) >> 16, word(base + 612)], went = real(base + 616), sky = ?[word(base + 620) & 0xffff, word(base + 620) >> 16], sky_reach = real(base + 624), sky_up = ?[half(word(base + 628) & 0xffff), half(word(base + 628) >> 16)], sky_near = ?[half(word(base + 632) & 0xffff), half(word(base + 632) >> 16)], hour = real(base + 492), ?order, "PT: whole"
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::testgpu::Gpu;

    /// The switches in the word of the second scene stay out of each other's bits, and all off leave it as it was.
    #[test]
    fn the_switches_beside_the_second_scene() {
        let mut c = Control::START;
        assert_eq!(words(&c, 0, 0, true)[7], 1);
        c.read("hair=9 tight=1 folds=99 eyes=999 gloss=999 bulbs=9 first=1 calm=1 metals=1 bounced=1 trees=9");
        let all = words(&c, 0, 0, false);
        assert_eq!((all[7] & 1, all[7] >> 1 & 3, all[7] >> 3 & 31, all[7] >> 8 & 255, all[7] >> 16 & 1023, all[7] >> 26, all[15] >> 28), (0, 3, 31, 255, 1020, 7 | 16 | 32, 3));
        assert_eq!([sun_words(&c, true)[7], sun_words(&Control::START, true)[7]], [1 | 1 << 26 | 1 << 29, 1]);
        assert_eq!(sun_words(&c, true)[1], 1);
    }

    #[test]
    fn a_material_is_learned_by_its_program() {
        const AT: u64 = 0x1_75e4_22c0;
        const TRUNK: u64 = 0xad17_f5c4_f7ac_ac25;
        assert!(KINDS.is_sorted_by(|a, b| a.0 < b.0) && KINDS.iter().all(|k| k.1 >> 31 == 1));
        learn(TRUNK, 226, AT);
        learn(TRUNK, 600, AT);
        let trunk = TOLD[226].load(Relaxed);
        assert!(trunk != 0, "known by its program");
        // Each of them comes in its turn, and comes again.
        for _ in 0..2 {
            assert!((0..128).any(|_| told().chunks(2).any(|pair| pair == [226 | 0x8000_0000, trunk])));
        }
        learn(MATERIALS, 278, AT);
        learn(0x008f_3e09_ac72_b1e0, 35, AT - 7776);
        learn(0x1234, 36, AT);
        assert_eq!([35, 36].map(|n| RESOLVES[n as usize].load(Relaxed)), [0x008f_3e09_ac72_b1e0, 0], "only what stands where its number says");
    }
    #[test]
    fn the_tables_alone_are_told_by_their_passes() {
        for hash in [MATERIALS, SERIES] {
            let name = table_pass(hash).unwrap();
            assert!(BOUND.iter().any(|&(n, _)| n == name) && takes_before(hash).is_some(), "{name}");
        }
        assert!(table_pass(HAIR[0]).is_none() && table_pass(PROBE_TRACE).is_none());
        assert!(!fresh(0, 1) && fresh(5, 7) && fresh(7, 6) && !fresh(5, 8));
        // Everything the rules read lies in what is kept, at the place the passes write it.
        let [shared, rules] = [include_str!("../../shaders/pt/shared.hlsli"), include_str!("../../shaders/pt/pt_materials.hlsli")];
        let places: Vec<&str> = rules.lines().filter(|l| l.starts_with("#define OFF_")).collect();
        assert_eq!(places.len(), 7);
        for line in places {
            assert!(shared.contains(line.trim_end()), "{line}");
            let at: u64 = line.split(' ').nth(2).unwrap().trim_end().trim_end_matches('u').parse().unwrap();
            assert!(at + 512 * 4 <= TABLES_SIZE, "{line}");
        }
    }
    #[test]
    fn the_sun_comes_through_holes_in_leaves() {
        let sun = include_str!("../../shaders/pt/pt_sun_shadow.hlsl");
        // What the title's solid leaves shade is traced, and only a ray through a hole lifts their shade.
        assert!(!sun.contains("if (most < 0.04) return;") && sun.contains("leafy += light;"));
        assert!(sun.contains("through_leaf = through_leaf || masked;") && sun.contains("met_leaf = met_leaf || masked;") && sun.contains("if (leaves) {"));
        // No light of the sun's goes past the clouds: not to the ground, not to what a mirror or a bounce meets.
        let common = include_str!("../../shaders/pt/pt_common.hlsli");
        assert!(common.contains("uint   sun_projection_bytes; uint sun_clouds_slot; uint cloud_base; uint cloud_shifts;"));
        for shader in [
            include_str!("../../shaders/pt/pt_reflect.hlsl"),
            include_str!("../../shaders/pt/pt_gi_contact.hlsl"),
            include_str!("../../shaders/pt/pt_gi_bounce.hlsl"),
            include_str!("../../shaders/pt/pt_reuse_initial.hlsl"),
        ] {
            assert_eq!(shader.matches("SunThroughClouds(").count(), 1);
        }
    }
    #[test]
    fn what_has_no_material_is_not_read_as_one() {
        let rules = include_str!("../../shaders/pt/pt_materials.hlsli");
        let guard = rules.find("if (recordWord(record, 64u) == 0u && recordWord(record, 96u) == 0u) return PT_TITLE_NO_RULE;").unwrap();
        assert!(guard < rules.find("if (!titleColour(").unwrap());
    }
    #[test]
    fn what_mirrors_meet_lies_behind_the_tables() {
        let [rules, reflect] = [include_str!("../../shaders/pt/pt_materials.hlsli"), include_str!("../../shaders/pt/pt_reflect.hlsl")];
        assert!(reflect.contains(&format!("OFF_MET = {}u", Mirror::AT)) && reflect.contains("MET = uint2(64u, 32u)"));
        assert!(rules.contains("#define OFF_KINDS 14080u") && 14080 + 512 * 4 <= Mirror::AT && Mirror::AT + Mirror::SIZE <= TABLES_SIZE);
        let sun = include_str!("../../shaders/pt/pt_sun_shadow.hlsl");
        assert!(sun.contains(&format!("met_at = {}u + 512u * (at.y * 64u + at.x) + 128u", Mirror::AT)));
        let log = include_str!("../../shaders/pt/pt_log.hlsl");
        assert!(log.contains(&format!("OFF_MET = {}u", Mirror::AT)) && log.contains("MET = uint2(64u, 32u)"));
        let bounce = include_str!("../../shaders/pt/pt_gi_contact.hlsl");
        assert!(bounce.contains(&format!("met_at = {}u + 512u * (at.y * 64u + at.x) + 448u", Mirror::AT)));
        assert!(bounce.contains("Counts(px) && (sun_bias_bound & MET_BOUND) == 0u)"), "the counts would go over the tables");
        // No place is read before the card is through with it.
        assert!(Mirror::EACH * Mirror::PLACES as u64 >= LATER);
        assert!(Mirror::place(7) == Some(7) && Mirror::place(40) == Some(0));
    }
    #[test]
    fn every_pass_can_take_its_words() {
        for hash in [
            PROBE_TRACE, LIGHTS, SUN_RECORDS, MATERIALS, SERIES, HAIR[0], HAIR[1], LAMP_SHADOWS, PANES, WATERS, SUN_FIRST, GATHER_A, GATHER_B, HAZE, MOTION,
            MATTER, GLEAM_FILTER, GLEAM_BLUR, CONES, PROBES, TILES, PANE_TILES, LAMP_TILES, SUN_LAST,
        ] {
            let takes: Vec<Takes> = [takes_before(hash), takes_after(hash)].into_iter().flatten().collect();
            assert!(!takes.is_empty() && takes.iter().all(|t| t.len() <= 24), "{hash:016x}");
        }
        let shared = include_str!("../../shaders/pt/shared.hlsli");
        assert!(shared.contains(&format!("#define PIXELS {PIXELS}u")), "shared.hlsli has another size");
        assert!(shared.contains(&format!("(OFF_GRID + {}u)", 48 * 48 * 12 * 128)), "shared.hlsli has another grid");
        assert!(u64::from(FULL.0) * 8 * u64::from(FULL.1) * 8 >= PIXELS);
    }

    /// A wall in front of the camera under an even sky, nothing else in the
    /// world: every pass of a frame runs on the card, in order, and the wall is
    /// lit. With `TEQUILA_D3D_DEBUG=1` the debug layer watches.
    #[test]
    #[ignore = "run alone on a hardware adapter with ray tracing"]
    fn a_frame_on_the_card() {
        const W: u32 = 256;
        const H: u32 = 128;
        const FG: usize = 65536;
        const LIGHT: u64 = FG as u64 + PIXELS * 16;
        const LEAF: u64 = FG as u64 + PIXELS * 40;
        const TICK: u32 = 10; // (below 4 the empty buffer says there are leaves everywhere)
        let gpu = Gpu::get().expect("a card");
        let device = &gpu.device;
        let own: &Own = Box::leak(Box::new(make_own(device).expect("every pipeline")));
        let world = own_buffer(device, WORLD).unwrap();
        let [empty, nothing] = [0; 2].map(|_| own_buffer(device, 1 << 16).unwrap());
        let buffer = |size: u64, heap, flags, state| {
            let heap = D3D12_HEAP_PROPERTIES { Type: heap, ..Default::default() };
            let desc = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                Width: size,
                Height: 1,
                DepthOrArraySize: 1,
                MipLevels: 1,
                SampleDesc: windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                Flags: flags,
                ..Default::default()
            };
            let mut made: Option<ID3D12Resource> = None;
            // SAFETY: plain creation.
            unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made) }.unwrap();
            made.unwrap()
        };
        // What the title's passes would have left.
        let size = FG + (W * H * 16) as usize;
        let up = buffer(size as u64, D3D12_HEAP_TYPE_UPLOAD, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ);
        let light = u64::from(W * H) * 8;
        let back = buffer(light, D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
        let f = f32::to_bits;
        let mut words32 = vec![0u32; size / 4];
        let mut put = |at: usize, v: &[u32]| words32[at / 4..at / 4 + v.len()].copy_from_slice(v);
        put(0, &[TICK, 0x5054_3237, W / 2, H / 2, W, H]);
        put(28, &[f(1.0), 3, 0, TICK, 0, 0, 0, f(1.0), 0, 0, 0, 0, 0, 0, 0, 0, TICK, TICK]);
        // The sun's pass ran in the frame before, for a picture of this size.
        put(896, &[1, W, H]);
        for old in 0..2 {
            put(128 + old * 96, &[f(1.0), 0, 0, f(1.0), 0, 0, f(0.5), 0, 0, f(1.0), 0, 0, 0, 0, 0, 0]);
        }
        const HALF: u32 = 0x3800;
        (0..32 * 32).for_each(|i| put(1024 + i * 8, &[HALF | HALF << 16, HALF]));
        // (0, -1, 0): towards the camera.
        (0..(W * H) as usize).for_each(|i| put(FG + i * 16, &[f(5.0), 32768, 100, 0x0080_0080]));
        // A leaf of its own in one of the bulb's tiles.
        put(FG + (H / 2 * W + W / 2 + 3) as usize * 16 + 8, &[100 | 256]);
        // The middle of the wall is a bulb, its lamp 20 cm inside; and twenty lamps in rooms behind it, in the same
        // line of sight, that reach nothing: they must not take the bulb's place in the tiles' lists.
        const ROOMS: usize = 20;
        put(76, &[ROOMS as u32 + 1]);
        for i in 0..=ROOMS {
            let (deep, reach) = if i == ROOMS { (5.2, 0.5) } else { (10.0 + i as f32, 0.1) };
            let mut lamp = [0u32; 24];
            for (at, v) in [(1, deep), (3, 1.0 / (reach * reach)), (4, 10.0), (5, 10.0), (6, 10.0), (9, -1.0), (11, 0.04), (12, 1.0), (20, 1.0), (23, 1.0)] {
                lamp[at] = f(v);
            }
            lamp[19] = 4 * (i as u32 + 1);
            put(16384 + i * 96, &lamp);
        }
        // SAFETY: a mapped upload buffer of `size` bytes, and plain creations.
        let (queue, pool, list, fence, heap, stages) = unsafe {
            let mut at = std::ptr::null_mut();
            up.Map(0, None, Some(&mut at)).unwrap();
            std::ptr::copy_nonoverlapping(words32.as_ptr(), at.cast::<u32>(), words32.len());
            let queue: ID3D12CommandQueue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()).unwrap();
            let pool: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).unwrap();
            let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &pool, None).unwrap();
            let list: ID3D12GraphicsCommandList7 = list.cast().unwrap();
            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
            let heap: ID3D12DescriptorHeap = device
                .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                    NumDescriptors: 64,
                    Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                    NodeMask: 0,
                })
                .unwrap();
            let stages = std::cell::RefCell::new(Vec::new());
            (queue, pool, list, fence, heap, stages)
        };
        gpu.complaints();
        // A pane two metres away over the left half, facing the camera, and the
        // even sky as mirrors see it.
        const GLASS: u64 = WORLD - WATERS_SIZE - RISES_SIZE - 4096 - 8192 - PIXELS / 8 - PIXELS * 36 - 256;
        const PANE: u64 = GLASS + 256 + PIXELS * 4;
        const FOUND: u64 = GLASS + 256 + PIXELS * 20 + PIXELS * 8;
        // And level water two metres ahead over the lower half, a ray for every other pixel.
        const SEA: u64 = WORLD - WATERS_SIZE;
        const WET: u64 = SEA + 256 + PIXELS * 8;
        const FINE: u64 = 65536 + PIXELS * 40 + PIXELS / 16 + 4096 + 256 * 256 * 8;
        const FINE_SIZE: usize = 256 * 256 * 8;
        let layer_size = (W * H * 8) as usize;
        let sea = (layer_size + FINE_SIZE + 256) as u64;
        let more = buffer(sea + layer_size as u64, D3D12_HEAP_TYPE_UPLOAD, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ);
        let mirror = buffer(light, D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
        let sea_mirror = buffer(light, D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
        let mut said_ = vec![0u32; (layer_size + FINE_SIZE + 256 + layer_size) / 4];
        let lower = (W * H / 2) as usize * 2;
        said_[sea as usize / 4 + lower..].chunks_exact_mut(2).for_each(|v| v.copy_from_slice(&[2048 | 2048 << 12, f(0.5)]));
        (0..(W * H) as usize).filter(|i| i % (W as usize) < W as usize / 2).for_each(|i| said_[i * 2..i * 2 + 2].copy_from_slice(&[2048, f(0.5)]));
        said_[layer_size / 4..(layer_size + FINE_SIZE) / 4].chunks_exact_mut(2).for_each(|v| v.copy_from_slice(&[HALF | HALF << 16, HALF]));
        let head = (layer_size + FINE_SIZE) / 4;
        said_[head] = TICK - 1;
        said_[head + 4..head + 6].copy_from_slice(&[W, H]);
        said_[head + 51] = TICK - 1;
        for old in 0..2 {
            said_[head + 8 + old * 16..head + 24 + old * 16].copy_from_slice(&[f(1.0), 0, 0, f(1.0), 0, 0, f(0.5), 0, 0, f(1.0), 0, 0, 0, 0, 0, 0]);
        }
        said_[head + 40..head + 42].copy_from_slice(&[f(1.0), 0]);
        // Somebody in the first two pixels: what the sun's pass says of them; the light the last frame had there (2, for five
        // frames), and how deep that was: the second pixel's is of something else.
        const HELD: u64 = FINE + FINE_SIZE as u64 + 65536 + 64 + 64 * 36 * 24 * 16 + 48 * 48 * 12 * 128 + 1088 + PIXELS * 40;
        said_[head + 56..head + 64].copy_from_slice(&[0xe000_0000, 0xe000_0000, 0x4000_4000, 0x4500_4000, 0x4000_4000, 0x4500_4000, 0x4500, 0x4900]);
        let calm = buffer(32, D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
        // The constants of the title's filter: the size, and by how much its motion counts. Its pictures are empty.
        let constants = buffer(1024, D3D12_HEAP_TYPE_UPLOAD, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ);
        // SAFETY: a mapped upload buffer of that size.
        unsafe {
            let mut at = std::ptr::null_mut();
            more.Map(0, None, Some(&mut at)).unwrap();
            std::ptr::copy_nonoverlapping(said_.as_ptr(), at.cast::<u32>(), said_.len());
            constants.Map(0, None, Some(&mut at)).unwrap();
            let row = at.cast::<f32>();
            row.write_bytes(0, 256);
            row.add(4).write(W as f32);
            row.add(5).write(H as f32);
            row.add(19).write(1.0);
            row.add(20).write(1.0);
            let first = heap.GetCPUDescriptorHandleForHeapStart().ptr;
            let step = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) as usize;
            let slot = |i: usize| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: first + i * step };
            let bytes = D3D12_SHADER_RESOURCE_VIEW_DESC {
                Format: DXGI_FORMAT_R32_TYPELESS,
                ViewDimension: D3D12_SRV_DIMENSION_BUFFER,
                Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                    Buffer: D3D12_BUFFER_SRV { FirstElement: 0, NumElements: 256, StructureByteStride: 0, Flags: D3D12_BUFFER_SRV_FLAG_RAW },
                },
            };
            device.CreateShaderResourceView(&constants, Some(&bytes), slot(5));
            for (i, format) in [(6, DXGI_FORMAT_R32G32_FLOAT), (7, DXGI_FORMAT_R8G8_UINT)] {
                let none = D3D12_SHADER_RESOURCE_VIEW_DESC {
                    Format: format,
                    ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
                    Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                    Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_SRV { MipLevels: 1, ..Default::default() } },
                };
                device.CreateShaderResourceView(None, Some(&none), slot(i));
            }
            let none = D3D12_UNORDERED_ACCESS_VIEW_DESC {
                Format: DXGI_FORMAT_R32G32B32A32_FLOAT,
                ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
                ..Default::default()
            };
            device.CreateUnorderedAccessView(None, None, Some(&none), slot(8));
        }
        let uav = D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
        let tree = buffer(1 << 16, D3D12_HEAP_TYPE_DEFAULT, uav, D3D12_RESOURCE_STATE_RAYTRACING_ACCELERATION_STRUCTURE);
        let control = Control { on: true, strength: 1.0, samples: 1, bounces: 3, bulbs: 3, hair: 2, tight: true, folds: 12, eyes: 16, gloss: 4.0, first: true, calm: true, metals: true, bounced: true, ..Control::START };
        let words = words(&control, 3, 0, true); // (light from around, and the lamps)
        // SAFETY: everything recorded outlives the wait below.
        unsafe {
            list.BuildRaytracingAccelerationStructure(
                &D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_DESC {
                    DestAccelerationStructureData: tree.GetGPUVirtualAddress(),
                    Inputs: D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS {
                        Type: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE_TOP_LEVEL,
                        ..Default::default()
                    },
                    ScratchAccelerationStructureData: empty.GetGPUVirtualAddress(),
                    ..Default::default()
                },
                None,
            );
            rays::barrier(&list);
            list.CopyBufferRegion(&world, 0, &up, 0, size as u64);
            // Leaves in the tile right of the bulb (the first word is the tick): its neighbours count as leaves too.
            list.CopyBufferRegion(&world, LEAF + u64::from(H / 16 * W.div_ceil(8) + W / 16 + 1) * 4, &up, 0, 4);
            list.CopyBufferRegion(&world, FINE, &more, layer_size as u64, FINE_SIZE as u64);
            list.CopyBufferRegion(&world, GLASS, &more, (layer_size + FINE_SIZE) as u64, 256);
            list.CopyBufferRegion(&world, SEA, &more, (layer_size + FINE_SIZE) as u64, 256);
            let told = (layer_size + FINE_SIZE + 224) as u64;
            list.CopyBufferRegion(&world, HELD - PIXELS * 40 - 48, &more, (layer_size + FINE_SIZE) as u64, 4);
            list.CopyBufferRegion(&world, LEAF - PIXELS * 4, &more, told, 8);
            list.CopyBufferRegion(&world, HELD + PIXELS * 8, &more, told + 8, 16);
            for i in 0..2 {
                list.CopyBufferRegion(&world, HELD - PIXELS * 24 + i * 16 + 12, &more, told + 24 + i * 4, 4);
            }
            for y in 0..u64::from(H) {
                list.CopyBufferRegion(&world, PANE + y * u64::from(W) * 8, &more, y * u64::from(W) * 8, u64::from(W) * 8);
                list.CopyBufferRegion(&world, WET + y * u64::from(W) * 8, &more, sea + y * u64::from(W) * 8, u64::from(W) * 8);
            }
            rays::barrier(&list);
            list.SetDescriptorHeaps(&[Some(heap.clone())]);
            list.SetComputeRootSignature(&own.root);
            for slot in [1, 2, 3, 4, 8] {
                let to = if slot == 1 { &world } else { &empty };
                list.SetComputeRootUnorderedAccessView(slot, to.GetGPUVirtualAddress());
            }
            list.SetComputeRootShaderResourceView(5, tree.GetGPUVirtualAddress());
            list.SetComputeRootShaderResourceView(6, nothing.GetGPUVirtualAddress());
            list.SetComputeRootShaderResourceView(7, tree.GetGPUVirtualAddress());
            list.SetComputeRoot32BitConstants(0, 16, words.as_ptr().cast(), 0);
            for _ in 0..2 {
                passes(&list, own, &words, Some(1.0), &|name| stages.borrow_mut().push(name));
            }
            let mut early = words;
            early[14] |= EARLY;
            list.SetComputeRoot32BitConstants(0, 16, early.as_ptr().cast(), 0);
            pane_passes(&list, own, &own.glass, false, &early);
            early[1] = 2 | 16 << 8;
            list.SetComputeRoot32BitConstants(0, 16, early.as_ptr().cast(), 0);
            pane_passes(&list, own, &own.water, true, &early);
            rays::barrier(&list);
            list.CopyBufferRegion(&calm, 0, &world, HELD, 16);
            rays::barrier(&list);
            list.SetComputeRootSignature(&own.bound.root);
            let views = [5u32, 5, 5, 7, 7, 8, 8, 8, 8, 8, 5, 6];
            list.SetComputeRoot32BitConstants(0, 12, views.as_ptr().cast(), 0);
            list.SetComputeRootUnorderedAccessView(1, world.GetGPUVirtualAddress());
            list.SetComputeRootShaderResourceView(2, nothing.GetGPUVirtualAddress());
            list.SetPipelineState(&own.bound.passes["putLight"]);
            list.Dispatch(W / 8, H / 8, 1);
            rays::barrier(&list);
            list.CopyBufferRegion(&calm, 16, &world, HELD, 16);
            list.CopyBufferRegion(&back, 0, &world, LIGHT, light);
            list.CopyBufferRegion(&mirror, 0, &world, FOUND, light);
            list.CopyBufferRegion(&sea_mirror, 0, &world, WET, light);
            list.Close().unwrap_or_else(|e| panic!("{e}: {:#?}", gpu.complaints()));
            queue.ExecuteCommandLists(&[Some(list.cast().unwrap())]);
            queue.Signal(&fence, 1).unwrap();
            fence.SetEventOnCompletion(1, windows::Win32::Foundation::HANDLE::default()).unwrap();
            device.GetDeviceRemovedReason().expect("the card held");
        }
        drop(pool);
        let said = gpu.complaints();
        eprintln!("{} messages", said.len());
        assert!(said.is_empty(), "{said:#?}");
        // SAFETY: the copy is done; `light` bytes.
        let seen: Vec<u64> = unsafe {
            let mut at = std::ptr::null_mut();
            back.Map(0, None, Some(&mut at)).unwrap();
            std::slice::from_raw_parts(at.cast::<u64>(), (W * H) as usize).to_vec()
        };
        let real = |v: u64| { let v = v as u32; let (e, m) = ((v >> 10) & 31, v & 1023); if e == 31 { f32::NAN } else if e == 0 { m as f32 / 16_777_216.0 } else { (1.0 + m as f32 / 1024.0) * (e as f32 - 15.0).exp2() } };
        let red: Vec<f32> = seen.iter().map(|&v| real(v & 0xffff)).collect();
        let mean = red.iter().sum::<f32>() / red.len() as f32;
        let lit = red.iter().filter(|v| **v > 0.0).count() as f32 / red.len() as f32;
        eprintln!("wall: mean {mean}, lit {lit}, stages {:?}", stages.borrow());
        assert!(mean.is_finite() && mean > 0.05 && mean < 5.0 && lit > 0.9, "{mean} {lit}");
        // Four tiles meet in the middle: the bulb shines in all of them.
        let at = |x: u32, y: u32| red[(y * W + x) as usize];
        let bulb = [at(W / 2 - 1, H / 2 - 1), at(W / 2, H / 2 - 1), at(W / 2 - 1, H / 2), at(W / 2, H / 2)];
        let (wall, leaf) = (at(W / 2 - 21, H / 2), at(W / 2 + 3, H / 2));
        eprintln!("bulb: {bulb:?}, the wall {wall}, a leaf on it {leaf}");
        assert!(bulb.iter().all(|v| *v > wall * 1.5) && leaf < wall * 1.5, "{bulb:?} {leaf}");
        // SAFETY: the copy is done; 32 bytes.
        let calm: Vec<(f32, f32)> = unsafe {
            let mut at = std::ptr::null_mut();
            calm.Map(0, None, Some(&mut at)).unwrap();
            std::slice::from_raw_parts(at.cast::<u64>(), 4).iter().map(|&v| (real(v & 0xffff), real(v >> 48))).collect()
        };
        eprintln!("somebody: {calm:?}");
        // Five frames of 2 and this one's own; and where the last frame showed something else, this one's alone.
        assert!(calm[0].0 > 0.0 && calm[0].1 == 1.0 && calm[2].1 == 6.0 && (calm[2].0 - (10.0 + calm[0].0) / 6.0).abs() < 0.01, "{calm:?}");
        assert!(calm[1].1 == 1.0 && calm[3] == calm[1], "{calm:?}");
        // SAFETY: the copy is done; rows of W x 8 bytes.
        let red9 = |v: u64| if v >> 58 == 0 { 0.0 } else { (v & 511) as f32 * (((v >> 27) & 31) as f32 - 24.0).exp2() };
        let of = |mirror: &ID3D12Resource| -> Vec<f32> { unsafe {
            let mut at = std::ptr::null_mut();
            mirror.Map(0, None, Some(&mut at)).unwrap();
            std::slice::from_raw_parts(at.cast::<u64>(), (W * H) as usize).iter().map(|&v| red9(v)).collect()
        } };
        let glass = of(&mirror);
        let wet = of(&sea_mirror);
        let half_of = |left: bool| glass.iter().enumerate().filter(move |(i, _)| (i % (W as usize) < W as usize / 2) == left).map(|(_, v)| *v);
        let (low, high) = half_of(true).fold((f32::MAX, 0.0f32), |(a, b), v| (a.min(v), b.max(v)));
        eprintln!("glass: {low} to {high}, beside it {}", half_of(false).fold(0.0f32, f32::max));
        // Ours looks up at the sky, or down at what lies under it (a part of it).
        assert!(low > 0.1 && high < 0.52 && half_of(false).all(|v| v == 0.0), "{low} {high}");
        let (none, water) = wet.split_at(wet.len() / 2);
        let (low, high) = water.iter().fold((f32::MAX, 0.0f32), |(a, b), v| (a.min(*v), b.max(*v)));
        eprintln!("water: {low} to {high}, above it {}", none.iter().fold(0.0f32, |a, b| a.max(*b)));
        // All of it, those without a ray too, mirrors nothing but the even sky.
        assert!(low > 0.45 && high < 0.52 && none.iter().all(|v| *v == 0.0), "{low} {high}");
    }
}
