//! The right side. In a wide window Codex gets a comfortable width, and the right side belongs to your assistant: the reactor, what it does,
//! the gauges, every step and the files that changed. Everything in it is read from the screen, nothing is guessed.

use crate::avatar::Avatar;
use crate::color::{Color, Theme};
use crate::grid::*;
use crate::motion::Motion;
use crate::screen::Screen;

type Area = (usize, usize, usize, usize);

/// From this size on there is room for it.
const FROM: (usize, usize) = (150, 28);
const WIDTH: usize = 40;
/// It builds up from top to bottom behind a line of light.
const OPENS_MS: f64 = 420.0;
/// Rows that the words need. What is left is for the reactor.
const WORDS: usize = 30;
const REACTOR: std::ops::RangeInclusive<usize> = 10..=16;
const NAME: usize = 11;
/// Columns left and right of the words.
const EDGES: usize = 5;
const MOST_CHANGES: usize = 6;
const LATE_MS: i64 = 1000;
const KEYS: [(&str, &str); 12] = [
    ("Ctrl+K", "a menu with everything"),
    ("/steps", "every step in full"),
    ("/chess", "play while Codex works"),
    ("/map", "your project at a glance"),
    ("/notes", "write and draw"),
    ("/chats", "your earlier chats"),
    ("/panel", "hide or show this side"),
    ("/talk", "speak with me out loud"),
    ("/side", "a second chat beside it"),
    ("paste", "a picture or a video"),
    ("Esc Esc", "clear the box or go back"),
    ("Space", "hold it to dictate"),
];

/// Columns for the right side in a window of this size.
pub fn width(cols: usize, rows: usize) -> usize {
    if cols >= FROM.0 && rows >= FROM.1 { WIDTH } else { 0 }
}

/// The cross in its corner, with some room around it.
pub fn is_cross(cols: usize, x: usize, y: usize) -> bool {
    y <= 2 && (cols.saturating_sub(EDGES)..cols).contains(&x)
}

/// Columns and rows of the reactor in it, in cells of this shape.
pub fn reactor(width: usize, rows: usize, shape: f64) -> Option<(usize, usize)> {
    let tall = rows.saturating_sub(WORDS).min(*REACTOR.end()).min(((width - 6) as f64 / shape) as usize) & !1;
    (tall >= *REACTOR.start()).then(|| ((tall as f64 * shape).round() as usize & !1, tall))
}

/// A number of the status bar.
#[derive(Clone, Debug)]
pub struct Gauge {
    pub name: String,
    pub percent: u8,
    /// It tells what is left, not what is used.
    pub is_free: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum How {
    Good,
    Bad,
    /// It runs right now.
    Going,
}

/// One tool Codex has used, as its line in the chat says it.
#[derive(Clone, Debug)]
pub struct Step {
    pub how: How,
    pub words: Vec<Cell>,
    /// The file it has changed.
    pub change: Option<String>,
}

impl Step {
    /// Codex looks around. Its row changes from `Listed files` to `Read a.rs` to `Explored files`.
    fn is_look(&self) -> bool {
        let verb: String = self.words.iter().map(Cell::column).take_while(|ch| *ch != ' ').collect();
        ["Listed", "Read", "Searched", "Explored"].contains(&verb.as_str())
    }

    fn is_same(&self, other: &Step) -> bool {
        // With its details open, Codex says more about the same step.
        self.how == other.how && self.words.iter().zip(&other.words).all(|(a, b)| a.glyph == b.glyph)
    }
}

/// How many of the steps on the screen are already known. The first ones may have left it, and an open view leaves some out.
fn known(steps: &[Step], seen: &[Step], sure: bool) -> usize {
    let fits = |count: usize| {
        let mut rest = steps.iter().rev();
        seen[..count].iter().rev().all(|step| rest.any(|known| known.is_same(step)))
    };
    let unknown = if sure { 0 } else { seen.len() };
    let Some(last) = steps.last() else { return unknown };
    let counts = || (1..=seen.len()).rev().filter(|&count| fits(count));
    counts().find(|&count| seen[count - 1].is_same(last)).or_else(|| counts().next().filter(|_| sure)).unwrap_or(unknown)
}

/// What it says at the top.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum State {
    Ready,
    Work,
    Asks,
    Hears,
    Speaks,
}

