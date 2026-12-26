//! `/map`: the project at a glance. On the left stand its areas, whoever uses others above and what the others build on below. On the right
//! is what you have clicked: an area with its files, a file with its code, or what has changed in it. Nothing moves by itself.

use std::collections::HashMap;
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::SystemTime;

use crate::areas::{self, Area, DATABASE};
use crate::atlas::{self, Atlas};
use crate::chart::{self, Chart};
use crate::color::{Color, Theme};
use crate::grid::*;
use crate::ink;
use crate::keys;
use crate::screen::Screen;
use crate::session::{self, Row};
use crate::work::{Pen, plural};

/// A smaller window has no room for it.
pub const LEAST: (usize, usize) = (60, 18);
/// From this width on both halves stand next to each other.
const BOTH: usize = 112;
const LEFT: usize = 3;
/// The rows above and below both halves.
const HEAD: usize = 3;
const FOOT: usize = 2;
const LONGEST: usize = 40;
const MOST_FOUND: usize = 60;
const MOST_FILES: usize = 400;
const MOST_NEW: usize = 200;
/// How often git is asked what has changed.
const EVERY_MS: i64 = 2500;
const DIM: f64 = 0.62;
/// Files with these names begin things, when nobody else uses them.
const STARTS: [&str; 9] = ["main", "index", "app", "server", "cli", "root", "_layout", "manage", "__main__"];

/// What you want after looking around.
#[derive(Clone, Debug, PartialEq)]
pub enum Wish {
    /// Words for the input line. You send them yourself.
    Ask(String),
}

/// What Codex does while you look.
pub struct Now<'a> {
    pub doing: Option<&'a str>,
    pub is_busy: bool,
    /// Files it has changed since your last message.
    pub fresh: &'a [String],
}

#[derive(Clone, PartialEq, Debug)]
enum Place {
    /// The whole project, or the folder you have looked into.
    Home,
    Area(usize),
    File(String),
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum View {
    Code,
    Changes,
}

#[derive(Clone, PartialEq, Debug)]
enum Go {
    Area(usize),
    File(String, View),
    Inside(String),
    View(View),
    Wide,
    Ask,
    Close,
}

#[derive(Clone, PartialEq, Debug)]
struct Change {
    path: String,
    added: usize,
    removed: usize,
    /// git does not know it yet.
    is_new: bool,
}

/// A row on the right, with the words at its end and the places that can be clicked.
#[derive(Default)]
struct Line {
    cells: Vec<Cell>,
    end: Vec<Cell>,
    links: Vec<(Range<usize>, Go)>,
}

/// Where you were before.
#[derive(Clone)]
struct Stop {
    inside: String,
    place: Place,
    view: View,
    scroll: usize,
}

struct Reader {
    path: String,
    code: Vec<String>,
    trouble: Option<&'static str>,
    changed: Option<Vec<Row>>,
    coming: Option<Receiver<Vec<Row>>>,
    stamp: Option<SystemTime>,
    /// The changed lines as they were drawn last, and for which width.
    drawn: Option<(usize, Vec<Vec<Cell>>)>,
}

type Spot = ((usize, usize, usize), Go);

struct Open {
    coming: Option<Receiver<Result<Atlas, &'static str>>>,
    atlas: Atlas,
    /// Files by their path.
    index: HashMap<String, usize>,
    trouble: Option<&'static str>,
    areas: Vec<Area>,
    stop: Stop,
    trail: Vec<Stop>,
    reader: Option<Reader>,
    is_wide: bool,
    words: String,
    /// The area you point at, and the place on the right you point at or have chosen with the keys.
    hover: Option<usize>,
    under: Option<(usize, usize)>,
    chosen: Option<usize>,
    /// The picture, and the size it was made for.
    chart: Option<((usize, usize), Chart)>,
    down: usize,
    /// What can be clicked: row, first and last column. And the boxes.
    spots: Vec<Spot>,
    boxes: Vec<(chart::Place, usize)>,
    /// The rows on the right that lead somewhere, from the top.
    choices: Vec<(usize, Go)>,
    room: usize,
    /// The first column of the right half.
    half: usize,
    changes: Option<Vec<Change>>,
    asked: Option<Receiver<Option<Vec<Change>>>>,
    asked_at: i64,
}

#[derive(Default)]
pub struct Map {
    open: Option<Box<Open>>,
}

/// Everything that is not committed yet, with how many lines came and went.
fn changes(top: &Path) -> Option<Vec<Change>> {
    let text = |bytes: Vec<u8>| String::from_utf8_lossy(&bytes).into_owned();
    let is_fine = |path: &str| !path.is_empty() && session::clean(path) == path;
    let numbers = text(atlas::git(top, &["diff", "--numstat", "-z", "--no-renames", "--no-ext-diff", "--no-textconv", "HEAD"])?);
    let mut found: Vec<Change> = numbers
        .split('\0')
        .filter_map(|line| {
            let mut parts = line.splitn(3, '\t');
            let (added, removed, path) = (parts.next()?, parts.next()?, parts.next()?);
            // Pictures and the like have no lines.
            is_fine(path).then(|| Change { path: path.into(), added: added.parse().unwrap_or(0), removed: removed.parse().unwrap_or(0), is_new: false })
        })
        .collect();
    let new = text(atlas::git(top, &["ls-files", "-z", "--others", "--exclude-standard"])?);
    for path in new.split('\0').filter(|path| is_fine(path)).take(MOST_NEW) {
        let file = top.join(path);
        let bytes = if atlas::is_plain(&file) { fs::read(file).unwrap_or_default() } else { Vec::new() };
        // A picture has no lines, whatever bytes are in it.
        let added = if bytes.contains(&0) { 0 } else { String::from_utf8_lossy(&bytes).lines().count() };
        found.push(Change { path: path.into(), added, removed: 0, is_new: true });
    }
    found.sort_by(|a, b| a.path.cmp(&b.path));
    Some(found)
}

/// The changed lines of one file, as `/diff` shows them.
fn changed(top: &Path, path: &str) -> Vec<Row> {
    let known = atlas::git(top, &["diff", "--no-color", "--no-renames", "--no-ext-diff", "--no-textconv", "HEAD", "--", path]).unwrap_or_default();
    let text = String::from_utf8_lossy(&known);
    // Everything before the first `@@` is about the file.
    if let Some(start) = text.find("\n@@") {
        return session::changed(&text[start + 1..]);
    }
    let is_known = atlas::git(top, &["ls-files", "--error-unmatch", "--", path]).is_some();
    let file = top.join(path);
    let bytes = if is_known || !atlas::is_plain(&file) { Vec::new() } else { fs::read(file).unwrap_or_default() };
    if bytes.contains(&0) { Vec::new() } else { session::numbered(&String::from_utf8_lossy(&bytes), true) }
}

impl Reader {
    fn open(top: &Path, path: &str) -> Reader {
        let mut reader = Reader { path: path.into(), code: Vec::new(), trouble: None, changed: None, coming: None, stamp: None, drawn: None };
        reader.read(top);
        reader
    }

    fn read(&mut self, top: &Path) {
        let file = top.join(&self.path);
        self.stamp = fs::metadata(&file).and_then(|about| about.modified()).ok();
        (self.code, self.trouble) = match () {
            _ if fs::symlink_metadata(&file).is_err() => (Vec::new(), Some("This file is gone")),
            _ if !atlas::is_plain(&file) => (Vec::new(), Some("This file is too large to show here")),
            _ => match fs::read(&file) {
                Ok(bytes) if bytes.contains(&0) => (Vec::new(), Some("This file has no text")),
                Ok(bytes) => (String::from_utf8_lossy(&bytes).lines().map(session::clean).collect(), None),
                Err(_) => (Vec::new(), Some("This file cannot be read")),
            },
        };
        let (send, coming) = channel();
        let (top, path) = (top.to_path_buf(), self.path.clone());
        std::thread::spawn(move || send.send(changed(&top, &path)));
        self.coming = Some(coming);
    }

