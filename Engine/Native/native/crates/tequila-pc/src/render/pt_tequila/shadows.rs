//! The sun's shadow of the whole picture, frame after frame, for whoever looks for one that flickers: the title's own, ours, and the depth. Written to
//! `shadows.bin` only while the recorder of the path tracer is on (`written_down`). The file is a ring: the last [`MOST`] frames stay.
//! A frame there: [`HEAD`] bytes with its number, ms since 1970, its place in the row of all (u64 each), width, height (u32 each) and the camera
//! (f32: three rays, three of the depth, the size's inverse, the jitter, the eye; then the direction to the sun); the title's bytes, ours, and the
//! depth as 16 bits ([`short`]).
use super::gpu::fits;
use crate::render::{recorder::pt, sheet};
use std::{
    io::{Seek, SeekFrom, Write},
    sync::{
        OnceLock,
        atomic::{AtomicU64, Ordering::Relaxed},
        mpsc::{SyncSender, sync_channel},
    },
};
use windows::Win32::Graphics::{Direct3D12::*, Dxgi::Common::{DXGI_FORMAT_R8_UNORM, DXGI_FORMAT_R32_TYPELESS}};

/// Some five minutes at 31 frames a second, 79 GB at 2288 x 960.
const MOST: u64 = 9_000;
const HEAD: usize = 128;
pub(super) type Camera = [f32; 22];

pub(super) struct Picture {
    back: ID3D12Resource,
    size: [u32; 2],
    /// The frame that was copied and when, until it is handed on.
    of: Option<([u64; 2], Camera)>,
}
struct Frame {
    of: [u64; 2],
    camera: Camera,
    size: [u32; 2],
    rows: Vec<u8>,
}

/// Bytes of a pixel in the three pictures.
const DEEP: [u32; 3] = [1, 1, 4];

fn pitch(width: u32, picture: usize) -> u32 {
    (width * DEEP[picture]).next_multiple_of(D3D12_TEXTURE_DATA_PITCH_ALIGNMENT)
}
/// Where each picture begins, and the end.
fn places([width, height]: [u32; 2]) -> [u64; 4] {
    let mut at = [0; 4];
    for i in 0..3 {
        let bytes = u64::from(pitch(width, i)) * u64::from(height);
        at[i + 1] = (at[i] + bytes).next_multiple_of(D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT.into());
    }
    at
}
/// A depth from 2^-15 to 1 with twelve bits behind the comma: `f32::from_bits((short + (112 << 12)) << 11)`.
fn short(depth: f32) -> u16 {
    (depth.max(0.0).to_bits() >> 11).saturating_sub(112 << 12).min(65535) as u16
}

impl Picture {
    pub(super) fn new(device: &ID3D12Device, size: [u32; 2]) -> Result<Self, String> {
        Ok(Self { back: sheet::buffer(device, places(size)[3], D3D12_HEAP_TYPE_READBACK)?, size, of: None })
    }
    /// The title's shadow, ours (both R8) and the depth (32 bits) are at home in the list.
    pub(super) fn copy(&mut self, list: &ID3D12GraphicsCommandList7, pictures: [&ID3D12Resource; 3], frame: u64, camera: Camera) {
        if pictures.iter().any(|p| !fits(p, self.size)) {
            return;
        }
        for (i, from) in pictures.into_iter().enumerate() {
            let end = |resource: &ID3D12Resource, kind, anonymous| D3D12_TEXTURE_COPY_LOCATION {
                // SAFETY: the copy borrows the resource for the call; nothing is counted or let go.
                pResource: unsafe { std::mem::transmute_copy(resource) },
                Type: kind,
                Anonymous: anonymous,
            };
            let place = D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                Offset: places(self.size)[i],
                Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                    Format: if i == 2 { DXGI_FORMAT_R32_TYPELESS } else { DXGI_FORMAT_R8_UNORM },
                    Width: self.size[0],
                    Height: self.size[1],
                    Depth: 1,
                    RowPitch: pitch(self.size[0], i),
                },
            };
            let to = end(&self.back, D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT, D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: place });
            let from = end(from, D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX, D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 });
            // SAFETY: an open list; the buffer holds all places.
            unsafe { list.CopyTextureRegion(&to, 0, 0, 0, &from, None) };
        }
        let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
        self.of = Some(([frame, ms], camera));
    }
    /// The card is through with the copy.
    fn take(&mut self) -> Option<Frame> {
        let (of, camera) = self.of.take()?;
        let mut at = std::ptr::null_mut();
        // SAFETY: a buffer of that many bytes, which the card no longer writes.
        unsafe {
            self.back.Map(0, None, Some(&mut at)).ok()?;
            let rows = std::slice::from_raw_parts(at as *const u8, places(self.size)[3] as usize).to_vec();
            self.back.Unmap(0, Some(&D3D12_RANGE::default()));
            Some(Frame { of, camera, size: self.size, rows })
        }
    }
    pub(super) fn hand_on(&mut self) {
        static SEND: OnceLock<Option<SyncSender<Frame>>> = OnceLock::new();
        static LOST: AtomicU64 = AtomicU64::new(0);
        let Some(frame) = self.take() else { return };
        let send = SEND.get_or_init(|| {
            let mut file = std::fs::File::create(pt::folder()?.join("shadows.bin")).ok()?;
            let (send, receive) = sync_channel::<Frame>(16);
            std::thread::Builder::new().name("pt-shadows".into()).spawn(move || {
                tracing::info!("PT: the sun's shadow of every frame is written down whole (shadows.bin)");
                let size = receive.recv().ok().and_then(|f| write(&mut file, 0, &f).ok().map(|()| f.size));
                let mut number = 1;
                for frame in receive.into_iter().filter(|f| Some(f.size) == size) {
                    if let Err(why) = write(&mut file, number, &frame) {
                        tracing::warn!("PT: shadows.bin ends: {why}");
                        return;
                    }
                    number += 1;
                }
            }).ok()?;
            Some(send)
        });
        if send.as_ref().is_some_and(|s| s.try_send(frame).is_err()) && LOST.fetch_add(1, Relaxed).is_multiple_of(100) {
            tracing::warn!("PT: frames are missing from shadows.bin (each hundredth is told)");
        }
    }
}

