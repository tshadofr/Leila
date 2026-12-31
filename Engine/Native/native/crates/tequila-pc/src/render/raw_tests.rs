//! Which switches turn it on, what is kept of the rays, and its three programs on the card.
use super::super::rr::View;
use super::super::testgpu::{Gpu, committed};
use super::*;

const PITCH: u32 = 256;

#[test]
fn thirty_minutes_of_raw_rays_with_menus_cutscenes_and_missing_inputs() {
    let backoff = rr::Backoff::new(MOST);
    let mut opaque = 0;
    let mut resolved = 0;
    // Roughly the reported frame rate, including a long gap around frame 82,500.
    for frame in 1..=30 * 60 * 48 {
        let ms = frame * 1000 / 48;
        let menu = (82_500..83_200).contains(&frame) || frame % 4800 < 240;
        let cutscene = frame % 7200 < 360;
        if !menu {
            opaque = frame;
        }
        if menu {
            // GOES is still true. Other lists can report errors without new opaque rays.
            assert_eq!(count_failure(&backoff, Some(frame), opaque, ms, true), None);
        } else if cutscene {
            // Exposure is absent even though reflection dispatches continue.
            assert_eq!(count_failure(&backoff, None, opaque, ms, true), None);
        } else if frame % 241 < 3 {
            for _ in 0..5 {
                assert_eq!(count_failure(&backoff, Some(frame), opaque, ms, true), None);
            }
        } else {
            assert!(!backoff.reset(Some(frame)));
            resolved += 1;
            assert_eq!(backoff.failed(), 0);
        }
        // A phone camera can have a view but no trace for its depth.
        if frame % 3600 < 300 && expects_distance(frame, opaque, true) {
            assert_eq!(count_failure(&backoff, None, opaque, ms, true), None);
        }
        assert!(backoff.failed() <= 3);
        assert!(!backoff.waiting(|| ms));
    }
    assert!(resolved > 70_000);
    assert!(!backoff.permanent());
}

#[test]
fn gaps_break_a_streak_even_when_no_solid_resolve_runs_between_misses() {
    let backoff = rr::Backoff::new(MOST);
    let mut frame = 0;
    for _ in 0..5 {
        for bad in 1..MOST {
            frame += 1;
            assert_eq!(count_failure(&backoff, Some(frame), frame, frame * 16, true), None);
            assert_eq!(backoff.failed(), bad);
        }
        // One frame without opaque rays, still within FRESH for reading guides.
        frame += 1;
        assert_eq!(count_failure(&backoff, Some(frame), frame - 1, frame * 16, true), None);
        assert_eq!(count_failure(&backoff, None, frame, frame * 16, true), None);
    }
    assert!(!backoff.waiting(|| frame * 16));
}

#[test]
fn the_variable_goes_before_the_setting_and_the_other_only_takes_it_back() {
    let on = |title, raw, setting| wants(title, raw, setting).0;
    assert!(!on(None, None, false) && on(None, None, true));
    assert!(on(Some("beer"), None, false) && on(Some(" BEER "), Some("1"), false) && on(Some("beer"), Some("arm"), false));
    assert!(!on(Some("0"), None, true) && !on(Some("off"), None, true) && on(Some(""), Some(""), true));
    // (By itself it does nothing.)
    assert!(!on(None, Some("1"), false));
    assert!(!on(None, Some("0"), true) && !on(Some("beer"), Some("off"), true));
    // What is not known is said, and stays off.
    let (is, why) = wants(Some("wine"), None, true);
    assert!(!is && why.unwrap().contains("wine"));
    assert_eq!(wants(Some("off"), Some("0"), true), (false, None));
}

#[test]
fn every_program_has_its_form_and_material_stays_usual() {
    let all = forms();
    assert_eq!(all.len(), 4);
    assert!(all.iter().all(|&(hash, form)| hash != 0xf0c9_1b4d_2578_f5bf && form == REFLECTIONS));
}

#[test]
fn raw_ray_tracing_requires_enough_card_memory_unless_forced() {
    const GIB: u64 = 1 << 30;
    const MIB: u64 = 1 << 20;
    assert!(!rr::enough_card_for_raw(6767 * MIB, false));
    assert!(!rr::enough_card_for_raw(8 * GIB, false));
    assert!(rr::enough_card_for_raw(6767 * MIB, true));
    assert!(rr::enough_card_for_raw(10 * GIB, false));
    assert!(rr::enough_card_for_raw(0, false));
}

/// (`TEQUILA_TEST_PACK`.)
#[test]
fn the_pack_has_every_form() {
    let file = super::super::pack::tests::real();
    if !file.exists() {
        return;
    }
    let pack = Pack::open(&file).unwrap();
    for (hash, form) in forms() {
        assert!(matches!(pack.second(hash, Stage::Compute, form), Some(Ok(_))), "{hash:016x} form {form}");
    }
}

