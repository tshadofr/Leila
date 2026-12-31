use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use leila_hle::modules::d3d12x::{self, Prepared};

use crate::Console;

const ANSWER_WITHIN: Duration = Duration::from_millis(3000);
const TELL_EVERY: Duration = Duration::from_secs(2);
const LOOK_EVERY: Duration = Duration::from_secs(1);
const SAMPLE_EVERY: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    Info,
    Prepare,
}

pub fn asked(args: Vec<std::ffi::OsString>) -> Result<(Vec<std::ffi::OsString>, Option<Ask>), ()> {
    let (mut info, mut prepare) = (false, false);
    let rest = args
        .into_iter()
        .filter(|arg| match arg.to_str() {
            Some("--port-info") => {
                info = true;
                false
            }
            Some("--port-prepare") => {
                prepare = true;
                false
            }
            _ => true,
        })
        .collect();
    match (info, prepare) {
        (true, true) => Err(()),
        (true, false) => Ok((rest, Some(Ask::Info))),
        (false, true) => Ok((rest, Some(Ask::Prepare))),
        (false, false) => Ok((rest, None)),
    }
}

#[cfg(windows)]
pub struct Out(Option<std::fs::File>);

#[cfg(windows)]
impl Out {
    pub fn take() -> Self {
        use std::os::windows::io::FromRawHandle;
        use windows_sys::Win32::System::Console::{GetStdHandle, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle};
        unsafe {
            let out = GetStdHandle(STD_OUTPUT_HANDLE);
            SetStdHandle(STD_OUTPUT_HANDLE, GetStdHandle(STD_ERROR_HANDLE));
            let there = !out.is_null() && out as isize != -1;
            Self(there.then(|| std::fs::File::from_raw_handle(out as _)))
        }
    }

    fn line(&mut self, json: &str) -> bool {
        self.0.as_mut().is_some_and(|out| out.write_all(format!("{json}\n").as_bytes()).and_then(|()| out.flush()).is_ok())
    }
}

#[cfg(not(windows))]
pub struct Out;

#[cfg(not(windows))]
impl Out {
    pub fn take() -> Self {
        Self
    }

    fn line(&mut self, json: &str) -> bool {
        let mut out = std::io::stdout().lock();
        out.write_all(format!("{json}\n").as_bytes()).and_then(|()| out.flush()).is_ok()
    }
}

pub struct Of<'a> {
    pub exe: &'a Path,
    pub console: Option<Console>,
    pub native: bool,
}

enum Value {
    Text(String),
    On(bool),
}

