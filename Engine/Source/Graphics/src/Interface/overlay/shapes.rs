use std::sync::Mutex;

use super::painted::canvas::{Canvas, Face};

type Rgb = [u8; 3];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct BackgroundKey {
    site: u8,
    w: u32,
    h: u32,
    k: u32,
    card: [u32; 4],
    r: u32,
}

impl BackgroundKey {
    pub(crate) fn new(site: u8, w: u32, h: u32, k: f32, (x0, y0, x1, y1): (f32, f32, f32, f32), r: f32) -> Self {
        Self {
            site,
            w,
            h,
            k: k.to_bits(),
            card: [x0.to_bits(), y0.to_bits(), x1.to_bits(), y1.to_bits()],
            r: r.to_bits(),
        }
    }
}

static BACKGROUNDS: Mutex<[Option<(BackgroundKey, Vec<u8>)>; 3]> =
    Mutex::new([const { None }; 3]);

pub(crate) fn background(
    key: BackgroundKey,
    w: u32,
    h: u32,
    paint: impl FnOnce(&mut Canvas),
) -> Canvas {
    let slot = usize::from(key.site);
    {
        let cache = BACKGROUNDS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((cached, px)) = &cache[slot]
            && *cached == key
        {
            return Canvas {
                w,
                h,
                px: px.clone(),
                face: Face::Plain,
                k: 1.0,
                halo: true,
            };
        }
    }
    let mut c = Canvas::new(w, h);
    paint(&mut c);
    let mut cache = BACKGROUNDS.lock().unwrap_or_else(|e| e.into_inner());
    cache[slot] = Some((key, c.px.clone()));
    c
}

#[cfg(test)]
pub(crate) fn forget_backgrounds() {
    let mut cache = BACKGROUNDS.lock().unwrap_or_else(|e| e.into_inner());
    cache[0] = None;
    cache[1] = None;
    cache[2] = None;
}

pub(crate) fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    std::array::from_fn(|i| (f32::from(a[i]) + (f32::from(b[i]) - f32::from(a[i])) * t).round() as u8)
}

fn rounded((x0, y0, x1, y1): (f32, f32, f32, f32), r: f32, x: f32, y: f32) -> f32 {
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let (hx, hy) = ((x1 - x0) / 2.0 - r, (y1 - y0) / 2.0 - r);
    let (dx, dy) = ((x - cx).abs() - hx, (y - cy).abs() - hy);
    let out = (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt();
    out + dx.max(dy).min(0.0) - r
}

pub(crate) fn shape(
    c: &mut Canvas,
    rect: (f32, f32, f32, f32),
    r: f32,
    reach: f32,
    color: impl Fn(f32, f32) -> Rgb,
    alpha: impl Fn(f32) -> f32,
) {
    let (w, h) = (c.w as i32, c.h as i32);
    let xa = ((rect.0 - reach).floor() as i32).max(0);
    let xb = ((rect.2 + reach).ceil() as i32).min(w);
    let ya = ((rect.1 - reach).floor() as i32).max(0);
    let yb = ((rect.3 + reach).ceil() as i32).min(h);
    for y in ya..yb {
        for x in xa..xb {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let a = alpha(rounded(rect, r, fx, fy)).clamp(0.0, 1.0);
            if a <= 0.0 {
                continue;
            }
            let rgb = color(fx, fy);
            let i = ((y * w + x) * 4) as usize;
            let p = &mut c.px[i..i + 4];
            let keep = 1.0 - a;
            for k in 0..3 {
                p[k] = (f32::from(rgb[k]) * a + f32::from(p[k]) * keep).round() as u8;
            }
            p[3] = (255.0 * a + f32::from(p[3]) * keep).round() as u8;
        }
    }
}

pub(crate) fn inside(d: f32) -> f32 {
    0.5 - d
}

pub(crate) fn straight(px: &[u8]) -> Vec<[u8; 4]> {
    px.chunks_exact(4)
        .map(|p| {
            let a = p[3];
            if a == 0 {
                return [0, 0, 0, 0];
            }
            let un = |c: u8| ((u32::from(c) * 255 + u32::from(a) / 2) / u32::from(a)).min(255) as u8;
            [un(p[0]), un(p[1]), un(p[2]), a]
        })
        .collect()
}

pub(crate) fn dock_background(w: u32, h: u32, k: f32, page: u8, draw: impl FnOnce(&mut Canvas)) -> Canvas {
    background(BackgroundKey::new(2, w, h, k, (page as f32, 0.0, w as f32, h as f32), 24.0), w, h, draw)
}

pub fn leila_mark(x: usize, y: usize, side: usize) -> f32 {
    const MASK: &[u8; 300 * 300] = include_bytes!("leila-mark.a8");
    static AREA: std::sync::OnceLock<Vec<u32>> = std::sync::OnceLock::new();
    if x >= side || y >= side { return 0.0; }
    let area = AREA.get_or_init(|| {
        let mut table = vec![0u32; 301 * 301];
        for (row, data) in MASK.chunks_exact(300).enumerate() {
            let mut sum = 0;
            for (col, &pixel) in data.iter().enumerate() {
                sum += u32::from(if pixel < 8 { 0 } else { pixel });
                let i = (row + 1) * 301 + col + 1;
                table[i] = table[i - 301] + sum;
            }
        }
        table
    });
    let edge = |n: usize| (n * 300 + side / 2) / side;
    let x0 = edge(x).min(299);
    let y0 = edge(y).min(299);
    let x1 = edge(x+1).max(x0+1);
    let y1 = edge(y+1).max(y0+1);
    let sum = area[y1*301+x1] + area[y0*301+x0] - area[y0*301+x1] - area[y1*301+x0];
    sum as f32 / (255 * (x1-x0) * (y1-y0)) as f32
}
