use crate::{bar, bar::Bar, config::Config, config::Options, engine_ini, switches, system};
use serde::{Deserialize, Deserializer, Serialize};
use std::{collections::BTreeMap, io::Read, path::Path, sync::OnceLock};

const CVV: &str = "LEILA_CVV";
const HEAD: u64 = 256 << 10;
const WITH_ITS_PARENT: &[&str] = &["beer", "trace", "full", "bounce", "mirror", "folds"];
const TROPHIES: &[&str] = &["ACHIEVEMENTS", "ACHIEVEMENT_TOASTS", "ACHIEVEMENT_PROGRESS", "ACHIEVEMENT_VOLUME"];

#[derive(Deserialize)]
struct Section {
    scope: String,
    rows: Vec<Control>,
}

#[derive(Deserialize)]
struct Control {
    key: String,
    init: String,
    #[serde(default)]
    unset: Option<String>,
    #[serde(default)]
    choices: Vec<(String, String)>,
    #[serde(default)]
    needs: String,
}

fn catalog() -> &'static [Section] {
    static DATA: OnceLock<Vec<Section>> = OnceLock::new();
    DATA.get_or_init(|| serde_json::from_str(include_str!("../../src/renderer.json")).expect("renderer catalog"))
}

fn control(key: &str) -> Option<&'static Control> {
    catalog().iter().flat_map(|g| &g.rows).find(|c| c.key == key)
}

impl Control {
    fn accepts(&self, value: &str) -> bool {
        if self.choices.is_empty() { matches!(value, "0" | "1") } else { self.choices.iter().any(|(key, _)| key == value) }
    }
}

fn known(key: &str, value: &str) -> bool {
    control(key).is_some_and(|c| c.accepts(value))
}

pub fn read<'de, D: Deserializer<'de>>(from: D) -> Result<BTreeMap<String, String>, D::Error> {
    let serde_json::Value::Object(all) = serde_json::Value::deserialize(from)? else { return Ok(BTreeMap::new()) };
    Ok(all.into_iter().filter_map(|(k, v)| Some((k, v.as_str()?.to_owned()))).filter(|(k, v)| known(k, v)).collect())
}

pub fn validate(o: &Options) -> Result<(), String> {
    if o.renderer.iter().all(|(k, v)| known(k, v)) { Ok(()) } else { Err(format!("Unsupported {} in launcher settings.", "engine")) }
}

fn value<'a>(o: &'a Options, key: &str) -> &'a str {
    let c = control(key).expect("known control");
    o.renderer.get(key).filter(|v| c.accepts(v)).map_or(c.init.as_str(), String::as_str)
}

pub fn suggest(o: &mut Options) {
    o.renderer.retain(|key, _| TROPHIES.contains(&key.as_str()));
}

pub fn traces(o: &Options) -> bool {
    value(o, "PT_MODE") != "0"
}

pub fn classic_picked(o: &Options) -> bool {
    value(o, "NATIVE") != "1"
}

pub fn menu_native(o: &Options) -> String {
    o.renderer.get("NATIVE").filter(|v| v.as_str() != "@").cloned().unwrap_or_default()
}

pub fn take_native(o: &mut Options, found: &str) -> bool {
    match found {
        "" => _ = o.renderer.remove("NATIVE"),
        "0" | "1" => _ = o.renderer.insert("NATIVE".into(), found.into()),
        _ => return false,
    }
    if found == "0" {
        o.renderer.remove("PT_MODE");
    }
    true
}

pub fn menu_tracing(o: &Options) -> String {
    if traces(o) { value(o, "PT_MODE").into() } else { String::new() }
}

