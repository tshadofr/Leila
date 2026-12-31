//! What is done to the structures rays are traced through, for whoever looks for a thing that jumps: every build, update and copy, and the instances
//! of every structure of instances. Written to `builds-0.bin` and `builds-1.bin` in turns, so that the last minutes stay; only while the recorder of
//! the path tracer is on ([`super::written_down`]).
//!
//! A row there is eight u64: the frame, its number in the run, what was done ([`What`]), the structure, the other address (what it was copied from;
//! where its first corners or its instances are), the sum of what it is made of, how many (triangles or instances), flags of the engine's. Behind a
//! row of instances come 64 bytes for each.
use std::io::{BufWriter, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{OnceLock, mpsc};

/// Bytes of one of the two files.
const MOST: u64 = 10_000_000_000;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::render) enum What {
    Built = 0,
    Updated = 1,
    MadeSmall = 2,
    OfFile = 3,
    /// The engine wanted an update, and there was nothing to start from.
    Anew = 4,
    Instances = 5,
}

pub(in crate::render) struct Row {
    pub(in crate::render) frame: u64,
    pub(in crate::render) what: What,
    pub(in crate::render) to: u64,
    pub(in crate::render) other: u64,
    pub(in crate::render) sum: u64,
    pub(in crate::render) count: u32,
    pub(in crate::render) flags: u32,
    pub(in crate::render) instances: Vec<u8>,
}

type Numbered = (u64, Row);

pub(in crate::render) fn note(row: Row) {
    static SEND: OnceLock<Option<mpsc::SyncSender<Numbered>>> = OnceLock::new();
    static NUMBER: AtomicU64 = AtomicU64::new(0);
    static LOST: AtomicU64 = AtomicU64::new(0);
    let send = SEND.get_or_init(|| {
        let folder = super::folder()?;
        let (send, receive) = mpsc::sync_channel(8192);
        let run = move || {
            if let Err(why) = write(folder, MOST, receive) {
                tracing::warn!("PT: builds.bin: {why}");
            }
        };
        std::thread::Builder::new().name("pt-builds".into()).spawn(run).ok()?;
        tracing::info!("PT: what is done to the structures is written down (builds-0.bin, builds-1.bin)");
        Some(send)
    });
    // (A row that is lost leaves a gap in the numbers.)
    let row = (NUMBER.fetch_add(1, Relaxed), row);
    if send.as_ref().is_some_and(|s| s.try_send(row).is_err()) && LOST.fetch_add(1, Relaxed) == 0 {
        tracing::warn!("PT: rows are missing from builds.bin");
    }
}

fn write(folder: &Path, most: u64, receive: mpsc::Receiver<Numbered>) -> std::io::Result<()> {
    let open = |n: u64| Ok::<_, std::io::Error>(BufWriter::with_capacity(1 << 20, std::fs::File::create(folder.join(format!("builds-{}.bin", n % 2)))?));
    // (Both anew: the other one is of the run before.)
    open(1)?;
    let (mut turn, mut file, mut used) = (0, open(0)?, 0);
    for (number, row) in receive {
        let bytes = 64 + row.instances.len() as u64;
        if used + bytes > most {
            file.flush()?;
            turn += 1;
            file = open(turn)?;
            used = 0;
        }
        for word in [row.frame, number, row.what as u64, row.to, row.other, row.sum, row.count.into(), row.flags.into()] {
            file.write_all(&word.to_le_bytes())?;
        }
        file.write_all(&row.instances)?;
        used += bytes;
    }
    file.flush()
}

#[test]
fn the_files_take_turns() {
    let folder = std::env::temp_dir().join(format!("pt-builds-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let (send, receive) = mpsc::channel();
    for n in 0..5 {
        let instances = vec![n as u8; if n == 1 { 64 } else { 0 }];
        send.send((n, Row { frame: 7, what: What::Updated, to: n, other: 0, sum: 0, count: 1, flags: 0, instances })).unwrap();
    }
    drop(send);
    // Three rows in the first, then two in the second.
    let (gives, takes) = mpsc::sync_channel(8);
    receive.iter().for_each(|row| gives.send(row).unwrap());
    drop(gives);
    write(&folder, 256, takes).unwrap();
    let [a, b] = ["builds-0.bin", "builds-1.bin"].map(|f| std::fs::read(folder.join(f)).unwrap());
    std::fs::remove_dir_all(&folder).unwrap();
    assert_eq!((a.len(), b.len()), (256, 128));
    assert_eq!((a[0], a[16], a[64 + 24], a[128]), (7, 1, 1, 1));
    assert_eq!((b[8], b[64 + 8]), (3, 4));
}