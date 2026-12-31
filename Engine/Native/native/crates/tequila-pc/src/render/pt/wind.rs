//! The wind the title's trees sway in, frame after frame, for whoever looks for a tree that stands still for one of them: which volumes the program
//! that sways them ([`super::sway::HASH`]) is shown, what is in them on the card, and the wind's constants, as the processor and as the card have
//! them. Written to `wind.bin` only while the recorder of the path tracer is on ([`super::written_down`]).
//!
//! What the card has is copied behind the [`BEHIND`]th of those calls: a wait of ours in front of the first ones could hide that one of the title's
//! is missing. A row is [`ROW`] bytes. Eight u64: the frame, ms since 1970, the frames the programs of [`SIM`] ran in last, which of the copies below
//! are there (a bit each: the constants, then the volumes), the clock of the leaves ([`CLOCK`]) at the last of those calls, and at how many of them
//! it was not the first one's. For each of [`SHOWN`] four u32: the texture's number (0: none of ours), whether it is
//! at home, its format, its size (10 bits each). The constants ([`WORDS`] bytes of both views) of the processor, then of the card. Then of each
//! volume of [`COPIED`] every fourth texel each way, in [`PART`] bytes. Last, of each buffer of [`BUFFERS`] at the first call: its address, how long
//! it is, and its first [`START`] bytes, of the processor.
use std::io::{BufWriter, Write};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;

use super::super::{Pipe, Recorder, Says};
use crate::render::sheet;

/// Copy the wind along, make it over for the path tracer's view, and calm it: what writes the volumes last.
const SIM: [u64; 3] = [0x5bb23d336331db1d, 0x00167d58cc5a78d7, 0xfa0c0819dc86ca60];
/// The entries of the program's first table with volumes: of this frame the wind around, the far one, the second one, the made-over one and what
/// is in its way; of the last frame the first four.
/// (Table and entry; behind them the program's flat textures.)
const SHOWN: [(u8, u32); 13] = [(0, 28), (0, 34), (0, 35), (0, 41), (0, 26), (0, 31), (0, 25), (0, 38), (0, 29), (0, 27), (0, 39), (0, 40), (1, 4)];
/// Its buffers t0 to t7.
const BUFFERS: [(u8, u32); 8] = [(0, 22), (0, 8), (0, 16), (0, 14), (1, 2), (0, 18), (0, 5), (0, 24)];
const START: usize = 1024;
/// Where the clock of this frame and the last one is in the second constants.
const CLOCK: u64 = 1544;
const COPIED: usize = 4;
const BEHIND: u32 = 64;
const WORDS: [u64; 2] = [2048, 2048];
const BOTH: u64 = WORDS[0] + WORDS[1];
const PART: usize = 16 * 16 * 16 * 8;
const HEAD: usize = 64 + 16 * SHOWN.len();
const ROW: usize = HEAD + 2 * BOTH as usize + COPIED * PART + BUFFERS.len() * (16 + START);
/// A volume of 64 texels each way, 8 bytes each, and the places of all in a buffer.
const VOLUME: u64 = 64 * 64 * 64 * 8;
const PLACES: usize = 40;
// (A place comes round only when the card is through with it.)
const _: () = assert!(PLACES as u64 >= super::LATER);
const MOST: u64 = 8_000_000_000;

#[derive(Clone, Copy, Default)]
struct Volume {
    layout: D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
    /// Bytes of a texel; 0: it was not copied.
    texel: usize,
}

struct Place {
    back: ID3D12Resource,
    row: Vec<u8>,
    starts: Vec<u8>,
    frame: u64,
    volumes: [Volume; COPIED],
}

struct Wind {
    places: Vec<Place>,
    file: BufWriter<std::fs::File>,
    left: u64,
    ran: [u64; 3],
    frame: u64,
    calls: u32,
    now: Vec<u8>,
    starts: Vec<u8>,
    clock: [u64; 2],
    others: u64,
}
// SAFETY: buffers may be used from every thread; the lock gives them to one at a time.
unsafe impl Send for Wind {}

impl Wind {
    fn new(device: &ID3D12Device) -> Option<Self> {
        let file = std::fs::File::create(super::folder()?.join("wind.bin")).ok()?;
        let place = || {
            let back = sheet::buffer(device, BOTH.next_multiple_of(512) + COPIED as u64 * VOLUME, D3D12_HEAP_TYPE_READBACK).ok()?;
            Some(Place { back, row: Vec::new(), starts: Vec::new(), frame: 0, volumes: Default::default() })
        };
        let places = (0..PLACES).map(|_| place()).collect::<Option<Vec<_>>>()?;
        tracing::info!("PT: the wind in the trees is written down (wind.bin)");
        Some(Self { places, file: BufWriter::with_capacity(1 << 20, file), left: MOST, ran: [0; 3], frame: 0, calls: 0, now: Vec::new(), starts: Vec::new(), clock: [0; 2], others: 0 })
    }
}