pub fn take_tracing(o: &mut Options, found: &str) -> bool {
    match found {
        "" | "0" | "off" => _ = o.renderer.remove("PT_MODE"),
        mode if known("PT_MODE", mode) => _ = o.renderer.insert("PT_MODE".into(), mode.into()),
        _ => return false,
    }
    true
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Fit {
    pub can: Option<bool>,
    pub why: Option<&'static str>,
    #[serde(skip)]
    pub direct: bool,
    #[serde(skip)]
    pub by_driver: bool,
}

fn judge(card: &bar::CardState, features: &system::Features, nvidia: bool) -> Fit {
    let no = |why| Fit { can: Some(false), why: Some(why), ..Fit::default() };
    if card.old_driver {
        return no("driver");
    }
    if features.raytracing_tier.is_some_and(|tier| tier < 11) || features.enhanced_barriers == Some(false) {
        return no("card");
    }
    if features.raytracing_tier.is_none() {
        return Fit::default();
    }
    if features.upload {
        return Fit { can: Some(true), direct: true, ..Fit::default() };
    }
    if features.enhanced_barriers.is_none() && !(nvidia && card.bar == Some(Bar::OnNeedsWindows)) {
        return Fit::default();
    }
    match card.bar {
        Some(Bar::On) => Fit { can: Some(true), direct: true, ..Fit::default() },
        Some(Bar::OnNeedsWindows | Bar::OnNeedsDriver) if nvidia => Fit { can: Some(true), direct: true, by_driver: true, ..Fit::default() },
        Some(Bar::OnNeedsWindows) => no("windows"),
        Some(Bar::OnNeedsDriver) => no("driver"),
        Some(Bar::Off) => no("off"),
        Some(Bar::OffNeedsWindows) => no("off-windows"),
        Some(Bar::NotThisCard | Bar::NotThisPc) => no("no-bar"),
        None => Fit::default(),
    }
}

pub fn fit(specs: &system::Specs) -> Fit {
    let Some(gpu) = &specs.gpu else { return Fit::default() };
    judge(&bar::look(specs), &system::features(specs), gpu.vendor == "NVIDIA")
}

pub fn goes(cfg: &Config, fit: &Fit) -> bool {
    match value(&cfg.options, "NATIVE") {
        "0" => false,
        "1" => fit.can != Some(false),
        _ => false,
    }
}

#[derive(Debug, Serialize)]
pub struct State {
    #[serde(flatten)]
    fit: Fit,
    last: Option<&'static str>,
}

pub fn state(cfg: &Config, specs: &system::Specs) -> State {
    State { fit: fit(specs), last: newest_log(&cfg.logs_dir()).and_then(|log| classic_because(&start_of(&log))) }
}

fn newest_log(logs: &Path) -> Option<std::path::PathBuf> {
    let stamp = |name: &str| name.strip_prefix("game-")?.strip_suffix(".log")?.parse::<u64>().ok();
    let all = std::fs::read_dir(logs).ok()?.flatten().map(|e| e.path());
    all.filter_map(|p| Some((stamp(p.file_name()?.to_str()?)?, p))).max().map(|(_, p)| p)
}

fn start_of(log: &Path) -> String {
    let mut bytes = Vec::new();
    let _ = std::fs::File::open(log).and_then(|file| file.take(HEAD).read_to_end(&mut bytes));
    String::from_utf8_lossy(&bytes).into_owned()
}

fn classic_because(log: &str) -> Option<&'static str> {
    let why = log.lines().find_map(|line| line.trim_start().strip_prefix("native ")?.trim_start().strip_prefix("not used:"))?;
    let has = |word: &str| why.contains(word);
    Some(if has("lacks Resizable BAR") {
        "bar"
    } else if has(" lacks ") || has("no graphics card") {
        "card"
    } else if has("another version of the game") {
        "version"
    } else if has(" free on the disk") {
        "space"
    } else {
        "other"
    })
}

