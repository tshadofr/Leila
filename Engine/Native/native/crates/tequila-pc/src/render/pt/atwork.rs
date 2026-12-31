//! What the card has in its memory when the wind bends a tree: what the program was given, what it wrote, and what the builder of the ray
//! structure finds there later. (`atwork.bin`; read by `aw1.py`.)
use super::super::{Open, Pipe, Recorder, Says};
use crate::render::plan::Plan;
use crate::render::resources::What;
use crate::render::views::{SYSTEM, TITLE};
use crate::render::{files, sheet};
use crate::title::get;
use std::io::{BufWriter, Write};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Graphics::Direct3D12::*;

/// Dispatches of a frame that are looked at: the first with an item of so many corners.
const CALLS: usize = 24;
const CORNERS: u32 = 1000;
/// Bytes of one, on the card and in the file, and what the processor says of it in front.
const CARD: usize = 9216;
const SAID: usize = 1024;
const HEAD: usize = 32;
const ROW: usize = HEAD + CALLS * (SAID + CARD);
/// Where the parts of one are.
const ITEM: u64 = 0;
const LINK: u64 = 176;
const FLAG: u64 = 224;
const SHELTER: u64 = 304;
const MATRIX: u64 = 336;
const FIELD: u64 = 464;
const CLOCK: u64 = 1824;
const WROTE: u64 = 2048;
const BUILT: u64 = 3072;
const VOLUME: u64 = 4096;
/// What `pt_wind_look.hlsl` found.
const LOOK: u64 = 8192;
const LOOKED: u64 = 1024;
const SHAPE: u64 = 1024;
const PLACES: usize = 40;
// (A place comes round only when the card is through with it.)
const _: () = assert!(PLACES as u64 >= super::LATER);
const MOST: u64 = 6_000_000_000;

#[derive(Clone, Copy)]
struct Call {
    said: [u32; SAID / 4],
    output: u64,
    /// The builder is about to read it; it was copied for that.
    wanted: bool,
    done: bool,
}

struct Place {
    back: ID3D12Resource,
    /// What the program that looks writes into.
    found: ID3D12Resource,
    frame: u64,
    ms: u64,
    calls: Vec<Call>,
}

struct Work {
    root: ID3D12RootSignature,
    look: ID3D12PipelineState,
    /// From one view to the next in the heap.
    step: u64,
    places: Vec<Place>,
    file: BufWriter<std::fs::File>,
    left: u64,
    frame: u64,
    number: u32,
}
// SAFETY: buffers may be used from every thread; the lock gives them to one at a time.
unsafe impl Send for Work {}

static WORK: OnceLock<Option<Mutex<Work>>> = OnceLock::new();

impl Work {
    fn new(device: &ID3D12Device) -> Option<Self> {
        let file = std::fs::File::create(super::folder()?.join("atwork.bin")).ok()?;
        let code = include_bytes!("../../../shaders/pt/pt_wind_look.dxil").as_slice();
        // SAFETY: plain creations; the program has its root signature in it.
        let root: ID3D12RootSignature = unsafe { device.CreateRootSignature(0, code) }.ok()?;
        let look = super::compute(device, &root, code).map_err(|why| tracing::warn!("PT: {why}")).ok()?;
        // SAFETY: a plain question.
        let step = unsafe { device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) }.into();
        let place = || {
            let back = sheet::buffer(device, (CALLS * CARD) as u64, D3D12_HEAP_TYPE_READBACK).ok()?;
            let found = sheet::buffer(device, CALLS as u64 * LOOKED, D3D12_HEAP_TYPE_DEFAULT).ok()?;
            Some(Place { back, found, frame: 0, ms: 0, calls: Vec::new() })
        };
        let places = (0..PLACES).map(|_| place()).collect::<Option<Vec<_>>>()?;
        tracing::info!("PT: what the wind does to the trees on the card is written down (atwork.bin)");
        Some(Self { root, look, step, places, file: BufWriter::with_capacity(1 << 20, file), left: MOST, frame: 0, number: 0 })
    }

    /// The place of a frame, after what was in it is in the file.
    fn turn(&mut self, frame: u64) {
        (self.frame, self.number) = (frame, 0);
        let place = &mut self.places[frame as usize % PLACES];
        if place.frame != 0 && frame >= place.frame + super::LATER && !place.calls.is_empty() && self.left >= ROW as u64 {
            let mut at = std::ptr::null_mut();
            // SAFETY: a buffer of that many bytes, which the card wrote at least [`super::LATER`] frames ago.
            unsafe {
                if place.back.Map(0, None, Some(&mut at)).is_ok() {
                    let all = std::slice::from_raw_parts(at as *const u8, CALLS * CARD);
                    let row = row(place.frame, place.ms, &place.calls, all);
                    place.back.Unmap(0, Some(&D3D12_RANGE::default()));
                    self.left = if self.file.write_all(&row).is_ok() { self.left - ROW as u64 } else { 0 };
                }
            }
        }
        place.calls.clear();
        place.frame = frame;
        place.ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    }
}

