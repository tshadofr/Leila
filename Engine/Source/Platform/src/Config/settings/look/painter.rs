use std::collections::HashMap;
use std::ffi::c_void;

use super::painter_parts::{i18n, leila_mark, t};

pub(super) fn key_names(text: &str) -> Vec<String> {
    if text.starts_with('(') {
        return Vec::new();
    }
    text.split(',').map(|k| k.trim().to_owned()).filter(|k| !k.is_empty()).collect()
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Control {
    Switch(bool),
    Choice,
    Key(bool),
}

#[derive(Clone)]
pub(super) enum Line {
    Heading(String),
    Row { label: String, value: String, values: Vec<String>, control: Control, dim: bool, pending: bool },
}

#[derive(Clone)]
pub(super) struct View {
    pub(super) chinese: bool,
    pub(super) title: String,
    pub(super) changed: Vec<usize>,
    pub(super) tabs: Vec<String>,
    pub(super) tab: usize,
    pub(super) lines: Vec<Line>,
    pub(super) picked: usize,
    pub(super) help_title: String,
    pub(super) help_text: String,
    pub(super) options: Vec<(String, bool)>,
    pub(super) barred: Vec<usize>,
    pub(super) choosing: Option<usize>,
    pub(super) notes: Vec<String>,
    pub(super) foot_note: Option<String>,
    pub(super) pad: bool,
    pub(super) ask_reset: bool,
    pub(super) see: u8,
    pub(super) text: f32,
    pub(super) words: Words,
}

#[derive(Clone)]
pub(super) struct Words {
    pub(super) options: String,
    pub(super) buttons: [(String, char); 5],
    pub(super) reset_title: String,
    pub(super) reset_text: String,
    pub(super) yes: String,
    pub(super) no: String,
}

pub(super) fn upper(text: &str, chinese: bool) -> String {
    if chinese { text.to_owned() } else { text.to_uppercase() }
}

pub(super) type Rgb = (u8, u8, u8);

pub(super) const NIGHT_TOP: Rgb = (57, 27, 64);
pub(super) const NIGHT_LOW: Rgb = (33, 14, 40);
pub(super) const VEIL: Rgb = (24, 9, 31);
pub(super) const EDGE: Rgb = (128, 85, 120);
pub(super) const RULE: Rgb = (85, 54, 76);
pub(super) const PICKED: Rgb = (109, 56, 91);
pub(super) const PANEL: Rgb = (34, 16, 42);
pub(super) const TEXT: Rgb = (251, 242, 248);
pub(super) const SOFT: Rgb = (205, 181, 210);
pub(super) const DIM: Rgb = (170, 145, 177);
pub(super) const TEAL: Rgb = (244, 169, 210);
pub(super) const BLUE: Rgb = (247, 182, 201);
pub(super) const VIOLET: Rgb = (255, 158, 122);
pub(super) const AMBER: Rgb = (245, 207, 98);
pub(super) const OFF: Rgb = (104, 65, 90);
pub(super) const CAP: Rgb = (50, 24, 49);
pub(super) const CAP_EDGE: Rgb = (151, 98, 127);

pub(super) const TITLE_FACE: &str = "Bahnschrift";
pub(super) const BODY_FACE: &str = "Segoe UI";
pub(super) const CHINESE_FACE: &str = "Microsoft YaHei UI";

#[repr(C)]
pub(super) struct BitmapInfoHeader {
    pub(super) size: u32,
    pub(super) width: i32,
    pub(super) height: i32,
    pub(super) planes: u16,
    pub(super) bit_count: u16,
    pub(super) compression: u32,
    pub(super) size_image: u32,
    pub(super) x_pels_per_meter: i32,
    pub(super) y_pels_per_meter: i32,
    pub(super) clr_used: u32,
    pub(super) clr_important: u32,
}

#[repr(C)]
pub(super) struct BitmapInfo {
    header: BitmapInfoHeader,
    colors: [u32; 1],
}

#[repr(C)]
pub(super) struct GdiSize {
    pub(super) cx: i32,
    pub(super) cy: i32,
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateCompatibleDC(hdc: *mut c_void) -> *mut c_void;
    fn DeleteDC(hdc: *mut c_void) -> i32;
    fn CreateDIBSection(
        hdc: *mut c_void,
        info: *const BitmapInfo,
        usage: u32,
        bits: *mut *mut c_void,
        section: *mut c_void,
        offset: u32,
    ) -> *mut c_void;
    fn SelectObject(hdc: *mut c_void, object: *mut c_void) -> *mut c_void;
    fn DeleteObject(object: *mut c_void) -> i32;
    #[allow(clippy::too_many_arguments)]
    fn CreateFontW(
        height: i32,
        width: i32,
        escapement: i32,
        orientation: i32,
        weight: i32,
        italic: u32,
        underline: u32,
        strikeout: u32,
        charset: u32,
        out_precision: u32,
        clip_precision: u32,
        quality: u32,
        pitch_and_family: u32,
        face: *const u16,
    ) -> *mut c_void;
    fn SetBkMode(hdc: *mut c_void, mode: i32) -> i32;
    fn SetTextColor(hdc: *mut c_void, color: u32) -> u32;
    fn TextOutW(hdc: *mut c_void, x: i32, y: i32, text: *const u16, count: i32) -> i32;
    fn GetTextExtentPoint32W(hdc: *mut c_void, text: *const u16, count: i32, size: *mut GdiSize) -> i32;
    fn GdiFlush() -> i32;
}

pub(super) const TRANSPARENT: i32 = 1;
pub(super) const ANTIALIASED_QUALITY: u32 = 4;
pub(super) const DEFAULT_CHARSET: u32 = 1;

pub(super) type Font = (&'static str, u32, i32);

pub(super) struct Canvas {
    pub(super) dc: *mut c_void,
    pub(super) bitmap: *mut c_void,
    pub(super) old: *mut c_void,
    pub(super) bits: *mut u8,
    pub(super) w: i32,
    pub(super) h: i32,
    pub(super) fonts: HashMap<Font, *mut c_void>,
    pub(super) chinese: bool,
}

impl Canvas {
    pub(super) fn new(w: u32, h: u32, chinese: bool) -> Option<Canvas> {
        let info = BitmapInfo {
            header: BitmapInfoHeader {
                size: size_of::<BitmapInfoHeader>() as u32,
                width: w as i32,
                height: -(h as i32),
                planes: 1,
                bit_count: 32,
                compression: 0,
                size_image: 0,
                x_pels_per_meter: 0,
                y_pels_per_meter: 0,
                clr_used: 0,
                clr_important: 0,
            },
            colors: [0],
        };
        unsafe {
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            if dc.is_null() {
                return None;
            }
            let mut bits: *mut c_void = std::ptr::null_mut();
            let bitmap = CreateDIBSection(dc, &info, 0, &mut bits, std::ptr::null_mut(), 0);
            if bitmap.is_null() || bits.is_null() {
                DeleteDC(dc);
                return None;
            }
            let old = SelectObject(dc, bitmap);
            SetBkMode(dc, TRANSPARENT);
            Some(Canvas { dc, bitmap, old, bits: bits.cast(), w: w as i32, h: h as i32, fonts: HashMap::new(), chinese })
        }
    }

    pub(super) fn px(&mut self) -> &mut [u8] {
        unsafe {
            GdiFlush();
            std::slice::from_raw_parts_mut(self.bits, (self.w * self.h * 4) as usize)
        }
    }

    pub(super) fn font(&mut self, (face, px, weight): Font) -> *mut c_void {
        let face = if self.chinese { CHINESE_FACE } else { face };
        *self.fonts.entry((face, px, weight)).or_insert_with(|| {
            let name: Vec<u16> = face.encode_utf16().chain([0]).collect();
            unsafe { CreateFontW(-(px as i32), 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET, 0, 0, ANTIALIASED_QUALITY, 0, name.as_ptr()) }
        })
    }

    pub(super) fn width(&mut self, text: &str, font: Font) -> f32 {
        let f = self.font(font);
        let wide: Vec<u16> = text.encode_utf16().collect();
        let mut size = GdiSize { cx: 0, cy: 0 };
        unsafe {
            SelectObject(self.dc, f);
            GetTextExtentPoint32W(self.dc, wide.as_ptr(), wide.len() as i32, &mut size);
        }
        size.cx as f32
    }

    pub(super) fn text(&mut self, x: f32, mid: f32, text: &str, font: Font, (r, g, b): Rgb) {
        let f = self.font(font);
        let wide: Vec<u16> = text.encode_utf16().collect();
        let top = mid - font.1 as f32 * if font.0 == BODY_FACE { 0.70 } else { 0.62 };
        unsafe {
            SelectObject(self.dc, f);
            SetTextColor(self.dc, u32::from(r) | u32::from(g) << 8 | u32::from(b) << 16);
            TextOutW(self.dc, x.round() as i32, top.round() as i32, wide.as_ptr(), wide.len() as i32);
        }
    }

    pub(super) fn text_right(&mut self, right: f32, mid: f32, text: &str, font: Font, rgb: Rgb) {
        let w = self.width(text, font);
        self.text(right - w, mid, text, font, rgb);
    }

    pub(super) fn fitted(&mut self, text: &str, font: Font, room: f32) -> String {
        if self.width(text, font) <= room {
            return text.to_owned();
        }
        let chars: Vec<char> = text.chars().collect();
        for n in (0..chars.len()).rev() {
            let cut = chars[..n].iter().collect::<String>().trim_end().to_owned() + "…";
            if self.width(&cut, font) <= room {
                return cut;
            }
        }
        String::new()
    }

    pub(super) fn wrap(&mut self, text: &str, font: Font, room: f32) -> Vec<String> {
        let mut lines = Vec::new();
        let mut line = String::new();
        let cjk = text.chars().any(|c| i18n::char_width(c) > 1);
        let pieces: Vec<String> =
            if cjk { text.chars().map(String::from).collect() } else { text.split_whitespace().map(|w| format!("{w} ")).collect() };
        for p in pieces {
            let next = format!("{line}{p}");
            if !line.is_empty() && self.width(next.trim_end(), font) > room {
                lines.push(line.trim_end().to_owned());
                line = p;
            } else {
                line = next;
            }
        }
        if !line.trim().is_empty() {
            lines.push(line.trim_end().to_owned());
        }
        lines
    }

    pub(super) fn put(px: &mut [u8], w: i32, h: i32, x: i32, y: i32, rgb: Rgb, a: f32, solid: bool) {
        if x < 0 || y < 0 || x >= w || y >= h || a <= 0.0 {
            return;
        }
        let a = a.min(1.0);
        let i = (y * w + x) as usize * 4;
        let p = &mut px[i..i + 4];
        if a == 1.0 {
            Self::fill(p, rgb, solid);
            return;
        }
        let (r, g, b) = rgb;
        p[0] = mix(p[0], b, a);
        p[1] = mix(p[1], g, a);
        p[2] = mix(p[2], r, a);
        if solid {
            let old = if p[3] == 0 { 255.0 } else { f32::from(p[3]) };
            p[3] = (old + (255.0 - old) * a).round().clamp(1.0, 255.0) as u8;
        }
    }

    pub(super) fn fill(px: &mut [u8], (r, g, b): Rgb, solid: bool) {
        let bytes = [b, g, r];
        for p in px.chunks_exact_mut(4) {
            p[..3].copy_from_slice(&bytes);
            if solid {
                p[3] = 255;
            }
        }
    }

    pub(super) fn rect(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, rgb: Rgb, a: f32, solid: bool) {
        let (w, h) = (self.w, self.h);
        let px = self.px();
        let (left, right) = ((x0.floor() as i32).max(0), (x1.ceil() as i32).min(w));
        let (inner_left, inner_right) = ((x0.ceil() as i32).max(left), (x1.floor() as i32).min(right));
        for y in (y0.floor() as i32).max(0)..(y1.ceil() as i32).min(h) {
            let cy = (y1.min(y as f32 + 1.0) - y0.max(y as f32)).clamp(0.0, 1.0);
            let mut x = left;
            while x < right {
                if x == inner_left && inner_left < inner_right && a * cy >= 1.0 {
                    let at = (y * w) as usize * 4;
                    Self::fill(
                        &mut px[at + inner_left as usize * 4..at + inner_right as usize * 4],
                        rgb,
                        solid,
                    );
                    x = inner_right;
                    continue;
                }
                let cx = (x1.min(x as f32 + 1.0) - x0.max(x as f32)).clamp(0.0, 1.0);
                Self::put(px, w, h, x, y, rgb, a * cx * cy, solid);
                x += 1;
            }
        }
    }

    pub(super) fn gradient(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, left: Rgb, right: Rgb) {
        let (w, h) = (self.w, self.h);
        let px = self.px();
        let span = (x1 - x0).max(1.0);
        for x in (x0.floor() as i32).max(0)..(x1.ceil() as i32).min(w) {
            let t = ((x as f32 + 0.5 - x0) / span).clamp(0.0, 1.0);
            let cx = (x1.min(x as f32 + 1.0) - x0.max(x as f32)).clamp(0.0, 1.0);
            let c = mix_rgb(left, right, t);
            for y in (y0.floor() as i32).max(0)..(y1.ceil() as i32).min(h) {
                let cy = (y1.min(y as f32 + 1.0) - y0.max(y as f32)).clamp(0.0, 1.0);
                Self::put(px, w, h, x, y, c, cx * cy, true);
            }
        }
    }

    pub(super) fn shape(&mut self, (x0, y0, x1, y1): (f32, f32, f32, f32), rgb: Rgb, a: f32, solid: bool, d: impl Fn(f32, f32) -> f32) {
        let (w, h) = (self.w, self.h);
        let px = self.px();
        for y in (y0.floor() as i32 - 1).max(0)..(y1.ceil() as i32 + 1).min(h) {
            for x in (x0.floor() as i32 - 1).max(0)..(x1.ceil() as i32 + 1).min(w) {
                let cover = (0.5 - d(x as f32 + 0.5, y as f32 + 0.5)).clamp(0.0, 1.0);
                if cover > 0.0 {
                    Self::put(px, w, h, x, y, rgb, a * cover, solid);
                }
            }
        }
    }

    pub(super) fn capsule(&mut self, x: f32, y: f32, w: f32, h: f32, rgb: Rgb) {
        let r = h / 2.0;
        let (ax, bx, cy) = (x + r, x + w - r, y + r);
        self.shape((x, y, x + w, y + h), rgb, 1.0, true, |px, py| {
            let qx = px.clamp(ax, bx);
            ((px - qx).powi(2) + (py - cy).powi(2)).sqrt() - r
        });
    }

    pub(super) fn disc(&mut self, cx: f32, cy: f32, r: f32, rgb: Rgb) {
        self.shape((cx - r, cy - r, cx + r, cy + r), rgb, 1.0, true, |px, py| ((px - cx).powi(2) + (py - cy).powi(2)).sqrt() - r);
    }

    pub(super) fn ring(&mut self, cx: f32, cy: f32, r: f32, t: f32, rgb: Rgb) {
        self.shape((cx - r - t, cy - r - t, cx + r + t, cy + r + t), rgb, 1.0, true, |px, py| {
            (((px - cx).powi(2) + (py - cy).powi(2)).sqrt() - r).abs() - t / 2.0
        });
    }

    pub(super) fn line(&mut self, (ax, ay): (f32, f32), (bx, by): (f32, f32), t: f32, rgb: Rgb) {
        let (dx, dy) = (bx - ax, by - ay);
        let len2 = (dx * dx + dy * dy).max(1e-6);
        let r = t / 2.0;
        let b = (ax.min(bx) - r, ay.min(by) - r, ax.max(bx) + r, ay.max(by) + r);
        self.shape(b, rgb, 1.0, true, |px, py| {
            let s = (((px - ax) * dx + (py - ay) * dy) / len2).clamp(0.0, 1.0);
            ((px - ax - s * dx).powi(2) + (py - ay - s * dy).powi(2)).sqrt() - r
        });
    }

    pub(super) fn chevron(&mut self, x: f32, y: f32, h: f32, right: bool, rgb: Rgb) {
        let w = h * 0.45 * if right { 1.0 } else { -1.0 };
        let t = (h * 0.13).max(1.4);
        self.line((x - w / 2.0, y - h / 2.0), (x + w / 2.0, y), t, rgb);
        self.line((x + w / 2.0, y), (x - w / 2.0, y + h / 2.0), t, rgb);
    }

    pub(super) fn finish(mut self) -> Vec<[u8; 4]> {
        to_rgba(self.px())
    }
}

pub(super) fn to_rgba(px: &[u8]) -> Vec<[u8; 4]> {
    pub(super) fn rgba(bgra: u32) -> [u8; 4] {
        let rgba = (bgra & 0xFF00_FF00) | (bgra >> 16 & 0xFF) | (bgra & 0xFF) << 16;
        (rgba | (u32::from(rgba >> 24 == 0) * 0xFF00_0000)).to_le_bytes()
    }
    let n = px.len() / 4;
    #[cfg(target_arch = "x86_64")]
    {
        if n >= 8 && std::arch::is_x86_feature_detected!("avx2") {
            let mut out: Vec<[u8; 4]> = Vec::with_capacity(n);
            unsafe {
                let dst = out.as_mut_ptr().cast::<u8>();
                let mut at = avx2_bgra_to_rgba(px, dst, n);
                while at < n {
                    let p = &px[at * 4..at * 4 + 4];
                    let bytes = rgba(u32::from_le_bytes([p[0], p[1], p[2], p[3]]));
                    std::ptr::copy_nonoverlapping(bytes.as_ptr(), dst.add(at * 4), 4);
                    at += 1;
                }
                out.set_len(n);
            }
            return out;
        }
    }
    let whole = &px[..n * 4];
    let (head, words, tail) = unsafe { whole.align_to::<u32>() };
    if head.is_empty() && tail.is_empty() {
        words.iter().map(|&w| rgba(u32::from_le(w))).collect()
    } else {
        whole
            .chunks_exact(4)
            .map(|p| rgba(u32::from_le_bytes([p[0], p[1], p[2], p[3]])))
            .collect()
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
pub(super) unsafe fn avx2_bgra_to_rgba(src: &[u8], dst: *mut u8, pixels: usize) -> usize {
    use std::arch::x86_64::*;
    unsafe {
        let shuffle = _mm256_setr_epi8(
            2, 1, 0, 3, 6, 5, 4, 7, 10, 9, 8, 11, 14, 13, 12, 15, 2, 1, 0, 3, 6, 5, 4, 7, 10, 9, 8,
            11, 14, 13, 12, 15,
        );
        let alpha = _mm256_set1_epi32(0xFF00_0000u32 as i32);
        let zero = _mm256_setzero_si256();
        let mut i = 0usize;
        while i + 8 <= pixels {
            let v = _mm256_loadu_si256(src.as_ptr().add(i * 4).cast::<__m256i>());
            let bgra = _mm256_shuffle_epi8(v, shuffle);
            let is_zero = _mm256_cmpeq_epi8(bgra, zero);
            let rgba = _mm256_or_si256(bgra, _mm256_and_si256(is_zero, alpha));
            _mm256_storeu_si256(dst.add(i * 4).cast::<__m256i>(), rgba);
            i += 8;
        }
        i
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            for &f in self.fonts.values() {
                DeleteObject(f);
            }
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

pub(super) fn mix(a: u8, b: u8, t: f32) -> u8 {
    (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round().clamp(0.0, 255.0) as u8
}

pub(super) fn mix_rgb(a: Rgb, b: Rgb, t: f32) -> Rgb {
    (mix(a.0, b.0, t), mix(a.1, b.1, t), mix(a.2, b.2, t))
}

#[derive(Clone, Copy)]
pub(super) struct Geo {
    pub(super) k: f32,
    pub(super) ox: f32,
    pub(super) oy: f32,
    pub(super) text: f32,
}

impl Geo {
    pub(super) fn x(&self, v: f32) -> f32 {
        self.ox + v * self.k
    }
    pub(super) fn y(&self, v: f32) -> f32 {
        self.oy + v * self.k
    }
    pub(super) fn s(&self, v: f32) -> f32 {
        v * self.k
    }
    pub(super) fn px(&self, v: f32) -> u32 {
        (v * self.k * self.text).round().max(8.0) as u32
    }
}

pub(super) fn rounded(x0: f32, y0: f32, x1: f32, y1: f32, r: f32) -> impl Fn(f32, f32) -> f32 + Copy {
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let (hx, hy) = ((x1 - x0) / 2.0 - r, (y1 - y0) / 2.0 - r);
    move |px, py| {
        let (qx, qy) = ((px - cx).abs() - hx, (py - cy).abs() - hy);
        let x = qx.max(0.0);
        let y = qy.max(0.0);
        let q = if x == 0.0 || y == 0.0 { x + y } else { x.hypot(y) };
        q + qx.max(qy).min(0.0) - r
    }
}

pub(super) fn panel(c: &mut Canvas, (x0, y0, x1, y1): (f32, f32, f32, f32), r: f32, rgb: Rgb, a: f32) {
    c.shape((x0, y0, x1, y1), rgb, a, true, rounded(x0, y0, x1, y1, r));
}

pub(super) fn edge(c: &mut Canvas, (x0, y0, x1, y1): (f32, f32, f32, f32), r: f32, t: f32, rgb: Rgb, a: f32) {
    let d = rounded(x0, y0, x1, y1, r);
    c.shape((x0, y0, x1, y1), rgb, a, true, move |px, py| d(px, py).abs() - t / 2.0);
}

pub(super) fn aurora_bar(c: &mut Canvas, x0: f32, y0: f32, x1: f32, y1: f32) {
    let xm = (x0 + x1) / 2.0;
    c.gradient(x0, y0, xm, y1, TEAL, BLUE);
    c.gradient(xm, y0, x1, y1, BLUE, VIOLET);
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_control(
    c: &mut Canvas,
    geo: Geo,
    control: Control,
    value: &str,
    values: &[String],
    mid: f32,
    right: f32,
    picked: bool,
    dim: bool,
    font: Font,
    label_end: f32,
    yes_no: (&str, &str),
) {
    match control {
        Control::Switch(on) => {
            let (wd, ht) = (geo.s(52.0), geo.s(26.0));
            let x = right - wd;
            c.capsule(x, mid - ht / 2.0, wd, ht, if on { TEAL } else { OFF });
            let r = ht / 2.0 - geo.s(4.0);
            let (cx, knob) = if on { (x + wd - ht / 2.0, NIGHT_LOW) } else { (x + ht / 2.0, SOFT) };
            c.disc(cx, mid, r, knob);
            let ink = if picked { PANEL } else if dim { DIM } else if on { TEAL } else { SOFT };
            c.text_right(x - geo.s(14.0), mid, if on { yes_no.0 } else { yes_no.1 }, font, ink);
        }
        Control::Choice => {
            let ink = if picked { PANEL } else if dim { DIM } else { SOFT };
            let many = values.len() > 1;
            let at = values.iter().position(|v| v == value);
            let pips = many && values.len() <= 12 && at.is_some();
            let vmid = if pips { mid - geo.s(5.0) } else { mid };
            let arrows = many;
            let end = if arrows { right - geo.s(24.0) } else { right };
            let room = (end - label_end - geo.s(60.0)).max(geo.s(160.0));
            let shown = c.fitted(value, font, room);
            let vw = c.width(&shown, font);
            c.text_right(end, vmid, &shown, font, ink);
            if arrows {
                let ch = geo.s(14.0);
                c.chevron(right - geo.s(6.0), vmid, ch, true, ink);
                c.chevron(end - vw - geo.s(18.0), vmid, ch, false, ink);
            }
            if let (true, Some(i)) = (pips, at) {
                let step = geo.s(10.0);
                let span = step * (values.len() - 1) as f32;
                let x0 = end - vw / 2.0 - span / 2.0;
                for n in 0..values.len() {
                    let on = n == i;
                    c.disc(x0 + step * n as f32, mid + geo.s(15.0), geo.s(if on { 2.8 } else { 2.2 }), if on { TEAL } else { OFF });
                }
            }
        }
        Control::Key(waiting) => {
            let key_font = (TITLE_FACE, geo.px(17.0), 600);
            let h = geo.s(30.0) * geo.text;
            let r = geo.s(7.0);
            let line = geo.s(1.5).max(1.0);
            let keys = if waiting { vec![value.to_owned()] } else { key_names(value) };
            if keys.is_empty() {
                c.text_right(right, mid, value, font, if dim { DIM } else { SOFT });
                return;
            }
            let mut x = right;
            for k in keys.iter().rev() {
                let kw = c.width(k, key_font);
                let cw = (kw + geo.s(22.0)).max(h);
                if x - cw < label_end + geo.s(24.0) {
                    break;
                }
                let b = (x - cw, mid - h / 2.0, x, mid + h / 2.0);
                panel(c, b, r, CAP, 1.0);
                let rim = if waiting { AMBER } else if picked { TEAL } else { CAP_EDGE };
                edge(c, b, r, line, rim, 1.0);
                let ink = if waiting { AMBER } else if dim { DIM } else { TEXT };
                c.text(x - cw / 2.0 - kw / 2.0, mid, k, key_font, ink);
                x -= cw + geo.s(8.0);
            }
        }
    }
}

pub(super) fn keycap(c: &mut Canvas, geo: Geo, right: f32, mid: f32, word: &str, key: char, pad: bool) -> f32 {
    let key_font = (TITLE_FACE, geo.px(16.0), 600);
    let word_font = (BODY_FACE, geo.px(20.0), 400);
    let h = geo.s(28.0) * geo.text;
    let cap_w = if pad && key != 'T' {
        let r = h / 2.0;
        c.disc(right - r, mid, r, CAP_EDGE);
        let color = match key {
            'A' => (122, 212, 138),
            'B' => (242, 115, 122),
            'X' => (111, 168, 255),
            _ => AMBER,
        };
        c.disc(right - r, mid, r - geo.s(1.5), color);
        let k = key.to_string();
        let kw = c.width(&k, key_font);
        c.text(right - r - kw / 2.0, mid, &k, key_font, PANEL);
        h
    } else {
        let k = match key {
            'T' if pad => "LB / RB",
            'T' => "Q / E",
            'A' => "ENTER",
            'X' => "SPACE",
            'Y' => "F",
            _ => "ESC",
        };
        let kw = c.width(k, key_font);
        let cw = (kw + geo.s(20.0)).max(h);
        let b = (right - cw, mid - h / 2.0, right, mid + h / 2.0);
        panel(c, b, geo.s(7.0), CAP, 1.0);
        edge(c, b, geo.s(7.0), geo.s(1.5).max(1.0), CAP_EDGE, 1.0);
        c.text(right - cw / 2.0 - kw / 2.0, mid, k, key_font, TEXT);
        cw
    };
    let ww = c.width(word, word_font);
    let x = right - cap_w - geo.s(10.0) - ww;
    c.text(x, mid, word, word_font, SOFT);
    x
}

pub(super) fn paint_threads() -> usize {
    let available = std::thread::available_parallelism().map_or(1, |n| n.get());
    parse_paint_threads(std::env::var("LEILA_MENU_PAINT_THREADS").ok().as_deref(), available)
}

pub(super) fn parse_paint_threads(value: Option<&str>, available: usize) -> usize {
    let Some(value) = value else {
        return 1;
    };
    let value = value.trim();
    if value.eq_ignore_ascii_case("auto") {
        available.clamp(1, 8)
    } else {
        value.parse::<usize>().map_or(1, |n| n.clamp(1, 32))
    }
}

pub(super) fn fill_pattern(dst: &mut [u8], p: [u8; 4]) {
    let block = [p[0], p[1], p[2], p[3], p[0], p[1], p[2], p[3], p[0], p[1], p[2], p[3], p[0], p[1], p[2], p[3]];
    let full = (dst.len() / 16) * 16;
    for c in dst[..full].chunks_exact_mut(16) {
        c.copy_from_slice(&block);
    }
    let rest = &mut dst[full..];
    for c in rest.chunks_exact_mut(4) {
        c.copy_from_slice(&p);
    }
    let tail = rest.len() % 4;
    if tail != 0 {
        let start = rest.len() - tail;
        for i in 0..tail {
            rest[start + i] = p[i];
        }
    }
}

pub(super) struct Bg<'a> {
    pub(super) w: usize,
    pub(super) top: f32,
    pub(super) height: f32,
    pub(super) r: f32,
    pub(super) cy: f32,
    pub(super) hy: f32,
    pub(super) glow_a: (f32, f32),
    pub(super) glow_b: (f32, f32),
    pub(super) reach: f32,
    reach_hi2: f32,
    pub(super) veil_a: f32,
    pub(super) card_a: f32,
    pub(super) veil_px: [u8; 4],
    pub(super) first_x: usize,
    pub(super) last_x: usize,
    pub(super) first_y: usize,
    pub(super) last_y: usize,
    pub(super) qx: &'a [f32],
    pub(super) dxa: &'a [f32],
    pub(super) dxb: &'a [f32],
}

#[allow(clippy::too_many_arguments)]
pub(super) fn background(
    c: &mut Canvas,
    w: u32,
    h: u32,
    geo: Geo,
    (x0, y0, x1, y1): (f32, f32, f32, f32),
    see: f32,
) {
    let px = c.px();
    let stride = w as usize * 4;
    let mut fade = Vec::with_capacity(stride);
    for x in 0..w {
        let t = ((x as f32 - geo.x(500.0)) / geo.s(1250.0)).clamp(0.0, 1.0);
        let alpha = (0.97 - 0.74 * t * t * (3.0 - 2.0 * t)) * (1.0 - see * 0.7);
        fade.extend_from_slice(&[VEIL.2, VEIL.1, VEIL.0, (alpha * 255.0).max(1.0) as u8]);
    }
    for row in px.chunks_exact_mut(stride) {
        row.copy_from_slice(&fade);
    }
    let left = x0.round() as usize;
    let top = y0.round() as usize;
    let width = (x1.round() as usize - left).min(w as usize - left);
    let height = (y1.round() as usize - top).min(h as usize - top);
    type CardCache = ((usize, usize, u32, u32), Vec<u8>);
    static CACHE: std::sync::Mutex<Option<CardCache>> = std::sync::Mutex::new(None);
    let key = (width, height, geo.k.to_bits(), see.to_bits());
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if cache.as_ref().is_none_or(|(old, _)| *old != key) {
        let mut bytes = vec![0; width * height * 4];
        let bounds = (0.0, 0.0, width as f32, height as f32);
        paint_background(&mut bytes, width, height, geo, bounds, see, paint_threads());
        *cache = Some((key, bytes));
    }
    if let Some((_, bytes)) = cache.as_ref() {
        for (i, row) in bytes.chunks_exact(width * 4).enumerate() {
            let start = (top + i) * stride + left * 4;
            let dst = &mut px[start..start + row.len()];
            dst.copy_from_slice(row);
            for x in (0..width).take(geo.s(27.0).ceil() as usize) {
                for j in [x, width - 1 - x] {
                    let at = j * 4;
                    if dst[at..at + 3] == [VEIL.2, VEIL.1, VEIL.0] {
                        dst[at + 3] = fade[(left + j) * 4 + 3];
                    }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_background(
    px: &mut [u8],
    w: usize,
    h: usize,
    geo: Geo,
    (x0, y0, x1, y1): (f32, f32, f32, f32),
    see: f32,
    threads: usize,
) {
    if w == 0 || h == 0 {
        return;
    }
    let threads = threads.clamp(1, h);
    let veil_a = 0.45 * (1.0 - see);
    let card_a = (1.0 - see).max(0.2);
    let glow_a = (geo.x(360.0), geo.y(120.0));
    let glow_b = (geo.x(1640.0), geo.y(980.0));
    let reach = geo.s(760.0);
    let (top, height) = (y0, y1 - y0);
    let r = geo.s(26.0);
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let (hx, hy) = ((x1 - x0) / 2.0 - r, (y1 - y0) / 2.0 - r);
    let qx: Vec<f32> = (0..w).map(|x| ((x as f32 + 0.5) - cx).abs() - hx).collect();
    let dxa: Vec<f32> = (0..w).map(|x| x as f32 + 0.5 - glow_a.0).collect();
    let dxb: Vec<f32> = (0..w).map(|x| x as f32 + 0.5 - glow_b.0).collect();
    let in_x = |x: usize| {
        let fx = x as f32 + 0.5;
        fx > x0 - 1.0 && fx < x1 + 1.0
    };
    let first_x = (0..w).find(|&x| in_x(x)).unwrap_or(w);
    let last_x = (first_x..w).rev().find(|&x| in_x(x)).map_or(first_x, |x| x + 1);
    let in_y = |y: usize| {
        let fy = y as f32 + 0.5;
        fy > y0 - 1.0 && fy < y1 + 1.0
    };
    let first_y = (0..h).find(|&y| in_y(y)).unwrap_or(h);
    let last_y = (first_y..h).rev().find(|&y| in_y(y)).map_or(first_y, |y| y + 1);
    let reach_hi = reach * 1.001;
    let ctx = Bg {
        w,
        top,
        height,
        r,
        cy,
        hy,
        glow_a,
        glow_b,
        reach,
        reach_hi2: reach_hi * reach_hi,
        veil_a,
        card_a,
        veil_px: [
            VEIL.2,
            VEIL.1,
            VEIL.0,
            (veil_a * 255.0).round().clamp(1.0, 255.0) as u8,
        ],
        first_x,
        last_x,
        first_y,
        last_y,
        qx: &qx,
        dxa: &dxa,
        dxb: &dxb,
    };
    let row_bytes = w * 4;
    if threads <= 1 {
        background_rows(px, 0, h, &ctx);
    } else {
        let chunk = h.div_ceil(threads).max(1);
        std::thread::scope(|scope| {
            for (index, chunk_px) in px.chunks_mut(chunk * row_bytes).enumerate() {
                let row0 = index * chunk;
                let rows = chunk_px.len() / row_bytes;
                let ctx = &ctx;
                scope.spawn(move || background_rows(chunk_px, row0, rows, ctx));
            }
        });
    }
}

pub(super) fn background_rows(px: &mut [u8], row0: usize, rows: usize, b: &Bg<'_>) {
    let row_bytes = b.w * 4;
    for ly in 0..rows {
        let y = row0 + ly;
        let row = &mut px[ly * row_bytes..(ly + 1) * row_bytes];
        if y < b.first_y || y >= b.last_y {
            fill_pattern(row, b.veil_px);
            continue;
        }
        let fy = y as f32 + 0.5;
        let qy = (fy - b.cy).abs() - b.hy;
        let ypos = qy.max(0.0);
        let dy_a = fy - b.glow_a.1;
        let dy_b = fy - b.glow_b.1;
        let dy_a2 = dy_a * dy_a;
        let dy_b2 = dy_b * dy_b;
        let base = mix_rgb(NIGHT_TOP, NIGHT_LOW, ((fy - b.top) / b.height).clamp(0.0, 1.0));
        let (left_end, right_start) = (b.first_x * 4, b.last_x * 4);
        fill_pattern(&mut row[..left_end], b.veil_px);
        fill_pattern(&mut row[right_start..], b.veil_px);
        for x in b.first_x..b.last_x {
            let qx = b.qx[x];
            let xpos = qx.max(0.0);
            let q = if xpos == 0.0 || ypos == 0.0 { xpos + ypos } else { xpos.hypot(ypos) };
            let d = q + qx.max(qy).min(0.0) - b.r;
            let cover = (0.5 - d).clamp(0.0, 1.0);
            let dst = &mut row[x * 4..x * 4 + 4];
            if cover > 0.0 {
                let dx_a = b.dxa[x];
                let ga = if dx_a * dx_a + dy_a2 > b.reach_hi2 {
                    0.0
                } else {
                    (1.0 - dx_a.hypot(dy_a) / b.reach).max(0.0).powi(2) * 0.18
                };
                let dx_b = b.dxb[x];
                let gb = if dx_b * dx_b + dy_b2 > b.reach_hi2 {
                    0.0
                } else {
                    (1.0 - dx_b.hypot(dy_b) / b.reach).max(0.0).powi(2) * 0.16
                };
                let inner = if ga == 0.0 { base } else { mix_rgb(base, TEAL, ga) };
                let col = if gb == 0.0 { inner } else { mix_rgb(inner, VIOLET, gb) };
                let col = mix_rgb(VEIL, col, cover);
                let a = b.veil_a + (b.card_a - b.veil_a) * cover;
                dst.copy_from_slice(&[
                    col.2,
                    col.1,
                    col.0,
                    (a * 255.0).round().clamp(1.0, 255.0) as u8,
                ]);
            } else {
                dst.copy_from_slice(&b.veil_px);
            }
        }
    }
}

pub(super) fn paint(v: &View, w: u32, h: u32) -> Option<(u32, u32, Vec<[u8; 4]>)> {
    if w < 64 || h < 36 {
        return None;
    }
    let mut c = Canvas::new(w, h, v.chinese)?;
    let k = (w as f32 / 1920.0).min(h as f32 / 1080.0);
    let geo = Geo { k, ox: 0.0, oy: (h as f32 - 1080.0 * k) / 2.0, text: v.text };
    let see = f32::from(v.see) / 100.0;
    let card_box = (0.0, 0.0, w as f32, h as f32);
    let card = rounded(0.0, 0.0, w as f32, h as f32, 0.0);
    let help_box = (geo.x(1050.0), geo.y(205.0), geo.x(1640.0), geo.y(930.0));
    background(&mut c, w, h, geo, help_box, see);
    edge(&mut c, help_box, geo.s(26.0), geo.s(1.0), EDGE, 0.7);
    let side = geo.s(66.0).round() as usize;
    let pixels = c.px();
    for y in 0..side {
        for x in 0..side {
            let color = (255, 255, 255);
            Canvas::put(pixels, w as i32, h as i32, geo.x(64.0) as i32 + x as i32,
                geo.y(44.0) as i32 + y as i32, color, leila_mark(x, y, side), true);
        }
    }
    c.text(geo.x(148.0), geo.y(79.0), "L E I L A", (TITLE_FACE, geo.s(24.0) as u32, 600), TEXT);
    let label_font = (BODY_FACE, geo.px(22.0), 400);
    let label_strong = (TITLE_FACE, geo.px(22.0), 600);
    let head_font = (TITLE_FACE, geo.px(16.0), 700);
    let help_font = (BODY_FACE, geo.px(21.0), 400);
    let help_strong = (TITLE_FACE, geo.px(21.0), 600);

    let (top, bottom): (f32, f32) = (270.0, 940.0);
    let (lx0, lx1): (f32, f32) = (78.0, 958.0);
    let (row_h, head_h, head_gap) = (60.0, 44.0, 14.0);
    let tab_font = (TITLE_FACE, geo.px(17.0), 600);
    let slots = v.tabs.len().clamp(1, 11);
    let start = v.tab.saturating_sub(slots / 2).min(v.tabs.len().saturating_sub(slots));
    let step = 1090.0 / slots as f32;
    for (x, key) in [(284.0, "LB"), (1444.0, "RB")] {
        let bounds = (geo.x(x), geo.y(62.0), geo.x(x + 44.0), geo.y(92.0));
        edge(&mut c, bounds, geo.s(15.0), geo.s(1.2), SOFT, 0.9);
        c.text(geo.x(x + 12.0), geo.y(77.0), key, (TITLE_FACE, geo.s(15.0) as u32, 600), TEXT);
    }
    for (i, name) in v.tabs.iter().enumerate().skip(start).take(slots) {
        let name = c.fitted(name, tab_font, geo.s(step - 8.0));
        let width = c.width(&name, tab_font);
        let x = geo.x(340.0 + ((i - start) as f32 + 0.5) * step) - width / 2.0;
        c.text(x, geo.y(78.0), &name, tab_font, if i == v.tab { TEXT } else { SOFT });
        if i == v.tab {
            aurora_bar(&mut c, x, geo.y(99.0), x + width, geo.y(102.0));
        }
    }
    let title_font = (TITLE_FACE, geo.px(60.0), 600);
    let title = c.fitted(&v.title, title_font, geo.s(862.0));
    c.text(geo.x(90.0), geo.y(178.0), &title, title_font, TEXT);
    let summary = if i18n::language().starts_with("en") {
        match v.changed.len() {
            1 => "1 setting changed from the default".to_owned(),
            n => format!("{n} settings changed from the default"),
        }
    } else {
        format!("{}  ·  {}", v.words.options, v.lines.iter().filter(|l| matches!(l, Line::Row { .. })).count())
    };
    c.text(geo.x(90.0), geo.y(242.0), &summary, help_font, SOFT);
    let mut ys: Vec<(f32, f32)> = Vec::with_capacity(v.lines.len());
    let mut y = top;
    for (i, l) in v.lines.iter().enumerate() {
        let tall = if matches!(l, Line::Heading(_)) {
            if i > 0 {
                y += head_gap;
            }
            head_h
        } else {
            row_h
        };
        ys.push((y, y + tall));
        y += tall;
    }
    let content_end = y;
    let mut scroll: f32 = 0.0;
    if let Some(&(_, end)) = ys.get(v.picked) {
        let at = v.picked;
        let first = if at > 0 && matches!(v.lines[at - 1], Line::Heading(_)) { at - 1 } else { at };
        if end > bottom {
            scroll = end - bottom;
        }
        if ys[first].0 - scroll < top {
            scroll = ys[first].0 - top;
        }
    }
    scroll = scroll.clamp(0.0, (content_end - bottom).max(0.0));
    let yes_no = (t("menu.choice.on"), t("menu.choice.off"));
    for (i, (l, &(y0, y1))) in v.lines.iter().zip(&ys).enumerate() {
        let (y0, y1) = (y0 - scroll, y1 - scroll);
        if y0 < top - 0.5 || y1 > bottom + 0.5 {
            continue;
        }
        if matches!(l, Line::Heading(_)) && ys.get(i + 1).is_some_and(|&(_, next)| next - scroll > bottom + 0.5) {
            continue;
        }
        let mid = geo.y((y0 + y1) / 2.0);
        match l {
            Line::Heading(title) => {
                let hy = geo.y(y1 - 14.0);
                c.text(geo.x(lx0 + 8.0), hy, title, head_font, TEAL);
                let hw = c.width(title, head_font);
                let lx = geo.x(lx0 + 8.0) + hw + geo.s(14.0);
                if lx < geo.x(lx1) {
                    c.rect(lx, hy, geo.x(lx1), hy + geo.s(1.0).max(1.0), RULE, 1.0, true);
                }
            }
            Line::Row { label, value, values, control, dim, pending } => {
                let picked = i == v.picked;
                if picked {
                    let radius = geo.s(12.0);
                    let (left, right) = (geo.x(lx0), geo.x(lx1));
                    for y in geo.y(y0).round() as i32..geo.y(y1).round() as i32 {
                        let dy = ((y as f32 + 0.5 - mid).abs() - geo.s(30.0) + radius).max(0.0);
                        let inset = radius - (radius * radius - dy * dy).max(0.0).sqrt();
                        let split = (left + (right - left) * 0.6).round();
                        c.gradient(left + inset, y as f32, split, y as f32 + 1.0, TEAL, BLUE);
                        c.gradient(split, y as f32, right - inset, y as f32 + 1.0, BLUE, VIOLET);
                    }
                }
                let f = if picked { label_strong } else { label_font };
                let ink = if picked { PANEL } else if *dim { DIM } else { TEXT };
                let label = c.fitted(label, f, geo.s(432.0));
                c.text(geo.x(lx0 + 20.0), mid, &label, f, ink);
                let mut label_end = geo.x(lx0 + 20.0) + c.width(&label, f);
                if v.changed.contains(&i) {
                    c.disc(label_end + geo.s(16.0), mid, geo.s(4.0), if picked { PANEL } else { TEAL });
                    label_end += geo.s(26.0);
                }
                if *pending {
                    let x = label_end + geo.s(12.0);
                    c.capsule(x, mid - geo.s(11.0), geo.s(88.0), geo.s(22.0), AMBER);
                    c.text(x + geo.s(10.0), mid, "RESTART", (TITLE_FACE, geo.s(14.0) as u32, 600), PANEL);
                    label_end += geo.s(110.0);
                }
                draw_control(&mut c, geo, *control, value, values, mid, geo.x(lx1 - 18.0), picked, *dim, label_font, label_end, yes_no);
            }
        }
    }
    let total = content_end - top;
    if total > bottom - top + 0.5 {
        let (bx0, bx1) = (geo.x(967.0), geo.x(970.0));
        c.rect(bx0, geo.y(top), bx1, geo.y(bottom), RULE, 1.0, true);
        let shown = (bottom - top) / total;
        let t0 = top + (bottom - top) * (scroll / total);
        let t1 = (t0 + (bottom - top) * shown).min(bottom);
        c.rect(bx0, geo.y(t0), bx1, geo.y(t1), BLUE, 0.9, true);
    }

    let (hx0, hx1): (f32, f32) = (1082.0, 1608.0);
    let room = geo.s(hx1 - hx0);
    let mut hy = 248.0;
    if let Some(Line::Heading(text)) = v.lines.iter().take(v.picked).rev().find(|l| matches!(l, Line::Heading(_))) {
        let section = c.fitted(text, head_font, room);
        c.text(geo.x(hx0), geo.y(hy), &section, head_font, TEAL);
    }
    hy += 54.0;
    let heading = (TITLE_FACE, geo.px(34.0), 600);
    for line in c.wrap(&v.help_title, heading, room).into_iter().take(3) {
        c.text(geo.x(hx0), geo.y(hy), &line, heading, TEXT);
        hy += 48.0;
    }
    hy += 12.0;
    let step = 30.0 * v.text;
    let option_end = if v.notes.is_empty() { 905.0 } else { 805.0 };
    for l in c.wrap(&v.help_text, help_font, room) {
        if hy > option_end - 110.0 {
            break;
        }
        c.text(geo.x(hx0), geo.y(hy), &l, help_font, SOFT);
        hy += step;
    }
    if v.options.len() > 1 {
        hy += 16.0;
        c.text(geo.x(hx0), geo.y(hy), &upper(&v.words.options, v.chinese), head_font, DIM);
        hy += 36.0;
        let visible = ((option_end - hy) / 36.0).max(0.0) as usize + 1;
        let active = v.choosing.or_else(|| v.options.iter().position(|o| o.1)).unwrap_or(0);
        let start = active.saturating_sub(visible / 2).min(v.options.len().saturating_sub(visible));
        for (n, (o, current)) in v.options.iter().enumerate().skip(start) {
            if hy > option_end {
                break;
            }
            if v.choosing == Some(n) {
                panel(&mut c, (geo.x(hx0 - 10.0), geo.y(hy - 17.0), geo.x(hx1 + 10.0), geo.y(hy + 17.0)), geo.s(8.0), PICKED, 1.0);
            }
            let (cx, cy) = (geo.x(hx0 + 9.0), geo.y(hy));
            let out = v.barred.contains(&n);
            c.ring(cx, cy, geo.s(7.0), geo.s(1.8), if *current { TEAL } else { DIM });
            if *current {
                c.disc(cx, cy, geo.s(3.6), TEAL);
            }
            let o = c.fitted(o, help_font, room - geo.s(30.0));
            c.text(geo.x(hx0 + 28.0), cy, &o, if *current { help_strong } else { help_font }, if *current { TEXT } else if out { DIM } else { SOFT });
            hy += 36.0;
        }
    }
    if !v.notes.is_empty() {
        hy += 14.0;
        for note in &v.notes {
            let (warn, plain) = note.split_once('\t').unwrap_or((note.as_str(), ""));
            for (part, ink) in [(warn, AMBER), (plain, SOFT)] {
                for l in c.wrap(part, help_font, room) {
                    if hy > 904.0 {
                        break;
                    }
                    c.text(geo.x(hx0), geo.y(hy), &l, help_font, ink);
                    hy += step;
                }
            }
        }
    }

    let foot_mid = geo.y(1020.0);
    let mut right = w as f32 - geo.s(90.0);
    for (word, key) in v.words.buttons.iter().rev() {
        let label = c.fitted(word, (BODY_FACE, geo.px(20.0), 400), geo.s(185.0));
        right = keycap(&mut c, geo, right, foot_mid, &label, *key, v.pad) - geo.s(26.0);
    }
    if let Some(note) = &v.foot_note {
        let f = (BODY_FACE, geo.px(20.0), 400);
        let room = (right - geo.x(218.0)).max(0.0);
        let note = c.fitted(note, f, room);
        c.disc(geo.x(194.0), foot_mid, geo.s(3.5), AMBER);
        c.text(geo.x(206.0), foot_mid, &note, f, AMBER);
    }

    if v.ask_reset {
        c.shape(card_box, VEIL, 0.72, true, card);
        let d = (geo.x(590.0), geo.y(380.0), geo.x(1330.0), geo.y(700.0));
        panel(&mut c, d, geo.s(20.0), NIGHT_TOP, 1.0);
        edge(&mut c, d, geo.s(20.0), geo.s(1.5).max(1.0), EDGE, 1.0);
        aurora_bar(&mut c, geo.x(630.0), geo.y(384.0), geo.x(1290.0), geo.y(384.0) + geo.s(3.0));
        let big = (TITLE_FACE, geo.px(32.0), 600);
        let mut yy = 440.0;
        for l in c.wrap(&v.words.reset_title, big, geo.s(660.0)) {
            c.text(geo.x(630.0), geo.y(yy), &l, big, TEXT);
            yy += 42.0;
        }
        yy += 8.0;
        for l in c.wrap(&v.words.reset_text, help_font, geo.s(660.0)) {
            if yy > 620.0 {
                break;
            }
            c.text(geo.x(630.0), geo.y(yy), &l, help_font, SOFT);
            yy += 30.0;
        }
        let bm = geo.y(658.0);
        let r = keycap(&mut c, geo, geo.x(1290.0), bm, &v.words.no, 'B', v.pad) - geo.s(26.0);
        keycap(&mut c, geo, r, bm, &v.words.yes, 'A', v.pad);
    }
    Some((w, h, c.finish()))
}