    /// Returns whether something new has come.
    fn follow(&mut self) -> bool {
        let Some(coming) = &self.coming else { return false };
        match coming.try_recv() {
            Ok(rows) => {
                (self.drawn, self.coming) = (None, None);
                self.changed.replace(rows) != self.changed
            }
            Err(TryRecvError::Empty) => false,
            Err(TryRecvError::Disconnected) => {
                self.coming = None;
                false
            }
        }
    }
}

fn name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn is_inside(path: &str, folder: &str) -> bool {
    folder.is_empty() || path.strip_prefix(folder).is_some_and(|rest| rest.starts_with('/'))
}

/// `84,310`
fn number(count: usize) -> String {
    let digits = count.to_string();
    let mut text = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

fn wrap(text: &str, wide: usize, most: usize) -> Vec<String> {
    let mut lines: Vec<String> = vec![String::new()];
    for word in text.split(' ') {
        let line = lines.last_mut().expect("there is always one");
        if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > wide {
            if lines.len() == most {
                lines.last_mut().expect("there is always one").push('…');
                break;
            }
            lines.push(word.into());
        } else {
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
    }
    lines
}

impl Map {
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub fn show(&mut self, folder: PathBuf, now: i64) {
        let (send, coming) = channel();
        std::thread::spawn(move || {
            let read = std::panic::catch_unwind(|| atlas::read(&folder));
            // Whoever closes the map does not wait for it.
            drop(send.send(read.unwrap_or(Err("This project cannot be read"))));
        });
        self.open = Some(Box::new(Open {
            coming: Some(coming),
            atlas: Atlas::default(),
            index: HashMap::new(),
            trouble: None,
            areas: Vec::new(),
            stop: Stop { inside: String::new(), place: Place::Home, view: View::Code, scroll: 0 },
            trail: Vec::new(),
            reader: None,
            is_wide: false,
            words: String::new(),
            hover: None,
            under: None,
            chosen: None,
            chart: None,
            down: 0,
            spots: Vec::new(),
            boxes: Vec::new(),
            choices: Vec::new(),
            room: 0,
            half: 0,
            changes: None,
            asked: None,
            asked_at: now - EVERY_MS,
        }));
    }

    pub fn shut(&mut self) {
        self.open = None;
    }

    /// Something is on its way.
    pub fn is_moving(&self) -> bool {
        self.open.as_ref().is_some_and(|open| open.coming.is_some() || open.asked.is_some() || open.reader.as_ref().is_some_and(|reader| reader.coming.is_some()))
    }

    /// When to ask git again.
    pub fn due(&self) -> Option<i64> {
        self.open.as_ref().filter(|open| open.coming.is_none() && open.trouble.is_none() && open.asked.is_none()).map(|open| open.asked_at + EVERY_MS)
    }

    pub fn tick(&mut self, now: i64) {
        if self.due().is_none_or(|due| now < due) {
            return;
        }
        let Some(open) = &mut self.open else { return };
        open.asked_at = now;
        let (send, asked) = channel();
        let top = open.atlas.top.clone();
        std::thread::spawn(move || send.send(changes(&top)));
        open.asked = Some(asked);
        // Codex may be writing to the file you read.
        if let Some(reader) = &mut open.reader {
            let stamp = fs::metadata(open.atlas.top.join(&reader.path)).and_then(|about| about.modified()).ok();
            if stamp != reader.stamp {
                reader.read(&open.atlas.top);
            }
        }
    }

    /// Takes every key while it is open.
    pub fn handle(&mut self, input: &[u8], _now: i64) -> Option<Wish> {
        for part in keys::letters(input) {
            let open = self.open.as_mut()?;
            let go = match () {
                _ if keys::is_interrupt(part) => Some(Go::Close),
                _ if keys::is_escape(part) => {
                    // One step back, and out in the end.
                    let is_out = !open.back();
                    is_out.then_some(Go::Close)
                }
                _ => match keys::mouse(part) {
                    Some(mouse) => open.mouse(mouse),
                    None if keys::is_enter(part) => open.enter(),
                    None if keys::is_passive(part) => None,
                    None => {
                        // From here on the keys lead, wherever the mouse rests.
                        (open.hover, open.under) = (None, None);
                        open.key(part);
                        None
                    }
                },
            };
            match go {
                Some(Go::Close) => {
                    self.open = None;
                    return None;
                }
                Some(Go::Ask) => {
                    let question = open.question();
                    self.open = None;
                    return Some(Wish::Ask(question));
                }
                Some(go) => open.go(go),
                None => {}
            }
        }
        None
    }

    pub fn paint(&mut self, canvas: &mut Grid, screen: &mut Screen, theme: &Theme, now: &Now) {
        let Some(open) = &mut self.open else { return };
        if canvas.cols < LEAST.0 || canvas.rows < LEAST.1 {
            self.open = None;
            return;
        }
        open.follow();
        open.paint(canvas, screen, theme, now);
    }
}

impl Open {
    fn follow(&mut self) {
        if let Some(coming) = &self.coming {
            match coming.try_recv() {
                Ok(Ok(atlas)) => {
                    self.index = atlas.nodes.iter().enumerate().filter(|(_, node)| !node.is_table).map(|(i, node)| (node.name.clone(), i)).collect();
                    (self.atlas, self.coming) = (atlas, None);
                    self.look_into(String::new());
                }
                Ok(Err(trouble)) => (self.trouble, self.coming) = (Some(trouble), None),
                Err(TryRecvError::Disconnected) => (self.trouble, self.coming) = (Some("This project cannot be read"), None),
                Err(TryRecvError::Empty) => {}
            }
        }
        if let Some(asked) = &self.asked {
            match asked.try_recv() {
                Ok(changes) => {
                    // What has changed again has other lines now.
                    if self.changes != changes
                        && let Some(reader) = &mut self.reader
                    {
                        reader.read(&self.atlas.top);
                    }
                    (self.changes, self.asked) = (changes, None);
                }
                Err(TryRecvError::Disconnected) => self.asked = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        if let Some(reader) = &mut self.reader {
            reader.follow();
        }
    }

    fn look_into(&mut self, folder: String) {
        self.areas = areas::areas(&self.atlas, &folder);
        self.stop.inside = folder;
        (self.chart, self.down, self.hover) = (None, 0, None);
    }

    fn key(&mut self, part: &[u8]) {
        let is_reading = self.words.is_empty() && matches!(self.stop.place, Place::File(_));
        let page = self.room.saturating_sub(2).max(1);
        match part {
            b"\x7f" | b"\x1b[127u" => {
                self.words.pop();
                (self.chosen, self.stop.scroll) = (None, 0);
            }
            b"\t" if is_reading => self.go(Go::View(if self.stop.view == View::Code { View::Changes } else { View::Code })),
            b"\t" => self.next(1),
            b"\x1b[Z" => self.next(-1),
            part if keys::is_arrow(part, b'A') && is_reading => self.stop.scroll = self.stop.scroll.saturating_sub(1),
            part if keys::is_arrow(part, b'B') && is_reading => self.stop.scroll += 1,
            part if keys::is_arrow(part, b'A') => self.choose(-1),
            part if keys::is_arrow(part, b'B') => self.choose(1),
            part if keys::is_arrow(part, b'D') => drop(self.back()),
            part if keys::page(part) == Some(true) => self.stop.scroll = self.stop.scroll.saturating_sub(page),
            part if keys::page(part) == Some(false) => self.stop.scroll += page,
            part => {
                let letter = std::str::from_utf8(part).ok().and_then(|text| text.chars().next()).filter(|ch| !ch.is_control());
                if let Some(ch) = letter.filter(|_| self.words.chars().count() < LONGEST) {
                    self.words.push(ch);
                    (self.chosen, self.stop.scroll) = (None, 0);
                }
            }
        }
    }

    /// The next row on the right that leads somewhere.
    fn choose(&mut self, by: isize) {
        if self.choices.is_empty() {
            return;
        }
        let last = self.choices.len() - 1;
        let at = match (self.chosen, by > 0) {
            (None, true) => self.choices.iter().position(|choice| choice.0 >= self.stop.scroll).unwrap_or(0),
            (None, false) => last,
            (Some(at), true) => (at + 1).min(last),
            (Some(at), false) => at.saturating_sub(1),
        };
        self.chosen = Some(at);
        let row = self.choices[at].0;
        if row < self.stop.scroll {
            self.stop.scroll = row;
        } else if row >= self.stop.scroll + self.room {
            self.stop.scroll = row + 1 - self.room;
        }
    }

    /// The next box, from the top to the bottom.
    fn next(&mut self, by: isize) {
        let Some((_, chart)) = &self.chart else { return };
        let mut order: Vec<usize> = (0..self.areas.len()).collect();
        order.sort_by_key(|&i| (chart.boxes[i].1, chart.boxes[i].0));
        let at = self.area().and_then(|area| order.iter().position(|&i| i == area)).map(|at| at as isize);
        let next = at.map_or(if by > 0 { 0 } else { -1 }, |at| at + by).rem_euclid(order.len().max(1) as isize) as usize;
        if let Some(&area) = order.get(next) {
            self.go(Go::Area(area));
        }
    }

    fn enter(&mut self) -> Option<Go> {
        if !self.words.is_empty() {
            // What you have typed counts, also when it is not on the screen yet.
            return self.matches().into_iter().nth(self.chosen.unwrap_or(0));
        }
        self.choices.get(self.chosen?).map(|choice| choice.1.clone())
    }

    fn mouse(&mut self, mouse: keys::Mouse) -> Option<Go> {
        let (x, y) = (mouse.x, mouse.y);
        if let Some(is_up) = mouse.wheel() {
            let at = if self.is_chart_shown() && (x < self.half || self.half == 0) { &mut self.down } else { &mut self.stop.scroll };
            *at = if is_up { at.saturating_sub(3) } else { *at + 3 };
            return None;
        }
        let spot = self.spots.iter().find(|((row, from, to), _)| *row == y && (*from..*to).contains(&x)).cloned();
        let area = self.boxes.iter().find(|((left, top, wide, tall), _)| (*left..left + wide).contains(&x) && (*top..top + tall).contains(&y)).map(|found| found.1);
        (self.hover, self.under) = (area, spot.as_ref().map(|spot| (spot.0.0, spot.0.1)));
        match () {
            _ if mouse.is_right_down() => {
                self.back();
                None
            }
            _ if !mouse.is_left_down() => None,
            _ => spot.map(|spot| spot.1).or(area.map(Go::Area)),
        }
    }

    fn is_chart_shown(&self) -> bool {
        self.half > 0 || (self.words.is_empty() && self.stop.place == Place::Home)
    }

    /// Returns false when there is nowhere to go back to.
    fn back(&mut self) -> bool {
        self.chosen = None;
        self.choices.clear();
        if !self.words.is_empty() {
            self.words.clear();
            self.stop.scroll = 0;
            return true;
        }
        let Some(stop) = self.trail.pop() else { return false };
        if stop.inside != self.stop.inside {
            self.look_into(stop.inside.clone());
        }
        self.reader = if let Place::File(path) = &stop.place { Some(Reader::open(&self.atlas.top, path)) } else { None };
        self.stop = stop;
        true
    }

    fn go(&mut self, go: Go) {
        let old = self.stop.clone();
        (self.chosen, self.under) = (None, None);
        self.choices.clear();
        self.words.clear();
        match go {
            Go::View(view) => return (self.stop.view, self.stop.scroll) = (view, 0),
            Go::Wide => return self.is_wide = !self.is_wide,
            Go::Inside(folder) => {
                self.look_into(folder);
                self.stop.place = Place::Home;
            }
            Go::Area(at) => match self.areas.get(at) {
                Some(area) if area.is_file => return self.go(Go::File(area.path.clone(), View::Code)),
                // Clicked again, a box lets go.
                Some(_) => self.stop.place = if self.stop.place == Place::Area(at) { Place::Home } else { Place::Area(at) },
                None => return,
            },
            Go::File(path, view) => {
                self.reader = Some(Reader::open(&self.atlas.top, &path));
                (self.stop.place, self.stop.view) = (Place::File(path), view);
            }
            Go::Ask | Go::Close => return,
        }
        self.stop.scroll = 0;
        if !matches!(self.stop.place, Place::File(_)) {
            self.reader = None;
        }
        if (&old.inside, &old.place) != (&self.stop.inside, &self.stop.place) {
            self.trail.push(old);
        }
    }

    /// The area that belongs to what you see on the right.
    fn area(&self) -> Option<usize> {
        match &self.stop.place {
            Place::Home => None,
            Place::Area(at) => Some(*at),
            Place::File(path) => {
                let file = self.index.get(path)?;
                self.areas.iter().position(|area| area.files.contains(file))
            }
        }
    }

    fn change(&self, path: &str) -> Option<&Change> {
        self.changes.as_ref()?.iter().find(|change| change.path == path)
    }

    /// What has changed in these files: how many, and their lines.
    fn sum(&self, files: &[usize]) -> (usize, usize, usize) {
        let Some(changes) = self.changes.as_ref().filter(|changes| !changes.is_empty()) else { return (0, 0, 0) };
        let own = changes.iter().filter(|change| self.index.get(&change.path).is_some_and(|file| files.contains(file)));
        own.fold((0, 0, 0), |sum, change| (sum.0 + 1, sum.1 + change.added, sum.2 + change.removed))
    }

    fn question(&self) -> String {
        let nodes = &self.atlas.nodes;
        let names = |files: &[usize], most: usize| files.iter().take(most).map(|&file| nodes[file].name.as_str()).collect::<Vec<_>>().join(", ");
        let titles = |most: usize| self.areas.iter().filter(|area| !area.is_beside).take(most).map(|area| area.title.as_str()).collect::<Vec<_>>().join(", ");
        const PLAIN: &str = "in plain words, as you would to somebody who is new here";
        match &self.stop.place {
            Place::Home if self.stop.inside.is_empty() => {
                format!("Explain how this project works, {PLAIN}: what its main parts do ({}), how they work together and where to start reading", titles(8))
            }
            Place::Home => format!("Explain the folder {}, {PLAIN}: what it is for and how its parts work together ({})", self.stop.inside, titles(8)),
            Place::Area(at) if self.areas[*at].title == DATABASE => {
                format!("Explain the database of this project, {PLAIN}: what each table is for, how they belong together and who writes to them")
            }
            Place::Area(at) => {
                let area = &self.areas[*at];
                let what = if area.path.is_empty() { "the files at the top of this project".into() } else { format!("the folder {}", area.path) };
                format!("Explain {what}, {PLAIN}: what it is for and how it works. Its main files are {}", names(&area.files, 4))
            }
            Place::File(path) if self.stop.view == View::Changes => format!("Explain what has changed in {path} since the last commit and why, {PLAIN}"),
            Place::File(path) => {
                let users = self.index.get(path).map(|&file| names(&self.atlas.needed_by[file], 3)).filter(|names| !names.is_empty());
                format!("Explain what {path} does and how it works, {PLAIN}{}", users.map_or(String::new(), |names| format!(". It is used by {names}")))
            }
        }
    }
}

/// Puts words onto the canvas inside a range of columns.
fn put(canvas: &mut Grid, y: usize, x: usize, to: usize, cells: &[Cell]) {
    if y < canvas.rows && x < to {
        let cells = clip(cells, to - x);
        let from = y * canvas.cols + x;
        canvas.cells[from..from + cells.len()].copy_from_slice(&cells);
    }
}

/// As much of it as there is room for. A wide character is there as a whole or not at all.
fn clip(cells: &[Cell], room: usize) -> Vec<Cell> {
    let mut kept = cells[..cells.len().min(room)].to_vec();
    if cells.get(room).is_some_and(|next| next.width == 0) {
        while kept.pop().is_some_and(|cell| cell.width == 0) {}
        kept.resize(room, Cell::default());
    }
    kept
}

/// The colors of the map in this theme.
struct Inks {
    plain: Cell,
    quiet: Cell,
    link: Cell,
    title: Cell,
    edge: Color,
    /// What the area you point at uses, and who uses it.
    uses: Color,
    used: Color,
    back: Color,
    front: Color,
}

impl Inks {
    fn new(theme: &Theme) -> Inks {
        let palette = &theme.palette;
        let front = theme.foreground.unwrap_or(Color::rgb(if theme.light { 0x1f2328 } else { 0xffffff }));
        let back = theme.background.unwrap_or(Color::rgb(if theme.light { 0xffffff } else { 0x1e1e1e }));
        Inks {
            plain: Cell::default(),
            quiet: Cell::default().fg(palette.soft),
            link: Cell::default().fg(palette.menu),
            title: Cell::default().at(BOLD),
            edge: palette.rule,
            uses: palette.good,
            used: palette.amber_or_code(),
            back,
            front,
        }
    }
}

impl Open {
    fn paint(&mut self, canvas: &mut Grid, screen: &mut Screen, theme: &Theme, now: &Now) {
        canvas.cells.fill(Cell::default());
        let inks = Inks::new(theme);
        let (cols, rows) = (canvas.cols, canvas.rows);
        (self.spots, self.boxes) = (Vec::new(), Vec::new());
        let mut pen = Pen::new(screen, theme, cols);
        self.head(canvas, &mut pen, &inks, now);
        let bottom = rows - FOOT;
        if self.coming.is_some() || self.trouble.is_some() {
            let text = pen.text(self.trouble.unwrap_or("Reading your project"), inks.quiet);
            return put(canvas, rows / 2, cols.saturating_sub(text.len()) / 2, cols, &text);
        }
        let is_reading = self.words.is_empty() && matches!(self.stop.place, Place::File(_));
        self.half = if cols >= BOTH && !(is_reading && self.is_wide) { cols * 53 / 100 } else { 0 };
        if self.is_chart_shown() {
            let to = if self.half > 0 { self.half } else { cols };
            self.draw_chart(canvas, &mut pen, &inks, (LEFT, to - LEFT + 1), HEAD..bottom, now);
        }
        if self.half > 0 || !self.is_chart_shown() {
            if self.half > 0 {
                for y in HEAD..bottom {
                    put(canvas, y, self.half, cols, &[Cell::of('│').fg(inks.edge.mix(inks.back, 0.35))]);
                }
            }
            let from = if self.half > 0 { self.half + LEFT } else { LEFT };
            self.draw_page(canvas, &mut pen, &inks, (from, cols - LEFT), HEAD..bottom);
        } else {
            // Without the right half this is the only way to a file.
            self.choices.clear();
        }
        self.foot(canvas, &mut pen, &inks);
    }

    fn spot(&mut self, y: usize, from: usize, size: usize, go: Go) -> bool {
        self.spots.push(((y, from, from + size), go));
        self.under == Some((y, from))
    }

    /// `shop › src                  ● Codex: npm test   ×`
    fn head(&mut self, canvas: &mut Grid, pen: &mut Pen, inks: &Inks, now: &Now) {
        let (cols, to) = (canvas.cols, canvas.cols - LEFT);
        let is_lit = self.spot(1, to - 2, 3, Go::Close);
        put(canvas, 1, to - 1, cols, &pen.text("×", if is_lit { inks.title } else { inks.quiet }));
        put(canvas, 2, LEFT, to, &vec![Cell::of('─').fg(inks.edge.mix(inks.back, 0.35)); cols]);
        let sum = self.changes.as_ref().map(|changes| changes.iter().fold((changes.len(), 0, 0), |sum, change| (sum.0, sum.1 + change.added, sum.2 + change.removed)));
        let mut state = match (now.doing, sum) {
            (Some(doing), _) => {
                let doing = pen.text(&session::clean(doing.lines().next().unwrap_or_default()), inks.plain);
                [pen.text("● Codex: ", Cell::default().fg(pen.theme().palette.menu)), cut(&doing, (cols / 3).max(12), inks.quiet)].concat()
            }
            _ if now.is_busy => pen.text("● Codex is at work", Cell::default().fg(pen.theme().palette.menu)),
            (_, Some((0, ..))) => pen.text("Everything is committed", inks.quiet),
            (_, Some((count, ..))) => pen.text(&format!("{} changed", plural(count, "file")), inks.quiet),
            _ => Vec::new(),
        };
        if let Some((count, added, removed)) = sum.filter(|sum| sum.0 > 0) {
            if now.doing.is_some() || now.is_busy {
                state.extend(pen.text(&format!(" · {}", plural(count, "file")), inks.quiet));
            }
            state.extend(counts(pen, added, removed));
        }
        let start = (to - 4).saturating_sub(state.len());
        put(canvas, 1, start, to - 3, &state);
        let mut x = LEFT;
        let mut path = String::new();
        let inside = self.stop.inside.clone();
        for (i, name) in std::iter::once(self.atlas.name.clone()).chain(inside.split('/').filter(|part| !part.is_empty()).map(String::from)).enumerate() {
            if i > 0 {
                put(canvas, 1, x, start.saturating_sub(2), &pen.text(" › ", inks.quiet));
                x += 3;
                path = if path.is_empty() { name.clone() } else { format!("{path}/{name}") };
            }
            let is_last = path == inside;
            let words = pen.text(if name.is_empty() { "map" } else { &name }, if is_last { inks.title } else { inks.quiet });
            let is_lit = !is_last && self.spot(1, x, words.len(), Go::Inside(path.clone()));
            put(canvas, 1, x, start.saturating_sub(2), &if is_lit { lit(words.clone(), inks) } else { words.clone() });
            x += words.len();
        }
    }

    /// One sentence about what you point at, or how to go on.
    fn foot(&mut self, canvas: &mut Grid, pen: &mut Pen, inks: &Inks) {
        let (y, to) = (canvas.rows - 1, canvas.cols - LEFT);
        if !self.words.is_empty() {
            let words = [pen.text("❯ ", inks.link), pen.text(&self.words, inks.plain), pen.text("   Enter opens · Esc clears", inks.quiet)].concat();
            return put(canvas, y, LEFT, to, &words);
        }
        let Some(at) = self.hover.filter(|at| *at < self.areas.len()) else {
            let text = match &self.stop.place {
                _ if !self.is_chart_shown() || self.half > 0 && self.stop.place != Place::Home => {
                    if matches!(self.stop.place, Place::File(_)) {
                        "Tab code or changes · type to find · Esc back"
                    } else {
                        "↑↓ and Enter choose · type to find · Esc back"
                    }
                }
                _ => "Click a box or a file · Tab next box · type to find · Esc closes",
            };
            return put(canvas, y, LEFT, to, &pen.text(text, inks.quiet));
        };
        let area = &self.areas[at];
        let mut words = pen.text(&area.title, inks.title);
        let mut say = |start: &str, links: &[(usize, u32)], color: Color| {
            if links.is_empty() {
                return;
            }
            let names: Vec<&str> = links.iter().take(4).map(|link| self.areas[link.0].title.as_str()).collect();
            let more = if links.len() > names.len() { format!(" and {} more", links.len() - names.len()) } else { String::new() };
            words.extend(pen.text(start, inks.quiet));
            words.extend(pen.text(&(names.join(", ") + &more), Cell::default().fg(color)));
        };
        say("  uses ", &area.uses, inks.uses);
        say("  is used by ", &area.used_by, inks.used);
        if area.uses.is_empty() && area.used_by.is_empty() {
            words.extend(pen.text("  has no connection to the other parts", inks.quiet));
        }
        put(canvas, y, LEFT, to, &cut(&words, to - LEFT, inks.quiet));
    }

    fn draw_chart(&mut self, canvas: &mut Grid, pen: &mut Pen, inks: &Inks, (from, to): (usize, usize), rows: Range<usize>, now: &Now) {
        let wide = to - from;
        if self.chart.as_ref().is_none_or(|(known, _)| *known != (wide, rows.len())) {
            self.chart = Some(((wide, rows.len()), Chart::new(&self.areas, wide, rows.len())));
        }
        let own = self.area();
        let Some((_, chart)) = &self.chart else { return };
        let room = rows.len();
        // The last row tells that there is more of it.
        let rows = rows.start..if chart.tall > room { rows.end - 1 } else { rows.end };
        let room = rows.len();
        self.down = self.down.min(chart.tall.saturating_sub(room));
        // A picture that fits stands a little below the edge.
        let top = rows.start + if chart.tall < room { ((room - chart.tall) / 2).min(2) } else { 0 };
        let row = |y: usize| (top + y).checked_sub(self.down).filter(|y| rows.contains(y));
        let focus = self.hover.or(if let Place::Area(at) = self.stop.place { Some(at) } else { None }).filter(|at| *at < self.areas.len());
        // The quiet lines first, those of the area you point at on top of them.
        let mut joints: HashMap<(usize, usize), u8> = HashMap::new();
        let mut draw = |lines: &mut dyn Iterator<Item = (&chart::Line, Color)>| {
            let mut ways: HashMap<(usize, usize), (u8, Color)> = HashMap::new();
            let mut ends = Vec::new();
            for (line, color) in lines {
                chart::walk(&line.way, |at, way| {
                    let cell = ways.entry(at).or_insert((0, color));
                    *cell = (cell.0 | way, color);
                });
                ends.extend(line.way.last().map(|end| (*end, color)));
            }
            for ((x, y), (way, color)) in ways {
                // Where it meets a line from before, both stay whole.
                let joint = joints.entry((x, y)).or_insert(0);
                *joint |= way;
                if let Some(y) = row(y) {
                    put(canvas, y, from + x, to, &[Cell::of(chart::sign(*joint)).fg(color)]);
                }
            }
            for ((x, y), color) in ends {
                if let Some(y) = row(y) {
                    put(canvas, y, from + x, to, &[Cell::of('▼').fg(color)]);
                }
            }
        };
        let faint = inks.edge.mix(inks.back, if focus.is_some() { 0.7 } else { 0.15 });
        draw(&mut chart.lines.iter().filter(|line| line.is_main).map(|line| (line, faint)));
        if let Some(at) = focus {
            draw(&mut chart.lines.iter().filter(|line| line.to == at).map(|line| (line, inks.used)));
            draw(&mut chart.lines.iter().filter(|line| line.from == at).map(|line| (line, inks.uses)));
        }
        if let Some(y) = chart.beside.and_then(row) {
            put(canvas, y, from, to, &pen.text("NEXT TO IT", inks.quiet));
        }
        let mut boxes = Vec::new();
        for (i, area) in self.areas.iter().enumerate() {
            let (x, y, wide, tall) = chart.boxes[i];
            let (files, added, removed) = self.sum(&area.files);
            let is_fresh = now.fresh.iter().any(|path| self.index.get(path).is_some_and(|file| area.files.contains(file)));
            let link = focus.and_then(|at| {
                let (uses, used) = (self.areas[at].uses.iter().any(|link| link.0 == i), self.areas[at].used_by.iter().any(|link| link.0 == i));
                if uses { Some(inks.uses) } else { used.then_some(inks.used) }
            });
            let is_focus = focus == Some(i);
            let is_dim = focus.is_some() && !is_focus && link.is_none();
            let shade = |cell: Cell| if is_dim { cell.fg(if cell.fg.is_none() { inks.front } else { cell.fg }.mix(inks.back, DIM)) } else { cell };
            let edge = match link {
                _ if is_focus || own == Some(i) => pen.theme().palette.menu,
                Some(color) => color,
                None => shade(Cell::default().fg(inks.edge)).fg,
            };
            let mut lines = vec![vec![Cell::of('─').fg(edge); wide]; tall];
            let inner = wide - 4;
            for line in &mut lines[1..tall - 1] {
                line[1..wide - 1].fill(Cell::default());
                (line[0], line[wide - 1]) = (Cell::of('│').fg(edge), Cell::of('│').fg(edge));
            }
            for (line, at, sign) in [(0, 0, '╭'), (0, wide - 1, '╮'), (tall - 1, 0, '╰'), (tall - 1, wide - 1, '╯')] {
                lines[line][at] = Cell::of(sign).fg(edge);
            }
            // Here a line leaves it.
            if chart.lines.iter().any(|line| line.from == i && (line.is_main || is_focus || focus == Some(line.to))) {
                lines[tall - 1][wide / 2] = Cell::of('┬').fg(edge);
            }
            let mut set = |line: usize, at: usize, cells: &[Cell]| {
                let cells = clip(cells, (wide - 1).saturating_sub(at));
                lines[line][at..at + cells.len()].copy_from_slice(&cells);
            };
            let mut title = pen.text(&area.title, shade(if is_focus { inks.title.fg(pen.theme().palette.menu) } else { inks.title }));
            title = cut(&title, inner - 2, inks.quiet);
            set(0, 1, &[&[Cell::of(' ')], &title[..], &[Cell::of(' ')]].concat());
            for (k, words) in wrap(&area.about, inner, tall - 3).into_iter().enumerate() {
                let words = pen.text(&words, shade(inks.quiet));
                set(1 + k, 2, &cut(&words, inner, inks.quiet));
            }
            let nodes = &self.atlas.nodes;
            let size = match () {
                _ if area.is_file => plural(nodes[area.files[0]].lines, "line"),
                _ if area.title == DATABASE => plural(area.files.len(), "table"),
                _ => plural(area.files.len(), "file"),
            };
            set(tall - 2, 2, &pen.text(&size, shade(inks.quiet)));
            if files > 0 {
                let mut changed = counts(pen, added, removed);
                if is_fresh {
                    changed.insert(0, Cell::of('●').fg(pen.theme().palette.menu));
                }
                set(tall - 2, (wide - 2).saturating_sub(changed.len()), &changed.into_iter().map(shade).collect::<Vec<_>>());
            }
            for (k, line) in lines.iter().enumerate() {
                if let Some(y) = row(y + k) {
                    put(canvas, y, from + x, to, line);
                    boxes.push(((from + x, y, wide, 1), i));
                }
            }
        }
        if chart.tall > room {
            let text = if self.down + room < chart.tall { "↓ the wheel shows the rest" } else { "↑ the wheel goes back up" };
            put(canvas, rows.end, from, to, &pen.text(text, inks.quiet));
        }
        self.boxes = boxes;
    }

    fn draw_page(&mut self, canvas: &mut Grid, pen: &mut Pen, inks: &Inks, (from, to): (usize, usize), rows: Range<usize>) {
        let wide = to - from;
        pen.wide = wide + 3;
        let (head, body) = if !self.words.is_empty() {
            (Vec::new(), self.found(pen, inks))
        } else {
            match self.stop.place.clone() {
                Place::Home => (Vec::new(), self.home(pen, inks, wide)),
                Place::Area(at) => (Vec::new(), self.about_area(pen, inks, wide, at)),
                Place::File(path) => {
                    let head = self.about_file(pen, inks, wide, &path);
                    return self.draw_file(canvas, pen, inks, (from, to), rows, head);
                }
            }
        };
        let y = self.draw_lines(canvas, inks, (from, to), rows.start + 1, &head, 0);
        self.room = rows.end.saturating_sub(y);
        self.stop.scroll = self.stop.scroll.min(body.len().saturating_sub(self.room));
        self.choices = body.iter().enumerate().filter_map(|(i, line)| Some((i, line.links.first()?.1.clone()))).collect();
        self.chosen = self.chosen.filter(|at| *at < self.choices.len());
        let end = (self.stop.scroll + self.room).min(body.len());
        self.draw_lines(canvas, inks, (from, to), y, &body[self.stop.scroll..end], self.stop.scroll);
        self.bar(canvas, inks, to + 1, y..rows.end, body.len());
    }

    /// Where you are in a long list.
    fn bar(&self, canvas: &mut Grid, inks: &Inks, x: usize, rows: Range<usize>, count: usize) {
        let room = rows.len();
        if count <= room || room < 4 {
            return;
        }
        let size = (room * room / count).max(2);
        let at = self.stop.scroll * (room - size) / (count - room).max(1);
        for y in at..at + size {
            put(canvas, rows.start + y, x, canvas.cols, &[Cell::of('▐').fg(inks.edge)]);
        }
    }

    /// Returns the row below them.
    fn draw_lines(&mut self, canvas: &mut Grid, inks: &Inks, (from, to): (usize, usize), top: usize, lines: &[Line], first: usize) -> usize {
        let chosen = self.chosen.and_then(|at| self.choices.get(at)).map(|choice| choice.0);
        for (i, line) in lines.iter().enumerate() {
            let y = top + i;
            let room = (to - from).saturating_sub(if line.end.is_empty() { 0 } else { line.end.len() + 2 });
            let mut cells = cut(&line.cells, room, inks.quiet);
            for (range, go) in &line.links {
                let range = range.start..range.end.min(cells.len());
                let size = if line.links.len() == 1 && line.links[0].0.start == 0 && !line.end.is_empty() { to - from } else { range.len() };
                let is_lit = self.spot(y, from + range.start, size, go.clone());
                if is_lit || chosen == Some(first + i) {
                    let marked = lit(cells[range.clone()].to_vec(), inks);
                    cells[range].copy_from_slice(&marked);
                }
            }
            if chosen == Some(first + i) {
                put(canvas, y, from - 2, to, &[inks.link.with('❯')]);
            }
            put(canvas, y, from, to, &cells);
            put(canvas, y, to - line.end.len().min(to - from), to, &line.end);
        }
        top + lines.len()
    }

    fn section(&self, pen: &mut Pen, inks: &Inks, wide: usize, name: &str) -> [Line; 2] {
        let mut cells = pen.text(&format!("{name} "), inks.quiet);
        cells.resize(wide.max(cells.len()), Cell::of('─').fg(inks.edge.mix(inks.back, 0.35)));
        [Line::default(), Line { cells, ..Line::default() }]
    }

    fn sentence(&self, pen: &mut Pen, style: Cell, wide: usize, text: &str, lines: &mut Vec<Line>) {
        if !text.is_empty() {
            lines.extend(wrap(text, wide, 3).into_iter().map(|words| Line { cells: pen.text(&words, style), ..Line::default() }));
        }
    }

    fn action(&self, pen: &mut Pen, inks: &Inks, text: &str, go: Go) -> Line {
        let cells = pen.text(text, inks.link);
        Line { links: vec![(0..cells.len(), go)], cells, end: Vec::new() }
    }

    /// `Button.tsx  Draws one button            +8 −3`
    fn file_line(&self, pen: &mut Pen, inks: &Inks, path: &str, folder: &str, view: View) -> Line {
        let short = if folder.is_empty() || !is_inside(path, folder) { path } else { &path[folder.len() + 1..] };
        let (around, name) = short.rsplit_once('/').map_or(("", short), |(around, name)| (&short[..around.len() + 1], name));
        let mut cells = [pen.text(around, inks.quiet), pen.text(name, inks.plain)].concat();
        let size = cells.len();
        let node = self.index.get(path).map(|&file| (&self.atlas.nodes[file], self.atlas.needed_by[file].len()));
        if let Some((node, _)) = node.filter(|(node, _)| node.is_told) {
            cells.extend(pen.text(&format!("  {}", node.about), Cell::default().fg(inks.quiet.fg.mix(inks.back, 0.25))));
        }
        let end = match self.change(path) {
            Some(change) => {
                let word = if change.is_new {
                    "new"
                } else if change.added + change.removed == 0 {
                    "changed"
                } else {
                    ""
                };
                [pen.text(word, Cell::default().fg(pen.theme().palette.plus)), counts(pen, change.added, change.removed)].concat()
            }
            None => node.filter(|(_, used)| *used > 0).map_or(Vec::new(), |(_, used)| pen.text(&format!("used by {used}"), inks.quiet)),
        };
        // Without a word at its end the row can still be clicked as far as it goes.
        let end = if end.is_empty() { vec![Cell::default()] } else { end };
        Line { cells, end, links: vec![(0..size, Go::File(path.into(), view))] }
    }

    fn changed_files(&self, pen: &mut Pen, inks: &Inks, wide: usize, folder: &str, only: Option<&[usize]>, lines: &mut Vec<Line>) {
        let Some(changes) = &self.changes else { return };
        let is_own = |change: &&Change| match only {
            Some(files) => self.index.get(&change.path).is_some_and(|file| files.contains(file)),
            None => is_inside(&change.path, folder),
        };
        let own: Vec<&Change> = changes.iter().filter(is_own).collect();
        if own.is_empty() {
            return;
        }
        lines.extend(self.section(pen, inks, wide, "CHANGED SINCE THE LAST COMMIT"));
        lines.extend(own.iter().map(|change| self.file_line(pen, inks, &change.path, folder, View::Changes)));
    }

    fn home(&self, pen: &mut Pen, inks: &Inks, wide: usize) -> Vec<Line> {
        let inside = &self.stop.inside;
        let files: Vec<usize> = (0..self.atlas.nodes.len()).filter(|&i| !self.atlas.nodes[i].is_table && is_inside(&self.atlas.nodes[i].name, inside)).collect();
        let mut lines = vec![Line { cells: pen.text(if inside.is_empty() { &self.atlas.name } else { name_of(inside) }, inks.title), ..Line::default() }];
        let about = self.atlas.told.get(inside).cloned().or_else(|| crate::about::folder(inside).map(String::from)).unwrap_or_default();
        self.sentence(pen, inks.plain, wide, &about, &mut lines);
        let count: usize = files.iter().map(|&file| self.atlas.nodes[file].lines).sum();
        let mut facts = vec![format!("{} files", number(files.len())), format!("{} lines", number(count))];
        if inside.is_empty() {
            let share = |count: usize| count * 100 / self.atlas.lines.max(1);
            facts.extend(self.atlas.languages.iter().take(3).filter(|(_, count)| share(*count) > 0).map(|(name, count)| format!("{name} {}%", share(*count))));
        }
        self.sentence(pen, inks.quiet, wide, &facts.join(" · "), &mut lines);
        lines.push(Line::default());
        let what = if inside.is_empty() { "Let Codex explain this project" } else { "Let Codex explain this folder" };
        lines.push(self.action(pen, inks, what, Go::Ask));
        self.changed_files(pen, inks, wide, inside, None, &mut lines);
        // What so many files lean on is worth knowing first.
        let mut most: Vec<usize> = files.iter().copied().filter(|&file| self.atlas.needed_by[file].len() > 1).collect();
        most.sort_by_key(|&file| (std::cmp::Reverse(self.atlas.needed_by[file].len()), file));
        if !most.is_empty() {
            lines.extend(self.section(pen, inks, wide, "WHAT MOST FILES BUILD ON"));
            lines.extend(most.iter().take(10).map(|&file| self.file_line(pen, inks, &self.atlas.nodes[file].name, inside, View::Code)));
        }
        let is_start = |file: usize| {
            let name = atlas::stem(name_of(&self.atlas.nodes[file].name)).to_lowercase();
            self.atlas.needed_by[file].is_empty() && (name.starts_with("entry") || STARTS.contains(&name.as_str()))
        };
        let mut starts: Vec<usize> = files.iter().copied().filter(|&file| is_start(file) && !crate::about::is_beside(&self.atlas.nodes[file].name)).collect();
        starts.sort_by_key(|&file| (std::cmp::Reverse(self.atlas.needs[file].len()), file));
        if !starts.is_empty() {
            lines.extend(self.section(pen, inks, wide, "WHERE IT STARTS"));
            lines.extend(starts.iter().take(6).map(|&file| self.file_line(pen, inks, &self.atlas.nodes[file].name, inside, View::Code)));
        }
        lines
    }

    fn links(&self, pen: &mut Pen, inks: &Inks, wide: usize, name: &str, links: &[(usize, u32)], lines: &mut Vec<Line>) {
        if links.is_empty() {
            return;
        }
        lines.extend(self.section(pen, inks, wide, name));
        for &(other, count) in links {
            let area = &self.areas[other];
            let mut cells = pen.text(&area.title, inks.plain);
            let size = cells.len();
            if !area.about.is_empty() {
                cells.extend(pen.text(&format!("  {}", area.about), Cell::default().fg(inks.quiet.fg.mix(inks.back, 0.25))));
            }
            lines.push(Line { cells, end: pen.text(&format!("in {}", plural(count as usize, "place")), inks.quiet), links: vec![(0..size, Go::Area(other))] });
        }
    }

    fn about_area(&self, pen: &mut Pen, inks: &Inks, wide: usize, at: usize) -> Vec<Line> {
        let area = &self.areas[at];
        let mut cells = pen.text(&area.title, inks.title);
        if area.path != area.title && !area.path.is_empty() {
            cells.extend(pen.text(&format!("  {}", area.path), inks.quiet));
        }
        let mut lines = vec![Line { cells, ..Line::default() }];
        self.sentence(pen, inks.plain, wide, &area.about, &mut lines);
        let nodes = &self.atlas.nodes;
        if area.title == DATABASE {
            lines.extend(self.section(pen, inks, wide, "TABLES"));
            for &table in &area.files {
                let own = self.atlas.needed_by[table].iter().find(|&&file| !nodes[file].is_table);
                let cells = pen.text(&nodes[table].name, inks.plain);
                let end = own.map_or(Vec::new(), |&file| pen.text(&nodes[file].name, inks.quiet));
                let links = own.map(|&file| (0..cells.len(), Go::File(nodes[file].name.clone(), View::Code)));
                lines.push(Line { cells, end, links: links.into_iter().collect() });
            }
            return lines;
        }
        let count: usize = area.files.iter().map(|&file| nodes[file].lines).sum();
        self.sentence(pen, inks.quiet, wide, &format!("{} · {} lines", plural(area.files.len(), "file"), number(count)), &mut lines);
        lines.push(Line::default());
        if area.is_folder && area.files.len() > 1 {
            lines.push(self.action(pen, inks, "Look inside: the same picture for this folder", Go::Inside(area.path.clone())));
        }
        lines.push(self.action(pen, inks, "Let Codex explain it", Go::Ask));
        self.changed_files(pen, inks, wide, &area.path, Some(&area.files), &mut lines);
        self.links(pen, inks, wide, "USES", &area.uses, &mut lines);
        self.links(pen, inks, wide, "IS USED BY", &area.used_by, &mut lines);
        lines.extend(self.section(pen, inks, wide, "FILES"));
        lines.extend(area.files.iter().take(MOST_FILES).map(|&file| self.file_line(pen, inks, &nodes[file].name, &area.path, View::Code)));
        if area.files.len() > MOST_FILES {
            lines.push(Line { cells: pen.text(&format!("and {} more, type to find them", number(area.files.len() - MOST_FILES)), inks.quiet), ..Line::default() });
        }
        lines
    }

    /// Names one after the other, as many as fit into two rows.
    fn names(&self, pen: &mut Pen, inks: &Inks, wide: usize, start: &str, files: &[usize], lines: &mut Vec<Line>) {
        if files.is_empty() {
            return;
        }
        let mut line = Line { cells: pen.text(start, inks.quiet), ..Line::default() };
        let mut count = 0;
        for (i, &file) in files.iter().enumerate() {
            let path = &self.atlas.nodes[file].name;
            let name = pen.text(name_of(path), inks.link);
            if line.cells.len() + name.len() + 14 > wide {
                if count == 1 {
                    line.cells.extend(pen.text(&format!("and {} more", files.len() - i), inks.quiet));
                    break;
                }
                count += 1;
                lines.push(std::mem::take(&mut line));
                line.cells = pen.text(&" ".repeat(start.chars().count()), inks.quiet);
            }
            let from = line.cells.len();
            line.cells.extend(name);
            if !self.atlas.nodes[file].is_table {
                line.links.push((from..line.cells.len(), Go::File(path.clone(), View::Code)));
            }
            line.cells.extend(pen.text("  ", inks.quiet));
        }
        lines.push(line);
    }

    fn about_file(&self, pen: &mut Pen, inks: &Inks, wide: usize, path: &str) -> Vec<Line> {
        let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
        let mut lines = vec![Line { cells: [pen.text(name, inks.title), pen.text(&format!("  {folder}"), inks.quiet)].concat(), ..Line::default() }];
        if let Some(&file) = self.index.get(path) {
            let node = &self.atlas.nodes[file];
            let about = if node.is_told || node.about.is_empty() { node.about.clone() } else { format!("Has {} inside", node.about) };
            lines.extend(wrap(&about, wide, 2).into_iter().filter(|words| !words.is_empty()).map(|words| Line { cells: pen.text(&words, inks.plain), ..Line::default() }));
            self.names(pen, inks, wide, "used by  ", &self.atlas.needed_by[file], &mut lines);
            self.names(pen, inks, wide, "uses     ", &self.atlas.needs[file], &mut lines);
        }
        lines.push(Line::default());
        let mut tabs = Line::default();
        let tab = |pen: &mut Pen, view: View, name: &str| pen.text(name, if self.stop.view == view { inks.title.at(BOLD | UNDERLINE) } else { inks.link });
        let code = tab(pen, View::Code, "Code");
        tabs.links.push((0..code.len(), Go::View(View::Code)));
        tabs.cells.extend(code);
        tabs.cells.extend(pen.text("   ", inks.quiet));
        let changes = tab(pen, View::Changes, "Changes");
        tabs.links.push((tabs.cells.len()..tabs.cells.len() + changes.len(), Go::View(View::Changes)));
        tabs.cells.extend(changes);
        if let Some(change) = self.change(path) {
            tabs.cells.extend(counts(pen, change.added, change.removed));
        }
        for (name, go) in [("Let Codex explain it", Go::Ask), (if self.is_wide { "with the picture" } else { "full width" }, Go::Wide)] {
            tabs.cells.extend(pen.text("   ", inks.quiet));
            let words = pen.text(name, inks.link);
            tabs.links.push((tabs.cells.len()..tabs.cells.len() + words.len(), go));
            tabs.cells.extend(words);
        }
        lines.push(tabs);
        lines.push(Line { cells: vec![Cell::of('─').fg(inks.edge.mix(inks.back, 0.35)); wide], ..Line::default() });
        lines
    }

    fn draw_file(&mut self, canvas: &mut Grid, pen: &mut Pen, inks: &Inks, (from, to): (usize, usize), rows: Range<usize>, head: Vec<Line>) {
        self.choices.clear();
        self.chosen = None;
        let y = self.draw_lines(canvas, inks, (from, to), rows.start + 1, &head, 0);
        self.room = rows.end.saturating_sub(y);
        let Some(mut reader) = self.reader.take() else { return };
        let wide = to - from;
        let is_code = self.stop.view == View::Code;
        if !is_code
            && reader.drawn.as_ref().is_none_or(|drawn| drawn.0 != wide)
            && let Some(changed) = &reader.changed
        {
            let mut drawn = Vec::new();
            pen.change(&reader.path, changed, usize::MAX - 1, false, &mut drawn);
            // The steps in the chat leave room for a mark in front of them.
            reader.drawn = Some((wide, drawn.into_iter().map(|(row, _)| row.get(3..).map_or(Vec::new(), <[Cell]>::to_vec)).collect()));
        }
        let count = if is_code { reader.code.len() } else { reader.drawn.as_ref().map_or(0, |drawn| drawn.1.len()) };
        self.stop.scroll = self.stop.scroll.min(count.saturating_sub(self.room));
        let note = match () {
            _ if is_code => reader.trouble.or((count == 0).then_some("This file is empty")),
            _ if reader.changed.is_none() => Some(""),
            _ if count > 0 => None,
            _ if self.change(&reader.path).is_some() => Some("This file has no lines to compare"),
            _ => Some("Nothing has changed in this file since the last commit"),
        };
        if let Some(note) = note {
            put(canvas, y + 1, from, to, &pen.text(note, inks.quiet));
        }
        let digits = count.to_string().len();
        for i in self.stop.scroll..count.min(self.stop.scroll + self.room) {
            let line = if is_code {
                let mut cells = pen.text(&format!("{:>digits$}  ", i + 1), Cell::default().fg(inks.edge));
                cells.extend(pen.parts(ink::code(&reader.code[i], &reader.path, pen.theme())));
                cut(&cells, wide, inks.quiet)
            } else {
                reader.drawn.as_ref().map_or(Vec::new(), |drawn| drawn.1[i].clone())
            };
            put(canvas, y + i - self.stop.scroll, from, to, &line);
        }
        self.bar(canvas, inks, to + 1, y..rows.end, count);
        self.reader = Some(reader);
    }

    /// Areas and files with these words, the best ones first.
    fn matches(&self) -> Vec<Go> {
        let words = self.words.to_lowercase();
        let areas = self.areas.iter().enumerate().filter(|(_, area)| !area.is_file && area.title.to_lowercase().contains(&words)).map(|(i, _)| Go::Area(i));
        let others = self.changes.iter().flatten().map(|change| change.path.as_str()).filter(|path| !self.index.contains_key(*path));
        let mut files: Vec<(usize, usize, &str)> = (self.atlas.nodes.iter().filter(|node| !node.is_table).map(|node| node.name.as_str()).chain(others))
            .filter_map(|path| {
                let (whole, name) = (path.to_lowercase(), name_of(path).to_lowercase());
                let rank = [name.starts_with(&words), name.contains(&words), whole.contains(&words)].iter().position(|fits| *fits)?;
                Some((rank, path.len(), path))
            })
            .collect();
        files.sort_unstable();
        areas.chain(files.iter().take(MOST_FOUND).map(|file| Go::File(file.2.into(), View::Code))).collect()
    }

    fn found(&self, pen: &mut Pen, inks: &Inks) -> Vec<Line> {
        let mut lines = Vec::new();
        for go in self.matches() {
            match go {
                Go::Area(at) => {
                    let area = &self.areas[at];
                    let mut cells = pen.text(&area.title, inks.title);
                    let size = cells.len();
                    cells.extend(pen.text(&format!("  {}", area.about), inks.quiet));
                    lines.push(Line { cells, end: pen.text(&plural(area.files.len(), "file"), inks.quiet), links: vec![(0..size, go)] });
                }
                Go::File(path, view) => lines.push(self.file_line(pen, inks, &path, "", view)),
                _ => {}
            }
        }
        if lines.is_empty() {
            lines.push(Line { cells: pen.text("Nothing has these words in its name", inks.quiet), ..Line::default() });
        }
        lines
    }
}

#[cfg(test)]
impl Map {
    /// A map of a project that exists nowhere, for tests.
    pub fn example(count: usize) -> Map {
        let mut atlas = Atlas { name: "नमस्ते 你好".into(), top: "/nowhere".into(), ..Atlas::default() };
        for i in 0..count {
            let name = format!("{}/{}file {i}.ts", ["src/ui", "src/api", "tests", "数据", "a/very/deep/folder"][i % 5], ["", "नया ", "👩\u{200d}💻"][i % 3]);
            atlas.nodes.push(atlas::Node {
                name,
                lines: i * 7,
                about: ["", "Draws हिन्दी words and more of them", "a"][i % 3].into(),
                is_told: i % 3 == 1,
                ..atlas::Node::default()
            });
        }
        atlas.links = (0..count).flat_map(|i| [(i, i * 3 % count), (i, i * 7 % count)]).filter(|(a, b)| a != b).collect();
        (atlas.needs, atlas.needed_by) = (vec![Vec::new(); count], vec![Vec::new(); count]);
        for &(from, to) in &atlas.links {
            atlas.needs[from].push(to);
            atlas.needed_by[to].push(from);
        }
        let (send, coming) = channel();
        send.send(Ok(atlas)).unwrap();
        let mut map = Map::default();
        map.show("/".into(), 0);
        let open = map.open.as_mut().unwrap();
        open.coming = Some(coming);
        open.asked_at = i64::MAX / 2;
        open.changes =
            Some(vec![Change { path: "src/ui/file 0.ts".into(), added: 3, removed: 1, is_new: false }, Change { path: "new 你好.md".into(), added: 0, removed: 0, is_new: true }]);
        map
    }
}

/// ` +8 −3`
fn counts(pen: &mut Pen, added: usize, removed: usize) -> Vec<Cell> {
    let palette = pen.theme().palette;
    let mut cells = Vec::new();
    if added > 0 {
        cells.extend(pen.text(&format!(" +{added}"), Cell::default().fg(palette.plus)));
    }
    if removed > 0 {
        cells.extend(pen.text(&format!(" −{removed}"), Cell::default().fg(palette.minus)));
    }
    cells
}

/// Words under the mouse.
fn lit(cells: Vec<Cell>, inks: &Inks) -> Vec<Cell> {
    cells.into_iter().map(|cell| cell.fg(inks.link.fg).at(cell.at | UNDERLINE)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Desk {
        map: Map,
        canvas: Grid,
        screen: Screen,
        now: i64,
    }

    impl Desk {
        fn new(map: Map, cols: usize, rows: usize) -> Desk {
            Desk { map, canvas: Grid::new(cols, rows), screen: Screen::new(cols, rows), now: 0 }
        }

        fn see(&mut self) -> String {
            self.map.paint(&mut self.canvas, &mut self.screen, &Theme::named(""), &Now { doing: Some("npm test\u{202e}"), is_busy: true, fresh: &[] });
            (0..self.canvas.rows).map(|y| self.screen.text(self.canvas.row(y)) + "\n").collect()
        }

        /// Waits until these words are there.
        fn wait(&mut self, words: &str) -> String {
            for _ in 0..1500 {
                self.now += EVERY_MS;
                self.map.tick(self.now);
                let text = self.see();
                if text.contains(words) {
                    return text;
                }
                std::thread::sleep(std::time::Duration::from_millis(4));
            }
            panic!("never came: {words}\n{}", self.see());
        }

        fn click(&mut self, words: &str) -> Option<Wish> {
            let text = self.see();
            let y = text.lines().position(|line| line.contains(words)).unwrap_or_else(|| panic!("no {words} in\n{text}"));
            let line = text.lines().nth(y).unwrap();
            let x = line[..line.rfind(words).unwrap()].chars().count();
            self.map.handle(format!("\x1b[<0;{};{}M", x + 2, y + 1).as_bytes(), 0)
        }
    }

    #[test]
    fn leads_from_the_project_to_a_changed_line() {
        let folder = std::env::temp_dir().join(format!("moonstone-map-{}", std::process::id()));
        let write = |path: &str, text: &str| {
            fs::create_dir_all(folder.join(path).parent().unwrap()).unwrap();
            fs::write(folder.join(path), text).unwrap();
        };
        let git = |args: &[&str]| {
            assert!(
                std::process::Command::new("git")
                    .arg("-C")
                    .arg(&folder)
                    .args(["-c", "user.name=x", "-c", "user.email=x@x", "-c", "commit.gpgsign=false"])
                    .args(args)
                    .output()
                    .unwrap()
                    .status
                    .success()
            )
        };
        write("README.md", "# Shop\n\nSells plants to everybody.\n");
        write("src/app.ts", "// Starts the shop\nimport { cart } from './cart'\nimport { price } from './price'\n");
        write("src/cart.ts", "import { price } from './price'\nexport const cart = 1\n");
        write("src/price.ts", "export const price = 1\nexport const old = 2\n");
        write("src/gone.ts", "export const gone = 1\n");
        git(&["init", "-q"]);
        git(&["add", "-A"]);
        git(&["commit", "-qm", "x"]);
        write("src/price.ts", "export const price = 20\nexport const old = 2\n");
        write("notes.md", "one\ntwo\n");
        fs::remove_file(folder.join("src/gone.ts")).unwrap();
        let mut map = Map::default();
        map.show(folder.clone(), 0);
        let mut desk = Desk::new(map, 170, 50);
        let text = desk.wait("notes.md");
        for words in ["Sells plants to everybody", "Starts the shop", "CHANGED SINCE THE LAST COMMIT", "new +2", "+1 −1", "3 files", "● Codex: npm test"] {
            assert!(text.contains(words), "{words}\n{text}");
        }
        assert!(!text.contains('\u{202e}'));
        // The box, its code, and what has changed in it.
        assert_eq!(desk.click("╭ price.ts"), None);
        assert!(desk.see().contains("1  export const price = 20"));
        desk.click("Changes");
        let text = desk.wait("1 − export const price = 1");
        assert!(text.contains("1 + export const price = 20") && text.contains("used by  app.ts  cart.ts"), "{text}");
        // Codex goes on while you look at it.
        write("src/price.ts", "export const price = 300\nexport const old = 2\n");
        desk.wait("1 + export const price = 300");
        // Back, then a file that nobody knows yet, and one that is gone.
        desk.map.handle(b"\x1b", 0);
        desk.click("notes.md");
        desk.wait("2 + two");
        desk.map.handle(b"\x1b", 0);
        // A deleted file is only in the list of changes.
        desk.map.handle(b"gone", 0);
        desk.map.handle(b"\r", 0);
        desk.wait("This file is gone");
        desk.map.handle(b"\t", 0);
        desk.wait("1 − export const gone = 1");
        let Some(Wish::Ask(question)) = desk.click("Let Codex explain it") else { panic!("no question") };
        assert!(question.contains("src/gone.ts") && question.contains("changed") && !desk.map.is_open());
        // Nothing was written into the project, no lock and no index.
        assert!(!folder.join(".git/index.lock").exists());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn takes_every_key_and_click() {
        for seed in 0..60usize {
            let (cols, rows) = ([60, 90, 111, 112, 150, 240][seed % 6], [18, 24, 40, 70][seed % 4]);
            let mut desk = Desk::new(Map::example([1, 2, 5, 14, 15, 80, 400][seed % 7]), cols, rows);
            desk.see();
            let mut dice = seed * 7919 + 1;
            for _ in 0..120 {
                dice = dice * 1_103_515_245 % 2_147_483_647 + 12345;
                let key: String = match dice % 12 {
                    0 => "\t".into(),
                    1 => "\r".into(),
                    2 => "\x1b[B".into(),
                    3 => "\x1b[A".into(),
                    4 => "\x1b[6~".into(),
                    5 => "f".into(),
                    6 => "\x7f".into(),
                    7 if desk.map.open.as_ref().is_some_and(|open| !open.trail.is_empty()) => "\x1b".into(),
                    button => format!("\x1b[<{};{};{}M", [0, 35, 64, 65][button % 4], 1 + dice / 13 % cols, 1 + dice / 17 % rows),
                };
                desk.map.handle(key.as_bytes(), 0);
                if !desk.map.is_open() {
                    desk.map = Map::example(30);
                }
                desk.see();
            }
        }
        // Too small, and a folder that is no project.
        let mut desk = Desk::new(Map::example(3), 40, 10);
        desk.see();
        assert!(!desk.map.is_open());
        let mut map = Map::default();
        map.show("/".into(), 0);
        Desk::new(map, 100, 30).wait("Open Codex in the folder of a project");
    }

    #[test]
    fn numbers_and_long_words() {
        assert_eq!(["1", "999", "1,000", "1,234,567"], [1, 999, 1000, 1_234_567].map(number).each_ref().map(String::as_str));
        assert_eq!(wrap("a bb ccc dddd", 5, 2), ["a bb", "ccc…"]);
        assert_eq!(wrap("", 5, 2), [""]);
    }
}
