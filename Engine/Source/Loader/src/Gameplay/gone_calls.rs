use std::ops::Range;
use std::ptr::null_mut;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::EXCEPTION_ACCESS_VIOLATION;
use windows_sys::Win32::System::Diagnostics::Debug::{
    CONTEXT, EXCEPTION_RECORD, M128A, ReadProcessMemory, RtlLookupFunctionEntry, RtlVirtualUnwind,
    UNW_FLAG_NHANDLER,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentThreadId, GetCurrentThreadStackLimits,
};

unsafe extern "system" {
    fn GetTickCount64() -> u64;
}

const RETAIL_BUILD: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

const READ: usize = 0;
const EXECUTE: usize = 8;
const LONGEST: usize = 7;
const NO_ADDRESS: usize = 0x1_0000;
const SOON: Duration = Duration::from_millis(100);
const FRAMES: usize = 16;
const MOST_IN_A_SECOND: u64 = 2_000;

static IMAGE: [AtomicUsize; 2] = [const { AtomicUsize::new(0) }; 2];
static LEFT_OUT: AtomicU64 = AtomicU64::new(0);
static ENDED: AtomicU64 = AtomicU64::new(0);
static LATELY: AtomicU64 = AtomicU64::new(0);
#[repr(C, align(16))]
struct AlignedContext(CONTEXT);

