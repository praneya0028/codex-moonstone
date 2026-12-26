//! Your earlier chats, on the left of a wide window and grouped by project. They come from the list Codex keeps on this computer, so what you
//! did in the Codex app is there too. The list is only read, and a chat opens with Codex's own `/resume`.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant, SystemTime};

use serde_json::Value;

use crate::color::Theme;
use crate::grid::*;
use crate::keys;
use crate::motion::Motion;
use crate::screen::Screen;

pub const WIDTH: usize = 36;
/// Codex keeps at least so many columns.
const LEAST: usize = 100;
const ROWS: usize = 16;
/// Chats of one project before the rest hides behind `more`.
const SHOWN: usize = 6;
const LONGEST: usize = 40;
const EVERY_MS: i64 = 3000;
const PINNED: &str = "pinned";
const CLICK: Duration = Duration::from_millis(250);
/// It stands in front of the word that brings the order by time back.
const ORDER: &str = "your own order · ";
/// Older versions of Codex know fewer columns.
const QUERIES: [&str; 2] = [
    "select id, coalesce(nullif(name,''), nullif(title,''), nullif(preview,''), first_user_message) as words, cwd, coalesce(git_origin_url,'') as origin, max(recency_at_ms, updated_at*1000) as at, is_pinned as pinned from threads where archived=0 and source not like '{%' and coalesce(thread_source,'')<>'tui_side_chat' order by at desc limit 400",
    "select id, title as words, cwd, coalesce(git_origin_url,'') as origin, updated_at*1000 as at, 0 as pinned from threads where archived=0 and source not like '{%' order by at desc limit 400",
];

/// Columns for the chats when Codex and the right side need theirs.
pub fn width(cols: usize, rows: usize, sidebar: usize) -> usize {
    if rows >= ROWS && cols >= WIDTH + LEAST + sidebar { WIDTH } else { 0 }
}

#[derive(Clone, Debug, PartialEq)]
struct Chat {
    id: String,
    title: String,
    folder: String,
    project: String,
    at: i64,
    pinned: bool,
    /// Its place among the chats you have put in order, from 1 on.
    place: usize,
}