fn text(value: &str) -> String {
    let mut out = String::from("\"");
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn small(file: &Path, console: Option<Console>) -> bool {
    match console {
        Some(console) => console == Console::SeriesS,
        None => leila_hle::settings::chosen_console(file) == Some(true),
    }
}

fn settings(file: &Path, console: Option<Console>, native: bool) -> Vec<(&'static str, Value)> {
    let small = small(file, console);
    let chosen = |key: &str| leila_hle::settings::start_choice(file, key);
    let upscaler = chosen("upscaler").unwrap_or_else(|| "off".into());
    let frames = chosen("frame_generation").filter(|v| upscaler != "off" && v != "off");
    let mut out = vec![
        ("console", Value::Text(if small { "series-s" } else { "series-x" }.into())),
        ("renderer", Value::Text(if native { "native" } else { "classic" }.into())),
        ("upscaler", Value::Text(upscaler.clone())),
        ("frame_generation", Value::On(frames.is_some())),
    ];
    if upscaler != "off"
        && let Some(mode) = chosen("upscaler_mode")
    {
        out.push(("upscaler_mode", Value::Text(mode)));
    }
    if let Some(frames) = frames {
        out.push(("frame_generation_factor", Value::Text(frames)));
        if let Some(by) = chosen("frame_generator") {
            out.push(("frame_generator", Value::Text(by)));
        }
    }
    for key in ["resolution", "frame_rate", "rt_directional_shadows", "rt_local_shadows"] {
        if let Some(value) = chosen(key) {
            out.push((key, Value::Text(value)));
        }
    }
    out.push(("extra_ray_tracing", Value::On(chosen("rt_quality").is_some_and(|v| v != "off"))));
    out
}

fn about(settings: &[(&'static str, Value)]) -> String {
    let build = crate::header::build_name();
    let commit = crate::header::commit();
    let mut out = format!("{{\"schema_version\":1,\"port\":\"leila\",\"version\":{}", text(build));
    if commit.len() >= 7 && commit.bytes().all(|b| b.is_ascii_hexdigit()) {
        out.push_str(&format!(",\"commit\":{}", text(commit)));
    }
    let rows: Vec<String> = settings
        .iter()
        .map(|(key, value)| match value {
            Value::Text(v) => format!("{}:{}", text(key), text(v)),
            Value::On(v) => format!("{}:{v}", text(key)),
        })
        .collect();
    out.push_str(&format!(",\"settings\":{{{}}}", rows.join(",")));
    out
}

fn state(p: &Prepared) -> &'static str {
    if p.ready == 0 {
        "empty"
    } else if p.ready >= p.total && p.failed == 0 {
        "ready"
    } else {
        "partial"
    }
}

fn preparation(p: Option<&Prepared>) -> String {
    let Some(p) = p else { return "\"preparation\":{\"state\":\"unknown\"}".into() };
    let mut out = format!("\"preparation\":{{\"state\":\"{}\"", state(p));
    if p.total > 0 {
        out.push_str(&format!(
            ",\"pipelines_total\":{},\"pipelines_ready\":{},\"pipelines_failed\":{},\"pipelines_unsupported\":{}",
            p.total, p.ready, p.failed, p.unsupported
        ));
    }
    out.push('}');
    out
}

struct Place {
    cfg: leila_core::Config,
    settings: PathBuf,
}

fn place(of: &Of<'_>) -> anyhow::Result<Place> {
    d3d12x::on_unsupported(refused);
    crate::run::menu_choices(of.exe, None, None);
    crate::play::default_allow_no_rt();
    let cfg = leila_core::Config::load()?;
    let folder = of.exe.parent().unwrap_or(Path::new("."));
    let manifest = std::fs::read_to_string(folder.join("MicrosoftGame.config")).unwrap_or_default();
    let title = leila_hle::runtime::Title::from_manifest(&manifest);
    let settings = cfg.data_dir.join(format!("{:08X}", title.id)).join("settings.ini");
    leila_hle::settings::rays_as_chosen(&settings);
    leila_hle::settings::console_from_command_line(of.console.is_some());
    leila_hle::console::set(if small(&settings, of.console) {
        leila_hle::console::Console::SeriesS
    } else {
        leila_hle::console::Console::SeriesX
    });
    Ok(Place { cfg, settings })
}

static REFUSED: AtomicBool = AtomicBool::new(false);

fn refused() -> ! {
    REFUSED.store(true, Ordering::Release);
    loop {
        std::thread::park();
    }
}

fn counted(place: Place, within: Option<Duration>) -> Option<Prepared> {
    let began = Instant::now();
    let (tell, told) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let counted = open(&place).map(|()| d3d12x::prepared());
        if let Err(e) = &counted {
            eprintln!("{}", leila_core::redact::text(&format!("port: the shader folder cannot be used: {e:#}")));
        }
        let _ = tell.send(counted.ok().flatten());
    });
    loop {
        match told.recv_timeout(Duration::from_millis(50)) {
            Ok(counted) => return counted,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return None,
            Err(_) if REFUSED.load(Ordering::Acquire) || within.is_some_and(|limit| began.elapsed() >= limit) => return None,
            Err(_) => {}
        }
    }
}

fn open(place: &Place) -> anyhow::Result<()> {
    let pipelines = crate::run::pipelines_dir(&place.cfg, &place.settings)?;
    d3d12x::use_shader_cache(place.cfg.cache_subdir("shaders")?, pipelines);
    d3d12x::shader_replace::open().map_err(anyhow::Error::msg)
}