fn row(frame: u64, ms: u64, calls: &[Call], card: &[u8]) -> Vec<u8> {
    let mut row = Vec::with_capacity(ROW);
    for word in [frame, ms, calls.len() as u64, 0] {
        row.extend(word.to_le_bytes());
    }
    for (call, card) in calls.iter().zip(card.chunks_exact(CARD)) {
        let mut said = call.said;
        said[15] = call.done.into();
        said.iter().for_each(|w| row.extend(w.to_le_bytes()));
        row.extend(card);
    }
    row.resize(ROW, 0);
    row
}

/// # Safety
/// An open list.
unsafe fn everything(list: &ID3D12GraphicsCommandList7) {
    let all = D3D12_GLOBAL_BARRIER {
        SyncBefore: D3D12_BARRIER_SYNC_ALL,
        SyncAfter: D3D12_BARRIER_SYNC_ALL,
        AccessBefore: D3D12_BARRIER_ACCESS_COMMON,
        AccessAfter: D3D12_BARRIER_ACCESS_COMMON,
    };
    let group = D3D12_BARRIER_GROUP { Type: D3D12_BARRIER_TYPE_GLOBAL, NumBarriers: 1, Anonymous: D3D12_BARRIER_GROUP_0 { pGlobalBarriers: &all } };
    // SAFETY: the caller's; the barrier lives for the call.
    unsafe { list.Barrier(&[group]) };
}

/// Copies title memory as the card has it. Whether it is there.
///
/// # Safety
/// An open list; room for it.
unsafe fn copies(rec: &Recorder, list: &ID3D12GraphicsCommandList7, back: &ID3D12Resource, to: u64, at: u64, bytes: u64) -> bool {
    let Some((buffer, from)) = (at != 0).then(|| rec.r.space.place_of_any(at)).flatten() else { return false };
    // SAFETY: a live buffer of the title's memory; not more than is in it.
    unsafe {
        let bytes = bytes.min(buffer.GetDesc().Width.saturating_sub(from)) & !3;
        if bytes != 0 {
            list.CopyBufferRegion(back, to, buffer, from, bytes);
        }
        bytes != 0
    }
}

