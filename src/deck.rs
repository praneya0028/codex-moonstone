//! The deck: one key opens a panel with everything you can do here, in plain words. It drives Codex with Codex's own commands and
//! changes the look at once, without a new tab.

use std::borrow::Cow;
use std::path::PathBuf;

use crate::avatar::{self, AVATARS};
use crate::color::{Color, THEMES, Theme};
use crate::config::SWITCHES;
use crate::grid::*;
use crate::keys;
use crate::motion::Motion;
use crate::screen::Screen;
use crate::sidebar::Gauge;
use crate::world::PLACES;

type Area = (usize, usize, usize, usize);

const WIDTH: usize = 72;
/// Rows above the list: the line, your assistant and what you type.
const HEAD: usize = 8;
const LEAST: (usize, usize) = (44, 16);
const WORDS: usize = 4;
const ABOUT: usize = 24;
/// It is complete after this time. Any key ends the wait.
const OPENS_MS: f64 = 260.0;
const BEHIND: f64 = 0.62;
const CHOSEN: f64 = 0.16;
const LONGEST: usize = 30;
/// How many gauges there are at most, and how long each one is.
const GAUGES: usize = 3;
const GAUGE: usize = 10;

/// What a row of the deck does.
#[derive(Clone, PartialEq, Debug)]
pub enum Act {
    /// Opens a side chat, or goes to the one that is open.
    Side,
    /// Goes to your earlier messages.
    Rewind,
    /// Types a command of Codex and sends it.
    Command(&'static str),
    Talk,
    /// Closes or opens the right side.
    Panel,
    /// Goes to the earlier chats.
    Chats,
    /// Shows the project in 3D.
    Map,
    /// Opens the sheet for this project.
    Notes,
    Page(Page),
    /// Shows a setting without keeping it, or keeps it.
    Try(&'static str, &'static str),
    Keep(&'static str, &'static str),
    Flip(&'static str),
    Play(PathBuf),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Page {
    Main,
    Themes,
    Companions,
    Switches,
    Videos,
    Worlds,
}

/// The row that takes the suit off.
pub const NO_WORLD: &str = "off";

struct Row {
    name: Cow<'static, str>,
    about: &'static str,
    /// On the right: the key or the command for next time.
    key: &'static str,
    act: Act,
    /// A free line above it.
    gap: bool,
}

const fn row(name: &'static str, about: &'static str, key: &'static str, act: Act) -> Row {
    Row { name: Cow::Borrowed(name), about, key, act, gap: false }
}

/// The same row with a free line above it.
const fn next(name: &'static str, about: &'static str, key: &'static str, act: Act) -> Row {
    Row { name: Cow::Borrowed(name), about, key, act, gap: true }
}

/// What you need every day, the most used first.
const MAIN: [Row; 19] = [
    row("Ask on the side", "a second chat, right next to this one", "/side", Act::Side),
    row("Talk", "live and out loud, hands-free", "/talk", Act::Talk),
    row("Play a video", "right here, with its sound", "/play", Act::Page(Page::Videos)),
    row("Right side", "hide it or show it", "/panel", Act::Panel),
    next("Suit up", "step inside, this window becomes a room", "/suit", Act::Page(Page::Worlds)),
    row("Map", "fly through your project in 3D", "/map", Act::Map),
    row("Notes", "write and draw next to your chat", "/notes", Act::Notes),
    next("Model", "which one, and how hard it thinks", "/model", Act::Command("/model")),
    row("Go back", "change an earlier message", "esc esc", Act::Rewind),
    row("New chat", "a clean start", "/new", Act::Command("/new")),
    row("Earlier chats", "on the left, by project", "/chats", Act::Chats),
    row("Make room", "sum the chat up, so it can go on", "/compact", Act::Command("/compact")),
    row("Rename", "give this chat a name", "/rename", Act::Command("/rename")),
    next("What changed", "the changes in your files", "/diff", Act::Command("/diff")),
    row("Review", "find problems in the changes", "/review", Act::Command("/review")),
    row("Agents", "everything that is running", "/agents", Act::Command("/agents")),
    next("Theme", "five kinds of light", "›", Act::Page(Page::Themes)),
    row("Companion", "who works with you", "›", Act::Page(Page::Companions)),
    row("Switches", "voice, sounds, motion and more", "›", Act::Page(Page::Switches)),
];

/// These only show up when you type for them.
const MORE: [Row; 7] = [
    row("Plan", "a plan before anything changes", "/plan", Act::Command("/plan")),
    row("Goal", "a goal for a long task", "/goal", Act::Command("/goal")),
    row("Status", "this chat, its model and its limits", "/status", Act::Command("/status")),
    row("Permissions", "what Codex may do without asking", "/permissions", Act::Command("/permissions")),
    row("Tools", "the MCP servers and their tools", "/mcp", Act::Command("/mcp")),
    row("Branch off", "the same chat a second time", "/fork", Act::Command("/fork")),
    row("Recap", "what happened so far, in short", "/recap", Act::Command("/recap")),
];

struct Open {
    page: Page,
    since: i64,
    /// What you type to find something.
    words: String,
    at: usize,
    /// The first row that is shown.
    first: usize,
    /// How it looked before you tried something else.
    before: &'static str,
}

#[derive(Default)]
pub struct Deck {
    open: Option<Open>,
    /// Where its rows are: column, row, columns and number.
    spots: Vec<(usize, usize, usize, usize)>,
    area: Option<Area>,
    pub theme: String,
    pub avatar: String,
    /// The room of the suit, or nothing while it is off.
    pub world: String,
    /// Which switches are on.
    pub on: Vec<bool>,
    /// The videos in the folder you work in.
    pub videos: Vec<PathBuf>,
    /// A conversation is going on, so the same row ends it.
    pub talks: bool,
    /// What the status bar measures, in percent.
    pub gauges: Vec<Gauge>,
}

impl Deck {
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub fn area(&self) -> Option<Area> {
        self.area.filter(|_| self.is_open())
    }

    pub fn is_moving(&self, now: i64) -> bool {
        self.open.as_ref().is_some_and(|open| ((now - open.since) as f64) < OPENS_MS + 40.0)
    }

    pub fn show(&mut self, page: Page, now: i64) {
        self.turn(page, now);
    }

    /// Whether a file can be dropped on it now.
    pub fn takes_videos(&self) -> bool {
        self.open.as_ref().is_some_and(|open| open.page == Page::Videos)
    }

    pub fn shut(&mut self) {
        self.open = None;
        self.area = None;
        self.spots.clear();
    }

    fn rows(&self) -> Vec<Row> {
        let Some(open) = &self.open else { return Vec::new() };
        let mut all: Vec<Row> = match open.page {
            Page::Main if open.words.is_empty() => MAIN.into_iter().collect(),
            Page::Main => MAIN.into_iter().chain(MORE).collect(),
            Page::Themes => THEMES.iter().map(|theme| row(theme.name, theme.about, "", Act::Keep("theme", theme.name))).collect(),
            Page::Companions => AVATARS.iter().map(|avatar| row(avatar.name, "", "", Act::Keep("avatar", avatar.name))).collect(),
            Page::Worlds => PLACES
                .iter()
                .map(|place| (place.name, place.about))
                .chain([(NO_WORLD, "back to the normal look")])
                .map(|(name, about)| row(name, about, "", Act::Keep("world", name)))
                .collect(),
            Page::Videos => self
                .videos
                .iter()
                .map(|file| Row { name: file.file_name().unwrap_or_default().to_string_lossy().into_owned().into(), ..row("", "", "", Act::Play(file.clone())) })
                .collect(),
            Page::Switches => SWITCHES.iter().map(|switch| row(switch.title, switch.short, "", Act::Flip(switch.name))).collect(),
        };
        if let Some(row) = all.iter_mut().find(|row| row.act == Act::Talk).filter(|_| self.talks) {
            (row.name, row.about, row.key) = (Cow::Borrowed("Stop talking"), "the microphone goes off", "esc");
        }
        let words = open.words.to_lowercase();
        let is_wanted = |row: &Row| words.split_whitespace().all(|word| [&*row.name, row.about, row.key].iter().any(|text| text.to_lowercase().contains(word)));
        let mut found: Vec<Row> = all.into_iter().filter(is_wanted).collect();
        // What it is called counts more than what it does.
        let rank = |row: &Row| match row.name.to_lowercase().find(&words) {
            Some(0) => 0,
            Some(_) => 1,
            None => 2 + u8::from(!row.key.contains(&words)),
        };
        if !words.is_empty() {
            found.sort_by_key(rank);
        }
        found
    }

    /// Everything you press while it is open is for the deck. Returns what there is to do.
    pub fn handle(&mut self, input: &[u8], now: i64) -> Vec<Act> {
        let mut acts = Vec::new();
        for part in keys::parts(input) {
            if self.open.is_none() {
                break;
            }
            self.key(part, now, &mut acts);
        }
        acts
    }

    fn key(&mut self, part: &[u8], now: i64, acts: &mut Vec<Act>) {
        let rows = self.rows();
        let Some(open) = &mut self.open else { return };
        if let Some(mouse) = keys::mouse(part) {
            let hit = self.spots.iter().find(|(x, y, width, _)| mouse.y == *y && (*x..x + width).contains(&mouse.x)).map(|spot| spot.3);
            let (inside, moved) =
                (self.area.is_some_and(|(x, y, cols, tall)| (x..x + cols).contains(&mouse.x) && (y..y + tall).contains(&mouse.y)), hit.is_some_and(|hit| hit != open.at));
            if let Some(hit) = hit {
                open.at = hit;
            }
            if mouse.is_left_down() {
                match hit {
                    Some(hit) => return self.go(&rows[hit].act, now, acts),
                    None if !inside => return self.back(true, now, acts),
                    None => {}
                }
            }
            if moved {
                self.look(&rows, acts);
            }
            return;
        }
        if keys::is_passive(part) {
            return;
        }
        // Whoever presses a key does not want to wait for the last letters.
        open.since = open.since.min(now - OPENS_MS as i64);
        let count = rows.len();
        match part {
            _ if keys::is_escape(part) => return self.back(false, now, acts),
            _ if keys::is_interrupt(part) || keys::is_deck(part) => return self.back(true, now, acts),
            _ if keys::is_enter(part) => {
                if let Some(row) = rows.get(open.at) {
                    self.go(&row.act, now, acts);
                }
                return;
            }
            _ if keys::is_arrow(part, b'A') && count > 0 => open.at = (open.at + count - 1) % count,
            _ if (keys::is_arrow(part, b'B') || part == b"\t") && count > 0 => open.at = (open.at + 1) % count,
            _ if keys::is_arrow(part, b'D') && open.page != Page::Main => return self.back(false, now, acts),
            b"\x7f" | b"\x1b[127u" => {
                open.words.pop();
                (open.at, open.first) = (0, 0);
            }
            [byte @ 0x20..=0x7e] if open.words.len() < LONGEST => {
                open.words.push(*byte as char);
                (open.at, open.first) = (0, 0);
            }
            _ => return,
        }
        let rows = self.rows();
        self.look(&rows, acts);
    }

    /// Themes and companions are shown as soon as you come to them.
    fn look(&mut self, rows: &[Row], acts: &mut Vec<Act>) {
        let Some(open) = &self.open else { return };
        if let Some(Row { act: Act::Keep(name, value), .. }) = rows.get(open.at) {
            acts.push(Act::Try(name, value));
        }
    }

    fn go(&mut self, act: &Act, now: i64, acts: &mut Vec<Act>) {
        match act {
            Act::Page(page) => self.turn(*page, now),
            Act::Flip(_) => acts.push(act.clone()),
            // You want to see the room, not the menu.
            Act::Keep(name, _) if *name != "world" => {
                acts.push(act.clone());
                self.turn(Page::Main, now);
            }
            _ => {
                acts.push(act.clone());
                self.shut();
            }
        }
    }

    fn turn(&mut self, page: Page, now: i64) {
        let chosen = |names: &mut dyn Iterator<Item = &'static str>, wanted: &str| names.enumerate().find(|(_, name)| *name == wanted).unwrap_or((0, ""));
        let (at, before) = match page {
            Page::Themes => chosen(&mut THEMES.iter().map(|theme| theme.name), &self.theme),
            Page::Companions => chosen(&mut AVATARS.iter().map(|avatar| avatar.name), &self.avatar),
            Page::Worlds if self.world.is_empty() => (0, NO_WORLD),
            Page::Worlds => chosen(&mut PLACES.iter().map(|place| place.name), &self.world),
            _ => (0, ""),
        };
        self.open = Some(Open { page, since: now, words: String::new(), at, first: 0, before });
    }

    /// One step back, or all the way out. What you only tried goes back to how it was.
    fn back(&mut self, out: bool, now: i64, acts: &mut Vec<Act>) {
        let Some(open) = &self.open else { return };
        let page = open.page;
        match page {
            Page::Themes => acts.push(Act::Try("theme", open.before)),
            Page::Companions => acts.push(Act::Try("avatar", open.before)),
            Page::Worlds => acts.push(Act::Try("world", open.before)),
            _ => {}
        }
        if out || page == Page::Main { self.shut() } else { self.turn(Page::Main, now) }
    }

    /// Draws it over the screen and returns the place for the picture of your assistant.
    pub fn paint(&mut self, canvas: &mut Grid, screen: &mut Screen, theme: &Theme, motion: &Motion, you: &str, now: i64) -> Option<Area> {
        let rows = self.rows();
        let open = self.open.as_mut()?;
        self.spots.clear();
        let Grid { cols, rows: height, .. } = *canvas;
        if cols < LEAST.0 || height < LEAST.1 {
            self.shut();
            return None;
        }
        let palette = &theme.palette;
        let passed = if motion.still { 1.0 } else { ((now - open.since) as f64 / OPENS_MS).clamp(0.0, 1.0) };
        step_back(canvas, theme, passed.sqrt() * BEHIND);
        // The page keeps its height while you type, so nothing jumps.
        let whole: Vec<bool> = if open.page == Page::Main { MAIN.iter().map(|row| row.gap).collect() } else { vec![false; rows.len().max(1)] };
        let lines = whole.len() + whole.iter().filter(|gap| **gap).count();
        let room = lines.min(height - HEAD - 4);
        let (wide, tall) = (WIDTH.min(cols - 4), HEAD + room + 2);
        let (left, top) = ((cols - wide) / 2, (height - tall) / 2);
        self.area = Some((left, top, wide, tall));
        let sheet = theme.background.map(|back| back.mix(theme.message.unwrap_or(back), 0.55)).unwrap_or(Color::NONE);
        let turn = (now - open.since) as f64 / 900.0;
        for y in 0..tall {
            for x in 0..wide {
                let edge = match (x, y) {
                    (0, 0) => '╭',
                    (x, 0) if x == wide - 1 => '╮',
                    (0, y) if y == tall - 1 => '╰',
                    (x, y) if x == wide - 1 && y == tall - 1 => '╯',
                    (_, y) if y == 0 || y == tall - 1 => '─',
                    (x, _) if x == 0 || x == wide - 1 => '│',
                    _ => ' ',
                };
                // Its corners shine, and while it opens the light runs all around.
                let near = (x.min(wide - 1 - x) + y.min(tall - 1 - y) * 2) as f64;
                let shine = (1.0 - near / 9.0).max(1.0 - passed).clamp(0.0, 1.0);
                let ink = palette.rule.mix(theme.glow((x + y * 2) as f64 / 70.0 + turn * (1.0 - passed)), shine);
                canvas.cells[(top + y) * cols + left + x] = Cell::of(edge).fg(ink).bg(sheet);
            }
        }
        let mut put = |x: usize, y: usize, text: &str, style: Cell, delay: f64| -> usize {
            let mut cells: Vec<Cell> = screen.cells(text).into_iter().map(|cell| Cell { fg: style.fg, at: style.at, bg: style.bg, ..cell }).collect();
            cells.truncate((left + wide - 2).saturating_sub(x));
            let count = cells.len();
            if passed < 1.0 {
                let back: Vec<Color> = cells.iter().map(|cell| cell.bg).collect();
                motion.lock_on(theme, &mut cells, 0, (passed * 1.6 - delay * 0.6).clamp(0.0, 1.0));
                cells.iter_mut().zip(back).for_each(|(cell, bg)| cell.bg = bg);
            }
            canvas.cells[y * cols + x..y * cols + x + count].copy_from_slice(&cells);
            count
        };
        let plain = Cell::default().bg(sheet);
        let quiet = plain.fg(palette.soft);
        let beside = left + 3 + avatar::COLUMNS + 3;
        let title = match open.page {
            Page::Main if you.is_empty() => "What do you need?".into(),
            Page::Main => format!("What do you need, {you}?"),
            Page::Themes => "Which light?".into(),
            Page::Companions => "Who works with you?".into(),
            Page::Worlds => "Where do you want to be?".into(),
            Page::Switches => "How do you like it?".into(),
            Page::Videos => "What do we watch?".into(),
        };
        put(beside, top + 2, &title, plain.at(BOLD), 0.0);
        put(
            beside,
            top + 3,
            match open.page {
                Page::Main => "Type to find it, or go down the list",
                Page::Videos => "Drop a video here, or take one from this folder",
                _ => "Everything changes at once",
            },
            quiet,
            0.1,
        );
        let mark = put(beside, top + 5, "❯ ", plain.fg(palette.menu).at(BOLD), 0.1);
        let typed = put(beside + mark, top + 5, &open.words, plain, 0.0);
        put(beside + mark + typed, top + 5, "▏", plain.fg(palette.menu), 0.1);

        // The same numbers as in the status bar, as lines of light.
        let mut x = left + WORDS;
        for Gauge { name, percent, is_free } in self.gauges.iter().take(GAUGES) {
            let size = name.chars().count() + GAUGE + 11;
            if x + size + 2 > left + wide {
                break;
            }
            let at = x + put(x, top + 6, &format!("{name} "), quiet, 0.2);
            let full = (*percent as usize * GAUGE).div_ceil(100);
            for i in 0..GAUGE {
                let color = if i < full { theme.glow(i as f64 / GAUGE as f64 * 0.5) } else { palette.rule };
                put(at + i, top + 6, if i < full { "━" } else { "─" }, plain.fg(color), 0.2);
            }
            put(at + GAUGE, top + 6, &format!(" {percent}% {}", if *is_free { "free" } else { "used" }), quiet, 0.2);
            x += size + 3;
        }

        // The lines of the list, with its gaps when nothing is left out.
        let gaps = open.words.is_empty();
        let list: Vec<Option<usize>> = rows.iter().enumerate().flat_map(|(i, row)| [(gaps && row.gap).then_some(None), Some(Some(i))]).flatten().collect();
        open.at = open.at.min(rows.len().saturating_sub(1));
        let here = list.iter().position(|line| *line == Some(open.at)).unwrap_or(0);
        open.first = open.first.clamp((here + 1).saturating_sub(room), here).min(list.len().saturating_sub(room));
        for (k, line) in list.iter().enumerate().skip(open.first).take(room) {
            let Some(i) = *line else { continue };
            let (row, y) = (&rows[i], top + HEAD + k - open.first);
            let delay = (k - open.first) as f64 / room as f64;
            let is_here = i == open.at;
            let back = if is_here { sheet.mix(palette.menu, CHOSEN) } else { sheet };
            let line = Cell::default().bg(if sheet.is_none() { Color::NONE } else { back });
            if is_here {
                put(left + 1, y, &" ".repeat(wide - 2), line, 0.0);
                put(left + 2, y, "❯", line.fg(palette.menu).at(BOLD), delay);
            }
            put(left + WORDS, y, &row.name, if is_here { line.fg(palette.menu).at(BOLD) } else { line }, delay);
            let about = if is_here { line.fg(palette.menu) } else { line.fg(palette.soft) };
            match &row.act {
                Act::Keep("theme", name) => {
                    for (n, color) in Theme::named(name).sample().into_iter().enumerate() {
                        put(left + ABOUT + n * 2, y, "██", line.fg(color), delay);
                    }
                    put(left + ABOUT + 10, y, row.about, about, delay);
                }
                Act::Flip(name) => {
                    let on = SWITCHES.iter().position(|switch| switch.name == *name).is_some_and(|i| self.on.get(i) == Some(&true));
                    put(left + ABOUT, y, &cut(row.about, wide - ABOUT - 9), about, delay);
                    put(left + wide - 7, y, if on { "● on" } else { "○ off" }, line.fg(if on { palette.good } else { palette.soft }), delay);
                }
                _ => {
                    let size = row.key.chars().count();
                    put(left + ABOUT, y, &cut(row.about, wide - ABOUT - size - 4), about, delay);
                    put(left + wide - 3 - size, y, row.key, line.fg(palette.soft), delay);
                }
            }
            self.spots.push((left + 1, y, wide - 2, i));
        }
        if rows.is_empty() {
            put(
                left + WORDS,
                top + HEAD,
                if open.page == Page::Videos && open.words.is_empty() { "There is no video in this folder" } else { "Nothing here has that name" },
                quiet,
                0.0,
            );
        }
        let hint = match open.page {
            Page::Main => " ↑↓ choose · enter go · esc close ",
            Page::Videos => " ↑↓ choose · enter play · esc back ",
            _ => " ↑↓ choose · enter keep · esc back ",
        };
        put(left + 3, top + tall - 1, hint, quiet, 0.2);
        Some((left + 3, top + 2, avatar::COLUMNS, avatar::ROWS))
    }
}

/// A text that is too long for its place ends in dots.
fn cut(text: &str, room: usize) -> Cow<'_, str> {
    if text.chars().count() <= room { text.into() } else { text.chars().take(room.saturating_sub(1)).chain(['…']).collect::<String>().into() }
}

/// Everything behind a panel gets fainter.
pub fn step_back(canvas: &mut Grid, theme: &Theme, far: f64) {
    let (back, front) = (theme.background.unwrap_or(Color::rgb(0x1c1e24)), theme.foreground.unwrap_or(Color::rgb(0xffffff)));
    for cell in &mut canvas.cells {
        let ink = match cell.fg {
            fg if fg.is_none() => front,
            fg if fg.is_rgb() => fg,
            _ => theme.palette.soft,
        };
        cell.fg = ink.mix(back, far);
        if cell.bg.is_rgb() {
            cell.bg = cell.bg.mix(back, far);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deck() -> Deck {
        let mut deck = Deck { theme: "moonlight".into(), avatar: "armor".into(), on: vec![true; SWITCHES.len()], ..Deck::default() };
        deck.show(Page::Main, 1_000);
        deck
    }

    #[test]
    fn no_text_is_cut() {
        for page in [Page::Main, Page::Themes, Page::Companions, Page::Switches] {
            let mut deck = deck();
            deck.show(page, 1_000);
            let (mut canvas, mut screen) = (Grid::new(120, 50), Screen::new(120, 50));
            deck.paint(&mut canvas, &mut screen, &Theme::named(""), &Motion::default(), "Ada", 9_000);
            assert!((0..50).all(|y| canvas.row(y).iter().all(|cell| !cell.is('…'))));
        }
        assert!(MORE.iter().all(|row| row.about.chars().count() + row.key.chars().count() <= 44));
    }

    fn press(deck: &mut Deck, keys: &[&[u8]]) -> Vec<Act> {
        keys.iter().flat_map(|key| deck.handle(key, 2_000)).collect()
    }

    #[test]
    fn finds_by_name_first() {
        let names = |words: &str| {
            let mut deck = deck();
            press(&mut deck, &words.bytes().map(|byte| [byte]).collect::<Vec<_>>().iter().map(|key| &key[..]).collect::<Vec<_>>());
            deck.rows().iter().map(|row| row.name.to_string()).collect::<Vec<_>>()
        };
        assert_eq!((names("re")[0].as_str(), names("rev")[0].as_str()), ("Rename", "Review"));
        assert_eq!((names("side")[0].as_str(), names("panel")[0].as_str(), names("hide")[0].as_str()), ("Ask on the side", "Right side", "Right side"));
        assert_eq!(names("chats")[0], "Earlier chats");
        assert_eq!((names("rew").len(), names("esc")[0].as_str(), names("mo")[0].as_str()), (0, "Go back", "Model"));
        let mut talking = deck();
        talking.talks = true;
        assert_eq!((talking.rows()[1].name.as_ref(), talking.rows()[1].key), ("Stop talking", "esc"));
        // What is rare only shows up when you ask for it.
        assert!(names("recap") == ["Recap"] && !names("").contains(&"Recap".to_string()) && names("copy").is_empty());
        assert!(names("zzz").is_empty());
        // Nothing to go to: Enter does nothing and it stays open.
        let mut deck = deck();
        assert!(press(&mut deck, &[b"z", b"z", b"\r"]).is_empty() && deck.is_open());
    }

    #[test]
    fn goes_there_and_closes() {
        let mut deck = deck();
        assert_eq!(press(&mut deck, &[b"\r"]), [Act::Side]);
        assert!(!deck.is_open());
        // What comes after that in the same read is not lost in it.
        assert!(deck.handle(b"x", 2_000).is_empty());
        for close in [&b"\x1b"[..], b"\x03", b"\x0b"] {
            deck.show(Page::Main, 1_000);
            assert!(press(&mut deck, &[close]).is_empty() && !deck.is_open());
        }
    }

    #[test]
    fn what_you_only_try_does_not_stay() {
        let mut deck = deck();
        deck.show(Page::Themes, 1_000);
        assert_eq!(press(&mut deck, &[b"\x1b[B", b"\x1b"]), [Act::Try("theme", "ember"), Act::Try("theme", "moonlight")]);
        deck.show(Page::Themes, 1_000);
        assert_eq!(press(&mut deck, &[b"\x1b[B", b"\r"]), [Act::Try("theme", "ember"), Act::Keep("theme", "ember")]);
        deck.show(Page::Companions, 1_000);
        assert_eq!(press(&mut deck, &[b"\x1b[A", b"\x03"]), [Act::Try("avatar", "bunny"), Act::Try("avatar", "armor")]);
        assert!(!deck.is_open());
        // The suit goes on while you look at the rooms, and off again when you leave without one.
        deck.show(Page::Worlds, 1_000);
        assert_eq!(press(&mut deck, &[b"\x1b[B", b"\x1b"]), [Act::Try("world", "orbit"), Act::Try("world", NO_WORLD)]);
        deck.world = "castle".into();
        deck.show(Page::Worlds, 1_000);
        assert_eq!(press(&mut deck, &[b"\x1b[B", b"\r"]), [Act::Try("world", NO_WORLD), Act::Keep("world", NO_WORLD)]);
        assert!(!deck.is_open());
        // A switch stays open, so you can try the next one.
        deck.show(Page::Switches, 1_000);
        assert_eq!(press(&mut deck, &[b"\x1b[B", b"\r"]), [Act::Flip("voice")]);
        assert!(deck.is_open());
    }

    #[test]
    fn fits_every_window() {
        let theme = Theme::named("");
        for (cols, rows) in [(211, 63), (80, 24), (60, 20), (44, 16), (43, 40), (120, 15), (9, 3)] {
            let mut deck = deck();
            let (mut canvas, mut screen) = (Grid::new(cols, rows), Screen::new(cols, rows));
            for now in [1_000, 1_100, 1_500] {
                let place = deck.paint(&mut canvas, &mut screen, &theme, &Motion::default(), "Ada", now);
                assert_eq!(place.is_some(), cols >= LEAST.0 && rows >= LEAST.1, "{cols}x{rows}");
            }
            // The last row can be reached and is on the screen.
            if deck.is_open() {
                deck.handle(b"\x1b[A", 2_000);
                deck.paint(&mut canvas, &mut screen, &theme, &Motion::default(), "Ada", 2_000);
                assert!(deck.spots.iter().any(|spot| spot.3 == MAIN.len() - 1), "{cols}x{rows}");
            }
        }
    }
}