#[derive(Default)]
pub struct Sidebar {
    /// The steps of this turn, also those that are above the screen by now.
    steps: Vec<Step>,
    going: Option<Step>,
    turn: Option<i64>,
    /// When it was opened.
    pub since: Option<i64>,
    /// How long the last turn took, and when it ended.
    took: Option<i64>,
    ended: i64,
    /// The numbers of the status bar, also while a question covers it.
    pub gauges: Vec<Gauge>,
    /// The last line of the message that began it.
    pub message: Option<String>,
}

impl Sidebar {
    /// Takes in the steps that are on the screen. `turn` is when Codex began to work, or nothing when it rests.
    /// When it is not `sure` that they belong to it, only what follows the newest known step is new.
    pub fn follow(&mut self, seen: Vec<Step>, sure: bool, turn: Option<i64>, now: i64) {
        if turn.is_some() && turn != self.turn {
            (self.steps, self.took) = (Vec::new(), None);
        }
        if let (Some(since), None) = (self.turn, turn) {
            (self.took, self.ended) = (Some(now - since), now);
        }
        self.turn = turn;
        let (going, done): (Vec<Step>, Vec<Step>) = seen.into_iter().partition(|step| step.how == How::Going);
        self.going = going.into_iter().next_back().filter(|_| turn.is_some());
        // Its last step may come together with the end, but no later.
        if turn.is_none() && (self.took.is_none() || now - self.ended > LATE_MS) {
            return;
        }
        let known = known(&self.steps, &done, sure);
        for step in done.into_iter().skip(known) {
            match self.steps.last_mut() {
                Some(last) if last.is_look() && step.is_look() => *last = step,
                _ => self.steps.push(step),
            }
        }
    }

    /// The files that changed in this turn, the last one first.
    pub fn changes(&self) -> Vec<&str> {
        let mut files: Vec<&str> = Vec::new();
        for name in self.steps.iter().rev().filter_map(|step| step.change.as_deref()) {
            if !files.contains(&name) {
                files.push(name);
            }
        }
        files
    }

    /// Another chat is on the screen.
    pub fn forget(&mut self) {
        *self = Self { turn: self.turn, since: self.since, gauges: std::mem::take(&mut self.gauges), ..Self::default() };
    }

    /// Notices a chat that begins with another message than the one these steps belong to.
    pub fn belongs(&mut self, message: Option<String>, is_scrolled: bool) {
        if message.is_none() || is_scrolled || self.message == message {
            return;
        }
        if self.turn.is_none() && self.message.is_some() {
            self.forget();
        }
        self.message = message;
    }

