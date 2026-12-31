//! Both readings are of the processor's words. Keep them with the list until it goes to the queue.
use super::super::{Open, Pipe, Recorder, Space};
use crate::render::files;
use std::collections::BTreeMap;
use std::io::{BufWriter, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock, mpsc};

pub(in crate::render) const HASH: u64 = 0xaff8936db59182b7;
const MOST: u64 = 8_000_000_000;
const ROW: u64 = 88;

#[derive(Clone, Copy, Default)]
struct View {
    at: u64,
    bytes: u64,
    shift: u32,
}

impl View {
    // bytes_at already includes the title's shift. Use the one actually passed to the program instead.
    fn new(there: Option<(u64, u64)>, shift: u32) -> Self {
        let Some((at, bytes)) = there else { return Self::default() };
        Self { at: at & !15, bytes: bytes.saturating_add(at & 15), shift: shift & 12 }
    }

    fn address(self, off: u32, bytes: u32) -> Option<u64> {
        let at = u64::from(off.min(0x7fff_ffc0 - self.shift) + self.shift);
        if self.at == 0 || at + u64::from(bytes) > self.bytes {
            return None;
        }
        self.at.checked_add(at)
    }
}

type Read<'a> = dyn Fn(u64, &mut [u8]) -> bool + 'a;

pub(super) fn copied(space: &Space, at: u64, to: &mut [u8]) -> bool {
    if to.is_empty() || !Space::holds(at, to.len() as u64) {
        return false;
    }
    // Only the frame arena was moved. Elsewhere the backing in Space can be a copy made at unlock.
    let last = at + to.len() as u64 - 1;
    if space.in_arena(at) {
        space.in_arena(last) && space.pointer(at).is_some_and(|p| files::copied(p as u64, to))
    } else {
        !space.in_arena(last) && files::copied(at, to)
    }
}

#[derive(Clone, Copy)]
struct Views {
    items: View,
    flags: View,
    links: View,
    out: View,
}

// Codes in sway.bin. For a failed load the earlier words are still good.
const ON: u32 = 0;
const STRIDE: u32 = 1;
const SIGN: u32 = 2;
const FLAG: u32 = 3;
const NO_S: u32 = 4;
const NO_I: u32 = 5;
const NO_L: u32 = 6;
const NO_F: u32 = 7;

#[derive(Default)]
struct Wind {
    words: [u32; 4],
    how: u32,
}

// The common case needs only one read of the item, including its range and strength.
struct Item<'a> {
    read: &'a Read<'a>,
    view: View,
    off: u32,
    block: Option<[u8; 112]>,
}

impl<'a> Item<'a> {
    fn new(read: &'a Read<'a>, view: View, index: u32) -> Self {
        let off = index.wrapping_mul(176);
        let mut bytes = [0; 112];
        let block = (off <= 0x7fff_ffc0 - view.shift - 136 && view.address(off + 32, 112).is_some_and(|at| read(at, &mut bytes))).then_some(bytes);
        Self { read, view, off, block }
    }

    // The clamp applies to the start of the load, before selecting its component.
    fn word(&self, field: u32, component: u32) -> Option<u32> {
        if let Some(block) = &self.block {
            let at = (field + component - 32) as usize;
            return Some(u32::from_le_bytes(block.get(at..at + 4)?.try_into().ok()?));
        }
        let at = self.view.address(self.off.wrapping_add(field), component + 4)?;
        load(self.read, at.checked_add(u64::from(component))?)
    }

    fn wind(&self, views: Views) -> Wind {
        let mut w = Wind::default();
        w.how = self.decision(views, &mut w.words).unwrap_or_else(|missing| missing);
        w
    }

    fn decision(&self, views: Views, words: &mut [u32; 4]) -> Result<u32, u32> {
        let [s, i, l, f] = words;
        *s = self.word(32, 4).ok_or(NO_S)?;
        if *s == 0 {
            return Ok(STRIDE);
        }
        *i = self.word(136, 4).ok_or(NO_I)?;
        let link = (*i & 0x7fff_ffff).wrapping_mul(48).wrapping_add(36);
        *l = views.links.address(link, 4).and_then(|at| load(self.read, at)).ok_or(NO_L)?;
        if *i >> 31 != 0 {
            return Ok(SIGN);
        }
        *f = views.flags.address((*l & 65535) * 76 + 72, 4).and_then(|at| load(self.read, at)).ok_or(NO_F)?;
        Ok(if *f & 1 != 0 { FLAG } else { ON })
    }
}

fn load(read: &Read<'_>, at: u64) -> Option<u32> {
    let mut bytes = [0; 4];
    read(at, &mut bytes).then(|| u32::from_le_bytes(bytes))
}

struct Row {
    address: u64,
    output: u64,
    extra: [u32; 4],
    missing: u32,
    first: Wind,
    last: Wind,
}