/// What you have chosen.
#[derive(Debug, PartialEq)]
pub enum Go {
    New,
    Open(String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Row<'a> {
    New,
    Gap,
    Project(&'a str),
    Chat(&'a Chat),
    /// How many more a project has.
    More(&'a str, usize),
}

impl Row<'_> {
    fn is_choice(&self) -> bool {
        !matches!(self.pick(), None | Some(Pick::Project(_)))
    }

    fn pick(&self) -> Option<Pick> {
        match self {
            Row::New => Some(Pick::New),
            Row::Project(name) if *name != PINNED => Some(Pick::Project(name.to_string())),
            Row::Chat(chat) => Some(Pick::Chat(chat.id.clone())),
            Row::More(project, _) => Some(Pick::More(project.to_string())),
            _ => None,
        }
    }
}

/// What stands in a row that can be chosen.
#[derive(Clone, Debug, PartialEq)]
enum Pick {
    New,
    Chat(String),
    More(String),
    /// It can only be moved.
    Project(String),
    /// Everything goes back to the order in which it was used.
    ByTime,
}

/// What you hold with the mouse.
struct Held {
    pick: Pick,
    y: usize,
    since: Instant,
    has_moved: bool,
}

#[derive(Default)]
pub struct Chats {
    list: Vec<Chat>,
    coming: Option<Receiver<Option<Vec<Chat>>>>,
    asked_at: i64,
    /// When the list of Codex had changed for the last time.
    stamp: Option<SystemTime>,
    failed: bool,
    /// The list was there at least once, maybe without a chat in it.
    pub is_read: bool,
    /// The folder you are in.
    pub folder: String,
    /// The keyboard belongs to it.
    pub is_focused: bool,
    words: String,
    at: usize,
    first: usize,
    whole: Vec<String>,
    /// The one you came to from here.
    opened: Option<String>,
    /// What you see: the row of the window, the row of the list and what a click there means, also when the list has just changed.
    spots: Vec<(usize, usize, Pick)>,
    pub since: Option<i64>,
    held: Option<Held>,
    /// Rows of the list that fit.
    room: usize,
    /// The order you have made: names of projects and ids of chats. What is not in it stands above, the newest first.
    projects: Vec<String>,
    placed: Vec<String>,
    /// Where that order is kept.
    file: Option<PathBuf>,
}

impl Chats {
    /// Keeps the order you make in this file, and begins with what is in it.
    pub fn keep_in(&mut self, file: Option<PathBuf>) {
        self.file = file;
        self.recall();
    }

    fn recall(&mut self) {
        let Some(text) = self.file.as_ref().and_then(|file| std::fs::read_to_string(file).ok()) else { return };
        let order: Value = serde_json::from_str(&text).unwrap_or_default();
        let names = |name: &str| order[name].as_array().into_iter().flatten().filter_map(|name| name.as_str().map(String::from)).collect();
        (self.projects, self.placed) = (names("projects"), names("chats"));
        self.arrange();
    }

    fn save(&self) {
        let Some(file) = &self.file else { return };
        // Chats that are not in the list any more need no place.
        let placed: Vec<&String> = self.placed.iter().filter(|id| self.list.iter().any(|chat| chat.id == **id)).collect();
        if let Some(folder) = file.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        let _ = std::fs::write(file, serde_json::json!({ "projects": self.projects, "chats": placed }).to_string());
    }

    fn arrange(&mut self) {
        for chat in &mut self.list {
            chat.place = self.placed.iter().position(|id| *id == chat.id).map_or(0, |at| at + 1);
        }
    }

    /// The held row follows the mouse, one neighbor after the other.
    fn drag(&mut self, y: usize) {
        if y < 3 {
            self.first = self.first.saturating_sub(1);
        } else if y >= 3 + self.room && self.first + self.room < self.rows().len() {
            self.first += 1;
        }
        let Some(held) = &self.held else { return };
        let pick = held.pick.clone();
        let hand = self.first + y.clamp(3, 2 + self.room.max(1)) - 3;
        while self.step(&pick, hand) {}
    }

    /// Changes places with a neighbor when the hand is already there.
    fn step(&mut self, pick: &Pick, hand: usize) -> bool {
        let rows = self.rows();
        let Some(at) = rows.iter().position(|row| row.pick().as_ref() == Some(pick)) else { return false };
        match rows[at] {
            Row::Chat(chat) => {
                let near = if hand > at {
                    rows.get(at + 1)
                } else if hand < at {
                    rows.get(at - 1)
                } else {
                    None
                };
                let Some(Row::Chat(other)) = near else { return false };
                let (id, other) = (chat.id.clone(), other.id.clone());
                let group = |one: &&Chat| if chat.pinned { one.pinned } else { !one.pinned && one.project == chat.project };
                let mut order: Vec<&Chat> = self.list.iter().filter(group).collect();
                order.sort_by_key(|chat| chat.place);
                let mut order: Vec<String> = order.into_iter().map(|chat| chat.id.clone()).collect();
                swap(&mut order, &id, &other);
                self.placed.retain(|id| !order.contains(id));
                self.placed.extend(order);
                self.arrange();
            }
            Row::Project(name) => {
                let heads: Vec<(usize, &str)> = rows.iter().enumerate().filter_map(|(i, row)| if let Row::Project(name) = row { Some((i, *name)) } else { None }).collect();
                let Some(own) = heads.iter().position(|head| head.0 == at) else { return false };
                let end = |i: usize| heads.get(i + 1).map_or(rows.len() + 1, |head| head.0);
                let below = heads.get(own + 1).filter(|_| hand >= at + end(own + 1) - end(own));
                let above = own.checked_sub(1).map(|i| &heads[i]).filter(|head| hand <= head.0 && head.1 != PINNED);
                let Some(other) = below.or(above) else { return false };
                let (name, other) = (name.to_string(), other.1.to_string());
                let mut order: Vec<String> = heads.iter().map(|head| head.1.to_string()).filter(|name| name != PINNED).collect();
                swap(&mut order, &name, &other);
                self.projects = order;
            }
            _ => return false,
        }
        true
    }

    /// The keyboard goes there.
    pub fn focus(&mut self) {
        self.is_focused = true;
        self.words.clear();
        (self.at, self.first) = (self.rows().iter().position(|row| matches!(row, Row::Chat(_))).unwrap_or(0), 0);
    }

    pub fn leave(&mut self) {
        (self.is_focused, self.held) = (false, None);
        self.words.clear();
    }

    pub fn is_waiting(&self) -> bool {
        self.coming.is_some()
    }

    /// When to look again whether something has changed, also in the Codex app.
    pub fn due(&self) -> i64 {
        self.asked_at + EVERY_MS
    }

    /// Another chat came without a click in here.
    pub fn forget(&mut self) {
        self.opened = None;
    }

    /// Returns whether there is something new to show.
    pub fn follow(&mut self, now: i64) -> bool {
        let mut is_new = false;
        if let Some(coming) = &self.coming {
            match coming.try_recv() {
                Err(TryRecvError::Empty) => return false,
                Ok(Some(list)) => {
                    let is_first = self.list.is_empty();
                    // A chat that was not there before and stands in this folder is the one you have just begun.
                    let is_known = |id: &str| self.list.iter().any(|chat| chat.id == id);
                    if self.opened.is_none() && !is_first {
                        self.opened = list.iter().find(|chat| chat.folder == self.folder && !is_known(&chat.id)).map(|chat| chat.id.clone());
                    }
                    let chosen = self.spots.iter().find(|spot| spot.1 == self.at).map(|spot| spot.2.clone());
                    (self.list, self.failed, self.is_read, is_new) = (list, false, true, true);
                    self.arrange();
                    // What you have chosen stays chosen, wherever it stands now.
                    let place = self.rows().iter().position(|row| row.pick() == chosen);
                    match place.filter(|_| !is_first && chosen.is_some()) {
                        Some(at) => self.at = at,
                        None => self.find(),
                    }
                }
                _ => (self.failed, is_new) = (self.list.is_empty(), true),
            }
            self.coming = None;
        }
        if now < self.due() {
            return is_new;
        }
        self.asked_at = now;
        let Some(file) = database() else {
            self.failed = self.list.is_empty();
            return true;
        };
        let changed = |file: &Path| std::fs::metadata(file).and_then(|data| data.modified()).ok();
        let stamp = changed(&file).max(changed(&file.with_extension("sqlite-wal")));
        if stamp == self.stamp {
            return is_new;
        }
        self.stamp = stamp;
        let (send, coming) = channel();
        std::thread::spawn(move || send.send(QUERIES.iter().find_map(|query| read(&file, query))));
        self.coming = Some(coming);
        true
    }

    fn rows(&self) -> Vec<Row<'_>> {
        let words = self.words.to_lowercase();
        let fits = |chat: &&Chat| words.is_empty() || chat.title.to_lowercase().contains(&words) || chat.project.to_lowercase().contains(&words);
        let mut projects: Vec<&str> = Vec::new();
        for chat in self.list.iter().filter(|chat| !chat.pinned) {
            if !projects.contains(&chat.project.as_str()) {
                projects.push(&chat.project);
            }
        }
        // Where you are comes first, then what you used last.
        let here = self.list.iter().find(|chat| chat.folder == self.folder).map_or_else(|| project(&self.folder, ""), |chat| chat.project.clone());
        projects.sort_by_key(|project| match self.projects.iter().position(|name| name == project) {
            Some(at) => at + 2,
            None => usize::from(*project != here),
        });
        projects.insert(0, PINNED);
        let mut rows = if words.is_empty() { vec![Row::New] } else { Vec::new() };
        for project in projects {
            let mut chats: Vec<&Chat> =
                self.list.iter().filter(|chat| if project == PINNED { chat.pinned } else { !chat.pinned && chat.project == project }).filter(fits).collect();
            if chats.is_empty() {
                continue;
            }
            chats.sort_by_key(|chat| chat.place);
            let shown = if !words.is_empty() || project == PINNED || chats.len() <= SHOWN + 1 || self.whole.iter().any(|whole| whole == project) { chats.len() } else { SHOWN };
            rows.extend([Row::Gap, Row::Project(project)]);
            rows.extend(chats[..shown].iter().map(|chat| Row::Chat(chat)));
            if shown < chats.len() {
                rows.push(Row::More(project, chats.len() - shown));
            }
        }
        rows
    }

    /// Keys and clicks. Returns whether they were for it, and what to do.
    pub fn handle(&mut self, part: &[u8], left: usize) -> (bool, Option<Go>) {
        if let Some(mouse) = keys::mouse(part) {
            if let Some(held) = &mut self.held {
                if mouse.is_drag() {
                    // A quick click can slip into the next row.
                    held.has_moved |= held.y.abs_diff(mouse.y) > 1 || held.y != mouse.y && held.since.elapsed() > CLICK;
                    // In a list you have searched there are gaps between neighbors.
                    if held.has_moved && self.words.is_empty() {
                        self.drag(mouse.y);
                    }
                    return (true, None);
                }
                let held = self.held.take();
                if mouse.is_left_up() {
                    return match held {
                        Some(Held { has_moved: true, .. }) => {
                            self.save();
                            (true, None)
                        }
                        Some(Held { pick: pick @ Pick::Chat(_), .. }) => (true, self.go(pick)),
                        _ => {
                            self.focus();
                            (true, None)
                        }
                    };
                }
            }
            if mouse.x >= left {
                return (false, None);
            }
            if let Some(up) = mouse.wheel() {
                self.first = if up { self.first.saturating_sub(3) } else { (self.first + 3).min(self.rows().len().saturating_sub(3)) };
            } else if mouse.is_left_down() {
                match self.spots.iter().find(|spot| spot.0 == mouse.y).map(|spot| spot.2.clone()) {
                    // Whether you open it or move it shows when you let go.
                    Some(pick @ (Pick::Chat(_) | Pick::Project(_))) => {
                        self.recall();
                        self.held = Some(Held { pick, y: mouse.y, since: Instant::now(), has_moved: false });
                    }
                    Some(Pick::ByTime) if mouse.x < 2 + ORDER.chars().count() => self.focus(),
                    Some(pick) => return (true, self.go(pick)),
                    None => self.focus(),
                }
            } else {
                // Letting go and dragging may belong to something that began in the chat.
                return (false, None);
            }
            return (true, None);
        }
        if !self.is_focused || keys::is_passive(part) {
            return (false, None);
        }
        let count = self.rows().len();
        let step = |rows: &[Row], from: usize, by: usize| (1..=count).map(|i| (from + i * by) % count).find(|&i| rows[i].is_choice()).unwrap_or(from);
        match part {
            _ if keys::is_escape(part) || keys::is_interrupt(part) => self.leave(),
            _ if keys::is_enter(part) => {
                let pick = self.spots.iter().find(|spot| spot.1 == self.at).map(|spot| spot.2.clone());
                return (true, pick.and_then(|pick| self.go(pick)));
            }
            _ if keys::is_arrow(part, b'A') && count > 0 => self.at = step(&self.rows(), self.at, count - 1),
            _ if (keys::is_arrow(part, b'B') || part == b"\t") && count > 0 => self.at = step(&self.rows(), self.at, 1),
            b"\x7f" | b"\x1b[127u" => {
                self.words.pop();
                self.find();
            }
            // A command or a shortcut is meant for the chat.
            b"/" if self.words.is_empty() => {
                self.leave();
                return (false, None);
            }
            _ if part[0] >= 0x20 && part[0] != 0x7f => {
                if self.words.len() < LONGEST {
                    self.words.push_str(&String::from_utf8_lossy(part));
                    self.find();
                }
            }
            _ => {
                self.leave();
                return (false, None);
            }
        }
        (true, None)
    }

    fn find(&mut self) {
        (self.at, self.first) = (self.rows().iter().position(|row| matches!(row, Row::Chat(_))).unwrap_or(0), 0);
    }

    fn go(&mut self, pick: Pick) -> Option<Go> {
        let go = match pick {
            Pick::New => Go::New,
            Pick::Chat(id) => Go::Open(id),
            Pick::More(project) => {
                self.whole.push(project);
                return None;
            }
            Pick::ByTime => {
                (self.projects, self.placed) = (Vec::new(), Vec::new());
                self.arrange();
                self.save();
                return None;
            }
            Pick::Project(_) => return None,
        };
        self.leave();
        self.opened = if let Go::Open(id) = &go { Some(id.clone()) } else { None };
        Some(go)
    }

    pub fn paint(&mut self, canvas: &mut Grid, screen: &mut Screen, motion: &Motion, theme: &Theme, left: usize, now: i64) {
        let Grid { cols, rows: tall, .. } = *canvas;
        let palette = &theme.palette;
        let edge = theme.background.map_or(palette.rule, |back| back.mix(palette.rule, 0.6));
        for y in 0..tall {
            canvas.cells[y * cols..y * cols + left].fill(Cell::default());
            let middle = 1.0 - (y as f64 / tall as f64 - 0.35).abs() * 1.5;
            canvas.cells[y * cols + left - 1] = Cell::of('│').fg(theme.background.map_or(edge, |back| back.mix(edge, middle.clamp(0.0, 1.0))));
        }
        let (from, to) = (2, left - 3);
        let mut put = |x: usize, y: usize, cells: &[Cell]| {
            let count = cells.len().min(to.saturating_sub(x));
            canvas.cells[y * cols + x..y * cols + x + count].copy_from_slice(&cells[..count]);
        };
        let mut words = |text: &str, style: Cell| -> Vec<Cell> { screen.cells(text).into_iter().map(|cell| Cell { fg: style.fg, at: style.at, ..cell }).collect() };
        let (quiet, plain) = (Cell::default().fg(palette.soft), Cell::default());
        let line = |from: usize| vec![Cell::of('─').fg(edge); to.saturating_sub(from)];
        put(from, 1, &words("CHATS", plain.at(BOLD)));
        for x in from + 6..to - 2 {
            let color = if self.is_focused { theme.glow(x as f64 / 50.0 + motion.now as f64 / 2400.0) } else { edge };
            put(x, 1, &[Cell::of('─').fg(color)]);
        }
        put(to - 1, 1, &[quiet.with('×')]);

        let room = tall - 5;
        self.room = room;
        // What you choose with the keys is always in view.
        if self.is_focused && !(self.first..self.first + room).contains(&self.at) {
            self.first = self.at.saturating_sub(room / 2);
        }
        let list = self.rows();
        let first = self.first.min(list.len().saturating_sub(1));
        let mut spots = Vec::new();
        for (i, row) in list.iter().enumerate().skip(first).take(room) {
            let y = 3 + i - first;
            spots.extend(row.pick().map(|pick| (y, i, pick)));
            let is_held = self.held.as_ref().is_some_and(|held| held.has_moved && row.pick().as_ref() == Some(&held.pick));
            let is_chosen = self.is_focused && i == self.at && self.held.is_none();
            let mark = |ch: char| {
                if is_held {
                    Cell::of('↕').fg(palette.menu).at(BOLD)
                } else if is_chosen {
                    Cell::of('❯').fg(palette.menu).at(BOLD)
                } else {
                    Cell::of(ch).fg(palette.menu)
                }
            };
            match row {
                Row::Gap => {}
                Row::New => {
                    put(from, y, &[mark('+')]);
                    put(from + 2, y, &words("New chat", Cell::default().fg(palette.menu)));
                }
                Row::Project(name) => {
                    let style = if is_held { Cell::default().fg(palette.menu).at(BOLD) } else { quiet };
                    let name = cut(&words(&name.to_uppercase(), style), to - from - 4, quiet);
                    put(from, y, &name);
                    put(from + name.len() + 1, y, &line(from + name.len() + 1));
                }
                Row::Chat(chat) => {
                    let is_open = self.opened.as_ref() == Some(&chat.id);
                    let age = words(&age(now - chat.at), quiet);
                    put(from, y, &[mark(if is_open { '●' } else { ' ' })]);
                    let style = if is_open || is_chosen || is_held { plain.at(BOLD) } else { plain };
                    put(from + 2, y, &cut(&words(&chat.title, style), to - from - 3 - age.len(), quiet));
                    put(to - age.len(), y, &age);
                }
                Row::More(_, count) => {
                    put(from, y, &[mark(' ')]);
                    put(from + 2, y, &words(&format!("{count} more"), quiet));
                }
            }
        }
        if self.list.is_empty() {
            let text = match () {
                _ if self.failed => ["The list cannot be read.", "Type /resume instead."],
                _ if self.is_read => ["No chats yet", ""],
                _ => ["Looking for your chats", ""],
            };
            put(from, 5, &words(text[0], quiet));
            put(from, 6, &words(text[1], quiet));
        } else if list.is_empty() {
            put(from, 3, &words("Nothing with these words", quiet));
        }
        if self.is_focused {
            let text = if self.words.is_empty() { words("type to find", quiet) } else { words(&self.words, plain) };
            put(from, tall - 2, &[Cell::of('❯').fg(palette.menu)]);
            put(from + 2, tall - 2, &text);
            put(from, tall - 1, &words("↑↓ choose · Enter · Esc back", quiet));
        } else {
            put(from, tall - 1, &words("/chats hides this side", quiet));
            if !(self.projects.is_empty() && self.placed.is_empty()) {
                put(from, tall - 2, &words(ORDER, quiet));
                put(from + ORDER.chars().count(), tall - 2, &words("reset", Cell::default().fg(palette.menu)));
                spots.push((tall - 2, usize::MAX, Pick::ByTime));
            }
        }
        self.spots = spots;
        let since = *self.since.get_or_insert(motion.now);
        crate::sidebar::build_up(canvas, theme, motion, since, 0..left);
    }
}

fn swap(order: &mut [String], a: &str, b: &str) {
    if let (Some(a), Some(b)) = (order.iter().position(|name| name == a), order.iter().position(|name| name == b)) {
        order.swap(a, b);
    }
}

fn age(ms: i64) -> String {
    let minutes = ms / 60_000;
    match minutes {
        ..1 => "now".into(),
        1..60 => format!("{minutes}m"),
        60..1440 => format!("{}h", minutes / 60),
        1440..20160 => format!("{}d", minutes / 1440),
        20160..525_600 => format!("{}w", minutes / 10080),
        _ => format!("{}y", minutes / 525_600),
    }
}

/// The newest list of Codex on this computer.
fn database() -> Option<PathBuf> {
    let home = std::env::var_os("CODEX_HOME").map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".codex")))?;
    let number = |path: &PathBuf| path.file_name()?.to_str()?.strip_prefix("state_")?.strip_suffix(".sqlite")?.parse::<u32>().ok();
    std::fs::read_dir(home).ok()?.flatten().map(|entry| entry.path()).filter_map(|path| Some((number(&path)?, path))).max().map(|(_, path)| path)
}

