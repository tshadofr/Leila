use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Dxgi::IDXGISwapChain3;

const HOLD: Duration = Duration::from_secs(2);
const SMOOTH: f32 = 0.05;
const SHARE: f32 = 0.95;
const UP_ROOM: f32 = 0.97;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Aim {
    Off,
    Refresh,
    Fps(u32),
}

fn parse(value: Option<&str>) -> Aim {
    let Some(text) = value.map(|v| v.trim().to_ascii_lowercase()) else { return Aim::Off };
    match text.as_str() {
        "" | "0" | "off" | "false" | "no" => Aim::Off,
        "1" | "on" | "true" | "yes" | "auto" => Aim::Refresh,
        _ => match text.parse::<u32>() {
            Ok(fps) if (30..=1000).contains(&fps) => Aim::Fps(fps),
            _ => {
                tracing::warn!(value = text, "LEILA_FG_DYNAMIC: expected 1 (the refresh rate) or 30 to 1000 fps; off");
                Aim::Off
            }
        },
    }
}

fn aim() -> Aim {
    static AIM: OnceLock<Aim> = OnceLock::new();
    *AIM.get_or_init(|| {
        let aim = parse(std::env::var("LEILA_FG_DYNAMIC").ok().as_deref());
        if aim != Aim::Off {
            tracing::info!(?aim, "frame generation: dynamic count (LEILA_FG_DYNAMIC); the setting is the most it picks");
        }
        aim
    })
}

pub(crate) fn on() -> bool {
    aim() != Aim::Off
}

fn refresh(swap_chain: &IDXGISwapChain3) -> Option<u32> {
    static HZ: OnceLock<Option<u32>> = OnceLock::new();
    *HZ.get_or_init(|| {
        let hz = unsafe { monitor_hz(swap_chain) };
        match hz {
            Some(hz) => tracing::info!(hz, "frame generation: dynamic count aims at 95% of the monitor's refresh rate"),
            None => tracing::warn!("frame generation: the monitor's refresh rate is unknown; dynamic count off (LEILA_FG_DYNAMIC=<fps> names one)"),
        }
        hz
    })
}

unsafe fn monitor_hz(swap_chain: &IDXGISwapChain3) -> Option<u32> {
    use windows::Win32::Graphics::Gdi::{
        DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO,
        MONITORINFOEXW, MonitorFromWindow,
    };
    use windows::core::PCWSTR;
    unsafe {
        let hwnd = swap_chain.GetHwnd().ok()?;
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if !GetMonitorInfoW(monitor, (&raw mut info).cast::<MONITORINFO>()).as_bool() {
            return None;
        }
        let mut mode = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
        if !EnumDisplaySettingsW(PCWSTR(info.szDevice.as_ptr()), ENUM_CURRENT_SETTINGS, &mut mode).as_bool() {
            return None;
        }
        (mode.dmDisplayFrequency > 1).then_some(mode.dmDisplayFrequency)
    }
}

pub(crate) fn pick(cap: u32, current: u32, interval: Duration, swap_chain: &IDXGISwapChain3) -> u32 {
    if cap <= 1 {
        return cap;
    }
    let target = match aim() {
        Aim::Off => return cap,
        Aim::Fps(fps) => fps as f32,
        Aim::Refresh => match refresh(swap_chain) {
            Some(hz) => hz as f32 * SHARE,
            None => return cap,
        },
    };
    static STATE: Mutex<(Option<Instant>, f32)> = Mutex::new((None, 0.0));
    let mut state = STATE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let fps = 1.0 / interval.as_secs_f32().max(0.001);
    state.1 = if state.1 == 0.0 { fps } else { state.1 + SMOOTH * (fps - state.1) };
    let base = state.1;
    let last = &mut state.0;
    let now = Instant::now();
    if current != 0 && last.is_some_and(|at| now.duration_since(at) < HOLD) {
        return current.min(cap);
    }
    let next = choose(cap, current, base, target);
    if next != current {
        *last = Some(now);
    }
    next
}

fn choose(cap: u32, current: u32, base: f32, target: f32) -> u32 {
    let fits = |aim: f32| ((aim / base).floor() as i64 - 1).clamp(1, i64::from(cap)) as u32;
    if current == 0 || base * (current + 1) as f32 > target {
        fits(target)
    } else {
        fits(target * UP_ROOM).clamp(current, current + 1).min(cap)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_switch() {
        assert_eq!(parse(None), Aim::Off);
        assert_eq!(parse(Some("0")), Aim::Off);
        assert_eq!(parse(Some(" on ")), Aim::Refresh);
        assert_eq!(parse(Some("auto")), Aim::Refresh);
        assert_eq!(parse(Some("158")), Aim::Fps(158));
        assert_eq!(parse(Some("10")), Aim::Off);
        assert_eq!(parse(Some("junk")), Aim::Off);
    }

    #[test]
    fn picks_the_most_that_stays_under_the_aim() {
        let target = 164.0 * SHARE;
        assert_eq!(choose(5, 0, 30.0, target), 4);
        assert_eq!(choose(5, 0, 47.0, target), 2);
        assert_eq!(choose(5, 0, 80.0, target), 1);
        assert_eq!(choose(3, 0, 20.0, target), 3);
    }

    #[test]
    fn goes_down_when_over_and_up_only_with_room() {
        let target = 155.8;
        assert_eq!(choose(5, 5, 30.0, target), 4);
        assert_eq!(choose(5, 4, 30.5, target), 4);
        assert_eq!(choose(5, 2, 38.0, target), 2);
        assert_eq!(choose(5, 2, 37.0, target), 3);
        assert_eq!(choose(5, 1, 25.0, target), 2);
    }
}