struct Dispatch {
    views: Views,
    frame: u64,
    number: u32,
    start: u32,
    group: u32,
    rows: Vec<Row>,
    words: [u32; 64],
}

impl Dispatch {
    fn walk(&mut self, count: u32, read: &Read<'_>) {
        for j in 0..count.min(4096) {
            let item = Item::new(read, self.views.items, self.start.wrapping_add(j));
            let first = item.wind(self.views);
            let mut missing = 0;
            let extra = [(64, 0), (64, 4), (76, 0), (96, 0)].map(|(field, part)| {
                let word = item.word(field, part);
                missing = (missing << 1) | u32::from(word.is_none());
                word.unwrap_or(0)
            });
            let [start, count, base, _] = extra;
            // First vertex in the item's range at or beyond this dispatch's first group.
            // The store uses the global vertex number, even when the item begins partway through.
            let v = start.max(self.group.wrapping_mul(32));
            let off = (base & 0x00ff_ffff).wrapping_add(v).wrapping_mul(12);
            let output = if missing & 14 == 0 && v < start.wrapping_add(count) { self.views.out.address(off, 12) } else { None };
            let address = self.views.items.address(item.off, 4).unwrap_or(0);
            self.rows.push(Row { address, output: output.unwrap_or(0), extra, missing, first, last: Wind::default() });
        }
    }

    fn again(&mut self, read: &Read<'_>) {
        for (j, row) in self.rows.iter_mut().enumerate() {
            row.last = Item::new(read, self.views.items, self.start.wrapping_add(j as u32)).wind(self.views);
        }
    }
}

struct List {
    name: u64,
    space: Arc<Space>,
    calls: Vec<Dispatch>,
}

#[derive(Default)]
struct Pending {
    frame: u64,
    number: u32,
    lists: BTreeMap<usize, List>,
}

static PENDING: OnceLock<Mutex<Pending>> = OnceLock::new();
static DONE: AtomicBool = AtomicBool::new(false);
static LOST: AtomicU64 = AtomicU64::new(0);

/// # Safety
/// As Recorder::stage, with the current compute tables.
pub(in crate::render) unsafe fn record(rec: &mut Recorder, pipe: Pipe, words: &[u32]) {
    if DONE.load(Relaxed) || words.len() < 13 {
        return;
    }
    let shifts = words[12];
    // SAFETY: the four live views of this program, in table order.
    let views = unsafe {
        Views {
            items: View::new(rec.bytes_at(pipe, 0, 14), shifts >> 22),
            flags: View::new(rec.bytes_at(pipe, 0, 5), shifts >> 16),
            links: View::new(rec.bytes_at(pipe, 0, 24), shifts >> 14),
            out: View::new(rec.bytes_at(pipe, 1, 5), shifts >> 12),
        }
    };
    let Some(open) = &rec.open else { return };
    let space = &rec.r.space;
    let frame = space.frames().max(1);
    let mut call = Dispatch { views, frame, number: 0, start: words[6], group: words[11], rows: Vec::new(), words: [0; 64] };
    call.words.iter_mut().zip(words).for_each(|(to, word)| *to = *word);
    call.walk(words[7], &|at, to| copied(space, at, to));
    let mut p = PENDING.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    if frame != p.frame {
        p.frame = frame;
        p.number = 0;
    }
    call.number = p.number;
    p.number += 1;
    // The pair is reused, even if a list was given up. Its name is new each time.
    let list = p.lists.entry(open.number).or_insert_with(|| List { name: open.name, space: space.clone(), calls: Vec::new() });
    if list.name != open.name {
        list.calls.clear();
        list.name = open.name;
    }
    list.calls.push(call);
}

/// Where the largest item of the last dispatch in a list is that the wind moves, and what it goes by: title addresses.
pub(super) struct Largest {
    pub(super) item: u64,
    pub(super) link: u64,
    pub(super) flag: u64,
    pub(super) output: u64,
    pub(super) corners: u32,
    /// What the program was told in its constants.
    pub(super) words: [u32; 64],
}

pub(super) fn largest(open: &Open, least: u32) -> Option<Largest> {
    let p = PENDING.get()?.lock().unwrap_or_else(|e| e.into_inner());
    let list = p.lists.get(&open.number).filter(|l| l.name == open.name)?;
    let call = list.calls.last()?;
    let row = call.rows.iter().filter(|r| r.first.how == ON && r.output != 0 && r.extra[1] >= least).max_by_key(|r| r.extra[1])?;
    let [_, i, l, _] = row.first.words;
    Some(Largest {
        item: row.address,
        link: call.views.links.address((i & 0x7fff_ffff).wrapping_mul(48), 48)?,
        flag: call.views.flags.address((l & 65535) * 76, 76)?,
        output: row.output,
        corners: row.extra[1],
        words: call.words,
    })
}

