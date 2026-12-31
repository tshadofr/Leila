
use std::sync::Arc;

use super::painted::canvas::{Align, Canvas, Face};
pub(crate) use super::shapes::{dock_background, mix, shape, straight};
use super::shapes::{BackgroundKey, background, inside};
#[cfg(test)]
use super::shapes::forget_backgrounds;

type Rgb = [u8; 3];

const NIGHT_TOP: Rgb = [0x14, 0x1B, 0x31];
const NIGHT_LOW: Rgb = [0x0A, 0x0D, 0x1A];
const EDGE: Rgb = [0x2B, 0x33, 0x55];
const TRACK: Rgb = [0x1E, 0x25, 0x40];
const TEXT: Rgb = [0xE8, 0xEC, 0xF8];
const SOFT: Rgb = [0xB4, 0xBB, 0xD2];
const DIM: Rgb = [0x6E, 0x77, 0x96];
const TEAL: Rgb = [0x2E, 0xF2, 0xC4];
const BLUE: Rgb = [0x4A, 0xA8, 0xFF];
const VIOLET: Rgb = [0xA6, 0x6B, 0xFF];

const REF_H: f32 = 1080.0;

fn aurora(t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 { mix(TEAL, BLUE, t * 2.0) } else { mix(BLUE, VIOLET, (t - 0.5) * 2.0) }
}

pub(crate) fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push('\u{202F}');
        }
        out.push(ch);
    }
    out
}

pub(crate) fn progress(title: String, detail: String, pace: String, done: u64, of: u64) -> super::Painter {
    Arc::new(move |width, height| paint_progress(&title, &detail, &pace, done, of, width, height))
}

fn paint_progress(title: &str, detail: &str, pace: &str, done: u64, of: u64, width: u32, height: u32) -> Option<(u32, u32, Vec<[u8; 4]>)> {
    const INK: Rgb = [0x22, 0x10, 0x2A];
    const PLUM: Rgb = [0x2E, 0x14, 0x38];
    const PINK: Rgb = [0xF4, 0xA9, 0xD2];
    const CORAL: Rgb = [0xFF, 0x9E, 0x7A];
    const WHITE: Rgb = [0xFB, 0xF2, 0xF8];
    const MUTED: Rgb = [0xCD, 0xB5, 0xD2];
    const LABEL: Rgb = [0xA9, 0x8F, 0xB2];
    const RAIL: Rgb = [0x3D, 0x1F, 0x4A];
    let k = (height as f32 / REF_H).max(0.6) * super::panels::scale();
    let (cw, ch) = (560.0 * k, 150.0 * k);
    let pad = 28.0 * k;
    let (w, h) = ((cw + 2.0 * pad).ceil() as u32, (ch + 2.0 * pad).ceil() as u32);
    if w > width || h > height {
        return None;
    }
    let card = (pad, pad, pad + cw, pad + ch);
    let r = 20.0 * k;
    let soft = 22.0 * k;
    let key = BackgroundKey::new(0, w, h, k, card, r);
    let mut c = background(key, w, h, |c| {
        shape(c, (card.0, card.1 + 6.0 * k, card.2, card.3 + 6.0 * k), r, soft, |_, _| [0, 0, 0], |d| {
            if d <= 0.0 { 0.5 } else { 0.5 * (-d / (soft * 0.45)).exp() }
        });
        shape(c, card, r, 1.0, |x, _| mix(INK, PLUM, (x - card.0) / cw), |d| inside(d) * 0.97);
        shape(c, card, r, 1.0, |_, _| PINK, |d| inside(d.abs() - 0.75 * k.max(1.0)) * 0.55);
    });
    c.k = k;
    c.face = Face::Segoe;
    c.halo = false;

    let share = if of == 0 { 1.0 } else { (done as f64 / of as f64).clamp(0.0, 1.0) as f32 };
    let left = card.0 + 24.0 * k;
    let right = card.2 - 24.0 * k;

    let side = (34.0 * k).round() as usize;
    let (mx, my) = (left as i32, (card.1 + 22.0 * k) as i32);
    for row in 0..side {
        for col in 0..side {
            c.put(mx + col as i32, my + row as i32, PINK, crate::overlay::leila_mark(col, row, side));
        }
    }
    let text_x = left + 48.0 * k;
    c.text(text_x, card.1 + 17.0 * k, 21.0 * k, 600, WHITE, 1.0, Align::Left, title);
    let gap = if pace.is_empty() { "" } else { "  \u{B7}  " };
    let count = format!("{} / {}{gap}{pace}", grouped(done), grouped(of));
    c.text(text_x, card.1 + 44.0 * k, 14.0 * k, 400, MUTED, 1.0, Align::Left, &count);
    c.text(right, card.1 + 18.0 * k, 30.0 * k, 600, WHITE, 1.0, Align::Right, &format!("{:.0}%", (share * 100.0).floor()));

    let bar = (left, card.1 + 88.0 * k, right, card.1 + 94.0 * k);
    let br = 3.0 * k;
    shape(&mut c, bar, br, 1.0, |_, _| RAIL, inside);
    let to = bar.0 + (bar.2 - bar.0) * share;
    if to > bar.0 + 2.0 * br {
        let fill = (bar.0, bar.1, to, bar.3);
        shape(&mut c, fill, br, 1.0, |x, _| mix(PINK, CORAL, (x - bar.0) / (to - bar.0).max(1.0)), inside);
    }

    let mut x = left;
    let y = card.1 + 112.0 * k;
    for pair in detail.split("  ").filter(|p| !p.trim().is_empty()) {
        let (label, value) = pair.trim().rsplit_once(' ').unwrap_or((pair.trim(), ""));
        x += c.text(x, y, 12.5 * k, 400, LABEL, 1.0, Align::Left, label);
        x += 5.0 * k;
        x += c.text(x, y, 12.5 * k, 600, WHITE, 1.0, Align::Left, value);
        x += 22.0 * k;
    }
    Some((w, h, straight(&c.px)))
}

