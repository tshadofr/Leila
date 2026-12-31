use leila_game::settings::Target;

use super::{LOD_KEY, Opt};

const VAR: &str = "LEILA_SMART_DETAIL";

const OBJECTS: f64 = 0.8;
const SMALLEST: f64 = 1.5;

pub(super) fn lighter(key: &str, base: f64) -> f64 {
    match key {
        LOD_KEY => (base * OBJECTS).max(OBJECTS.min(base)),
        "small_cull_threshold" => (base * SMALLEST).min(SMALLEST.max(base)),
        _ => base,
    }
}

pub(super) fn on(opts: &[Opt]) -> bool {
    opts.iter().find(|o| o.def.target == Target::SmartDetail).and_then(Opt::written).is_some_and(|v| v != 0.0)
}

pub(super) fn at_start(opts: &mut [Opt]) {
    let Some(text) = std::env::var(VAR).ok().filter(|t| !t.trim().is_empty()) else { return };
    match word(&text) {
        Some(on) => start(opts, on),
        None => tracing::warn!("settings: {VAR}={text} is not a value this option takes, not used"),
    }
}

fn start(opts: &mut [Opt], on: bool) {
    if let Some(o) = opts.iter_mut().find(|o| o.def.target == Target::SmartDetail) {
        o.wanted = o.def.choices.iter().position(|c| (c.value != 0.0) == on);
    }
}

fn word(text: &str) -> Option<bool> {
    match text.trim().to_ascii_lowercase().as_str() {
        "1" | "on" | "true" | "yes" => Some(true),
        "0" | "off" | "false" | "no" => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use leila_game::settings::{Page, SETTINGS, When};

    use super::super::{DRAW_KEYS, parse};
    use super::*;

    fn opts() -> Vec<Opt> {
        SETTINGS
            .iter()
            .map(|def| Opt { def, wanted: None, running: None, queued: None, kept: false, title: None, env: None, host: None })
            .collect()
    }

    #[test]
    fn it_is_off_and_can_be_switched_in_play() {
        let mut opts = opts();
        let at = opts.iter().position(|o| o.def.key == "smart_detail").unwrap();
        let def = opts[at].def;
        assert_eq!((def.page, def.when, def.env), (Page::Untested, When::Now, None));
        assert_eq!(def.target.layer_default(), Some("off"));
        assert!(def.target.in_block() && !on(&opts));
        for (text, is) in [("on", true), ("off", false), ("default", false)] {
            opts[at].running = parse(def, text).unwrap();
            assert_eq!(on(&opts), is, "{text}");
        }
    }

    #[test]
    fn the_titles_numbers_get_a_little_lighter_and_grass_stays() {
        assert_eq!(DRAW_KEYS.map(|key| lighter(key, 1.0)), [0.8, 1.0, 1.5]);
        assert_eq!(lighter(LOD_KEY, 2.0), 1.6);
        assert_eq!(lighter("small_cull_threshold", 0.5), 0.75);
        assert_eq!(lighter("small_cull_threshold", 0.0), 0.0);
    }

    #[test]
    fn what_is_as_light_already_stays() {
        for base in [0.1, 0.25, 0.5, 0.75, 0.8] {
            assert_eq!(lighter(LOD_KEY, base), base);
        }
        for base in [1.5, 2.0, 4.0, 8.0] {
            assert_eq!(lighter("small_cull_threshold", base), base);
        }
        assert_eq!(lighter(LOD_KEY, 0.9), 0.8);
        assert_eq!(lighter("small_cull_threshold", 1.25), 1.5);
    }

    #[test]
    fn the_variable_sets_the_start_and_fixes_nothing() {
        let mut opts = opts();
        for is in [true, false] {
            start(&mut opts, is);
            let o = opts.iter_mut().find(|o| o.def.key == "smart_detail").unwrap();
            assert_eq!(o.wanted.map(|i| o.def.choices[i].value != 0.0), Some(is));
            assert!(o.env.is_none());
            o.running = o.wanted;
            assert_eq!(on(&opts), is);
        }
        assert_eq!(opts.iter().filter(|o| o.wanted.is_some()).count(), 1);
        assert_eq!([" On ", "0", "1", "maybe"].map(word), [Some(true), Some(false), Some(true), None]);
    }
}