/// What the processor has of the curve and of the record that takes the wind away, from the 80th word of what is said on: the curve's record (8), its
/// slot, the slot the program was shown and the state of the first ([`Views::pt_state`]), where its texture lies (2); then the two words of the draws'
/// table, where the record lies (2) and it (12); from the 128th on the first bytes of the curve's texture.
///
/// # Safety
/// As [`behind`].
unsafe fn known(rec: &mut Recorder, pipe: Pipe, shown: u32, table_at: u32, said: &mut [u32; SAID / 4]) {
    let two = |v: u64| [v as u32, (v >> 32) as u32];
    let bytes = |rec: &Recorder, at: u64, to: &mut [u32]| {
        let mut b = vec![0u8; to.len() * 4];
        if at != 0 && super::sway::copied(&rec.r.space, at, &mut b) {
            to.iter_mut().zip(b.chunks_exact(4)).for_each(|(to, b)| *to = u32::from_le_bytes(b.try_into().expect("four")));
        }
    };
    // SAFETY: the caller's; records of the engine's, the tables' buffer inside its mapping.
    unsafe {
        if let Some(record) = rec.record_at(pipe, 1, 4) {
            said[80..88].copy_from_slice(&get::<[u32; 8]>(record as usize));
            if let Some(place) = rec.persistent(record) {
                let slot = rec.r.views.of(place);
                said[88] = slot;
                said[90..94].copy_from_slice(&rec.r.views.pt_state(slot));
            }
        }
        said[89] = shown;
        let at = match rec.says(pipe, 1, 4) {
            Some(Says::Shader { resource, .. }) => resource.what().map_or(0, |w| if let What::Texture { address, .. } = w { address } else { 0 }),
            Some(Says::Placed { desc, .. }) => rec.r.space.title_address(u64::from(desc[10]) | u64::from(desc[11]) << 32),
            _ => 0,
        };
        said[94..96].copy_from_slice(&two(at));
        if !files::is_handle(at) {
            bytes(rec, at, &mut said[128..256]);
        }
        let tables = &rec.r.views.tables;
        if u64::from(table_at) + 8 <= tables.bytes {
            let words = get::<[u32; 2]>(tables.cpu + table_at as usize);
            said[96..98].copy_from_slice(&words);
            let place = words[1] & 0xfff_ffff;
            if words[1] >> 31 == 0 && place < TITLE {
                let record = get::<u64>(rec.r.engine.views) + 32 * u64::from(place);
                let at = rec.r.views.own_bytes_shown(record).map_or(0, |b| b.0);
                said[98..100].copy_from_slice(&two(at));
                bytes(rec, at, &mut said[100..112]);
            }
        }
    }
}

