//! What is streamed, event by event, into a file: for finding out why something came late. Off unless `LARP_STREAM_TRACE` names the file; then nothing
//! else changes. Each event is eight words: microseconds since the beginning, the kind, and six that depend on it.

use std::collections::HashSet;
use std::fs::File;
use std::io::Write;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
#[repr(u64)]
pub(crate) enum Kind {
    /// A file: its number, and 24 bytes of its name (more events for a longer one).
    Name = 1,
    /// A frame is over.
    Frame,
    /// The pool then: bytes in use, budget.
    Pool,
    /// A chunk of a list got memory: list, address, bytes, side, which chunk.
    Out,
    /// A list got none: list.
    Refused,
    /// A chunk came back: list, address, bytes, side, slots that stay.
    Back,
    /// A read was handed in: number, file (0: from memory), place in it, address, stored << 32 | unpacked, stream | lane << 56 | texture << 60.
    Read,
    /// A thread has begun with it, and is through with it: number.
    Begun,
    Landed,
    /// The engine saw that all of a stream's are there: stream.
    Seen,
    /// The engine changes a texture's levels: texture, hash (0 when they get fewer), levels now, wanted, those that load whole.
    Levels,
    /// Its new levels are in place for the engine: texture, levels before, wanted, handle.
    Swapped,
    /// The card has them: handle, microseconds since the first bytes.
    Shown,
    /// One of the engine's ten kinds of streamed things, once a frame: which, bytes in use, its budget.
    Share,
}

struct Trace {
    began: Instant,
    waiting: Mutex<(Vec<u8>, HashSet<u64>)>,
}

/// So many bytes at the most: a long evening does not fill the drive.
const MOST: u64 = 2 << 30;

static TRACE: OnceLock<Trace> = OnceLock::new();

impl Trace {
    fn new() -> Trace {
        Trace { began: Instant::now(), waiting: Mutex::default() }
    }

    fn put(&self, to: &mut Vec<u8>, kind: Kind, words: &[u64]) {
        let mut all = [0; 8];
        (all[0], all[1]) = (self.began.elapsed().as_micros() as u64, kind as u64);
        all[2..2 + words.len()].copy_from_slice(words);
        all.iter().for_each(|word| to.extend_from_slice(&word.to_le_bytes()));
    }

    fn event(&self, kind: Kind, words: &[u64]) {
        let mut waiting = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
        self.put(&mut waiting.0, kind, words);
    }

    fn name(&self, file: u64, name: &str) {
        let mut waiting = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
        let (to, known) = &mut *waiting;
        if known.insert(file) {
            for part in name.as_bytes().chunks(24) {
                let mut bytes = [0; 24];
                bytes[..part.len()].copy_from_slice(part);
                let word = |i: usize| u64::from_le_bytes(std::array::from_fn(|k| bytes[8 * i + k]));
                self.put(to, Kind::Name, &[file, word(0), word(1), word(2)]);
            }
        }
    }

    fn take(&self) -> Vec<u8> {
        std::mem::take(&mut self.waiting.lock().unwrap_or_else(PoisonError::into_inner).0)
    }
}

pub(crate) fn on() -> bool {
    TRACE.get().is_some()
}

pub(crate) fn event(kind: Kind, words: &[u64]) {
    if let Some(trace) = TRACE.get() {
        trace.event(kind, words);
    }
}

/// What a file is called, for the first event about it.
pub(super) fn name(file: u64, name: &str) {
    if let Some(trace) = TRACE.get() {
        trace.name(file, name);
    }
}

/// Begins, if the player asks for it.
pub(super) fn begin() {
    let Some(path) = std::env::var_os("LARP_STREAM_TRACE").filter(|path| !path.is_empty()) else { return };
    let mut file = match File::create(&path) {
        Ok(file) => file,
        Err(why) => return tracing::warn!("streaming is not written down, for {} cannot be made: {why}", path.display()),
    };
    if TRACE.set(Trace::new()).is_err() {
        return;
    }
    tracing::info!("streaming is written down in {}", path.display());
    let writes = move || {
        let mut written = 0;
        loop {
            std::thread::sleep(Duration::from_millis(250));
            let bytes = TRACE.get().map(Trace::take).unwrap_or_default();
            // (What does not fit any more is still taken, or it would pile up in memory.)
            if written < MOST && file.write_all(&bytes).is_ok() {
                written += bytes.len() as u64;
            }
        }
    };
    if let Err(why) = std::thread::Builder::new().name("stream trace".into()).spawn(writes) {
        tracing::warn!("streaming is not written down: {why}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_are_eight_words_and_a_name_comes_once() {
        let trace = Trace::new();
        trace.name(7, "a name that is longer than twenty-four bytes");
        trace.name(7, "a name that is longer than twenty-four bytes");
        trace.event(Kind::Read, &[1, 2, 3, 4, 5, 6]);
        let bytes = trace.take();
        let words: Vec<u64> = bytes.chunks(8).map(|word| u64::from_le_bytes(word.try_into().unwrap())).collect();
        assert_eq!(words.len(), 3 * 8);
        assert_eq!([words[1], words[9], words[17]], [1, 1, 7]);
        let name: Vec<u8> = [&bytes[24..48], &bytes[88..112]].concat().into_iter().filter(|&byte| byte != 0).collect();
        assert_eq!(name, b"a name that is longer than twenty-four bytes");
        assert_eq!(words[18..], [1, 2, 3, 4, 5, 6]);
        assert!(trace.take().is_empty());
    }
}
