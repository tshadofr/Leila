// From VIPT 0.3.4 (noasden) and larp, GPL-3.0-or-later (`rr/motion.rs`).
//! What Ray Reconstruction is told of the path tracer's mirrors ([`pt`]) besides the guides of [`super::guides`]: the engine's water in front of the
//! picture, which is copied where the engine has it for a moment only, and how the images in glossy things and in water move. Their own motion
//! vectors say how the surface moves, not what is seen in it. A reflector that moves by itself keeps the surface's.
//!
//! Without the path tracer the same goes for the engine's raw rays ([`raw`]), and for its glass, where `LARP_RR_SURFACE_GUIDES` asks for it
//! ([`front`]). (That part from VCRR by sh4rron, commits 2f48d16 and ab7cb00, after larp-more-better v0.8, GPL-3.0-or-later.)
use super::*;
use crate::render::{passes::Seen, raw};

pub(in crate::render) const WATER: [u64; 2] = [0x0494_59e0_c78e_0d50, 0x1127_6d0c_8bbe_180a];
const RESOLVE: u64 = 0x441c_0b39_40dd_fa2d;
/// Among what those of [`WATER`] are given: the way it faces with how rough it is, its depth, and how far what it mirrors is, which they write.
const OF_WATER: [(u8, u32); 3] = [(1, 9), (1, 3), (1, 15)];
const WATER_FORMATS: [DXGI_FORMAT; 3] = [DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_R32_FLOAT, DXGI_FORMAT_R16G16_FLOAT];
/// Whose the water's rays are; the panes in front of the picture, how far what they mirror is, and whose those rays are.
const FRONT_FORMATS: [DXGI_FORMAT; 4] = [DXGI_FORMAT_R32_UINT, DXGI_FORMAT_R32G32_UINT, DXGI_FORMAT_R16G16_FLOAT, DXGI_FORMAT_R32_UINT];

// What Ray Reconstruction is told of; the first two as [`pt::guides`] has them.
const OF_THE_WATER: u32 = 1;
const OF_MOTION: u32 = 2;
const OF_PANES: u32 = 4;

/// What `LARP_RR_SURFACE_GUIDES` asks for: `1` is all of it, else `water`, `glass` and `motion` with commas between.
fn parts(says: &str) -> u32 {
    let part = |word: &str| match word.trim().to_ascii_lowercase().as_str() {
        "1" | "on" | "true" => OF_THE_WATER | OF_MOTION | OF_PANES,
        "water" => OF_THE_WATER,
        "motion" => OF_MOTION,
        "glass" => OF_PANES,
        _ => 0,
    };
    says.split(',').fold(0, |all, word| all | part(word))
}

/// Whether Ray Reconstruction is told of this part, while the rays are raw. (Off by default: it changes the picture.)
fn raw_asks(part: u32) -> bool {
    static PARTS: OnceLock<u32> = OnceLock::new();
    raw::goes() && *PARTS.get_or_init(|| parts(&std::env::var("LARP_RR_SURFACE_GUIDES").unwrap_or_default())) & part != 0
}

/// The same for the path tracer's mirrors or the raw rays: never both ([`raw`]).
fn asked(part: u32) -> bool {
    pt::mirrored().is_some() && pt::guides() & part != 0 || raw_asks(part)
}

#[derive(Default)]
struct Water {
    /// Of [`WATER_FORMATS`], and behind them of [`FRONT_FORMATS`].
    copies: [Option<([u32; 2], ID3D12Resource)>; 7],
    /// Those that lists on their way may still use.
    left: Vec<(Instant, ID3D12Resource)>,
    /// The engine's, whose distances are whole only when they are read.
    hit: Weak<Tex>,
    /// The frames in which the surface and the distances were copied, and the panes.
    frames: [u64; 3],
}
// SAFETY: D3D12's objects are free-threaded.
unsafe impl Send for Water {}
static COPIES: Mutex<Option<Water>> = Mutex::new(None);