mod detailed;

pub(crate) fn panel(panel: super::Panel) -> super::Painter {
    Arc::new(move |width, height| paint_panel(&panel, width, height))
}

const AMBER: Rgb = [0xFF, 0xC8, 0x5C];
const PICKED: Rgb = [0x20, 0x2B, 0x54];
const RULE: Rgb = [0x22, 0x29, 0x44];

fn tone(t: super::Tone) -> Rgb {
    use super::Tone;
    match t {
        Tone::Heading | Tone::Text => TEXT,
        Tone::Dim => DIM,
        Tone::Value | Tone::Now => TEAL,
        Tone::Fixed | Tone::Later => AMBER,
        Tone::Rgb(c) => c,
    }
}

fn row_height(band: &super::Band) -> f32 {
    use super::Band;
    match band {
        Band::Plain | Band::Selected => 24.0,
        Band::Title => 36.0,
        Band::Rule => 12.0,
        Band::Head => 46.0,
        Band::Bars(_) => 44.0,
        Band::Meter { thick, .. } => f32::from(*thick).max(2.0) + 8.0,
    }
}

fn paint_panel(panel: &super::Panel, width: u32, height: u32) -> Option<(u32, u32, Vec<[u8; 4]>)> {
    use super::Band;
    if matches!(panel.rows.first().map(|r| &r.band), Some(Band::Head))
        && matches!(panel.rows.get(1).map(|r| &r.band), Some(Band::Bars(_)))
        && panel.rows.len() >= 5
    {
        return detailed::picture(&panel.rows, width, height);
    }
    let k = (height as f32 / REF_H).max(0.6) * super::panels::scale();
    let cell = 8.4 * k;
    let inner = f32::from(panel.columns) * cell;
    let (padx, pady, shadow) = (20.0 * k, 16.0 * k, 18.0 * k);
    let body: f32 = panel.rows.iter().map(|r| row_height(&r.band)).sum::<f32>() * k;
    let (cw, ch) = (inner + 2.0 * padx, body + 2.0 * pady + 2.0 * k);
    let (w, h) = ((cw + 2.0 * shadow).ceil() as u32, (ch + 2.0 * shadow).ceil() as u32);
    if w > width || h > height {
        return None;
    }
    let card = (shadow, shadow, shadow + cw, shadow + ch);
    let r = 16.0 * k;
    let key = BackgroundKey::new(1, w, h, k, card, r);
    let mut c = background(key, w, h, |c| {
        shape(c, (card.0, card.1 + 4.0 * k, card.2, card.3 + 4.0 * k), r, shadow, |_, _| [0, 0, 0], |d| {
            if d <= 0.0 { 0.5 } else { 0.5 * (-d / (shadow * 0.45)).exp() }
        });
        shape(c, card, r, 1.0, |_, y| mix(NIGHT_TOP, NIGHT_LOW, (y - card.1) / ch), |d| inside(d) * 0.94);
        shape(c, card, r, 1.0, |_, _| EDGE, |d| inside(d.abs() - 0.6 * k.max(1.0)));
        let glow = (card.0 + r, card.1, card.2 - r, card.1 + 2.0 * k);
        shape(c, glow, k, 1.0, |x, _| aurora((x - glow.0) / (glow.2 - glow.0)), |d| inside(d) * 0.85);
    });
    c.k = k;
    c.face = Face::Segoe;
    c.halo = false;

    let (left, right) = (card.0 + padx, card.2 - padx);
    let width_of = |s: &super::Span| leila_core::i18n::display_width(&s.text) as u16;
    let mut y = card.1 + pady + 2.0 * k;
    for row in &panel.rows {
        let rh = row_height(&row.band) * k;
        match &row.band {
            Band::Rule => {
                let line = (left, y + rh / 2.0 - 0.5 * k, right, y + rh / 2.0 + 0.5 * k);
                shape(&mut c, line, 0.5 * k, 1.0, |_, _| RULE, inside);
            }
            Band::Bars(bars) => {
                let n = bars.len().max(1) as f32;
                let step = (right - left) / n;
                for (i, &(v, t)) in bars.iter().enumerate() {
                    let bh = (f32::from(v) / 255.0 * (rh - 6.0 * k)).max(k);
                    let x0 = left + i as f32 * step;
                    let col = if matches!(t, super::Tone::Fixed) { AMBER } else { aurora(i as f32 / n) };
                    let bar = (x0, y + rh - 3.0 * k - bh, x0 + (step - k).max(k), y + rh - 3.0 * k);
                    shape(&mut c, bar, 0.0, 1.0, |_, _| col, |d| inside(d) * 0.9);
                }
            }
            Band::Meter { parts, mark, thick } => {
                let t = f32::from(*thick).max(2.0) * k;
                let track = (left, y + 3.0 * k, right, y + 3.0 * k + t);
                shape(&mut c, track, t / 2.0, 1.0, |_, _| TRACK, inside);
                let mut x = left;
                for &(len, col) in parts {
                    let to = (x + (right - left) * f32::from(len) / 65535.0).min(right);
                    if to > x + 0.5 {
                        shape(&mut c, (x, track.1, to, track.3), 0.0, 1.0, |_, _| col, inside);
                    }
                    x = to;
                }
                if let Some(m) = mark {
                    let mx = left + (right - left) * f32::from(*m) / 65535.0;
                    shape(&mut c, (mx - 0.75 * k, y, mx + 0.75 * k, y + rh - 2.0 * k), 0.0, 1.0, |_, _| TEXT, inside);
                }
            }
            Band::Head => {
                let mut x = left;
                for (i, s) in row.spans.iter().enumerate() {
                    if i > 0 && s.column + width_of(s) == panel.columns {
                        c.text(right, y + 16.0 * k, 16.0 * k, 600, tone(s.tone), 1.0, Align::Right, &s.text);
                    } else if i == 0 {
                        x += c.text(x, y, 32.0 * k, 600, tone(s.tone), 1.0, Align::Left, &s.text) + 8.0 * k;
                    } else {
                        x += c.text(x, y + 16.0 * k, 16.0 * k, 400, tone(s.tone), 1.0, Align::Left, &s.text) + 6.0 * k;
                    }
                }
            }
            band => {
                let (size, weight) = if matches!(band, Band::Title) { (17.0, 600) } else { (14.0, 400) };
                if matches!(band, Band::Selected) {
                    let pick = (left - 8.0 * k, y, right + 8.0 * k, y + rh);
                    shape(&mut c, pick, 6.0 * k, 1.0, |_, _| PICKED, inside);
                    shape(&mut c, (pick.0, pick.1 + 4.0 * k, pick.0 + 3.0 * k, pick.3 - 4.0 * k), 1.5 * k, 1.0, |_, _| TEAL, inside);
                }
                let ty = y + (rh - size * 1.33 * k) / 2.0;
                for s in &row.spans {
                    let weight = if matches!(s.tone, super::Tone::Heading) { 600 } else { weight };
                    if s.column > 0 && s.column + width_of(s) == panel.columns {
                        c.text(right, ty, size * k, weight, tone(s.tone), 1.0, Align::Right, &s.text);
                    } else {
                        c.text(left + f32::from(s.column) * cell, ty, size * k, weight, tone(s.tone), 1.0, Align::Left, &s.text);
                    }
                }
            }
        }
        y += rh;
    }
    Some((w, h, straight(&c.px)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_grouped_by_three() {
        assert_eq!(grouped(7), "7");
        assert_eq!(grouped(1234), "1\u{202F}234");
        assert_eq!(grouped(1_234_567), "1\u{202F}234\u{202F}567");
    }

    #[test]
    fn the_card_fits_and_is_solid_in_its_middle() {
        let detail = "Loaded 2\u{202F}000  Skipped 80\u{202F}000  New 0";
        let (w, h, px) = paint_progress("Loading your shaders", detail, "120 per second, about 8 min left", 420, 1000, 1920, 1080).expect("painted");
        assert!(w <= 1920 && h <= 1080 && px.len() == (w * h) as usize);
        assert!(px[(h / 2 * w + w / 2) as usize][3] >= 240);
        assert_eq!(px[0][3], 0);
        assert!(paint_progress("x", "", "", 1, 2, 300, 100).is_none());
    }

    #[test]
    fn a_text_panel_is_painted_as_a_card() {
        use super::super::{Band, Panel, Row, Span, Tone};
        let span = |column, text: &str, tone| Span { column, text: text.into(), tone };
        let p = Panel {
            columns: 30,
            rows: vec![
                Row { band: Band::Head, spans: vec![span(0, "60", Tone::Heading), span(5, "fps", Tone::Dim), span(23, "16.7 ms", Tone::Value)] },
                Row { band: Band::Bars(vec![(100, Tone::Value), (250, Tone::Fixed)]), spans: vec![] },
                Row { band: Band::Rule, spans: vec![] },
                Row { band: Band::Plain, spans: vec![span(0, "1% low", Tone::Text), span(25, "52 fps", Tone::Value)] },
                Row { band: Band::Meter { parts: vec![(30000, [200, 100, 50])], mark: Some(50000), thick: 4 }, spans: vec![] },
            ],
        };
        let (w, h, px) = paint_panel(&p, 1920, 1080).expect("painted");
        assert_eq!(px.len(), (w * h) as usize);
        assert!(px[(h / 2 * w + 30) as usize][3] >= 200);
    }

    #[test]
    fn cached_backgrounds_are_bit_identical_to_fresh_paints() {
        use super::super::{Band, Panel, Row, Span, Tone};
        let span = |column, text: &str, tone| Span { column, text: text.into(), tone };
        let panel = Panel {
            columns: 30,
            rows: vec![
                Row { band: Band::Title, spans: vec![span(0, "Performance", Tone::Heading)] },
                Row { band: Band::Bars(vec![(100, Tone::Value); 12]), spans: vec![] },
                Row { band: Band::Rule, spans: vec![] },
                Row { band: Band::Plain, spans: vec![span(0, "fps", Tone::Text), span(27, "60", Tone::Value)] },
                Row { band: Band::Meter { parts: vec![(30000, [200, 100, 50])], mark: Some(50000), thick: 4 }, spans: vec![] },
            ],
        };
        forget_backgrounds();
        let fresh = paint_panel(&panel, 1920, 1080).expect("painted");
        forget_backgrounds();
        let again = paint_panel(&panel, 1920, 1080).expect("painted");
        assert_eq!(fresh, again);
        let cached = paint_panel(&panel, 1920, 1080).expect("painted");
        assert_eq!(again, cached);
        let mut changed = panel.clone();
        changed.rows[3].spans[1].text = "59".into();
        let hit = paint_panel(&changed, 1920, 1080).expect("painted");
        forget_backgrounds();
        let fresh_changed = paint_panel(&changed, 1920, 1080).expect("painted");
        assert_eq!(hit, fresh_changed);
        forget_backgrounds();
        let a = paint_progress("t", "d", "", 10, 100, 1920, 1080).expect("painted");
        forget_backgrounds();
        let b = paint_progress("t", "d", "", 10, 100, 1920, 1080).expect("painted");
        assert_eq!(a, b);
        let hit = paint_progress("t2", "d2", "", 20, 100, 1920, 1080).expect("painted");
        forget_backgrounds();
        let fresh_hit = paint_progress("t2", "d2", "", 20, 100, 1920, 1080).expect("painted");
        assert_eq!(hit, fresh_hit);
    }
}