pub fn answer_gone_calls(blake3_hex: &str, base: usize) -> bool {
    let off = std::env::var("LEILA_GONE_CALLS").is_ok_and(|v| v.trim() == "0");
    if off || !blake3_hex.eq_ignore_ascii_case(RETAIL_BUILD) || base == 0 {
        return false;
    }
    let size = read(base + 0x3c).and_then(|at| read(base + u32::from_le_bytes(at) as usize + 0x50)).map_or(0, u32::from_le_bytes);
    IMAGE[1].store(base + size as usize, Ordering::Relaxed);
    IMAGE[0].store(base, Ordering::Release);
    size != 0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ByTable {
    length: usize,
    register: u8,
    displacement: i32,
    jump: bool,
}

fn by_table(code: &[u8]) -> Option<ByTable> {
    let (rex, rest) = match code {
        [rex @ 0x40..=0x4F, rest @ ..] => (*rex, rest),
        rest => (0, rest),
    };
    let &[0xFF, operand, ref tail @ ..] = rest else { return None };
    let jump = match (operand >> 3) & 7 {
        2 => false,
        4 => true,
        _ => return None,
    };
    let base = operand & 7;
    let (displacement, bytes) = match operand >> 6 {
        _ if base == 4 => return None,
        1 => (i32::from(*tail.first()? as i8), 1),
        2 => (i32::from_le_bytes(*tail.first_chunk()?), 4),
        _ => return None,
    };
    Some(ByTable {
        length: code.len() - tail.len() + bytes,
        register: base | ((rex & 1) << 3),
        displacement,
        jump,
    })
}

fn gpr(context: &CONTEXT, n: u8) -> u64 {
    match n & 15 {
        0 => context.Rax,
        1 => context.Rcx,
        2 => context.Rdx,
        3 => context.Rbx,
        4 => context.Rsp,
        5 => context.Rbp,
        6 => context.Rsi,
        7 => context.Rdi,
        8 => context.R8,
        9 => context.R9,
        10 => context.R10,
        11 => context.R11,
        12 => context.R12,
        13 => context.R13,
        14 => context.R14,
        _ => context.R15,
    }
}

fn read<const N: usize>(at: usize) -> Option<[u8; N]> {
    let (mut bytes, mut copied) = ([0u8; N], 0usize);
    let ok = unsafe {
        ReadProcessMemory(
            GetCurrentProcess(),
            at as *const _,
            bytes.as_mut_ptr().cast(),
            N,
            &mut copied,
        )
    };
    (ok != 0 && copied == N).then_some(bytes)
}

fn word(at: usize) -> Option<usize> {
    read(at).map(usize::from_le_bytes)
}

fn is_an_address(word: usize) -> bool {
    matches!((word as i64) >> 47, 0 | -1)
}

fn goes_to(image: &Range<usize>, context: &CONTEXT, call: ByTable) -> Option<(usize, usize)> {
    let table = gpr(context, call.register) as usize;
    let whole = table.is_multiple_of(8) && call.displacement > 0 && call.displacement % 8 == 0;
    if !whole || !image.contains(&table) || word(context.Rcx as usize) != Some(table) {
        return None;
    }
    Some((table, word(table + call.displacement as usize)?))
}

struct Faulted {
    at: usize,
    table: usize,
    on: usize,
    back: usize,
}

fn at_the_call(image: &Range<usize>, context: &CONTEXT) -> Option<Faulted> {
    let at = context.Rip as usize;
    let call = by_table(&read::<LONGEST>(at)?)?;
    let (table, to) = goes_to(image, context, call)?;
    if is_an_address(to) {
        return None;
    }
    if !call.jump {
        return Some(Faulted { at, table, on: at + call.length, back: 0 });
    }
    let on = word(context.Rsp as usize)?;
    image.contains(&on).then_some(Faulted { at, table, on, back: 1 })
}

fn past_the_call(image: &Range<usize>, context: &CONTEXT) -> Option<Faulted> {
    let on = word(context.Rsp as usize)?;
    if !image.contains(&on) {
        return None;
    }
    (3..=LONGEST).find_map(|length| {
        let at = on - length;
        let code = read::<LONGEST>(at)?;
        let call = by_table(&code[..length]).filter(|call| call.length == length && !call.jump)?;
        let (table, to) = goes_to(image, context, call)?;
        (to == context.Rip as usize).then_some(Faulted { at, table, on, back: 1 })
    })
}

struct Asked {
    thread: u32,
    function: usize,
    stack: usize,
    when: Instant,
}

static ASKED: Mutex<Vec<Asked>> = Mutex::new(Vec::new());
const MOST_ASKED: usize = 64;

fn own_stack() -> Range<usize> {
    let (mut low, mut high) = (0usize, 0usize);
    unsafe { GetCurrentThreadStackLimits(&mut low, &mut high) };
    low..high.saturating_sub(8)
}

fn function_of(at: usize) -> Option<usize> {
    let mut image_base = 0u64;
    let function = unsafe { RtlLookupFunctionEntry(at as u64, &mut image_base, null_mut()) };
    (!function.is_null()).then(|| image_base as usize + unsafe { (*function).BeginAddress } as usize)
}

fn to_the_caller(c: &mut CONTEXT, stack: &Range<usize>) -> bool {
    let sp = c.Rsp as usize;
    if !stack.contains(&sp) {
        return false;
    }
    let mut image_base = 0u64;
    let function = unsafe { RtlLookupFunctionEntry(c.Rip, &mut image_base, null_mut()) };
    if function.is_null() {
        c.Rip = unsafe { (sp as *const u64).read() };
        c.Rsp += 8;
    } else {
        let (mut handler, mut frame) = (null_mut(), 0u64);
        unsafe {
            RtlVirtualUnwind(
                UNW_FLAG_NHANDLER,
                image_base,
                c.Rip,
                function,
                c,
                &mut handler,
                &mut frame,
                null_mut(),
            );
        }
    }
    c.Rip != 0
}

fn one_more(lately: &AtomicU64, now: u64) -> bool {
    let next = |was: u64| match (was >> 16 == now, was & 0xFFFF) {
        (true, 0xFFFF) => was,
        (true, _) => was + 1,
        (false, _) => (now << 16) | 1,
    };
    let was = lately
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |was| Some(next(was)))
        .unwrap_or_default();
    next(was) & 0xFFFF <= MOST_IN_A_SECOND
}

fn answered_nothing(context: &mut CONTEXT) {
    context.Rax = 0;
    context.Anonymous.Anonymous.Xmm0 = M128A { Low: 0, High: 0 };
}