impl Water {
    fn copy(&mut self, device: &ID3D12Device, which: usize, size: [u32; 2]) -> Result<ID3D12Resource, String> {
        self.left.retain(|(since, _)| since.elapsed() < GONE);
        if let Some((_, there)) = self.copies[which].as_ref().filter(|c| c.0 == size) {
            return Ok(there.clone());
        }
        let made = texture(device, size, format(which))?;
        self.left.extend(self.copies[which].replace((size, made.clone())).map(|old| (Instant::now(), old.1)));
        Ok(made)
    }
}

fn format(which: usize) -> DXGI_FORMAT {
    if which < 3 { WATER_FORMATS[which] } else { FRONT_FORMATS[which - 3] }
}

/// All of `from`, or its depth, goes into `to`; both are at home before and after.
///
/// # Safety
/// An open list; both stay until it has run, are as large, and of formats that can be copied.
unsafe fn whole(list: &ID3D12GraphicsCommandList7, from: &ID3D12Resource, to: &ID3D12Resource) {
    let place = |t: &ID3D12Resource| D3D12_TEXTURE_COPY_LOCATION {
        // SAFETY: a borrowed pointer nobody counts.
        pResource: unsafe { std::mem::transmute_copy(t) },
        Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
        ..Default::default()
    };
    turn(list, to, Is::Home, Is::Home);
    // SAFETY: the caller's.
    unsafe { list.CopyTextureRegion(&place(to), 0, 0, 0, &place(from), None) };
    turn(list, to, Is::Home, Is::Home);
}

impl Recorder {
    /// Copies of the water, behind the engine's dispatch that prepares it or reads it whole.
    ///
    /// # Safety
    /// As [`Recorder::dispatch`], right behind it.
    pub(in crate::render) unsafe fn keep_water(&mut self, pipe: Pipe, hash: u64) {
        if !(WATER.contains(&hash) || hash == RESOLVE) || !asked(OF_THE_WATER) {
            return;
        }
        let r = self.shared();
        let mut all = held(&COPIES);
        let all = all.get_or_insert_default();
        let from: Vec<_> = if hash == RESOLVE {
            std::mem::take(&mut all.hit).upgrade().map(|t| (2, t)).into_iter().collect()
        } else {
            let mut seen = |i: usize| match unsafe { self.says(pipe, OF_WATER[i].0, OF_WATER[i].1) } {
                // SAFETY: (above) the caller's.
                Some(Says::Shader { resource, .. } | Says::Unordered { resource, .. }) => r.textures.get(resource.object),
                _ => None,
            };
            let three = [0, 1, 2].map(&mut seen);
            let [Some(surface), Some(depth), Some(hit)] = three else {
                return r.why("PT: the engine's water is not where it was looked for");
            };
            all.hit = Arc::downgrade(&hit);
            vec![(0, surface), (1, depth)]
        };
        // (A copy takes a whole texture of the same kind of numbers; of depth with a stencil the depth.)
        let fits = |i: usize, t: &Tex| match plain(DXGI_FORMAT(t.format as i32)) {
            DXGI_FORMAT_R32_FLOAT_X8X24_TYPELESS => i == 1,
            format => format == WATER_FORMATS[i],
        };
        if from.is_empty() || from.iter().any(|(i, t)| !fits(*i, t)) {
            return r.why_of("PT: the engine's water is of another format", || format!("{:?}", from.iter().map(|(i, t)| (*i, t.format)).collect::<Vec<_>>()));
        }
        let copies: Result<Vec<_>, _> = from.iter().map(|(i, t)| all.copy(&r.device, *i, size(t))).collect();
        let copies = match copies {
            Ok(copies) => copies,
            Err(why) => return r.why(&why),
        };
        let reads: Vec<_> = from.iter().map(|(_, t)| t.clone()).collect();
        // SAFETY: the caller's; textures the lists keep, ours for longer than they run.
        let done = unsafe { self.aside_at(&reads, &[], |list| reads.iter().zip(&copies).for_each(|(from, to)| whole(list, &from.resource, to))) };
        if done {
            all.frames[usize::from(hash == RESOLVE)] = r.space.frames();
        }
    }

