use std::path::Path;

use super::leila_menu_parts::{leila_actions, modmenu};

pub(crate) fn begin(started: Result<String, String>, base: usize, game: &Path) -> String {
    match started {
        Ok(said) => {
            modmenu::provide(modmenu::Actions { ask: leila_ask, last: leila_actions::last, status: leila_status });
            modmenu::install_font(base);
            modmenu::music::set_game_dir(game, base);
            modmenu::start();
            format!("{said}; F4 opens it")
        }
        Err(why) => format!("off: {why}"),
    }
}

#[test]
fn the_menu_names_the_weathers_in_the_order_of_the_actions() {
    assert!(modmenu::WEATHERS.iter().eq(leila_actions::WEATHER_KINDS.iter().map(|(name, _)| name)));
}

fn leila_ask(ask: modmenu::Ask) {
    use modmenu::Ask as A;
    use leila_actions::{Action, Feature as F, ask as queue};
    queue(match ask {
        A::Heal => Action::Heal,
        A::SetWanted(level) => Action::SetWanted(level),
        A::NeverWanted(on) => Action::NeverWanted(on),
        A::SetTime(hour, minute) => Action::SetTime(hour, minute),
        A::ClockPaused(on) => Action::ClockPaused(on),
        A::Weather(i) => Action::Weather(i),
        A::WeatherFreeze => Action::WeatherFreeze,
        A::WeatherFree => Action::WeatherFree,
        A::ClearRed => Action::Feature(F::ClearRed),
        A::ClearAll => Action::Feature(F::ClearAll),
        A::CleanPlayer => Action::Feature(F::CleanPlayer),
        A::Keep(keep, on) => Action::Feature(leila_keep(keep, on)),
        A::FastRun(times) => Action::Feature(F::FastRun(times)),
        A::CarBoost(times) => Action::Feature(F::CarBoost(times)),
        A::GameSpeed(percent) => Action::Feature(F::GameSpeed(percent)),
        A::Gravity(level) => Action::Feature(F::Gravity(level)),
        A::Traffic(percent) => Action::Feature(F::Density(0, percent)),
        A::People(percent) => Action::Feature(F::Density(1, percent)),
        A::ClearArea(m) => Action::Feature(F::ClearArea(m)),
        A::PutOutFires(m) => Action::Feature(F::PutOutFires(m)),
        A::Teleport(to) => Action::Feature(F::Teleport(to)),
        A::TeleportForward(m) => Action::Feature(F::TeleportForward(m)),
        A::TeleportWaypoint => Action::Feature(F::TeleportWaypoint),
        A::TeleportUndo => Action::Feature(F::TeleportUndo),
        A::Spawn { hash, inside, unlocked } => Action::Feature(F::Spawn { hash, inside, unlocked }),
        A::Preload(hash) => Action::Feature(F::Preload(hash)),
        A::RepairVehicle => Action::Feature(F::RepairVehicle),
        A::FlipVehicle => Action::Feature(F::FlipVehicle),
        A::Refuel => Action::Feature(F::Refuel),
        A::WashCar => Action::Feature(F::WashCar),
        A::UnlockCar => Action::Feature(F::UnlockCar),
        A::RemoveTracker => Action::Feature(F::RemoveTracker),
        A::GiveWeapon(weapon, ammo) => Action::Feature(F::GiveWeapon(weapon, ammo)),
        A::RefillAmmo => Action::Feature(F::RefillAmmo),
        A::AddCash(dollars) => Action::Feature(F::AddCash(dollars)),
        A::MaxStats(who) => Action::Feature(F::MaxStats(who)),
    });
}

fn leila_keep(keep: modmenu::Keep, on: bool) -> leila_actions::Feature {
    use modmenu::Keep as K;
    use leila_actions::{Feature as F, Switch as S};
    let switch = match keep {
        K::Invincible => return F::Invincible(on),
        K::CarIndestructible => return F::CarIndestructible(on),
        K::Stats => S::KeepStats,
        K::Stamina => S::Stamina,
        K::Focus => S::Focus,
        K::Ammo => S::Ammo,
        K::Fuel => S::Fuel,
        K::Tyres => S::Tyres,
        K::Nitro => S::Nitro,
        K::Breath => S::Breath,
        K::NoRagdoll => S::NoRagdoll,
        K::Invisible => S::Invisible,
        K::PeopleFlee => S::PeopleFlee,
    };
    F::Switch(switch, on)
}

fn leila_status() -> modmenu::Status {
    leila_actions::watch();
    let i = leila_actions::info();
    modmenu::Status {
        position: i.position,
        clock: i.clock,
        weather: i.weather,
        weathers: i.weathers,
        wanted: i.wanted,
        red: i.red,
        cash: i.cash,
        waypoint: i.waypoint,
    }
}