fn leave_out(image: &Range<usize>, context: &mut CONTEXT, faulted: &Faulted) {
    context.Rip = faulted.on as u64;
    context.Rsp += 8 * faulted.back as u64;
    answered_nothing(context);
    if let (Some(function), Ok(mut asked)) = (function_of(faulted.on), ASKED.try_lock()) {
        let thread = unsafe { GetCurrentThreadId() };
        asked.retain(|a| a.thread != thread && a.when.elapsed() < SOON);
        if asked.len() < MOST_ASKED {
            asked.push(Asked { thread, function, stack: context.Rsp as usize, when: Instant::now() });
        }
    }
    let times = LEFT_OUT.fetch_add(1, Ordering::Relaxed) + 1;
    let [at, table] = [faulted.at, faulted.table].map(|a| a - image.start);
    if times.is_power_of_two() {
        tracing::warn!(
            times,
            "a call at title+{at:#x} by the table title+{table:#x} on an object that is gone: left out, answered 0 (LEILA_GONE_CALLS=0: not)"
        );
    }
}

fn end_the_one_that_asked(image: &Range<usize>, context: &mut CONTEXT) -> bool {
    let thread = unsafe { GetCurrentThreadId() };
    let asked = match ASKED.try_lock() {
        Ok(mut all) => all.iter().position(|a| a.thread == thread).map(|at| all.swap_remove(at)),
        Err(_) => None,
    };
    let Some(asked) = asked.filter(|a| a.when.elapsed() < SOON) else {
        return false;
    };
    let stack = own_stack();
    let mut at = AlignedContext(*context);
    for _ in 0..FRAMES {
        let c = &mut at.0;
        if !image.contains(&(c.Rip as usize)) {
            return false;
        }
        let there = function_of(c.Rip as usize) == Some(asked.function) && c.Rsp as usize == asked.stack;
        if !to_the_caller(c, &stack) {
            return false;
        }
        if there {
            if !image.contains(&(c.Rip as usize)) {
                return false;
            }
            *context = *c;
            answered_nothing(context);
            let times = ENDED.fetch_add(1, Ordering::Relaxed) + 1;
            if times.is_power_of_two() {
                tracing::warn!(
                    times,
                    "what asked an object that is gone used the 0 as an address: it ends with 0 as well"
                );
            }
            return true;
        }
    }
    false
}

fn answer(image: &Range<usize>, record: &EXCEPTION_RECORD, context: &mut CONTEXT) -> bool {
    if image.start == 0 || record.ExceptionCode != EXCEPTION_ACCESS_VIOLATION || record.NumberParameters < 2 {
        return false;
    }
    let [doing, at] = [record.ExceptionInformation[0], record.ExceptionInformation[1]];
    let faulted = match doing {
        READ if at == usize::MAX && image.contains(&(context.Rip as usize)) => at_the_call(image, context),
        EXECUTE if at == context.Rip as usize => past_the_call(image, context),
        _ => None,
    };
    match faulted {
        Some(faulted) => {
            let few = one_more(&LATELY, unsafe { GetTickCount64() } / 1_000);
            if few {
                leave_out(image, context, &faulted);
            }
            few
        }
        None => at < NO_ADDRESS && end_the_one_that_asked(image, context),
    }
}