pub fn environment(o: &Options, native: bool, rtx: bool, fit: &Fit) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let get = |key| value(o, key);
    let safe = o.fixes.get(switches::SAFE_PICTURE) == Some(&true);
    let profile = if native && rtx && !safe { get("PT_MODE") } else { "0" };
    let full = profile == "full";
    let traced = full || profile == "lite";
    let raw = get("RR_RAW_TITLE") == "beer" && !safe;
    if native {
        out.insert("LEILA_PT".into(), u8::from(profile == "vipt").to_string());
        out.insert("LEILA_PT_LITE".into(), u8::from(traced).to_string());
        for (key, off) in [("LEILA_PT_ENABLE_SUN", "0"), ("LEILA_PT_GI_BOUNCE_STRENGTH", "0"), ("LEILA_PT_REFLECTIONS", "0")] {
            out.insert(key.into(), off.into());
        }
        if fit.by_driver {
            out.insert(CVV.into(), "1".into());
        } else if !fit.direct {
            out.insert(CVV.into(), "0".into());
        }
    }
    for section in catalog().iter().filter(|s| match s.scope.as_str() { "native" => native, "classic" => !native, scope => scope == "both" }) {
        for c in &section.rows {
            let key = c.key.as_str();
            let v = get(key);
            let active = match c.needs.as_str() {
                "" => true,
                "beer" => raw,
                "trace" => traced,
                "full" => full,
                "bounce" => full && get("PT_ENABLE_GI") == "1",
                "untraced" => profile == "0",
                "folds" => profile == "0" && get("RAW_SHADOWS") == "sun",
                "mirror" => traced && raw,
                other => get(other) == "1",
            };
            let chosen = v != c.unset.as_deref().unwrap_or(&c.init) || WITH_ITS_PARENT.contains(&c.needs.as_str());
            if active && chosen && v != "@" && (!safe || key == "D3D12_DRED" || TROPHIES.contains(&key)) {
                out.insert(format!("LEILA_{key}"), v.to_owned());
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(all: &[(&str, &str)]) -> Options {
        Options { renderer: all.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(), ..Options::default() }
    }

    fn native(all: &[(&str, &str)]) -> BTreeMap<String, String> {
        environment(&with(all), true, true, &DIRECT)
    }

    const DIRECT: Fit = Fit { can: Some(true), why: None, direct: true, by_driver: false };
    const UNKNOWN: Fit = Fit { can: None, why: None, direct: false, by_driver: false };

    #[test]
    fn the_catalog_is_unique_and_leaves_other_choices_alone() {
        let mut keys = std::collections::BTreeSet::new();
        for row in catalog().iter().flat_map(|s| &s.rows) {
            assert!(keys.insert(&row.key) && row.accepts(&row.init), "{}", row.key);
            assert!(row.unset.as_ref().is_none_or(|v| row.accepts(v)), "{}", row.key);
            assert!(row.key.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_'));
        }
        for elsewhere in ["AUDIO_LOCK", "ANISO_16", "GI_STEADY", "DSTORAGE_CACHE_GB", "TEX_COMPACT", "COPIES_BEFORE_TILES", "CVV"] {
            assert!(control(elsewhere).is_none(), "{elsewhere}");
        }
    }

    #[test]
    fn classic_gets_only_its_own_rows() {
        let usual = BTreeMap::from([("LEILA_GI_SHORT_CYCLE".to_string(), "1".to_string())]);
        assert_eq!(environment(&Options::default(), false, true, &UNKNOWN), usual);
        assert!(environment(&with(&[("GI_SHORT_CYCLE", "0")]), false, true, &UNKNOWN).is_empty());
        let v = environment(&with(&[("GI_SHORT_CYCLE", "0"), ("MAX_FRAME_LATENCY", "2"), ("RR_RAW_TITLE", "beer"), ("PT_MODE", "full")]), false, true, &UNKNOWN);
        assert_eq!(v, BTreeMap::from([("LEILA_MAX_FRAME_LATENCY".to_string(), "2".to_string())]));
    }

    #[test]
    fn a_first_start_and_suggested_take_classic_without_tracing() {
        let runs = Fit { can: Some(true), direct: true, ..Fit::default() };
        let not = Fit { can: Some(false), why: Some("off"), ..Fit::default() };
        let cfg = |all: &[(&str, &str)]| Config { options: with(all), ..Config::default() };
        let first = cfg(&[]);
        assert!([&runs, &not, &Fit::default()].into_iter().all(|fit| !goes(&first, fit)));
        assert!(goes(&cfg(&[("NATIVE", "1")]), &runs));
        assert!(!goes(&cfg(&[("NATIVE", "0")]), &runs));
        assert!(goes(&cfg(&[("NATIVE", "1")]), &Fit::default()) && !goes(&cfg(&[("NATIVE", "1")]), &not));
        let mut o = with(&[("NATIVE", "0"), ("PT_MODE", "vipt"), ("RR_RAW_TITLE", "beer"), ("RAW_SHADOWS", "sun"), ("TREE_REACH", "2"), ("ACHIEVEMENTS", "0")]);
        suggest(&mut o);
        assert_eq!(o.renderer, BTreeMap::from([("ACHIEVEMENTS".to_string(), "0".to_string())]));
        for o in [&first.options, &o] {
            let v = environment(o, true, true, &DIRECT);
            assert_eq!((v["LEILA_PT"].as_str(), v["LEILA_PT_LITE"].as_str(), v["LEILA_PT_REFLECTIONS"].as_str()), ("0", "0", "0"));
            for costly in ["RR_RAW_TITLE", "RAW_SHADOWS", "SMOOTH_LAMP_SHADOWS", "UPSCALER_MASKS", "REFLECTED", "TREE_REACH", "D3D12_DRED"] {
                assert!(!v.contains_key(&format!("LEILA_{costly}")), "{costly}");
            }
            for free in ["GI_SHORT_CYCLE", "WIRE_SHADOWS", "ROAD_GRADIENTS"] {
                assert_eq!(v[&format!("LEILA_{free}")], "1", "{free}");
            }
        }
    }

    #[test]
    fn path_tracing_is_off_until_it_is_picked_and_only_for_rtx_cards() {
        let off = native(&[]);
        assert_eq!((off["LEILA_PT"].as_str(), off["LEILA_PT_LITE"].as_str()), ("0", "0"));
        assert!(!off.contains_key("LEILA_RR_RAW_TITLE") && !off.contains_key("LEILA_RAW_SHADOWS"));
        let full = native(&[("PT_MODE", "full"), ("RR_RAW_TITLE", "beer")]);
        assert_eq!((full["LEILA_PT_LITE"].as_str(), full["LEILA_PT_ENABLE_SUN"].as_str(), full["LEILA_PT_GI_BOUNCE_STRENGTH"].as_str()), ("1", "1", "0.75"));
        assert_eq!((full["LEILA_PT_REFLECTIONS"].as_str(), full["LEILA_RR_COAT"].as_str()), ("1", "1"));
        let lite = native(&[("PT_MODE", "lite")]);
        assert_eq!((lite["LEILA_PT_LITE"].as_str(), lite["LEILA_PT_ENABLE_SUN"].as_str(), lite["LEILA_PT_REFLECTIONS"].as_str()), ("1", "0", "0"));
        assert_eq!(environment(&with(&[("PT_MODE", "full")]), true, false, &DIRECT)["LEILA_PT_LITE"], "0");
        assert_eq!(native(&[("PT_MODE", "vipt")])["LEILA_PT"], "1");
    }

    #[test]
    fn safe_picture_wins() {
        let mut o = with(&[("PT_MODE", "full"), ("RR_RAW_TITLE", "beer"), ("ACHIEVEMENTS", "0"), ("TREE_REACH", "2")]);
        o.fixes.insert(switches::SAFE_PICTURE.into(), true);
        let v = environment(&o, true, true, &DIRECT);
        assert_eq!((v["LEILA_PT_LITE"].as_str(), v["LEILA_ACHIEVEMENTS"].as_str()), ("0", "0"));
        assert!(!v.contains_key("LEILA_RR_RAW_TITLE") && !v.contains_key("LEILA_TREE_REACH"));
    }

    #[test]
    fn unknown_choices_are_dropped_and_never_stop_the_start() {
        for renderer in [
            serde_json::json!({ "NATIVE": "1", "SOME_OLD_SWITCH": "1", "PT_MODE": "auto", "GAME_DIR": "x", "TREE_REACH": 2 }),
            serde_json::json!({ "NATIVE": "1" }),
        ] {
            let o: Options = serde_json::from_value(serde_json::json!({ "renderer": renderer })).unwrap();
            assert_eq!(o.renderer, BTreeMap::from([("NATIVE".to_string(), "1".to_string())]));
            assert!(validate(&o).is_ok());
        }
        for odd in [serde_json::json!(null), serde_json::json!(4), serde_json::json!(["NATIVE"])] {
            let o: Options = serde_json::from_value(serde_json::json!({ "renderer": odd })).unwrap();
            assert!(o.renderer.is_empty());
        }
        assert!(validate(&with(&[("GAME_DIR", "x")])).is_err());
    }

    #[test]
    fn native_is_offered_only_with_direct_card_memory() {
        let can = system::Features { enhanced_barriers: Some(true), raytracing_tier: Some(11), ..Default::default() };
        let at = |bar, nvidia| judge(&bar::CardState { bar, old_driver: false }, &can, nvidia);
        for (bar, why) in [(Bar::Off, "off"), (Bar::OffNeedsWindows, "off-windows"), (Bar::NotThisCard, "no-bar"), (Bar::NotThisPc, "no-bar")] {
            let fit = at(Some(bar), true);
            assert!(fit.can == Some(false) && fit.why == Some(why) && !fit.direct, "{bar:?}");
        }
        assert_eq!(at(Some(Bar::OnNeedsWindows), false).why, Some("windows"));
        assert_eq!(at(Some(Bar::OnNeedsDriver), false).why, Some("driver"));
        assert_eq!(at(None, true), Fit::default());
        let heaps = system::Features { upload: true, ..can };
        assert_eq!(judge(&bar::CardState { bar: Some(Bar::On), old_driver: false }, &heaps, false).can, Some(true));
        let unsure = system::Features { raytracing_tier: None, ..heaps };
        assert_eq!(judge(&bar::CardState { bar: Some(Bar::On), old_driver: false }, &unsure, true), Fit::default());
        let old = system::Features { raytracing_tier: Some(10), ..can };
        assert_eq!(judge(&bar::CardState { bar: None, old_driver: false }, &old, true).why, Some("card"));
        assert_eq!(judge(&bar::CardState { bar: None, old_driver: false }, &system::Features::default(), true), Fit::default());
    }

    #[test]
    fn the_slow_way_is_never_sent_without_direct_card_memory() {
        assert_eq!(environment(&with(&[]), true, true, &UNKNOWN)["LEILA_CVV"], "0");
        assert!(!native(&[]).contains_key("LEILA_CVV"));
        assert!(!environment(&with(&[]), false, true, &UNKNOWN).contains_key("LEILA_CVV"));
    }

    #[test]
    fn nvidias_own_way_into_card_memory_is_used_with_native() {
        let new = system::Features { enhanced_barriers: Some(true), raytracing_tier: Some(11), ..Default::default() };
        let windows10 = system::Features { enhanced_barriers: None, ..new };
        for (bar, features) in [(Bar::OnNeedsWindows, &new), (Bar::OnNeedsDriver, &new), (Bar::OnNeedsWindows, &windows10)] {
            let at = |nvidia| judge(&bar::CardState { bar: Some(bar), old_driver: false }, features, nvidia);
            let usual = Config { options: with(&[("NATIVE", "1")]), ..Config::default() };
            assert!(goes(&usual, &at(true)) && at(false).can != Some(true), "{bar:?}");
            assert_eq!(environment(&usual.options, true, true, &at(true))["LEILA_CVV"], "1");
        }
        let off = |bar| judge(&bar::CardState { bar: Some(bar), old_driver: false }, &windows10, true);
        assert!([Bar::Off, Bar::OffNeedsWindows, Bar::NotThisCard, Bar::NotThisPc].into_iter().all(|bar| off(bar).can != Some(true)));
        let old = system::Features { raytracing_tier: Some(10), ..windows10 };
        assert_eq!(judge(&bar::CardState { bar: Some(Bar::OnNeedsWindows), old_driver: false }, &old, true).why, Some("card"));
    }

    #[test]
    fn a_click_reaches_the_engine() {
        let clicked = |renderer: serde_json::Value, fit: &Fit| {
            let o: Options = serde_json::from_value(serde_json::json!({ "renderer": renderer })).unwrap();
            let kept: Options = serde_json::from_str(&serde_json::to_string(&o).unwrap()).unwrap();
            let cfg = Config { options: kept, ..Config::default() };
            let native = goes(&cfg, fit);
            let said = crate::launch::args(&cfg, Path::new("g.exe"), native).iter().any(|a| a == "--native");
            let v = environment(&cfg.options, native, true, fit);
            let sent = |key: &str| v.get(key).cloned().unwrap_or_default();
            (said, sent("LEILA_PT"), sent("LEILA_PT_LITE"), sent("LEILA_PT_ENABLE_SUN"))
        };
        let is = |native: bool, pt: &str, lite: &str, sun: &str| (native, pt.to_string(), lite.to_string(), sun.to_string());
        let not = Fit { can: Some(false), why: Some("off"), ..Fit::default() };
        assert_eq!(clicked(serde_json::json!({}), &DIRECT), is(false, "", "", ""));
        assert_eq!(clicked(serde_json::json!({ "NATIVE": "1" }), &DIRECT), is(true, "0", "0", "0"));
        assert_eq!(clicked(serde_json::json!({}), &not), is(false, "", "", ""));
        assert_eq!(clicked(serde_json::json!({ "NATIVE": "0" }), &DIRECT), is(false, "", "", ""));
        assert_eq!(clicked(serde_json::json!({ "NATIVE": "1", "PT_MODE": "full" }), &DIRECT), is(true, "0", "1", "1"));
        assert_eq!(clicked(serde_json::json!({ "NATIVE": "1", "PT_MODE": "lite" }), &DIRECT), is(true, "0", "1", "0"));
        assert_eq!(clicked(serde_json::json!({ "NATIVE": "1", "PT_MODE": "vipt" }), &DIRECT), is(true, "1", "0", "0"));
        assert_eq!(clicked(serde_json::json!({ "NATIVE": "1", "PT_MODE": "full" }), &not), is(false, "", "", ""));
    }

    #[test]
    fn the_menu_in_the_game_says_the_same() {
        for (native, mode) in [("", ""), ("1", ""), ("1", "full"), ("1", "lite"), ("1", "vipt"), ("0", "")] {
            let mut o = Options::default();
            assert!(take_native(&mut o, native) && take_tracing(&mut o, mode));
            assert_eq!((menu_native(&o).as_str(), menu_tracing(&o).as_str()), (native, mode));
        }
        let mut o = with(&[("NATIVE", "1"), ("PT_MODE", "full")]);
        assert!(take_native(&mut o, "0") && !traces(&o));
        for off in ["", "0", "off"] {
            let mut o = with(&[("NATIVE", "1"), ("PT_MODE", "full")]);
            assert!(take_tracing(&mut o, off) && !traces(&o) && menu_native(&o) == "1", "{off}");
        }
        assert!(!take_native(&mut o, "2") && !take_tracing(&mut o, "auto"));
    }

    #[test]
    fn the_log_says_why_classic_was_used() {
        for (line, why) in [
            ("native         not used: RTX lacks Resizable BAR (is it on in the BIOS?)", Some("bar")),
            ("native         not used: GTX lacks mesh shaders, Resizable BAR (is it on in the BIOS?)", Some("card")),
            ("native         not used: this is another version of the game than the native engine is for", Some("version")),
            ("native         not used: making its files needs 7.5 GB free on the disk of C:, and 2.0 GB are", Some("space")),
            ("native         not used: stopped", Some("other")),
            ("native         made from the game's files now", None),
            ("dlss           not used: no hooks", None),
        ] {
            assert_eq!(classic_because(&format!("Leila\n{line}\nmore")), why, "{line}");
        }
    }
}
