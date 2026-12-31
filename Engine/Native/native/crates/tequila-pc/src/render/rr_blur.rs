//! What Ray Reconstruction is told of the engine's depth of field while the light is the path tracer's ([`pt`]).
//!
//! The engine blurs its picture before the upscaler gets it. The model then sees light that is smeared over surfaces it knows to be sharp, and what is
//! left of the paths' noise stays as large blotches. NVIDIA's guide asks for the luminance of the picture behind the blur less that of the one before
//! it. So the picture is copied in front of the blur's last draw ([`LAID`]) and compared right behind it; later draws write into the same texture.
use super::*;
use crate::render::rr_hit::copy;

/// The dispatch that finds where blurred and sharp meet: behind it only depth of field runs until [`LAID`].
pub(super) const BORDER: u64 = 0x44fd_eb70_7f88_2b7d;
/// The pixels of the draw that lays the blur over the picture.
pub(super) const LAID: [u64; 2] = [0x456f_02b5_2910_aabc, 0xfc1d_3a0b_7127_5bae];

const DIFFERENCE: &[u8] = include_bytes!("../../shaders/blur_difference.dxil");
const TELL: &[u8] = include_bytes!("../../shaders/blur_tell.dxil");
const GUIDE: DXGI_FORMAT = DXGI_FORMAT_R16_FLOAT;

type Place = ([u32; 2], DXGI_FORMAT, ID3D12Resource);

#[derive(Default)]
struct Blur {
    difference: Option<Pass>,
    tell: Option<Pass>,
    /// The engine's picture, as the last such draw had it bound.
    picture: Weak<Tex>,
    /// Ours: the picture before the blur, what the blur changed, and the same for the model, which may still read it while the next frame is drawn.
    places: [Option<Place>; 3],
    /// Of which texture and in which frame the first was copied, and in which the second was made.
    copied: Option<(u32, u64)>,
    made: Option<u64>,
    /// Those that lists on their way may still use.
    left: Vec<(Instant, ID3D12Resource)>,
}
// SAFETY: D3D12's objects are free-threaded.
unsafe impl Send for Blur {}
static BLUR: Mutex<Option<Blur>> = Mutex::new(None);

impl Blur {
    fn place(&mut self, device: &ID3D12Device, which: usize, size: [u32; 2], format: DXGI_FORMAT) -> Result<ID3D12Resource, String> {
        self.left.retain(|(since, _)| since.elapsed() < GONE);
        if let Some(there) = self.places[which].as_ref().filter(|p| p.0 == size && p.1 == format) {
            return Ok(there.2.clone());
        }
        let made = texture(device, size, format)?;
        self.left.extend(self.places[which].replace((size, format, made.clone())).map(|old| (Instant::now(), old.2)));
        Ok(made)
    }

    fn passes(&mut self, device: &ID3D12Device) -> Result<(), String> {
        if self.difference.is_none() {
            self.difference = Some(Pass::new(device, DIFFERENCE, 3, 2, 1)?);
        }
        if self.tell.is_none() {
            self.tell = Some(Pass::new(device, TELL, 3, 1, 2)?);
        }
        Ok(())
    }

    /// What the blur changed between `before` and `behind`, which are at home.
    fn compare(&mut self, device: &ID3D12Device, list: &ID3D12GraphicsCommandList7, before: &ID3D12Resource, behind: &ID3D12Resource, format: DXGI_FORMAT, size: [u32; 2]) -> Result<(), String> {
        self.passes(device)?;
        let to = self.place(device, 1, size, GUIDE)?;
        let Some(pass) = &mut self.difference else { return Err("nothing to compare with".into()) };
        turn(list, &to, Is::Home, Is::Written);
        pass.run(device, list, &[size[0], size[1], 0], &[Some((before, format)), Some((behind, format))], &[(&to, GUIDE)], size.map(|s| s.div_ceil(8)));
        turn(list, &to, Is::Written, Is::Home);
        Ok(())
    }