/// Behind a dispatch of the wind's, in its list.
///
/// # Safety
/// As [`Recorder::says`], with the tables of that dispatch.
pub(in crate::render) unsafe fn behind(rec: &mut Recorder, pipe: Pipe, plan: &Plan, list: &ID3D12GraphicsCommandList7) {
    if rec.hashes()[0] != Some(super::sway::HASH) {
        return;
    }
    let Some(work) = WORK.get_or_init(|| Work::new(&rec.r.device).map(Mutex::new)) else { return };
    let mut work = work.lock().unwrap_or_else(|e| e.into_inner());
    let w = &mut *work;
    let frame = rec.r.space.frames().max(1);
    if w.frame != frame {
        w.turn(frame);
    }
    let number = w.number;
    w.number += 1;
    let place = &mut w.places[frame as usize % PLACES];
    if w.left < ROW as u64 || place.calls.len() >= CALLS {
        return;
    }
    let Some(item) = rec.open.as_ref().and_then(|open: &Open| super::sway::largest(open, CORNERS)) else { return };
    // SAFETY: the caller's.
    let shown = |rec: &mut Recorder, table, entry| unsafe { rec.bytes_at(pipe, table, entry) }.unwrap_or_default().0;
    let (field, clock, shelter, matrices) = (shown(rec, 0, 6), shown(rec, 0, 12), shown(rec, 0, 18), shown(rec, 1, 2));
    let mut word = [0; 4];
    super::sway::copied(&rec.r.space, item.item + 168, &mut word);
    let instance = f32::from_le_bytes(word) as u32;
    let matrix = matrices + u64::from(instance) * 128;
    let base = (place.calls.len() * CARD) as u64;
    let mut there = 0u32;
    // SAFETY: the caller's list; all parts have their room.
    unsafe {
        everything(list);
        let parts = [
            (ITEM, item.item, 176),
            (LINK, item.link, 48),
            (FLAG, item.flag, 76),
            (SHELTER, shelter, 24),
            (MATRIX, matrix, 128),
            (FIELD, field, 1360),
            (CLOCK, if clock == 0 { 0 } else { clock + 1544 }, 8),
            (WROTE, item.output, SHAPE),
        ];
        for (i, (to, at, bytes)) in parts.into_iter().enumerate() {
            there |= u32::from(copies(rec, list, &place.back, base + to, at, bytes)) << i;
        }
    }
    // The wind around that tree, in the volume it is read from.
    let mut texture = [0u32; 2];
    let (mut m, mut f) = ([0u8; 128], [0u8; 1360]);
    if super::sway::copied(&rec.r.space, matrix, &mut m) && super::sway::copied(&rec.r.space, field, &mut f) {
        let real = |b: &[u8], at: usize| f32::from_le_bytes(b[at..at + 4].try_into().expect("four"));
        // SAFETY: the caller's.
        let tex = match unsafe { rec.says(pipe, 0, 41) } {
            Some(Says::Shader { resource, .. }) => rec.r.textures.get(resource.object),
            _ => None,
        };
        if let Some(tex) = tex.filter(|t| rec.tracker.at_home(t.id)) {
            // SAFETY: a plain question about a live resource.
            let d = unsafe { tex.resource.GetDesc() };
            if d.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D && [d.Width as u32, d.Height, d.DepthOrArraySize.into()] == [64; 3] {
                let corner = [0, 1, 2].map(|i| {
                    let at = real(&m, [12, 28, 44][i]) + if i == 2 { 6.0 } else { 0.0 };
                    let u = real(&f, 540) * real(&f, 524 + 4 * i) * (at - real(&f, 488 + 4 * i));
                    (u * 64.0 - 2.0).clamp(0.0, 60.0) as u32
                });
                texture = [tex.id, corner[0] | corner[1] << 8 | corner[2] << 16];
                let layout = D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                    Offset: base + VOLUME,
                    Footprint: D3D12_SUBRESOURCE_FOOTPRINT { Format: d.Format, Width: 4, Height: 4, Depth: 4, RowPitch: 256 },
                };
                // SAFETY: the copy borrows both resources for the call; the texture is kept by the list, whose program was shown it; the part has its room.
                unsafe {
                    let end = |resource: &ID3D12Resource, kind, anonymous| D3D12_TEXTURE_COPY_LOCATION { pResource: std::mem::transmute_copy(resource), Type: kind, Anonymous: anonymous };
                    let to = end(&place.back, D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT, D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: layout });
                    let from = end(&tex.resource, D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX, D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 });
                    let [x, y, z] = corner;
                    let part = D3D12_BOX { left: x, top: y, front: z, right: x + 4, bottom: y + 4, back: z + 4 };
                    list.CopyTextureRegion(&to, 0, 0, 0, &from, Some(&part));
                }
                there |= 1 << 8;
            }
        }
    }
    // The curve and the record that takes the wind away, through the very views and the sampler the program had.
    let views = plan.stages.iter().flat_map(|s| &s.srvs).find_map(|run| run.views.iter().find(|(_, v)| (v.slot, v.entry) == (1, 4)).map(|(at, _)| (run.param, *at)));
    let curve = views.map_or(0, |(param, at)| rec.sets[1].values[param as usize] + u64::from(at) * w.step);
    let sampler = plan.stages.iter().flat_map(|s| &s.samplers).next().map_or(0, |s| s.first);
    let table_at = (item.words[1 + 4] >> 5) << 2;
    let mut said = [0u32; SAID / 4];
    if curve != 0 {
        let handle = |ptr| D3D12_GPU_DESCRIPTOR_HANDLE { ptr };
        let from = place.calls.len() as u64 * LOOKED;
        // SAFETY: the caller's list, whose heaps are the views' own; views the dispatch before was given; both buffers have the room.
        unsafe {
            everything(list);
            list.SetComputeRootSignature(&w.root);
            list.SetPipelineState(&w.look);
            list.SetComputeRoot32BitConstants(0, 2, [from as u32, table_at].as_ptr().cast(), 0);
            list.SetComputeRootDescriptorTable(1, handle(curve));
            list.SetComputeRootDescriptorTable(2, rec.r.views.card(SYSTEM));
            list.SetComputeRootDescriptorTable(3, rec.r.views.sampler_card(sampler));
            list.SetComputeRootUnorderedAccessView(4, place.found.GetGPUVirtualAddress());
            list.Dispatch(1, 1, 1);
            everything(list);
            list.CopyBufferRegion(&place.back, base + LOOK, &place.found, from, LOOKED);
        }
        // (What comes next sets everything anew.)
        rec.state = 0;
        rec.sets[1].anew(0);
        there |= 1 << 9;
    }
    // SAFETY: the caller's list.
    unsafe { everything(list) };
    let two = |v: u64| [v as u32, (v >> 32) as u32];
    let slot = curve.wrapping_sub(rec.r.views.card(0).ptr) / w.step.max(1);
    // SAFETY: the caller's.
    unsafe { known(rec, pipe, slot as u32, table_at, &mut said) };
    said[16..80].copy_from_slice(&item.words);
    said[112] = sampler;
    let words = [number, instance].into_iter().chain(two(item.item)).chain(two(item.output)).chain(two(matrix)).chain([item.corners, there]).chain(texture);
    said.iter_mut().zip(words).for_each(|(to, word)| *to = word);
    place.calls.push(Call { said, output: item.output, wanted: false, done: false });
}

