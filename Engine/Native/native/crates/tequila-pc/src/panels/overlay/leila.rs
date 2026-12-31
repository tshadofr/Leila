//! Leila's own two cards of how the game runs (F9, "Performance overlay" in F1): drawn by the normal engine's files ([`crate::overlay`]) from this
//! renderer's figures.
use std::sync::Arc;

use larp_core::i18n;

use super::{ENOUGH, LINE_BYTES, Memory, gigabytes, look};
use crate::overlay::{Band, Row, Span, Tone, card, painted, panels};
use crate::panels::figures::Figures;
use crate::panels::{Pane, texel};
use crate::{render, settings};

/// Frames in the large card's graph.
const GRAPH: usize = 120;

/// How much there is of the figures at the start: 0 nothing, 1 the small card, 2 the large one.
pub(in crate::panels) fn at_start(said: &str) -> u8 {
    match said.trim().to_ascii_lowercase().as_str() {
        "" | "0" | "off" => 0,
        "mini" | "small" => 1,
        _ => 2,
    }
}

/// The card with these figures for a picture of this size. None: it has no room.
pub(in crate::panels) fn pane(numbers: &Figures, large: bool, picture: [u32; 2]) -> Option<Arc<Pane>> {
    let look = look::now();
    let percent = |part: f32| format!("{:.0}", part * 100.0);
    panels::set("panel_scale", &percent(settings::panel_scale()));
    panels::set("panel_opacity", &percent(settings::panel_opacity().unwrap_or(look.opacity)));
    panels::set("panel_color", look.colour());
    panels::set("panel_small_detail", if look.detail { "1" } else { "0" });
    let [_, height] = picture;
    let (size, texels) = if large {
        let (w, h, pixels) = card::large(&rows(numbers), picture)?;
        ([w, h], pixels.into_iter().map(texel).collect())
    } else {
        let low = numbers.slow.filter(|_| numbers.last.len() >= ENOUGH).map(|s| s[0]);
        let card = painted::little(numbers.frame, low, numbers.shown, &numbers.last, height);
        ([card.w, card.h], card.px.chunks_exact(4).map(|p| u32::from_be_bytes([p[3], p[0], p[1], p[2]])).collect())
    };
    let margin = (14 * height).div_ceil(941);
    let corner = look.corner.unwrap_or([!settings::panel_left(), false]);
    let at = std::array::from_fn(|i| {
        let free = picture[i].saturating_sub(size[i]);
        if corner[i] { free.saturating_sub(margin) } else { margin.min(free) }
    });
    Some(Arc::new(Pane { at, size, texels }))
}

fn span(text: impl Into<String>, tone: Tone) -> Span {
    Span { column: 0, text: text.into(), tone }
}

fn line(label: &str, value: impl Into<String>, tone: Tone) -> Row {
    Row { band: Band::Plain, spans: vec![span(label, Tone::Dim), span(value, tone)] }
}

fn rows(n: &Figures) -> Vec<Row> {
    let mut head = vec![span(n.frame.map_or("-".into(), |ms| format!("{:.0}", 1000.0 / ms.max(0.001))), Tone::Heading)];
    head.extend(n.shown.filter(|_| n.frame.is_some()).map(|shown| span(format!("({shown})"), Tone::Text)));
    head.push(span("fps", Tone::Dim));
    head.extend(n.frame.map(|ms| span(format!("{ms:.1} ms"), Tone::Value)));

    let last = &n.last[n.last.len().saturating_sub(GRAPH)..];
    let mut sorted = last.to_vec();
    sorted.sort_by(f32::total_cmp);
    let median = sorted.get(sorted.len() / 2).copied().unwrap_or(0.0);
    let top = sorted.last().copied().unwrap_or(0.0).max(1000.0 / 30.0);
    let bars = last.iter().map(|&ms| ((ms / top * 255.0).clamp(0.0, 255.0) as u8, if ms > 1.5 * median { Tone::Fixed } else { Tone::Value })).collect();

    let mut rows = vec![Row { band: Band::Head, spans: head }, Row { band: Band::Bars(bars), spans: Vec::new() }];
    let slow = n.slow.filter(|_| n.last.len() >= ENOUGH);
    for (i, key) in ["perf.1pct_low", "perf.01pct_low", "perf.longest"].into_iter().enumerate() {
        let said = slow.map_or("-".into(), |s| format!("{:.0} fps {:.1} ms", 1000.0 / s[i].max(0.001), s[i]));
        rows.push(line(i18n::text(key), said, Tone::Value));
    }
    rows.extend(n.card.map(|busy| line("GPU", format!("{busy:.0}%"), Tone::Value)));
    rows.extend(Memory::now().map(|m| line("Commit", format!("{:.1} GB", gigabytes(m.committed)), Tone::Value)));
    let [own, beside] = render::figures::segments();
    let of = |[used, given]: [u64; 2]| (format!("{:.1} / {:.1} GB", gigabytes(used), gigabytes(given)), if used > given { Tone::Fixed } else { Tone::Value });
    if let Some(own) = own {
        let (said, tone) = of(own);
        rows.push(line("VRAM", said, tone));
        rows.extend(memory(own, &render::figures::kept()));
    }
    if let Some(beside) = beside.filter(|b| b[0] >= 1 << 29) {
        let (said, tone) = of(beside);
        rows.push(line(i18n::text("perf.shared"), said, tone));
    }
    rows.push(line(i18n::text("perf.pipelines"), render::figures::counted().pipelines.to_string(), Tone::Value));
    if n.waiting > 0 {
        rows.push(line(i18n::text("perf.compiling"), n.waiting.to_string(), Tone::Fixed));
    }
    rows
}

