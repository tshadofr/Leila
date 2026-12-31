use std::io;
use std::time::{Duration, Instant};

pub fn retry<T>(patience: Duration, mut act: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let until = Instant::now() + patience;
    let mut pause = Duration::from_millis(1);
    loop {
        match act() {
            Err(e) if matches!(e.raw_os_error(), Some(5 | 32 | 33)) && Instant::now() < until => {
                std::thread::sleep(pause);
                pause = (pause * 2).min(Duration::from_millis(50));
            }
            done => return done,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_held_file_is_tried_again() {
        let tries = |error: i32, until: u32| {
            let mut n = 0;
            let done = retry(Duration::from_millis(200), || {
                n += 1;
                if n < until { Err(io::Error::from_raw_os_error(error)) } else { Ok(()) }
            });
            (done.map_err(|e| e.raw_os_error()), n)
        };
        assert_eq!(tries(32, 4), (Ok(()), 4));
        assert_eq!(tries(112, 4), (Err(Some(112)), 1));
        let (done, n) = tries(5, u32::MAX);
        assert!(done == Err(Some(5)) && n > 3);
    }
}
