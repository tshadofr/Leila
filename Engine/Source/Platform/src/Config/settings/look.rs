use std::sync::Arc;

use leila_game::settings::{Page, When};

use crate::modules::gameinput::mouse;

use painter::*;

use super::State;
use super::menu::{self, BACK, CONFIRM, DOWN, LEFT, NEXT_PAGE, PREV_PAGE, RESET, RESET_ALL, RIGHT, UP};

mod painter;
mod painter_parts {
    pub(super) use super::t;
    pub(super) use leila_core::i18n;
    pub(super) use leila_gpu::overlay::leila_mark;
}

#[derive(Default)]
pub(super) struct Place {
    tab: usize,
    row: Vec<usize>,
    ask_reset: bool,
    pub(super) choosing: Option<usize>,
    pub(super) pad: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Item {
    Opt(usize),
    Style,
    Console,
    See,
    Text,
    Heap,
    Start(usize),
    Export,
    Import,
    Copy,
    Restart,
    Quit,
    KeyboardDriving,
    Bind(usize),
    KeysProfile,
    KeysReset,
}

const KEY_SECTIONS: &[(&str, &[&str])] = &[
    (
        "look.section.keys_foot",
        &[
            "move_up", "move_down", "move_left", "move_right", "walk", "crouch", "sprint", "jump", "reload", "cover",
            "enter_vehicle", "interact", "weapon_wheel", "shoot_key", "aim_key", "look_behind", "focus", "right_stick_mouse",
        ],
    ),
    ("look.section.keys_menus", &["menu", "view", "dpad_up", "dpad_down", "dpad_left", "dpad_right"]),
    ("look.section.vehicle", &["handbrake", "horn", "radio_wheel", "headlights"]),
    (
        "look.section.keys_flight",
        &[
            "flight_throttle_up", "flight_throttle_down", "flight_yaw_left", "flight_yaw_right", "flight_pitch_down",
            "flight_pitch_up", "flight_roll_left", "flight_roll_right", "flight_fire", "flight_gear",
        ],
    ),
    ("look.section.keys_puzzle", &["left_stick_drag", "right_stick_drag"]),
];

fn keys_tab() -> Tab {
    let find = |key: &str| mouse::CONTROLS.iter().position(|m| m.key == key);
    let mut sections = vec![Section { title: "look.section.keys_layout", items: vec![Item::KeysProfile, Item::KeysReset] }];
    let mut named = vec![false; mouse::CONTROLS.len()];
    for (title, keys) in KEY_SECTIONS {
        let items: Vec<Item> = keys
            .iter()
            .filter_map(|k| find(k))
            .inspect(|&i| named[i] = true)
            .map(Item::Bind)
            .collect();
        sections.push(Section { title, items });
    }
    let other: Vec<Item> = (0..mouse::CONTROLS.len()).filter(|&i| !named[i]).map(Item::Bind).collect();
    sections.push(Section { title: "look.section.other", items: other });
    Tab { name: "look.tab.keys", sections }
}

struct Section {
    title: &'static str,
    items: Vec<Item>,
}

struct Tab {
    name: &'static str,
    sections: Vec<Section>,
}

const LAYOUT: &[(&str, &[(&str, &[&str])])] = &[
    (
        "look.tab.display",
        &[
            ("", &["+panel_shown", "+panel_view"]),
            ("look.section.output", &["*console", "+display_mode", "resolution", "frame_rate", "sync_interval", "+menu_rate"]),
            ("look.section.image", &["gamma", "exposure", "turn_fix", "no_letterbox"]),
            (
                "look.section.looks",
                &["+clean_picture", "+yellow", "+dark_corners", "+dark_edges", "+heat_haze", "+screen_overlay", "+flares", "+aim_dark"],
            ),
            ("look.section.sound", &["+volume", "+mute_background", "+sound_device", "+room_echo"]),
            ("look.section.language", &["language", "game_language"]),
            ("look.section.output", &["+stretch", "+single_bars", "+small_text", "+hdr", "+hdr_brightness", "+menu_edges"]),
            ("look.section.game", &["+skip_intro", "+photo_pictures", "+discord", "+long_loads"]),
            ("look.section.menu", &["+mod_menu", "+shader_bar", "*see", "*text", "*export", "*import", "*restart", "*quit"]),
        ],
    ),
    (
        "look.tab.controls",
        &[
            ("look.section.mouse", &["+sensitivity", "+ads_sensitivity", "+invert_y", "+wheel_invert"]),
            ("look.section.camera", &["first_person", "+vehicle_auto_center"]),
            ("look.section.vehicle", &["*keyboard_driving"]),
            ("look.section.pad", &[
                "+keyboard_mouse", "+controls", "+prompts", "+ds_triggers", "+ds_trigger_strength", "+ds_lightbar", "+ds_haptics", "+haptics_gain",
                "+touchpad", "+ds_speaker", "+ds_speaker_volume", "+ds_speaker_radio", "+pad_lights",
            ]),
        ],
    ),
    (
        "look.tab.hud",
        &[
            ("look.section.indicators", &["+advisor"]),
            (
                "look.section.panels",
                &["+perf_overlay", "+panel_corner", "+panel_scale", "+panel_opacity", "+panel_color"],
            ),
            ("look.section.panel_small", &["+panel_small_detail"]),
        ],
    ),
    (
        "look.tab.memory",
        &[("look.section.memory", &["+stream_budget", "+card_budget", "+kept_textures", "+memory_back", "+memory_ease", "+card_pack", "+pc_memory", "+reset_clean", "+whole_world", "+light_shapes", "+straight_to_card", "+graphics_card", "*heap", "nvapi_cvv"]), ("look.section.processor", &["+processor", "+cores_fit", "+effect_wait"]),
            ("look.section.experiments", &["+card_uploads", "+upload_order", "+save_beside", "+storage_held", "+lists_ahead", "+late_unmap", "+volume_alias", "+card_tables", "+async_compute", "+native_draws"]),
            ("look.section.compare", &["+compare", "*copy"])],
    ),
    (
        "look.tab.upscaling",
        &[
            ("look.section.renderer", &["+native_renderer", "+path_tracing"]),
            ("look.section.upscaler", &["upscaler", "scaling_mode", "upscaler_mode", "upscaler_sharpening", "smooth_reflections", "fsr_ray_regeneration", "dlss_nr", "dlss_nr_intensity", "dlss_nr_structure", "dlss_nr_tone", "dlss_nr_skin", "dlss_nr_model", "dlss_nr_automask"]),
            ("look.section.rt", &[
                "rt_quality", "ray_reconstruction", "raw_reflections", "rr_preset", "rr_hit_distance",
                "rr_title_reactive", "rr_short_history", "rr_skip_spatial", "rt_sample_grid",
            ]),
            ("look.section.foveation", &["foveation", "foveation_width", "foveation_transition", "foveation_edge"]),
            ("look.section.detail", &["taa", "texture_detail", "+graphics_preset"]),
            ("look.section.dlss", &["+dlss_model", "+clear_particles"]),
        ],
    ),
    (
        "look.tab.frames",
        &[
            ("look.section.generation", &["frame_generator", "frame_generation", "+fsr_multi", "+fg_even_steps", "+card_pace", "+warp_smooth", "+fg_wake", "+fg_own_queue", "+fg_backend", "+hudless"]),
            ("look.section.compat", &["+mfg_unlocker"]),
            ("look.section.latency", &["reflex", "antilag2", "frame_warp", "frame_warp_strength", "frame_warp_lead"]),
            ("look.section.blur", &["motion_blur", "motion_blur_limit", "motion_blur_scale"]),
        ],
    ),
];

const UNTESTED_TABS: [&str; 4] = ["look.tab.quality", "look.tab.shadows", "look.tab.textures", "look.tab.water"];

const EXTRA_ROWS: [&[(&str, &[&str])]; 4] = [
    &[
        ("look.section.extras", &["steady_light", "glass", "window_fence", "depth_of_field"]),
        ("look.section.weather", &["rain", "weather"]),
    ],
    &[("look.section.extras", &["shadow_detail", "leaf_shadows", "closed_shadows", "hair_shadows"])],
    &[("look.section.extras", &["sharp_angles", "fast_textures", "texture_scale"])],
    &[],
];

fn untested_tab(key: &str) -> usize {
    if key.contains("shadow") || key.starts_with("rt_") {
        1
    } else if key.starts_with("water") || key.starts_with("volumetrics") {
        3
    } else if key.starts_with("tex_")
        || key.contains("lod")
        || key.contains("texture")
        || key.contains("mip")
        || key.contains("cull")
        || key.contains("decoration")
        || key == "object_detail_distance"
        || key == "draw_scale"
        || key == "smart_detail"
    {
        2
    } else {
        0
    }
}

fn blocked(opt: &super::Opt) -> Option<&'static str> {
    super::why_not(opt.def).filter(|_| opt.wanted.is_none())
}