/// A structure is brought up to date with the corners at this title address.
pub(in crate::render) fn wants(frame: u64, corners: u64) {
    let Some(Some(work)) = WORK.get() else { return };
    let mut w = work.lock().unwrap_or_else(|e| e.into_inner());
    let place = &mut w.places[frame as usize % PLACES];
    if place.frame == frame {
        place.calls.iter_mut().filter(|c| c.output == corners && !c.done).for_each(|c| c.wanted = true);
    }
}

/// In front of the builds, in their list: what those will read.
///
/// # Safety
/// An open list.
pub(in crate::render) unsafe fn before_builds(rec: &Recorder, list: &ID3D12GraphicsCommandList7) {
    let Some(Some(work)) = WORK.get() else { return };
    let mut w = work.lock().unwrap_or_else(|e| e.into_inner());
    let frame = rec.r.space.frames().max(1);
    let Place { back, frame: of, calls, .. } = &mut w.places[frame as usize % PLACES];
    if *of != frame || !calls.iter().any(|c| c.wanted) {
        return;
    }
    // SAFETY: the caller's list; each part has its room.
    unsafe {
        everything(list);
        for (i, call) in calls.iter_mut().enumerate().filter(|(_, c)| c.wanted) {
            call.wanted = false;
            call.done = copies(rec, list, back, (i * CARD) as u64 + BUILT, call.output, SHAPE);
        }
        everything(list);
    }
}

#[test]
fn a_row_has_every_call_in_its_place() {
    let mut card = vec![0u8; CALLS * CARD];
    (card[WROTE as usize], card[CARD + BUILT as usize]) = (7, 9);
    let call = |number: u32, done| {
        let mut said = [0; SAID / 4];
        said[0] = number;
        Call { said, done, output: 0, wanted: false }
    };
    let row = row(5, 6, &[call(3, false), call(4, true)], &card);
    assert_eq!((row.len(), row[0], row[8], row[16]), (ROW, 5, 6, 2));
    let second = HEAD + SAID + CARD;
    assert_eq!((row[HEAD], row[HEAD + 60], row[HEAD + SAID + WROTE as usize]), (3, 0, 7));
    assert_eq!((row[second], row[second + 60], row[second + SAID + BUILT as usize]), (4, 1, 9));
    assert!(row[second + SAID + CARD..].iter().all(|&b| b == 0));
}