    /// The model's own, made of that; where the picture is blurred `quick` goes to nought if `slow`.
    fn give(&mut self, device: &ID3D12Device, list: &ID3D12GraphicsCommandList7, size: [u32; 2], quick: &ID3D12Resource, slow: bool) -> Result<ID3D12Resource, String> {
        self.passes(device)?;
        let from = self.places[1].as_ref().filter(|p| p.0 == size).map(|p| p.2.clone()).ok_or("the blur is of another size")?;
        let to = self.place(device, 2, size, GUIDE)?;
        let Some(pass) = &mut self.tell else { return Err("nothing to tell it with".into()) };
        [&to, quick].iter().for_each(|t| turn(list, t, Is::Home, Is::Written));
        pass.run(device, list, &[size[0], size[1], slow.into()], &[Some((&from, GUIDE))], &[(&to, GUIDE), (quick, OF_PATHS[0])], size.map(|s| s.div_ceil(8)));
        [&to, quick].iter().for_each(|t| turn(list, t, Is::Written, Is::Home));
        Ok(to)
    }
}

/// Makes the programs before a picture needs them.
pub(super) fn ahead(device: &ID3D12Device) -> Result<(), String> {
    held(&BLUR).get_or_insert_default().passes(device)
}

impl Recorder {
    /// The picture is as sharp as it gets: [`BORDER`] was just dispatched.
    ///
    /// # Safety
    /// As [`Recorder::dispatch`], right behind it.
    pub(super) unsafe fn keep_sharp(&mut self) {
        if pt::blurs() == 0 {
            return;
        }
        let r = self.shared();
        let mut all = held(&BLUR);
        let all = all.get_or_insert_default();
        all.copied = None;
        // (The first of all such frames only finds out which texture it is.)
        let Some(picture) = all.picture.upgrade() else { return };
        let ours = match all.place(&r.device, 0, size(&picture), plain(DXGI_FORMAT(picture.format as i32))) {
            Ok(ours) => ours,
            Err(why) => return r.why(&why),
        };
        // SAFETY: the caller's; ours stays for longer than the list runs.
        let done = unsafe { self.aside_at(std::slice::from_ref(&picture), &[], |list| copy(list, &picture.resource, &ours, size(&picture))) };
        all.copied = done.then(|| (picture.id, r.space.frames()));
    }

    /// The blur was just laid over the picture that is bound: one of [`LAID`] was drawn.
    ///
    /// # Safety
    /// As [`Recorder::draw`], right behind it.
    pub(super) unsafe fn keep_blur(&mut self) {
        if pt::blurs() == 0 {
            return;
        }
        let Some(picture) = self.bound_picture() else { return };
        let r = self.shared();
        let now = r.space.frames();
        let mut all = held(&BLUR);
        let all = all.get_or_insert_default();
        all.picture = Arc::downgrade(&picture);
        let format = plain(DXGI_FORMAT(picture.format as i32));
        let copied = all.copied.is_some_and(|(id, frame)| id == picture.id && now.abs_diff(frame) <= 1);
        let Some(before) = all.places[0].as_ref().filter(|p| copied && p.0 == size(&picture) && p.1 == format).map(|p| p.2.clone()) else { return };
        let mut done = Err("no list to be had".to_owned());
        // SAFETY: as above.
        unsafe { self.aside_at(std::slice::from_ref(&picture), &[], |list| done = all.compare(&r.device, list, &before, &picture.resource, format, size(&picture))) };
        match done {
            Ok(()) => all.made = Some(now),
            Err(why) => r.why(&why),
        }
    }
}

/// What the model is told of the blur in the picture of frame `now`, if there is one. `quick`: how quickly it follows the light, which was just made.
/// All of it is at home.
pub(super) fn guide(device: &ID3D12Device, list: &ID3D12GraphicsCommandList7, render: [u32; 2], now: u64, quick: &ID3D12Resource) -> Option<ID3D12Resource> {
    let how = pt::blurs();
    let mut all = held(&BLUR);
    let all = all.as_mut()?;
    // (Lists of a frame are recorded beside each other: what is told may be of the one before.)
    if how == 0 || !all.made.is_some_and(|frame| now.abs_diff(frame) <= 1) {
        return None;
    }
    let made = all.give(device, list, render, quick, how == 2);
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Relaxed) {
        tracing::info!(refused = ?made.as_ref().err(), how, "PT: where the engine blurs its picture goes to Ray Reconstruction (said once)");
    }
    made.ok()
}