const KEPT_OFF: &[&str] = &["rt_quality", "ray_reconstruction", "raw_reflections", "frame_warp", "fsr_ray_regeneration", "foveation"];

fn locked(key: &str, off: bool, launcher: bool, other: impl FnOnce() -> String) -> String {
    match (launcher, off && KEPT_OFF.contains(&key)) {
        (true, true) => t("look.start.kept_off").to_owned(),
        (true, false) => t("look.start.launcher").to_owned(),
        _ => other(),
    }
}

pub(super) fn from_launcher() -> bool {
    std::env::var("LEILA_LAUNCHER").is_ok_and(|v| v.trim() == "1")
}

fn tabs(s: &State) -> Vec<Tab> {
    let find = |key: &str| s.opts.iter().position(|o| o.def.key == key);
    let mut placed = vec![false; s.opts.len()];
    let mut tabs: Vec<Tab> = LAYOUT
        .iter()
        .map(|(name, sections)| Tab {
            name,
            sections: sections
                .iter()
                .map(|(title, keys)| Section {
                    title,
                    items: keys
                        .iter()
                        .filter_map(|&k| {
                            if k == "*style" {
                                return Some(Item::Style);
                            }
                            if k == "*see" {
                                return Some(Item::See);
                            }
                            if k == "*text" {
                                return Some(Item::Text);
                            }
                            if k == "*heap" {
                                return Some(Item::Heap);
                            }
                            if k == "*restart" {
                                return Some(Item::Restart);
                            }
                            if k == "*quit" {
                                return Some(Item::Quit);
                            }
                            if k == "*export" {
                                return Some(Item::Export);
                            }
                            if k == "*copy" {
                                return Some(Item::Copy);
                            }
                            if k == "*import" {
                                return Some(Item::Import);
                            }
                            if k == "*keyboard_driving" {
                                return Some(Item::KeyboardDriving);
                            }
                            if let Some(key) = k.strip_prefix('+') {
                                return super::extra::start(key).map(Item::Start);
                            }
                            if k == "*console" {
                                return Some(Item::Console);
                            }
                            let o = find(k).filter(|&o| s.opts[o].def.page == Page::Picture)?;
                            placed[o] = true;
                            Some(Item::Opt(o))
                        })
                        .collect(),
                })
                .collect(),
        })
        .collect();
    let other: Vec<Item> = (0..s.opts.len())
        .filter(|&o| !placed[o] && s.opts[o].def.page == Page::Picture)
        .map(Item::Opt)
        .collect();
    tabs[0].sections.push(Section { title: "look.section.other", items: other });
    let after_controls = tabs.iter().position(|t| t.name == "look.tab.controls").map_or(tabs.len(), |i| i + 1);
    tabs.insert(after_controls, keys_tab());
    let mut untested: Vec<Vec<Item>> = vec![Vec::new(); UNTESTED_TABS.len()];
    for (o, opt) in s.opts.iter().enumerate() {
        if opt.def.page == Page::Untested {
            untested[untested_tab(opt.def.key)].push(Item::Opt(o));
        }
    }
    for ((name, items), extras) in UNTESTED_TABS.iter().zip(untested).zip(EXTRA_ROWS) {
        let mut sections: Vec<Section> = extras
            .iter()
            .map(|(title, keys)| Section {
                title,
                items: keys.iter().filter_map(|key| super::extra::start(key)).map(Item::Start).collect(),
            })
            .collect();
        sections.push(Section { title: name, items });
        tabs.push(Tab { name, sections });
    }
    for t in &mut tabs {
        t.sections.retain(|s| !s.items.is_empty());
    }
    tabs.retain(|t| !t.sections.is_empty());
    tabs
}

fn rows(tab: &Tab) -> Vec<Item> {
    tab.sections.iter().flat_map(|s| s.items.iter().copied()).collect()
}

fn t(key: &str) -> &str {
    leila_core::i18n::text(key)
}

fn values_of(s: &State, item: &Item) -> Option<(usize, usize)> {
    match *item {
        Item::Opt(o) if s.opts[o].env.is_none() && blocked(&s.opts[o]).is_none() => Some((super::picks(&s.opts[o]).len(), menu::index(&s.opts[o]))),
        Item::Style => Some((2, usize::from(menu::classic(s)))),
        Item::Text => Some((TEXTS.len(), TEXTS.iter().position(|t| t.0 == text_size(s).0).unwrap_or(0))),
        Item::Heap => {
            let now = super::extra::asked().or(super::extra::heap().flatten());
            Some((super::extra::HEAPS.len(), super::extra::HEAPS.iter().position(|&mb| Some(mb) == now).unwrap_or(0)))
        }
        Item::Start(i) if !super::extra::fixed(i) && super::extra::blocked(s, i).is_none() => Some((super::extra::STARTS[i].all().len(), super::extra::current(s, i))),
        Item::See => Some((menu::SEES.len(), menu::SEES.iter().position(|&v| v == menu::see(s)).unwrap_or(0))),
        Item::Console if !menu::console_fixed() => Some((2, usize::from(menu::series_s(s)))),
        Item::KeyboardDriving => Some((2, usize::from(mouse::keyboard_driving_wanted()))),
        Item::KeysProfile => Some((mouse::Profile::ALL.len(), menu::keys_profile_index())),
        _ => None,
    }
}

fn set_to(s: &mut State, item: Item, to: usize) {
    match item {
        Item::Opt(o) => {
            let pick = menu::pick(&s.opts[o], to);
            if s.opts[o].wanted != pick {
                menu::change(s, o, pick);
            }
        }
        Item::Style => {
            if (to == 1) != menu::classic(s) {
                menu::switch_style(s);
            }
        }
        Item::Text => menu::set_value(s, "text", (to != 0).then_some(TEXTS[to].0)),
        Item::Heap => {
            let mb = super::extra::HEAPS[to];
            let now = super::extra::asked().or(super::extra::heap().flatten());
            if Some(mb) != now && !super::extra::set_heap(mb) {
                s.menu.note = Some(t("look.heap.refused").to_owned());
            }
        }
        Item::Start(i) => {
            if super::extra::current(s, i) != to {
                super::extra::set(s, i, to);
            }
        }
        Item::See => menu::set_see(s, menu::SEES[to]),
        Item::Console => {
            if (to == 1) != menu::series_s(s) {
                menu::switch_console(s);
            }
        }
        Item::KeyboardDriving => menu::set_keyboard_driving(s, to != 0),
        Item::KeysProfile => menu::set_keys_profile(s, to),
        Item::Restart | Item::Quit | Item::Export | Item::Import | Item::Copy | Item::Bind(_) | Item::KeysReset => {}
    }
}