/// The card's memory by what it is for: a bar with a mark at what Windows gives, and a line for each.
fn memory([used, given]: [u64; 2], kept: &render::figures::Kept) -> Vec<Row> {
    let mut parts = vec![
        ("streamed textures", kept.files, [86, 156, 255]),
        ("other textures", kept.drawn, [255, 146, 72]),
        ("buffers", kept.buffers, [184, 124, 255]),
        (i18n::text("perf.heaps_free"), kept.free, [112, 132, 162]),
    ];
    let named: u64 = parts.iter().map(|p| p.1).sum();
    parts.push((i18n::text("perf.unnamed_vram"), used.saturating_sub(named), [84, 92, 110]));
    let whole = given.max(used).max(named).max(1);
    let share = |bytes: u64| (u128::from(bytes) * u128::from(u16::MAX) / u128::from(whole)) as u16;
    let meter = |parts, mark, thick| Row { band: Band::Meter { parts, mark, thick }, spans: Vec::new() };
    parts[..4].sort_by_key(|p| std::cmp::Reverse(p.1));
    let mut rows = vec![meter(parts.iter().map(|&(_, bytes, colour)| (share(bytes), colour)).collect(), Some(share(given)), 4)];
    parts.sort_by_key(|p| std::cmp::Reverse(p.1));
    for &(name, bytes, colour) in parts.iter().filter(|p| p.1 >= LINE_BYTES) {
        let said = if bytes >= 1 << 30 { format!("{:.1} GB", gigabytes(bytes)) } else { format!("{} MB", bytes >> 20) };
        rows.extend([line(name, said, Tone::Text), meter(vec![(share(bytes), colour)], None, 2)]);
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_start_is_what_the_menu_kept() {
        assert_eq!(["", "0", " off", "mini", "small", "1"].map(at_start), [0, 0, 0, 1, 1, 2]);
    }

    /// Both cards, whatever is known, and as files to look at: in the folder `pictures` of the folder that was built in.
    #[test]
    fn both_cards_lie_in_the_picture() {
        let _one = settings::alone();
        let folder = std::env::current_exe().unwrap().ancestors().nth(3).unwrap().join("pictures");
        std::fs::create_dir_all(&folder).unwrap();
        let mut full = Figures::of_frames(&(0..3000).map(|i| if i % 41 == 0 { 31.0 } else { 16.4 + (i % 7) as f32 * 0.1 }).collect::<Vec<_>>());
        (full.card, full.waiting) = (Some(97.0), 12);
        let shown = Figures { shown: Some(118), ..full.clone() };
        for (name, numbers) in [("none", &Figures::default()), ("full", &full), ("shown", &shown)] {
            for large in [false, true] {
                for picture in [[1280, 720], [3440, 1440], [3840, 2160]] {
                    let pane = pane(numbers, large, picture).unwrap();
                    let margin = (14 * picture[1]).div_ceil(941);
                    assert_eq!(pane.at, [margin; 2]);
                    assert!((0..2).all(|i| pane.at[i] + pane.size[i] <= picture[i]));
                    assert_eq!(pane.texels.len() as u32, pane.size[0] * pane.size[1]);
                    assert_eq!(pane.texels[0] >> 24, 0, "its corners are round");
                    let size = pane.size.map(|n| n + 2 * margin);
                    let mut texels: Vec<u8> = (0..size[0] * size[1]).flat_map(|i| [70 + (i % size[0] * 120 / size[0]) as u8, 110, 90 + (i / size[0] * 100 / size[1]) as u8]).collect();
                    for (i, &t) in pane.texels.iter().enumerate() {
                        let at = (margin + i as u32 / pane.size[0]) * size[0] + margin + i as u32 % pane.size[0];
                        for (c, shift) in texels[3 * at as usize..][..3].iter_mut().zip([16, 8, 0]) {
                            *c = (u32::from(*c) * (255 - (t >> 24)) / 255 + (t >> shift & 255)).min(255) as u8;
                        }
                    }
                    let file = format!("leila-{}-{name}-{}.png", if large { "large" } else { "small" }, picture[1]);
                    std::fs::write(folder.join(file), render::pictures::png(size, &texels)).unwrap();
                }
            }
        }
    }

    #[test]
    fn the_cards_memory_is_a_bar_and_a_line_for_each_part() {
        const GB: u64 = 1 << 30;
        let kept = render::figures::Kept { files: 4 * GB, free: GB / 32, drawn: 2 * GB, buffers: 3 * GB, rays: 0 };
        let rows = memory([12 * GB, 10 * GB], &kept);
        let names: Vec<_> = rows.iter().filter(|r| r.band == Band::Plain).map(|r| r.spans[1].text.as_str()).collect();
        assert_eq!(names, ["4.0 GB", "3.0 GB", "3.0 GB", "2.0 GB"], "nothing for what is small");
        let Band::Meter { parts, mark: Some(mark), .. } = &rows[0].band else { panic!("a bar") };
        assert!(parts.iter().map(|p| u32::from(p.0)).sum::<u32>() <= u32::from(u16::MAX) && *mark < u16::MAX);
    }
}