#[cfg(test)]
mod tests {
    use super::super::super::testgpu::{Gpu, committed};
    use super::*;

    const SIZE: [u32; 2] = [32, 16];
    const PITCH: u32 = 256;

    fn half(v: f32) -> u16 {
        if v == 0.0 { 0 } else { (v.to_bits() >> 16 & 0x8000) as u16 | ((((v.to_bits() >> 23 & 0xff) as i32 - 112) as u16) << 10) | (v.to_bits() >> 13 & 0x3ff) as u16 }
    }

    #[test]
    fn the_model_is_told_where_the_picture_is_blurred_and_nothing_elsewhere() {
        let Some(gpu) = Gpu::get() else { return };
        let fill = |format, bytes: usize, texel: &dyn Fn(u32) -> Vec<u16>| {
            let made = texture(&gpu.device, SIZE, format).unwrap();
            let mut rows = vec![0u8; (PITCH * SIZE[1]) as usize];
            for (i, at) in (0..SIZE[1]).flat_map(|y| (0..SIZE[0]).map(move |x| (x, (y * PITCH) as usize + x as usize * bytes))) {
                rows[at..at + bytes].copy_from_slice(&texel(i).into_iter().flat_map(u16::to_le_bytes).collect::<Vec<_>>());
            }
            let buffer = committed(&gpu.device, D3D12_HEAP_TYPE_DEFAULT, rows.len() as u64, D3D12_RESOURCE_FLAG_NONE);
            gpu.write_buffer(&buffer, 0, &rows);
            gpu.copy_rows(&made, &buffer, format, SIZE, PITCH, true);
            made
        };
        let read = |t: &ID3D12Resource| {
            let buffer = committed(&gpu.device, D3D12_HEAP_TYPE_DEFAULT, (PITCH * SIZE[1]).into(), D3D12_RESOURCE_FLAG_NONE);
            gpu.copy_rows(t, &buffer, GUIDE, SIZE, PITCH, false);
            let rows = gpu.read_buffer(&buffer, 0, (PITCH * SIZE[1]).into());
            move |x: u32, y: u32| u16::from_le_bytes([rows[(y * PITCH + x * 2) as usize], rows[(y * PITCH + x * 2) as usize + 1]])
        };
        let colour = DXGI_FORMAT_R16G16B16A16_FLOAT;
        let before = fill(colour, 8, &|_| [4.0, 2.0, 1.0, 1.0].map(half).to_vec());
        // Blurred from x = 16 on: red less by 2, green more by 2: (-2 + 2 * 2 + 0) / 4.
        let behind = fill(colour, 8, &|x| if x < 16 { [4.0, 2.0, 1.0, 1.0] } else { [2.0, 4.0, 1.0, 1.0] }.map(half).to_vec());
        for slow in [false, true] {
            let quick = fill(GUIDE, 2, &|_| vec![half(0.5)]);
            let mut blur = Blur::default();
            let mut told = None;
            gpu.run(|l| {
                blur.compare(&gpu.device, l, &before, &behind, colour, SIZE).unwrap();
                told = Some(blur.give(&gpu.device, l, SIZE, &quick, slow).unwrap());
            });
            let (told, quick) = (read(&told.unwrap()), read(&quick));
            assert_eq!([told(0, 0), told(15, 9), told(16, 9), told(31, 15)], [0.0, 0.0, 0.5, 0.5].map(half));
            let there = half(if slow { 0.0 } else { 0.5 });
            assert_eq!([quick(0, 0), quick(13, 9), quick(16, 9), quick(31, 15)], [half(0.5), half(0.5), there, there], "slow: {slow}");
            // Of another size there is nothing to tell.
            gpu.run(|l| assert!(blur.give(&gpu.device, l, [8, 8], &before, slow).is_err()));
        }
        assert!(gpu.complaints().is_empty(), "{:?}", gpu.complaints());
    }
}