    /// Copies of whose rays the water's are, or of the panes in front of the picture with theirs, behind the pass that reads them: textures of
    /// [`FRONT_FORMATS`] from `first` on.
    ///
    /// # Safety
    /// As [`Self::keep_water`].
    pub(in crate::render) unsafe fn keep_front(&mut self, first: usize, from: &[Arc<Tex>]) -> Result<(), String> {
        let r = self.shared();
        let mut all = held(&COPIES);
        let all = all.get_or_insert_default();
        let copies = from.iter().enumerate().map(|(i, t)| all.copy(&r.device, 3 + first + i, size(t))).collect::<Result<Vec<_>, _>>()?;
        // SAFETY: the caller's; textures the lists keep, ours for longer than they run.
        let done = unsafe { self.aside_at(from, &[], |list| from.iter().zip(&copies).for_each(|(from, to)| whole(list, &from.resource, to))) };
        if !done {
            return Err("no list to be had".into());
        }
        if first != 0 {
            all.frames[2] = r.space.frames();
        }
        Ok(())
    }
}

/// Whether the raw rays' water or panes are to be kept.
pub(in crate::render) fn keeps() -> [bool; 2] {
    [raw_asks(OF_THE_WATER), raw_asks(OF_PANES)]
}

/// The water in front of the picture at frame `now`, if the engine drew any: its surface, its depth, and how far what it mirrors is.
pub(super) fn water(render: [u32; 2], now: u64) -> Option<[ID3D12Resource; 3]> {
    if !asked(OF_THE_WATER) {
        return None;
    }
    let all = held(&COPIES);
    let all = all.as_ref()?;
    // (Lists of a frame are recorded beside each other: what is told may be of the one before.)
    let fresh = all.frames[..2].iter().all(|&f| f != 0 && now.abs_diff(f) <= 1);
    let [surface, depth, hit] = [0, 1, 2].map(|i| all.copies[i].as_ref());
    let (surface, depth, hit) = (surface?, depth?, hit?);
    (fresh && surface.0 == render && depth.0 == render).then(|| [surface, depth, hit].map(|c| c.1.clone()))
}
/// The three as programs see them.
pub(super) fn seen(water: Option<&[ID3D12Resource; 3]>) -> [Option<Seen<'_>>; 3] {
    [0, 1, 2].map(|i| water.map(|w| (&w[i], WATER_FORMATS[i])))
}

/// The panes in front of the picture at frame `now`, how far what they mirror is, and whose the rays are.
fn panes(render: [u32; 2], now: u64) -> Option<[ID3D12Resource; 3]> {
    let all = held(&COPIES);
    let all = all.as_ref().filter(|all| raw_asks(OF_PANES) && all.frames[2] != 0 && now.abs_diff(all.frames[2]) <= 1)?;
    let [layer, hit, owners] = [4, 5, 6].map(|i| all.copies[i].as_ref());
    let (layer, hit, owners) = (layer?, hit?, owners?);
    (layer.0 == render).then(|| [layer, hit, owners].map(|c| c.1.clone()))
}

/// What stands in front of the picture, for [`motion`].
pub(in crate::render) struct Front {
    /// All ones is water, else red says what is seen through ([`FRONT`]).
    what: ID3D12Resource,
    water: Option<[ID3D12Resource; 3]>,
}
const FRONT: DXGI_FORMAT = DXGI_FORMAT_R8G8B8A8_UNORM;

#[derive(Default)]
struct Fronts {
    pass: Option<Pass>,
    texture: Option<([u32; 2], ID3D12Resource)>,
    left: Vec<(Instant, ID3D12Resource)>,
}
// SAFETY: D3D12's objects are free-threaded.
unsafe impl Send for Fronts {}
static FRONTS: Mutex<Option<Fronts>> = Mutex::new(None);