/// Every fourth texel each way of a volume that lies in `from` as `v` says.
fn thinned(from: &[u8], v: &Volume, to: &mut [u8]) {
    let f = &v.layout.Footprint;
    let mut to = to.chunks_exact_mut(v.texel);
    for z in (0..f.Depth).step_by(4) {
        for y in (0..f.Height).step_by(4) {
            for x in (0..f.Width).step_by(4) {
                let at = v.layout.Offset as usize + (z * f.Height + y) as usize * f.RowPitch as usize + x as usize * v.texel;
                let (Some(to), Some(from)) = (to.next(), from.get(at..at + v.texel)) else { return };
                to.copy_from_slice(from);
            }
        }
    }
}

/// Behind a dispatch, in its list.
///
/// # Safety
/// As [`Recorder::says`], with the tables of that dispatch.
pub(in crate::render) unsafe fn behind(rec: &mut Recorder, pipe: Pipe, list: &ID3D12GraphicsCommandList7) {
    static WIND: OnceLock<Option<Mutex<Wind>>> = OnceLock::new();
    let Some(hash) = rec.hashes()[0].filter(|h| *h == super::sway::HASH || SIM.contains(h)) else { return };
    let Some(wind) = WIND.get_or_init(|| Wind::new(&rec.r.device).map(Mutex::new)) else { return };
    let mut wind = wind.lock().unwrap_or_else(|e| e.into_inner());
    let w = &mut *wind;
    let frame = rec.r.space.frames().max(1);
    if let Some(i) = SIM.iter().position(|h| *h == hash) {
        w.ran[i] = frame;
        return;
    }
    if w.frame != frame {
        (w.frame, w.calls) = (frame, 0);
    }
    w.calls += 1;
    if w.left < ROW as u64 || w.calls > BEHIND {
        return;
    }
    // SAFETY: the caller's.
    let constants = [6, 12].map(|entry| unsafe { rec.bytes_at(pipe, 0, entry) });
    let mut clock = [0; 8];
    if let Some((at, _)) = constants[1].filter(|c| c.1 >= CLOCK + 8) {
        super::sway::copied(&rec.r.space, at + CLOCK, &mut clock);
    }
    w.clock[1] = u64::from_le_bytes(clock);
    if w.calls == 1 {
        (w.clock[0], w.others) = (w.clock[1], 0);
        w.starts.clear();
        for (table, entry) in BUFFERS {
            // SAFETY: the caller's.
            let (at, bytes) = unsafe { rec.bytes_at(pipe, table, entry) }.unwrap_or_default();
            let mut start = [0; START];
            super::sway::copied(&rec.r.space, at, &mut start[..bytes.min(START as u64) as usize]);
            w.starts.extend([at, bytes].iter().flat_map(|v| v.to_le_bytes()));
            w.starts.extend(start);
        }
        w.now = vec![0; BOTH as usize];
        let mut to = w.now.as_mut_slice();
        for (there, most) in constants.into_iter().zip(WORDS) {
            let (part, rest) = to.split_at_mut(most as usize);
            if let Some((at, bytes)) = there {
                // SAFETY: that much room; the engine's constants of this frame.
                unsafe { rec.r.space.read(at, part.as_mut_ptr(), bytes.min(most)) };
            }
            to = rest;
        }
        return;
    }
    w.others += u64::from(w.clock[0] != w.clock[1]);
    if w.calls != BEHIND {
        return;
    }
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    let mut row = Vec::with_capacity(ROW);
    let mut there = 0u64;
    let mut volumes = [Volume::default(); COPIED];
    let n = frame as usize % PLACES;
    let place = &mut w.places[n];
    if place.frame != 0 && frame >= place.frame + super::LATER {
        let mut at = std::ptr::null_mut();
        // SAFETY: a buffer of that many bytes, which the card wrote at least [`super::LATER`] frames ago.
        unsafe {
            if place.back.Map(0, None, Some(&mut at)).is_ok() {
                let all = std::slice::from_raw_parts(at as *const u8, (BOTH.next_multiple_of(512) + COPIED as u64 * VOLUME) as usize);
                let old = &mut place.row;
                old.extend_from_slice(&all[..BOTH as usize]);
                for v in &place.volumes {
                    let start = old.len();
                    old.resize(start + PART, 0);
                    if v.texel != 0 {
                        thinned(all, v, &mut old[start..]);
                    }
                }
                old.extend_from_slice(&place.starts);
                place.back.Unmap(0, Some(&D3D12_RANGE::default()));
                if w.file.write_all(old).is_err() {
                    w.left = 0;
                    return;
                }
                w.left -= ROW as u64;
            }
        }
    }
    let everything = || {
        let all = D3D12_GLOBAL_BARRIER {
            SyncBefore: D3D12_BARRIER_SYNC_ALL,
            SyncAfter: D3D12_BARRIER_SYNC_ALL,
            AccessBefore: D3D12_BARRIER_ACCESS_COMMON,
            AccessAfter: D3D12_BARRIER_ACCESS_COMMON,
        };
        let group = D3D12_BARRIER_GROUP { Type: D3D12_BARRIER_TYPE_GLOBAL, NumBarriers: 1, Anonymous: D3D12_BARRIER_GROUP_0 { pGlobalBarriers: &all } };
        // SAFETY: an open list; the barrier lives for the call.
        unsafe { list.Barrier(&[group]) };
    };
    everything();
    let mut shown = Vec::with_capacity(16 * SHOWN.len());
    for (i, &(table, entry)) in SHOWN.iter().enumerate() {
        // SAFETY: the caller's.
        let tex = match unsafe { rec.says(pipe, table, entry) } {
            Some(Says::Shader { resource, .. }) => rec.r.textures.get(resource.object),
            _ => None,
        };
        let Some(tex) = tex else {
            shown.extend([0; 16]);
            continue;
        };
        let home = rec.tracker.at_home(tex.id);
        // SAFETY: plain questions about a live resource.
        let d = unsafe { tex.resource.GetDesc() };
        let size = d.Width as u32 | d.Height << 10 | u32::from(d.DepthOrArraySize) << 20;
        shown.extend([tex.id, home.into(), d.Format.0 as u32, size].iter().flat_map(|v| v.to_le_bytes()));
        if i >= COPIED || !home || d.Dimension != D3D12_RESOURCE_DIMENSION_TEXTURE3D {
            continue;
        }
        let (mut layout, mut line, mut total) = (D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default(), 0u64, 0u64);
        let from = BOTH.next_multiple_of(512) + i as u64 * VOLUME;
        // SAFETY: the copy borrows both resources for the call; the texture is kept by the list, whose program was shown it; the part has its room.
        unsafe {
            rec.r.device.GetCopyableFootprints(&d, 0, 1, from, Some(&mut layout), None, Some(&mut line), Some(&mut total));
            let texel = (line / d.Width) as usize;
            if total > VOLUME || texel == 0 || texel > 8 {
                continue;
            }
            let end = |resource: &ID3D12Resource, kind, anonymous| D3D12_TEXTURE_COPY_LOCATION { pResource: std::mem::transmute_copy(resource), Type: kind, Anonymous: anonymous };
            let to = end(&place.back, D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT, D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: layout });
            let from = end(&tex.resource, D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX, D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 });
            list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
            volumes[i] = Volume { layout, texel };
        }
        there |= 2 << i;
    }
    let mut to = 0;
    for (shown, most) in constants.into_iter().zip(WORDS) {
        if let Some((at, bytes)) = shown
            && let Some((buffer, from)) = rec.r.space.place_of_any(at)
        {
            // SAFETY: a live buffer of the title's memory; not more than is in it.
            unsafe {
                let bytes = bytes.min(most).min(buffer.GetDesc().Width.saturating_sub(from)) & !3;
                if bytes != 0 {
                    list.CopyBufferRegion(&place.back, to, buffer, from, bytes);
                    there |= 1;
                }
            }
        }
        to += most;
    }
    everything();
    for word in [frame, ms, w.ran[0], w.ran[1], w.ran[2], there, w.clock[1], w.others] {
        row.extend(word.to_le_bytes());
    }
    row.extend(shown);
    row.extend(&w.now);
    (place.row, place.frame, place.volumes) = (row, frame, volumes);
    place.starts.clone_from(&w.starts);
}

#[test]
fn every_fourth_texel() {
    let mut layout = D3D12_PLACED_SUBRESOURCE_FOOTPRINT { Offset: 512, ..Default::default() };
    (layout.Footprint.Width, layout.Footprint.Height, layout.Footprint.Depth, layout.Footprint.RowPitch) = (8, 8, 8, 256);
    let v = Volume { layout, texel: 8 };
    let mut from = vec![0u8; 512 + 8 * 8 * 256];
    for (n, (z, y, x)) in [(0, 0, 0), (0, 0, 4), (0, 4, 0), (0, 4, 4), (4, 0, 0), (4, 0, 4), (4, 4, 0), (4, 4, 4)].into_iter().enumerate() {
        from[512 + (z * 8 + y) * 256 + x * 8] = n as u8 + 1;
    }
    let mut to = vec![0; PART];
    thinned(&from, &v, &mut to);
    assert_eq!(to.chunks_exact(8).take(9).map(|t| t[0]).collect::<Vec<_>>(), [1, 2, 3, 4, 5, 6, 7, 8, 0]);
}