pub(super) fn act_on(s: &mut State, act: u32) {
    let tabs = tabs(s);
    let n = tabs.len();
    s.menu.look.row.resize(n, 0);
    s.menu.look.tab = s.menu.look.tab.min(n - 1);
    let tab = s.menu.look.tab;
    let list = rows(&tabs[tab]);
    let at = s.menu.look.row[tab].min(list.len().saturating_sub(1));
    let armed = s.menu.note.as_deref() == Some(t("look.restart.again"));
    let quit_armed = s.menu.note.as_deref() == Some(t("look.quit.again"));
    let said = s.menu.note.take();
    if s.menu.look.ask_reset {
        if act & CONFIRM != 0 {
            if list.iter().any(|i| matches!(i, Item::Bind(_))) {
                menu::reset_keys(s);
            }
            for item in &list {
                if let Item::Opt(o) = *item
                    && s.opts[o].env.is_none()
                {
                    menu::change(s, o, None);
                }
                if let Item::Start(i) = *item
                    && !matches!(super::extra::STARTS[i].key, "panel_shown" | "panel_view")
                {
                    super::extra::reset(s, i, from_launcher());
                }
            }
            s.menu.look.ask_reset = false;
        } else if act & BACK != 0 {
            s.menu.look.ask_reset = false;
        }
        return;
    }
    if let Some(k) = s.menu.look.choosing {
        let Some((n, _)) = list.get(at).and_then(|i| values_of(s, i)) else {
            s.menu.look.choosing = None;
            return;
        };
        if act & UP != 0 {
            s.menu.look.choosing = Some((k + n - 1) % n);
        } else if act & DOWN != 0 {
            s.menu.look.choosing = Some((k + 1) % n);
        } else if act & CONFIRM != 0 {
            if !refused(s, list[at], k, said.as_deref()) {
                s.menu.look.choosing = None;
                set_to(s, list[at], k);
            }
        } else if act & BACK != 0 {
            s.menu.look.choosing = None;
        }
        return;
    }
    if act & UP != 0 {
        s.menu.look.row[tab] = (at + list.len() - 1) % list.len();
    } else if act & DOWN != 0 {
        s.menu.look.row[tab] = (at + 1) % list.len();
    } else if act & PREV_PAGE != 0 {
        s.menu.look.tab = (tab + n - 1) % n;
    } else if act & NEXT_PAGE != 0 {
        s.menu.look.tab = (tab + 1) % n;
    } else if act & RESET_ALL != 0 {
        s.menu.look.ask_reset = true;
    } else if act & CONFIRM != 0
        && let Some((n, now)) = list.get(at).and_then(|i| values_of(s, i))
        && n > 2
    {
        s.menu.look.choosing = Some(now);
    } else if act & (LEFT | RIGHT | CONFIRM | RESET) != 0 {
        let back = act & LEFT != 0;
        match list.get(at) {
            Some(Item::Export) => {
                if act & CONFIRM != 0 {
                    s.menu.note = Some(super::share::export(s));
                }
            }
            Some(Item::Copy) => {
                if act & CONFIRM != 0 {
                    s.menu.note = Some(t(super::compared::copy()).to_owned());
                }
            }
            Some(Item::Import) => {
                if act & CONFIRM != 0 {
                    s.menu.note = Some(super::share::start_import(s));
                }
            }
            Some(Item::Restart) => {
                if act & CONFIRM != 0 {
                    if !armed {
                        s.menu.note = Some(t("look.restart.again").to_owned());
                    } else if !super::extra::restart() {
                        s.menu.note = Some(t("look.restart.failed").to_owned());
                    }
                }
            }
            Some(Item::Quit) => {
                if act & CONFIRM != 0 {
                    if quit_armed {
                        super::extra::quit(s);
                    } else {
                        s.menu.note = Some(t("look.quit.again").to_owned());
                    }
                }
            }
            Some(Item::Style) => {
                if act & RESET == 0 || menu::classic(s) {
                    menu::switch_style(s);
                }
            }
            Some(Item::Text) => {
                let now = TEXTS.iter().position(|t| t.0 == text_size(s).0).unwrap_or(0);
                let n = TEXTS.len();
                let to = if act & RESET != 0 { 0 } else if back { (now + n - 1) % n } else { (now + 1) % n };
                menu::set_value(s, "text", (to != 0).then_some(TEXTS[to].0));
            }
            Some(Item::Heap) => {
                if act & RESET == 0 {
                    let now = super::extra::asked().or(super::extra::heap().flatten());
                    let to = match now {
                        Some(1024) if !back => 2048,
                        Some(2048) if back => 1024,
                        Some(mb @ (1024 | 2048)) => mb,
                        _ => if back { 2048 } else { 1024 },
                    };
                    if Some(to) != now && !super::extra::set_heap(to) {
                        s.menu.note = Some(t("look.heap.refused").to_owned());
                    }
                }
            }
            Some(&Item::Start(i)) if super::extra::STARTS[i].key == "graphics_preset" => {
                if act & CONFIRM != 0 {
                    super::extra::toggle_performance_preset(s);
                } else if act & RIGHT != 0 {
                    super::extra::apply_performance_preset(s);
                } else if act & (RESET | LEFT) != 0 {
                    super::extra::restore_performance_preset(s);
                }
            }
            Some(&Item::Start(i)) if super::extra::fixed(i) => {
                s.menu.note = Some(locked("", false, from_launcher(), || t("look.start.fixed").to_owned()));
            }
            Some(&Item::Start(i)) if super::extra::blocked(s, i).is_some() => {
                s.menu.note = super::extra::blocked(s, i).map(|why| t(why).to_owned());
            }
            Some(&Item::Start(i)) if act & RESET != 0 => super::extra::reset(s, i, from_launcher()),
            Some(&Item::Start(i)) => {
                let n = super::extra::STARTS[i].all().len();
                let now = super::extra::current(s, i);
                let to = if back { (now + n - 1) % n } else { (now + 1) % n };
                super::extra::set(s, i, to);
            }
            Some(Item::See) => {
                let now = menu::SEES.iter().position(|&v| v == menu::see(s)).unwrap_or(2);
                let count = menu::SEES.len();
                let to = if act & RESET != 0 {
                    menu::SEE_DEFAULT
                } else {
                    menu::SEES[if back { (now + count - 1) % count } else { (now + 1) % count }]
                };
                menu::set_see(s, to);
            }
            Some(Item::Console) if menu::console_fixed() => {
                s.menu.note = Some(t("look.console.cli").to_owned());
            }
            Some(Item::Console) => {
                if act & RESET == 0 || menu::series_s(s) {
                    menu::switch_console(s);
                }
            }
            Some(&Item::Bind(i)) => {
                if act & CONFIRM != 0 {
                    menu::start_rebind(s, i);
                } else if act & RESET != 0 {
                    menu::default_key(s, i);
                }
            }
            Some(Item::KeysProfile) => {
                let n = mouse::Profile::ALL.len();
                let now = menu::keys_profile_index();
                let to = if act & RESET != 0 { 0 } else if back { (now + n - 1) % n } else { (now + 1) % n };
                if to != now {
                    menu::set_keys_profile(s, to);
                }
            }
            Some(Item::KeysReset) => {
                if act & CONFIRM != 0 {
                    s.menu.look.ask_reset = true;
                }
            }
            Some(Item::KeyboardDriving) => {
                let now = usize::from(mouse::keyboard_driving_wanted());
                let to = if act & RESET != 0 { 0 } else { 1 - now };
                if to != now {
                    menu::set_keyboard_driving(s, to != 0);
                }
            }
            Some(&Item::Opt(o)) => match s.opts[o].def.env.filter(|_| s.opts[o].env.is_some()) {
                Some(var) => {
                    let off = value_of(&s.opts[o]) == Some(0.0);
                    s.menu.note = Some(locked(s.opts[o].def.key, off, from_launcher(), || {
                        leila_core::i18n::format("menu.note.fixed_by_env", &[&var])
                    }));
                }
                None if act & RESET != 0 => menu::change(s, o, None),
                None if blocked(&s.opts[o]).is_some() => {
                    s.menu.note = blocked(&s.opts[o]).map(|why| t(why).to_owned());
                }
                None => {
                    let picks = super::picks(&s.opts[o]);
                    let another = menu::own_pick(s.opts[o].def, from_launcher()).is_some();
                    let mut next = menu::index(&s.opts[o]);
                    for _ in 0..picks.len() {
                        next = menu::step(next, picks.len(), back, another);
                        if super::bar(&s.opts[o], picks[next]).is_none() {
                            break;
                        }
                    }
                    menu::change(s, o, picks[next]);
                }
            },
            None => {}
        }
    } else if act & BACK != 0 {
        menu::close(s);
    }
}

fn refused(s: &mut State, item: Item, to: usize, said: Option<&str>) -> bool {
    let Item::Opt(o) = item else { return false };
    let pick = menu::pick(&s.opts[o], to);
    let Some(why) = super::bar(&s.opts[o], pick) else { return false };
    let kinds = s.opts.iter().position(|o| o.def.key == "frame_generator" && o.env.is_none());
    let other = kinds.filter(|_| s.opts[o].def.key == "frame_generation" && leila_gpu::dlssfg::offers(OWN_FRAMES));
    let Some(kind) = other else {
        s.menu.note = Some(t(why).to_owned());
        return true;
    };
    let offer = format!("{} {}", t(why), t("look.why.again"));
    if said != Some(offer.as_str()) {
        s.menu.note = Some(offer);
        return true;
    }
    let own = s.opts[kind].def.choices.iter().position(|c| c.value == f64::from(OWN_FRAMES));
    menu::change(s, kind, own);
    menu::change(s, o, pick);
    s.menu.look.choosing = None;
    true
}

const OWN_FRAMES: u32 = 3;

const TEXTS: [(&str, &str, f32); 4] =
    [("small", "look.text.small", 1.0), ("medium", "look.text.medium", 1.12), ("large", "look.text.large", 1.25), ("xlarge", "look.text.xlarge", 1.4)];