/// Where the raw rays' water or a pane is in front of `depth`, the guides tell of it in the place of what lies behind it: how it mirrors, the way it
/// faces, how rough it is, and how far its own rays went, whose light the picture has there. The colours stay those of what is seen through it.
/// `through`: the engine's mask of that. All of them are at home, before and after. (Nothing is done where neither was drawn.)
pub(in crate::render) fn front(
    device: &ID3D12Device,
    list: &ID3D12GraphicsCommandList7,
    guides: [Seen; 4],
    (depth, through): (Seen, Option<Seen>),
    view: Option<&View>,
    render: [u32; 2],
    now: u64,
) -> Result<Option<Front>, String> {
    let water = if raw::goes() { water(render, now) } else { None };
    let panes = panes(render, now);
    let Some(view) = view.filter(|_| water.is_some() || panes.is_some()) else { return Ok(None) };
    let mut all = held(&FRONTS);
    let all = all.get_or_insert_default();
    if all.pass.is_none() {
        all.pass = Some(Pass::new(device, include_bytes!("../../shaders/surface_guides.dxil"), 16, 9, 4)?);
    }
    all.left.retain(|(since, _)| since.elapsed() < GONE);
    if all.texture.as_ref().is_none_or(|t| t.0 != render) {
        let made = texture(device, render, FRONT)?;
        all.left.extend(all.texture.replace((render, made)).map(|old| (Instant::now(), old.1)));
    }
    let (Some(pass), Some((_, what))) = (&mut all.pass, &all.texture) else { return Err("nothing to make it with".into()) };
    let mut words = [render[0], render[1], u32::from(water.is_some()) | u32::from(panes.is_some()) << 1, 0].to_vec();
    words.extend(view.lens()[..12].iter().map(|n| n.to_bits()));
    let owners = held(&COPIES).as_ref().and_then(|all| all.copies[3].as_ref().map(|c| c.1.clone())).filter(|_| water.is_some());
    let [surface, deep, hit] = seen(water.as_ref());
    let [layer, far, whose] = [0, 1, 2].map(|i| panes.as_ref().map(|p| (&p[i], FRONT_FORMATS[1 + i])));
    let reads = [Some(depth), through, surface, deep, hit, owners.as_ref().map(|t| (t, FRONT_FORMATS[0])), layer, far, whose];
    let writes = [guides[1], guides[2], guides[3], (what, FRONT)];
    writes.iter().for_each(|t| turn(list, t.0, Is::Home, Is::Written));
    pass.run(device, list, &words, &reads, &writes, render.map(|s| s.div_ceil(8)));
    writes.iter().for_each(|t| turn(list, t.0, Is::Written, Is::Home));
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Relaxed) {
        tracing::info!(water = water.is_some(), glass = panes.is_some(), "Max Ray Tracing: Ray Reconstruction is told of what stands in front (said once)");
    }
    Ok(Some(Front { what: what.clone(), water }))
}

const PROGRAM: &[u8] = include_bytes!("../../shaders/mirror_motion.dxil");
const MOTION: DXGI_FORMAT = DXGI_FORMAT_R16G16_FLOAT;

#[derive(Default)]
struct Motion {
    pass: Option<Pass>,
    texture: Option<([u32; 2], ID3D12Resource)>,
    left: Vec<(Instant, ID3D12Resource)>,
    /// The camera of the last picture, if that was one with our mirrors, and its frame.
    before: Option<(u64, View)>,
}
// SAFETY: D3D12's objects are free-threaded.
unsafe impl Send for Motion {}
static MADE: Mutex<Option<Motion>> = Mutex::new(None);

/// What there is of a picture for [`motion`]. All textures are at home.
pub(in crate::render) struct Picture<'a> {
    pub(in crate::render) render: [u32; 2],
    pub(in crate::render) now: u64,
    /// It begins anew, and what turns a motion vector into pixels.
    pub(in crate::render) reset: bool,
    pub(in crate::render) scale: [f32; 2],
    pub(in crate::render) vectors: Seen<'a>,
    pub(in crate::render) glass: Option<&'a Arc<Tex>>,
}