    /// Draws it from this column on. Returns the place of the reactor, when a chat goes on and there is room.
    pub fn paint(&mut self, canvas: &mut Grid, screen: &mut Screen, motion: &Motion, scene: &Scene) -> Option<Area> {
        let Scene { theme, left, name, state, is_new, reactor, .. } = *scene;
        let Grid { cols, rows, .. } = *canvas;
        let palette = &theme.palette;
        let (from, to) = (left + 3, cols + 3 - EDGES);
        let wide = to - from;
        let edge = theme.background.map_or(palette.rule, |back| back.mix(palette.rule, 0.6));
        for y in 0..rows {
            // Its edge is made of light that fades to both ends.
            let middle = 1.0 - (y as f64 / rows as f64 - 0.35).abs() * 1.5;
            canvas.cells[y * cols + left..(y + 1) * cols].fill(Cell::default());
            canvas.cells[y * cols + left] = Cell::of('│').fg(theme.background.map_or(edge, |back| back.mix(edge, middle.clamp(0.0, 1.0))));
        }
        let mut put = |x: usize, y: usize, cells: &[Cell]| {
            if y < rows && x < to {
                let count = cells.len().min(to - x);
                canvas.cells[y * cols + x..y * cols + x + count].copy_from_slice(&cells[..count]);
            }
        };
        let mut words = |text: &str, style: Cell| -> Vec<Cell> { screen.cells(text).into_iter().map(|cell| Cell { fg: style.fg, at: style.at, ..cell }).collect() };
        let (quiet, plain) = (Cell::default().fg(palette.soft), Cell::default());
        let clock = |ms: i64| format!("{}:{:02}", ms / 60_000, ms / 1000 % 60);
        let (label, color) = match state {
            State::Ready => (self.took.map_or("READY".into(), |took| if took < 1000 { "DONE".into() } else { format!("DONE IN {}", clock(took)) }), palette.good),
            State::Work => (format!("AT WORK {}", clock(self.turn.map_or(0, |since| motion.now - since))), palette.menu),
            State::Asks => ("NEEDS YOU".into(), palette.bad),
            State::Hears => ("LISTENING".into(), palette.bad),
            State::Speaks => ("SPEAKING".into(), palette.menu),
        };
        // `ROCK ─────── AT WORK 0:42`
        let title = words(&name.to_uppercase(), plain.at(BOLD));
        let label = words(&label, Cell::default().fg(color).at(BOLD));
        let (start, end) = (from + title.len() + 1, to.saturating_sub(label.len() + 3));
        put(from, 1, &title);
        for x in start..end {
            let near = if matches!(state, State::Ready) { 0.0 } else { motion.sweep((x - start) as f64 / (end - start).max(1) as f64) };
            put(x, 1, &[Cell::of('─').fg(palette.rule.mix(theme.glow(x as f64 / 50.0), near))]);
        }
        put(end + 1, 1, &label);
        put(to - 1, 1, &[quiet.with('×')]);

        let mut y = 3;
        let mut place = None;
        if !is_new && let Some((across, tall)) = reactor {
            place = Some((from + (wide.saturating_sub(across)) / 2, y, across, tall));
            y += tall + 1;
        } else if !is_new && let Some(avatar) = scene.blocks {
            for art in avatar.draw(theme, motion, 1.0) {
                put(from + wide.saturating_sub(art.len()) / 2, y, &art);
                y += 1;
            }
            y += 1;
        }
        let mut section = |y: usize, name: &str| {
            put(from, y, &words(name, quiet));
            let start = from + name.chars().count() + 1;
            put(start, y, &vec![Cell::of('─').fg(edge); to.saturating_sub(start)]);
        };
        // What the machine and the chat have left stands at the bottom, and the changed files above it. The steps grow towards them, so
        // nothing in here ever moves because something else has grown.
        let last = rows - 1;
        let lines = scene.gauges.len() + scene.facts.len();
        let systems = last - if lines > 0 { lines + 1 } else { 0 };
        let first = systems + 1;
        if lines > 0 {
            section(systems, "SYSTEMS");
        }
        let changes: Vec<&str> = scene.changes.map_or_else(|| self.changes(), |files| files.iter().map(String::as_str).collect());
        let shown_changes = changes.len().min(MOST_CHANGES).min(rows / 6);
        let changed = systems - if shown_changes > 0 && !is_new { shown_changes + 2 } else { 0 };
        let (mut steps_at, mut keys_at, mut changes_at) = (None, None, None);
        if changed < systems {
            section(changed, &if changes.len() == 1 { "1 FILE CHANGED".into() } else { format!("{} FILES CHANGED", changes.len()) });
            changes_at = Some(changed + 1);
        }
        let room = changed.saturating_sub(y + 2);
        if is_new && room > 0 {
            section(y, "SHORTCUTS");
            keys_at = Some((y + 1, room));
        } else if room > 0 && !scene.has_steps && (!self.steps.is_empty() || self.going.is_some()) {
            section(y, "STEPS");
            steps_at = Some((y + 1, room.min(self.steps.len() + usize::from(self.going.is_some()))));
        }
        for (i, (name, value)) in scene.facts.iter().enumerate() {
            let y = first + scene.gauges.len() + i;
            put(from, y, &words(name, quiet));
            put(from + NAME, y, &value[..value.len().min(wide - NAME)]);
        }
        for (i, Gauge { name, percent, is_free }) in scene.gauges.iter().enumerate() {
            let y = first + i;
            let long = wide.saturating_sub(NAME + 10);
            let full = (*percent as usize * long).div_ceil(100);
            // It warns when little is left.
            let left = if *is_free { *percent } else { 100 - percent };
            let color = |x: usize| match left {
                0..=12 => palette.bad,
                13..=30 if !palette.amber.is_none() => palette.amber,
                _ => theme.glow(x as f64 / long as f64 * 0.5),
            };
            let bar: Vec<Cell> = (0..long).map(|x| if x < full { Cell::of('━').fg(color(x)) } else { Cell::of('─').fg(edge) }).collect();
            put(from, y, &words(&name.to_uppercase(), quiet));
            put(from + NAME, y, &bar);
            put(to - 9, y, &words(&format!("{percent:>3}% {}", if *is_free { "free" } else { "used" }), quiet));
        }
        if let Some((at, room)) = keys_at {
            for (i, (key, about)) in KEYS.iter().enumerate().take(room) {
                put(from, at + i, &words(key, Cell::default().fg(palette.menu)));
                put(from + NAME, at + i, &cut(&words(about, quiet), wide - NAME, quiet));
            }
        }
        if let Some((at, count)) = steps_at {
            let all: Vec<&Step> = self.steps.iter().chain(&self.going).collect();
            for (i, step) in all[all.len() - count..].iter().enumerate() {
                let mark = match step.how {
                    How::Good => Cell::of('✓').fg(palette.good),
                    How::Bad => Cell::of('✗').fg(palette.bad),
                    How::Going => Cell::of('●').fg(motion.shimmer(theme, i)),
                };
                // The older a step, the fainter it is.
                let age = (count - 1 - i) as f64 / count as f64 * 0.55;
                // A step can be older than the theme.
                let ink = |cell: &Cell| {
                    if cell.fg.is_rgb() { cell.fg.readable(theme.light) } else { theme.foreground.unwrap_or(Color::rgb(if theme.light { 0x1f2328 } else { 0xffffff })) }
                };
                let fade = |cell: Cell| {
                    theme.background.map_or(cell, |back| Cell { fg: ink(&cell).mix(back, age), bg: Color::NONE, link: 0, at: cell.at & !(LOCKED | UNDERLINE), ..cell })
                };
                let line: Vec<Cell> = cut(&step.words, wide - 2, quiet).into_iter().map(fade).collect();
                put(from, at + i, &[fade(mark)]);
                put(from + 2, at + i, &line);
            }
        }
        if let Some(at) = changes_at {
            for (i, name) in changes.iter().take(shown_changes).enumerate() {
                // The end of a path says more than its start.
                let size = name.chars().count();
                let short: String = if size > wide { std::iter::once('…').chain(name.chars().skip(size + 1 - wide)).collect() } else { name.to_string() };
                put(from, at + i, &words(&short, plain));
            }
        }
        let since = *self.since.get_or_insert(motion.now);
        let head = build_up(canvas, theme, motion, since, left..cols);
        // The reactor starts when the light has passed it.
        place.filter(|area| motion.still || head >= (area.1 + area.3) as f64)
    }

