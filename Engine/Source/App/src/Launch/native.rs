use std::path::Path;
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use leila_gpu::overlay::{self, Painted};
use leila_hle::modules::{gameinput, lifecycle};
use leila_hle::settings;
use leila_loader::LoadedImage;
use leila_render::inside::{self, Host};
use leila_render::panels::{Pane, texel};

pub fn compiles() -> Option<i32> {
    std::env::var_os("LARP_PC_RENDER_COMPILE")?;
    let went = leila_core::Config::load().map(|config| inside::compiles(&config.cache_dir));
    match went {
        Ok(went) => went.map(|went| i32::from(went.is_err())),
        Err(_) => Some(1),
    }
}

fn over([width, height]: [u32; 2]) -> Vec<Arc<Pane>> {
    type Kept = Option<(u64, [u32; 2], Arc<Pane>)>;
    static KEPT: Mutex<[Kept; 3]> = Mutex::new([None, None, None]);
    overlay::presented();
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    for (which, kept) in kept.iter_mut().enumerate() {
        let known = kept.as_ref().filter(|(_, output, _)| *output == [width, height]).map_or(0, |(number, ..)| *number);
        match overlay::painted(which, known, (width, height)) {
            Painted::Same => {}
            Painted::Nothing => *kept = None,
            Painted::New { number, at, size, pixels } => {
                let pane = Pane { at: at.into(), size: size.into(), texels: pixels.into_iter().map(texel).collect() };
                *kept = Some((number, [width, height], Arc::new(pane)));
            }
        }
    }
    kept.iter().flatten().map(|(.., pane)| pane.clone()).collect()
}

fn setting(key: &str, value: &str) -> std::result::Result<(), String> {
    match key.strip_prefix("dlss_nr") {
        Some("") => inside::set("neural_rendering", value),
        Some(what) => {
            let value = if value == "default" { settings::layer_default(key).unwrap_or(value) } else { value };
            inside::neural(what.trim_start_matches('_'), value)
        }
        None => inside::set(key, value),
    }
}

pub fn install(image: &LoadedImage, program: &[u8], dlls: &[(String, LoadedImage)], title_dir: &Path, temporary: &Path, stream_budget: Option<u64>) -> Result<()> {
    let config = leila_core::Config::load()?;
    let gigabytes = std::env::var("LEILA_DSTORAGE_CACHE_GB").ok().and_then(|text| text.trim().parse::<u64>().ok()).unwrap_or(256);
    let libraries = dlls
        .iter()
        .map(|(name, dll)| {
            let file = title_dir.join(name);
            let bytes = std::fs::read(&file).with_context(|| format!("reading {}", file.display()))?;
            Ok((dll.base(), inside::described(&bytes).map_err(anyhow::Error::msg)?))
        })
        .collect::<Result<_>>()?;
    let host = Host {
        game: title_dir.to_owned(),
        temporary: temporary.to_owned(),
        settings: leila_hle::runtime::title().settings_file(),
        renamed: leila_game::settings::RENAMED_KEYS,
        places: inside::places(&config.cache_dir).map_err(anyhow::Error::msg)?,
        unpacked: if gigabytes == 0 { None } else { Some((config.cache_subdir("dstorage")?, gigabytes.saturating_mul(1 << 30))) },
        stream_budget,
        tls: leila_loader::title_tls_index(),
        libraries,
        window_made: |window| lifecycle::hook(window.cast()),
        end: |why| lifecycle::end_title(why, Box::new(|| {})),
        stop: gameinput::shutdown,
        over,
        figures: || overlay::perf::size() as u32,
    };
    unsafe { inside::install(image.base(), program, host) }.map_err(anyhow::Error::msg)?;
    settings::given_to(setting);
    gameinput::page_is(|held, by_pad| inside::page_input(held, by_pad.then(gameinput::playstation_pad_present)));
    for (key, value) in settings::neural_start().iter().filter(|(key, value)| *key != "dlss_nr" || value != "default") {
        if let Err(why) = setting(key, value) {
            tracing::warn!("settings: {key} = {value}: {why}");
        }
    }
    leila_core::say!("renderer       native");
    Ok(())
}

#[cfg(test)]
mod tests {
    use leila_game::settings::{RENAMED_KEYS, SETTINGS};

    #[test]
    fn the_renderer_takes_every_choice_of_a_renamed_option() {
        for &(ours, new) in RENAMED_KEYS {
            let option = SETTINGS.iter().find(|s| s.key == new).unwrap();
            for choice in option.choices {
                assert!(super::inside::takes(ours, choice.text), "{new} = {}", choice.text);
            }
        }
    }

    #[test]
    fn rows_shut_for_the_renderer_are_ones_it_does_not_know() {
        for key in super::settings::NOT_IN_NATIVE.iter().filter(|key| SETTINGS.iter().any(|s| s.key == **key)) {
            assert!(!super::inside::takes(key, "default"), "{key}");
        }
    }

    #[test]
    fn no_other_option_is_unknown_to_the_renderer() {
        let ours = |key: &'static str| RENAMED_KEYS.iter().find(|(_, new)| *new == key).map_or(key, |(old, _)| old);
        let unknown = SETTINGS.iter().map(|s| s.key).filter(|key| !super::inside::takes(ours(key), "default"));
        let open: Vec<_> = unknown.filter(|key| !super::settings::NOT_IN_NATIVE.contains(key) && !key.starts_with("dlss_nr")).collect();
        assert_eq!(open, ["language", "game_language", "rr_hit_distance"]);
    }
}
