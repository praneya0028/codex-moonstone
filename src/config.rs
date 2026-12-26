//! The few settings there are, in `~/.config/moonstone/config.toml`. The look is on from the start. Whatever changes how things behave
//! is off until you ask for it.

use std::path::PathBuf;
use std::{env, fs, io};

use unicode_width::UnicodeWidthStr;

use crate::avatar::AVATARS;
use crate::chess::LEVELS;
use crate::color::THEMES;
use crate::launch::home;
use crate::persona::first_name;
use crate::sides::{SIDES, Widths};

pub struct Switch {
    pub name: &'static str,
    /// The same in the deck, where there is less room.
    pub title: &'static str,
    pub short: &'static str,
    pub about: &'static str,
    normal: bool,
}

pub const SWITCHES: [Switch; 11] = [
    Switch {
        name: "steps",
        title: "Steps",
        short: "every step in full",
        about: "every command with its output and every change with its lines, right in the chat. /steps goes to Codex's short rows and back",
        normal: true,
    },
    Switch { name: "voice", title: "Voice", short: "hold space, /talk", about: "hold space to talk", normal: true },
    Switch { name: "motion", title: "Motion", short: "everything that moves", about: "animations, fades and the light that follows your typing", normal: true },
    Switch {
        name: "panel",
        title: "Right side",
        short: "the right side of a wide window",
        about: "in a wide window: what goes on, every step, the changed files and your limits. /panel hides it",
        normal: true,
    },
    Switch {
        name: "chats",
        title: "Left side",
        short: "your earlier chats",
        about: "in a wide window: your earlier chats, grouped by project, also those of the Codex app. /chats hides it",
        normal: false,
    },
    Switch { name: "hud", title: "Reactor", short: "and the live wave", about: "the reactor on an empty screen and the live wave while Codex works", normal: true },
    Switch {
        name: "sound",
        title: "Sounds",
        short: "when you are elsewhere",
        about: "a soft sound when Codex is done or needs you while you are in another window",
        normal: false,
    },
    Switch {
        name: "speak",
        title: "Speech",
        short: "greets, asks and reports",
        about: "your assistant greets you, says when it is done and reads the first sentence of the answer",
        normal: false,
    },
    Switch { name: "wait_for_me", title: "Wait for me", short: "questions never run out", about: "questions wait for your answer, Codex does not go on without it", normal: false },
    Switch { name: "ask_twice", title: "Ask twice", short: "before Esc or Ctrl+C ends it", about: "Esc and Ctrl+C ask once more before they stop or quit Codex", normal: false },
    Switch { name: "zen", title: "Zen", short: "no bars and no hints", about: "hide the status bar and the key hints", normal: false },
];

pub const LONGEST_NAME: usize = 24;

#[derive(Clone)]
pub struct Config {
    pub theme: String,
    pub avatar: String,
    /// What the assistant is called, what it calls you and the system voice it uses.
    pub name: String,
    pub you: String,
    pub speaker: String,
    /// How well your opponent plays chess, from 0 on.
    pub level: usize,
    /// How wide you have made the sides.
    pub widths: Widths,
    on: [bool; SWITCHES.len()],
}

pub fn path() -> Option<PathBuf> {
    let base = env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).or_else(|| Some(home()?.join(".config")))?;
    Some(base.join("moonstone").join("config.toml"))
}

fn lines() -> Vec<String> {
    path().and_then(|file| fs::read_to_string(file).ok()).map(|text| text.lines().map(String::from).collect()).unwrap_or_default()
}

/// `theme = "ember"  # note` split into its name and value.
fn entry(line: &str) -> Option<(&str, &str)> {
    let (name, value) = line.split('#').next()?.split_once('=')?;
    Some((name.trim(), value.trim().trim_matches('"')))
}

impl Config {
    pub fn load() -> Self {
        let mut config = Config {
            theme: THEMES[0].name.into(),
            avatar: AVATARS[0].name.into(),
            name: "Rock".into(),
            you: first_name(),
            speaker: "Daniel".into(),
            level: 2,
            widths: [0; 3],
            on: SWITCHES.map(|switch| switch.normal),
        };
        for line in lines() {
            match entry(&line) {
                Some(("theme", value)) => config.theme = value.into(),
                Some(("avatar", value)) => config.avatar = value.into(),
                Some(("name", value)) => config.name = value.into(),
                Some(("you", value)) => config.you = value.into(),
                Some(("speaker", value)) => config.speaker = value.into(),
                Some(("chess_level", value)) => config.level = value.parse().unwrap_or(3usize).clamp(1, LEVELS.len()) - 1,
                Some((name, value)) if SIDES.iter().any(|side| side.0 == name) => {
                    let at = SIDES.iter().position(|side| side.0 == name).unwrap_or(0);
                    config.widths[at] = value.parse().unwrap_or(0);
                }
                Some((name, value)) => {
                    // Its first name.
                    let name = if name == "cockpit" { "panel" } else { name };
                    if let Some(i) = SWITCHES.iter().position(|switch| switch.name == name) {
                        config.on[i] = value == "true" || (value != "false" && SWITCHES[i].normal);
                    }
                }
                None => {}
            }
        }
        // They go to the screen as they are.
        for name in [&mut config.name, &mut config.you, &mut config.speaker] {
            *name = name.chars().filter(|ch| !ch.is_control()).take(LONGEST_NAME).collect();
            if name.width() == 0 {
                name.clear();
            }
        }
        if let Ok(theme) = env::var("MOONSTONE_THEME") {
            config.theme = theme;
        }
        config
    }

    pub fn is_on(&self, name: &str) -> bool {
        SWITCHES.iter().position(|switch| switch.name == name).is_some_and(|i| self.on[i])
    }

    /// Which switches are on, in their order.
    pub fn switches(&self) -> Vec<bool> {
        self.on.to_vec()
    }

    /// Turns a switch around and tells what it is now.
    pub fn flip(&mut self, name: &str) -> bool {
        let Some(i) = SWITCHES.iter().position(|switch| switch.name == name) else { return false };
        self.on[i] = !self.on[i];
        self.on[i]
    }
}

/// Changes one setting and leaves every other line alone.
pub fn set(name: &str, value: &str) -> io::Result<()> {
    let file = path().ok_or(io::ErrorKind::NotFound)?;
    let mut lines = lines();
    let line = format!("{name} = {value}");
    match lines.iter_mut().find(|line| entry(line).is_some_and(|(known, _)| known == name || (known == "cockpit" && name == "panel"))) {
        Some(old) => *old = line,
        None => lines.push(line),
    }
    fs::create_dir_all(file.parent().ok_or(io::ErrorKind::NotFound)?)?;
    fs::write(file, lines.join("\n") + "\n")
}
