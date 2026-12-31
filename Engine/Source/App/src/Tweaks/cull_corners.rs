use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

const CORNER: usize = 0x55C_A220;
const CALLS: [usize; 8] = [0xA1_C6C9, 0xA1_C6E6, 0xA1_C703, 0xA1_C720, 0xA1_C8AB, 0xA1_C8CD, 0xA1_C8EF, 0xA1_C914];

const CAMERA: usize = 0x40;
const LENS: usize = 0x80;
const PICTURE: usize = 0x200;

type Matrix = [[f64; 4]; 4];

fn product(a: &Matrix, b: &Matrix) -> Matrix {
    std::array::from_fn(|r| std::array::from_fn(|c| (0..4).map(|k| a[r][k] * b[k][c]).sum()))
}

fn inverse(m: &Matrix) -> Option<Matrix> {
    let mut a = *m;
    let mut b: Matrix = std::array::from_fn(|r| std::array::from_fn(|c| f64::from(u8::from(r == c))));
    for col in 0..4 {
        let pivot = (col..4).max_by(|&x, &y| a[x][col].abs().total_cmp(&a[y][col].abs()))?;
        a.swap(pivot, col);
        b.swap(pivot, col);
        let d = a[col][col];
        if d == 0.0 || !d.is_finite() {
            return None;
        }
        a[col] = a[col].map(|v| v / d);
        b[col] = b[col].map(|v| v / d);
        let (of_a, of_b) = (a[col], b[col]);
        for r in (0..4).filter(|&r| r != col) {
            let k = a[r][col];
            for c in 0..4 {
                a[r][c] -= k * of_a[c];
                b[r][c] -= k * of_b[c];
            }
        }
    }
    Some(b)
}

fn far_point([camera, lens, picture]: [[[f32; 4]; 4]; 3], x: f32, y: f32) -> Option<[f32; 4]> {
    let [camera, lens, picture] = [camera, lens, picture].map(|m| m.map(|row| row.map(f64::from)));
    let back = inverse(&product(&product(&camera, &lens), &picture))?;
    let at = [f64::from(x), f64::from(y), 1.0, 1.0];
    let h: [f64; 4] = std::array::from_fn(|c| (0..4).map(|k| at[k] * back[k][c]).sum());
    (h[3] != 0.0 && h.iter().all(|v| v.is_finite())).then(|| [(h[0] / h[3]) as f32, (h[1] / h[3]) as f32, (h[2] / h[3]) as f32, 1.0])
}

static ENGINES: AtomicUsize = AtomicUsize::new(0);

unsafe extern "system" fn corner(view: *const u8, x: f32, y: f32, near: *mut [f32; 4], far: *mut [f32; 4]) {
    type Corner = unsafe extern "system" fn(*const u8, f32, f32, *mut [f32; 4], *mut [f32; 4]);
    unsafe {
        std::mem::transmute::<usize, Corner>(ENGINES.load(Relaxed))(view, x, y, near, far);
        let matrices = [CAMERA, LENS, PICTURE].map(|at| view.add(at).cast::<[[f32; 4]; 4]>().read_unaligned());
        if let Some(point) = far_point(matrices, x, y) {
            far.write_unaligned(point);
        }
    }
}

fn call(at: usize) -> [u8; 5] {
    let mut call = [0xE8; 5];
    call[1..].copy_from_slice(&((CORNER - at - 5) as u32).to_le_bytes());
    call
}

pub(super) unsafe fn install(base: usize) -> Result<(), String> {
    ENGINES.store(base + CORNER, Relaxed);
    for at in CALLS {
        unsafe { leila_loader::call_site(base + at, &call(at), corner as *const () as usize) }.map_err(|e| format!("the engine: the picture's corners at +{at:#x}: {e}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_calls_are_the_engines() {
        assert_eq!(call(CALLS[0]), [0xE8, 0x52, 0xDB, 0xBA, 0x04]);
        assert_eq!(call(CALLS[7]), [0xE8, 0x07, 0xD9, 0xBA, 0x04]);
    }

    #[test]
    fn the_far_corners_are_where_the_picture_ends() {
        let (near, end, wide, high) = (0.05f32, 10_000.0f32, 416.0f32, 240.0f32);
        let place = [1234.5f32, -2345.25, 30.5];
        let camera = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [-place[0], -place[1], -place[2], 1.0]];
        let q = end / (end - near);
        let lens = [[2.0, 0.0, 0.0, 0.0], [0.0, 2.0, 0.0, 0.0], [0.0, 0.0, q, 1.0], [0.0, 0.0, -near * q, 0.0]];
        let picture = [[wide / 2.0, 0.0, 0.0, 0.0], [0.0, -high / 2.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [wide / 2.0, high / 2.0, 0.0, 1.0]];
        let mut before: Option<[f32; 4]> = None;
        for turn in 0..8 {
            let mut camera = camera;
            camera[3][0] += turn as f32 * 0.000_2;
            let p = far_point([camera, lens, picture], 0.0, 0.0).unwrap();
            let far = p[2] - place[2];
            assert!((far / end - 1.0).abs() < 0.02, "{p:?}");
            assert!(((p[0] - place[0]) / far + 0.5).abs() < 0.001 && ((p[1] - place[1]) / far - 0.5).abs() < 0.001, "{p:?}");
            if let Some(b) = before.replace(p) {
                assert!((0..3).all(|i| (b[i] - p[i]).abs() < 0.1), "{b:?} {p:?}");
            }
        }
        assert_eq!(far_point([[[0.0; 4]; 4]; 3], 0.0, 0.0), None);
    }
}