fn text_size(s: &State) -> (&'static str, &'static str, f32) {
    let kept = menu::value(s, "text");
    TEXTS.iter().copied().find(|t| Some(t.0) == kept.as_deref()).unwrap_or(TEXTS[0])
}

pub(super) fn text_name(s: &State) -> &'static str {
    text_size(s).0
}

pub(super) fn text_names() -> Vec<&'static str> {
    TEXTS.iter().map(|t| t.0).collect()
}

fn heap_name(mb: Option<u32>) -> String {
    match mb {
        Some(mb) => format!("{mb} MiB"),
        None => format!("512 MiB ({})", t("look.heap.driver_default")),
    }
}

fn console_name(series_s: bool) -> &'static str {
    if series_s { "Xbox Series S" } else { "Xbox Series X" }
}

fn view(s: &State) -> View {
    let chinese = leila_core::i18n::language().starts_with("zh");
    let tabs = tabs(s);
    let tab = s.menu.look.tab.min(tabs.len() - 1);
    let list = rows(&tabs[tab]);
    let at = s.menu.look.row.get(tab).copied().unwrap_or(0).min(list.len().saturating_sub(1));
    let style_words = [t("look.menu_style.new").to_owned(), t("look.menu_style.classic").to_owned()];
    let console_words = [console_name(false).to_owned(), console_name(true).to_owned()];
    let mut lines = Vec::new();
    let mut picked = 0;
    let mut n = 0;
    let mut changed = Vec::new();
    let mut pending_any = false;
    for section in &tabs[tab].sections {
        if !section.title.is_empty() {
            lines.push(Line::Heading(upper(t(section.title), chinese)));
        }
        for item in &section.items {
            if n == at {
                picked = lines.len();
            }
            n += 1;
            lines.push(match *item {
                Item::Style => Line::Row {
                    label: t("look.menu_style.label").to_owned(),
                    value: style_words[usize::from(menu::classic(s))].clone(),
                    values: style_words.to_vec(),
                    control: Control::Choice,
                    dim: false,
                    pending: false,
                },
                Item::Export => Line::Row {
                    label: t("look.share.export.label").to_owned(),
                    value: t("look.share.export.value").to_owned(),
                    values: vec![t("look.share.export.value").to_owned()],
                    control: Control::Choice,
                    dim: false,
                    pending: false,
                },
                Item::Copy => Line::Row {
                    label: t("look.compare.copy.label").to_owned(),
                    value: t("look.compare.copy.value").to_owned(),
                    values: vec![t("look.compare.copy.value").to_owned()],
                    control: Control::Choice,
                    dim: super::compared::last().is_none(),
                    pending: false,
                },
                Item::Import => Line::Row {
                    label: t("look.share.import.label").to_owned(),
                    value: t("look.share.import.value").to_owned(),
                    values: vec![t("look.share.import.value").to_owned()],
                    control: Control::Choice,
                    dim: false,
                    pending: false,
                },
                Item::Restart => Line::Row {
                    label: t("look.restart.label").to_owned(),
                    value: t("look.restart.value").to_owned(),
                    values: vec![t("look.restart.value").to_owned()],
                    control: Control::Choice,
                    dim: false,
                    pending: false,
                },
                Item::Quit => Line::Row {
                    label: t("look.quit.label").to_owned(),
                    value: t("look.quit.value").to_owned(),
                    values: vec![t("look.quit.value").to_owned()],
                    control: Control::Choice,
                    dim: false,
                    pending: false,
                },
                Item::Bind(i) => {
                    let meta = &mouse::CONTROLS[i];
                    let waiting = menu::rebinding(s) == Some(i);
                    let value = if waiting { t("look.keys.waiting").to_owned() } else { mouse::format_binding(meta.key) };
                    Line::Row {
                        label: meta.label.to_owned(),
                        value: value.clone(),
                        values: vec![value],
                        control: Control::Key(waiting),
                        dim: false,
                        pending: false,
                    }
                }
                Item::KeysProfile => {
                    let names: Vec<String> = mouse::Profile::ALL.iter().map(|p| p.label().to_owned()).collect();
                    Line::Row {
                        label: t("look.keys.profile.label").to_owned(),
                        value: names[menu::keys_profile_index()].clone(),
                        values: names,
                        control: Control::Choice,
                        dim: false,
                        pending: false,
                    }
                }
                Item::KeysReset => Line::Row {
                    label: t("look.keys.reset.label").to_owned(),
                    value: t("look.keys.reset.value").to_owned(),
                    values: vec![t("look.keys.reset.value").to_owned()],
                    control: Control::Choice,
                    dim: false,
                    pending: false,
                },
                Item::KeyboardDriving => {
                    let on = mouse::keyboard_driving_wanted();
                    let pending = on != crate::vehicle::keyboard_driving();
                    pending_any |= pending;
                    Line::Row {
                        label: t("controls.keyboard_driving.label").to_owned(),
                        value: t(if on { "menu.choice.on" } else { "menu.choice.off" }).to_owned(),
                        values: vec![t("menu.choice.off").to_owned(), t("menu.choice.on").to_owned()],
                        control: Control::Switch(on),
                        dim: false,
                        pending,
                    }
                }
                Item::Text => Line::Row {
                    label: t("look.text.label").to_owned(),
                    value: t(text_size(s).1).to_owned(),
                    values: TEXTS.iter().map(|x| t(x.1).to_owned()).collect(),
                    control: Control::Choice,
                    dim: false,
                    pending: false,
                },
                Item::Heap => {
                    let read = super::extra::heap();
                    let pending = super::extra::asked().is_some_and(|a| Some(Some(a)) != read);
                    pending_any |= pending;
                    let shown = super::extra::asked().map(Some).or(read);
                    Line::Row {
                        label: t("look.heap.label").to_owned(),
                        value: shown.map_or_else(|| t("look.heap.unknown").to_owned(), heap_name),
                        values: super::extra::HEAPS.iter().map(|&mb| heap_name(Some(mb))).collect(),
                        control: Control::Choice,
                        dim: read.is_none(),
                        pending,
                    }
                }
                Item::Start(i) => {
                    let o = &super::extra::STARTS[i];
                    let at = super::extra::seen(s, i);
                    let fixed = super::extra::fixed(i);
                    let values: Vec<String> = o.all().iter().map(|v| super::extra::name(v.1).to_owned()).collect();
                    let off_on = o.all().len() == 2 && o.all().iter().all(|v| v.1.starts_with("menu.choice.o"));
                    Line::Row {
                        label: t(&format!("look.start.{}.label", o.key)).to_owned(),
                        value: values[at].clone(),
                        control: if off_on { Control::Switch(o.all()[at].0 == "1") } else { Control::Choice },
                        values,
                        dim: fixed || super::extra::why_not(s, i).is_some(),
                        pending: false,
                    }
                }
                Item::See => Line::Row {
                    label: t("look.see.label").to_owned(),
                    value: format!("{} %", menu::see(s)),
                    values: menu::SEES.iter().map(|v| format!("{v} %")).collect(),
                    control: Control::Choice,
                    dim: false,
                    pending: false,
                },
                Item::Console => {
                    let chosen = menu::series_s(s);
                    let running = crate::console::current() == crate::console::Console::SeriesS;
                    let pending = !menu::console_fixed() && chosen != running;
                    pending_any |= pending;
                    Line::Row {
                        label: t("look.console.label").to_owned(),
                        value: console_words[usize::from(chosen)].clone(),
                        values: console_words.to_vec(),
                        control: Control::Choice,
                        dim: menu::console_fixed(),
                        pending,
                    }
                }
                Item::Opt(o) => {
                    let opt = &s.opts[o];
                    if opt.env.is_none() && opt.wanted.is_some() {
                        changed.push(lines.len());
                    }
                    let label = menu::setting_label(opt.def).to_owned();
                    match &opt.env {
                        Some((text, at)) => {
                            let shown = opt
                                .def
                                .choices
                                .iter()
                                .find(|c| (c.value - *at).abs() < 1e-4)
                                .map_or_else(|| text.clone(), |c| c.text.to_owned());
                            Line::Row {
                                label,
                                value: shown.clone(),
                                values: vec![shown],
                                control: Control::Choice,
                                dim: true,
                                pending: false,
                            }
                        }
                        None => {
                            let picks = super::picks(opt);
                            let texts: Vec<&str> = opt.def.choices.iter().map(|c| c.text).collect();
                            let control = match opt.wanted {
                                Some(i) if texts == ["off", "on"] => Control::Switch(i == 1),
                                _ => Control::Choice,
                            };
                            let pending = opt.wanted != opt.running && matches!(opt.when(s.live), When::Start(_));
                            pending_any |= pending;
                            let values: Vec<String> = picks.into_iter().map(|p| with_size(s, opt, p, opt.display_text(p))).collect();
                            let value = with_size(s, opt, opt.wanted, opt.display_text(opt.wanted));
                            Line::Row { label, value, values, control, dim: unused(s, opt) || super::why_not(opt.def).is_some(), pending }
                        }
                    }
                }
            });
        }
    }
    let mut barred = Vec::new();
    let (help_title, help_text, options, mut notes) = match list.get(at) {
        Some(Item::Style) => (
            t("look.menu_style.label").to_owned(),
            t("look.menu_style.about").to_owned(),
            vec![(style_words[0].clone(), !menu::classic(s)), (style_words[1].clone(), menu::classic(s))],
            Vec::new(),
        ),
        Some(Item::Export) => (
            t("look.share.export.label").to_owned(),
            leila_core::i18n::format("look.share.export.about", &[&super::share::FILE_NAME]),
            Vec::new(),
            vec![t("look.share.effect").to_owned()],
        ),
        Some(Item::Copy) => (
            t("look.compare.copy.label").to_owned(),
            t("look.compare.copy.about").to_owned(),
            Vec::new(),
            super::compared::last().map(|line| format!("\t{line}")).into_iter().collect(),
        ),
        Some(Item::Import) => (
            t("look.share.import.label").to_owned(),
            t("look.share.import.about").to_owned(),
            Vec::new(),
            vec![t("look.share.effect").to_owned()],
        ),
        Some(Item::Restart) => (
            t("look.restart.label").to_owned(),
            t("look.restart.about").to_owned(),
            Vec::new(),
            Vec::new(),
        ),
        Some(Item::Quit) => (
            t("look.quit.label").to_owned(),
            t("look.quit.about").to_owned(),
            Vec::new(),
            Vec::new(),
        ),
        Some(&Item::Bind(i)) => {
            let meta = &mouse::CONTROLS[i];
            let mut notes = Vec::new();
            if menu::rebinding(s) == Some(i) {
                notes.push(t("look.keys.press").to_owned());
            }
            if !mouse::mnk_enabled() {
                notes.push(t("look.keys.mnk_off").to_owned());
            }
            let mine = key_names(&mouse::format_binding(meta.key));
            let shared: Vec<&str> = mouse::CONTROLS
                .iter()
                .enumerate()
                .filter(|&(j, m)| j != i && key_names(&mouse::format_binding(m.key)).iter().any(|k| mine.contains(k)))
                .map(|(_, m)| m.label)
                .collect();
            if !shared.is_empty() {
                notes.push(leila_core::i18n::format("look.keys.shared", &[&shared.join(", ")]));
            }
            let default = match mouse::classic_binding(meta.key) {
                Some(v) if v.eq_ignore_ascii_case("none") => t("look.keys.none").to_owned(),
                Some(v) => v.to_owned(),
                None if meta.default_text == "none" => t("look.keys.none").to_owned(),
                None => meta.default_text.to_owned(),
            };
            notes.push(format!("\t{}", leila_core::i18n::format("look.keys.default", &[&default])));
            notes.push(format!("\t{}", t("look.keys.how")));
            (meta.label.to_owned(), meta.about.to_owned(), Vec::new(), notes)
        }
        Some(Item::KeysProfile) => (
            t("look.keys.profile.label").to_owned(),
            t("look.keys.profile.about").to_owned(),
            mouse::Profile::ALL.iter().enumerate().map(|(j, p)| (p.label().to_owned(), j == menu::keys_profile_index())).collect(),
            vec![format!("\t{}", t("look.keys.saved"))],
        ),
        Some(Item::KeysReset) => (
            t("look.keys.reset.label").to_owned(),
            t("look.keys.reset.about").to_owned(),
            Vec::new(),
            vec![format!("\t{}", t("look.keys.saved"))],
        ),
        Some(Item::KeyboardDriving) => (
            t("controls.keyboard_driving.label").to_owned(),
            t("controls.about.keyboard_driving").to_owned(),
            vec![
                (t("menu.choice.off").to_owned(), !mouse::keyboard_driving_wanted()),
                (t("menu.choice.on").to_owned(), mouse::keyboard_driving_wanted()),
            ],
            Vec::new(),
        ),
        Some(Item::Text) => (
            t("look.text.label").to_owned(),
            t("look.text.about").to_owned(),
            TEXTS.iter().map(|x| (t(x.1).to_owned(), x.0 == text_size(s).0)).collect(),
            Vec::new(),
        ),
        Some(Item::Heap) => {
            let read = super::extra::heap();
            let mut notes = vec![t("look.heap.admin").to_owned()];
            if read.is_none() {
                notes.push(t("look.heap.unknown").to_owned());
            }
            if let Some(a) = super::extra::asked() {
                notes.push(format!("\t{}", leila_core::i18n::format("look.heap.asked", &[&heap_name(Some(a))])));
            }
            (
                t("look.heap.label").to_owned(),
                t("look.heap.about").to_owned(),
                super::extra::HEAPS.iter().map(|&mb| (heap_name(Some(mb)), read == Some(Some(mb)))).collect(),
                notes,
            )
        }
        Some(&Item::Start(i)) => {
            let o = &super::extra::STARTS[i];
            let at = super::extra::seen(s, i);
            let mut notes = if matches!(
                o.key,
                "display_mode"
                    | "graphics_preset"
                    | "ds_trigger_strength"
                    | "ds_lightbar"
                    | "haptics_gain"
            ) || o.key.starts_with("panel_")
                || (o.key == "ds_haptics" && crate::modules::gameinput::dualsense_haptics_live())
            {
                Vec::new()
            } else {
                vec![t("look.console.next").to_owned()]
            };
            if super::extra::fixed(i) {
                notes.push(locked("", false, from_launcher(), || {
                    leila_core::i18n::format("look.start.fixed_by", &[&o.first.unwrap_or("")])
                }));
            }
            if let Some(why) = super::extra::why_not(s, i) {
                notes.insert(0, t(why).to_owned());
            }
            if o.key == "straight_to_card" {
                notes.push(format!("\t{}", t(leila_gpu::heapfeed::card_way())));
                notes.extend(leila_gpu::card_way_hint().map(|hint| t(hint).to_owned()));
            }
            if o.key == "compare"
                && let Some(status) = leila_gpu::compare::status()
            {
                notes.extend(leila_gpu::compare::words(&status).into_iter().map(|w| format!("\t{w}")));
            }
            if super::extra::left_out(i) {
                notes.push(t("look.start.safe").to_owned());
            }
            (
                t(&format!("look.start.{}.label", o.key)).to_owned(),
                t(&format!("look.start.{}.about", o.key)).to_owned(),
                o.all().iter().enumerate().map(|(j, v)| (super::extra::name(v.1).to_owned(), j == at)).collect(),
                notes,
            )
        }
        Some(Item::See) => (
            t("look.see.label").to_owned(),
            t("look.see.about").to_owned(),
            menu::SEES.iter().map(|&v| (format!("{v} %"), v == menu::see(s))).collect(),
            Vec::new(),
        ),
        Some(Item::Console) => {
            let chosen = menu::series_s(s);
            let running = crate::console::current() == crate::console::Console::SeriesS;
            let mut notes = vec![t("look.console.next").to_owned()];
            if menu::console_fixed() {
                notes.push(t("look.console.cli").to_owned());
            }
            notes.push(format!("\t{}", leila_core::i18n::format("menu.status.this_run", &[&console_name(running)])));
            (
                t("look.console.label").to_owned(),
                t("look.console.about").to_owned(),
                vec![(console_words[0].clone(), !chosen), (console_words[1].clone(), chosen)],
                notes,
            )
        }
        Some(&Item::Opt(o)) => {
            let opt = &s.opts[o];
            let layer = opt.def.target.layer_default().is_some();
            let short = leila_core::i18n::text(if layer { "menu.value.default" } else { "menu.value.title" });
            let shown = opt.display_text(None);
            let whose = t(if layer { "look.default.layer_name" } else { "look.default.title_name" });
            let detail = shown.strip_prefix(short).map(str::trim).and_then(|d| d.strip_prefix('(')).and_then(|d| d.strip_suffix(')'));
            let default_text = match detail {
                Some(d) if !d.is_empty() => format!("{whose}: {d}"),
                _ => whose.to_owned(),
            };
            let mut options = vec![(with_size(s, opt, None, default_text), opt.wanted.is_none())];
            options.extend(super::picks(opt).into_iter().skip(1).map(|p| (with_size(s, opt, p, opt.display_text(p)), opt.wanted == p)));
            let mut notes = Vec::new();
            if let Some(why) = super::why_not(opt.def) {
                notes.push(t(why).to_owned());
            } else if matches!(opt.def.key, "frame_generation" | "frame_generator") && unused(s, opt) {
                notes.push(t("look.why.count_none").to_owned());
            } else if opt.def.key == "ray_reconstruction" && unused(s, opt) {
                notes.push(t("look.why.rr_dlss").to_owned());
            } else {
                let picks = super::picks(opt);
                barred = (0..picks.len()).filter(|&k| super::bar(opt, picks[k]).is_some()).collect();
                let on = s.menu.look.choosing.filter(|k| barred.contains(k)).or(barred.first().copied());
                let why = on.and_then(|k| super::bar(opt, picks[k]));
                notes.extend(why.map(|why| t(why).to_owned()));
            }
            if matches!(opt.def.key, "scaling_mode" | "upscaler_mode") {
                let (w, h) = output_size(s);
                notes.push(leila_core::i18n::format("look.res.output", &[&format!("{w} × {h}")]));
                if unused(s, opt) {
                    notes.push(t(if opt.def.key == "scaling_mode" { "look.res.unused_upscaler" } else { "look.res.needs_upscaler" }).to_owned());
                }
            }
            match (&opt.env, opt.def.env) {
                (Some((text, at)), Some(var)) => {
                    notes.push(locked(opt.def.key, *at == 0.0, from_launcher(), || {
                        leila_core::i18n::format("menu.effect.env", &[&var, text])
                    }));
                }
                _ => {
                    let when = opt.when(s.live);
                    let soon = matches!(when, When::Now | When::Reset);
                    let running = if opt.wanted != opt.running && !soon {
                        leila_core::i18n::format("menu.status.this_run", &[&opt.display_text(opt.running)])
                    } else {
                        super::ours_status(opt.def.target)
                    };
                    notes.push(format!("{}\t{running}", super::file::when_localized(when)));
                }
            }
            if opt.env.is_none() {
                let key = if opt.def.target.layer_default().is_some() { "look.default.layer" } else { "look.default.title" };
                notes.push(format!("	{}", t(key)));
            }
            if s.manager.is_none() && opt.def.target.in_block() {
                notes.push(t("menu.status.no_hooks").to_owned());
            }
            (menu::setting_label(opt.def).to_owned(), menu::setting_about(opt.def).to_owned(), options, notes)
        }
        None => (String::new(), String::new(), Vec::new(), Vec::new()),
    };
    let foot_note = match &s.menu.note {
        Some(note) => Some(note.clone()),
        None if pending_any => Some(t("look.pending_restart").to_owned()),
        None => None,
    };
    View {
        chinese,
        title: t(tabs[tab].name).to_owned(),
        changed,
        tabs: tabs.iter().map(|t_| upper(t(t_.name), chinese)).collect(),
        tab,
        lines,
        picked,
        help_title: upper(&help_title, chinese),
        help_text,
        options,
        barred,
        choosing: s.menu.look.choosing,
        notes,
        foot_note,
        pad: s.menu.look.pad,
        ask_reset: s.menu.look.ask_reset,
        see: menu::see(s),
        text: text_size(s).2,
        words: Words {
            options: t("look.options").to_owned(),
            buttons: [
                (upper(t("look.foot.reset_all"), chinese), 'Y'),
                (upper(t("look.foot.reset_default"), chinese), 'X'),
                (upper(t("look.foot.switch_tab"), chinese), 'T'),
                (upper(t("look.foot.select"), chinese), 'A'),
                (upper(t("look.foot.back"), chinese), 'B'),
            ],
            reset_title: upper(t("look.reset.title"), chinese),
            reset_text: t("look.reset.text").to_owned(),
            yes: upper(t("look.reset.yes"), chinese),
            no: upper(t("look.reset.no"), chinese),
        },
    }
}