// Each row gives one coordinate of the camera before from xyz1 of this one's. The eyes are subtracted before the projection: that keeps small steps.
fn relative(now: &View, before: &View) -> [[f32; 4]; 3] {
    std::array::from_fn(|i| {
        let axis = before.back[i];
        std::array::from_fn(|j| (0..3).map(|k| axis[k] * if j == 3 { now.eye[k] - before.eye[k] } else { now.back[j][k] }).sum())
    })
}

fn words(render: [u32; 2], scale: [f32; 2], now: &View, before: Option<&View>, wet: bool) -> [u32; 24] {
    let mut words = [0; 24];
    words[..2].copy_from_slice(&render);
    words[2] = 1 | u32::from(wet) * (2 | 4);
    if let Some(before) = before.filter(|_| scale.iter().all(|s| s.is_finite() && *s != 0.0)) {
        words[2] |= 8;
        let lens = |v: &View| [v.projection[0][0], v.projection[1][1]];
        let depth = [now.projection[2][2], now.projection[3][2]];
        for (at, pair) in (4..).step_by(2).zip([scale, depth, lens(now), lens(before)]) {
            words[at..at + 2].copy_from_slice(&pair.map(f32::to_bits));
        }
        for (row, out) in relative(now, before).iter().zip(words[12..].chunks_exact_mut(4)) {
            out.copy_from_slice(&row.map(f32::to_bits));
        }
    }
    words
}