pub fn answer(ask: Ask, of: &Of<'_>, out: &mut Out) -> i32 {
    match ask {
        Ask::Info => info(of, out),
        Ask::Prepare => prepare(of, out),
    }
}

fn info(of: &Of<'_>, out: &mut Out) -> i32 {
    let began = Instant::now();
    let place = match place(of) {
        Ok(place) => place,
        Err(e) => {
            eprintln!("{}", leila_core::redact::text(&format!("port info: {e:#}")));
            return 1;
        }
    };
    let head = about(&settings(&place.settings, of.console, of.native));
    let counted = if of.native {
        None
    } else {
        counted(place, Some(ANSWER_WITHIN.saturating_sub(began.elapsed())))
    };
    i32::from(!out.line(&format!("{head},{}}}", preparation(counted.as_ref()))))
}

fn prepare(of: &Of<'_>, out: &mut Out) -> i32 {
    if of.native {
        out.line(&format!("{{\"schema_version\":1,{}}}", preparation(None)));
        return 2;
    }
    unsafe { std::env::set_var("LEILA_PRELOAD", "1") };
    let first = match place(of) {
        Ok(place) => counted(place, None),
        Err(e) => {
            eprintln!("{}", leila_core::redact::text(&format!("port prepare: {e:#}")));
            None
        }
    };
    let line = |p: Option<&Prepared>| format!("{{\"schema_version\":1,{}}}", preparation(p));
    let Some(first) = first else {
        out.line(&line(None));
        return if REFUSED.load(Ordering::Acquire) { 2 } else { 1 };
    };
    if state(&first) == "ready" || first.total == 0 {
        out.line(&line(Some(&first)));
        return i32::from(state(&first) != "ready");
    }
    let done = AtomicBool::new(false);
    let finished = AtomicU64::new(0);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            while !done.load(Ordering::Acquire) {
                let mut now = first;
                now.failed = d3d12x::preload_failed();
                now.ready = so_far(&first, finished.load(Ordering::Relaxed), now.failed);
                if !out.line(&line(Some(&now))) {
                    std::process::exit(1);
                }
                std::thread::park_timeout(TELL_EVERY);
            }
        });
        d3d12x::preload_list(&mut |made, _| finished.store(made, Ordering::Relaxed));
        done.store(true, Ordering::Release);
    });
    let mut last = d3d12x::prepared().unwrap_or(first);
    last.failed = d3d12x::preload_failed().min(last.total - last.ready.min(last.total));
    out.line(&line(Some(&last)));
    i32::from(state(&last) != "ready")
}

pub fn leave(code: i32) -> ! {
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
    unsafe { TerminateProcess(GetCurrentProcess(), code as u32) };
    std::process::exit(code)
}

fn so_far(first: &Prepared, finished: u64, failed: u64) -> u64 {
    let last = first.total.saturating_sub(failed + 1);
    finished.saturating_sub(failed + first.unsupported).max(first.ready).min(last.max(first.ready))
}

fn given(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from)
}

pub fn publish(file: &Path, console: Console, native: bool) {
    let json = format!("{}}}\n", about(&settings(file, Some(console), native)));
    let own = given("BENCHMARK_PORT_MANIFEST");
    if let Some(to) = &own {
        write(to, &json);
    }
    let _ = std::thread::Builder::new().name("leila-port-metrics".into()).spawn(move || follow(&json, own.is_none(), !native));
}

fn write(to: &Path, json: &str) {
    if let Err(e) = std::fs::write(to, json) {
        tracing::warn!(error = %e, "port.json could not be written");
    }
}

