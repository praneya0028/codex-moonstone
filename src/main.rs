//! Moonstone: a calm, fast face for the Codex CLI. Codex itself runs unchanged underneath.

mod about;
mod answers;
mod app;
mod areas;
mod atlas;
mod avatar;
mod board;
mod chart;
mod chats;
mod chess;
mod color;
mod config;
mod deck;
mod grid;
mod hud;
mod ink;
mod keys;
mod launch;
mod line;
mod map;
mod motion;
mod notes;
mod paint;
mod paste;
mod persona;
mod pictures;
mod pieces;
mod player;
mod pty;
mod recall;
mod screen;
mod session;
mod setup;
mod sidebar;
mod sides;
mod skin;
mod slash;
mod sound;
mod sprite;
mod stage;
mod statusline;
mod voice;
mod work;

use std::borrow::Cow;
use std::ffi::OsString;
use std::io::Write;

/// `moonstone --replay file cols rows light split`: runs a recording through the look, for tests.
/// Writes every step as a length and its bytes.
fn replay(args: &[&str]) {
    let raw = std::fs::read(args[0]).expect("recording");
    let number = |i: usize| args[i].parse::<usize>().unwrap();
    let mut skin = skin::Skin::new(number(1), number(2), args.get(5).copied().unwrap_or_default());
    skin.painter.pictures = args.get(6) == Some(&"1");
    skin.painter.hud = skin.painter.pictures;
    let mut now = 1_700_000_000_000;
    let colors: &[u8] =
        if args[3] == "1" { b"\x1b]11;rgb:ffff/ffff/ffff\x1b\\\x1b]10;rgb:1414/1414/1414\x1b\\" } else { b"\x1b]11;rgb:2424/2727/2e2e\x1b\\\x1b]10;rgb:ffff/ffff/ffff\x1b\\" };
    skin.learn(colors);
    skin.panel = args.get(7).and_then(|panel| panel.parse().ok()).unwrap_or(0);
    let mut out = std::io::stdout().lock();
    let mut send = |bytes: &[u8]| {
        out.write_all(&(bytes.len() as u32).to_le_bytes()).unwrap();
        out.write_all(bytes).unwrap();
    };
    let end = b"\x1b[?2026l";
    let mut seed = number(4) as i64;
    // Cut into pieces it stops in the middle of frames, where no letter has time to arrive.
    skin.painter.motion.still = seed != 0;
    let mut i = 0;
    while i < raw.len() {
        let to = if seed != 0 {
            seed = (seed * 1_103_515_245 + 12345) & 0x7fff_ffff;
            raw.len().min(i + 1 + (seed % 900) as usize)
        } else {
            raw[i..].windows(end.len()).position(|part| part == end).map_or(raw.len(), |at| i + at + end.len())
        };
        now += 32;
        let mut bytes = Vec::new();
        if skin.painter.core_size.is_some() && !skin.painter.core_ready {
            // The clock of a recording is faster than the threads that draw the reactor.
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        skin.feed(&raw[i..to], now, &mut bytes);
        send(&bytes);
        bytes.clear();
        // Time to finish what is still flowing in.
        now += 600;
        if skin.is_holding() {
            skin.flush(now, &mut bytes);
            now += 600;
        }
        skin.repaint(now, &mut bytes);
        send(&bytes);
        i = to;
    }
    let mut bytes = Vec::new();
    skin.flush(now, &mut bytes);
    skin.enabled = false;
    skin.repaint(now, &mut bytes);
    send(&bytes);
}

fn show_settings() {
    let config = config::Config::load();
    println!("theme        {}\navatar       {}", config.theme, config.avatar);
    for (name, value, about) in
        [("name", &config.name, "what your assistant is called"), ("you", &config.you, "what it calls you"), ("speaker", &config.speaker, "the voice it speaks with")]
    {
        let value = if value.is_empty() { "not set" } else { value };
        println!("{name:<12} {value}  \x1b[2m{about}\x1b[0m");
    }
    for switch in &config::SWITCHES {
        let state = if config.is_on(switch.name) { "\x1b[1mon \x1b[0m" } else { "\x1b[2moff\x1b[0m" };
        println!("{:<12} {state}  \x1b[2m{}\x1b[0m", switch.name, switch.about);
    }
    println!("{:<12} {}    \x1b[2mhow well your opponent plays chess, from 1 to {}\x1b[0m", "chess_level", config.level + 1, chess::LEVELS.len());
    for ((name, _), width) in sides::SIDES.iter().zip(config.widths) {
        println!("{name:<12} {width}    \x1b[2mcolumns of this side, 0 is the normal width. You can also drag its edge\x1b[0m");
    }
    println!("\nChange one with: moonstone set sound on");
}

fn change_setting(name: &str, value: &str) -> i32 {
    if ["name", "you", "speaker"].contains(&name) {
        if value.chars().count() > config::LONGEST_NAME || value.contains(|ch: char| ch.is_control() || "\"\\#".contains(ch)) {
            eprintln!("Use up to {} plain characters: moonstone set {name} Ada", config::LONGEST_NAME);
            return 2;
        }
        return save(name, &format!("\"{value}\""), &format!("{name} is {value} now"));
    }
    if name == "chess_level" {
        let most = chess::LEVELS.len();
        if !value.parse().is_ok_and(|level: usize| (1..=most).contains(&level)) {
            eprintln!("Use a number from 1 to {most}: moonstone set chess_level 4");
            return 2;
        }
        return save(name, value, &format!("Your opponent plays at level {value} of {most} now"));
    }
    if let Some((_, least)) = sides::SIDES.iter().find(|side| side.0 == name) {
        if !value.parse().is_ok_and(|width: usize| width == 0 || (*least..=400).contains(&width)) {
            eprintln!("Use at least {least} columns, or 0 for the normal width: moonstone set {name} {least}");
            return 2;
        }
        return save(name, value, &if value == "0" { format!("{name} is the normal one now") } else { format!("{name} is {value} columns now") });
    }
    let Some(switch) = config::SWITCHES.iter().find(|switch| switch.name == name) else {
        eprintln!("There is no setting called {name}. See them all with: moonstone settings");
        return 2;
    };
    let on = match value {
        "on" | "true" | "yes" => true,
        "off" | "false" | "no" => false,
        _ => {
            eprintln!("Use: moonstone set {name} on, or moonstone set {name} off");
            return 2;
        }
    };
    save(switch.name, &on.to_string(), &format!("{name} is {}", if on { "on" } else { "off" }))
}

fn save(name: &str, value: &str, done: &str) -> i32 {
    match config::set(name, value) {
        Ok(()) => {
            println!("{done}. Open a new tab to see it.");
            0
        }
        Err(error) => {
            eprintln!("moonstone could not save that: {error}");
            1
        }
    }
}

/// Numbers of the pictures in the list of companions. They stay in the scrollback.
const FIRST_LISTED: u32 = 0x6d6f_6f10;

fn show_avatars() {
    let config = config::Config::load();
    let mut theme = color::Theme::named(&config.theme);
    theme.set(Some(color::Color::rgb(0x1c1e24)), None);
    println!();
    if pty::is_terminal(1) && stage::is_supported() {
        // Room first, so nothing scrolls while they appear.
        let mut out = format!("{}\x1b[{}A", "\n".repeat(avatar::ROWS), avatar::ROWS).into_bytes();
        for (i, avatar) in avatar::AVATARS.iter().enumerate() {
            out.extend(format!("\r\x1b[{}C", 1 + i * (avatar::COLUMNS + 1)).into_bytes());
            let pose = sprite::Pose { wake: 16, ..sprite::Pose::default() };
            let picture = sprite::companion(avatar.name, &theme, pose, (avatar::COLUMNS * 16, avatar::ROWS * 32)).png(1.0);
            stage::show(FIRST_LISTED + i as u32, &pictures::base64(&picture), avatar::COLUMNS, avatar::ROWS, &mut out);
        }
        out.extend(format!("\r\x1b[{}B", avatar::ROWS).into_bytes());
        let _ = std::io::stdout().write_all(&out);
    } else {
        let motion = motion::Motion::default();
        let drawn: Vec<_> = avatar::AVATARS.iter().map(|avatar| avatar.draw(&theme, &motion, 1.0)).collect();
        for row in 0..avatar::ROWS {
            let mut line = Vec::new();
            for art in &drawn {
                line.extend_from_slice(b"\x1b[0m ");
                for cell in art[row] {
                    cell.style(&mut line);
                    line.extend(cell.column().to_string().into_bytes());
                }
            }
            println!("{}\x1b[0m", String::from_utf8_lossy(&line));
        }
    }
    println!("{}\n\nChoose one with: moonstone avatar <name>", avatar::AVATARS.iter().map(|avatar| format!("    {:<9}", avatar.name)).collect::<String>());
}

fn show_themes() {
    let current = config::Config::load().theme;
    for theme in &color::THEMES {
        let mut line = Vec::from(if theme.name == current { b"\x1b[1m> " } else { b"\x1b[2m  " });
        for color in color::Theme::named(theme.name).sample() {
            let [r, g, b] = color.channels();
            line.extend(format!("\x1b[0;38;2;{r};{g};{b}m██").into_bytes());
        }
        println!("{}\x1b[0m  {:<10} \x1b[2m{}\x1b[0m", String::from_utf8_lossy(&line), theme.name, theme.about);
    }
    println!("\nChoose one with: moonstone theme <name>");
}

fn main() {
    let mut args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let text: Vec<Cow<str>> = args.iter().map(|arg| arg.to_string_lossy()).collect();
    let words: Vec<&str> = text.iter().map(|word| &**word).collect();
    let code = match words[..] {
        ["--replay", _, _, _, _, _, ..] => return replay(&words[1..]),
        // Codex talks to it through a pipe. Typed by a person it is a prompt.
        ["statusline"] if !pty::is_terminal(0) => return statusline::serve(),
        ["themes"] | ["theme"] => return show_themes(),
        ["theme", name] if color::THEMES.iter().any(|theme| theme.name == name) => save("theme", &format!("\"{name}\""), &format!("The theme is {name} now")),
        ["theme", name] => {
            eprintln!("There is no theme called {name}. See them all with: moonstone themes");
            2
        }
        ["avatar"] | ["avatars"] => return show_avatars(),
        ["avatar", name] if avatar::AVATARS.iter().any(|avatar| avatar.name == name) => save("avatar", &format!("\"{name}\""), &format!("Your avatar is the {name} now")),
        ["avatar", name] => {
            eprintln!("There is no avatar called {name}. See them all with: moonstone avatars");
            2
        }
        ["settings"] => return show_settings(),
        ["set", name, value] => change_setting(name, value),
        ["setup"] => setup::run(false),
        ["setup", "--undo"] => setup::run(true),
        ["setup", ..] => {
            eprintln!("Use: moonstone setup, or moonstone setup --undo");
            2
        }
        ["--version" | "-V"] => {
            println!("moonstone {}", env!("CARGO_PKG_VERSION"));
            launch::become_codex(&args)
        }
        _ if launch::wants_plain(&args) || launch::find(&launch::codex()).is_none() => launch::become_codex(&args),
        _ => {
            launch::join_orca(&mut args);
            let config = config::Config::load();
            app::run(&launch::codex(), &args, launch::has_color(), &config, launch::voice_helper()).unwrap_or_else(|_| launch::become_codex(&args))
        }
    };
    std::process::exit(code);
}
