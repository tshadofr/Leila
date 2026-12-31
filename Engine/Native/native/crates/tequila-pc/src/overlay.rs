//! What the F4 menu ([`crate::modmenu`], the normal engine's file) asks of an overlay, given by the panels here, and the normal engine's two cards of how
//! the game runs (F9, F1), from its own files.

use std::sync::atomic::{AtomicU64, Ordering::*};
use std::sync::{Arc, Mutex, PoisonError};

use crate::panels::Pane;

#[path = "../../../../../Source/Graphics/src/Interface/overlay/painted/canvas.rs"]
#[allow(dead_code, clippy::all)]
pub(crate) mod canvas;
#[path = "../../../../../Source/Graphics/src/Interface/overlay/shapes.rs"]
#[allow(dead_code, clippy::all)]
pub(crate) mod shapes;

#[path = "../../../../../Source/Graphics/src/Interface/overlay/panels.rs"]
#[allow(dead_code, clippy::all)]
pub(crate) mod panels;

pub(crate) use shapes::leila_mark;
pub(crate) use tequila_overlay::overlay::{Band, Row, Span, Tone};

pub(crate) mod painted {
    pub(crate) use super::canvas;
    #[path = "../../../../../../../Source/Graphics/src/Interface/overlay/painted/paint.rs"]
    mod paint;
    #[path = "../../../../../../../Source/Graphics/src/Interface/overlay/painted/small.rs"]
    #[allow(clippy::all)]
    mod small;

    /// The small card, its colours multiplied by how much they cover. All times in milliseconds; `shown`: pictures a second with those that are generated;
    /// `last`: the last frames, the newest at the end.
    pub(crate) fn little(frame: Option<f32>, low: Option<f32>, shown: Option<u32>, last: &[f32], height: u32) -> canvas::Canvas {
        let rate = |ms: f32| 1000.0 / f64::from(ms.max(0.001));
        let fps = frame.map_or(0.0, rate);
        let mut recent = [0.0; 32];
        for (slot, ms) in recent.iter_mut().rev().zip(last.iter().rev()) {
            *slot = *ms;
        }
        let says = paint::Snapshot {
            fps,
            frame_ms: f64::from(frame.unwrap_or(0.0)),
            low1_fps: low.map_or(0.0, rate),
            generation: (if shown.is_some() { 2 } else { 1 }, false),
            screen_fps: shown.map_or(fps, f64::from),
            counted: low.is_some(),
            height,
            recent,
        };
        let mut card = small::paint(&says, height);
        small::shade(&mut card.px, card.w, |_| 0.9 * super::panels::opacity());
        card
    }
}

pub(crate) mod card {
    use super::canvas::{Align, Canvas, Face};
    use super::shapes::{BackgroundKey, background, inside};
    pub(crate) use super::shapes::{dock_background, mix, shape, straight};
    type Rgb = [u8; 3];
    #[path = "../../../../../../../Source/Graphics/src/Interface/overlay/card/detailed.rs"]
    #[allow(clippy::all)]
    mod detailed;

    /// The large card. The first five rows are the rate, the graph and the three lows.
    pub(crate) fn large(rows: &[super::Row], [width, height]: [u32; 2]) -> Option<(u32, u32, Vec<[u8; 4]>)> {
        detailed::picture(rows, width, height)
    }
}

/// F9's figures, as the menu has them.
pub(crate) mod perf {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) enum Size {
        Off,
        Small,
        Medium,
    }

    pub(crate) fn size() -> Size {
        match crate::panels::card() {
            0 => Size::Off,
            1 => Size::Small,
            _ => Size::Medium,
        }
    }

    pub(crate) fn set_size(size: Size) {
        crate::panels::show_card(size as u32);
    }
}

pub(crate) type Painter = Arc<dyn Fn(u32, u32) -> Option<(u32, u32, Vec<[u8; 4]>)> + Send + Sync>;

static DOCK: Mutex<Option<Painter>> = Mutex::new(None);
static CHANGED: AtomicU64 = AtomicU64::new(0);

fn put(painter: Option<Painter>) {
    *DOCK.lock().unwrap_or_else(PoisonError::into_inner) = painter;
    CHANGED.fetch_add(1, Release);
    crate::panels::changed();
}

pub(crate) fn show_painted_left(painter: Painter) {
    put(Some(painter));
}

pub(crate) fn hide_left() {
    put(None);
}

/// Where the menu lies: at the right edge, in the middle of its height.
pub(crate) fn dock_at(width: u32, height: u32, w: u32, h: u32) -> (u32, u32) {
    (width.saturating_sub(w + height / 40), height.saturating_sub(h) / 2)
}

/// Another number whenever there is something else to paint.
pub(crate) fn dock_changed() -> u64 {
    CHANGED.load(Acquire)
}

/// The menu for a picture of that size, if it is open.
pub(crate) fn dock([width, height]: [u32; 2]) -> Option<Pane> {
    let paint = DOCK.lock().unwrap_or_else(PoisonError::into_inner).clone()?;
    let (w, h, pixels) = paint(width, height)?;
    let at = dock_at(width, height, w, h);
    Some(Pane { at: [at.0, at.1], size: [w, h], texels: pixels.into_iter().map(crate::panels::texel).collect() })
}