/// The curve texel by texel and through a sampler, and the words of the record the tables name.
#[test]
fn the_look_finds_the_curve_and_the_record() {
    use crate::render::{files::Files, space::Space, textures::Textures, views::{Mapped, Views}};
    use windows::Win32::Graphics::Dxgi::Common::*;
    let Some(gpu) = crate::render::testgpu::Gpu::get() else { return };
    let d = &gpu.device;
    let space = std::sync::Arc::new(Space::new(d).expect("space"));
    let tables = std::sync::Arc::new(Mapped::new(d, crate::render::views::WORDS + 65536).expect("tables"));
    let v = Views::new(d, space, std::sync::Arc::new(Textures::new(d).expect("textures")), tables.clone(), Files::new(d).expect("the books")).expect("views");
    let code = include_bytes!("../../../shaders/pt/pt_wind_look.dxil").as_slice();
    // The table at byte 256 names view 61 twice, which shows the tables' first 1024 bytes: from byte 4 on for the rule.
    [(64, 61), (65, 61 | 1 << 28), (1, 0x3f80_0000), (11, 1)].into_iter().for_each(|(at, word)| tables.put(at, word));
    // SAFETY: a program of ours with its own signature; heaps, views and memory that live until the lists have run.
    unsafe {
        let mut curve: Option<ID3D12Resource> = None;
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE1D,
            Width: 64,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_R32G32_FLOAT,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        };
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
        d.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COMMON, None, &mut curve).expect("a curve");
        let curve = curve.expect("a curve");
        for i in 0..64u32 {
            tables.put(1024 + 2 * i, (i as f32).to_bits());
            tables.put(1025 + 2 * i, 5f32.to_bits());
        }
        d.CreateShaderResourceView(&curve, None, v.place(60));
        let raw = D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: DXGI_FORMAT_R32_TYPELESS,
            ViewDimension: D3D12_SRV_DIMENSION_BUFFER,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Buffer: D3D12_BUFFER_SRV { NumElements: 256, Flags: D3D12_BUFFER_SRV_FLAG_RAW, ..Default::default() } },
        };
        d.CreateShaderResourceView(&tables.resource, Some(&raw), v.place(61));
        let sampler = D3D12_SAMPLER_DESC {
            Filter: D3D12_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressV: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressW: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            MaxLOD: f32::MAX,
            ..Default::default()
        };
        d.CreateSampler(&sampler, v.heaps()[1].as_ref().expect("samplers").GetCPUDescriptorHandleForHeapStart());
        let root: ID3D12RootSignature = d.CreateRootSignature(0, code).expect("a signature");
        let look = super::compute(d, &root, code).expect("a pipeline");
        let found = sheet::buffer(d, 2 * LOOKED, D3D12_HEAP_TYPE_DEFAULT).expect("a buffer");
        gpu.run(|l| {
            let end = |resource: &ID3D12Resource, kind, anonymous| D3D12_TEXTURE_COPY_LOCATION { pResource: std::mem::transmute_copy(resource), Type: kind, Anonymous: anonymous };
            let rows = D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                Offset: 4096,
                Footprint: D3D12_SUBRESOURCE_FOOTPRINT { Format: desc.Format, Width: 64, Height: 1, Depth: 1, RowPitch: 512 },
            };
            let from = end(&tables.resource, D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT, D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: rows });
            let to = end(&curve, D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX, D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 });
            l.CopyTextureRegion(&to, 0, 0, 0, &from, None);
        });
        gpu.run(|l| {
            l.SetDescriptorHeaps(&v.heaps());
            l.SetComputeRootSignature(&root);
            l.SetPipelineState(&look);
            l.SetComputeRoot32BitConstants(0, 2, [LOOKED as u32, 256u32].as_ptr().cast(), 0);
            l.SetComputeRootDescriptorTable(1, v.card(60));
            l.SetComputeRootDescriptorTable(2, v.card(SYSTEM));
            l.SetComputeRootDescriptorTable(3, v.sampler_card(0));
            l.SetComputeRootUnorderedAccessView(4, found.GetGPUVirtualAddress());
            l.Dispatch(1, 1, 1);
        });
        let bytes = gpu.read_buffer(&found, LOOKED, LOOKED);
        let word = |n: usize| u32::from_le_bytes(bytes[4 * n..4 * n + 4].try_into().expect("four"));
        assert_eq!([word(0), word(1), word(2), word(3)], [64, 1, 61, 61 | 1 << 28], "the curve's size and the table's words");
        assert_eq!((word(4), word(14), word(16)), (0x3f80_0000, 1, 1024), "the rule from byte 4 on: its first word and the one at 40, and the branches' bytes");
        assert_eq!((f32::from_bits(word(32 + 2 * 3)), f32::from_bits(word(33))), (6.5, 5.0), "through the sampler");
        assert_eq!((f32::from_bits(word(96 + 2 * 9)), f32::from_bits(word(97 + 2 * 63))), (9.0, 5.0), "texel by texel");
    }
}