fn opt_of<'a>(s: &'a State, key: &str) -> Option<&'a super::Opt> {
    s.opts.iter().find(|o| o.def.key == key)
}

fn value_of(opt: &super::Opt) -> Option<f64> {
    match &opt.env {
        Some((_, v)) => Some(*v),
        None => opt.wanted.map(|i| opt.def.choices[i].value),
    }
}

fn output_size(s: &State) -> (u32, u32) {
    match opt_of(s, "resolution").and_then(value_of) {
        Some(v) => leila_game::settings::size_of(v),
        None if crate::console::current() == crate::console::Console::SeriesS => (1920, 1080),
        None => (3840, 2160),
    }
}

fn upscaler_on(s: &State) -> bool {
    opt_of(s, "upscaler").and_then(value_of).is_none_or(|v| v != 0.0)
}

fn unused(s: &State, opt: &super::Opt) -> bool {
    match opt.def.key {
        "scaling_mode" => upscaler_on(s),
        "upscaler_mode" | "frame_generation" | "frame_generator" => !upscaler_on(s),
        "ray_reconstruction" => opt_of(s, "upscaler").and_then(value_of).is_some_and(|v| v != 1.0),
        _ => false,
    }
}

fn with_size(s: &State, opt: &super::Opt, pick: Option<usize>, text: String) -> String {
    let (w, h) = output_size(s);
    let size = match opt.def.key {
        "scaling_mode" => {
            let i = match pick {
                Some(i) => Some(i),
                None => opt.title.map(|v| v as usize),
            };
            i.and_then(|i| opt.def.choices.get(i)).and_then(|c| {
                let (a, b) = c.text.split_once('/')?;
                let (a, b): (f64, f64) = (a.parse().ok()?, b.parse().ok()?);
                Some(((w as f64 * a / b).round() as u32, (h as f64 * a / b).round() as u32))
            })
        }
        "upscaler_mode" => {
            let r = match &opt.env {
                Some((_, v)) => *v,
                None => pick.map_or(0.5, |i| opt.def.choices[i].value),
            };
            Some(upscaler_size((w, h), r))
        }
        _ => None,
    };
    match size {
        Some((a, b)) => format!("{text} · {a} × {b}"),
        None => text,
    }
}