pub(crate) fn recover(record: &EXCEPTION_RECORD, context: &mut CONTEXT) -> bool {
    let start = IMAGE[0].load(Ordering::Acquire);
    answer(&(start..IMAGE[1].load(Ordering::Relaxed)), record, context)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicPtr;
    use windows_sys::Win32::System::Diagnostics::Debug::{
        AddVectoredExceptionHandler, EXCEPTION_CONTINUE_EXECUTION, EXCEPTION_CONTINUE_SEARCH,
        EXCEPTION_POINTERS, IMAGE_RUNTIME_FUNCTION_ENTRY, IMAGE_RUNTIME_FUNCTION_ENTRY_0,
        RemoveVectoredExceptionHandler, RtlAddFunctionTable,
    };
    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READWRITE, PAGE_READWRITE, VirtualAlloc,
    };

    #[test]
    fn a_call_by_a_table_is_told_from_the_others() {
        let of = |length, register, displacement, jump| {
            Some(ByTable { length, register, displacement, jump })
        };
        assert_eq!(by_table(&[0xFF, 0x50, 0x10, 0xCC, 0xCC, 0xCC, 0xCC]), of(3, 0, 0x10, false));
        assert_eq!(by_table(&[0x41, 0xFF, 0x52, 0x08]), of(4, 10, 8, false));
        assert_eq!(by_table(&[0xFF, 0x90, 0x00, 0x02, 0x00, 0x00]), of(6, 0, 0x200, false));
        assert_eq!(by_table(&[0x48, 0xFF, 0xA0, 0x00, 0x01, 0x00, 0x00]), of(7, 0, 0x100, true));
        for other in [
            &[0xFF, 0x15, 0x00, 0x00, 0x00, 0x00][..],
            &[0xFF, 0x54, 0x24, 0x08],
            &[0xFF, 0xD0],
            &[0xFF, 0x10],
            &[0xFF, 0x40, 0x08],
            &[0xE8, 0x00, 0x00, 0x00, 0x00],
            &[0x8B, 0x40, 0x08],
            &[0xFF, 0x90, 0x00, 0x02],
            &[0x41],
            &[],
        ] {
            assert_eq!(by_table(other), None, "{other:02x?}");
        }
    }

    #[test]
    fn a_loop_of_such_calls_is_not_answered_for_ever() {
        let lately = AtomicU64::new(0);
        for _ in 0..MOST_IN_A_SECOND {
            assert!(one_more(&lately, 7));
        }
        for _ in 0..70_000 {
            assert!(!one_more(&lately, 7));
        }
        assert_eq!(lately.load(Ordering::Relaxed) >> 16, 7);
        assert!(one_more(&lately, 8));
        assert_eq!(lately.load(Ordering::Relaxed), (8 << 16) | 1);
    }

    #[test]
    fn only_addresses_are_addresses() {
        assert!(is_an_address(0) && is_an_address(0x7FFF_FFFF_FFFF) && is_an_address(usize::MAX));
        assert!(!is_an_address(0x3F80_0000_4170_0000) && !is_an_address(0x8000_0000_0000));
    }

    const ASKS: usize = 0x000;
    const ASKS_BY_ANOTHER: usize = 0x040;
    const HANDS_ON: usize = 0x080;
    const USES: usize = 0x0C0;
    const CALLS_USES: usize = 0x100;
    const NINE: usize = 0x140;
    const READS: usize = 0x180;
    const PASSES_ON: usize = 0x1C0;
    const UNWIND: usize = 0x400;
    const TABLES: usize = 0x800;
    const SIZE: usize = 0x1000;

    static AT: AtomicUsize = AtomicUsize::new(0);
    static HANDLER: AtomicPtr<core::ffi::c_void> = AtomicPtr::new(std::ptr::null_mut());

    unsafe extern "system" fn faults(info: *mut EXCEPTION_POINTERS) -> i32 {
        let (record, context) = unsafe { (&*(*info).ExceptionRecord, &mut *(*info).ContextRecord) };
        let start = AT.load(Ordering::Acquire);
        if answer(&(start..start + SIZE), record, context) {
            EXCEPTION_CONTINUE_EXECUTION
        } else {
            EXCEPTION_CONTINUE_SEARCH
        }
    }

    fn synthetic_image() -> usize {
        let base = unsafe { VirtualAlloc(std::ptr::null(), SIZE, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE) } as usize;
        assert_ne!(base, 0);
        let put = |at: usize, bytes: &[u8]| unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), (base + at) as *mut u8, bytes.len());
        };
        put(0, &[0xCC; UNWIND]);
        put(
            ASKS,
            &[0x48, 0x83, 0xEC, 0x28, 0x48, 0x8B, 0x01, 0xFF, 0x50, 0x10, 0x83, 0xC0, 0x05, 0x48, 0x83, 0xC4, 0x28, 0xC3],
        );
        put(
            ASKS_BY_ANOTHER,
            &[
                0x48, 0x83, 0xEC, 0x28, 0x4C, 0x8B, 0x11, 0x41, 0xFF, 0x92, 0x10, 0x00, 0x00, 0x00, 0x83, 0xC0, 0x05, 0x48,
                0x83, 0xC4, 0x28, 0xC3,
            ],
        );
        put(HANDS_ON, &[0x48, 0x8B, 0x01, 0x48, 0xFF, 0x60, 0x10]);
        put(
            USES,
            &[
                0x53, 0x48, 0x83, 0xEC, 0x20, 0xBB, 0x63, 0x00, 0x00, 0x00, 0x48, 0x8B, 0x01, 0xFF, 0x50, 0x10, 0x8B, 0x40,
                0x08, 0x48, 0x83, 0xC4, 0x20, 0x5B, 0xC3,
            ],
        );
        for (at, to) in [(CALLS_USES, USES), (CALLS_USES + 0x20, HANDS_ON)] {
            let [a, b, c, d] = ((to as i32) - (at as i32 + 15)).to_le_bytes();
            put(
                at,
                &[
                    0x53, 0x48, 0x83, 0xEC, 0x20, 0xBB, 0x07, 0x00, 0x00, 0x00, 0xE8, a, b, c, d, 0x01, 0xD8, 0x48, 0x83,
                    0xC4, 0x20, 0x5B, 0xC3,
                ],
            );
        }
        put(NINE, &[0xB8, 0x09, 0x00, 0x00, 0x00, 0xC3]);
        put(READS, &[0x8B, 0x01, 0xC3]);
        put(PASSES_ON, &[0x48, 0x83, 0xEC, 0x28, 0x90, 0x90, 0x90, 0x90, 0x48, 0x83, 0xC4, 0x28, 0xC3]);
        put(UNWIND, &[0x01, 0x04, 0x01, 0x00, 0x04, 0x42, 0x00, 0x00]);
        put(UNWIND + 8, &[0x01, 0x05, 0x02, 0x00, 0x05, 0x32, 0x01, 0x30]);
        let function = |at: usize, len: usize, unwind: usize| IMAGE_RUNTIME_FUNCTION_ENTRY {
            BeginAddress: at as u32,
            EndAddress: (at + len) as u32,
            Anonymous: IMAGE_RUNTIME_FUNCTION_ENTRY_0 { UnwindInfoAddress: unwind as u32 },
        };
        let functions = Box::leak(Box::new([
            function(ASKS, 0x12, UNWIND),
            function(ASKS_BY_ANOTHER, 0x16, UNWIND),
            function(USES, 0x19, UNWIND + 8),
            function(CALLS_USES, 0x17, UNWIND + 8),
            function(CALLS_USES + 0x20, 0x17, UNWIND + 8),
            function(PASSES_ON, 0x0D, UNWIND),
        ]));
        assert!(unsafe { RtlAddFunctionTable(functions.as_ptr(), functions.len() as u32, base as u64) });
        base
    }

    #[test]
    fn a_call_on_an_object_already_let_go_of_is_left_out() {
        let base = synthetic_image();
        AT.store(base, Ordering::Release);
        HANDLER.store(unsafe { AddVectoredExceptionHandler(1, Some(faults)) }, Ordering::Relaxed);
        let data = unsafe { VirtualAlloc(std::ptr::null(), SIZE, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) } as usize;
        let object = |n: usize, third: usize| {
            let table = base + TABLES + 0x40 * n;
            for (k, slot) in [base + NINE, base + NINE, third].into_iter().enumerate() {
                unsafe { ((table + 8 * k) as *mut usize).write(slot) };
            }
            let object = Box::leak(Box::new([table, 0, 0, 0]));
            std::ptr::from_ref(object) as usize
        };
        let (numbers, no_code, none, whole) = (
            object(0, 0x3F80_0000_4170_0000),
            object(1, data),
            object(2, 0),
            object(3, base + NINE),
        );
        let run = |at: usize, on: usize| {
            let f = unsafe { std::mem::transmute::<usize, extern "system" fn(usize) -> u32>(base + at) };
            f(on)
        };
        for at in [ASKS, ASKS_BY_ANOTHER] {
            assert_eq!(run(at, whole), 14);
            for gone in [numbers, no_code, none] {
                assert_eq!(run(at, gone), 5, "resumes after skipped call with 0");
            }
        }
        assert_eq!(run(CALLS_USES + 0x20, whole), 16);
        assert_eq!(run(CALLS_USES + 0x20, numbers), 7);
        let before = ENDED.load(Ordering::Relaxed);
        for gone in [numbers, no_code, none] {
            assert_eq!(run(CALLS_USES, gone), 7);
        }
        assert_eq!(ENDED.load(Ordering::Relaxed), before + 3);
        assert!(ASKED.lock().unwrap_or_else(|e| e.into_inner()).iter().all(|a| a.function != base + USES));
        unsafe { RemoveVectoredExceptionHandler(HANDLER.load(Ordering::Relaxed)) };

        let mut c = AlignedContext(unsafe { std::mem::zeroed() });
        let mut r: EXCEPTION_RECORD = unsafe { std::mem::zeroed() };
        (r.ExceptionCode, r.NumberParameters, r.ExceptionInformation[1]) = (EXCEPTION_ACCESS_VIOLATION, 2, usize::MAX);
        let own = [0usize; 8];
        c.0.Rsp = own.as_ptr() as u64;
        let image = base..base + SIZE;
        for (at, table, on) in [
            (ASKS + 7, base + TABLES, whole),
            (ASKS + 7, base + TABLES + 0xC0, whole),
            (ASKS + 7, data, numbers),
            (READS, base + TABLES, numbers),
        ] {
            (c.0.Rip, c.0.Rax, c.0.Rcx) = ((base + at) as u64, table as u64, on as u64);
            assert!(!answer(&image, &r, &mut c.0), "{at:#x}");
            assert_eq!(c.0.Rip as usize, base + at);
        }
        (c.0.Rip, c.0.Rax, c.0.Rcx) = ((base + ASKS + 7) as u64, (base + TABLES) as u64, numbers as u64);
        assert!(!answer(&(0..0), &r, &mut c.0), "disabled guard ignores all faults");
        assert!(answer(&image, &r, &mut c.0));
        assert_eq!((c.0.Rip as usize, c.0.Rax), (base + ASKS + 10, 0));

        let mut own = [0usize; 16];
        own[0] = base + PASSES_ON + 8;
        own[6] = base + CALLS_USES + 15;
        let here = own.as_ptr() as usize;
        r.ExceptionInformation[1] = 0;
        for (whole_range, ends) in [
            (base..base + SIZE, true),
            (base..base + READS, false),
            (base + PASSES_ON..base + SIZE, false),
        ] {
            let mut all = ASKED.lock().unwrap_or_else(|e| e.into_inner());
            all.clear();
            let thread = unsafe { GetCurrentThreadId() };
            all.push(Asked { thread, function: base + PASSES_ON, stack: here + 8, when: Instant::now() });
            drop(all);
            (c.0.Rip, c.0.Rsp, c.0.Rax) = ((base + READS) as u64, here as u64, 5);
            assert_eq!(answer(&whole_range, &r, &mut c.0), ends);
            let after = if ends { (base + CALLS_USES + 15, here + 7 * 8, 0) } else { (base + READS, here, 5) };
            assert_eq!((c.0.Rip as usize, c.0.Rsp as usize, c.0.Rax), after);
        }
    }
}