fn write(file: &mut (impl Write + Seek), number: u64, frame: &Frame) -> std::io::Result<()> {
    let [width, height] = frame.size;
    let bytes = HEAD as u64 + 4 * u64::from(width) * u64::from(height);
    let mut all = Vec::with_capacity(bytes as usize);
    for word in [frame.of[0], frame.of[1], number, u64::from(width) | u64::from(height) << 32] {
        all.extend(word.to_le_bytes());
    }
    all.extend(frame.camera.iter().flat_map(|v| v.to_le_bytes()));
    all.resize(HEAD, 0);
    for (i, at) in places(frame.size)[..3].iter().enumerate() {
        for row in frame.rows[*at as usize..].chunks_exact(pitch(width, i) as usize).take(height as usize) {
            let row = &row[..(width * DEEP[i]) as usize];
            if i == 2 {
                all.extend(row.chunks_exact(4).flat_map(|v| short(f32::from_le_bytes([v[0], v[1], v[2], v[3]])).to_le_bytes()));
            } else {
                all.extend(row);
            }
        }
    }
    file.seek(SeekFrom::Start(number % MOST * bytes))?;
    file.write_all(&all)
}

/// The pictures of a copy the card is through with, as the file has them.
#[cfg(test)]
pub(super) fn all(picture: &mut Picture) -> [Vec<u8>; 3] {
    let frame = picture.take().unwrap();
    let mut file = std::io::Cursor::new(Vec::new());
    write(&mut file, 0, &frame).unwrap();
    let (pixels, bytes) = ((frame.size[0] * frame.size[1]) as usize, &file.get_ref()[HEAD..]);
    [bytes[..pixels].to_vec(), bytes[pixels..2 * pixels].to_vec(), bytes[2 * pixels..].to_vec()]
}

#[test]
fn the_oldest_frame_makes_room() {
    let size = [3, 2];
    let [_, ours, depth, end] = places(size).map(|v| v as usize);
    let mut rows = vec![9; end];
    for (at, byte) in [(0, 1), (256, 2), (ours, 3), (ours + 256, 4)] {
        rows[at..at + 3].fill(byte);
    }
    for at in [depth, depth + 256] {
        rows[at..at + 12].copy_from_slice(&[0.5f32; 3].map(f32::to_le_bytes).concat());
    }
    let mut file = std::io::Cursor::new(Vec::new());
    let mut frame = Frame { of: [70, 5], camera: [1.5; 22], size, rows };
    write(&mut file, 0, &frame).unwrap();
    write(&mut file, 1, &frame).unwrap();
    let each = HEAD + 24;
    assert_eq!(file.get_ref().len(), 2 * each);
    assert_eq!(file.get_ref()[32..36], 1.5f32.to_le_bytes());
    assert_eq!(file.get_ref()[HEAD..HEAD + 12], [1, 1, 1, 2, 2, 2, 3, 3, 3, 4, 4, 4]);
    assert_eq!(file.get_ref()[HEAD + 12..HEAD + 14], short(0.5).to_le_bytes());
    frame.of[0] = 71;
    write(&mut file, MOST, &frame).unwrap();
    assert_eq!((file.get_ref().len(), file.get_ref()[0], file.get_ref()[each]), (2 * each, 71, 70));
}
#[test]
fn depths_come_back() {
    for depth in [1.0f32, 0.5, 0.1, 0.0123, 0.0004, 0.00004] {
        let back = f32::from_bits((u32::from(short(depth)) + (112 << 12)) << 11);
        assert!((back / depth - 1.0).abs() < 0.0003, "{depth} {back}");
    }
    assert_eq!((short(0.0), short(-1.0), short(9e9)), (0, 0, 65535));
}