fn upscaler_size(output: (u32, u32), r: f64) -> (u32, u32) {
    let (w, h) = leila_gpu::dlss::render_size_at(output.0 as i32, output.1 as i32, r);
    (w as u32, h as u32)
}

pub(super) fn show(s: &State) -> bool {
    if s.opts.is_empty() {
        return false;
    }
    let v = view(s);
    if Canvas::new(32, 32, v.chinese).is_none() {
        return false;
    }
    leila_gpu::overlay::show_painted(Arc::new(move |w, h| paint(&v, w, h)));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn untested_tabs() {
        assert_eq!(untested_tab("shadow_soft_shadows"), 1);
        assert_eq!(untested_tab("rt_local_shadows"), 1);
        assert_eq!(untested_tab("water_quality"), 3);
        assert_eq!(untested_tab("texture_distance_hd_models"), 2);
        assert_eq!(untested_tab("object_detail_distance"), 2);
        assert_eq!(untested_tab("draw_scale"), 2);
        assert_eq!(untested_tab("smart_detail"), 2);
        assert_eq!(untested_tab("crowd_density"), 0);
        assert_eq!(untested_tab("traffic_density"), 0);
        assert_eq!(untested_tab("lighting_quality"), 0);
    }

    #[test]
    fn a_locked_row_says_where_it_was_chosen() {
        let other = || "other".to_owned();
        assert_eq!(locked("upscaler", true, true, other), t("look.start.launcher"));
        assert_eq!(locked("ray_reconstruction", true, true, other), t("look.start.kept_off"));
        assert_eq!(locked("ray_reconstruction", false, true, other), t("look.start.launcher"));
        assert_eq!(locked("ray_reconstruction", true, false, other), "other");
    }

    #[test]
    fn every_picture_start_option_has_one_row() {
        let layout = LAYOUT.iter().flat_map(|(_, sections)| sections.iter()).flat_map(|(_, keys)| keys.iter());
        let extras = EXTRA_ROWS.iter().flat_map(|sections| sections.iter()).flat_map(|(_, keys)| keys.iter());
        let rows: Vec<&str> = layout.filter_map(|k| k.strip_prefix('+')).chain(extras.copied()).collect();
        for key in super::super::extra::PICTURE {
            assert_eq!(rows.iter().filter(|r| *r == key).count(), 1, "{key}");
        }
    }

    #[test]
    fn every_option_has_a_row_and_is_in_the_shared_list() {
        use leila_game::settings::SETTINGS;
        let opt = |def| super::super::Opt { def, wanted: None, running: None, queued: None, kept: false, title: None, env: None, host: None };
        let s = State {
            path: std::path::PathBuf::new(),
            file: super::super::file::File::parse(""),
            opts: SETTINGS.iter().map(opt).collect(),
            menu: super::super::menu::Menu::default(),
            manager: None,
            live: false,
            applied: false,
        };
        let items: Vec<Item> = tabs(&s).iter().flat_map(rows).collect();
        let count = |wanted: Item| items.iter().filter(|i| **i == wanted).count();
        let mut list = Vec::new();
        for (o, def) in SETTINGS.iter().enumerate() {
            assert_eq!(count(Item::Opt(o)), 1, "{} has no row", def.key);
            list.push(format!("setting {}", def.key));
        }
        for (i, start) in super::super::extra::STARTS.iter().enumerate() {
            assert_eq!(count(Item::Start(i)), 1, "{} has no row", start.key);
            list.push(format!("start {}", start.key));
        }
        list.sort();
        let shared: Vec<&str> = include_str!("../../../testdata/menu-options.txt").lines().collect();
        assert_eq!(list, shared);
    }

    #[test]
    fn the_upscaler_mode_size_is_the_one_the_upscaler_gets() {
        assert_eq!(upscaler_size((1920, 1080), 1.0), (1920, 1072));
        assert_eq!(upscaler_size((1920, 1080), 0.5), (960, 544));
        assert_eq!(upscaler_size((1920, 1080), 0.77), (1472, 832));
        assert_eq!(upscaler_size((1920, 1080), 2.0 / 3.0), (1280, 720));
        assert_eq!(upscaler_size((5120, 1440), 1.0), (4096, 1152));
        assert_eq!(upscaler_size((3840, 2160), 1.0), (3840, 2160));
    }

    #[test]
    fn controls_tab_includes_keyboard_driving_toggle() {
        let controls = LAYOUT
            .iter()
            .find(|(tab, _)| *tab == "look.tab.controls")
            .expect("controls tab");
        assert!(
            controls
                .1
                .iter()
                .any(|(_, items)| items.contains(&"*keyboard_driving"))
        );
    }

    fn bare_state() -> State {
        State {
            path: std::env::temp_dir().join(format!("leila-look-quit-{}", std::process::id())).join("settings.ini"),
            file: super::super::file::File::parse(""),
            opts: Vec::new(),
            menu: menu::Menu::default(),
            manager: None,
            live: false,
            applied: false,
        }
    }

    #[test]
    fn display_starts_with_a_single_counter_switch() {
        let layout = tabs(&bare_state());
        let display = layout.iter().find(|t| t.name == "look.tab.display").unwrap();
        let item = Item::Start(super::super::extra::start("panel_shown").unwrap());
        assert_eq!(rows(display)[0], item);
        assert_eq!(layout.iter().flat_map(rows).filter(|i| *i == item).count(), 1);
        let mode = Item::Start(super::super::extra::start("panel_view").unwrap());
        assert_eq!(rows(display).get(1), Some(&mode));
    }

    #[test]
    fn quit_is_the_last_row_of_the_menu_section_after_restart() {
        let tabs = tabs(&bare_state());
        let display = tabs.iter().find(|t| t.name == "look.tab.display").expect("display tab");
        let items = &display.sections.iter().find(|s| s.title == "look.section.menu").expect("menu section").items;
        assert_eq!(items[items.len() - 2..], [Item::Restart, Item::Quit]);
    }

    #[test]
    fn quit_asks_first_and_quits_on_the_next_enter() {
        use std::sync::atomic::Ordering::SeqCst;
        let mut s = bare_state();
        let tabs = tabs(&s);
        let tab = tabs.iter().position(|t| t.name == "look.tab.display").expect("display tab");
        let row = rows(&tabs[tab]).iter().position(|&i| i == Item::Quit).expect("quit row");
        s.menu.look.tab = tab;
        s.menu.look.row = vec![0; tabs.len()];
        s.menu.look.row[tab] = row;
        let asked = || Some(t("look.quit.again").to_owned());
        act_on(&mut s, CONFIRM);
        assert_eq!(s.menu.note, asked());
        assert!(!super::super::extra::QUIT_ASKED.load(SeqCst));
        act_on(&mut s, DOWN);
        act_on(&mut s, UP);
        assert_eq!(s.menu.look.row[tab], row);
        assert_eq!(s.menu.note, None);
        act_on(&mut s, CONFIRM);
        assert_eq!(s.menu.note, asked(), "asks again after being disarmed");
        assert!(!super::super::extra::QUIT_ASKED.load(SeqCst));
        act_on(&mut s, CONFIRM);
        assert!(super::super::extra::QUIT_ASKED.load(SeqCst));
    }

    fn sample(ask_reset: bool) -> View {
        let row = |label: &str, control| Line::Row {
            label: label.into(),
            value: "b".into(),
            values: vec!["a".into(), "b".into()],
            control,
            dim: false,
            pending: true,
        };
        View {
            chinese: false,
            title: "LEILA SETTINGS".into(),
            changed: vec![1],
            tabs: (0..7).map(|i| format!("TAB NUMBER {i}")).collect(),
            tab: 5,
            lines: vec![Line::Heading("H".into()), row("one", Control::Choice), row("two", Control::Switch(true))],
            picked: 1,
            help_title: "T".into(),
            help_text: "some help text that wraps".into(),
            options: vec![("a".into(), true), ("b".into(), false)],
            barred: vec![1],
            choosing: None,
            notes: vec!["note\tplain".into()],
            foot_note: Some("pending".into()),
            pad: false,
            ask_reset,
            see: 20,
            text: 1.0,
            words: Words {
                options: "Options".into(),
                buttons: [('Y', "RESET ALL"), ('X', "RESET"), ('T', "TAB"), ('A', "SELECT"), ('B', "BACK")].map(|(k, w)| (w.to_owned(), k)),
                reset_title: "RESET?".into(),
                reset_text: "text".into(),
                yes: "YES".into(),
                no: "NO".into(),
            },
        }
    }

    #[test]
    fn plum_layout_scales_to_wide_outputs() {
        for (w, h) in [(1920, 1080), (3440, 1440)] {
            let mut v = sample(false);
            v.tabs.resize(11, "LONG LOCALIZED SECTION NAME".into());
            let (_, _, px) = paint(&v, w, h).unwrap();
            let at = |x: u32, y: u32| px[((y * h / 1080) * w + x * h / 1080) as usize];
            assert!(at(90, 344)[0] > 220);
            assert!(at(10, 400)[3] > at(1800, 400)[3]);
        }
    }

    #[test]
    fn paints() {
        for ask in [false, true] {
            let (w, h, px) = paint(&sample(ask), 1280, 720).expect("painted");
            assert_eq!(px.len(), (w * h) as usize);
            assert!(px.iter().any(|p| p[3] == 255));
        }
        let (_, _, px) = paint(&sample(false), 1280, 720).unwrap();
        assert!(px.iter().any(|p| p[3] > 0 && p[3] < 255));
    }

    #[test]
    #[ignore = "writes a picture; run with LEILA_MENU_SHOT"]
    fn look_picture() {
        let Some(path) = std::env::var_os("LEILA_MENU_SHOT") else { return };
        let (w, h, px) = paint(&sample(false), 1920, 1080).unwrap();
        let mut ppm = format!("P6\n{w} {h}\n255\n").into_bytes();
        for p in px {
            ppm.extend_from_slice(&p[..3]);
        }
        std::fs::write(path, ppm).unwrap();
    }

    fn reference_rgba(px: &[u8]) -> Vec<[u8; 4]> {
        px.chunks_exact(4)
            .map(|p| [p[2], p[1], p[0], if p[3] == 0 { 255 } else { p[3] }])
            .collect()
    }

    #[test]
    fn to_rgba_matches_the_byte_conversion() {
        let src: Vec<u8> = (0..1032u32).map(|i| (i.wrapping_mul(37) % 251) as u8).collect();
        for len in [0usize, 4, 12, 28, 30, 32, 36, 64, 100, 1024] {
            for off in 0..4 {
                let slice = &src[off..off + len];
                assert_eq!(to_rgba(slice), reference_rgba(slice), "len {len} off {off}");
            }
        }
        assert_eq!(
            to_rgba(&[1, 2, 3, 0, 4, 5, 6, 204, 7, 8, 9, 255]),
            vec![[3u8, 2, 1, 255], [6, 5, 4, 204], [9, 8, 7, 255]]
        );
    }

    #[test]
    fn rounded_without_sqrt_is_bit_identical_to_hypot() {
        let old = |x0: f32, y0: f32, x1: f32, y1: f32, r: f32| {
            let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
            let (hx, hy) = ((x1 - x0) / 2.0 - r, (y1 - y0) / 2.0 - r);
            move |px: f32, py: f32| {
                let (qx, qy) = ((px - cx).abs() - hx, (py - cy).abs() - hy);
                qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
            }
        };
        for &(x0, y0, x1, y1, r) in &[
            (-10.0, -5.0, 50.0, 30.0, 4.0),
            (150.0, 96.0, 1770.0, 984.0, 26.0),
            (0.0, 0.0, 0.0, 0.0, 0.0),
            (10.3, 20.7, 11.1, 21.2, 0.4),
        ] {
            let fast = rounded(x0, y0, x1, y1, r);
            let reference = old(x0, y0, x1, y1, r);
            let (lo_x, hi_x, lo_y, hi_y) = (x0 - 2.0, x1 + 2.0, y0 - 2.0, y1 + 2.0);
            for iy in 0..25 {
                for ix in 0..25 {
                    let fx = lo_x + (hi_x - lo_x) * (ix as f32 + 0.5) / 25.0;
                    let fy = lo_y + (hi_y - lo_y) * (iy as f32 + 0.5) / 25.0;
                    assert_eq!(
                        fast(fx, fy).to_bits(),
                        reference(fx, fy).to_bits(),
                        "{x0},{y0},{x1},{y1} at {fx},{fy}"
                    );
                }
            }
        }
    }

    #[test]
    fn rect_fills_as_each_pixel_put() {
        let (w, h) = (40, 24);
        let rects = [
            (0.0, 0.0, 40.0, 24.0, 1.0),
            (2.3, 1.6, 30.7, 20.2, 1.0),
            (-5.5, 3.0, 12.25, 9.75, 1.0),
            (4.0, 4.0, 4.6, 30.0, 1.0),
            (1.5, 2.5, 38.5, 21.5, 0.6),
            (10.0, 10.0, 20.0, 12.0, 1.7),
        ];
        let rgb = PICKED;
        for solid in [false, true] {
            for (x0, y0, x1, y1, a) in rects {
                let start: Vec<u8> = (0..w * h * 4).map(|i| (i * 37 % 251) as u8).collect();
                let mut c = Canvas::new(w as u32, h as u32, false).unwrap();
                c.px().copy_from_slice(&start);
                c.rect(x0, y0, x1, y1, rgb, a, solid);
                let mut want = start.clone();
                for y in (y0.floor() as i32).max(0)..(y1.ceil() as i32).min(h) {
                    let cy = (y1.min(y as f32 + 1.0) - y0.max(y as f32)).clamp(0.0, 1.0);
                    for x in (x0.floor() as i32).max(0)..(x1.ceil() as i32).min(w) {
                        let cx = (x1.min(x as f32 + 1.0) - x0.max(x as f32)).clamp(0.0, 1.0);
                        let (a, i) = ((a * cx * cy).min(1.0), ((y * w + x) * 4) as usize);
                        if a <= 0.0 {
                            continue;
                        }
                        let p = &mut want[i..i + 4];
                        (p[0], p[1], p[2]) = (mix(p[0], rgb.2, a), mix(p[1], rgb.1, a), mix(p[2], rgb.0, a));
                        if solid {
                            let old = if p[3] == 0 { 255.0 } else { f32::from(p[3]) };
                            p[3] = (old + (255.0 - old) * a).round().clamp(1.0, 255.0) as u8;
                        }
                    }
                }
                assert!(c.px() == want.as_slice(), "rect {x0},{y0} to {x1},{y1} at {a}, solid {solid}");
            }
        }
    }

    #[test]
    fn finish_gives_rgba_with_gdi_letters_solid() {
        let mut c = Canvas::new(3, 1, false).unwrap();
        c.px().copy_from_slice(&[1, 2, 3, 0, 10, 20, 30, 204, 7, 8, 9, 255]);
        assert_eq!(c.finish(), vec![[3u8, 2, 1, 255], [30, 20, 10, 204], [9, 8, 7, 255]]);
    }

    fn reference_background(
        w: u32,
        h: u32,
        geo: Geo,
        card_box: (f32, f32, f32, f32),
        see: f32,
    ) -> Vec<u8> {
        let (x0, y0, x1, y1) = card_box;
        let r = geo.s(26.0);
        let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
        let (hx, hy) = ((x1 - x0) / 2.0 - r, (y1 - y0) / 2.0 - r);
        let card = move |fx: f32, fy: f32| {
            let (qx, qy) = ((fx - cx).abs() - hx, (fy - cy).abs() - hy);
            qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
        };
        let veil_a = 0.45 * (1.0 - see);
        let card_a = (1.0 - see).max(0.2);
        let glow_a = (geo.x(360.0), geo.y(120.0));
        let glow_b = (geo.x(1640.0), geo.y(980.0));
        let reach = geo.s(760.0);
        let (top, height) = (y0, y1 - y0);
        let mut px = vec![0u8; (w as usize * h as usize * 4) as usize];
        for y in 0..h as usize {
            let fy = y as f32 + 0.5;
            let base = mix_rgb(NIGHT_TOP, NIGHT_LOW, ((fy - top) / height).clamp(0.0, 1.0));
            for x in 0..w as usize {
                let fx = x as f32 + 0.5;
                let cover = (0.5 - card(fx, fy)).clamp(0.0, 1.0);
                let (col, a) = if cover > 0.0 {
                    let ga = (1.0 - (fx - glow_a.0).hypot(fy - glow_a.1) / reach).max(0.0).powi(2) * 0.18;
                    let gb = (1.0 - (fx - glow_b.0).hypot(fy - glow_b.1) / reach).max(0.0).powi(2) * 0.16;
                    let col = mix_rgb(mix_rgb(base, TEAL, ga), VIOLET, gb);
                    (mix_rgb(VEIL, col, cover), veil_a + (card_a - veil_a) * cover)
                } else {
                    (VEIL, veil_a)
                };
                let i = (y * w as usize + x) * 4;
                px[i..i + 4].copy_from_slice(&[
                    col.2,
                    col.1,
                    col.0,
                    (a * 255.0).round().clamp(1.0, 255.0) as u8,
                ]);
            }
        }
        px
    }

    #[test]
    fn background_matches_the_per_pixel_loop() {
        for (w, h) in [(64u32, 36u32), (97, 55), (160, 90)] {
            let k = (w as f32 / 1920.0).min(h as f32 / 1080.0);
            let geo = Geo {
                k,
                ox: 0.0,
                oy: (h as f32 - 1080.0 * k) / 2.0,
                text: 1.0,
            };
            let card_box = (geo.x(150.0), geo.y(96.0), geo.x(1770.0), geo.y(984.0));
            for see in [0.0f32, 0.2, 0.8] {
                let want = reference_background(w, h, geo, card_box, see);
                for threads in [1usize, 2, 4] {
                    let mut got = vec![0u8; w as usize * h as usize * 4];
                    paint_background(&mut got, w as usize, h as usize, geo, card_box, see, threads);
                    assert!(got == want, "{w}x{h} see {see} threads {threads}");
                }
            }
        }
    }

    #[test]
    fn paint_threads_parsing_defaults_off_and_clamps() {
        assert_eq!(parse_paint_threads(None, 16), 1);
        for off in ["", "  ", "0", "off", "junk"] {
            assert_eq!(parse_paint_threads(Some(off), 16), 1, "{off:?}");
        }
        for n in 1usize..=32 {
            assert_eq!(parse_paint_threads(Some(&n.to_string()), 16), n);
        }
        assert_eq!(parse_paint_threads(Some("99"), 16), 32);
        assert_eq!(parse_paint_threads(Some(" AUTO "), 16), 8);
        assert_eq!(parse_paint_threads(Some("auto"), 4), 4);
        assert_eq!(parse_paint_threads(Some("auto"), 1), 1);
    }
}
