use crate::{config::{Config, GAME_EXE}, engine, launch, system};
use std::ffi::OsString;
use std::process::Stdio;

const INFO: &str = "--port-info";
const PREPARE: &str = "--port-prepare";

fn asked(args: impl Iterator<Item = OsString>) -> Option<Result<&'static str, ()>> {
    let (mut info, mut prepare) = (false, false);
    for arg in args.skip(1) {
        info |= arg == INFO;
        prepare |= arg == PREPARE;
    }
    match (info, prepare) {
        (true, true) => Some(Err(())),
        (true, false) => Some(Ok(INFO)),
        (false, true) => Some(Ok(PREPARE)),
        (false, false) => None,
    }
}

fn unknown(version: &str) -> String {
    format!("{{\"schema_version\":1,\"port\":\"leila\",\"version\":\"{version}\",\"settings\":{{}},\"preparation\":{{\"state\":\"unknown\"}}}}")
}

pub fn answered() -> Option<i32> {
    Some(asked(std::env::args_os())?.map_or(2, run))
}

fn run(flag: &'static str) -> i32 {
    let cfg = Config::load();
    let exe = engine::exe(&cfg.install_dir);
    if flag == PREPARE {
        if launch::game_running() {
            eprintln!("The game is running. Close it first.");
            return 1;
        }
        if let Err(e) = engine::unpack(&cfg.install_dir) {
            eprintln!("{}", crate::redact::text(&e));
            return 1;
        }
    }
    let game = cfg.game_dir.clone().map(|dir| dir.join(GAME_EXE)).filter(|game| game.is_file());
    let Some(game) = game.filter(|_| exe.is_file()) else {
        if flag == INFO {
            use std::io::Write;
            return i32::from(writeln!(std::io::stdout(), "{}", unknown(crate::update::current())).is_err());
        }
        eprintln!("Add your game folder in Leila first.");
        return 1;
    };
    let specs = system::specs();
    let (mut cmd, native, _) = launch::game_command(&cfg, &specs, &exe, Vec::new());
    cmd.args(launch::args(&cfg, &game, native)).arg(flag).stdin(Stdio::null()).stdout(Stdio::inherit()).stderr(Stdio::inherit());
    match cmd.status() {
        Ok(status) => status.code().unwrap_or(1),
        Err(e) => {
            eprintln!("{}", crate::redact::text(&format!("The game engine could not be started. {e}")));
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(list: &[&str]) -> Option<Result<&'static str, ()>> {
        asked(list.iter().map(OsString::from))
    }

    #[test]
    fn only_the_two_flags_are_answered() {
        assert_eq!(of(&["leila.exe"]), None);
        assert_eq!(of(&["leila.exe", "--play"]), None);
        assert_eq!(of(&["--port-info"]), None);
        assert_eq!(of(&["leila.exe", "--play", "--port-info"]), Some(Ok(INFO)));
        assert_eq!(of(&["leila.exe", "--port-prepare"]), Some(Ok(PREPARE)));
        assert_eq!(of(&["leila.exe", "--port-prepare", "--port-info"]), Some(Err(())));
    }

    #[test]
    fn a_copy_without_a_game_says_unknown() {
        let json: serde_json::Value = serde_json::from_str(&unknown("2.5.1")).unwrap();
        assert_eq!(json["port"], "leila");
        assert_eq!(json["preparation"]["state"], "unknown");
        assert!(json["settings"].as_object().unwrap().is_empty());
    }
}