    pub fn is_opening(&self, now: i64) -> bool {
        is_building(self.since, now)
    }

    pub fn close(&mut self) {
        self.since = None;
    }
}

/// A side builds up from top to bottom behind a line of light. Returns the row of the light.
pub fn build_up(canvas: &mut Grid, theme: &Theme, motion: &Motion, since: i64, columns: std::ops::Range<usize>) -> f64 {
    let Grid { cols, rows, .. } = *canvas;
    let head = (motion.now - since) as f64 / OPENS_MS * rows as f64;
    if !motion.still && head < rows as f64 {
        for y in head as usize..rows {
            canvas.cells[y * cols + columns.start..y * cols + columns.end].fill(Cell::default());
        }
        for x in columns.clone() {
            canvas.cells[head as usize * cols + x] = Cell::of('━').fg(theme.glow((x - columns.start) as f64 / columns.len() as f64 * 0.6));
        }
    }
    head
}

pub fn is_building(since: Option<i64>, now: i64) -> bool {
    since.is_some_and(|since| ((now - since) as f64) < OPENS_MS)
}

/// What the right side shows besides the steps.
#[derive(Clone, Copy)]
pub struct Scene<'a> {
    pub theme: &'a Theme,
    pub left: usize,
    pub name: &'a str,
    pub state: State,
    /// No message yet, so the large reactor stands in the middle of the chat.
    pub is_new: bool,
    pub reactor: Option<(usize, usize)>,
    /// Drawn with letters where a terminal has no pictures.
    pub blocks: Option<&'static Avatar>,
    pub facts: &'a [(&'static str, Vec<Cell>)],
    pub gauges: &'a [Gauge],
    /// The chat itself shows every step.
    pub has_steps: bool,
    /// The files that changed, when they are known for certain.
    pub changes: Option<&'a [String]>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(text: &str, how: How) -> Step {
        let change = text.strip_prefix("Update(").map(|rest| rest.split(')').next().unwrap().to_string());
        Step { how, words: text.chars().map(Cell::of).collect(), change }
    }

    fn follow(sidebar: &mut Sidebar, seen: &[&str], turn: Option<i64>, now: i64) -> Vec<String> {
        let steps = seen.iter().map(|text| text.strip_prefix('*').map_or(step(text, How::Good), |text| step(text, How::Going))).collect();
        sidebar.follow(steps, true, turn, now);
        sidebar.steps.iter().map(|step| step.words.iter().map(Cell::column).collect()).collect()
    }

    #[test]
    fn remembers_what_has_left_the_screen() {
        let mut sidebar = Sidebar::default();
        assert!(follow(&mut sidebar, &["from an old chat"], None, 0).is_empty());
        assert_eq!(follow(&mut sidebar, &["a", "*b"], Some(100), 100), ["a"]);
        assert_eq!(follow(&mut sidebar, &["a", "b", "a"], Some(100), 200), ["a", "b", "a"]);
        // The first ones are above the screen, two new ones came.
        assert_eq!(follow(&mut sidebar, &["a", "Update(x)", "Update(x)"], Some(100), 300), ["a", "b", "a", "Update(x)", "Update(x)"]);
        assert_eq!(sidebar.changes(), ["x"]);
        // You scroll up and down again.
        assert_eq!(follow(&mut sidebar, &["a", "b"], Some(100), 400).len(), 5);
        assert_eq!(follow(&mut sidebar, &[], Some(100), 400).len(), 5);
        // The same two again and again, with the first ones above the screen.
        assert_eq!(follow(&mut sidebar, &["Update(x)", "b"], Some(100), 500).len(), 6);
        assert_eq!(follow(&mut sidebar, &["Update(x)", "b", "Update(x)"], Some(100), 600).len(), 7);
        assert_eq!(follow(&mut sidebar, &["b", "Update(x)", "b"], Some(100), 700).len(), 8);
        // All details are open: some steps are left out there and others say more.
        assert_eq!(follow(&mut sidebar, &["a", "Update(x) more"], Some(100), 800).len(), 8);
        // It is done, and everything stays until the next message.
        assert_eq!((follow(&mut sidebar, &["b", "c"], None, 2100).len(), sidebar.took), (9, Some(2000)));
        assert_eq!(follow(&mut sidebar, &["something else"], None, 9000).len(), 9);
        assert!(follow(&mut sidebar, &[], Some(5000), 5000).is_empty());
    }

    #[test]
    fn looking_around_is_one_step() {
        let mut sidebar = Sidebar::default();
        for seen in [&["Listed files in src"][..], &["Read a.rs"], &["Explored files"], &["Explored files", "Ran make"], &["Explored files", "Ran make", "Read b.rs"]] {
            follow(&mut sidebar, seen, Some(100), 100);
        }
        assert_eq!(follow(&mut sidebar, &[], Some(100), 100), ["Explored files", "Ran make", "Read b.rs"]);
    }

    #[test]
    fn scrolling_back_brings_nothing_old() {
        let mut sidebar = Sidebar::default();
        follow(&mut sidebar, &["a", "b"], Some(100), 100);
        let mut unsure = |seen: &[&str]| {
            sidebar.follow(seen.iter().map(|text| step(text, How::Good)).collect(), false, Some(100), 200);
            sidebar.steps.len()
        };
        // An earlier turn, and then the end of this one again.
        assert_eq!((unsure(&["x", "y"]), unsure(&["x", "a"]), unsure(&["a", "b", "c"])), (2, 2, 3));
    }

    #[test]
    fn another_chat_has_none_of_it() {
        let mut sidebar = Sidebar::default();
        let said = |text: &str| Some(text.to_string());
        follow(&mut sidebar, &["a"], Some(100), 100);
        sidebar.belongs(said("one"), false);
        follow(&mut sidebar, &["a"], None, 900);
        // Its message has left the screen, or you look at an older one.
        sidebar.belongs(None, false);
        sidebar.belongs(said("zero"), true);
        assert_eq!((sidebar.steps.len(), sidebar.took), (1, Some(800)));
        sidebar.belongs(said("zero"), false);
        assert_eq!((sidebar.steps.len(), sidebar.took), (0, None));
        // The steps of that chat are not from now either.
        assert!(follow(&mut sidebar, &["b"], None, 1000).is_empty());
    }

    #[test]
    fn keys_fit_in_the_narrowest_one() {
        assert!(KEYS.iter().all(|(key, about)| key.chars().count() < NAME && NAME + about.chars().count() <= WIDTH - EDGES));
    }

    #[test]
    fn needs_room() {
        assert_eq!((width(149, 60), width(200, 27), width(150, 28), width(211, 63), width(400, 90)), (0, 0, 40, 40, 40));
        assert_eq!((reactor(52, 63, 2.0), reactor(40, 63, 2.0), reactor(52, 34, 2.0)), (Some((32, 16)), Some((32, 16)), None));
    }
}