/// Asks the sqlite3 of the system, which can only read here.
fn read(file: &Path, query: &str) -> Option<Vec<Chat>> {
    let mut child = Command::new("sqlite3").args(["-readonly", "-json"]).arg(file).arg(query).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let mut out = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut text = String::new();
        std::io::Read::read_to_string(&mut out, &mut text).ok().map(|_| text)
    });
    let started = SystemTime::now();
    while child.try_wait().ok()?.is_none() {
        if started.elapsed().is_ok_and(|time| time > Duration::from_secs(5)) {
            let _ = child.kill();
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let text = reader.join().ok()??;
    if !child.wait().ok()?.success() {
        return None;
    }
    Some(chats(&text))
}

fn chats(text: &str) -> Vec<Chat> {
    let rows: Vec<Value> = serde_json::from_str(text).unwrap_or_default();
    rows.iter()
        .filter_map(|row| {
            let id = row["id"].as_str()?;
            // It is typed into Codex, so it has to be an id and nothing else.
            let is_id = id.len() == 36 && id.bytes().all(|byte| byte.is_ascii_hexdigit() || byte == b'-');
            let title = one_line(row["words"].as_str()?);
            let folder = row["cwd"].as_str().unwrap_or_default();
            (is_id && !title.is_empty()).then(|| Chat {
                id: id.into(),
                title,
                project: project(folder, row["origin"].as_str().unwrap_or_default()),
                folder: folder.into(),
                at: row["at"].as_i64().unwrap_or(0),
                pinned: row["pinned"].as_i64() == Some(1),
                place: 0,
            })
        })
        .collect()
}

fn one_line(text: &str) -> String {
    let text: String = text.chars().take(200).map(|ch| if ch.is_control() { ' ' } else { ch }).collect();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The repository, so all worktrees of it stand together, or the folder.
fn project(folder: &str, origin: &str) -> String {
    let last = |path: &str| path.trim_end_matches('/').rsplit(['/', ':']).next().unwrap_or_default().to_string();
    let name = last(origin);
    if !name.is_empty() {
        return one_line(name.trim_end_matches(".git"));
    }
    // The app makes a folder for every chat without a project and names it after your first words.
    if folder.contains("/Documents/Codex/") {
        return "Codex app".into();
    }
    let main = folder.split("/.worktrees/").next().unwrap_or_default();
    if std::env::var("HOME").is_ok_and(|home| home == main) { "home".into() } else { one_line(&last(main)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000_000;

    fn list() -> Chats {
        let row = |i: usize, words: &str, cwd: &str, hours: i64, pinned: u8| {
            format!(r#"{{"id":"0000000{i}-0000-7000-8000-000000000000","words":"{words}","cwd":"{cwd}","origin":"","at":{},"pinned":{pinned}}}"#, NOW - hours * 3_600_000)
        };
        let rows = [
            row(1, "Fix the header", "/w/shop", 1, 0),
            row(2, "Colors\\n\\u001b[31m of the 你好 page", "/w/site/.worktrees/colors", 2, 0),
            row(3, "Release notes", "/w/site", 30, 0),
            row(4, "Ideas", "/w/shop", 400, 1),
            r#"{"id":"rm -rf","words":"no id","cwd":"/","origin":"","at":1,"pinned":0}"#.into(),
        ];
        Chats { list: chats(&format!("[{}]", rows.join(","))), folder: "/w/site".into(), ..Chats::default() }
    }

    fn shown(chats: &Chats) -> Vec<String> {
        chats
            .rows()
            .iter()
            .filter(|row| **row != Row::Gap)
            .map(|row| match row {
                Row::Project(name) => format!("[{name}]"),
                Row::Chat(chat) => chat.title.clone(),
                other => format!("{other:?}"),
            })
            .collect()
    }

    fn see(chats: &mut Chats) {
        chats.paint(&mut Grid::new(160, 40), &mut Screen::new(160, 40), &Motion::default(), &Theme::named(""), WIDTH, NOW);
    }

    #[test]
    fn opens_what_you_see() {
        let mut chats = list();
        see(&mut chats);
        chats.focus();
        let seen = chats.spots.iter().find(|spot| spot.2 == Pick::Chat("00000003-0000-7000-8000-000000000000".into())).unwrap().0;
        chats.at = chats.spots.iter().find(|spot| spot.0 == seen).unwrap().1;
        // The app has begun another chat, and nothing was drawn since.
        let (send, coming) = channel();
        let mut more = chats.list.clone();
        more.insert(0, Chat { id: "00000009-0000-7000-8000-000000000000".into(), title: "new".into(), ..more[1].clone() });
        send.send(Some(more)).unwrap();
        (chats.coming, chats.asked_at) = (Some(coming), NOW);
        assert!(chats.follow(NOW));
        let click = format!("\x1b[<0;5;{}M", seen + 1);
        assert_eq!(chats.handle(click.as_bytes(), WIDTH), (true, None));
        assert_eq!(chats.handle(click.replace('M', "m").as_bytes(), WIDTH).1, Some(Go::Open("00000003-0000-7000-8000-000000000000".into())));
        chats.focus();
        chats.at = chats.rows().iter().position(|row| row.pick() == Some(Pick::Chat("00000003-0000-7000-8000-000000000000".into()))).unwrap();
        see(&mut chats);
        assert_eq!(chats.handle(b"\r", WIDTH).1, Some(Go::Open("00000003-0000-7000-8000-000000000000".into())));
        // Letting go of the button is Codex's, wherever that happens.
        assert_eq!(chats.handle(b"\x1b[<0;5;9m", WIDTH), (false, None));
        chats.focus();
        chats.handle("é".as_bytes(), WIDTH);
        assert_eq!(chats.words, "é");
    }

    #[test]
    fn stands_in_groups() {
        let mut chats = list();
        assert_eq!(shown(&chats), ["New", "[pinned]", "Ideas", "[site]", "Colors [31m of the 你好 page", "Release notes", "[shop]", "Fix the header"]);
        chats.focus();
        for key in [&b"h"[..], b"e", b"a", b"d"] {
            chats.handle(key, WIDTH);
        }
        see(&mut chats);
        assert_eq!(shown(&chats), ["[shop]", "Fix the header"]);
        assert_eq!(chats.handle(b"\r", WIDTH), (true, Some(Go::Open("00000001-0000-7000-8000-000000000000".into()))));
        assert!(!chats.is_focused && chats.words.is_empty());
        chats.focus();
        for key in [&b"/"[..], b"\x07"] {
            chats.focus();
            assert_eq!((chats.handle(key, WIDTH), chats.is_focused), ((false, None), false));
        }
        // Then every key is Codex's again.
        assert_eq!(chats.handle(b"\r", WIDTH), (false, None));
    }

    /// Takes the row with these words, moves the mouse to that row and lets go.
    fn move_to(chats: &mut Chats, words: &str, to: usize) -> Vec<String> {
        see(chats);
        let row = |chats: &Chats, words: &str| {
            3 + chats.rows().iter().position(|row| matches!(row, Row::Project(name) if *name == words) || matches!(row, Row::Chat(chat) if chat.title == words)).unwrap()
        };
        let from = row(chats, words);
        assert_eq!(chats.handle(format!("\x1b[<0;5;{}M", from + 1).as_bytes(), WIDTH), (true, None));
        let mut y = from;
        while y != to {
            y = if y < to { y + 1 } else { y - 1 };
            assert_eq!(chats.handle(format!("\x1b[<32;200;{}M", y + 1).as_bytes(), WIDTH), (true, None));
        }
        assert_eq!(chats.handle(format!("\x1b[<0;200;{}m", y + 1).as_bytes(), WIDTH), (true, None));
        see(chats);
        shown(chats)
    }

    #[test]
    fn stands_where_you_put_it() {
        let file = std::env::temp_dir().join(format!("moonstone-order-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let mut chats = list();
        chats.keep_in(Some(file.clone()));
        // The second chat goes above the first one and stays in its project, however far you go.
        assert_eq!(move_to(&mut chats, "Release notes", 0)[3..6], ["[site]", "Release notes", "Colors [31m of the 你好 page"]);
        // The project you are in goes below the other one, but never above the pinned chats.
        assert_eq!(move_to(&mut chats, "site", 30)[3..], ["[shop]", "Fix the header", "[site]", "Release notes", "Colors [31m of the 你好 page"]);
        assert_eq!(move_to(&mut chats, "site", 0)[1..4], ["[pinned]", "Ideas", "[site]"]);
        // Another tab knows it, and a new chat stands on top.
        let mut other = list();
        let new = Chat { id: "00000009-0000-7000-8000-000000000000".into(), title: "new".into(), ..other.list[2].clone() };
        other.list.insert(0, new);
        other.keep_in(Some(file.clone()));
        assert_eq!(shown(&other)[3..7], ["[site]", "new", "Release notes", "Colors [31m of the 你好 page"]);
        // And everything goes back by time.
        let reset = chats.spots.last().unwrap().clone();
        assert_eq!(reset.2, Pick::ByTime);
        chats.handle(format!("\x1b[<0;5;{}M", reset.0 + 1).as_bytes(), WIDTH);
        assert_ne!(shown(&chats), shown(&list()));
        chats.leave();
        see(&mut chats);
        chats.handle(format!("\x1b[<0;21;{}M", reset.0 + 1).as_bytes(), WIDTH);
        assert_eq!(shown(&chats), shown(&list()));
        see(&mut chats);
        assert!(chats.spots.iter().all(|spot| spot.2 != Pick::ByTime));
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn a_shaky_click_is_a_click() {
        let mut chats = list();
        see(&mut chats);
        let y = 1 + chats.spots.iter().find(|spot| spot.2 == Pick::Chat("00000003-0000-7000-8000-000000000000".into())).unwrap().0;
        for key in [format!("\x1b[<0;5;{y}M"), format!("\x1b[<32;6;{}M", y + 1)] {
            assert_eq!(chats.handle(key.as_bytes(), WIDTH), (true, None));
        }
        assert_eq!(chats.handle(format!("\x1b[<0;6;{}m", y + 1).as_bytes(), WIDTH).1, Some(Go::Open("00000003-0000-7000-8000-000000000000".into())));
        assert_eq!(shown(&chats), shown(&list()));
    }

    #[test]
    fn long_groups_open_on_a_click() {
        let mut chats = list();
        let one = chats.list[0].clone();
        chats.list = (0..20).map(|i| Chat { title: format!("chat {i}"), ..one.clone() }).collect();
        assert_eq!(chats.rows().last(), Some(&Row::More("shop", 14)));
        see(&mut chats);
        let y = chats.spots.last().unwrap().0 + 1;
        assert_eq!(chats.handle(format!("\x1b[<0;5;{y}M").as_bytes(), WIDTH), (true, None));
        assert_eq!(chats.rows().len(), 23);
        // Clicks to the right of it are not for it.
        assert_eq!(chats.handle(b"\x1b[<0;90;5M", WIDTH), (false, None));
    }

    #[test]
    fn knows_projects_and_ages() {
        assert_eq!(project("/a/b/.worktrees/c", ""), "b");
        assert_eq!(project("/Users/ada/Documents/Codex/2026-12-19/why-is-the-sky", ""), "Codex app");
        assert_eq!((project("/x", "git@github.com:me/shop.git"), project("/x", "https://github.com/me/site/")), ("shop".into(), "site".into()));
        assert_eq!([30_000, 300_000, 7_200_000, 180_000_000, 2_000_000_000].map(age), ["now", "5m", "2h", "2d", "3w"]);
        assert_eq!((width(135, 40, 0), width(136, 40, 0), width(170, 40, 40), width(176, 40, 40), width(200, 15, 0)), (0, 36, 0, 36, 0));
    }
}