fn follow(json: &str, manifest: bool, counts: bool) {
    let mut now: Option<(PathBuf, Option<std::fs::File>)> = None;
    loop {
        if let Some(folder) = given("BENCHMARK_METRICS_DIR")
            && now.as_ref().is_none_or(|(at, _)| *at != folder)
        {
            let _ = std::fs::create_dir_all(&folder);
            if manifest {
                write(&folder.join("port.json"), json);
            }
            let open = || std::fs::OpenOptions::new().create(true).append(true).open(folder.join("leila.jsonl")).ok();
            let file = if counts { open() } else { None };
            now = Some((folder, file));
        }
        match now.as_mut().and_then(|(_, file)| file.as_mut()) {
            Some(file) => {
                let _ = file.write_all(sample().as_bytes());
                std::thread::sleep(SAMPLE_EVERY);
            }
            None => std::thread::sleep(LOOK_EVERY),
        }
    }
}

#[cfg(windows)]
fn now_ns() -> u64 {
    use windows_sys::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
    let (mut ticks, mut each) = (0i64, 0i64);
    unsafe {
        QueryPerformanceCounter(&mut ticks);
        QueryPerformanceFrequency(&mut each);
    }
    (i128::from(ticks) * 1_000_000_000 / i128::from(each.max(1))) as u64
}

#[cfg(not(windows))]
fn now_ns() -> u64 {
    static FROM: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    FROM.get_or_init(Instant::now).elapsed().as_nanos() as u64
}

fn sample() -> String {
    let (pending, compiled) = d3d12x::pipeline_work();
    let at = now_ns();
    format!(
        "{{\"metric\":\"render.pending_pipelines\",\"value\":{pending},\"qpc_ns\":{at}}}\n\
         {{\"metric\":\"render.pipelines_compiled\",\"value\":{compiled},\"qpc_ns\":{at}}}\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<std::ffi::OsString> {
        list.iter().map(Into::into).collect()
    }

    fn counts(total: u64, ready: u64, failed: u64) -> Prepared {
        Prepared { total, ready, failed, unsupported: 3 }
    }

    #[test]
    fn the_flags_are_taken_from_any_place() {
        let (rest, ask) = asked(args(&["leila", "run", "g.exe", "--execute", "--", "-x", "--port-info"])).unwrap();
        assert_eq!(ask, Some(Ask::Info));
        assert_eq!(rest, args(&["leila", "run", "g.exe", "--execute", "--", "-x"]));
        assert_eq!(asked(args(&["leila", "--port-prepare", "run"])).unwrap().1, Some(Ask::Prepare));
        assert_eq!(asked(args(&["leila", "run"])).unwrap().1, None);
        assert!(asked(args(&["leila", "--port-info", "--port-prepare"])).is_err());
    }

    #[test]
    fn a_state_is_ready_only_when_nothing_is_missing() {
        assert_eq!(state(&counts(0, 0, 0)), "empty");
        assert_eq!(state(&counts(10, 0, 0)), "empty");
        assert_eq!(state(&counts(10, 9, 0)), "partial");
        assert_eq!(state(&counts(10, 9, 1)), "partial");
        assert_eq!(state(&counts(10, 10, 0)), "ready");
        assert_eq!(preparation(None), "\"preparation\":{\"state\":\"unknown\"}");
        assert_eq!(preparation(Some(&counts(0, 0, 0))), "\"preparation\":{\"state\":\"empty\"}");
    }

    #[test]
    fn progress_never_goes_back_or_says_ready_early() {
        let first = counts(100, 40, 0);
        assert_eq!(so_far(&first, 0, 0), 40);
        assert_eq!(so_far(&first, 60, 2), 55);
        assert_eq!(so_far(&first, 103, 0), 99);
        assert_eq!(so_far(&counts(10, 10, 0), 0, 0), 10);
    }

    #[test]
    fn the_answer_is_one_line_with_the_settings_in_it() {
        let json = about(&[("console", Value::Text("series-s".into())), ("frame_generation", Value::On(false))]);
        assert!(json.starts_with("{\"schema_version\":1,\"port\":\"leila\",\"version\":"), "{json}");
        assert!(json.ends_with(",\"settings\":{\"console\":\"series-s\",\"frame_generation\":false}"), "{json}");
        assert_eq!(text("a\"b\\c\n"), "\"a\\\"b\\\\c\\u000a\"");
    }
}