/// The card's driver takes every program of these forms, as the renderer makes them. (`TEQUILA_TEST_PACK`.)
#[test]
fn the_card_takes_every_form() {
    let file = super::super::pack::tests::real();
    let Some(gpu) = Gpu::get().filter(|_| file.exists()) else { return };
    let pack = Arc::new(Pack::open(&file).unwrap());
    let pipelines = super::super::pipelines::Pipelines::new(&gpu.device, pack, 4).unwrap();
    let all = [forms(), super::super::raw_shadows::all()].concat();
    let made = |hash, form| {
        let made = pipelines.get(&super::super::desc::Pipeline::compute(hash, form), false);
        assert!(made.wait(std::time::Duration::from_secs(120)).is_some(), "{hash:016x} form {form}: {:?}", made.failed());
        made
    };
    for &(hash, form) in &all {
        // (What goes through more groups than the card runs in a row does so in this form too.)
        let told = |form| super::super::parts::told(&made(hash, form).plan);
        assert_eq!(told(form), told(0), "{hash:016x} form {form}");
    }
    // As the recorder asks for them.
    let programs = Programs::new(pipelines, Box::new(super::super::device::described), std::time::Duration::ZERO).with_seconds(&all);
    let there = || all.iter().all(|&(hash, form)| programs.second(hash, form).is_some());
    let began = Instant::now();
    while !there() && began.elapsed().as_secs() < 120 {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(there() && programs.second(OPAQUE, 82).is_none());
}

#[test]
fn rays_are_kept_for_a_few_pictures() {
    let Some(gpu) = Gpu::get() else { return };
    let mut frames = Frames { pending: None, words: None, traces: Vec::new(), reflected: None, matter: None, left: Vec::new() };
    let first = frames.place_trace(&gpu.device, [8, 8], 1, 10).unwrap();
    assert_eq!(frames.place_trace(&gpu.device, [8, 8], 1, 11).unwrap(), first);
    // Another size of the same picture takes its place.
    assert_ne!(frames.place_trace(&gpu.device, [4, 4], 1, 12).unwrap(), first);
    assert_eq!((frames.traces.len(), frames.left.len()), (1, 2));
    for depth in 2..=5 {
        frames.place_trace(&gpu.device, [8, 8], depth, 12 + u64::from(depth)).unwrap();
    }
    // The oldest is gone.
    assert_eq!(frames.traces.len(), PICTURES);
    assert!(frames.traces.iter().all(|t| t.depth != 1));
    let words = frames.place_words(&gpu.device, [8, 8], 1).unwrap();
    assert_eq!(frames.place_words(&gpu.device, [8, 8], 2).unwrap(), words);
    assert_ne!(frames.place_words(&gpu.device, [8, 4], 3).unwrap(), words);
}

/// A texture at home with these texels, row by row.
fn tex(gpu: &Gpu, size: [u32; 2], format: DXGI_FORMAT, texels: &[&[u8]]) -> ID3D12Resource {
    let made = texture(&gpu.device, size, format).unwrap();
    let mut rows = vec![0u8; (PITCH * size[1]) as usize];
    for (i, texel) in texels.iter().enumerate() {
        let (x, y) = (i % size[0] as usize, i / size[0] as usize);
        rows[y * PITCH as usize + x * texel.len()..][..texel.len()].copy_from_slice(texel);
    }
    let buffer = committed(&gpu.device, D3D12_HEAP_TYPE_DEFAULT, rows.len() as u64, D3D12_RESOURCE_FLAG_NONE);
    gpu.write_buffer(&buffer, 0, &rows);
    gpu.copy_rows(&made, &buffer, format, size, PITCH, true);
    made
}

fn all_of(gpu: &Gpu, size: [u32; 2], format: DXGI_FORMAT, texel: &[u8]) -> ID3D12Resource {
    tex(gpu, size, format, &vec![texel; (size[0] * size[1]) as usize])
}

/// Its texels, of `N` bytes each.
fn texels<const N: usize>(gpu: &Gpu, t: &ID3D12Resource, format: DXGI_FORMAT, size: [u32; 2]) -> Vec<[u8; N]> {
    let len = u64::from(PITCH * size[1]);
    let buffer = committed(&gpu.device, D3D12_HEAP_TYPE_DEFAULT, len, D3D12_RESOURCE_FLAG_NONE);
    gpu.copy_rows(t, &buffer, format, size, PITCH, false);
    let rows = gpu.read_buffer(&buffer, 0, len);
    let row = |y: u32| rows[(y * PITCH) as usize..].chunks_exact(N).take(size[0] as usize);
    (0..size[1]).flat_map(|y| row(y).map(|t| t.try_into().unwrap())).collect()
}

fn words(gpu: &Gpu, t: &ID3D12Resource, size: [u32; 2]) -> Vec<u32> {
    texels::<4>(gpu, t, WORDS, size).into_iter().map(u32::from_le_bytes).collect()
}

fn buffer(gpu: &Gpu, bytes: &[u8]) -> ID3D12Resource {
    let made = committed(&gpu.device, D3D12_HEAP_TYPE_DEFAULT, bytes.len() as u64, D3D12_RESOURCE_FLAG_NONE);
    gpu.write_buffer(&made, 0, bytes);
    made
}

fn va(buffer: &ID3D12Resource) -> u64 {
    // SAFETY: a plain query.
    unsafe { buffer.GetGPUVirtualAddress() }
}

/// 1.0 and 4.0 in all colours, as the engine packs light.
const ONE: u32 = 0x8402_0100;
const FOUR: u32 = 0x9402_0100;
const UNTOUCHED: u32 = 0x1234_5678;
/// 1.0 in all colours of `R11G11B10_FLOAT`.
const LIT: u32 = 0x3c0 | 0x3c0 << 11 | 0x1e0 << 22;
const HDR: DXGI_FORMAT = DXGI_FORMAT_R11G11B10_FLOAT;
/// A ray that was traced, one that was found in the picture before, and none.
const RAY: u32 = 0x8000_0000;
const FILLED: u32 = 0xa000_0000;
const NONE: u32 = u32::MAX;

fn counts(gpu: &Gpu, groups: [u32; 3]) -> ID3D12Resource {
    buffer(gpu, &groups.map(u32::to_le_bytes).concat())
}

/// Tells the guides that this lies on the surfaces `facing` (none: nothing does).
pub(in crate::render) fn lay_on(gpu: &Gpu, facing: u32, size: [u32; 2], now: u64, texels: &[[u32; 2]]) {
    let mut frames = held(&FRAMES);
    frames.matter = (!texels.is_empty()).then(|| {
        let texels: Vec<Vec<u8>> = texels.iter().map(|t| t.map(u32::to_le_bytes).concat()).collect();
        Kept { textures: [tex(gpu, size, MATTER, &texels.iter().map(|t| &t[..]).collect::<Vec<_>>())], size, depth: facing, frame: now }
    });
}

#[test]
fn what_lies_on_surfaces_is_told_as_the_engine_takes_it() {
    let Some(gpu) = Gpu::get() else { return };
    make_passes(&gpu.device).unwrap();
    // Along +z: both halves of the direction are in the middle. Along +x, for the water.
    let up = [0xff, 0x07, 0x80];
    let side = [0xff, 0x0f, 0x80];
    // Colour and kind; water; smoothness and direction; mirrored and the varnish; how open; what else.
    let dry = [side[0], side[1], side[2], 255];
    let of = |kind: u8, wet: [u8; 4], varnish: u8, extra: [u8; 4]| {
        [[255, 0, 0, kind], wet, [55, up[0], up[1], up[2]], [10, 10, 10, varnish], [0; 4], extra]
    };
    let surfaces = [
        of(0, dry, 0, [9; 4]),
        // Car paint: all of a varnish as smooth as 26 of 255; half of it, bright; packed in one byte: 15 of 15, 3 of 15 rough.
        of(13, dry, 127, [0, 26, 128, 128]),
        of(17, dry, 192, [0, 26, 128, 128]),
        of(15, dry, 0x3f, [0, 0, 128, 128]),
        // Velvet of its own colour; skin that is no velvet; water over plain and over varnish; an eye; nothing at all.
        of(7, dry, 0, [255, 0, 0, 204]),
        of(4, dry, 0, [255, 0, 0, 204]),
        of(0, [side[0], side[1], side[2], 0], 0, [0; 4]),
        of(13, [side[0], side[1], side[2], 0], 127, [0, 26, 128, 128]),
        of(21, dry, 255, [255; 4]),
        [[0; 4]; 6],
    ];
    let size = [surfaces.len() as u32, 1];
    let format = DXGI_FORMAT_R8G8B8A8_UNORM;
    let read: [ID3D12Resource; 6] = std::array::from_fn(|i| tex(&gpu, size, format, &surfaces.iter().map(|s| &s[i][..]).collect::<Vec<_>>()));
    let scales = buffer(&gpu, &[0u8; 512]);
    let out = all_of(&gpu, size, MATTER, &[0x77; 8]);
    gpu.run(|l| lay(&gpu.device, l, std::array::from_fn(|i| (&read[i], format)), &out, va(&scales), size).unwrap());
    let told: Vec<[u32; 2]> = texels::<8>(&gpu, &out, MATTER, size).into_iter().map(|t| [0, 4].map(|i| u32::from_le_bytes(t[i..i + 4].try_into().unwrap()))).collect();
    let rough = |i: usize| told[i][0] >> 24;
    let (much, what) = (|i: usize| told[i][1] & 255, |i: usize| told[i][1] >> 8 & 15);
    // (Coat 1, wet 2, velvet 4, bright 8.)
    assert_eq!([0, 5, 8, 9].map(|i| told[i]), [[0; 2]; 4], "{told:x?}");
    assert_eq!((what(1), much(1), rough(1)), (1, 255, 26), "{told:x?}");
    assert!(what(2) == 9 && (126..=130).contains(&much(2)) && rough(2) == 26, "{told:x?}");
    assert_eq!((what(3), much(3), rough(3)), (1, 255, 51), "{told:x?}");
    assert_eq!((what(4), rough(4), told[4][1] >> 16), (4, 204, 31), "{told:x?}");
    assert_eq!((what(6), what(7), rough(6), rough(7)), (2, 3, 0, 0), "{told:x?}");
    // The varnish faces as the surface does here, the water along its own way.
    let x = |i: usize| told[i][0] & 0xfff;
    assert!(x(1).abs_diff(0x7ff) <= 24 && x(6) == 0xfff && x(7) == 0xfff, "{told:x?}");
    assert!(gpu.complaints().is_empty(), "{:?}", gpu.complaints());
}

#[test]
fn even_light_stays_as_bright_as_the_scales_say() {
    let Some(gpu) = Gpu::get() else { return };
    make_passes(&gpu.device).unwrap();
    let size = [40, 24];
    let samples = all_of(&gpu, size, HDR, &LIT.to_le_bytes());
    let surfaces = all_of(&gpu, size, DXGI_FORMAT_R8G8B8A8_UNORM, &[0xff, 0x08, 0x80, 0x40]);
    let exposure = all_of(&gpu, [1, 1], DXGI_FORMAT_R32_FLOAT, &1f32.to_le_bytes());
    let scales = buffer(&gpu, &[2f32, 2.0].map(f32::to_le_bytes).concat());
    let mut frame = vec![0u8; 0x1a0];
    for (at, v) in [(0x190, 1f32), (0x90, 1.0), (0x74, 8.0)] {
        frame[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }
    let frame = buffer(&gpu, &frame);
    // One ray for a pixel, and one for four; the last column was found in the picture, the first has none.
    for grid in [size, half(size)] {
        let last = grid[0] - 1;
        let rays: Vec<[u8; 4]> = (0..grid[0] * grid[1]).map(|i| if i % grid[0] == last { FILLED } else if i % grid[0] == 0 { NONE } else { RAY }.to_le_bytes()).collect();
        let rays = tex(&gpu, grid, WORDS, &rays.iter().map(|w| &w[..]).collect::<Vec<_>>());
        for (groups, two, exposed) in [(None, true, true), (Some([3, 2, 1]), false, true), (Some([0, 2, 1]), true, true), (None, true, false)] {
            let outputs = [0, 1].map(|_| all_of(&gpu, size, WORDS, &UNTOUCHED.to_le_bytes()));
            let counted = groups.map(|g| counts(&gpu, g));
            let what = Energy {
                reads: [(&samples, HDR), (&rays, WORDS), (&surfaces, DXGI_FORMAT_R8G8B8A8_UNORM)],
                exposure: exposed.then_some((&exposure, DXGI_FORMAT_R32_FLOAT)),
                writes: [(&outputs[0], WORDS), (&outputs[usize::from(two)], WORDS)],
                scales: va(&scales),
                frame: va(&frame),
                counted: counted.as_ref().map(va),
                size,
                half: grid != size,
                rough_mean: false,
                traced: None,
                finite: true,
                rough: ROUGH,
                alike: ALIKE,
            };
            gpu.run(|list| energy(&gpu.device, list, &what).unwrap());
            let got = outputs.each_ref().map(|t| words(&gpu, t, size));
            if groups.is_some_and(|g| g.contains(&0)) {
                assert!(got.iter().flatten().all(|&w| w == UNTOUCHED));
                continue;
            }
            let step = size[0] / grid[0];
            for (i, &word) in got[0].iter().enumerate() {
                let x = i as u32 % size[0] / step;
                // (Where no ray went the engine's sample stays as it was.)
                // An explicit null exposure preserves traced samples and still clears filled rays.
                let expected = if x == last { 0 } else if x == 0 || !exposed { ONE } else { FOUR };
                let close = |a: u32, b: u32| a >> 27 == b >> 27 && (0..3).all(|c| (a >> (9 * c) & 511).abs_diff(b >> (9 * c) & 511) <= 1);
                assert!(if expected == 0 { word & 0x7ff_ffff == 0 } else { close(word, expected) }, "{grid:?} {i}: {word:08x}, not {expected:08x}");
            }
            assert!(if two { got[1] == got[0] } else { got[1].iter().all(|&w| w == UNTOUCHED) });
        }
    }
    assert!(gpu.complaints().is_empty(), "{:?}", gpu.complaints());
}

/// (As VCRR's own test of it: one pixel in four met the dark underside of a car.)
#[test]
fn rough_ground_gets_the_mean_where_that_is_asked_for() {
    let Some(gpu) = Gpu::get() else { return };
    make_passes(&gpu.device).unwrap();
    let size = [64, 64];
    let texel = |i: u32| if i.wrapping_mul(2_654_435_761) >> 30 == 0 { 0 } else { LIT }.to_le_bytes();
    let all: Vec<_> = (0..size[0] * size[1]).map(texel).collect();
    let samples = tex(&gpu, size, HDR, &all.iter().map(|t| &t[..]).collect::<Vec<_>>());
    let rays = all_of(&gpu, size, WORDS, &RAY.to_le_bytes());
    let exposure = all_of(&gpu, [1, 1], DXGI_FORMAT_R32_FLOAT, &1f32.to_le_bytes());
    let scales = buffer(&gpu, &[1f32, 1.0].map(f32::to_le_bytes).concat());
    let mut frame = vec![0u8; 0x1a0];
    for (at, v) in [(0x190, 1f32), (0x90, 1.0), (0x74, 8.0)] {
        frame[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }
    let frame = buffer(&gpu, &frame);
    let does = |rough: u8, rough_mean: bool| {
        let surfaces = all_of(&gpu, size, DXGI_FORMAT_R8G8B8A8_UNORM, &[0xff, 0x08, 0x80, rough]);
        let output = all_of(&gpu, size, WORDS, &UNTOUCHED.to_le_bytes());
        let what = Energy {
            reads: [(&samples, HDR), (&rays, WORDS), (&surfaces, DXGI_FORMAT_R8G8B8A8_UNORM)],
            exposure: Some((&exposure, DXGI_FORMAT_R32_FLOAT)),
            writes: [(&output, WORDS); 2],
            scales: va(&scales),
            frame: va(&frame),
            counted: None,
            size,
            half: false,
            finite: true,
            rough: 1.0,
            alike: 0,
            rough_mean,
            traced: None,
        };
        gpu.run(|list| energy(&gpu.device, list, &what).unwrap());
        words(&gpu, &output, size)
    };
    let green = |all: &[u32]| all.iter().map(|w| (w >> 9 & 511) as f32 * ((w >> 27) as f32 - 24.0).exp2()).collect::<Vec<_>>();
    let mean = |v: &[f32]| v.iter().sum::<f32>() / v.len() as f32;
    let darkest = |v: &[f32]| v.iter().copied().fold(f32::MAX, f32::min);
    let [off, on] = [false, true].map(|m| does(204, m));
    // What is smooth keeps its own rays, asked for or not.
    assert_eq!(does(26, false), does(26, true));
    let (off, on) = (green(&off), green(&on));
    assert_eq!(darkest(&off), 0.0);
    assert!(darkest(&on) > 0.5 * mean(&on), "{} of {}", darkest(&on), mean(&on));
    assert!((mean(&on) - mean(&off)).abs() < 0.05 * mean(&off), "{} and {}", mean(&on), mean(&off));
    assert!(gpu.complaints().is_empty(), "{:?}", gpu.complaints());
}

/// A ray of the path tracer's takes the place of the engine's where there is one, and only where the engine has a word for the pixel.
#[test]
fn a_traced_ray_takes_the_place_of_the_engines() {
    let Some(gpu) = Gpu::get() else { return };
    make_passes(&gpu.device).unwrap();
    let size = [4, 1];
    let samples = all_of(&gpu, size, HDR, &LIT.to_le_bytes());
    let rays = [RAY, RAY, NONE, FILLED].map(u32::to_le_bytes);
    let rays = tex(&gpu, size, WORDS, &rays.each_ref().map(|r| &r[..]));
    let surfaces = all_of(&gpu, size, DXGI_FORMAT_R8G8B8A8_UNORM, &[0xff, 0x08, 0x80, 26]);
    let exposure = all_of(&gpu, [1, 1], DXGI_FORMAT_R32_FLOAT, &1f32.to_le_bytes());
    let scales = buffer(&gpu, &[1f32, 1.0].map(f32::to_le_bytes).concat());
    let mut frame = vec![0u8; 0x1a0];
    for (at, v) in [(0x190, 1f32), (0x90, 1.0), (0x74, 8.0)] {
        frame[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }
    let frame = buffer(&gpu, &frame);
    // White light, twice the engine's, three metres away, everywhere but at the first pixel.
    let light = [0u16, 0x4200, 0x4200, 0x4200].map(|far| [0x4000, 0x4000, 0x4000, far].map(u16::to_le_bytes).concat());
    let light = tex(&gpu, size, REFLECTED, &light.each_ref().map(|l| &l[..]));
    // Mark one painted receiver and two non-paint rays. The guard clears the mark where the engine wins.
    let marks = [0u32, 1 << 24, 0, 0].map(u32::to_le_bytes);
    let chosen = tex(&gpu, size, WORDS, &marks.each_ref().map(|m| &m[..]));
    let does = |traced| {
        let output = all_of(&gpu, size, WORDS, &UNTOUCHED.to_le_bytes());
        let what = Energy {
            reads: [(&samples, HDR), (&rays, WORDS), (&surfaces, DXGI_FORMAT_R8G8B8A8_UNORM)],
            exposure: Some((&exposure, DXGI_FORMAT_R32_FLOAT)),
            writes: [(&output, WORDS); 2],
            scales: va(&scales),
            frame: va(&frame),
            counted: None,
            size,
            half: false,
            finite: true,
            rough: 1.0,
            alike: 0,
            rough_mean: false,
            traced,
        };
        gpu.run(|list| energy(&gpu.device, list, &what).unwrap());
        words(&gpu, &output, size)
    };
    let dark = all_of(&gpu, size, REFLECTED, &[0, 0, 0, 0, 0, 0, 0, 0x42]);
    let without = does(None);
    let dim = does(Some(((&dark, REFLECTED), &chosen)));
    assert_eq!(dim[1], without[1]);
    assert_eq!(words(&gpu, &chosen, size), [0, 0, 0, 26 << 16 | 0x4200]);
    let with = does(Some(((&light, REFLECTED), &chosen)));
    assert_eq!(words(&gpu, &chosen, size), [0, 26 << 16 | 0x4200, 0, 26 << 16 | 0x4200]);
    let two = ONE + (1 << 27);
    assert_ne!(without[1], two);
    assert_eq!(with, [without[0], two, without[2], two]);
    assert!(gpu.complaints().is_empty(), "{:?}", gpu.complaints());
}

/// White dots: where nothing was traced, or how bright the picture is is not known, the samples go on unweighed. An endless one became the
/// brightest light that can be packed.
#[test]
fn an_endless_sample_is_no_white_dot_on_any_way_out() {
    let Some(gpu) = Gpu::get() else { return };
    make_passes(&gpu.device).unwrap();
    let size = [32, 16];
    const ENDLESS: u32 = 0x7c0 | 0x7c0 << 11 | 0x3e0 << 22;
    const NO_NUMBER: u32 = 0x7ff | 0x7ff << 11 | 0x3ff << 22;
    /// The brightest that is a number, as the engine may have it: a sun.
    const SUN: u32 = 0x7bf | 0x7bf << 11 | 0x3df << 22;
    let of = |i: usize| match i % 8 {
        2 => ENDLESS,
        4 => NO_NUMBER,
        6 => SUN,
        _ => LIT,
    };
    let texels: Vec<[u8; 4]> = (0..(size[0] * size[1]) as usize).map(|i| of(i).to_le_bytes()).collect();
    let samples = tex(&gpu, size, HDR, &texels.iter().map(|t| &t[..]).collect::<Vec<_>>());
    let surfaces = all_of(&gpu, size, DXGI_FORMAT_R8G8B8A8_UNORM, &[0xff, 0x08, 0x80, 0xc0]);
    let scales = buffer(&gpu, &[2f32, 2.0].map(f32::to_le_bytes).concat());
    let mut frame = vec![0u8; 0x1a0];
    for (at, v) in [(0x190, 1f32), (0x90, 1.0), (0x74, 8.0)] {
        frame[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }
    let frame = buffer(&gpu, &frame);
    let run = |ray: &dyn Fn(usize) -> u32, bright: f32, finite: bool| {
        let rays: Vec<[u8; 4]> = (0..texels.len()).map(|i| ray(i).to_le_bytes()).collect();
        let rays = tex(&gpu, size, WORDS, &rays.iter().map(|w| &w[..]).collect::<Vec<_>>());
        let exposure = all_of(&gpu, [1, 1], DXGI_FORMAT_R32_FLOAT, &bright.to_le_bytes());
        let output = all_of(&gpu, size, WORDS, &UNTOUCHED.to_le_bytes());
        let what = Energy {
            reads: [(&samples, HDR), (&rays, WORDS), (&surfaces, DXGI_FORMAT_R8G8B8A8_UNORM)],
            exposure: Some((&exposure, DXGI_FORMAT_R32_FLOAT)),
            writes: [(&output, WORDS); 2],
            scales: va(&scales),
            frame: va(&frame),
            counted: None,
            size,
            half: false,
            finite,
            rough: 1.0,
            alike: 0,
            rough_mean: false,
            traced: None,
        };
        gpu.run(|list| energy(&gpu.device, list, &what).unwrap());
        words(&gpu, &output, size)
    };
    let dark = |word: u32| word & 0x7ff_ffff == 0;
    // Nothing traced; no exposure; one traced pixel in a group of others; every one traced.
    let one = |i: usize| if i.is_multiple_of(16) { RAY } else { NONE };
    let ways: [(&dyn Fn(usize) -> u32, f32); 4] = [(&|_| NONE, 1.0), (&|_| RAY, 0.0), (&one, 1.0), (&|_| RAY, 1.0)];
    for (way, (ray, bright)) in ways.into_iter().enumerate() {
        let [before, now] = [false, true].map(|finite| run(ray, bright, finite));
        for (i, (&before, &now)) in before.iter().zip(&now).enumerate() {
            match of(i) {
                ENDLESS => {
                    assert!(dark(now), "way {way}, {i}: {now:08x}");
                    // (What it was, with the switch off: the largest number of the format in all three colours. The last way has always been right.)
                    assert_eq!(dark(before), way == 3, "way {way}, {i}: {before:08x}");
                }
                NO_NUMBER => assert!(dark(now) && dark(before), "way {way}, {i}"),
                // All that is a number stays to the bit, the brightest too.
                of => assert!(now == before && !dark(now), "way {way}, {i}, {of:08x}: {now:08x}, {before:08x}"),
            }
        }
    }
    assert!(gpu.complaints().is_empty(), "{:?}", gpu.complaints());
}

#[test]
fn how_rough_a_surface_may_be_for_raw_rays() {
    assert_eq!(rough_from(None), (ROUGH, None));
    assert_eq!(rough_from(Some(" ")), (ROUGH, None));
    assert_eq!(rough_from(Some("0.5")), (0.5, None));
    for all in ["1", "2", " ALL ", "off"] {
        assert_eq!(rough_from(Some(all)), (1.0, None), "{all}");
    }
    for wrong in ["0", "-1", "rough", "NaN"] {
        let (rough, why) = rough_from(Some(wrong));
        assert!(rough == ROUGH && why.is_some_and(|why| why.contains("LARP_RR_RAW_ROUGH")), "{wrong}");
    }
    // Opt-in by default so Max Ray Tracing does not leave rough surfaces un-denoised.
    assert_eq!(ROUGH, 1.0);
}

#[test]
fn how_many_alike_a_pixel_needs_for_raw_rays() {
    assert_eq!(alike_from(None), (ALIKE, None));
    assert_eq!(alike_from(Some("30")), (30, None));
    assert_eq!(alike_from(Some(" 0 ")), (0, None));
    assert_eq!(alike_from(Some("OFF")), (0, None));
    for wrong in ["82", "-1", "many"] {
        let (alike, why) = alike_from(Some(wrong));
        assert!(alike == ALIKE && why.is_some_and(|why| why.contains("LARP_RR_RAW_ALIKE")), "{wrong}");
    }
    // Opt-in by default so thin/rough surfaces are not left un-denoised.
    assert_eq!(ALIKE, 0);
}

#[test]
fn rough_surfaces_keep_the_engines_own() {
    let Some(gpu) = Gpu::get() else { return };
    make_passes(&gpu.device).unwrap();
    let size = [32, 16];
    let samples = all_of(&gpu, size, HDR, &LIT.to_le_bytes());
    // The left half smooth (0.25), the right half rough (0.75).
    let surface = |i: u32| [0xff, 0x08, 0x80, if i % size[0] < size[0] / 2 { 0x40 } else { 0xc0 }];
    let surfaces: Vec<[u8; 4]> = (0..size[0] * size[1]).map(surface).collect();
    let surfaces = tex(&gpu, size, DXGI_FORMAT_R8G8B8A8_UNORM, &surfaces.iter().map(|t| &t[..]).collect::<Vec<_>>());
    let exposure = all_of(&gpu, [1, 1], DXGI_FORMAT_R32_FLOAT, &1f32.to_le_bytes());
    let scales = buffer(&gpu, &[1f32, 1.0].map(f32::to_le_bytes).concat());
    let mut frame = vec![0u8; 0x1a0];
    for (at, v) in [(0x190, 1f32), (0x90, 1.0), (0x74, 8.0)] {
        frame[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }
    let frame = buffer(&gpu, &frame);
    let rays = all_of(&gpu, size, WORDS, &RAY.to_le_bytes());
    for (rough, right_kept) in [(0.35, true), (0.9, false), (1.0, false)] {
        let outputs = [0, 1].map(|_| all_of(&gpu, size, WORDS, &UNTOUCHED.to_le_bytes()));
        let what = Energy {
            reads: [(&samples, HDR), (&rays, WORDS), (&surfaces, DXGI_FORMAT_R8G8B8A8_UNORM)],
            exposure: Some((&exposure, DXGI_FORMAT_R32_FLOAT)),
            writes: [(&outputs[0], WORDS), (&outputs[1], WORDS)],
            scales: va(&scales),
            frame: va(&frame),
            counted: None,
            size,
            half: false,
            finite: true,
            rough,
            alike: 0,
            rough_mean: false,
            traced: None,
        };
        gpu.run(|list| energy(&gpu.device, list, &what).unwrap());
        for got in outputs.each_ref().map(|t| words(&gpu, t, size)) {
            for (i, &word) in got.iter().enumerate() {
                let right = i as u32 % size[0] >= size[0] / 2;
                assert_eq!(word == UNTOUCHED, right && right_kept, "{rough} {i}: {word:08x}");
            }
        }
    }
    assert!(gpu.complaints().is_empty(), "{:?}", gpu.complaints());
}

#[test]
fn small_things_keep_the_engines_own() {
    let Some(gpu) = Gpu::get() else { return };
    make_passes(&gpu.device).unwrap();
    let size = [32, 16];
    let samples = all_of(&gpu, size, HDR, &LIT.to_le_bytes());
    // Smooth all over; a thin bar of two columns (14 and 15) faces elsewhere than the wall around it.
    let thin = |i: u32| (14..16).contains(&(i % size[0]));
    let surface = |i: u32| if thin(i) { [0x80, 0xff, 0x80, 0x40] } else { [0xff, 0x08, 0x80, 0x40] };
    let surfaces: Vec<[u8; 4]> = (0..size[0] * size[1]).map(surface).collect();
    let surfaces = tex(&gpu, size, DXGI_FORMAT_R8G8B8A8_UNORM, &surfaces.iter().map(|t| &t[..]).collect::<Vec<_>>());
    let exposure = all_of(&gpu, [1, 1], DXGI_FORMAT_R32_FLOAT, &1f32.to_le_bytes());
    let scales = buffer(&gpu, &[1f32, 1.0].map(f32::to_le_bytes).concat());
    let mut frame = vec![0u8; 0x1a0];
    for (at, v) in [(0x190, 1f32), (0x90, 1.0), (0x74, 8.0)] {
        frame[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }
    let frame = buffer(&gpu, &frame);
    let rays = all_of(&gpu, size, WORDS, &RAY.to_le_bytes());
    for (alike, thin_kept) in [(20, true), (0, false)] {
        let outputs = [0, 1].map(|_| all_of(&gpu, size, WORDS, &UNTOUCHED.to_le_bytes()));
        let what = Energy {
            reads: [(&samples, HDR), (&rays, WORDS), (&surfaces, DXGI_FORMAT_R8G8B8A8_UNORM)],
            exposure: Some((&exposure, DXGI_FORMAT_R32_FLOAT)),
            writes: [(&outputs[0], WORDS), (&outputs[1], WORDS)],
            scales: va(&scales),
            frame: va(&frame),
            counted: None,
            size,
            half: false,
            finite: true,
            rough: ROUGH,
            alike,
            rough_mean: false,
            traced: None,
        };
        gpu.run(|list| energy(&gpu.device, list, &what).unwrap());
        let got = words(&gpu, &outputs[0], size);
        for (i, &word) in got.iter().enumerate() {
            let i = i as u32;
            // (The wall's pixels right beside the bar have its edge's count, well over the least.)
            assert_eq!(word == UNTOUCHED, thin(i) && thin_kept, "{alike} {i}: {word:08x}");
        }
    }
    assert!(gpu.complaints().is_empty(), "{:?}", gpu.complaints());
}

#[test]
fn a_layer_is_written_where_it_has_samples() {
    let Some(gpu) = Gpu::get() else { return };
    make_passes(&gpu.device).unwrap();
    let size = [4, 1];
    let texel = |v: [u16; 3]| [v[0], v[1], v[2], 0].map(u16::to_le_bytes).concat();
    // One, one that is nobody's, one that is no number, and one again.
    let colours = [[0x3c00; 3], [0x3c00; 3], [0x7e00, 0x3c00, 0x3c00], [0x3c00; 3]].map(texel);
    let samples = tex(&gpu, size, DXGI_FORMAT_R16G16B16A16_FLOAT, &colours.each_ref().map(|c| &c[..]));
    let owners = [RAY, NONE, RAY, 0].map(u32::to_le_bytes);
    let owners = tex(&gpu, size, WORDS, &owners.each_ref().map(|c| &c[..]));
    let nothing = buffer(&gpu, &[0; 16]);
    for (groups, writes) in [(None, true), (Some([1, 1, 1]), true), (Some([1, 0, 1]), false)] {
        let outputs = [0, 1].map(|_| all_of(&gpu, size, WORDS, &UNTOUCHED.to_le_bytes()));
        let counted = groups.map(|g| counts(&gpu, g));
        let [a, b] = [0, 1].map(|i: usize| (&outputs[i], WORDS));
        let reads = [(&samples, DXGI_FORMAT_R16G16B16A16_FLOAT), (&owners, WORDS)];
        gpu.run(|list| layer(&gpu.device, list, reads, [a, b], size, counted.as_ref().map(va), va(&nothing)).unwrap());
        for t in &outputs {
            let got = words(&gpu, t, size);
            if writes {
                assert_eq!((got[0], got[1], got[2] & 0x7ff_ffff, got[3]), (ONE, UNTOUCHED, 0, ONE));
            } else {
                assert_eq!(got, [UNTOUCHED; 4]);
            }
        }
    }
    assert!(gpu.complaints().is_empty(), "{:?}", gpu.complaints());
}

/// A camera at nought that looks along the axes.
fn view() -> View {
    let mut words = [0f32; 512];
    for i in 0..4 {
        (words[5 * i], words[32 + 5 * i]) = (1.0, 1.0);
    }
    (words[16], words[21], words[27], words[30]) = (1.0, 1.0, -1.0, 0.1);
    let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    View::of(bytes[..super::rr::VIEW].try_into().unwrap()).unwrap()
}

/// The numbers are those of Tequila's own test of this program (`rrraw_distance_fill_rejects_bad_normals_and_maps_sky`).
#[test]
fn how_far_light_went_is_what_the_rays_say() {
    const FAR: DXGI_FORMAT = DXGI_FORMAT_R16_FLOAT;
    const FACING: DXGI_FORMAT = DXGI_FORMAT_R16G16B16A16_FLOAT;
    let Some(gpu) = Gpu::get() else { return };
    make_passes(&gpu.device).unwrap();
    let size = [7, 1];
    let hits = [0u16, 0x4000, 0, 0x4a00, 0, 0xbc00, 0].map(|h| [h, 0].map(u16::to_le_bytes).concat());
    let owners = [NONE, RAY, FILLED, RAY, NONE, RAY, RAY].map(u32::to_le_bytes);
    let up = [0u16, 0, 0x3c00, 0];
    let normals = [[0; 4], [0x3c00, 0, 0, 0], up, up, up, up, up].map(|n: [u16; 4]| n.map(u16::to_le_bytes).concat());
    let normals = tex(&gpu, size, FACING, &normals.each_ref().map(|n| &n[..]));
    let depth = all_of(&gpu, size, DXGI_FORMAT_R32_FLOAT, &0.01f32.to_le_bytes());
    let trace = [tex(&gpu, size, TRACED[0], &hits.each_ref().map(|n| &n[..])), tex(&gpu, size, TRACED[1], &owners.each_ref().map(|n| &n[..]))];
    held(&FRAMES).traces = vec![Kept { textures: trace, size, depth: 77, frame: 100 }];
    let camera = view();
    let does = |of: u32, camera: Option<&View>, jitter: [f32; 2], now: u64| {
        let out = all_of(&gpu, size, FAR, &0x1234u16.to_le_bytes());
        gpu.run(|l| distance(&gpu.device, l, (&normals, FACING), ((&depth, DXGI_FORMAT_R32_FLOAT), of), (&out, FAR), (camera, jitter), size, now).unwrap());
        texels::<2>(&gpu, &out, FAR, size).into_iter().map(u16::from_le_bytes).collect::<Vec<_>>()
    };
    let left = [0x1234; 7];
    // As the engine's own reflections go, nothing is done.
    GOES.store(false, Relaxed);
    assert_eq!(does(77, Some(&camera), [0.0; 2], 100), left);
    GOES.store(true, Relaxed);
    let known = does(77, Some(&camera), [0.0; 2], 101);
    let moved = does(77, Some(&camera), [0.4, 0.0], 101);
    let others = [does(78, Some(&camera), [0.0; 2], 101), does(77, None, [0.0; 2], 101), does(77, Some(&camera), [0.0; 2], 101 + FRESH)];
    // A ray of the path tracer's counts before the engine's, while it is this picture's.
    let ours = [0u32, 0, 0x4200, 26 << 16 | 0x4200, 0, 0, 0].map(u32::to_le_bytes);
    let ours = tex(&gpu, size, WORDS, &ours.each_ref().map(|n| &n[..]));
    held(&FRAMES).reflected = Some(Kept { textures: [ours.clone(), ours], size, depth: 77, frame: 100 });
    let traced = [101, 102].map(|now| does(77, Some(&camera), [0.0; 2], now));
    held(&FRAMES).reflected = None;
    GOES.store(false, Relaxed);
    held(&FRAMES).traces.clear();
    assert_eq!(known, [0x7bff, 0x4000, 0x4a00, 0x4a00, 0, 0x7bff, 0x7bff]);
    assert_eq!(traced, [vec![0x7bff, 0x4000, 0x4200, 0x4200, 0, 0x7bff, 0x7bff], known.clone()]);
    // Another camera than the picture's: only the sky is known.
    assert_eq!(moved, [0x7bff, 0, 0, 0, 0, 0, 0]);
    // Another picture's rays, no camera, too long ago: what the engine's filter left stays.
    assert!(others.iter().all(|o| *o == left), "{others:x?}");
    assert!(gpu.complaints().is_empty(), "{:?}", gpu.complaints());
}

#[test]
fn ray_tracing_off_keeps_raw_and_ray_reconstruction_inactive() {
    for (title, setting) in [(None, true), (Some("beer"), false)] {
        let (on, why) = wants_with_rays(wants(title, None, setting), || false);
        assert!(!on && why.is_some_and(|why| why.contains("ray tracing is off")));
        assert_eq!(wants_with_rays(wants(title, None, setting), || true), (true, None));
    }
    assert_eq!(wants_with_rays(wants(None, None, false), || panic!("not asked while it is not wanted")), (false, None));
    assert!(!rr::usable(true, true, false, || false));
    assert!(rr::usable(true, true, false, || true));
    assert!(!rr::usable(false, true, false, || panic!("not asked while it is not wanted")));
}