pub(in crate::render) fn submitted(open: &Open) {
    let Some(p) = PENDING.get() else { return };
    let Some(mut list) = p.lock().unwrap_or_else(|e| e.into_inner()).lists.remove(&open.number) else { return };
    if list.name != open.name || DONE.load(Relaxed) {
        return;
    }
    for call in &mut list.calls {
        call.again(&|at, to| copied(&list.space, at, to));
    }
    static SEND: OnceLock<Option<mpsc::SyncSender<Vec<Dispatch>>>> = OnceLock::new();
    let send = SEND.get_or_init(|| {
        let path = super::folder()?.join("sway.bin");
        let (send, receive) = mpsc::sync_channel(16);
        std::thread::Builder::new().name("pt-sway".into()).spawn(move || {
            if let Err(why) = write(path, receive) {
                tracing::warn!("PT: sway.bin: {why}");
            }
            DONE.store(true, Relaxed);
        }).ok()?;
        Some(send)
    });
    if let Some(send) = send {
        if send.try_send(list.calls).is_err() {
            LOST.fetch_add(1, Relaxed);
        }
    } else {
        DONE.store(true, Relaxed);
    }
}

fn write(path: std::path::PathBuf, receive: mpsc::Receiver<Vec<Dispatch>>) -> std::io::Result<()> {
    let mut file = BufWriter::with_capacity(256 << 10, std::fs::File::create(path)?);
    let mut left = MOST;
    for calls in receive {
        let lost = LOST.swap(0, Relaxed);
        if lost != 0 {
            tracing::warn!("PT: {lost} lists missing from sway.bin");
        }
        for call in calls {
            for (j, row) in call.rows.into_iter().enumerate() {
                if left < ROW {
                    return file.flush();
                }
                let flags = row.first.how | row.last.how << 8 | row.missing << 16;
                file.write_all(&call.frame.to_le_bytes())?;
                file.write_all(&call.number.to_le_bytes())?;
                file.write_all(&call.start.wrapping_add(j as u32).to_le_bytes())?;
                file.write_all(&row.address.to_le_bytes())?;
                file.write_all(&row.output.to_le_bytes())?;
                for word in row.extra.into_iter().chain(row.first.words).chain(row.last.words).chain([flags, call.group]) {
                    file.write_all(&word.to_le_bytes())?;
                }
                left -= ROW;
            }
        }
        file.flush()?;
    }
    Ok(())
}

#[test]
fn the_items_and_what_keeps_the_wind_out() {
    let views = Views {
        items: View::new(Some((20, 6 * 176)), 4),
        links: View::new(Some((1128, 3 * 48)), 8),
        flags: View::new(Some((1292, 2 * 76)), 12),
        out: View::new(Some((1604, 4096)), 4),
    };
    let mut bytes = [0u8; 1444];
    let mut put = |at: usize, word: u32| bytes[at..at + 4].copy_from_slice(&word.to_le_bytes());
    for (j, id) in [0, 0x80000000, 1, 2, 3].into_iter().enumerate() {
        let at = 20 + 176 * (j + 1);
        put(at + 36, if j == 0 { 0 } else { 8 });
        put(at + 140, id);
        put(at + 64, 30);
        put(at + 68, 20);
        put(at + 76, 0xfa000005);
        put(at + 96, 1.0f32.to_bits());
    }
    put(1128 + 36, 9);
    put(1128 + 48 + 36, 0xf0000001);
    put(1128 + 96 + 36, 0);
    put(1292 + 76 + 72, 3);
    let read = |at: u64, to: &mut [u8]| {
        let Some(from) = bytes.get(at as usize..at as usize + to.len()) else { return false };
        to.copy_from_slice(from);
        true
    };
    let mut call = Dispatch { views, frame: 1, number: 0, start: 1, group: 1, rows: Vec::new(), words: [0; 64] };
    call.walk(5, &read);
    assert_eq!(call.rows.iter().map(|r| r.first.how).collect::<Vec<_>>(), [STRIDE, SIGN, FLAG, ON, NO_L]);
    assert_eq!(call.rows[1].first.words, [8, 0x80000000, 9, 0]);
    assert_eq!(call.rows[2].first.words, [8, 1, 0xf0000001, 3]);
    assert_eq!(call.rows[3].address, 20 + 4 * 176);
    assert_eq!(call.rows[3].output, 1604 + 12 * (32 + 5));
    assert_eq!(call.rows[3].extra, [30, 20, 0xfa000005, 1.0f32.to_bits()]);
    call.again(&|at, to| if at == 1292 + 72 { to.copy_from_slice(&1u32.to_le_bytes()); true } else { read(at, to) });
    assert_eq!((call.rows[3].first.how, call.rows[3].last.how), (ON, FLAG));
    call.rows.clear();
    call.walk(u32::MAX, &|_, _| false);
    assert_eq!(call.rows.len(), 4096);
    assert!(call.rows.iter().all(|r| r.first.how == NO_S && r.missing == 15));
}