/// How what is seen in the mirrors moves, for a picture whose guides were just made. The texture is at home.
pub(in crate::render) fn motion(device: &ID3D12Device, list: &ID3D12GraphicsCommandList7, found: &Found, guides: &Guides, of: &Picture) -> Option<ID3D12Resource> {
    let mut all = held(&MADE);
    let all = all.get_or_insert_default();
    // (After pictures made another way in between it is not the one the engine's vectors speak of. The frames may count one on while a list is recorded.)
    let before = std::mem::replace(&mut all.before, found.view.map(|v| (of.now, v)));
    let before = before.filter(|(at, _)| !of.reset && of.now.abs_diff(*at) <= 2).map(|(_, view)| view);
    if !asked(OF_MOTION) {
        all.before = None;
        return None;
    }
    let (view, depth) = (found.view.as_ref()?, found.depth.view_format(0, false, 0)?);
    let mut make = || -> Result<ID3D12Resource, String> {
        if all.pass.is_none() {
            all.pass = Some(Pass::new(device, PROGRAM, 24, 7, 1)?);
        }
        all.left.retain(|(since, _)| since.elapsed() < GONE);
        if all.texture.as_ref().is_none_or(|t| t.0 != of.render) {
            let made = texture(device, of.render, MOTION)?;
            all.left.extend(all.texture.replace((of.render, made)).map(|old| (Instant::now(), old.1)));
        }
        let (Some(pass), Some((_, out))) = (&mut all.pass, &all.texture) else { return Err("nothing to make it with".into()) };
        let [.., facing, far] = guides.seen();
        // (With raw rays the guides know of the water only where [`front`] told them.)
        let front = guides.front.as_ref();
        let water = if raw::goes() { front.and_then(|f| f.water.clone()) } else { water(of.render, of.now) };
        let [surface, deep, _] = seen(water.as_ref());
        let what = front.map(|f| (&f.what, FRONT));
        let surface = what.filter(|_| water.is_some()).or(surface);
        let glass = what.or_else(|| of.glass.and_then(|t| Some((&t.resource, dlss_inputs::mask_format(t, of.render)?))));
        let reads = [Some(facing), Some((&found.depth.resource, DXGI_FORMAT(depth as i32))), Some(of.vectors), Some(far), surface, deep, glass];
        let words = words(of.render, of.scale, view, before.as_ref(), water.is_some());
        turn(list, out, Is::Home, Is::Written);
        pass.run(device, list, &words, &reads, &[(out, MOTION)], of.render.map(|s| s.div_ceil(8)));
        turn(list, out, Is::Written, Is::Home);
        Ok(out.clone())
    };
    let made = make();
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Relaxed) {
        tracing::info!(refused = ?made.as_ref().err(), "PT: how what the mirrors show moves goes to Ray Reconstruction (said once)");
    }
    made.ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eye(x: f32, yaw: f32) -> View {
        let (s, c) = yaw.sin_cos();
        View {
            turned: [[0.0; 4]; 4],
            back: [[c, 0.0, -s, 0.0], [0.0, 1.0, 0.0, 0.0], [s, 0.0, c, 0.0], [0.0, 0.0, 0.0, 1.0]],
            eye: [x, 0.0, 0.0],
            jitter: [0.0; 2],
            projection: [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 0.0, -1.0], [0.0, 0.0, 0.1, 0.0]],
        }
    }

    // The middle pixel of a picture 200 pixels wide, in a mirror 2 m ahead.
    fn shift(now: View, before: View, travel: f32) -> f32 {
        let p = if travel == 65504.0 { [0.0, 0.0, -1.0, 0.0] } else { [0.0, 0.0, -2.0 - travel, 1.0] };
        let [x, _, z] = relative(&now, &before).map(|row| row.iter().zip(p).map(|(a, b)| a * b).sum::<f32>());
        100.0 * x / -z
    }

    #[test]
    fn what_a_mirror_shows_moves_less_the_farther_it_is() {
        let still = eye(0.0, 0.0);
        assert_eq!(shift(still, still, 3.0), 0.0);
        assert_eq!(shift(eye(1.0, 0.0), still, 0.0), 50.0);
        assert_eq!(shift(eye(1.0, 0.0), still, 3.0), 20.0);
        assert_eq!(shift(eye(1.0, 0.0), still, 65504.0), 0.0);
        for travel in [0.0, 10.0, 65504.0] {
            assert!((shift(eye(0.0, std::f32::consts::FRAC_PI_4), still, travel) + 100.0).abs() < 0.001);
        }
    }

    #[test]
    fn the_switch_names_all_or_some() {
        assert_eq!(["", "0", "off", "1", "water", " Glass, motion"].map(parts), [0, 0, 0, 7, 1, 6]);
    }

    // Four pixels: water before the ground, water behind it, a pane before that water, and nothing.
    #[test]
    fn what_stands_in_front_is_told_and_the_rest_stays() {
        use crate::render::testgpu::{Gpu, committed};
        const PITCH: u32 = 256;
        const FULL: DXGI_FORMAT = DXGI_FORMAT_R16G16B16A16_FLOAT;
        let Some(gpu) = Gpu::get() else { return };
        let size = [4, 1];
        let tex = |format: DXGI_FORMAT, texels: [&[u8]; 4]| {
            let made = texture(&gpu.device, size, format).unwrap();
            let mut row = texels.concat();
            row.resize(PITCH as usize, 0);
            let buffer = committed(&gpu.device, D3D12_HEAP_TYPE_DEFAULT, PITCH.into(), D3D12_RESOURCE_FLAG_NONE);
            gpu.write_buffer(&buffer, 0, &row);
            gpu.copy_rows(&made, &buffer, format, size, PITCH, true);
            made
        };
        let bytes = |t: &ID3D12Resource, format: DXGI_FORMAT, len: usize| {
            let buffer = committed(&gpu.device, D3D12_HEAP_TYPE_DEFAULT, PITCH.into(), D3D12_RESOURCE_FLAG_NONE);
            gpu.copy_rows(t, &buffer, format, size, PITCH, false);
            gpu.read_buffer(&buffer, 0, PITCH.into())[..4 * len].to_vec()
        };
        let floats = |v: [f32; 4]| v.map(f32::to_le_bytes);
        let words = |v: [u32; 4]| v.map(u32::to_le_bytes);
        let depth = floats([0.5; 4]);
        let deep = floats([0.8, 0.3, 0.8, 0.0]);
        // (Towards +z: both halves of the 24 bits in their middle. Calm water has a roughness of nought.)
        let up = [0xffu8, 0xf7, 0x7f, 0];
        let hits = |v: [u16; 4]| v.map(|h| [h, 0].map(u16::to_le_bytes).concat());
        let (wet, clear) = (hits([0xbc00, 0x4000, 0x4000, 0]), hits([0, 0, 0x4400, 0]));
        let pane = |d: f32| [0x007f_f7ffu32, d.to_bits()].map(u32::to_le_bytes).concat();
        let layer = [vec![0; 8], vec![0; 8], pane(0.9), vec![0; 8]];
        let rays = words([0x8000_0000; 4]);
        let texel = |v: &[u8]| v.to_vec();
        let of = |format, all: [Vec<u8>; 4]| tex(format, all.each_ref().map(|t| &t[..]));
        let copies = [
            of(WATER_FORMATS[0], [texel(&up), texel(&up), texel(&up), vec![0; 4]]),
            of(WATER_FORMATS[1], deep.map(|t| texel(&t))),
            of(WATER_FORMATS[2], wet),
            of(FRONT_FORMATS[0], rays.map(|t| texel(&t))),
            of(FRONT_FORMATS[1], layer),
            of(FRONT_FORMATS[2], clear),
            of(FRONT_FORMATS[3], rays.map(|t| texel(&t))),
        ];
        let depth = of(DXGI_FORMAT_R32_FLOAT, depth.map(|t| texel(&t)));
        let guide = || of(FULL, [0; 4].map(|_: i32| vec![0x11; 8]));
        let (specular, facing) = (guide(), guide());
        let hit = of(DXGI_FORMAT_R16_FLOAT, [0; 4].map(|_: i32| vec![0x11; 2]));
        let what = of(FRONT, [0; 4].map(|_: i32| vec![0x11; 4]));
        let mut pass = Pass::new(&gpu.device, include_bytes!("../../shaders/surface_guides.dxil"), 16, 9, 4).unwrap();
        let mut said = [size[0], size[1], 3, 0].to_vec();
        said.extend([1.0f32, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0].map(f32::to_bits));
        let mut reads = vec![Some((&depth, DXGI_FORMAT_R32_FLOAT)), None];
        reads.extend(copies.iter().enumerate().map(|(i, t)| Some((t, format(i)))));
        let writes = [(&specular, FULL), (&facing, FULL), (&hit, DXGI_FORMAT_R16_FLOAT), (&what, FRONT)];
        gpu.run(|list| {
            writes.iter().for_each(|t| turn(list, t.0, Is::Home, Is::Written));
            pass.run(&gpu.device, list, &said, &reads, &writes, [1, 1]);
            writes.iter().for_each(|t| turn(list, t.0, Is::Written, Is::Home));
        });
        let far: Vec<_> = bytes(&hit, DXGI_FORMAT_R16_FLOAT, 2).chunks_exact(2).map(|h| u16::from_le_bytes([h[0], h[1]])).collect();
        assert_eq!(far, [0x7bff, 0x1111, 0x4400, 0x1111]);
        assert_eq!(bytes(&what, FRONT, 4), [[0xff; 4], [0; 4], [0xff, 0, 0, 0], [0; 4]].concat());
        let facing = bytes(&facing, FULL, 8);
        assert!(facing[8..16].iter().chain(&facing[24..]).all(|b| *b == 0x11) && facing[..8] != [0x11; 8] && facing[16..24] != [0x11; 8]);
        assert!(gpu.complaints().is_empty(), "{:?}", gpu.complaints());
    }

    #[test]
    fn without_a_camera_before_the_surfaces_movement_stands() {
        let now = eye(1.0, 0.0);
        assert_eq!(words([8, 8], [1.0; 2], &now, None, false)[2], 1);
        assert_eq!(words([8, 8], [0.0, 1.0], &now, Some(&now), true)[2], 7);
        assert_eq!(words([8, 8], [1.0; 2], &now, Some(&now), true)[2], 15);
    }
}
